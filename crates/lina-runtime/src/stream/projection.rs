//! Scalar filters and projections over a borrowed row. Only resolved,
//! untyped, side-effect-free callbacks qualify. We commit a whole row at
//! once, so an unsupported value or a pending limit check can run through
//! the interpreter with its original diagnostics and accounting.

mod plan;
pub use plan::ProjectionPlan;

use super::{Program, Session, Stage, StageKind, registry};
use crate::node::{ArrayNode, KeyNameNode, MemberNode, Node, SelectorNode};
use lina_tree::{BinaryOp, Span};
use lina_value::{FieldRef, Key, Number, Value};
use smallvec::SmallVec;

fn selection(node: &Node) -> Option<(&Node, &str)> {
    if let Node::Select {
        target,
        selector: SelectorNode::Field(key),
        modifier: lina_tree::SelectorModifier::None,
        ..
    } = node
        && key.namespace_uri.is_none()
    {
        Some((target, &key.name))
    } else {
        None
    }
}

pub(super) fn field(node: &Node) -> Option<&str> {
    let (target, name) = selection(node)?;
    matches!(target, Node::Local(0)).then_some(name)
}

fn column(member: &MemberNode) -> Option<(&Key, &Node)> {
    let MemberNode::Field {
        key,
        value,
        condition: None,
    } = member
    else {
        return None;
    };
    let KeyNameNode::Static(name) = &key.name else {
        return None;
    };
    (key.namespace.is_none() && key.attributes.is_empty()).then_some((name, value))
}

type Fields = [(String, bool)];

fn slot(node: &Node, fields: &Fields) -> Option<usize> {
    let name = field(node)?;
    fields
        .binary_search_by(|(key, _)| key.as_str().cmp(name))
        .ok()
}

enum Predicate {
    Compare(usize, BinaryOp, Value),
    And(Box<Self>, Box<Self>),
    Or(Box<Self>, Box<Self>),
}

impl Predicate {
    fn compile(node: &Node, fields: &Fields) -> Option<Self> {
        let child = |node| Self::compile(node, fields).map(Box::new);
        match node {
            Node::And(a, b, _) => Some(Self::And(child(a)?, child(b)?)),
            Node::Or(a, b, _) => Some(Self::Or(child(a)?, child(b)?)),
            Node::Binary {
                left, op, right, ..
            } => {
                let Node::Const(v) = &**right else {
                    return None;
                };
                use BinaryOp::*;
                match (op, v) {
                    (Eq | NotEq, Value::String(_) | Value::Bool(_)) => {}
                    (Eq | NotEq | Gt | GtEq | Lt | LtEq, Value::Number(_)) => {}
                    _ => return None,
                }
                Some(Self::Compare(slot(left, fields)?, *op, v.clone()))
            }
            _ => None,
        }
    }

    fn keep(
        &self,
        row: &[FieldRef<'_>],
        interp: &super::Interp<'_>,
        work: &mut u64,
    ) -> Option<bool> {
        use BinaryOp::*;
        let (i, op, rhs) = match self {
            Self::And(a, b) => {
                return Some(a.keep(row, interp, work)? && b.keep(row, interp, work)?);
            }
            Self::Or(a, b) => {
                return Some(a.keep(row, interp, work)? || b.keep(row, interp, work)?);
            }
            Self::Compare(i, op, rhs) => (*i, op, rhs),
        };
        let order = match (row.get(i)?, rhs) {
            (FieldRef::Text(a), Value::String(b)) if matches!(op, Eq | NotEq) => {
                interp.check_string_len(b.len()).ok()?;
                *work = work.saturating_add(a.len().saturating_add(b.len()) as u64);
                return Some((*a == &**b) == (*op == Eq));
            }
            (FieldRef::Decimal { unscaled, scale }, Value::Number(b)) => {
                *work = work.saturating_add(b.heap_bytes());
                Number::from_scaled_i64(*unscaled, *scale).cmp(b)
            }
            (FieldRef::Bool(a), Value::Bool(b)) if matches!(op, Eq | NotEq) => a.cmp(b),
            _ => return None,
        };
        Some(match op {
            Eq => order.is_eq(),
            NotEq => order.is_ne(),
            Gt => order.is_gt(),
            GtEq => order.is_ge(),
            Lt => order.is_lt(),
            LtEq => order.is_le(),
            _ => return None,
        })
    }
}

/// One scalar expression in the final map.
#[derive(Clone, serde::Serialize)]
enum Read {
    Field(usize),
    Size(usize),
    Index,
}

impl Read {
    fn compile(node: &Node, fields: &Fields) -> Option<Self> {
        match node {
            Node::Local(1) => Some(Self::Index),
            Node::CallBuiltin { id, args, .. }
                if registry().lookup(crate::registry::CORE, "sizeOf") == Some(*id) =>
            {
                let [arg] = args.as_slice() else { return None };
                let i = slot(arg, fields)?;
                fields.get(i)?.1.then_some(Self::Size(i))
            }
            _ => Some(Self::Field(slot(node, fields)?)),
        }
    }

