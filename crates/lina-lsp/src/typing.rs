//! Static types for editor features: the compiler runs
//! with the checker's type recording on, and the types of the document's
//! expressions are then looked up by span.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use lina_runtime::check::record::{InferredTypes, record_types};
use lina_runtime::check::types::{display, members, union, widen};
use lina_tree::Span;
use lina_value::Type;
use tower_lsp::lsp_types::{CompletionItem, CompletionItemKind, Url};

/// The document a request is about, with the open documents and the
/// workspace roots it may import from.
#[derive(Clone)]
pub(crate) struct Workspace {
    pub uri: Url,
    pub roots: Arc<Vec<PathBuf>>,
    pub documents: Arc<HashMap<Url, String>>,
}

impl Workspace {
    /// A document with nothing else open and no workspace roots.
    #[cfg(test)]
    pub(crate) fn alone(uri: &str) -> Workspace {
        Workspace {
            uri: Url::parse(uri).expect("a URI"),
            roots: Arc::default(),
            documents: Arc::default(),
        }
    }

    /// The types of `text`, from the cache when the same text was
    /// analysed with the same open documents and roots moments ago.
    pub(crate) fn typing(&self, text: &str) -> Arc<Typing> {
        cache::typing(self, text)
    }

    /// The directory of the document, for relative imports.
    pub(crate) fn base_dir(&self) -> Option<PathBuf> {
        Some(self.uri.to_file_path().ok()?.parent()?.to_path_buf())
    }

    /// Whether a file exists or is open.
    pub(crate) fn exists(&self, path: &Path) -> bool {
        path.is_file()
            || self
                .documents
                .keys()
                .any(|uri| uri.to_file_path().ok().as_deref() == Some(path))
    }
}

/// Completion of the fields a selector can reach after the `.` at byte
/// `dot`; the cursor is at `offset`, after a partly typed name. The
/// expression before the dot is typed with the dot and the name removed,
/// so the text still parses.
pub(crate) fn member_completions(
    text: &str,
    dot: usize,
    offset: usize,
    workspace: &Workspace,
) -> Vec<CompletionItem> {
    let (Some(before), Some(after)) = (text.get(..dot), text.get(offset..)) else {
        return Vec::new();
    };
    let trimmed = before.trim_end();
    if trimmed.is_empty() {
        return Vec::new();
    }
    let edited = format!("{before}{after}");
    let typing = workspace.typing(&edited);
    let end = trimmed.len();
    let Some((_, ty)) = typing.innermost_ending_at(end - 1, end) else {
        return Vec::new();
    };
    selectable_members(ty)
        .into_iter()
        .map(|member| {
            let plain = member
                .name
                .bytes()
                .next()
                .is_some_and(|byte| byte.is_ascii_alphabetic() || byte == b'_')
                && member
                    .name
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_');
            CompletionItem {
                label: member.name.clone(),
                kind: Some(CompletionItemKind::FIELD),
                detail: Some(format!(
                    "{}{}",
                    if member.optional { "(optional) " } else { "" },
                    shown(&member.ty)
                )),
                insert_text: (!plain).then(|| format!("\"{}\"", member.name.replace('"', "\\\""))),
                ..CompletionItem::default()
            }
        })
        .collect()
}

/// A small cache of typing results.
///
/// Hover, completion, signature help and inlay hints each need the types of
/// the whole document, and an editor asks for several of them after every
/// keystroke; the type check compiles the document and every module it
/// imports. The cache keeps the last results by a hash of everything the
/// check reads that the server knows: the text, the document's
/// URI, the workspace roots and every open document. Module files on disk
/// are not part of the key, so entries also expire after a few seconds and
/// when the client reports saved or changed files. This is the "simpler
/// cache" alternative to a query engine such as salsa: the check of one
/// document is fast enough that recomputing the whole document on a real
/// change costs little, while repeated requests on unchanged text were the
/// waste.
pub(crate) mod cache {
    use std::collections::hash_map::DefaultHasher;
    use std::hash::{Hash, Hasher};
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::sync::{Arc, Mutex, PoisonError};
    use std::time::{Duration, Instant};

    use super::{Typing, Workspace};

    /// Results kept at once.
    const CAPACITY: usize = 16;
    /// How long a result is trusted while files on disk may change.
    const TTL: Duration = Duration::from_secs(5);

    struct Entry {
        key: u64,
        generation: u64,
        made: Instant,
        typing: Arc<Typing>,
    }

    static ENTRIES: Mutex<Vec<Entry>> = Mutex::new(Vec::new());
    static GENERATION: AtomicU64 = AtomicU64::new(0);
    /// Results computed and served from the cache, for tests.
    pub(crate) static COMPUTED: AtomicU64 = AtomicU64::new(0);

    /// Forgets every result: files on disk changed.
    pub(crate) fn invalidate() {
        GENERATION.fetch_add(1, Ordering::SeqCst);
    }

