//! Lina's syntax tree.
//!
//! The front end (`lina-lower`) lowers the parsed source into this tree, and
//! the runtime compiles only this tree. Spans are byte offsets into the
//! source text.

#![deny(clippy::unwrap_used, clippy::expect_used)]
#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used))]

pub mod implicit;
pub mod temporal;

use std::fmt;

#[derive(Clone, Copy, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Span {
    pub start: u32,
    pub end: u32,
}

impl Span {
    pub fn new(start: usize, end: usize) -> Span {
        Span {
            start: start as u32,
            end: end as u32,
        }
    }

    pub fn to(self, other: Span) -> Span {
        Span {
            start: self.start.min(other.start),
            end: self.end.max(other.end),
        }
    }

    pub fn range(self) -> std::ops::Range<usize> {
        self.start as usize..self.end as usize
    }
}

impl fmt::Debug for Span {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}..{}", self.start, self.end)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Ident {
    pub name: String,
    pub span: Span,
}

impl Ident {
    pub fn new(name: impl Into<String>, span: Span) -> Ident {
        Ident {
            name: name.into(),
            span,
        }
    }
}

/// A script (with a body after `---`) or a library module (without one).
#[derive(Clone, Debug, PartialEq)]
pub struct Module {
    /// `%lina 0.1`: the text after the directive keyword, as written (a
    /// quoted `"0.1"` keeps its quotes) so the level check can flag the
    /// deprecated forms.
    pub version: Option<String>,
    /// Where the version directive is, when the front end records it.
    pub version_span: Option<Span>,
    pub directives: Vec<Directive>,
    pub body: Option<Expr>,
    pub span: Span,
}

/// A module path such as `lina::core::Strings` or `./util`.
#[derive(Clone, Debug, PartialEq)]
pub struct ModulePath {
    /// The segments of a `::` path, or a single segment for a file path.
    pub segments: Vec<String>,
    /// True for a quoted relative file path (`"./util.lina"`).
    pub is_file: bool,
    pub span: Span,
}

