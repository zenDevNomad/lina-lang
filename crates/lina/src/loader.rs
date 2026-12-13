//! Module loading: bundled standard library modules, modules a host
//! resolves ([`ModuleResolver`]), and files under configured roots, all
//! limited by an optional allow-list of module names.
//!
//! A module path `a::b::C` is the file `a/b/C.lina` under one of the
//! roots. A quoted path such as `"./util.lina"`
//! is relative to the importing script. Every file is read inside a root
//! or the script's directory by the rules of [`crate::sandbox`]; anything
//! else is reported as an error, so scripts cannot read arbitrary files.

use std::path::{Path, PathBuf};

use lina_runtime::{LoadError, ModuleLoader};
use lina_schema::normalize;

use crate::sandbox::Denied;
use lina_tree::{Module, ModulePath};

/// Finds the source of modules that scripts import by name, for hosts that
/// keep modules somewhere other than the file system: a database, a jar's
/// classpath, a configuration service.
pub trait ModuleResolver: Send + Sync {
    /// The source of the module `path` (`acme::billing::Fees`), or `None`
    /// when the resolver does not have it and the next place should be
    /// searched. An `Err` fails the import with that message.
    fn resolve(&self, path: &str) -> Result<Option<ResolvedModule>, String>;
}

/// A module's source, as a [`ModuleResolver`] finds it.
#[derive(Clone, Debug)]
pub struct ResolvedModule {
    pub source: String,
}

impl ResolvedModule {
    pub fn new(source: impl Into<String>) -> ResolvedModule {
        ResolvedModule {
            source: source.into(),
        }
    }
}

/// A [`ModuleResolver`] that asks a function, as a host's callback.
pub struct CallbackResolver<F>(pub F);

impl<F> ModuleResolver for CallbackResolver<F>
where
    F: Fn(&str) -> Option<String> + Send + Sync,
{
    fn resolve(&self, path: &str) -> Result<Option<ResolvedModule>, String> {
        Ok((self.0)(path).map(ResolvedModule::new))
    }
}

/// Which modules scripts may import, by name: `acme::billing::Fees` allows
/// that module, `acme::*` every module under `acme`. The standard
/// library (`lina::…`) is always allowed.
#[derive(Clone, Debug, Default)]
pub struct ModuleAllowList {
    patterns: Vec<String>,
}

impl ModuleAllowList {
    pub fn new(patterns: impl IntoIterator<Item = impl Into<String>>) -> ModuleAllowList {
        ModuleAllowList {
            patterns: patterns.into_iter().map(Into::into).collect(),
        }
    }

    /// Whether the module `path` (`a::b::C`) may be imported.
    pub fn allows(&self, path: &str) -> bool {
        if path.starts_with("lina::") {
            return true;
        }
        self.patterns
            .iter()
            .any(|pattern| match pattern.strip_suffix("::*") {
                Some(prefix) => path
                    .strip_prefix(prefix)
                    .is_some_and(|rest| rest.starts_with("::")),
                None => pattern == path,
            })
    }
}

/// Standard library modules written in Lina, compiled from source.
pub struct ModuleSource {
    pub path: &'static str,
    pub source: &'static str,
}

/// Bundled modules, keyed by their `::` path. A bundled module may share its
/// path with native builtins; an import sees both.
const BUNDLED: &[ModuleSource] = &[ModuleSource {
    path: "lina::util::Tree",
    source: include_str!("../stdlib/lina/util/Tree.lina"),
}];

/// The source of a bundled standard library module, such as
/// `lina::util::Tree`.
pub fn bundled_module_source(path: &str) -> Option<&'static str> {
    BUNDLED
        .iter()
        .find(|module| module.path == path)
        .map(|module| module.source)
}

/// Reads a regular UTF-8 module for editor navigation. The same file
/// checks as imports apply to the opened handle, including the byte limit.
pub fn read_module_source(path: &Path, max_bytes: u64) -> Option<String> {
    let parent = path.parent()?;
    let dir = if parent.as_os_str().is_empty() {
        Path::new(".")
    } else {
        parent
    };
    let bytes = crate::sandbox::read(dir, Path::new(path.file_name()?), Some(max_bytes)).ok()?;
    String::from_utf8(bytes).ok()
}

