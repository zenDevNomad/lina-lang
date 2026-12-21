//! AST nodes for Lina.

use lina_diagnostics::Span;

#[derive(Debug, Clone, PartialEq)]
pub struct Module {
    pub version: Option<String>,
    pub version_span: Option<Span>,
    pub output: Option<String>,
    pub output_span: Option<Span>,
    pub types: Vec<TypeAliasDecl>,
    pub schemas: Vec<SchemaDecl>,
    pub inputs: Vec<InputDecl>,
    pub imports: Vec<ImportDecl>,
    /// `ns h http://example.com/html`: XML namespace prefixes for `h#name`
    /// keys and selectors.
    pub namespaces: Vec<NamespaceDecl>,
    /// `annotation Info(text: String)`: annotations the module declares.
    pub annotation_decls: Vec<AnnotationDecl>,
    pub vars: Vec<VarDecl>,
    /// `None` for a library module: declarations without a body.
    pub body: Option<Expr>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct NamespaceDecl {
    pub prefix: String,
    pub uri: String,
    /// A comment after the URI on the same line, kept for the formatter.
    pub comment: Option<String>,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq)]
pub struct TypeAliasDecl {
    pub exported: bool,
    pub name: String,
    /// `type Box<T> = { value: T }`
    pub type_params: Vec<TypeParam>,
    pub target: TypeExpr,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq)]
pub struct InputDecl {
    pub name: String,
    /// `Any` when the declaration names no type, as in
    /// `input payload application/json`.
    pub annotation: TypeExpr,
    /// `input payload: T`; false for `input payload application/json`,
    /// which names only a format.
    pub typed: bool,
    pub schema_ref: Option<String>,
    pub format: Option<String>,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq)]
pub struct SchemaDecl {
    pub exported: bool,
    pub name: String,
    pub target: TypeExpr,
    pub source_path: Option<String>,
    pub format: String,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ImportDecl {
    /// The alias, or `*` for `import * from "m"`, which binds every name
    /// the module exports; empty for `import { a, b as c } from "m"`.
    pub name: String,
    /// `import { a, b as c } from "m"`: the names and their local names.
    pub names: Vec<ImportName>,
    /// `"./util.lina"` or `"lina::core::Strings"` as the string's value;
    /// an unquoted path, `lina::core::Strings`, as written.
    pub path: String,
    /// Whether the path is a string. With an unquoted path, a bare name
    /// imports that name of the module (`import camelize from
    /// lina::core::Strings`); with a quoted one it binds the module.
    pub quoted: bool,
    /// `import { a } from …` rather than `import a from m`.
    pub braced: bool,
    pub span: Span,
}

/// A name of `import { a, b as c } from "m"`.
#[derive(Debug, Clone, PartialEq)]
pub struct ImportName {
    pub name: String,
    /// The local name after `as`.
    pub alias: Option<String>,
    pub span: Span,
}

/// `@Name` or `@Name(arg = value, …)` before a `var`: an
/// annotation.
#[derive(Debug, Clone, PartialEq)]
pub struct Annotation {
    pub name: String,
    pub name_span: Span,
    /// The arguments, each with its name and the name's span when it has
    /// one (`version = "1"`).
    pub args: Vec<(Option<(String, Span)>, Expr)>,
    pub span: Span,
}

/// `annotation Info(text: String, level: Number = 1)`: an annotation
/// declaration.
#[derive(Debug, Clone, PartialEq)]
pub struct AnnotationDecl {
    /// Annotations of the declaration itself, such as
    /// `@AnnotationTarget(targets = ["Parameter"])`.
    pub annotations: Vec<Annotation>,
    pub name: String,
    pub params: Vec<Param>,
    pub span: Span,
}

impl ImportDecl {
    /// `import * from "m"`.
    pub fn is_wildcard(&self) -> bool {
        self.name == "*"
    }

    /// `import { a, b as c } from "m"`.
    pub fn is_named(&self) -> bool {
        !self.names.is_empty()
    }

