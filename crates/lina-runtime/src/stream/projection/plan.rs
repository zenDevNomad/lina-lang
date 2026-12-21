//! Versioned wire representation of an already resolved projection.
//! Keep interpreter nodes and the internal number representation private.
use super::{
    BinaryOp, Node, Output, Predicate, Program, Projection, Read, Value, column, registry,
    selection,
};
use crate::compile::GlobalKind;
use serde::Serialize;

const VERSION: u8 = 2;

#[derive(Serialize)]
enum Input {
    Rows,
    Object,
    Number,
}

#[derive(Serialize)]
pub struct ProjectionPlan {
    version: u8,
    input: Input,
    indent: bool,
    output_mime: String,
    fields: Vec<Field>,
    filters: Vec<Filter>,
    output: ResultShape,
}

#[derive(Serialize)]
struct Field {
    name: String,
    size_only: bool,
}

#[derive(Serialize)]
enum Filter {
    And(Box<Self>, Box<Self>),
    Or(Box<Self>, Box<Self>),
    Compare {
        slot: usize,
        op: &'static str,
        value: Literal,
    },
}

#[derive(Serialize)]
#[serde(untagged)]
enum Literal {
    Text(String),
    Bool(bool),
    Decimal { unscaled: i64, scale: u8 },
}

#[derive(Serialize)]
enum ResultShape {
    Scalar(Expression),
    Object(Vec<Column>),
}

#[derive(Serialize)]
struct Column {
    key: String,
    read: Expression,
}

#[derive(Serialize)]
#[serde(untagged)]
enum Expression {
    Read(Read),
    Binary {
        op: &'static str,
        left: Operand,
        right: Operand,
    },
}

#[derive(Serialize)]
enum Operand {
    Payload,
    Field(usize),
    Integer(i32),
}

impl Predicate {
    fn export(&self) -> Option<Filter> {
        use BinaryOp::*;
        let child = |p: &Self| p.export().map(Box::new);
        Some(match self {
            Self::And(a, b) => Filter::And(child(a)?, child(b)?),
            Self::Or(a, b) => Filter::Or(child(a)?, child(b)?),
            Self::Compare(slot, op, rhs) => Filter::Compare {
                slot: *slot,
                op: match op {
                    Eq => "==",
                    NotEq => "!=",
                    Gt => ">",
                    GtEq => ">=",
                    Lt => "<",
                    LtEq => "<=",
                    _ => return None,
                },
                value: match rhs {
                    Value::String(s) => Literal::Text(s.to_string()),
                    Value::Bool(b) => Literal::Bool(*b),
                    Value::Number(n) => {
                        let (digits, scale) = n.to_decimal().as_bigint_and_exponent();
                        Literal::Decimal {
                            unscaled: digits.try_into().ok()?,
                            scale: scale.try_into().ok()?,
                        }
                    }
                    _ => return None,
                },
            },
        })
    }
}

impl Projection {
    /// Export only constants representable exactly by the host reader.
    pub fn export(
        &self,
        fields: &[(String, bool)],
        output_mime: &str,
        indent: bool,
    ) -> Option<ProjectionPlan> {
        let output = match &self.output {
            Output::Scalar(read) => ResultShape::Scalar(Expression::Read(read.clone())),
            Output::Object(columns) => ResultShape::Object(
                columns
                    .iter()
                    .map(|(key, read)| Column {
                        key: key.name.to_string(),
                        read: Expression::Read(read.clone()),
                    })
                    .collect(),
            ),
        };
        Some(ProjectionPlan {
            version: VERSION,
            input: Input::Rows,
            indent,
            output_mime: output_mime.to_owned(),
            fields: fields
                .iter()
                .map(|(name, size_only)| Field {
                    name: name.clone(),
                    size_only: *size_only,
                })
                .collect(),
            filters: self
                .filters
                .iter()
                .map(Predicate::export)
                .collect::<Option<_>>()?,
            output,
        })
    }
}

/// A single value is materialized by the worker. Recognize only the resolved
/// root expression, without synthesizing a map or changing stream semantics.
#[derive(Default)]
struct Document {
    fields: Vec<Field>,
    number: bool,
}

impl Document {
    fn field(&mut self, node: &Node, size_only: bool) -> Option<usize> {
        let (
            Node::Global {
                module: 0, slot: 0, ..
            },
            name,
        ) = selection(node)?
        else {
            return None;
        };
        if let Some((i, field)) = self.fields.iter().enumerate().find(|(_, f)| f.name == name) {
            return (field.size_only == size_only).then_some(i);
        }
        let slot = self.fields.len();
        if slot == 16 {
            return None;
        }
        self.fields.push(Field {
            name: name.to_owned(),
            size_only,
        });
        Some(slot)
    }

    fn operand(&mut self, node: &Node) -> Option<Operand> {
        Some(match node {
            Node::Global {
                module: 0, slot: 0, ..
            } => {
                self.number = true;
                Operand::Payload
            }
            Node::Const(Value::Number(n)) => Operand::Integer(n.small_integer()?.try_into().ok()?),
            _ => Operand::Field(self.field(node, false)?),
        })
    }

    fn expression(&mut self, node: &Node) -> Option<Expression> {
        Some(match node {
            Node::CallBuiltin { id, args, .. }
                if registry().lookup(crate::registry::CORE, "sizeOf") == Some(*id) =>
            {
                let [arg] = args.as_slice() else { return None };
                Expression::Read(Read::Size(self.field(arg, true)?))
            }
            Node::Binary {
                op, left, right, ..
            } => Expression::Binary {
                op: match op {
                    BinaryOp::Add => "+",
                    BinaryOp::Sub => "-",
                    BinaryOp::Mul => "*",
                    _ => return None,
                },
                left: self.operand(left)?,
                right: self.operand(right)?,
            },
            _ => Expression::Read(Read::Field(self.field(node, false)?)),
        })
    }
}

impl ProjectionPlan {
    /// The caller checks JSON properties and the absence of input contracts.
    pub fn document(program: &Program, output_mime: &str, indent: bool) -> Option<Self> {
        let [module] = program.modules.as_slice() else {
            return None;
        };
        let [global] = module.globals.as_slice() else {
            return None;
        };
        if !matches!(&global.kind, GlobalKind::Input(name) if &**name == "payload")
            || !module.declared_namespaces.is_empty()
        {
            return None;
        }
        let mut doc = Document::default();
        let output = match &module.main.as_ref()?.body {
            Node::Object(members) if members.len() <= 256 => {
                let mut columns = Vec::with_capacity(members.len());
                for member in members {
                    let (key, value) = column(member)?;
                    columns.push(Column {
                        key: key.name.to_string(),
                        read: doc.expression(value)?,
                    });
                }
                ResultShape::Object(columns)
            }
            // A standalone selector or sizeOf can stream a nested array.
            node @ Node::Binary { .. } => ResultShape::Scalar(doc.expression(node)?),
            _ => return None,
        };
        let input = match (doc.number, doc.fields.is_empty()) {
            (true, true) => Input::Number,
            (false, false) => Input::Object,
            _ => return None,
        };
        Some(Self {
            version: VERSION,
            input,
            indent,
            output_mime: output_mime.to_owned(),
            fields: doc.fields,
            filters: Vec::new(),
            output,
        })
    }
}