/// Loads modules from the file system, confined to a set of roots.
#[derive(Clone, Debug)]
pub struct FileLoader {
    roots: Vec<PathBuf>,
    base_dir: Option<PathBuf>,
    /// Texts that replace files, such as the unsaved documents of an
    /// editor, by canonical path.
    overrides: std::sync::Arc<std::collections::HashMap<PathBuf, String>>,
    /// The text of each module loaded, by its import path, for probes.
    texts: ModuleTexts,
}

/// Module texts by import path, shared by clones of a loader. Each
/// compilation has its own (see [`EngineLoader::for_compilation`]): an
/// import path such as `./util.lina` or `acme::Fees` can stand for
/// different texts in compilations that share an engine.
#[derive(Clone, Debug, Default)]
struct ModuleTexts(
    std::sync::Arc<std::sync::Mutex<std::collections::HashMap<String, LoadedSource>>>,
);

#[derive(Clone, Debug)]
struct LoadedSource {
    text: std::sync::Arc<str>,
    directory: Option<PathBuf>,
}

impl ModuleTexts {
    fn parse(
        &self,
        path: &ModulePath,
        text: &str,
        directory: Option<&Path>,
    ) -> Result<Module, LoadError> {
        self.0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .insert(
                path.display(),
                LoadedSource {
                    text: text.into(),
                    directory: directory.map(Path::to_owned),
                },
            );
        let parsed = crate::parse(text);
        if let Some(error) = parsed.errors.first() {
            return Err(syntax_error(path, error));
        }
        Ok(parsed.module)
    }

    fn get(&self, name: &str) -> Option<LoadedSource> {
        self.0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .get(name)
            .cloned()
    }
}

impl FileLoader {
    pub fn new(roots: Vec<PathBuf>) -> FileLoader {
        FileLoader {
            roots: roots.into_iter().map(|root| absolute_dir(&root)).collect(),
            base_dir: None,
            overrides: Default::default(),
            texts: ModuleTexts::default(),
        }
    }

    fn with_overrides(&self, overrides: &std::collections::HashMap<PathBuf, String>) -> FileLoader {
        FileLoader {
            overrides: std::sync::Arc::new(
                overrides
                    .iter()
                    .map(|(path, text)| {
                        (
                            path.canonicalize().unwrap_or_else(|_| path.clone()),
                            text.clone(),
                        )
                    })
                    .collect(),
            ),
            ..self.clone()
        }
    }

    fn with_base_dir(&self, base_dir: PathBuf) -> FileLoader {
        FileLoader {
            roots: self.roots.clone(),
            base_dir: Some(absolute_dir(&base_dir)),
            overrides: self.overrides.clone(),
            texts: self.texts.clone(),
        }
    }

    fn candidates(&self, path: &ModulePath) -> Vec<PathBuf> {
        if path.is_file {
            let relative = PathBuf::from(path.segments.join("/"));
            let base = self
                .base_dir
                .clone()
                .or_else(|| self.roots.first().cloned())
                .unwrap_or_default();
            return vec![base.join(relative)];
        }
        let relative: PathBuf = path.segments.iter().collect();
        self.roots
            .iter()
            .map(|root| root.join(&relative).with_extension("lina"))
            .collect()
    }

    fn load(&self, path: &ModulePath) -> Result<Option<Module>, LoadError> {
        let outside = || -> LoadError {
            format!(
                "the module `{}` resolves outside the allowed module directories",
                path.display()
            )
            .into()
        };
        let dirs = self.directories();
        for candidate in self.candidates(path) {
            let Some((dir, relative)) = crate::sandbox::locate(&dirs, &candidate) else {
                return Err(outside());
            };
            let bytes = match crate::sandbox::read(dir, &relative, None) {
                Ok(bytes) => bytes,
                Err(Denied::Missing) => continue,
                Err(Denied::Outside) => return Err(outside()),
                Err(Denied::TooLarge(_)) => unreachable!("module files have no size limit"),
                Err(Denied::Unreadable(error)) => {
                    return Err(format!("cannot read module `{}`: {error}", path.display()).into());
                }
            };
            let file = dir.join(&relative);
            let resolved = file.canonicalize().unwrap_or(file);
            let source = match self.overrides.get(&resolved) {
                Some(text) => text.clone(),
                None => String::from_utf8(bytes).map_err(|_| {
                    format!(
                        "cannot read module `{}`: the file is not valid UTF-8",
                        path.display()
                    )
                })?,
            };
            let base = resolved.parent().map(Path::to_path_buf).unwrap_or_default();
            let mut module = self.texts.parse(path, &source, Some(&base))?;
            let bases: Vec<PathBuf> = std::iter::once(base).chain(self.roots.clone()).collect();
            crate::schemas::resolve(&mut module, &bases, &|file| self.read_file(file))
                .map_err(|failure| format!("module `{}`: {}", path.display(), failure.message))?;
            return Ok(Some(module));
        }
        Ok(None)
    }

