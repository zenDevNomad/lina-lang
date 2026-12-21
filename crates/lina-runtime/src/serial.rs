//! A stable binary form of a compiled [`Program`], so a host can compile
//! scripts ahead of time (at build time) and load them later without the
//! sources of their modules.
//!
//! The format is little-endian and hand-written:
//!
//! ```text
//! magic             8 bytes   "LINAPROG"
//! format version    u32       FORMAT_VERSION
//! engine version    string    CARGO_PKG_VERSION of lina-runtime
//! registry          u64       fingerprint of the builtin registry
//! extras            u32 count, then strings (the host's own fields)
//! program           modules, main index, output, inputs, flags
//! checksum          u64       FNV-1a of every byte before it
//! ```
//!
//! A string is a `u32` byte length and UTF-8 bytes; a list is a `u32` count
//! and its items; an option is a `0`/`1` byte and the value. Builtins are
//! written by module and name and resolved on load, so their ids may differ
//! between builds. Templates, function groups and types that the compiled
//! program shares (an `Arc` referenced twice) are written once and then
//! referred to by index, which keeps the sharing the evaluator relies on
//! (self tail calls compare templates by pointer). Recursive type
//! references are written the same way and may refer to themselves.
//!
//! Loading accepts only bytes written by the same format version, the same
//! runtime version and the same registry; anything else, and truncated or
//! corrupt bytes, is a [`SerialError`]. Loading never panics on malformed
//! input and never allocates more than the input's size suggests: every
//! count is checked against the bytes that remain.
//!
//! A program whose constants hold a value with no binary form (a function
//! other than a builtin, a time zone without a name or fixed offset)
//! cannot be written, and [`Program::to_bytes`] reports it.

// Allowed: the decoder's cursor is compared with the remaining bytes before
// each read, and the counters count encoded items.
#![allow(clippy::arithmetic_side_effects, clippy::indexing_slicing)]

use std::collections::HashMap;
use std::fmt;
use std::sync::Arc;

use lina_tree::{BinaryOp, SelectorModifier, Span};
use lina_value::temporal::utc_region;
use lina_value::{
    Annotated, Attributes, BigDecimal, Date, FieldType, FunctionType, Key, LocalDateTime,
    LocalTime, Namespace, Number, Object, ObjectType, Offset, OffsetTime, ParamType, Period, QName,
    Range, RegexValue, Str, TimeZone, Type, TypeReference, Value,
};

use crate::compile::{
    CompiledModule, Exports, GlobalDef, GlobalKind, InputSpec, OutputSpec, Program,
};
use crate::node::*;
use crate::registry::{BuiltinId, BuiltinValue, registry};
use crate::source::SourceText;
use crate::stdlib::util::with_stack;

/// The first bytes of every compiled program.
pub const MAGIC: &[u8; 8] = b"LINAPROG";

/// The version of the layout. Bump it on any change to what is written.
pub const FORMAT_VERSION: u32 = 8;

/// The runtime version a compiled program must be loaded by.
pub const ENGINE_VERSION: &str = env!("CARGO_PKG_VERSION");

/// Marks an object written in full; any other index refers to one written
/// before.
const NEW: u32 = u32::MAX;

/// Why a program could not be written or read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SerialError {
    /// The program holds a value that has no binary form.
    Unsupported(String),
    /// The bytes come from another format version, runtime version or
    /// builtin registry.
    Incompatible(String),
    /// The bytes are truncated or corrupt.
    Corrupt(String),
}

impl fmt::Display for SerialError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            SerialError::Unsupported(message) => {
                write!(f, "the program cannot be serialized: {message}")
            }
            SerialError::Incompatible(message) => {
                write!(f, "incompatible compiled program: {message}")
            }
            SerialError::Corrupt(message) => write!(f, "corrupt compiled program: {message}"),
        }
    }
}

impl std::error::Error for SerialError {}

type Result<T> = std::result::Result<T, SerialError>;

fn corrupt<T>(message: impl Into<String>) -> Result<T> {
    Err(SerialError::Corrupt(message.into()))
}

fn unsupported<T>(message: impl Into<String>) -> Result<T> {
    Err(SerialError::Unsupported(message.into()))
}

/// FNV-1a, 64 bits: stable across builds and platforms, unlike std's
/// hashers.
fn fnv1a(seed: u64, bytes: &[u8]) -> u64 {
    bytes.iter().fold(seed, |hash, byte| {
        (hash ^ u64::from(*byte)).wrapping_mul(0x0000_0100_0000_01b3)
    })
}

const FNV_OFFSET: u64 = 0xcbf2_9ce4_8422_2325;

/// A fingerprint of the builtin registry: every builtin's module, name and
/// arity, in sorted order. A program refers to builtins by name, so a build
/// whose registry differs refuses it.
pub fn registry_fingerprint() -> u64 {
    let mut entries: Vec<String> = registry()
        .iter()
        .map(|builtin| {
            format!(
                "{}::{}/{}-{}\n",
                builtin.module, builtin.name, builtin.min_args, builtin.max_args
            )
        })
        .collect();
    entries.sort_unstable();
    entries
        .iter()
        .fold(FNV_OFFSET, |hash, entry| fnv1a(hash, entry.as_bytes()))
}

impl Program {
    /// The program in its binary form, with `extras` (fields the host keeps
    /// next to the program, such as the script's name) stored alongside.
    pub fn to_bytes(&self, extras: &[&str]) -> Result<Vec<u8>> {
        let mut writer = Writer::default();
        writer.buf.extend_from_slice(MAGIC);
        writer.u32(FORMAT_VERSION);
        writer.str(ENGINE_VERSION);
        writer.u64(registry_fingerprint());
        writer.len(extras.len());
        for extra in extras {
            writer.str(extra);
        }
        writer.program(self)?;
        let checksum = fnv1a(FNV_OFFSET, &writer.buf);
        writer.u64(checksum);
        Ok(writer.buf)
    }

    /// Reads a program written by [`Program::to_bytes`], with its extras.
    pub fn from_bytes(bytes: &[u8]) -> Result<(Program, Vec<String>)> {
        let mut reader = Reader::new(bytes);
        if bytes.len() < MAGIC.len() || &bytes[..MAGIC.len()] != MAGIC {
            return corrupt("not a compiled Lina program");
        }
        reader.pos = MAGIC.len();
        let version = reader.u32()?;
        if version != FORMAT_VERSION {
            return Err(SerialError::Incompatible(format!(
                "format version {version}, but this build reads version {FORMAT_VERSION}"
            )));
        }
        let engine = reader.string()?;
        if engine != ENGINE_VERSION {
            return Err(SerialError::Incompatible(format!(
                "compiled by Lina {engine}, but this is Lina {ENGINE_VERSION}"
            )));
        }
        if reader.u64()? != registry_fingerprint() {
            return Err(SerialError::Incompatible(
                "compiled against a different set of builtin functions".to_owned(),
            ));
        }
        let Some(body) = bytes.len().checked_sub(8) else {
            return corrupt("truncated");
        };
        if body < reader.pos {
            return corrupt("truncated");
        }
        let mut checksum = [0; 8];
        checksum.copy_from_slice(&bytes[body..]);
        if u64::from_le_bytes(checksum) != fnv1a(FNV_OFFSET, &bytes[..body]) {
            return corrupt("checksum mismatch (truncated or modified)");
        }
        decode_body(&bytes[reader.pos..body])
    }
}

/// Reads the extras and the program, the part of the bytes after the
/// header and before the checksum.
fn decode_body(data: &[u8]) -> Result<(Program, Vec<String>)> {
    let mut reader = Reader::new(data);
    let extras = reader.list(Reader::string)?;
    let program = reader.program()?;
    Ok((program, extras))
}

// ---- writing ----

#[derive(Default)]
struct Writer {
    buf: Vec<u8>,
    templates: HashMap<*const Template, u32>,
    groups: HashMap<*const GroupDef, u32>,
    types: HashMap<*const Type, u32>,
    references: HashMap<*const TypeReference, u32>,
    builtins: HashMap<BuiltinId, u32>,
    /// How many templates, groups and types were written, in the order the
    /// reader registers them. A shared object reached again while it is
    /// being written (a recursive type) is written, and counted, twice.
    counts: [u32; 3],
}