    fn value<'a>(
        &self,
        row: &[FieldRef<'a>],
        index: usize,
        work: &mut u64,
        builtins: &mut u64,
    ) -> Option<FieldRef<'a>> {
        Some(match self {
            Self::Field(i) => match *row.get(*i)? {
                FieldRef::Count(_) => return None,
                value => value,
            },
            Self::Index => FieldRef::Count(index),
            Self::Size(i) => {
                *builtins = builtins.saturating_add(1);
                match *row.get(*i)? {
                    FieldRef::Count(n) => {
                        *work = work.saturating_add(n as u64);
                        FieldRef::Count(n)
                    }
                    FieldRef::Null => FieldRef::Null,
                    _ => return None,
                }
            }
        })
    }
}

/// A borrowed object can be serialized before the next record overwrites
/// its text. A consumer that retains an item must take an owned value.
pub enum Mapped<'a> {
    Value(Value),
    Fields(SmallVec<[(&'a Key, FieldRef<'a>); 6]>),
}

impl Mapped<'_> {
    pub fn into_value(self) -> Value {
        match self {
            Self::Value(value) => value,
            Self::Fields(fields) => FieldRef::object(&fields),
        }
    }
}

enum Output {
    Scalar(Read),
    Object(Vec<(Key, Read)>),
}

pub struct Projection {
    filters: Vec<Predicate>,
    output: Output,
    fields: usize,
}

impl Projection {
    pub fn compile(
        program: &Program,
        stages: &[(StageKind, Span)],
        fields: &Fields,
    ) -> Option<Self> {
        let main = program.modules.get(program.main as usize)?.main.as_ref()?;
        let Node::Array(callbacks) = &main.body else {
            return None;
        };
        if callbacks.len() != stages.len() || fields.len() > 16 {
            return None;
        }
        let mut filters = Vec::new();
        for ((kind, _), callback) in stages.iter().zip(callbacks) {
            let ArrayNode::Value(Node::Lambda { template, .. }) = callback else {
                return None;
            };
            if !(1..=2).contains(&template.params.len())
                || (template.checks_ret && template.ret.is_some())
                || template
                    .params
                    .iter()
                    .any(|p| p.ty.is_some() || p.default.is_some())
            {
                return None;
            }
            let node = &template.body;
            match kind {
                StageKind::Filter => filters.push(Predicate::compile(node, fields)?),
                StageKind::Map if filters.len().saturating_add(1) == stages.len() => {
                    let output = if let Node::Object(members) = node {
                        let mut columns = Vec::new();
                        for member in members {
                            let (name, value) = column(member)?;
                            columns.push((name.clone(), Read::compile(value, fields)?));
                        }
                        Output::Object(columns)
                    } else {
                        Output::Scalar(Read::compile(node, fields)?)
                    };
                    return Some(Self {
                        filters,
                        output,
                        fields: fields.len(),
                    });
                }
                _ => return None,
            }
        }
        None
    }

    /// Outer None asks the caller to replay the unchanged record normally.
    /// Inner None is a successful filter rejection.
    pub fn apply<'a>(
        &'a self,
        session: &mut Session<'_>,
        stages: &mut [Stage],
        row: &[FieldRef<'a>],
    ) -> Option<Option<Mapped<'a>>> {
        if row.len() != self.fields || stages.len() != self.filters.len().saturating_add(1) {
            return None;
        }
        let interp = session.interp();
        let mut work = 0;
        let mut builtins = 0;
        let mut calls = stages.len();
        for (i, filter) in self.filters.iter().enumerate() {
            if !filter.keep(row, interp, &mut work)? {
                calls = i.saturating_add(1);
                break;
            }
        }
        let output = if calls == stages.len() {
            let index = stages.last()?.index;
            let mut read = |field: &Read| field.value(row, index, &mut work, &mut builtins);
            Some(match &self.output {
                Output::Scalar(field) => Mapped::Value(read(field)?.to_value()),
                Output::Object(columns) => {
                    interp.check_len(columns.len()).ok()?;
                    let mut entries = SmallVec::with_capacity(columns.len());
                    for (key, field) in columns {
                        entries.push((key, read(field)?));
                    }
                    Mapped::Fields(entries)
                }
            })
        } else {
            None
        };
        if !interp.charge_projection(calls as u64, builtins, work) {
            return None;
        }
        for stage in stages.iter_mut().take(calls) {
            stage.index = stage.index.saturating_add(1);
        }
        Some(output)
    }
}