    /// The directories files may be read from: the script's directory
    /// first, then the roots.
    fn directories(&self) -> Vec<PathBuf> {
        self.base_dir
            .iter()
            .chain(self.roots.iter())
            .cloned()
            .collect()
    }

    /// The bytes of a file a script names by an absolute path, such as an
    /// external schema, if it is inside a root or the script's directory
    /// (see [`crate::sandbox`]).
    pub(crate) fn read_file(&self, path: &Path) -> Result<Vec<u8>, Denied> {
        let dirs = self.directories();
        let (dir, relative) = crate::sandbox::locate(&dirs, path).ok_or(Denied::Outside)?;
        crate::sandbox::read(dir, &relative, Some(lina_formats::MAX_RESOURCE_SIZE as u64))
    }
}

/// A syntax error of an imported module, located in the module.
fn syntax_error(path: &ModulePath, error: &lina_tree::SyntaxError) -> LoadError {
    LoadError {
        message: format!(
            "module `{}` has {}: {}",
            path.display(),
            if error.code.is_some() {
                "an error"
            } else {
                "a syntax error"
            },
            error.message
        ),
        span: Some(error.span),
    }
}

/// `dir` as an absolute, canonical directory. The directory of a script
/// given as a bare file name (`main.lina`) is the empty path, which means
/// the current directory; it must not stay empty, because every path
/// starts with the empty path.
pub(crate) fn absolute_dir(dir: &Path) -> PathBuf {
    let dir = if dir.as_os_str().is_empty() {
        Path::new(".")
    } else {
        dir
    };
    if let Ok(canonical) = dir.canonicalize() {
        return canonical;
    }
    if dir.is_absolute() {
        return normalize(dir);
    }
    match std::env::current_dir() {
        Ok(cwd) => normalize(&cwd.join(dir)),
        Err(_) => dir.to_path_buf(),
    }
}

/// The loader an engine uses: bundled modules first, then in-memory
/// modules, the host's resolvers and files, within the allow-list.
#[derive(Clone)]
pub(crate) struct EngineLoader {
    files: Option<FileLoader>,
    /// Optional in-memory module root, shared across compilations.
    memory: Option<crate::MemoryFiles>,
    /// Directory of the main script inside the in-memory root.
    memory_dir: PathBuf,
    /// The host's resolvers, asked in order.
    resolvers: Vec<std::sync::Arc<dyn ModuleResolver>>,
    /// When set, only these modules may be imported.
    allowed: Option<ModuleAllowList>,
    /// The texts of in-memory and resolved modules, for probes.
    texts: ModuleTexts,
}

impl EngineLoader {
    pub(crate) fn new(files: Option<FileLoader>) -> EngineLoader {
        EngineLoader {
            files,
            memory: None,
            memory_dir: PathBuf::new(),
            resolvers: Vec::new(),
            allowed: None,
            texts: ModuleTexts::default(),
        }
    }

    pub(crate) fn with_files(files: crate::MemoryFiles) -> EngineLoader {
        EngineLoader {
            memory: Some(files),
            ..Self::new(None)
        }
    }

    pub(crate) fn memory_dir(&self) -> Option<&Path> {
        self.memory.as_ref().map(|_| self.memory_dir.as_path())
    }

    /// Only a name in the supplied map gives source text a directory.
    /// A diagnostic name alone never grants access to the file system.
    pub(crate) fn for_memory_script(&self, name: &str) -> Option<Self> {
        let path = Path::new(name.trim_start_matches('/'));
        let dir = path.parent().filter(|dir| !dir.as_os_str().is_empty())?;
        crate::resources::memory_file(self.memory.as_ref()?, path).ok()?;
        Some(Self {
            memory_dir: normalize(dir),
            ..self.clone()
        })
    }