impl Writer {
    fn u8(&mut self, value: u8) {
        self.buf.push(value);
    }

    fn bool(&mut self, value: bool) {
        self.u8(u8::from(value));
    }

    fn u32(&mut self, value: u32) {
        self.buf.extend_from_slice(&value.to_le_bytes());
    }

    fn i32(&mut self, value: i32) {
        self.buf.extend_from_slice(&value.to_le_bytes());
    }

    fn u64(&mut self, value: u64) {
        self.buf.extend_from_slice(&value.to_le_bytes());
    }

    fn i64(&mut self, value: i64) {
        self.buf.extend_from_slice(&value.to_le_bytes());
    }

    fn len(&mut self, len: usize) {
        // Programs are far below 4 GiB; a larger count could not be read
        // back, since every item takes at least one byte.
        self.u32(u32::try_from(len).unwrap_or(u32::MAX));
    }

    fn bytes(&mut self, bytes: &[u8]) {
        self.len(bytes.len());
        self.buf.extend_from_slice(bytes);
    }

    fn str(&mut self, text: &str) {
        self.bytes(text.as_bytes());
    }

    fn opt_str(&mut self, text: Option<&str>) {
        match text {
            None => self.u8(0),
            Some(text) => {
                self.u8(1);
                self.str(text);
            }
        }
    }

    fn opt_u32(&mut self, value: Option<u32>) {
        match value {
            None => self.u8(0),
            Some(value) => {
                self.u8(1);
                self.u32(value);
            }
        }
    }

    fn span(&mut self, span: Span) {
        self.u32(span.start);
        self.u32(span.end);
    }

    fn list<T>(
        &mut self,
        items: &[T],
        mut item: impl FnMut(&mut Writer, &T) -> Result<()>,
    ) -> Result<()> {
        self.len(items.len());
        for value in items {
            item(self, value)?;
        }
        Ok(())
    }

    fn opt<T>(
        &mut self,
        value: Option<&T>,
        item: impl FnOnce(&mut Writer, &T) -> Result<()>,
    ) -> Result<()> {
        match value {
            None => {
                self.u8(0);
                Ok(())
            }
            Some(value) => {
                self.u8(1);
                item(self, value)
            }
        }
    }

    // -- program --

    fn program(&mut self, program: &Program) -> Result<()> {
        self.list(&program.modules, Writer::module)?;
        self.u32(program.main);
        self.opt(program.output.as_ref(), |w, output: &OutputSpec| {
            w.str(&output.mime);
            w.properties(&output.properties)
        })?;
        self.list(&program.inputs, |w, input: &InputSpec| {
            w.str(&input.name);
            w.opt_str(input.mime.as_deref());
            w.properties(&input.properties)?;
            w.opt(input.ty.as_ref(), Writer::shared_type)?;
            w.u32(input.uses);
            w.bool(input.declared);
            Ok(())
        })?;
        self.bool(program.reads_metadata);
        Ok(())
    }

    fn properties(&mut self, properties: &[(String, Value)]) -> Result<()> {
        self.list(properties, |w, (name, value)| {
            w.str(name);
            w.value(value)
        })
    }

    fn module(&mut self, module: &CompiledModule) -> Result<()> {
        self.str(&module.name);
        self.list(&module.globals, |w, global: &GlobalDef| {
            w.str(&global.name);
            match &global.kind {
                GlobalKind::Var(template) => {
                    w.u8(0);
                    w.template(template)
                }
                GlobalKind::Input(name) => {
                    w.u8(1);
                    w.str(name);
                    Ok(())
                }
            }
        })?;
        self.list(&module.functions, |w, function: &FunctionDef| {
            w.str(&function.name);
            w.list(&function.overloads, Writer::template)
        })?;
        self.exports(&module.exports)?;
        self.opt(module.main.as_ref(), Writer::template)?;
        self.list(&module.declared_namespaces, |w, namespace| {
            w.namespace(namespace);
            Ok(())
        })?;
        self.opt(module.source.as_ref(), |w, source: &Arc<SourceText>| {
            w.str(source.text());
            w.str(source.identifier());
            Ok(())
        })
    }

    fn exports(&mut self, exports: &Exports) -> Result<()> {
        // Sorted, so the same program always gives the same bytes.
        fn sorted<T>(map: &HashMap<String, T>) -> Vec<(&String, &T)> {
            let mut entries: Vec<_> = map.iter().collect();
            entries.sort_unstable_by(|a, b| a.0.cmp(b.0));
            entries
        }
        for map in [&exports.vars, &exports.funs] {
            self.list(&sorted(map), |w, (name, index)| {
                w.str(name);
                w.u32(**index);
                Ok(())
            })?;
        }
        self.list(&sorted(&exports.types), |w, (name, ty)| {
            w.str(name);
            w.shared_type(ty)
        })?;
        self.list(&sorted(&exports.namespaces), |w, (name, namespace)| {
            w.str(name);
            w.namespace(namespace);
            Ok(())
        })?;
        let mut private: Vec<&String> = exports.private.iter().collect();
        private.sort_unstable();
        self.list(&private, |w, name| {
            w.str(name);
            Ok(())
        })
    }

    /// A template, written once; later uses refer to its index. Indexes are
    /// assigned after the body, matching the order the reader finishes them.
    fn template(&mut self, template: &Arc<Template>) -> Result<()> {
        if let Some(index) = self.templates.get(&Arc::as_ptr(template)) {
            self.u32(*index);
            return Ok(());
        }
        self.u32(NEW);
        self.opt_str(template.name.as_deref());
        self.u32(template.module);
        self.list(&template.params, |w, param: &ParamDef| {
            w.str(&param.name);
            w.opt(param.ty.as_ref(), Writer::shared_type)?;
            w.opt(param.default.as_ref(), Writer::node)
        })?;
        self.opt(template.ret.as_ref(), Writer::shared_type)?;
        self.bool(template.checks_ret);
        self.bool(template.is_var);
        self.u32(template.frame_size);
        self.node(&template.body)?;
        self.span(template.span);
        let index = self.counts[0];
        self.counts[0] = self.counts[0].saturating_add(1);
        self.templates.insert(Arc::as_ptr(template), index);
        Ok(())
    }

    fn group(&mut self, group: &Arc<GroupDef>) -> Result<()> {
        if let Some(index) = self.groups.get(&Arc::as_ptr(group)) {
            self.u32(*index);
            return Ok(());
        }
        self.u32(NEW);
        self.list(group.templates(), Writer::template)?;
        let index = self.counts[1];
        self.counts[1] = self.counts[1].saturating_add(1);
        self.groups.insert(Arc::as_ptr(group), index);
        Ok(())
    }

    fn builtin(&mut self, id: BuiltinId) {
        if let Some(index) = self.builtins.get(&id) {
            self.u32(*index);
            return;
        }
        self.u32(NEW);
        let builtin = registry().get(id);
        self.str(builtin.module);
        self.str(builtin.name);
        let index = self.builtins.len() as u32;
        self.builtins.insert(id, index);
    }

    fn nodes(&mut self, nodes: &[Node]) -> Result<()> {
        self.list(nodes, Writer::node)
    }

    fn node(&mut self, node: &Node) -> Result<()> {
        with_stack(|| self.node_inner(node))
    }

