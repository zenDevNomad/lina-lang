//! The compiled form of a program: syntax trees with every name resolved to
//! a slot, a global or a builtin, so evaluation never looks names up.

use std::sync::Arc;

use lina_tree::{BinaryOp, Span};
use lina_value::{Str, Type, Value};

use crate::registry::BuiltinId;

pub(crate) type ModuleIdx = u32;

#[derive(Debug)]
pub(crate) enum Node {
    Const(Value),
    /// A slot of the current call frame.
    Local(u32),
    /// A value the current closure captured.
    Capture(u32),
    /// A module-level `var` or an input, evaluated on first use.
    Global {
        module: ModuleIdx,
        slot: u32,
        span: Span,
    },
    /// A module-level `fun` used as a value.
    ModuleFn {
        module: ModuleIdx,
        index: u32,
    },
    /// A sibling `fun` of the current function's declaration group.
    GroupFn(u32),
    /// A `fun` declared in a `do` block of the current frame.
    LocalGroupFn {
        slot: u32,
        index: u32,
    },
    Builtin(BuiltinId),
    /// The parts of an interpolated string, with the span of each
    /// interpolated expression (empty for text).
    Interpolate(Vec<Node>, Vec<Span>),
    Array(Vec<ArrayNode>),
    Object(Vec<MemberNode>),
    Not(Box<Node>, Span),
    Neg(Box<Node>, Span),
    Binary {
        op: BinaryOp,
        left: Box<Node>,
        right: Box<Node>,
        span: Span,
    },
    And(Box<Node>, Box<Node>, Span),
    Or(Box<Node>, Box<Node>, Span),
    Default(Box<Node>, Box<Node>),
    Call {
        callee: Box<Node>,
        args: Vec<Node>,
        span: Span,
    },
    CallBuiltin {
        id: BuiltinId,
        args: Vec<Node>,
        span: Span,
    },
    CallModuleFn {
        module: ModuleIdx,
        index: u32,
        args: Vec<Node>,
        span: Span,
    },
    CallGroupFn {
        index: u32,
        args: Vec<Node>,
        span: Span,
    },
    CallLocalGroupFn {
        slot: u32,
        index: u32,
        args: Vec<Node>,
        span: Span,
    },
    /// Creates a closure, evaluating the captured values now.
    Lambda {
        template: Arc<Template>,
        captures: Vec<Node>,
    },
    If {
        condition: Box<Node>,
        then: Box<Node>,
        otherwise: Box<Node>,
        span: Span,
    },
    Match {
        value: Box<Node>,
        cases: Vec<CaseNode>,
        span: Span,
    },
    /// A `do` block: run the steps, then evaluate the body.
    Block {
        steps: Vec<Step>,
        body: Box<Node>,
    },
    Select {
        target: Box<Node>,
        selector: SelectorNode,
        modifier: lina_tree::SelectorModifier,
        span: Span,
    },
    Update {
        target: Box<Node>,
        cases: Vec<UpdateCaseNode>,
        span: Span,
    },
    As {
        value: Box<Node>,
        ty: Arc<Type>,
        options: Option<Box<Node>>,
        span: Span,
    },
    Is {
        value: Box<Node>,
        ty: Arc<Type>,
    },
    Metadata {
        value: Box<Node>,
        metadata: Box<Node>,
        span: Span,
    },
    /// Lina's `with { a.b: v }`.
    With {
        target: Box<Node>,
        updates: Vec<(Vec<Str>, Node)>,
        span: Span,
    },
    /// Code that failed to compile; evaluating it raises the error.
    Fail {
        message: String,
        span: Span,
    },
}

#[derive(Debug)]
pub(crate) enum ArrayNode {
    Value(Node),
    Conditional { value: Node, condition: Node },
}

#[derive(Debug)]
pub(crate) enum KeyNameNode {
    /// Built once, so every object the literal makes shares the key.
    Static(lina_value::Key),
    Dynamic(Node),
}

#[derive(Debug)]
pub(crate) struct KeyNode {
    pub name: KeyNameNode,
    pub namespace: Option<Arc<lina_value::Namespace>>,
    pub attributes: Vec<MemberNode>,
    pub span: Span,
}

#[derive(Debug)]
pub(crate) enum MemberNode {
    Field {
        key: KeyNode,
        value: Node,
        condition: Option<Node>,
    },
    Spread {
        value: Node,
        condition: Option<Node>,
        span: Span,
    },
}

#[derive(Debug)]
pub(crate) struct NameSel {
    pub name: Str,
    /// The namespace URI the selector is restricted to.
    pub namespace_uri: Option<Str>,
}

#[derive(Debug)]
pub(crate) enum SelectorNode {
    Field(NameSel),
    MultiField(NameSel),
    Descendants(NameSel),
    DescendantsMulti(NameSel),
    AllValues,
    AllDescendants,
    Attribute(Option<NameSel>),
    MultiAttribute(Option<NameSel>),
    KeyValue(Option<NameSel>),
    Namespace,
    Metadata(Option<Str>),
    Index(Box<Node>),
    MultiIndex(Box<Node>),
    AttributeIndex(Box<Node>),
    KeyValueIndex(Box<Node>),
    /// The condition runs with the item in slot `slot` (`$`).
    Filter {
        slot: u32,
        condition: Box<Node>,
    },
}