    fn loaded(&self, name: &str) -> Option<LoadedSource> {
        self.texts
            .get(name)
            .or_else(|| self.files.as_ref()?.texts.get(name))
    }

    /// The same loader with module texts of its own, for one compilation.
    /// A program keeps the texts of the modules it imports, to locate its
    /// errors in them; other compilations with the engine, also at the
    /// same time, cannot change them.
    pub(crate) fn for_compilation(&self) -> EngineLoader {
        EngineLoader {
            files: self.files.as_ref().map(|files| FileLoader {
                texts: ModuleTexts::default(),
                ..files.clone()
            }),
            texts: ModuleTexts::default(),
            ..self.clone()
        }
    }

    /// The same loader asking `resolver` too, after the resolvers it has.
    pub(crate) fn with_resolver(
        &self,
        resolver: std::sync::Arc<dyn ModuleResolver>,
    ) -> EngineLoader {
        let mut loader = self.clone();
        loader.resolvers.push(resolver);
        loader
    }

    /// The same loader allowing only the modules `allowed` allows.
    pub(crate) fn with_allow_list(&self, allowed: ModuleAllowList) -> EngineLoader {
        EngineLoader {
            allowed: Some(allowed),
            ..self.clone()
        }
    }

    /// The same loader with `overrides` in place of the files they name.
    pub(crate) fn with_overrides(
        &self,
        overrides: &std::collections::HashMap<PathBuf, String>,
    ) -> EngineLoader {
        EngineLoader {
            files: Some(match &self.files {
                Some(files) => files.with_overrides(overrides),
                None => FileLoader::new(Vec::new()).with_overrides(overrides),
            }),
            ..self.clone()
        }
    }

    /// The bytes of a file a script names, such as an external schema: it
    /// must be inside the module roots or the script's directory.
    pub(crate) fn read_file(&self, path: &Path) -> Result<Vec<u8>, Denied> {
        if let Some(memory) = &self.memory
            && !path.is_absolute()
        {
            return crate::resources::memory_resource(memory, path);
        }
        match &self.files {
            Some(files) => files.read_file(path),
            None => Err(Denied::Outside),
        }
    }

    /// The directories files may be read from: the script's directory
    /// first, then the module roots.
    pub(crate) fn directories(&self) -> Vec<PathBuf> {
        self.files
            .as_ref()
            .map(FileLoader::directories)
            .unwrap_or_default()
    }

    /// A loader that resolves relative file imports against `dir`. Without
    /// configured roots, the script's own directory becomes the only root.
    pub(crate) fn with_base_dir(&self, dir: PathBuf) -> EngineLoader {
        let files = match &self.files {
            Some(files) => files.with_base_dir(dir),
            None => FileLoader::new(vec![dir.clone()]).with_base_dir(dir),
        };
        EngineLoader {
            files: Some(files),
            ..self.clone()
        }
    }
}

impl ModuleLoader for EngineLoader {
    fn source(&self, path: &ModulePath) -> Option<std::sync::Arc<str>> {
        self.loaded(&path.display()).map(|source| source.text)
    }

    fn relative_import(&self, importer: Option<&str>, path: &ModulePath) -> Option<ModulePath> {
        let dir = match importer {
            Some(name) => self.loaded(name)?.directory?,
            None => self.memory_dir.clone(),
        };
        let main_dir = if dir.is_absolute() {
            let files = self.files.as_ref()?;
            files
                .base_dir
                .as_ref()
                .or_else(|| files.roots.first())?
                .as_path()
        } else {
            // In-memory paths are always looked up from the virtual root.
            Path::new("")
        };
        let written = PathBuf::from(path.display());
        if dir == main_dir || written.is_absolute() {
            return None;
        }
        let target = normalize(&dir.join(&written));
        let relative = lina_schema::relative_path(main_dir, &target);
        let rebased =
            if target.has_root() && target.components().next() != main_dir.components().next() {
                // Another drive: no relative path leads there.
                target.to_string_lossy().into_owned()
            } else if relative.starts_with("..") {
                relative
            } else {
                format!("./{relative}")
            };
        Some(ModulePath {
            segments: vec![rebased],
            ..path.clone()
        })
    }