    fn node_inner(&mut self, node: &Node) -> Result<()> {
        match node {
            Node::Const(value) => {
                self.u8(0);
                self.value(value)?;
            }
            Node::Local(slot) => {
                self.u8(1);
                self.u32(*slot);
            }
            Node::Capture(index) => {
                self.u8(2);
                self.u32(*index);
            }
            Node::Global { module, slot, span } => {
                self.u8(3);
                self.u32(*module);
                self.u32(*slot);
                self.span(*span);
            }
            Node::ModuleFn { module, index } => {
                self.u8(4);
                self.u32(*module);
                self.u32(*index);
            }
            Node::GroupFn(index) => {
                self.u8(5);
                self.u32(*index);
            }
            Node::LocalGroupFn { slot, index } => {
                self.u8(6);
                self.u32(*slot);
                self.u32(*index);
            }
            Node::Builtin(id) => {
                self.u8(7);
                self.builtin(*id);
            }
            Node::Interpolate(parts, spans) => {
                self.u8(8);
                self.nodes(parts)?;
                self.list(spans, |w, span| {
                    w.span(*span);
                    Ok(())
                })?;
            }
            Node::Array(items) => {
                self.u8(9);
                self.list(items, |w, item| match item {
                    ArrayNode::Value(value) => {
                        w.u8(0);
                        w.node(value)
                    }
                    ArrayNode::Conditional { value, condition } => {
                        w.u8(1);
                        w.node(value)?;
                        w.node(condition)
                    }
                })?;
            }
            Node::Object(members) => {
                self.u8(10);
                self.members(members)?;
            }
            Node::Not(value, span) => {
                self.u8(11);
                self.node(value)?;
                self.span(*span);
            }
            Node::Neg(value, span) => {
                self.u8(12);
                self.node(value)?;
                self.span(*span);
            }
            Node::Binary {
                op,
                left,
                right,
                span,
            } => {
                self.u8(13);
                self.u8(binary_op_tag(*op));
                self.node(left)?;
                self.node(right)?;
                self.span(*span);
            }
            Node::And(left, right, span) => {
                self.u8(14);
                self.node(left)?;
                self.node(right)?;
                self.span(*span);
            }
            Node::Or(left, right, span) => {
                self.u8(15);
                self.node(left)?;
                self.node(right)?;
                self.span(*span);
            }
            Node::Default(left, right) => {
                self.u8(16);
                self.node(left)?;
                self.node(right)?;
            }
            Node::Call { callee, args, span } => {
                self.u8(17);
                self.node(callee)?;
                self.nodes(args)?;
                self.span(*span);
            }
            Node::CallBuiltin { id, args, span } => {
                self.u8(18);
                self.builtin(*id);
                self.nodes(args)?;
                self.span(*span);
            }
            Node::CallModuleFn {
                module,
                index,
                args,
                span,
            } => {
                self.u8(19);
                self.u32(*module);
                self.u32(*index);
                self.nodes(args)?;
                self.span(*span);
            }
            Node::CallGroupFn { index, args, span } => {
                self.u8(20);
                self.u32(*index);
                self.nodes(args)?;
                self.span(*span);
            }
            Node::CallLocalGroupFn {
                slot,
                index,
                args,
                span,
            } => {
                self.u8(21);
                self.u32(*slot);
                self.u32(*index);
                self.nodes(args)?;
                self.span(*span);
            }
            Node::Lambda { template, captures } => {
                self.u8(22);
                self.template(template)?;
                self.nodes(captures)?;
            }
            Node::If {
                condition,
                then,
                otherwise,
                span,
            } => {
                self.u8(23);
                self.node(condition)?;
                self.node(then)?;
                self.node(otherwise)?;
                self.span(*span);
            }
            Node::Match { value, cases, span } => {
                self.u8(24);
                self.node(value)?;
                self.list(cases, |w, case: &CaseNode| {
                    w.pattern(&case.pattern)?;
                    w.node(&case.body)
                })?;
                self.span(*span);
            }
            Node::Block { steps, body } => {
                self.u8(25);
                self.list(steps, |w, step| match step {
                    Step::Set { slot, value } => {
                        w.u8(0);
                        w.u32(*slot);
                        w.node(value)
                    }
                    Step::Group {
                        slot,
                        group,
                        captures,
                    } => {
                        w.u8(1);
                        w.u32(*slot);
                        w.group(group)?;
                        w.nodes(captures)
                    }
                })?;
                self.node(body)?;
            }
            Node::Select {
                target,
                selector,
                modifier,
                span,
            } => {
                self.u8(26);
                self.node(target)?;
                self.selector(selector)?;
                self.u8(match modifier {
                    SelectorModifier::None => 0,
                    SelectorModifier::Exists => 1,
                    SelectorModifier::Required => 2,
                });
                self.span(*span);
            }
            Node::Update {
                target,
                cases,
                span,
            } => {
                self.u8(27);
                self.node(target)?;
                self.list(cases, Writer::update_case)?;
                self.span(*span);
            }
            Node::As {
                value,
                ty,
                options,
                span,
            } => {
                self.u8(28);
                self.node(value)?;
                self.shared_type(ty)?;
                self.opt(options.as_deref().map(|opt| &opt.expr), Writer::node)?;
                self.span(*span);
            }
            Node::Is { value, ty } => {
                self.u8(29);
                self.node(value)?;
                self.shared_type(ty)?;
            }
            Node::Metadata {
                value,
                metadata,
                span,
            } => {
                self.u8(30);
                self.node(value)?;
                self.node(metadata)?;
                self.span(*span);
            }
            Node::With {
                target,
                updates,
                span,
            } => {
                self.u8(31);
                self.node(target)?;
                self.list(updates, |w, (path, value)| {
                    w.list(path, |w, part: &Str| {
                        w.str(part);
                        Ok(())
                    })?;
                    w.node(value)
                })?;
                self.span(*span);
            }
            Node::Fail { message, span } => {
                self.u8(32);
                self.str(message);
                self.span(*span);
            }
        }
        Ok(())
    }

    fn members(&mut self, members: &[MemberNode]) -> Result<()> {
        self.list(members, |w, member| match member {
            MemberNode::Field {
                key,
                value,
                condition,
            } => {
                w.u8(0);
                match &key.name {
                    KeyNameNode::Static(name) => {
                        w.u8(0);
                        w.str(&name.name);
                    }
                    KeyNameNode::Dynamic(name) => {
                        w.u8(1);
                        w.node(name)?;
                    }
                }
                w.opt(key.namespace.as_ref(), |w, namespace| {
                    w.namespace(namespace);
                    Ok(())
                })?;
                w.members(&key.attributes)?;
                w.span(key.span);
                w.node(value)?;
                w.opt(condition.as_ref(), Writer::node)
            }
            MemberNode::Spread {
                value,
                condition,
                span,
            } => {
                w.u8(1);
                w.node(value)?;
                w.opt(condition.as_ref(), Writer::node)?;
                w.span(*span);
                Ok(())
            }
        })
    }

    fn name_sel(&mut self, name: &NameSel) {
        self.str(&name.name);
        self.opt_str(name.namespace_uri.as_deref());
    }

    fn opt_name_sel(&mut self, name: Option<&NameSel>) {
        match name {
            None => self.u8(0),
            Some(name) => {
                self.u8(1);
                self.name_sel(name);
            }
        }
    }

    fn selector(&mut self, selector: &SelectorNode) -> Result<()> {
        match selector {
            SelectorNode::Field(name) => {
                self.u8(0);
                self.name_sel(name);
            }
            SelectorNode::MultiField(name) => {
                self.u8(1);
                self.name_sel(name);
            }
            SelectorNode::Descendants(name) => {
                self.u8(2);
                self.name_sel(name);
            }
            SelectorNode::DescendantsMulti(name) => {
                self.u8(3);
                self.name_sel(name);
            }
            SelectorNode::AllValues => self.u8(4),
            SelectorNode::AllDescendants => self.u8(5),
            SelectorNode::Attribute(name) => {
                self.u8(6);
                self.opt_name_sel(name.as_ref());
            }
            SelectorNode::MultiAttribute(name) => {
                self.u8(7);
                self.opt_name_sel(name.as_ref());
            }
            SelectorNode::KeyValue(name) => {
                self.u8(8);
                self.opt_name_sel(name.as_ref());
            }
            SelectorNode::Namespace => self.u8(9),
            SelectorNode::Metadata(name) => {
                self.u8(10);
                self.opt_str(name.as_deref());
            }
            SelectorNode::Index(index) => {
                self.u8(11);
                self.node(index)?;
            }
            SelectorNode::MultiIndex(index) => {
                self.u8(12);
                self.node(index)?;
            }
            SelectorNode::AttributeIndex(index) => {
                self.u8(13);
                self.node(index)?;
            }
            SelectorNode::KeyValueIndex(index) => {
                self.u8(14);
                self.node(index)?;
            }
            SelectorNode::Filter { slot, condition } => {
                self.u8(15);
                self.u32(*slot);
                self.node(condition)?;
            }
        }
        Ok(())
    }