impl ModulePath {
    pub fn display(&self) -> String {
        if self.is_file {
            self.segments.join("/")
        } else {
            self.segments.join("::")
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum ImportItems {
    /// `import lina::core::Strings`: names are used as `Strings::name`.
    Module { alias: Option<Ident> },
    /// `import * from lina::core::Strings`
    All,
    /// `import upper, lower as low from lina::core::Strings`
    Names(Vec<(Ident, Option<Ident>)>),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Property {
    pub name: Ident,
    pub value: Expr,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Directive {
    /// `output application/json indent=false` or `output json`.
    Output {
        mime: String,
        properties: Vec<Property>,
        span: Span,
    },
    /// `input payload application/xml streaming=true`, optionally typed.
    Input {
        name: Ident,
        mime: Option<String>,
        ty: Option<TypeExpr>,
        properties: Vec<Property>,
        span: Span,
    },
    Import {
        items: ImportItems,
        path: ModulePath,
        span: Span,
    },
    Namespace {
        prefix: Ident,
        uri: String,
        span: Span,
    },
    Var(VarDecl),
    Fun(FunDecl),
    Type(TypeDecl),
    /// `annotation Foo(arg: String)`: declares an annotation and its
    /// parameters; uses of it are checked against them. `annotations` are
    /// those written before the declaration, such as
    /// `@AnnotationTarget(targets = ["Parameter"])`.
    Annotation {
        name: Ident,
        params: Vec<Param>,
        annotations: Vec<Annotation>,
        span: Span,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub struct VarDecl {
    pub name: Ident,
    /// `@Experimental() var x = …`
    pub annotations: Vec<Annotation>,
    pub type_params: Vec<TypeParam>,
    pub ty: Option<TypeExpr>,
    pub value: Expr,
    pub exported: bool,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq)]
pub struct FunDecl {
    pub name: Ident,
    pub annotations: Vec<Annotation>,
    pub type_params: Vec<TypeParam>,
    pub params: Vec<Param>,
    pub ret: Option<TypeExpr>,
    pub body: Expr,
    pub exported: bool,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq)]
pub struct TypeDecl {
    pub name: Ident,
    pub type_params: Vec<TypeParam>,
    pub ty: TypeExpr,
    pub exported: bool,
    /// Lina's `schema Name from "./customer.schema.json"`: the external
    /// schema the type is read from. Hosts replace `ty` with the schema's
    /// type before compiling (see the `lina-schema` crate).
    pub source: Option<String>,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Annotation {
    pub name: Ident,
    pub args: Vec<(Option<Ident>, Expr)>,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq)]
pub struct TypeParam {
    pub name: Ident,
    /// `<T <: Number>`
    pub bound: Option<TypeExpr>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Param {
    pub name: Ident,
    /// `fun f(@Experimental() items) = …`
    pub annotations: Vec<Annotation>,
    pub ty: Option<TypeExpr>,
    pub default: Option<Expr>,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Expr {
    pub kind: ExprKind,
    pub span: Span,
}

impl Expr {
    pub fn new(kind: ExprKind, span: Span) -> Expr {
        Expr { kind, span }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum StringPart {
    Text(String),
    /// `$(expr)` in strings, `${expr}` in templates.
    Interpolation(Expr),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UnaryOp {
    /// `-x`
    Neg,
    /// `not x`, `!x`
    Not,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BinaryOp {
    Add,
    Sub,
    Mul,
    Div,
    Eq,
    NotEq,
    Lt,
    LtEq,
    Gt,
    GtEq,
    /// `~=`, equality after coercion.
    Similar,
    And,
    Or,
    /// `a default b`, Lina `a ?? b`.
    Default,
}

impl BinaryOp {
    pub fn symbol(self) -> &'static str {
        match self {
            BinaryOp::Add => "+",
            BinaryOp::Sub => "-",
            BinaryOp::Mul => "*",
            BinaryOp::Div => "/",
            BinaryOp::Eq => "==",
            BinaryOp::NotEq => "!=",
            BinaryOp::Lt => "<",
            BinaryOp::LtEq => "<=",
            BinaryOp::Gt => ">",
            BinaryOp::GtEq => ">=",
            BinaryOp::Similar => "~=",
            BinaryOp::And => "and",
            BinaryOp::Or => "or",
            BinaryOp::Default => "default",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum ArrayItem {
    Value(Expr),
    /// `(expr) if condition`
    Conditional {
        value: Expr,
        condition: Expr,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub enum KeyName {
    Static(String),
    /// `(expr): value`
    Dynamic(Expr),
    /// `"key-$(id)": value`
    Interpolated(Vec<StringPart>),
}

#[derive(Clone, Debug, PartialEq)]
pub struct KeyExpr {
    pub name: KeyName,
    /// `ns#name`: a namespace prefix declared with `ns`.
    pub namespace: Option<Ident>,
    /// `name @(id: 1): value`
    pub attributes: Vec<ObjectMember>,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq)]
pub enum ObjectMember {
    Field {
        key: KeyExpr,
        value: Expr,
        /// `(key: value) if condition`
        condition: Option<Expr>,
    },
    /// `{ (otherObject) }` or `{ (arrayOfObjects) }`: the entries are spliced in.
    Spread {
        value: Expr,
        condition: Option<Expr>,
    },
}

/// A name selector, with an optional namespace: `.name`, `.ns#name`, `."quoted"`.
#[derive(Clone, Debug, PartialEq)]
pub struct NameSelector {
    pub name: String,
    pub namespace: Option<Ident>,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Selector {
    /// `.name`: the first matching value (mapped over arrays).
    Field(NameSelector),
    /// `.*name`: all values with the name.
    MultiField(NameSelector),
    /// `..name`: matching values at any depth.
    Descendants(NameSelector),
    /// `..*name`
    DescendantsMulti(NameSelector),
    /// `.*`: all values; `..*`: all values at any depth.
    AllValues,
    AllDescendants,
    /// `.@name`, or `.@` for all attributes as an object.
    Attribute(Option<NameSelector>),
    /// `.*@`: attributes of all values.
    MultiAttribute(Option<NameSelector>),
    /// `.&name`: key-value pairs; `.&` alone selects all of them.
    KeyValue(Option<NameSelector>),
    /// `.#`: the namespace of the key.
    Namespace,
    /// `.^name`, or `.^` for all metadata.
    Metadata(Option<String>),
    /// `[expr]`: a number, a range, or a key name.
    Index(Box<Expr>),
    /// `[*expr]`: all values whose key matches the computed name.
    MultiIndex(Box<Expr>),
    /// `[@expr]`: an attribute by computed name.
    AttributeIndex(Box<Expr>),
    /// `[&expr]`: key-value pair by computed name.
    KeyValueIndex(Box<Expr>),
    /// `[?(condition)]`, with `$` bound to each item.
    Filter(Box<Expr>),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SelectorModifier {
    None,
    /// `expr.name?`: true when the selection exists.
    Exists,
    /// `expr.name!`: an error when the selection is missing or null.
    Required,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Pattern {
    /// `case "a" ->` or `case x: "a" ->`
    Literal {
        binding: Option<Ident>,
        value: Expr,
    },
    /// `case x is String ->`
    Type {
        binding: Option<Ident>,
        ty: TypeExpr,
    },
    /// `case x matches /re/ ->`, binding the match groups.
    Regex {
        binding: Option<Ident>,
        regex: Expr,
    },
    /// `x if condition ->` or `n: Number if condition ->`: a binding
    /// pattern (`Bind`, or a `Literal` or `Type` with a binding) and a
    /// condition that must hold too.
    Guard {
        pattern: Box<Pattern>,
        condition: Expr,
    },
    /// `case [head ~ tail] ->`
    ArrayDestructure {
        head: Ident,
        tail: Ident,
    },
    /// `case {key: value ~ rest} ->`
    ObjectDestructure {
        key: Ident,
        value: Ident,
        tail: Ident,
    },
    /// Structural patterns.
    Array(Vec<Pattern>),
    Object(Vec<(String, Pattern)>),
    Bind(Ident),
    Wildcard,
    /// `else ->`
    Else,
}

#[derive(Clone, Debug, PartialEq)]
pub struct MatchCase {
    pub pattern: Pattern,
    pub body: Expr,
    pub span: Span,
}

/// One step of an `update` path.
#[derive(Clone, Debug, PartialEq)]
pub enum UpdatePathStep {
    Field(NameSelector),
    Attribute(NameSelector),
    /// `[n]`
    Index(Expr),
    /// `[*]`: every item or every value.
    All,
    /// `[?(condition)]`
    Filter(Expr),
    /// `.*name`
    MultiField(NameSelector),
    /// `..name` is not allowed in update paths; recorded for diagnostics.
    Descendants(NameSelector),
}

#[derive(Clone, Debug, PartialEq)]
pub struct UpdateCase {
    /// `case price at .items[*].price -> …`: binds the current value.
    pub binding: Option<Ident>,
    /// The index binding in `case (value, index) at …`.
    pub index_binding: Option<Ident>,
    pub path: Vec<UpdatePathStep>,
    /// `!` after the path: create the path when missing.
    pub create: bool,
    pub condition: Option<Expr>,
    pub value: Expr,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq)]
pub enum ExprKind {
    Null,
    Bool(bool),
    /// The literal text, parsed by the runtime to keep its exact value.
    Number(String),
    String(Vec<StringPart>),
    /// `|2020-01-01|`, `|10:00:00Z|`, `|P1D|`: the text between the bars.
    Temporal(String),
    /// `/[0-9]+/`: the pattern text.
    Regex(String),
    /// A variable, function, input or type name.
    Name(Ident),
    /// `Strings::camelize`
    Qualified {
        path: Vec<Ident>,
    },
    Array(Vec<ArrayItem>),
    Object(Vec<ObjectMember>),
    Unary {
        op: UnaryOp,
        operand: Box<Expr>,
    },
    Binary {
        op: BinaryOp,
        left: Box<Expr>,
        right: Box<Expr>,
    },
    /// `f(a, b)`, and also `a f b` with `infix` set.
    Call {
        callee: Box<Expr>,
        args: Vec<Expr>,
        infix: bool,
    },
    Lambda {
        /// `<T>(x: T) -> x`; a `var` or `fun` keeps its own on the
        /// declaration.
        type_params: Vec<TypeParam>,
        params: Vec<Param>,
        ret: Option<Box<TypeExpr>>,
        body: Box<Expr>,
    },
    If {
        condition: Box<Expr>,
        then: Box<Expr>,
        otherwise: Box<Expr>,
    },
    Match {
        value: Box<Expr>,
        cases: Vec<MatchCase>,
    },
    /// `do { declarations --- body }`
    Do {
        directives: Vec<Directive>,
        body: Box<Expr>,
    },
    Select {
        target: Box<Expr>,
        selector: Selector,
        modifier: SelectorModifier,
    },
    /// A parenthesized selection that another selector applies to:
    /// `(payload.missing)[0 to 1]`. The parentheses end
    /// null-safe navigation, so the value behaves as a variable would.
    /// Front ends emit it only there; elsewhere parentheses leave no trace.
    Group(Box<Expr>),
    Update {
        target: Box<Expr>,
        cases: Vec<UpdateCase>,
    },
    /// `value as Type { format: "…" }`
    As {
        value: Box<Expr>,
        ty: Box<TypeExpr>,
        options: Option<Box<Expr>>,
    },
    /// `value is Type`
    Is {
        value: Box<Expr>,
        ty: Box<TypeExpr>,
    },
    /// `value <~ { metadata }`
    Metadata {
        value: Box<Expr>,
        metadata: Box<Expr>,
    },
    /// A type used as a value, such as `String` in `x is String` or `typeOf(x) == Object`.
    Type(Box<TypeExpr>),
    /// Lina's `obj with { a.b: v }` update.
    With {
        target: Box<Expr>,
        updates: Vec<(Vec<String>, Expr)>,
    },
    /// A parse error; evaluating it is a runtime error.
    Error,
}

#[derive(Clone, Debug, PartialEq)]
pub struct TypeExpr {
    pub kind: TypeKind,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq)]
pub struct FieldTypeExpr {
    /// `None` for `_: T`.
    pub name: Option<String>,
    pub namespace: Option<Ident>,
    pub optional: bool,
    pub repeated: bool,
    pub attributes: Vec<FieldTypeExpr>,
    pub ty: TypeExpr,
}

#[derive(Clone, Debug, PartialEq)]
pub enum TypeKind {
    /// `String`, `Array<Number>`, `util::Customer`.
    Named {
        path: Vec<Ident>,
        args: Vec<TypeExpr>,
    },
    Object {
        fields: Vec<FieldTypeExpr>,
        closed: bool,
        ordered: bool,
    },
    Union(Vec<TypeExpr>),
    Intersection(Vec<TypeExpr>),
    /// `"a"`, `1`, `true`
    Literal(Box<Expr>),
    Function {
        params: Vec<(Option<Ident>, TypeExpr, bool)>,
        ret: Box<TypeExpr>,
    },
    /// `T.field`
    Select {
        target: Box<TypeExpr>,
        field: String,
    },
    /// `T { format: "…" }` metadata on a type.
    WithMetadata {
        ty: Box<TypeExpr>,
        metadata: Box<Expr>,
    },
}

impl TypeExpr {
    pub fn named(name: &str, span: Span) -> TypeExpr {
        TypeExpr {
            kind: TypeKind::Named {
                path: vec![Ident::new(name, span)],
                args: Vec::new(),
            },
            span,
        }
    }
}

/// A located problem found while parsing.
#[derive(Clone, Debug, PartialEq)]
pub struct SyntaxError {
    pub message: String,
    pub span: Span,
    pub help: Option<String>,
    /// The error code when it is not a syntax error (`LP001`): the
    /// lowering also finds compile errors, such as a constant operand
    /// of `map` (`LC024`).
    pub code: Option<&'static str>,
}

impl SyntaxError {
    pub fn new(message: impl Into<String>, span: Span) -> SyntaxError {
        SyntaxError {
            message: message.into(),
            span,
            help: None,
            code: None,
        }
    }

    pub fn with_help(mut self, help: impl Into<String>) -> SyntaxError {
        self.help = Some(help.into());
        self
    }

    pub fn with_code(mut self, code: &'static str) -> SyntaxError {
        self.code = Some(code);
        self
    }

    /// The error's code: `LP001` unless it is a compile error.
    pub fn code(&self) -> &'static str {
        self.code.unwrap_or("LP001")
    }
}

/// The result of parsing: a module and the errors found. A module with
/// errors contains `ExprKind::Error` nodes where parsing failed.
#[derive(Clone, Debug)]
pub struct Parsed {
    pub module: Module,
    pub errors: Vec<SyntaxError>,
}