#[derive(Debug)]
pub(crate) enum PatternNode {
    /// Matches when the value equals the literal; binds to `slot` if given.
    Literal {
        slot: Option<u32>,
        value: Node,
    },
    Type {
        slot: Option<u32>,
        ty: Arc<Type>,
    },
    /// Binds the array of match groups.
    Regex {
        slot: Option<u32>,
        regex: Node,
    },
    /// Matches when the pattern, which binds the value, matches and the
    /// condition then holds.
    Guard {
        pattern: Box<PatternNode>,
        condition: Node,
    },
    ArrayHeadTail {
        head: u32,
        tail: u32,
    },
    ObjectHeadTail {
        key: u32,
        value: u32,
        tail: u32,
    },
    Array(Vec<PatternNode>),
    Object(Vec<(Str, PatternNode)>),
    Bind(u32),
    Wildcard,
}

#[derive(Debug)]
pub(crate) struct CaseNode {
    pub pattern: PatternNode,
    pub body: Node,
}

#[derive(Debug)]
pub(crate) enum Step {
    /// Evaluate and store a `var`.
    Set { slot: u32, value: Node },
    /// Store the shared captures of a group of `fun` declarations.
    Group {
        slot: u32,
        group: Arc<GroupDef>,
        captures: Vec<Node>,
    },
}

#[derive(Debug)]
pub(crate) enum UpdateStepNode {
    Field(NameSel),
    Attribute(NameSel),
    Index(Node),
    All,
    Filter { slot: u32, condition: Node },
    MultiField(NameSel),
}

#[derive(Debug)]
pub(crate) struct UpdateCaseNode {
    pub path: Vec<UpdateStepNode>,
    pub create: bool,
    /// Slot that receives the current value at the path.
    pub value_slot: u32,
    pub index_slot: Option<u32>,
    pub condition: Option<Node>,
    pub value: Node,
}

#[derive(Debug)]
pub(crate) struct ParamDef {
    pub name: Str,
    pub ty: Option<Arc<Type>>,
    pub default: Option<Node>,
}

/// A compiled function body.
#[derive(Debug)]
pub(crate) struct Template {
    pub name: Option<Str>,
    pub module: ModuleIdx,
    /// Parameters occupy the first frame slots.
    pub params: Vec<ParamDef>,
    /// The declared return type (or `var` type), for `typeOf`.
    pub ret: Option<Arc<Type>>,
    /// Whether `ret` is checked on return: declared result and `var` types
    /// are checked at run time.
    pub checks_ret: bool,
    /// The body is the value of a `var` with a declared type, rather than
    /// a function's: a failed `ret` check names the variable.
    pub is_var: bool,
    pub frame_size: u32,
    pub body: Node,
    pub span: Span,
    /// The name bound to each frame slot (empty for unnamed slots), for
    /// probes. Not kept in serialized programs.
    pub locals: Vec<Str>,
}

impl Template {
    /// Whether a call of this function's own closure in tail position
    /// loops instead of nesting: true for the functions that check their
    /// declared type on return. Other lambdas nest; other `fun`
    /// declarations get self tail calls through their own call nodes.
    pub(crate) fn tail_calls_closures(&self) -> bool {
        self.checks_ret
    }
}

/// Mutually recursive `fun` declarations of one `do` block. They share one
/// capture list, so a member can create its siblings without a reference
/// cycle.
#[derive(Debug)]
pub(crate) struct GroupDef {
    pub templates: Vec<Arc<Template>>,
    /// For each template whose name several templates share (an
    /// overloaded `fun`), the indexes of those templates in declaration
    /// order; calls of the name dispatch over them.
    pub overloads: Vec<Option<Arc<[u32]>>>,
}

impl GroupDef {
    pub(crate) fn new(templates: Vec<Arc<Template>>) -> GroupDef {
        let overloads = templates
            .iter()
            .map(|template| {
                let same: Vec<u32> = templates
                    .iter()
                    .enumerate()
                    .filter(|(_, other)| other.name == template.name)
                    .map(|(index, _)| index as u32)
                    .collect();
                (same.len() > 1).then(|| Arc::from(same))
            })
            .collect();
        GroupDef {
            templates,
            overloads,
        }
    }

    /// The overloads of the function at `index`, when it has several.
    pub(crate) fn overloads_of(&self, index: u32) -> Option<Vec<Arc<Template>>> {
        let set = self.overloads.get(index as usize)?.as_ref()?;
        set.iter()
            .map(|index| self.templates.get(*index as usize).cloned())
            .collect()
    }
}

/// One module-level function name with its overloads, tried in order.
#[derive(Debug)]
pub(crate) struct FunctionDef {
    pub name: Str,
    pub overloads: Vec<Arc<Template>>,
}