    fn pattern(&mut self, pattern: &PatternNode) -> Result<()> {
        with_stack(|| match pattern {
            PatternNode::Literal { slot, value } => {
                self.u8(0);
                self.opt_u32(*slot);
                self.node(value)
            }
            PatternNode::Type { slot, ty } => {
                self.u8(1);
                self.opt_u32(*slot);
                self.shared_type(ty)
            }
            PatternNode::Regex { slot, regex } => {
                self.u8(2);
                self.opt_u32(*slot);
                self.node(regex)
            }
            PatternNode::Guard { pattern, condition } => {
                self.u8(3);
                self.pattern(pattern)?;
                self.node(condition)
            }
            PatternNode::ArrayHeadTail { head, tail } => {
                self.u8(4);
                self.u32(*head);
                self.u32(*tail);
                Ok(())
            }
            PatternNode::ObjectHeadTail { key, value, tail } => {
                self.u8(5);
                self.u32(*key);
                self.u32(*value);
                self.u32(*tail);
                Ok(())
            }
            PatternNode::Array(items) => {
                self.u8(6);
                self.list(items, Writer::pattern)
            }
            PatternNode::Object(fields) => {
                self.u8(7);
                self.list(fields, |w, (name, pattern)| {
                    w.str(name);
                    w.pattern(pattern)
                })
            }
            PatternNode::Bind(slot) => {
                self.u8(8);
                self.u32(*slot);
                Ok(())
            }
            PatternNode::Wildcard => {
                self.u8(9);
                Ok(())
            }
        })
    }

    fn update_case(&mut self, case: &UpdateCaseNode) -> Result<()> {
        self.list(&case.path, |w, step| {
            match step {
                UpdateStepNode::Field(name) => {
                    w.u8(0);
                    w.name_sel(name);
                }
                UpdateStepNode::Attribute(name) => {
                    w.u8(1);
                    w.name_sel(name);
                }
                UpdateStepNode::Index(index) => {
                    w.u8(2);
                    w.node(index)?;
                }
                UpdateStepNode::All => w.u8(3),
                UpdateStepNode::Filter { slot, condition } => {
                    w.u8(4);
                    w.u32(*slot);
                    w.node(condition)?;
                }
                UpdateStepNode::MultiField(name) => {
                    w.u8(5);
                    w.name_sel(name);
                }
            }
            Ok(())
        })?;
        self.bool(case.create);
        self.u32(case.value_slot);
        self.opt_u32(case.index_slot);
        self.opt(case.condition.as_ref(), Writer::node)?;
        self.node(&case.value)
    }

    // -- values --

    fn namespace(&mut self, namespace: &Namespace) {
        self.str(&namespace.prefix);
        self.str(&namespace.uri);
    }

    fn opt_namespace(&mut self, namespace: Option<&Arc<Namespace>>) {
        match namespace {
            None => self.u8(0),
            Some(namespace) => {
                self.u8(1);
                self.namespace(namespace);
            }
        }
    }

    fn number(&mut self, number: &Number) {
        let (digits, scale) = number.to_decimal().as_bigint_and_exponent();
        self.bytes(&digits.to_signed_bytes_le());
        self.i64(scale);
        self.opt_str(number.source_text());
    }

    fn object(&mut self, object: &Object) -> Result<()> {
        self.list(object.entries(), |w, (key, value)| {
            w.key(key)?;
            w.value(value)
        })
    }

    fn key(&mut self, key: &Key) -> Result<()> {
        self.str(&key.name);
        self.opt_namespace(key.namespace.as_ref());
        self.opt(key.attributes.as_deref(), Writer::attributes)
    }

    fn attributes(&mut self, attributes: &Attributes) -> Result<()> {
        let entries: Vec<&(QName, Value)> = attributes.iter().collect();
        self.list(&entries, |w, (name, value)| {
            w.str(&name.name);
            w.opt_namespace(name.namespace.as_ref());
            w.value(value)
        })
    }

    fn date(&mut self, date: Date) {
        self.i32(i32::from(date.year()));
        self.u8(date.month() as u8);
        self.u8(date.day() as u8);
    }

    fn time(&mut self, time: LocalTime) {
        self.u8(time.hour() as u8);
        self.u8(time.minute() as u8);
        self.u8(time.second() as u8);
        self.i32(time.subsec_nanosecond());
    }

    fn time_zone(&mut self, zone: &TimeZone) -> Result<()> {
        if let Ok(offset) = zone.to_fixed_offset() {
            self.u8(0);
            self.i32(offset.seconds());
            return Ok(());
        }
        match zone.iana_name() {
            Some(name) => {
                self.u8(1);
                self.str(name);
                Ok(())
            }
            None => unsupported("a time zone without a name"),
        }
    }

    fn value(&mut self, value: &Value) -> Result<()> {
        with_stack(|| self.value_inner(value))
    }

    fn value_inner(&mut self, value: &Value) -> Result<()> {
        match value {
            Value::Null => self.u8(0),
            Value::Bool(value) => {
                self.u8(1);
                self.bool(*value);
            }
            Value::Number(number) => {
                self.u8(2);
                self.number(number);
            }
            Value::String(text) => {
                self.u8(3);
                self.str(text);
            }
            Value::Array(items) => {
                self.u8(4);
                self.list(items, Writer::value)?;
            }
            Value::Object(object) => {
                self.u8(5);
                self.object(object)?;
            }
            Value::Date(date) => {
                self.u8(6);
                self.date(*date);
            }
            Value::Time(time) => {
                self.u8(7);
                self.time(time.time);
                self.i32(time.offset.seconds());
            }
            Value::LocalTime(time) => {
                self.u8(8);
                self.time(*time);
            }
            Value::DateTime(zoned) => {
                self.u8(9);
                let timestamp = zoned.timestamp();
                self.i64(timestamp.as_second());
                self.i32(timestamp.subsec_nanosecond());
                self.time_zone(zoned.time_zone())?;
            }
            Value::LocalDateTime(datetime) => {
                self.u8(10);
                self.date(datetime.date());
                self.time(datetime.time());
            }
            Value::TimeZone(zone) => {
                self.u8(11);
                self.time_zone(zone)?;
            }
            Value::Period(period) => {
                self.u8(12);
                match period {
                    Period::Date {
                        years,
                        months,
                        days,
                    } => {
                        self.u8(0);
                        self.i32(*years);
                        self.i32(*months);
                        self.i32(*days);
                    }
                    Period::Duration { seconds, nanos } => {
                        self.u8(1);
                        self.i64(*seconds);
                        self.i32(*nanos);
                    }
                    Period::Combined {
                        years,
                        months,
                        days,
                        nanos,
                    } => {
                        self.u8(2);
                        self.i32(i32::from(*years));
                        self.i32(i32::from(*months));
                        self.i32(i32::from(*days));
                        self.i64(*nanos);
                    }
                }
            }
            Value::Binary(bytes) => {
                self.u8(13);
                self.bytes(bytes);
            }
            Value::Regex(regex) => {
                self.u8(14);
                self.str(&regex.source);
                self.str(regex.regex.as_str());
            }
            Value::Range(range) => {
                self.u8(15);
                self.i64(range.start);
                self.i64(range.end);
            }
            Value::Key(key) => {
                self.u8(16);
                self.key(key)?;
            }
            Value::Namespace(namespace) => {
                self.u8(17);
                self.namespace(namespace);
            }
            Value::Uri(text) => {
                self.u8(18);
                self.str(text);
            }
            Value::Type(ty) => {
                self.u8(19);
                self.shared_type(ty)?;
            }
            Value::Function(function) => match function.downcast::<BuiltinValue>() {
                Some(builtin) => {
                    self.u8(20);
                    self.builtin(builtin.id);
                }
                None => {
                    return unsupported(format!(
                        "the constant {function:?} is a function that is not a builtin"
                    ));
                }
            },
            Value::Annotated(annotated) => {
                self.u8(21);
                self.value(&annotated.value)?;
                self.object(&annotated.metadata)?;
                self.opt(annotated.attributes.as_deref(), Writer::attributes)?;
                self.opt_namespace(annotated.namespace.as_ref());
                self.opt(annotated.raw.as_ref(), |w, raw: &Arc<[u8]>| {
                    w.bytes(raw);
                    Ok(())
                })?;
            }
        }
        Ok(())
    }

    // -- types --

    fn shared_type(&mut self, ty: &Arc<Type>) -> Result<()> {
        if let Some(index) = self.types.get(&Arc::as_ptr(ty)) {
            self.u32(*index);
            return Ok(());
        }
        self.u32(NEW);
        self.ty(ty)?;
        let index = self.counts[2];
        self.counts[2] = self.counts[2].saturating_add(1);
        self.types.insert(Arc::as_ptr(ty), index);
        Ok(())
    }