    fn key(workspace: &Workspace, text: &str) -> u64 {
        let mut hasher = DefaultHasher::new();
        text.hash(&mut hasher);
        workspace.uri.as_str().hash(&mut hasher);
        workspace.roots.hash(&mut hasher);
        let mut documents: Vec<(&str, &String)> = workspace
            .documents
            .iter()
            .filter(|(uri, _)| **uri != workspace.uri)
            .map(|(uri, text)| (uri.as_str(), text))
            .collect();
        documents.sort_unstable();
        documents.hash(&mut hasher);
        hasher.finish()
    }

    pub(super) fn typing(workspace: &Workspace, text: &str) -> Arc<Typing> {
        let key = key(workspace, text);
        let generation = GENERATION.load(Ordering::SeqCst);
        {
            let entries = ENTRIES.lock().unwrap_or_else(PoisonError::into_inner);
            if let Some(entry) = entries.iter().find(|entry| {
                entry.key == key && entry.generation == generation && entry.made.elapsed() < TTL
            }) {
                return entry.typing.clone();
            }
        }
        let typing = Arc::new(Typing::new(
            text,
            &workspace.uri,
            &workspace.roots,
            &workspace.documents,
        ));
        COMPUTED.fetch_add(1, Ordering::SeqCst);
        // A cancelled check stopped early; its types are incomplete.
        if !crate::cancel::checkpoint() {
            let mut entries = ENTRIES.lock().unwrap_or_else(PoisonError::into_inner);
            entries.retain(|entry| entry.key != key);
            if entries.len() >= CAPACITY {
                entries.remove(0);
            }
            entries.push(Entry {
                key,
                generation,
                made: Instant::now(),
                typing: typing.clone(),
            });
        }
        typing
    }
}

/// The inferred types of one document.
pub(crate) struct Typing {
    types: Option<InferredTypes>,
}

impl Typing {
    /// Compiles `text` as the document `uri`, reading the modules it
    /// imports from `documents` (open documents) or the module roots.
    pub(crate) fn new(
        text: &str,
        uri: &Url,
        roots: &[PathBuf],
        documents: &HashMap<Url, String>,
    ) -> Typing {
        let path = uri.to_file_path().ok();
        let overrides = documents
            .iter()
            .filter(|(other, _)| *other != uri)
            .filter_map(|(other, text)| Some((other.to_file_path().ok()?, text.clone())))
            .collect::<HashMap<_, _>>();
        let engine = crate::cancel::engine(module_roots(uri, roots)).with_file_overrides(overrides);
        let (_, runs) = record_types(|| engine.analyze(text, path.as_deref()));
        // The main module is checked last, after the modules it imports.
        let whole = Span::new(0, text.len());
        let types = runs.into_iter().rev().find(|run| run.module_span == whole);
        Typing { types }
    }

    /// The type of the expression with exactly this span, when the checker
    /// knows something about it.
    pub(crate) fn at(&self, span: Span) -> Option<&Type> {
        self.types.as_ref()?.at(span).filter(|ty| informative(ty))
    }

    /// The innermost typed expression that contains `offset` and ends at
    /// `end`.
    pub(crate) fn innermost_ending_at(&self, offset: usize, end: usize) -> Option<(Span, &Type)> {
        self.types
            .as_ref()?
            .exprs
            .iter()
            .filter(|(span, _)| {
                span.end as usize == end && (span.start as usize) <= offset && span.start < span.end
            })
            .min_by_key(|(span, _)| span.end - span.start)
            .map(|(span, ty)| (*span, ty))
            .filter(|(_, ty)| informative(ty))
    }
}

/// The directories modules are read from: the document's own, every
/// workspace root, the `src/main/resources` of Maven-style projects, and
/// the dependencies of the project (`lina.toml`) the document is in, as
/// `lina check` reads them.
pub(crate) fn module_roots(uri: &Url, roots: &[PathBuf]) -> Vec<PathBuf> {
    let mut module_roots: Vec<PathBuf> = Vec::new();
    let path = uri.to_file_path().ok();
    if let Some(dir) = path.as_ref().and_then(|path| path.parent()) {
        module_roots.push(dir.to_path_buf());
    }
    for root in roots {
        module_roots.push(root.clone());
        let resources = root.join("src").join("main").join("resources");
        if resources.is_dir() {
            module_roots.push(resources);
        }
    }
    // A project that is not fetched shows its error in `lina check`; its
    // imports are then reported as not found.
    if let Some(Ok(Some(project))) = path.as_deref().map(lina_packages::Project::find)
        && let Ok(dependencies) = project.module_roots()
    {
        module_roots.extend(dependencies);
    }
    module_roots
}

/// False for `Any`: the checker could not follow the expression.
fn informative(ty: &Type) -> bool {
    !matches!(&*ty.resolved(), Type::Any)
}