    /// The alias of `import M from "m"`, which binds the module.
    pub fn alias(&self) -> Option<&str> {
        (!self.is_wildcard() && !self.is_named()).then_some(self.name.as_str())
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct VarDecl {
    /// `@TailRec var f = …` or `@Since(version = "1.2") var x = …`, as
    /// written before the declaration.
    pub annotations: Vec<Annotation>,
    pub exported: bool,
    pub name: String,
    pub annotation: Option<TypeExpr>,
    pub value: Expr,
    pub span: Span,
}

#[derive(Clone, PartialEq)]
pub struct Expr {
    pub kind: ExprKind,
    pub span: Span,
    /// The depth of the tree under this expression: 1 for a leaf, one
    /// more than its deepest sub-expression otherwise. Computed when the
    /// expression is built, so the parser can refuse trees too deep for
    /// the later passes, which recurse over them.
    pub depth: u32,
}

impl Expr {
    pub fn new(kind: ExprKind, span: Span) -> Self {
        let depth = kind.child_depth().saturating_add(1);
        Self { kind, span, depth }
    }
}

impl std::fmt::Debug for Expr {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Expr")
            .field("kind", &self.kind)
            .field("span", &self.span)
            .finish()
    }
}

impl ExprKind {
    /// The depth of the deepest sub-expression, from the depths stored in
    /// the sub-expressions (0 for a leaf). Types and patterns count with
    /// their nesting.
    fn child_depth(&self) -> u32 {
        fn of(expr: &Expr) -> u32 {
            expr.depth
        }
        fn opt(expr: Option<&Expr>) -> u32 {
            expr.map_or(0, of)
        }
        fn field(entry: &ObjectField) -> u32 {
            let attributes = entry.attributes.iter().map(field).max().unwrap_or(0);
            of(&entry.value)
                .max(opt(entry.dynamic_key.as_deref()))
                .max(opt(entry.condition.as_deref()))
                .max(attributes)
                .saturating_add(1)
        }
        fn annotations(annotations: &[Annotation]) -> u32 {
            annotations
                .iter()
                .flat_map(|annotation| annotation.args.iter().map(|(_, arg)| of(arg)))
                .max()
                .unwrap_or(0)
        }
        fn lambda(lambda: &Lambda) -> u32 {
            let params = lambda
                .params
                .iter()
                .map(|param| {
                    opt(param.default.as_ref())
                        .max(param.annotation.as_ref().map_or(0, type_depth))
                        .max(annotations(&param.annotations))
                })
                .max()
                .unwrap_or(0);
            of(&lambda.body)
                .max(params)
                .max(lambda.return_annotation.as_deref().map_or(0, type_depth))
                .saturating_add(1)
        }
        match self {
            ExprKind::Error
            | ExprKind::Null
            | ExprKind::Bool(_)
            | ExprKind::Number(_)
            | ExprKind::String(_)
            | ExprKind::Regex(_)
            | ExprKind::Temporal(_)
            | ExprKind::Identifier(_) => 0,
            ExprKind::Array(items) => items.iter().map(of).max().unwrap_or(0),
            ExprKind::Object(fields) => fields.iter().map(field).max().unwrap_or(0),
            ExprKind::Unary { expr: object, .. }
            | ExprKind::Member { object, .. }
            | ExprKind::ImmediateSelect { object, .. }
            | ExprKind::ImmediateKeyValueSelect { object, .. }
            | ExprKind::DescendantSelect { object, .. }
            | ExprKind::Attributes { object, .. }
            | ExprKind::MetadataSelect { object, .. }
            | ExprKind::Present { object }
            | ExprKind::AssertPresent { object }
            | ExprKind::Group(object) => of(object),
            ExprKind::Binary { left, right, .. }
            | ExprKind::Index {
                object: left,
                index: right,
            }
            | ExprKind::DynamicSelect {
                object: left,
                selector: right,
            }
            | ExprKind::DynamicMultiSelect {
                object: left,
                selector: right,
            }
            | ExprKind::DynamicAttributeSelect {
                object: left,
                selector: right,
            }
            | ExprKind::DynamicKeyValueSelect {
                object: left,
                selector: right,
            }
            | ExprKind::FilterSelect {
                object: left,
                predicate: right,
            }
            | ExprKind::InfixCall { left, right, .. }
            | ExprKind::Transform {
                input: left,
                function: right,
                ..
            }
            | ExprKind::Metadata {
                value: left,
                metadata: right,
            }
            | ExprKind::ConditionalItem {
                value: left,
                condition: right,
            } => of(left).max(of(right)),
            ExprKind::RangeIndex { object, start, end } => of(object).max(of(start)).max(of(end)),
            ExprKind::Call { callee, args } => {
                args.iter().map(of).max().unwrap_or(0).max(of(callee))
            }
            ExprKind::Lambda(inner) => lambda(inner),
            ExprKind::Update { object, fields } => fields
                .iter()
                .map(|field| of(&field.value).saturating_add(1))
                .max()
                .unwrap_or(0)
                .max(of(object)),
            ExprKind::UpdateCases { object, cases } => cases
                .iter()
                .map(|case| {
                    let steps = case
                        .path
                        .iter()
                        .map(|step| match step {
                            UpdateStep::Index(expr) | UpdateStep::Filter(expr) => of(expr),
                            _ => 0,
                        })
                        .max()
                        .unwrap_or(0);
                    of(&case.value)
                        .max(opt(case.condition.as_ref()))
                        .max(steps)
                        .saturating_add(1)
                })
                .max()
                .unwrap_or(0)
                .max(of(object)),
            ExprKind::As { expr, ty, options } => {
                of(expr).max(type_depth(ty)).max(opt(options.as_deref()))
            }
            ExprKind::Is { expr, ty } => of(expr).max(type_depth(ty)),
            ExprKind::Match { value, arms } => arms
                .iter()
                .map(|arm| {
                    of(&arm.body)
                        .max(opt(arm.guard.as_ref()))
                        .max(opt(arm.regex.as_ref()))
                        .max(pattern_depth(&arm.pattern))
                        .saturating_add(1)
                })
                .max()
                .unwrap_or(0)
                .max(of(value)),
            ExprKind::IfElse {
                condition,
                then_branch,
                else_branch,
            } => of(condition).max(of(then_branch)).max(of(else_branch)),
            ExprKind::Do(block) => {
                let vars = block
                    .vars
                    .iter()
                    .map(|var| {
                        of(&var.value)
                            .max(var.annotation.as_ref().map_or(0, type_depth))
                            .max(annotations(&var.annotations))
                            .saturating_add(1)
                    })
                    .max()
                    .unwrap_or(0);
                let types = block
                    .types
                    .iter()
                    .map(|decl| type_depth(&decl.target).saturating_add(1))
                    .max()
                    .unwrap_or(0);
                of(&block.body).max(vars).max(types)
            }
            ExprKind::BareField(inner) => field(inner),
        }
    }
}

/// The nesting of a type, counting the expressions it holds (metadata,
/// literal types) with their depth.
pub fn type_depth(ty: &TypeExpr) -> u32 {
    let inner = match &ty.kind {
        TypeExprKind::Applied { args, .. } => args.iter().map(type_depth).max().unwrap_or(0),
        TypeExprKind::Array(item) => type_depth(item),
        TypeExprKind::Object { fields, .. } => fields
            .iter()
            .map(object_type_field_depth)
            .max()
            .unwrap_or(0),
        TypeExprKind::Function { params, result } => params
            .iter()
            .map(|param| type_depth(&param.ty))
            .max()
            .unwrap_or(0)
            .max(type_depth(result)),
        TypeExprKind::Union(members) | TypeExprKind::Intersection(members) => {
            members.iter().map(type_depth).max().unwrap_or(0)
        }
        TypeExprKind::Select { target, .. } => type_depth(target),
        TypeExprKind::Metadata { ty, metadata } => type_depth(ty).max(metadata.depth),
        _ => 0,
    };
    inner.saturating_add(1)
}

fn object_type_field_depth(field: &ObjectTypeField) -> u32 {
    let key = match &field.key {
        ObjectTypeKey::Type(ty) => type_depth(ty),
        _ => 0,
    };
    field
        .attributes
        .iter()
        .map(object_type_field_depth)
        .max()
        .unwrap_or(0)
        .max(type_depth(&field.ty))
        .max(key)
}

fn pattern_depth(pattern: &Pattern) -> u32 {
    let inner = match &pattern.kind {
        PatternKind::Bound { pattern, .. } => pattern_depth(pattern),
        PatternKind::Type(ty) => type_depth(ty),
        PatternKind::Array(items) => items.iter().map(pattern_depth).max().unwrap_or(0),
        PatternKind::Object(fields) => fields
            .iter()
            .map(|field| pattern_depth(&field.pattern))
            .max()
            .unwrap_or(0),
        _ => 0,
    };
    inner.saturating_add(1)
}

#[derive(Debug, Clone, PartialEq)]
pub enum ExprKind {
    Error,
    Null,
    Bool(bool),
    /// The literal as written (`1.50`); its value is exact (decision D3).
    Number(String),
    String(StringLiteral),
    /// `/[0-9]+/`: the pattern, with `\/` read as `/`.
    Regex(String),
    /// `|2024-01-15|`, `|P1D|`: the text between the bars.
    Temporal(String),
    /// A name; `$`, `$$` and `$$$` for the implicit parameters, and
    /// `Strings::camelize` or `lina::core::Strings::camelize` for a name of
    /// a module, as written.
    Identifier(String),
    Array(Vec<Expr>),
    Object(Vec<ObjectField>),
    Unary {
        op: UnaryOp,
        expr: Box<Expr>,
    },
    Binary {
        left: Box<Expr>,
        op: BinaryOp,
        right: Box<Expr>,
    },
    Member {
        object: Box<Expr>,
        property: String,
        optional: bool,
    },
    ImmediateSelect {
        object: Box<Expr>,
        property: String,
    },
    ImmediateKeyValueSelect {
        object: Box<Expr>,
        property: String,
    },
    DescendantSelect {
        object: Box<Expr>,
        property: String,
    },
    Attributes {
        object: Box<Expr>,
        optional: bool,
    },
    /// `value.^name`, or `value.^` for all metadata as an object.
    MetadataSelect {
        object: Box<Expr>,
        name: Option<String>,
    },
    Index {
        object: Box<Expr>,
        index: Box<Expr>,
    },
    DynamicSelect {
        object: Box<Expr>,
        selector: Box<Expr>,
    },
    DynamicMultiSelect {
        object: Box<Expr>,
        selector: Box<Expr>,
    },
    DynamicAttributeSelect {
        object: Box<Expr>,
        selector: Box<Expr>,
    },
    DynamicKeyValueSelect {
        object: Box<Expr>,
        selector: Box<Expr>,
    },
    Present {
        object: Box<Expr>,
    },
    AssertPresent {
        object: Box<Expr>,
    },
    FilterSelect {
        object: Box<Expr>,
        predicate: Box<Expr>,
    },
    RangeIndex {
        object: Box<Expr>,
        start: Box<Expr>,
        end: Box<Expr>,
    },
    Call {
        callee: Box<Expr>,
        args: Vec<Expr>,
    },
    /// `xs joinBy ","`: a two-argument function called infix, at the level
    /// of the transform operators. `function` is the name as written.
    InfixCall {
        left: Box<Expr>,
        function: String,
        function_span: Span,
        right: Box<Expr>,
    },
    Lambda(Lambda),
    Transform {
        input: Box<Expr>,
        op: TransformOp,
        function: Box<Expr>,
    },
    Update {
        object: Box<Expr>,
        fields: Vec<UpdateField>,
    },
    /// `update` with path cases: `x update { .a.b -> v, n at .items[*].n if n > 1 -> n * 2 }`.
    UpdateCases {
        object: Box<Expr>,
        cases: Vec<UpdateCase>,
    },
    As {
        expr: Box<Expr>,
        ty: TypeExpr,
        /// `x as String { format: "0.00" }`: the coercion's options, an
        /// object on the same line as the type.
        options: Option<Box<Expr>>,
    },
    /// `value <~ { class: "x" }`: the value with this metadata, at the
    /// level of the transform operators.
    Metadata {
        value: Box<Expr>,
        metadata: Box<Expr>,
    },
    Match {
        value: Box<Expr>,
        arms: Vec<MatchArm>,
    },
    IfElse {
        condition: Box<Expr>,
        then_branch: Box<Expr>,
        else_branch: Box<Expr>,
    },
    /// `do { var x = 1 --- x + 1 }`: declarations visible only in the block.
    Do(Box<DoBlock>),
    /// `value is Type`, at the level of the comparisons.
    Is {
        expr: Box<Expr>,
        ty: TypeExpr,
    },
    /// `(a.b)` before `[` or `..`: a parenthesized selection, whose
    /// parentheses end null-safe navigation. Parentheses
    /// leave no trace elsewhere.
    Group(Box<Expr>),
    /// `(value) if condition` as an array item: the item is present only
    /// when the condition is true. It appears only as an item of an
    /// `Array`.
    ConditionalItem {
        value: Box<Expr>,
        condition: Box<Expr>,
    },
    /// `(k): v` or `k: v` without braces, as the right operand of a
    /// transform or infix call (`o mapObject ($$): $ + 1`): an object of
    /// that one field.
    BareField(Box<ObjectField>),
}

/// The declarations and body of a `do` block. A declaration is visible in
/// the declarations after it and in the body; a `var` bound to a lambda is
/// also visible in itself and in the other functions of the block.
#[derive(Debug, Clone, PartialEq)]
pub struct DoBlock {
    pub types: Vec<TypeAliasDecl>,
    pub imports: Vec<ImportDecl>,
    pub namespaces: Vec<NamespaceDecl>,
    pub vars: Vec<VarDecl>,
    pub body: Expr,
}

#[derive(Debug, Clone, Eq)]
pub struct StringLiteral {
    pub style: StringStyle,
    /// Original token span, including for a nested expression.
    pub span: Span,
    source: std::sync::Arc<str>,
    start: usize,
}

// A nested literal can share a larger source. Neither its offset nor the
// rest of that source participates in the literal's identity.
impl PartialEq for StringLiteral {
    fn eq(&self, other: &Self) -> bool {
        self.style == other.style && self.raw() == other.raw()
    }
}

impl StringLiteral {
    pub fn new(style: StringStyle, raw: &str, offset: usize) -> Self {
        Self {
            style,
            span: Span::new(offset, offset + raw.len()),
            source: raw.into(),
            start: 0,
        }
    }