    fn load(&self, path: &ModulePath) -> Result<Option<Module>, LoadError> {
        if !path.is_file
            && let Some(allowed) = &self.allowed
            && !allowed.allows(&path.segments.join("::"))
        {
            return Err(format!(
                "the module `{}` is not on the engine's list of allowed modules",
                path.display()
            )
            .into());
        }
        if path.is_file && self.allowed.is_some() {
            return Err(format!(
                "importing the file `{}` is not allowed: the engine allows only listed modules",
                path.display()
            )
            .into());
        }
        if !path.is_file {
            let key = path.segments.join("::");
            if let Some(bundled) = BUNDLED.iter().find(|module| module.path == key) {
                let parsed = crate::parse(bundled.source);
                if let Some(error) = parsed.errors.first() {
                    return Err(format!(
                        "bundled module `{key}` does not parse: {}",
                        error.message
                    )
                    .into());
                }
                return Ok(Some(parsed.module));
            }
            // Builtin native modules need no file.
            if path.segments.first().map(String::as_str) == Some("lina")
                && lina_runtime::registry().has_module(&key)
            {
                return Ok(None);
            }
        }
        if let Some(memory) = &self.memory {
            let file = if path.is_file {
                PathBuf::from(path.segments.join("/"))
            } else {
                PathBuf::from(path.segments.join("/")).with_extension("lina")
            };
            match crate::resources::memory_file(memory, &file) {
                Ok(bytes) => {
                    let source = std::str::from_utf8(bytes).map_err(|_| {
                        format!(
                            "cannot read module `{}`: the file is not valid UTF-8",
                            path.display()
                        )
                    })?;
                    let file = normalize(&file);
                    let base = file.parent().unwrap_or(Path::new(""));
                    let mut module = self.texts.parse(path, source, Some(base))?;
                    let bases = [base.to_path_buf(), PathBuf::new()];
                    crate::schemas::resolve(&mut module, &bases, &|file| {
                        crate::resources::memory_resource(memory, file)
                    })
                    .map_err(|failure| {
                        format!("module `{}`: {}", path.display(), failure.message)
                    })?;
                    return Ok(Some(module));
                }
                Err(Denied::Missing) => {}
                Err(_) => {
                    return Err(format!(
                        "the module `{}` resolves outside the allowed module directories",
                        path.display()
                    )
                    .into());
                }
            }
        }
        if !path.is_file {
            let key = path.segments.join("::");
            for resolver in &self.resolvers {
                let Some(found) = resolver.resolve(&key)? else {
                    continue;
                };
                return self.texts.parse(path, &found.source, None).map(Some);
            }
        }
        match &self.files {
            Some(files) => files.load(path),
            None => Ok(None),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bundled_modules_parse() {
        for module in BUNDLED {
            let parsed = crate::parse(module.source);
            assert!(
                parsed.errors.is_empty(),
                "{}: {:?}",
                module.path,
                parsed.errors.first().map(|error| &error.message)
            );
        }
    }

    #[test]
    fn rejects_paths_outside_the_roots() {
        let dir = std::env::temp_dir().join(format!("lina-loader-{}", std::process::id()));
        let inner = dir.join("modules");
        std::fs::create_dir_all(&inner).unwrap();
        std::fs::write(dir.join("secret.lina"), "---\n\"secret\"").unwrap();
        let loader = FileLoader::new(vec![inner.clone()]);
        let escape = ModulePath {
            segments: vec!["../secret.lina".to_owned()],
            is_file: true,
            span: Default::default(),
        };
        let result = loader.load(&escape);
        std::fs::remove_dir_all(&dir).unwrap();
        assert!(result.unwrap_err().message.contains("outside"));
    }

    #[test]
    fn an_empty_base_dir_is_the_current_directory() {
        let cwd = std::env::current_dir().unwrap().canonicalize().unwrap();
        let loader = FileLoader::new(Vec::new()).with_base_dir(PathBuf::new());
        assert_eq!(loader.base_dir.as_deref(), Some(cwd.as_path()));
        let dirs = loader.directories();
        let inside = |path: &str| crate::sandbox::locate(&dirs, Path::new(path)).is_some();
        assert!(!inside("/etc/hosts"));
        assert!(!inside("relative/path"));
        assert!(inside(&cwd.join("module.lina").to_string_lossy()));
        let rooted = FileLoader::new(vec![PathBuf::new()]).directories();
        assert!(crate::sandbox::locate(&rooted, Path::new("/etc/hosts")).is_none());
    }
}