/// A type as hovers and inlay hints show it: literal types as their kind,
/// so `var rate = 2` is a `Number`.
pub(crate) fn shown(ty: &Type) -> String {
    display(&widened(ty, 0))
}

/// The type with every literal type replaced by its kind.
fn widened(ty: &Type, depth: usize) -> Type {
    if depth > 8 {
        return ty.clone();
    }
    match ty {
        Type::Literal(_) => widen(ty),
        Type::Array(item) => Type::Array(Box::new(widened(item, depth + 1))),
        Type::Union(items) => union(items.iter().map(|item| widened(item, depth + 1))),
        Type::Object(object) => {
            let mut object = object.clone();
            for field in object.fields.make_mut() {
                field.value = widened(&field.value, depth + 1);
            }
            Type::Object(object)
        }
        other => other.clone(),
    }
}

/// A field a selector can reach on a value of some type.
pub(crate) struct Member {
    pub name: String,
    pub ty: Type,
    pub optional: bool,
}

/// The fields `.name` selects on a value of type `ty`: the fields of its
/// object members, and of the items of its array members (a selector on
/// an array selects from every item).
pub(crate) fn selectable_members(ty: &Type) -> Vec<Member> {
    let mut found: Vec<Member> = Vec::new();
    collect_members(ty, &mut found, 0);
    found
}

fn collect_members(ty: &Type, found: &mut Vec<Member>, depth: usize) {
    if depth > 4 {
        return;
    }
    for member in members(ty) {
        match &*member.resolved() {
            Type::Object(object) => {
                for field in object.fields.iter() {
                    let Some(name) = &field.name else {
                        continue;
                    };
                    if let Some(known) = found.iter_mut().find(|known| *known.name == **name) {
                        if known.ty != field.value {
                            known.ty = union([known.ty.clone(), field.value.clone()]);
                        }
                        known.optional |= field.optional;
                        continue;
                    }
                    found.push(Member {
                        name: name.to_string(),
                        ty: field.value.clone(),
                        optional: field.optional,
                    });
                }
            }
            Type::Array(item) => collect_members(item, found, depth + 1),
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn typing(text: &str) -> Typing {
        let uri = Url::parse("file:///tmp/lina-lsp-typing/main.lina").unwrap();
        Typing::new(text, &uri, &[], &HashMap::new())
    }

    #[test]
    fn caches_types_until_something_they_read_changes() {
        let text = "%lina 0.1\nvar rate = 2\n---\n{ b: rate }";
        let mut workspace = Workspace::alone("file:///tmp/lina-lsp-typing/cached.lina");
        let first = workspace.typing(text);
        let again = workspace.typing(text);
        assert!(Arc::ptr_eq(&first, &again));
        // Another text, another open document, or changed files: new types.
        let edited = workspace.typing("%lina 0.1\n---\n1");
        assert!(!Arc::ptr_eq(&first, &edited));
        let mut documents = HashMap::new();
        documents.insert(
            Url::parse("file:///tmp/lina-lsp-typing/Other.lina").unwrap(),
            "%lina 0.1\nvar x = 1".to_owned(),
        );
        workspace.documents = Arc::new(documents);
        let other = workspace.typing(text);
        assert!(!Arc::ptr_eq(&first, &other));
        cache::invalidate();
        let fresh = workspace.typing(text);
        assert!(!Arc::ptr_eq(&other, &fresh));
        assert!(fresh.at(Span::new(0, 0)).is_none());
    }

    #[test]
    fn records_types() {
        let text = "%lina 0.1\ninput payload: { id: Number, tags: Array<String> }\nvar rate = 2\n---\n{ a: payload.tags, b: rate }";
        let typed = typing(text);
        let start = text.find("payload.tags").unwrap();
        let end = start + "payload.tags".len();
        let (_, ty) = typed.innermost_ending_at(start, end).expect("a type");
        assert_eq!(shown(ty), "Array<String>");
        let names: Vec<String> =
            selectable_members(typed.innermost_ending_at(start, start + 7).unwrap().1)
                .into_iter()
                .map(|member| member.name)
                .collect();
        assert_eq!(names, ["id", "tags"]);

        let text =
            "%lina 0.1\ninput payload: { id: Number }\nvar total = payload.id + 1\n---\ntotal";
        let typed = typing(text);
        let at = text.rfind("total").unwrap();
        let (_, ty) = typed.innermost_ending_at(at, text.len()).expect("a type");
        assert_eq!(shown(ty), "Number");

        let text = "%lina 0.1\nschema Order = { id: Number, customer: { name: String } } format application/json\ninput payload: Order\n---\npayload.customer";
        let typed = typing(text);
        let (_, ty) = typed
            .innermost_ending_at(text.len() - 1, text.len())
            .expect("a type");
        let names: Vec<String> = selectable_members(ty)
            .into_iter()
            .map(|member| member.name)
            .collect();
        assert_eq!(names, ["name"]);
    }
}