    fn opt_type(&mut self, ty: Option<&Type>) -> Result<()> {
        self.opt(ty, Writer::ty)
    }

    fn ty(&mut self, ty: &Type) -> Result<()> {
        with_stack(|| self.ty_inner(ty))
    }

    fn ty_inner(&mut self, ty: &Type) -> Result<()> {
        let simple = match ty {
            Type::Any => Some(0),
            Type::Nothing => Some(1),
            Type::Null => Some(2),
            Type::Boolean => Some(3),
            Type::Number => Some(4),
            Type::String => Some(5),
            Type::Key => Some(6),
            Type::Date => Some(7),
            Type::Time => Some(8),
            Type::LocalTime => Some(9),
            Type::DateTime => Some(10),
            Type::LocalDateTime => Some(11),
            Type::TimeZone => Some(12),
            Type::Period => Some(13),
            Type::Binary => Some(14),
            Type::Regex => Some(15),
            Type::Range => Some(16),
            Type::Namespace => Some(17),
            Type::Uri => Some(18),
            _ => None,
        };
        if let Some(tag) = simple {
            self.u8(tag);
            return Ok(());
        }
        match ty {
            Type::Object(object) => {
                self.u8(19);
                self.list(&object.fields, Writer::field_type)?;
                self.bool(object.closed);
                self.bool(object.ordered);
            }
            Type::Array(item) => {
                self.u8(20);
                self.ty(item)?;
            }
            Type::Function(function) => {
                self.u8(21);
                self.list(&function.params, |w, param: &ParamType| {
                    w.opt_str(param.name.as_deref());
                    w.ty(&param.value)?;
                    w.bool(param.optional);
                    Ok(())
                })?;
                self.opt_type(function.result.as_deref())?;
            }
            Type::Type(inner) => {
                self.u8(22);
                self.ty(inner)?;
            }
            Type::Union(members) => {
                self.u8(23);
                self.list(members, Writer::ty)?;
            }
            Type::Intersection(members) => {
                self.u8(24);
                self.list(members, Writer::ty)?;
            }
            Type::Literal(value) => {
                self.u8(25);
                self.value(value)?;
            }
            Type::Named { name, target } => {
                self.u8(26);
                self.str(name);
                self.ty(target)?;
            }
            Type::Parameter(name) => {
                self.u8(27);
                self.str(name);
            }
            Type::WithMetadata { ty, metadata } => {
                self.u8(28);
                self.ty(ty)?;
                self.object(metadata)?;
            }
            Type::Reference(reference) => {
                self.u8(29);
                self.reference(reference)?;
            }
            // Written above.
            _ => return unsupported("an unknown type"),
        }
        Ok(())
    }

    fn field_type(&mut self, field: &FieldType) -> Result<()> {
        self.opt_str(field.name.as_deref());
        self.bool(field.optional);
        self.bool(field.repeated);
        self.ty(&field.value)?;
        self.opt_namespace(field.namespace.as_ref());
        self.list(&field.attributes, Writer::field_type)
    }

    /// A type reference, indexed before its target so a recursive type
    /// can refer to itself.
    fn reference(&mut self, reference: &Arc<TypeReference>) -> Result<()> {
        if let Some(index) = self.references.get(&Arc::as_ptr(reference)) {
            self.u32(*index);
            return Ok(());
        }
        self.u32(NEW);
        let index = self.references.len() as u32;
        self.references.insert(Arc::as_ptr(reference), index);
        self.str(&reference.name);
        let target = reference.target();
        self.opt(target.as_ref(), Writer::shared_type)
    }
}

fn binary_op_tag(op: BinaryOp) -> u8 {
    match op {
        BinaryOp::Add => 0,
        BinaryOp::Sub => 1,
        BinaryOp::Mul => 2,
        BinaryOp::Div => 3,
        BinaryOp::Eq => 4,
        BinaryOp::NotEq => 5,
        BinaryOp::Lt => 6,
        BinaryOp::LtEq => 7,
        BinaryOp::Gt => 8,
        BinaryOp::GtEq => 9,
        BinaryOp::Similar => 10,
        BinaryOp::And => 11,
        BinaryOp::Or => 12,
        BinaryOp::Default => 13,
    }
}

fn binary_op(tag: u8) -> Result<BinaryOp> {
    Ok(match tag {
        0 => BinaryOp::Add,
        1 => BinaryOp::Sub,
        2 => BinaryOp::Mul,
        3 => BinaryOp::Div,
        4 => BinaryOp::Eq,
        5 => BinaryOp::NotEq,
        6 => BinaryOp::Lt,
        7 => BinaryOp::LtEq,
        8 => BinaryOp::Gt,
        9 => BinaryOp::GtEq,
        10 => BinaryOp::Similar,
        11 => BinaryOp::And,
        12 => BinaryOp::Or,
        13 => BinaryOp::Default,
        _ => return corrupt(format!("unknown operator {tag}")),
    })
}

// ---- reading ----

/// What a module-level reference points at, checked once every module is
/// read.
enum Target {
    Module(u32),
    Function(u32, u32),
    Global(u32, u32),
}

struct Reader<'a> {
    data: &'a [u8],
    pos: usize,
    templates: Vec<Arc<Template>>,
    groups: Vec<Arc<GroupDef>>,
    types: Vec<Arc<Type>>,
    references: Vec<Arc<TypeReference>>,
    builtins: Vec<BuiltinId>,
    targets: Vec<Target>,
}

impl<'a> Reader<'a> {
    fn new(data: &'a [u8]) -> Reader<'a> {
        Reader {
            data,
            pos: 0,
            templates: Vec::new(),
            groups: Vec::new(),
            types: Vec::new(),
            references: Vec::new(),
            builtins: Vec::new(),
            targets: Vec::new(),
        }
    }

    fn remaining(&self) -> usize {
        self.data.len() - self.pos
    }

    fn take(&mut self, len: usize) -> Result<&'a [u8]> {
        if len > self.remaining() {
            return corrupt("truncated");
        }
        let bytes = &self.data[self.pos..self.pos + len];
        self.pos += len;
        Ok(bytes)
    }

    fn array<const N: usize>(&mut self) -> Result<[u8; N]> {
        let mut out = [0; N];
        out.copy_from_slice(self.take(N)?);
        Ok(out)
    }

    fn u8(&mut self) -> Result<u8> {
        Ok(self.take(1)?[0])
    }

    fn bool(&mut self) -> Result<bool> {
        match self.u8()? {
            0 => Ok(false),
            1 => Ok(true),
            other => corrupt(format!("invalid flag {other}")),
        }
    }

    fn u32(&mut self) -> Result<u32> {
        self.array().map(u32::from_le_bytes)
    }

    fn i32(&mut self) -> Result<i32> {
        self.array().map(i32::from_le_bytes)
    }

    fn u64(&mut self) -> Result<u64> {
        self.array().map(u64::from_le_bytes)
    }

    fn i64(&mut self) -> Result<i64> {
        self.array().map(i64::from_le_bytes)
    }

    /// A count of items, each at least one byte long, so it cannot exceed
    /// the bytes that remain.
    fn count(&mut self) -> Result<usize> {
        let count = self.u32()? as usize;
        if count > self.remaining() {
            return corrupt("a count exceeds the remaining data");
        }
        Ok(count)
    }