    /// Nested literals share their outermost string, including escapes.
    pub fn nested(&self, style: StringStyle, start: usize, len: usize) -> Self {
        let offset = self.span.start + start;
        Self {
            style,
            span: Span::new(offset, offset + len),
            source: self.source.clone(),
            start: self.start + start,
        }
    }

    pub fn raw(&self) -> &str {
        &self.source[self.start..self.start + (self.span.end - self.span.start)]
    }

    /// Whether the literal interpolates: an unescaped `$` anywhere starts
    /// `$(expr)`, `$name`, `$`, `$$` or `$$$`, and in a backtick template
    /// also `${expr}`.
    pub fn interpolates(&self) -> bool {
        raw_interpolates(self.raw())
    }
}

/// Whether a string literal as written, quotes included, interpolates.
pub fn raw_interpolates(raw: &str) -> bool {
    let mut chars = raw.chars().skip(1);
    while let Some(ch) = chars.next() {
        match ch {
            '\\' => {
                chars.next();
            }
            '$' => return true,
            _ => {}
        }
    }
    false
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StringStyle {
    SingleQuoted,
    DoubleQuoted,
    Backtick,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ObjectField {
    /// The key as written; empty for a dynamic key.
    pub key: String,
    /// `(expr): value` or a template key `` `k${i}`: value ``: the key is
    /// computed. A template is kept as a `String` expression.
    pub dynamic_key: Option<Box<Expr>>,
    /// `h#key: value`: a namespace prefix declared with `ns`.
    pub namespace: Option<String>,
    /// `key @(id: 1): value`: XML attributes of the key.
    pub attributes: Vec<ObjectField>,
    /// `(key: value) if condition`: the field is present only when the
    /// condition is true.
    pub condition: Option<Box<Expr>>,
    /// `{ (other) }`: the entries of `value` (an object, or an array of
    /// objects) are spliced in; `key` is empty.
    pub spread: bool,
    pub value: Expr,
    pub span: Span,
}

impl ObjectField {
    pub fn new(key: impl Into<String>, value: Expr, span: Span) -> ObjectField {
        ObjectField {
            key: key.into(),
            dynamic_key: None,
            namespace: None,
            attributes: Vec::new(),
            condition: None,
            spread: false,
            value,
            span,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct UpdateCase {
    /// `price at …` or `(price, index) at …`.
    pub binding: Option<String>,
    pub index_binding: Option<String>,
    pub path: Vec<UpdateStep>,
    /// `!` after the path: create it when it is missing.
    pub create: bool,
    pub condition: Option<Expr>,
    pub value: Expr,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq)]
pub enum UpdateStep {
    /// `.name` or `.ns#name`
    Field(String),
    /// `.@name`
    Attribute(String),
    /// `.*name`
    MultiField(String),
    /// `[expr]`
    Index(Expr),
    /// `[*]`
    All,
    /// `[? predicate]`
    Filter(Expr),
}

#[derive(Debug, Clone, PartialEq)]
pub struct UpdateField {
    pub path: Vec<String>,
    pub value: Expr,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Lambda {
    /// `<T>(x: T): T -> x`
    pub type_params: Vec<TypeParam>,
    pub params: Vec<Param>,
    /// Boxed to keep expressions small: the parser recurses through them.
    pub return_annotation: Option<Box<TypeExpr>>,
    pub body: Box<Expr>,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Param {
    /// `(@Experimental() items) -> …`: annotations written before the
    /// parameter.
    pub annotations: Vec<Annotation>,
    pub name: String,
    pub annotation: Option<TypeExpr>,
    /// `(x, sep = ",") -> …`: the value when the argument is left out.
    pub default: Option<Expr>,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq)]
pub struct TypeExpr {
    pub kind: TypeExprKind,
    pub span: Span,
}

impl TypeExpr {
    pub fn new(kind: TypeExprKind, span: Span) -> Self {
        Self { kind, span }
    }
}

/// A type parameter, `T` or `T <: Number`.
#[derive(Debug, Clone, PartialEq)]
pub struct TypeParam {
    pub name: String,
    pub bound: Option<TypeExpr>,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq)]
pub enum TypeExprKind {
    Any,
    Null,
    Boolean,
    Number,
    String,
    Date,
    Time,
    LocalDateTime,
    DateTime,
    BooleanLiteral(bool),
    /// The literal as written, with a leading `-` for a negative one.
    NumberLiteral(String),
    /// A string literal type. One that interpolates is no constant, and
    /// the compiler rejects it.
    StringLiteral(StringLiteral),
    /// A name, possibly dotted: `Item`, `util.Customer`, `User.address`.
    /// Whether a dotted name is a type of an imported module or a type
    /// selector depends on the imports, so it is decided when lowering.
    Named(String),
    /// `Type<String>`, `Box<Number>`, `util.Pair<A, B>`: a named type with
    /// type arguments.
    Applied {
        name: String,
        args: Vec<TypeExpr>,
    },
    Array(Box<TypeExpr>),
    /// `{ a: T }`, closed `{| |}`, ordered `{- -}`, or both `{-| |-}`.
    Object {
        fields: Vec<ObjectTypeField>,
        closed: bool,
        ordered: bool,
    },
    Function {
        params: Vec<FunctionTypeParam>,
        result: Box<TypeExpr>,
    },
    Union(Vec<TypeExpr>),
    /// `A & B`
    Intersection(Vec<TypeExpr>),
    /// `T.field` where `T` is not a plain name (`Box<X>.value`) or the field
    /// is quoted (`T."a b"`); plain dotted names are `Named`.
    Select {
        target: Box<TypeExpr>,
        field: String,
    },
    /// `Number { format: "#.00" }`: a type with metadata.
    Metadata {
        ty: Box<TypeExpr>,
        metadata: Box<Expr>,
    },
}

/// A parameter of a function type: `String`, `name: String` or
/// `name?: String`.
#[derive(Debug, Clone, PartialEq)]
pub struct FunctionTypeParam {
    pub name: Option<String>,
    pub optional: bool,
    pub ty: TypeExpr,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ObjectTypeField {
    pub key: ObjectTypeKey,
    /// `a*: T`: the key may repeat.
    pub repeated: bool,
    pub optional: bool,
    /// `a @(id: String): T`: the attributes of an XML element.
    pub attributes: Vec<ObjectTypeField>,
    pub ty: TypeExpr,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq)]
pub enum ObjectTypeKey {
    /// `a` or `"a b"`.
    Name(String),
    /// `ns#a`: a key in a declared namespace.
    Namespaced { prefix: String, name: String },
    /// `_`: any key.
    Any,
    /// `(String)`: any key of the type.
    Type(Box<TypeExpr>),
}

#[derive(Debug, Clone, PartialEq)]
pub struct MatchArm {
    pub pattern: Pattern,
    /// `x if x > 1 -> …`: the arm applies only when the guard is true.
    pub guard: Option<Expr>,
    /// `m matches toRegex("(\\d+)") -> …`: the arm applies when the value
    /// matches; the binding holds the match and its groups.
    pub regex: Option<Expr>,
    pub body: Expr,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Pattern {
    pub kind: PatternKind,
    pub span: Span,
}

impl Pattern {
    pub fn new(kind: PatternKind, span: Span) -> Self {
        Self { kind, span }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum PatternKind {
    Wildcard,
    Binding(String),
    /// `s: String`, `x: "a"`: a literal or type pattern that also binds
    /// the value.
    Bound {
        name: String,
        pattern: Box<Pattern>,
    },
    Type(TypeExpr),
    Null,
    Bool(bool),
    Number(String),
    String(String),
    Array(Vec<Pattern>),
    Object(Vec<ObjectPatternField>),
    /// `[head, ...tail]`: a non-empty array, its first item and the rest.
    /// `_` for a name binds nothing.
    ArrayHeadTail {
        head: String,
        tail: String,
    },
    /// `{(key): value, ...rest}`: a non-empty object, its first key, that
    /// key's value and the remaining entries.
    ObjectHeadTail {
        key: String,
        value: String,
        tail: String,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub struct ObjectPatternField {
    pub name: String,
    pub pattern: Pattern,
    pub span: Span,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnaryOp {
    Not,
    Negate,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BinaryOp {
    Merge,
    ObjectSubtract,
    Add,
    Subtract,
    Multiply,
    Divide,
    Remainder,
    Equal,
    NotEqual,
    Less,
    LessEq,
    Greater,
    GreaterEq,
    And,
    Or,
    NullishCoalesce,
    /// `a ~= b`: equal after coercion.
    Similar,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TransformOp {
    Map,
    FlatMap,
    Filter,
    Some,
    Every,
    Find,
    TakeWhile,
    DropWhile,
    DistinctBy,
    MapObject,
    FilterObject,
    GroupBy,
    OrderBy,
}

/// A selector's name as the AST keeps it in a property string: `name`,
/// `prefix#name` (a namespace declared with `ns`), or `#name` (any
/// namespace). A quoted name that would read otherwise, such as `."a#b"`
/// or `."@id"`, is kept quoted (see [`quote_selector_name`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SelectorName {
    /// `None` for no namespace, `Some("")` for `#name`.
    pub namespace: Option<String>,
    pub name: String,
}

/// The property string for a quoted selector name: the name itself, or a
/// double-quoted literal when the name would otherwise read as a namespace
/// (`a#b`), an attribute (`@a`), a multi-value selector (`*a`) or is empty.
pub fn quote_selector_name(name: &str) -> String {
    let ambiguous =
        name.is_empty() || name.contains('#') || name.starts_with(['@', '*', '"', '^', '&']);
    if !ambiguous {
        return name.to_owned();
    }
    let mut quoted = String::from("\"");
    for ch in name.chars() {
        match ch {
            '"' => quoted.push_str("\\\""),
            '\\' => quoted.push_str("\\\\"),
            '\n' => quoted.push_str("\\n"),
            '\r' => quoted.push_str("\\r"),
            '\t' => quoted.push_str("\\t"),
            _ => quoted.push(ch),
        }
    }
    quoted.push('"');
    quoted
}

/// Reads a name part written by [`quote_selector_name`].
fn unquote_selector_name(text: &str) -> String {
    let Some(inner) = text
        .strip_prefix('"')
        .and_then(|rest| rest.strip_suffix('"'))
    else {
        return text.to_owned();
    };
    let mut name = String::new();
    let mut chars = inner.chars();
    while let Some(ch) = chars.next() {
        if ch != '\\' {
            name.push(ch);
            continue;
        }
        match chars.next() {
            Some('n') => name.push('\n'),
            Some('r') => name.push('\r'),
            Some('t') => name.push('\t'),
            Some(other) => name.push(other),
            None => name.push('\\'),
        }
    }
    name
}

/// Splits a selector's property string into its namespace and name.
pub fn split_selector_name(property: &str) -> SelectorName {
    if property.starts_with('"') {
        return SelectorName {
            namespace: None,
            name: unquote_selector_name(property),
        };
    }
    match property.split_once('#') {
        Some((prefix, name)) => SelectorName {
            namespace: Some(prefix.to_owned()),
            name: unquote_selector_name(name),
        },
        None => SelectorName {
            namespace: None,
            name: property.to_owned(),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn literal_equality_depends_on_spelling_and_style() {
        let outer = StringLiteral::new(StringStyle::Backtick, "`a $(\"b\")`", 20);
        let b = StringLiteral::new(StringStyle::DoubleQuoted, "\"b\"", 0);
        assert_eq!(outer.nested(StringStyle::DoubleQuoted, 5, 3), b);
        assert_ne!(b, StringLiteral::new(StringStyle::DoubleQuoted, "\"c\"", 0));
    }

    #[test]
    fn quoted_selector_names_round_trip() {
        for name in ["a", "a b", "a#b", "@id", "*x", "", "say \"hi\""] {
            let property = quote_selector_name(name);
            assert_eq!(split_selector_name(&property).name, name, "{property}");
            assert_eq!(split_selector_name(&property).namespace, None);
        }
        let property = format!("h#{}", quote_selector_name("a#b"));
        let split = split_selector_name(&property);
        assert_eq!(
            (split.namespace.as_deref(), split.name.as_str()),
            (Some("h"), "a#b")
        );
        let split = split_selector_name("#x");
        assert_eq!(
            (split.namespace.as_deref(), split.name.as_str()),
            (Some(""), "x")
        );
    }
}