    fn bytes(&mut self) -> Result<&'a [u8]> {
        let len = self.u32()? as usize;
        self.take(len)
    }

    fn str(&mut self) -> Result<&'a str> {
        std::str::from_utf8(self.bytes()?).or_else(|_| corrupt("invalid UTF-8"))
    }

    fn string(&mut self) -> Result<String> {
        self.str().map(str::to_owned)
    }

    fn shared_str(&mut self) -> Result<Str> {
        self.str().map(Str::from)
    }

    fn opt<T>(&mut self, item: impl FnOnce(&mut Reader<'a>) -> Result<T>) -> Result<Option<T>> {
        if self.bool()? {
            item(self).map(Some)
        } else {
            Ok(None)
        }
    }

    fn list<T>(&mut self, mut item: impl FnMut(&mut Reader<'a>) -> Result<T>) -> Result<Vec<T>> {
        let count = self.count()?;
        let mut items = Vec::with_capacity(count);
        for _ in 0..count {
            items.push(item(self)?);
        }
        Ok(items)
    }

    fn opt_str(&mut self) -> Result<Option<Str>> {
        self.opt(Reader::shared_str)
    }

    fn opt_u32(&mut self) -> Result<Option<u32>> {
        self.opt(Reader::u32)
    }

    fn span(&mut self) -> Result<Span> {
        Ok(Span {
            start: self.u32()?,
            end: self.u32()?,
        })
    }

    fn boxed(&mut self) -> Result<Box<Node>> {
        self.node().map(Box::new)
    }

    /// An index to an object read before, or [`NEW`].
    fn index<T: Clone>(table: &[T], index: u32, what: &str) -> Result<T> {
        table
            .get(index as usize)
            .cloned()
            .map_or_else(|| corrupt(format!("unknown {what} {index}")), Ok)
    }

    // -- program --

    fn program(&mut self) -> Result<Program> {
        let mut modules = self.list(Reader::module)?;
        let main = self.u32()?;
        self.targets.push(Target::Module(main));
        let output = self.opt(|r| {
            Ok(OutputSpec {
                mime: r.string()?,
                properties: r.properties()?,
            })
        })?;
        let inputs = self.list(|r| {
            Ok(InputSpec {
                name: r.string()?,
                mime: r.opt(Reader::string)?,
                properties: r.properties()?,
                ty: r.opt(Reader::shared_type)?,
                uses: r.u32()?,
                declared: r.bool()?,
            })
        })?;
        let reads_metadata = self.bool()?;
        if self.remaining() != 0 {
            return corrupt("trailing data");
        }
        for target in &self.targets {
            let found = match *target {
                Target::Module(module) => modules.get(module as usize).is_some(),
                Target::Function(module, index) => modules
                    .get(module as usize)
                    .is_some_and(|module| module.functions.len() > index as usize),
                Target::Global(module, slot) => modules
                    .get(module as usize)
                    .is_some_and(|module| module.globals.len() > slot as usize),
            };
            if !found {
                return corrupt("a reference to a missing module, function or global");
            }
        }
        // Type references hold their targets weakly; the program keeps
        // every type it read alive.
        if let Some(module) = modules.get_mut(main as usize) {
            module.declared_types = std::mem::take(&mut self.types);
        }
        Ok(Program {
            modules,
            main,
            output,
            inputs,
            reads_metadata,
            warnings: Vec::new(),
        })
    }

    fn properties(&mut self) -> Result<Vec<(String, Value)>> {
        self.list(|r| Ok((r.string()?, r.value()?)))
    }

    fn module(&mut self) -> Result<CompiledModule> {
        let name = self.string()?;
        let globals = self.list(|r| {
            let name = r.shared_str()?;
            let kind = match r.u8()? {
                0 => GlobalKind::Var(r.template()?),
                1 => GlobalKind::Input(r.shared_str()?),
                tag => return corrupt(format!("unknown global kind {tag}")),
            };
            Ok(GlobalDef { name, kind })
        })?;
        let functions = self.list(|r| {
            Ok(FunctionDef {
                name: r.shared_str()?,
                overloads: r.list(Reader::template)?,
            })
        })?;
        let exports = self.exports()?;
        let main = self.opt(Reader::template)?;
        let declared_namespaces = self.list(|r| r.namespace().map(Arc::new))?;
        let source = self.opt(|r| {
            let text = r.str()?;
            let identifier = r.str()?;
            Ok(Arc::new(SourceText::new(text, identifier)))
        })?;
        Ok(CompiledModule {
            name,
            globals,
            functions,
            exports,
            main,
            declared_namespaces,
            source,
            probe_source: None,
            declared_types: Vec::new(),
        })
    }

    fn exports(&mut self) -> Result<Exports> {
        let indexes = |r: &mut Reader<'a>| -> Result<HashMap<String, u32>> {
            Ok(r.list(|r| Ok((r.string()?, r.u32()?)))?
                .into_iter()
                .collect())
        };
        let vars = indexes(self)?;
        let funs = indexes(self)?;
        let types = self
            .list(|r| Ok((r.string()?, r.shared_type()?)))?
            .into_iter()
            .collect();
        let namespaces = self
            .list(|r| Ok((r.string()?, Arc::new(r.namespace()?))))?
            .into_iter()
            .collect();
        let private = self.list(|r| r.string())?.into_iter().collect();
        Ok(Exports {
            vars,
            funs,
            types,
            namespaces,
            private,
        })
    }

    fn template(&mut self) -> Result<Arc<Template>> {
        let index = self.u32()?;
        if index != NEW {
            return Reader::index(&self.templates, index, "template");
        }
        let name = self.opt_str()?;
        let module = self.u32()?;
        self.targets.push(Target::Module(module));
        let params = self.list(|r| {
            Ok(ParamDef {
                name: r.shared_str()?,
                ty: r.opt(Reader::shared_type)?,
                default: r.opt(Reader::node)?,
            })
        })?;
        let ret = self.opt(Reader::shared_type)?;
        let checks_ret = self.bool()?;
        let is_var = self.bool()?;
        let frame_size = self.u32()?;
        if (params.len() as u64) > u64::from(frame_size) {
            return corrupt("a frame smaller than its parameters");
        }
        // Every slot after the parameters is bound by a node of the body,
        // which follows: a larger frame was not written by `to_bytes`, and
        // a call would allocate it whole.
        if u64::from(frame_size) - params.len() as u64 > self.remaining() as u64 {
            return corrupt("a frame larger than its body binds");
        }
        let body = self.node()?;
        let span = self.span()?;
        let template = Arc::new(Template {
            name,
            module,
            params,
            ret,
            checks_ret,
            is_var,
            frame_size,
            body,
            span,
            locals: Vec::new(),
        });
        self.templates.push(template.clone());
        Ok(template)
    }

    fn group(&mut self) -> Result<Arc<GroupDef>> {
        let index = self.u32()?;
        if index != NEW {
            return Reader::index(&self.groups, index, "function group");
        }
        let group = Arc::new(GroupDef::new(self.list(Reader::template)?));
        self.groups.push(group.clone());
        Ok(group)
    }

    fn builtin(&mut self) -> Result<BuiltinId> {
        let index = self.u32()?;
        if index != NEW {
            return Reader::index(&self.builtins, index, "builtin");
        }
        let module = self.str()?;
        let name = self.str()?;
        let Some(id) = registry().lookup(module, name) else {
            return Err(SerialError::Incompatible(format!(
                "this build has no builtin {module}::{name}"
            )));
        };
        self.builtins.push(id);
        Ok(id)
    }

    fn nodes(&mut self) -> Result<Vec<Node>> {
        self.list(Reader::node)
    }

    fn node(&mut self) -> Result<Node> {
        with_stack(|| self.node_inner())
    }

    fn node_inner(&mut self) -> Result<Node> {
        Ok(match self.u8()? {
            0 => Node::Const(self.value()?),
            1 => Node::Local(self.u32()?),
            2 => Node::Capture(self.u32()?),
            3 => {
                let module = self.u32()?;
                let slot = self.u32()?;
                self.targets.push(Target::Global(module, slot));
                Node::Global {
                    module,
                    slot,
                    span: self.span()?,
                }
            }
            4 => {
                let module = self.u32()?;
                let index = self.u32()?;
                self.targets.push(Target::Function(module, index));
                Node::ModuleFn { module, index }
            }
            5 => Node::GroupFn(self.u32()?),
            6 => Node::LocalGroupFn {
                slot: self.u32()?,
                index: self.u32()?,
            },
            7 => Node::Builtin(self.builtin()?),
            8 => Node::Interpolate(self.nodes()?, self.list(|r| r.span())?),
            9 => Node::Array(self.list(|r| {
                Ok(match r.u8()? {
                    0 => ArrayNode::Value(r.node()?),
                    1 => ArrayNode::Conditional {
                        value: r.node()?,
                        condition: r.node()?,
                    },
                    tag => return corrupt(format!("unknown array item {tag}")),
                })
            })?),
            10 => Node::Object(self.members()?),
            11 => Node::Not(self.boxed()?, self.span()?),
            12 => Node::Neg(self.boxed()?, self.span()?),
            13 => Node::Binary {
                op: binary_op(self.u8()?)?,
                left: self.boxed()?,
                right: self.boxed()?,
                span: self.span()?,
            },
            14 => Node::And(self.boxed()?, self.boxed()?, self.span()?),
            15 => Node::Or(self.boxed()?, self.boxed()?, self.span()?),
            16 => Node::Default(self.boxed()?, self.boxed()?),
            17 => Node::Call {
                callee: self.boxed()?,
                args: self.nodes()?,
                span: self.span()?,
            },
            18 => Node::CallBuiltin {
                id: self.builtin()?,
                args: self.nodes()?,
                span: self.span()?,
            },
            19 => {
                let module = self.u32()?;
                let index = self.u32()?;
                self.targets.push(Target::Function(module, index));
                Node::CallModuleFn {
                    module,
                    index,
                    args: self.nodes()?,
                    span: self.span()?,
                }
            }
            20 => Node::CallGroupFn {
                index: self.u32()?,
                args: self.nodes()?,
                span: self.span()?,
            },
            21 => Node::CallLocalGroupFn {
                slot: self.u32()?,
                index: self.u32()?,
                args: self.nodes()?,
                span: self.span()?,
            },
            22 => Node::Lambda {
                template: self.template()?,
                captures: self.nodes()?,
            },
            23 => Node::If {
                condition: self.boxed()?,
                then: self.boxed()?,
                otherwise: self.boxed()?,
                span: self.span()?,
            },
            24 => Node::Match {
                value: self.boxed()?,
                cases: self.list(|r| {
                    Ok(CaseNode {
                        pattern: r.pattern()?,
                        body: r.node()?,
                    })
                })?,
                span: self.span()?,
            },
            25 => Node::Block {
                steps: self.list(|r| {
                    Ok(match r.u8()? {
                        0 => Step::Set {
                            slot: r.u32()?,
                            value: r.node()?,
                        },
                        1 => Step::Group {
                            slot: r.u32()?,
                            group: r.group()?,
                            captures: r.nodes()?,
                        },
                        tag => return corrupt(format!("unknown step {tag}")),
                    })
                })?,
                body: self.boxed()?,
            },
            26 => Node::Select {
                target: self.boxed()?,
                selector: self.selector()?,
                modifier: match self.u8()? {
                    0 => SelectorModifier::None,
                    1 => SelectorModifier::Exists,
                    2 => SelectorModifier::Required,
                    tag => return corrupt(format!("unknown selector modifier {tag}")),
                },
                span: self.span()?,
            },
            27 => Node::Update {
                target: self.boxed()?,
                cases: self.list(Reader::update_case)?,
                span: self.span()?,
            },
            28 => Node::As {
                value: self.boxed()?,
                ty: self.shared_type()?,
                options: self.opt(Reader::node)?.map(AsOptions::new),
                span: self.span()?,
            },
            29 => Node::Is {
                value: self.boxed()?,
                ty: self.shared_type()?,
            },
            30 => Node::Metadata {
                value: self.boxed()?,
                metadata: self.boxed()?,
                span: self.span()?,
            },
            31 => Node::With {
                target: self.boxed()?,
                updates: self.list(|r| Ok((r.list(Reader::shared_str)?, r.node()?)))?,
                span: self.span()?,
            },
            32 => Node::Fail {
                message: self.string()?,
                span: self.span()?,
            },
            tag => return corrupt(format!("unknown node {tag}")),
        })
    }

    fn members(&mut self) -> Result<Vec<MemberNode>> {
        self.list(|r| {
            Ok(match r.u8()? {
                0 => {
                    let name = match r.u8()? {
                        0 => KeyNameNode::Static(Key::new(r.shared_str()?)),
                        1 => KeyNameNode::Dynamic(r.node()?),
                        tag => return corrupt(format!("unknown key name {tag}")),
                    };
                    let key = KeyNode {
                        name,
                        namespace: r.opt(|r| r.namespace().map(Arc::new))?,
                        attributes: r.members()?,
                        span: r.span()?,
                    };
                    MemberNode::Field {
                        key,
                        value: r.node()?,
                        condition: r.opt(Reader::node)?,
                    }
                }
                1 => MemberNode::Spread {
                    value: r.node()?,
                    condition: r.opt(Reader::node)?,
                    span: r.span()?,
                },
                tag => return corrupt(format!("unknown member {tag}")),
            })
        })
    }

    fn name_sel(&mut self) -> Result<NameSel> {
        Ok(NameSel {
            name: self.shared_str()?,
            namespace_uri: self.opt_str()?,
        })
    }

    fn selector(&mut self) -> Result<SelectorNode> {
        Ok(match self.u8()? {
            0 => SelectorNode::Field(self.name_sel()?),
            1 => SelectorNode::MultiField(self.name_sel()?),
            2 => SelectorNode::Descendants(self.name_sel()?),
            3 => SelectorNode::DescendantsMulti(self.name_sel()?),
            4 => SelectorNode::AllValues,
            5 => SelectorNode::AllDescendants,
            6 => SelectorNode::Attribute(self.opt(Reader::name_sel)?),
            7 => SelectorNode::MultiAttribute(self.opt(Reader::name_sel)?),
            8 => SelectorNode::KeyValue(self.opt(Reader::name_sel)?),
            9 => SelectorNode::Namespace,
            10 => SelectorNode::Metadata(self.opt_str()?),
            11 => SelectorNode::Index(self.boxed()?),
            12 => SelectorNode::MultiIndex(self.boxed()?),
            13 => SelectorNode::AttributeIndex(self.boxed()?),
            14 => SelectorNode::KeyValueIndex(self.boxed()?),
            15 => SelectorNode::Filter {
                slot: self.u32()?,
                condition: self.boxed()?,
            },
            tag => return corrupt(format!("unknown selector {tag}")),
        })
    }

    fn pattern(&mut self) -> Result<PatternNode> {
        with_stack(|| {
            Ok(match self.u8()? {
                0 => PatternNode::Literal {
                    slot: self.opt_u32()?,
                    value: self.node()?,
                },
                1 => PatternNode::Type {
                    slot: self.opt_u32()?,
                    ty: self.shared_type()?,
                },
                2 => PatternNode::Regex {
                    slot: self.opt_u32()?,
                    regex: self.node()?,
                },
                3 => PatternNode::Guard {
                    pattern: Box::new(self.pattern()?),
                    condition: self.node()?,
                },
                4 => PatternNode::ArrayHeadTail {
                    head: self.u32()?,
                    tail: self.u32()?,
                },
                5 => PatternNode::ObjectHeadTail {
                    key: self.u32()?,
                    value: self.u32()?,
                    tail: self.u32()?,
                },
                6 => PatternNode::Array(self.list(Reader::pattern)?),
                7 => PatternNode::Object(self.list(|r| Ok((r.shared_str()?, r.pattern()?)))?),
                8 => PatternNode::Bind(self.u32()?),
                9 => PatternNode::Wildcard,
                tag => return corrupt(format!("unknown pattern {tag}")),
            })
        })
    }

    fn update_case(&mut self) -> Result<UpdateCaseNode> {
        let path = self.list(|r| {
            Ok(match r.u8()? {
                0 => UpdateStepNode::Field(r.name_sel()?),
                1 => UpdateStepNode::Attribute(r.name_sel()?),
                2 => UpdateStepNode::Index(r.node()?),
                3 => UpdateStepNode::All,
                4 => UpdateStepNode::Filter {
                    slot: r.u32()?,
                    condition: r.node()?,
                },
                5 => UpdateStepNode::MultiField(r.name_sel()?),
                tag => return corrupt(format!("unknown update step {tag}")),
            })
        })?;
        Ok(UpdateCaseNode {
            path,
            create: self.bool()?,
            value_slot: self.u32()?,
            index_slot: self.opt_u32()?,
            condition: self.opt(Reader::node)?,
            value: self.node()?,
        })
    }

    // -- values --

    fn namespace(&mut self) -> Result<Namespace> {
        Ok(Namespace::new(self.shared_str()?, self.shared_str()?))
    }

    fn opt_namespace(&mut self) -> Result<Option<Arc<Namespace>>> {
        self.opt(|r| r.namespace().map(Arc::new))
    }

    fn number(&mut self) -> Result<Number> {
        let digits = num_bigint::BigInt::from_signed_bytes_le(self.bytes()?);
        let scale = self.i64()?;
        let number = Number::from_decimal(BigDecimal::new(digits, scale));
        Ok(match self.opt(Reader::str)? {
            Some(text) => Number::with_source_text(number, text),
            None => number,
        })
    }

    fn object(&mut self) -> Result<Object> {
        Ok(Object::from_entries(
            self.list(|r| Ok((r.key()?, r.value()?)))?,
        ))
    }

    fn key(&mut self) -> Result<Key> {
        Ok(Key::from_parts(
            self.shared_str()?,
            self.opt_namespace()?,
            self.opt(|r| r.attributes().map(Arc::new))?,
        ))
    }

    fn attributes(&mut self) -> Result<Attributes> {
        Ok(Attributes::from_entries(self.list(|r| {
            let name = r.shared_str()?;
            let namespace = r.opt_namespace()?;
            Ok((QName { name, namespace }, r.value()?))
        })?))
    }

    fn date(&mut self) -> Result<Date> {
        let year = i16::try_from(self.i32()?).or_else(|_| corrupt("invalid year"))?;
        let month = self.u8()? as i8;
        let day = self.u8()? as i8;
        Date::new(year, month, day).or_else(|_| corrupt("invalid date"))
    }

    fn time(&mut self) -> Result<LocalTime> {
        let hour = self.u8()? as i8;
        let minute = self.u8()? as i8;
        let second = self.u8()? as i8;
        let nanos = self.i32()?;
        LocalTime::new(hour, minute, second, nanos).or_else(|_| corrupt("invalid time"))
    }

    fn offset(&mut self) -> Result<Offset> {
        Offset::from_seconds(self.i32()?).or_else(|_| corrupt("invalid offset"))
    }

    fn time_zone(&mut self) -> Result<TimeZone> {
        match self.u8()? {
            0 => Ok(TimeZone::fixed(self.offset()?)),
            1 => {
                let name = self.str()?;
                if name == "UTC" {
                    return Ok(utc_region());
                }
                TimeZone::get(name).map_err(|_| {
                    SerialError::Incompatible(format!(
                        "this build does not know the time zone {name}"
                    ))
                })
            }
            tag => corrupt(format!("unknown time zone kind {tag}")),
        }
    }

    fn value(&mut self) -> Result<Value> {
        with_stack(|| self.value_inner())
    }

    fn value_inner(&mut self) -> Result<Value> {
        Ok(match self.u8()? {
            0 => Value::Null,
            1 => Value::Bool(self.bool()?),
            2 => Value::Number(self.number()?),
            3 => Value::String(self.shared_str()?),
            4 => Value::array(self.list(Reader::value)?),
            5 => Value::Object(self.object()?),
            6 => Value::Date(self.date()?),
            7 => Value::Time(OffsetTime {
                time: self.time()?,
                offset: self.offset()?,
            }),
            8 => Value::LocalTime(self.time()?),
            9 => {
                let seconds = self.i64()?;
                let nanos = self.i32()?;
                let timestamp = jiff::Timestamp::new(seconds, nanos)
                    .or_else(|_| corrupt("invalid timestamp"))?;
                let zone = self.time_zone()?;
                Value::datetime(timestamp.to_zoned(zone))
            }
            10 => Value::LocalDateTime(LocalDateTime::from_parts(self.date()?, self.time()?)),
            11 => Value::TimeZone(self.time_zone()?),
            12 => Value::Period(match self.u8()? {
                0 => Period::Date {
                    years: self.i32()?,
                    months: self.i32()?,
                    days: self.i32()?,
                },
                1 => Period::Duration {
                    seconds: self.i64()?,
                    nanos: self.i32()?,
                },
                2 => {
                    let years = self.i32()?;
                    let months = self.i32()?;
                    let days = self.i32()?;
                    let nanos = self.i64()?;
                    match Period::from_parts(years, months, days, i128::from(nanos)) {
                        Some(period) => period,
                        None => return corrupt("invalid combined period"),
                    }
                }
                tag => return corrupt(format!("unknown period kind {tag}")),
            }),
            13 => Value::binary(self.bytes()?.to_vec()),
            14 => {
                let source = self.shared_str()?;
                let pattern = self.str()?;
                let regex = lina_value::Pattern::new(pattern)
                    .or_else(|_| corrupt("invalid regular expression"))?;
                Value::Regex(Arc::new(RegexValue { source, regex }))
            }
            15 => Value::Range(Range {
                start: self.i64()?,
                end: self.i64()?,
            }),
            16 => Value::Key(Arc::new(self.key()?)),
            17 => Value::Namespace(Arc::new(self.namespace()?)),
            18 => Value::Uri(self.shared_str()?),
            19 => Value::Type(self.shared_type()?),
            20 => registry().function_value(self.builtin()?),
            21 => Value::Annotated(Arc::new(Annotated {
                value: self.value()?,
                metadata: self.object()?,
                attributes: self.opt(|r| r.attributes().map(Arc::new))?,
                namespace: self.opt_namespace()?,
                raw: self.opt(|r| Ok(Arc::from(r.bytes()?)))?,
            })),
            tag => return corrupt(format!("unknown value {tag}")),
        })
    }

    // -- types --

    fn shared_type(&mut self) -> Result<Arc<Type>> {
        let index = self.u32()?;
        if index != NEW {
            return Reader::index(&self.types, index, "type");
        }
        let ty = Arc::new(self.ty()?);
        self.types.push(ty.clone());
        Ok(ty)
    }

    fn boxed_type(&mut self) -> Result<Box<Type>> {
        self.ty().map(Box::new)
    }

    fn ty(&mut self) -> Result<Type> {
        with_stack(|| self.ty_inner())
    }

    fn ty_inner(&mut self) -> Result<Type> {
        Ok(match self.u8()? {
            0 => Type::Any,
            1 => Type::Nothing,
            2 => Type::Null,
            3 => Type::Boolean,
            4 => Type::Number,
            5 => Type::String,
            6 => Type::Key,
            7 => Type::Date,
            8 => Type::Time,
            9 => Type::LocalTime,
            10 => Type::DateTime,
            11 => Type::LocalDateTime,
            12 => Type::TimeZone,
            13 => Type::Period,
            14 => Type::Binary,
            15 => Type::Regex,
            16 => Type::Range,
            17 => Type::Namespace,
            18 => Type::Uri,
            19 => Type::Object(ObjectType {
                fields: self.list(Reader::field_type)?.into(),
                closed: self.bool()?,
                ordered: self.bool()?,
            }),
            20 => Type::Array(self.boxed_type()?),
            21 => Type::Function(FunctionType {
                params: self.list(|r| {
                    Ok(ParamType {
                        name: r.opt_str()?,
                        value: r.ty()?,
                        optional: r.bool()?,
                    })
                })?,
                result: self.opt(Reader::boxed_type)?,
            }),
            22 => Type::Type(self.boxed_type()?),
            23 => Type::Union(self.list(Reader::ty)?),
            24 => Type::Intersection(self.list(Reader::ty)?),
            25 => Type::Literal(self.value()?),
            26 => Type::Named {
                name: self.shared_str()?,
                target: self.boxed_type()?,
            },
            27 => Type::Parameter(self.shared_str()?),
            28 => Type::WithMetadata {
                ty: self.boxed_type()?,
                metadata: self.object()?,
            },
            29 => Type::Reference(self.reference()?),
            tag => return corrupt(format!("unknown type {tag}")),
        })
    }

    fn field_type(&mut self) -> Result<FieldType> {
        Ok(FieldType {
            name: self.opt_str()?,
            optional: self.bool()?,
            repeated: self.bool()?,
            value: self.ty()?,
            namespace: self.opt_namespace()?,
            attributes: self.list(Reader::field_type)?,
        })
    }

    fn reference(&mut self) -> Result<Arc<TypeReference>> {
        let index = self.u32()?;
        if index != NEW {
            return Reader::index(&self.references, index, "type reference");
        }
        let reference = Arc::new(TypeReference::new(self.shared_str()?));
        self.references.push(reference.clone());
        if let Some(target) = self.opt(Reader::shared_type)? {
            reference.set(&target);
        }
        Ok(reference)
    }
}

#[cfg(test)]
mod tests;
