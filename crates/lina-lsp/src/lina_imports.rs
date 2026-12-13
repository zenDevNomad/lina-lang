//! The modules a Lina document imports (`import util from "./util.lina"`):
//! their files and the names they export, for completion, navigation and
//! renaming. Only parsing is needed; analysis goes through the `lina`
//! facade.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use anyhow::{Result, anyhow};
use lina_ast::{ExprKind, Module, TypeExprKind};
use lina_diagnostics::Span;
use tower_lsp::lsp_types::CompletionItemKind;

/// What an imported module exports, with the spans of the declarations.
#[derive(Debug, Clone)]
pub(crate) struct ImportedModuleDefinitions {
    pub path: PathBuf,
    pub values: BTreeMap<String, Span>,
    /// Whether each value is a function, for completion.
    pub value_kinds: BTreeMap<String, CompletionItemKind>,
    pub types: BTreeMap<String, Span>,
    pub schemas: BTreeMap<String, Span>,
    pub default_value: Span,
}

/// The modules `path` imports, by import alias. `overrides` are the texts
/// of open documents, which win over the files.
pub(crate) fn imported_module_definitions(
    path: &Path,
    overrides: &BTreeMap<PathBuf, String>,
) -> Result<BTreeMap<String, ImportedModuleDefinitions>> {
    let entry_path = normalize_path(path)?;
    let source = read_source(&entry_path, overrides)?;
    let parsed = lina_parser::parse(&source);
    let mut definitions = BTreeMap::new();
    for import in &parsed.module.imports {
        let Ok(import_path) = resolve_import_path(&entry_path, &import.path) else {
            continue;
        };
        let Ok(import_source) = read_source(&import_path, overrides) else {
            continue;
        };
        let import_parsed = lina_parser::parse(&import_source);
        let definitions_of_import = module_definitions(import_path, &import_parsed.module);
        definitions.insert(import.name.clone(), definitions_of_import);
    }
    Ok(definitions)
}

pub(crate) fn normalize_path(path: &Path) -> Result<PathBuf> {
    let absolute = if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir()?.join(path)
    };
    Ok(std::fs::canonicalize(&absolute).unwrap_or(absolute))
}

pub(crate) fn resolve_import_path(base_file: &Path, raw_path: &str) -> Result<PathBuf> {
    let base_dir = base_file
        .parent()
        .ok_or_else(|| anyhow!("cannot resolve import for {}", base_file.display()))?;
    normalize_path(&base_dir.join(raw_path))
}

fn read_source(path: &Path, overrides: &BTreeMap<PathBuf, String>) -> Result<String> {
    if let Some(source) = overrides
        .iter()
        .find(|(candidate, _)| normalize_path(candidate).ok().as_deref() == Some(path))
        .map(|(_, source)| source)
    {
        return Ok(source.clone());
    }
    read_module_file(path).ok_or_else(|| anyhow!("cannot read {}", path.display()))
}

/// The text of a module file that an import or a symbol names, for
/// navigation and completion: only a regular file of at most
/// [`crate::MAX_ANALYZED_BYTES`] in UTF-8. A document may name any path,
/// so a device such as `/dev/zero` or a FIFO is never opened, and a larger
/// file is not read.
pub(crate) fn read_module_file(path: &Path) -> Option<String> {
    lina::read_module_source(path, crate::MAX_ANALYZED_BYTES as u64)
}

/// A module's exports: with explicit `export`s only those, else everything.
fn module_definitions(path: PathBuf, module: &Module) -> ImportedModuleDefinitions {
    let explicit_vars = module.vars.iter().any(|var| var.exported);
    let explicit_types = module.types.iter().any(|alias| alias.exported);
    let explicit_schemas = module.schemas.iter().any(|schema| schema.exported);

    let vars: Vec<_> = module
        .vars
        .iter()
        .filter(|var| !explicit_vars || var.exported)
        .collect();
    let value_kinds = vars
        .iter()
        .map(|var| {
            let function = matches!(var.value.kind, ExprKind::Lambda(_))
                || var
                    .annotation
                    .as_ref()
                    .is_some_and(|ty| matches!(ty.kind, TypeExprKind::Function { .. }));
            let kind = if function {
                CompletionItemKind::FUNCTION
            } else {
                CompletionItemKind::VARIABLE
            };
            (var.name.clone(), kind)
        })
        .collect();
    ImportedModuleDefinitions {
        path,
        values: vars
            .iter()
            .map(|var| (var.name.clone(), var.span))
            .collect(),
        value_kinds,
        types: module
            .types
            .iter()
            .filter(|alias| !explicit_types || alias.exported)
            .map(|alias| (alias.name.clone(), alias.span))
            .collect(),
        schemas: module
            .schemas
            .iter()
            .filter(|schema| !explicit_schemas || schema.exported)
            .map(|schema| (schema.name.clone(), schema.span))
            .collect(),
        default_value: module
            .body
            .as_ref()
            .map_or(Span::new(0, 0), |body| body.span),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_only_regular_files_of_bounded_size() {
        let dir = std::env::temp_dir().join(format!("lina-lsp-imports-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let module = dir.join("util.lina");
        std::fs::write(&module, "%lina 0.1\nvar a = 1\n").unwrap();
        assert_eq!(
            read_module_file(&module).as_deref(),
            Some("%lina 0.1\nvar a = 1\n")
        );
        assert_eq!(read_module_file(&dir), None);
        let large = dir.join("large.lina");
        std::fs::write(&large, vec![b' '; crate::MAX_ANALYZED_BYTES + 1]).unwrap();
        assert_eq!(read_module_file(&large), None);
        // A device never ends; reading it would take all memory.
        #[cfg(unix)]
        {
            assert_eq!(read_module_file(Path::new("/dev/zero")), None);
            let main = dir.join("main.lina");
            std::fs::write(
                &main,
                "%lina 0.1\nimport z from \"/dev/zero\"\nimport u from \"./util.lina\"\n---\nu.a",
            )
            .unwrap();
            let definitions = imported_module_definitions(&main, &BTreeMap::new()).unwrap();
            assert!(definitions.contains_key("u") && !definitions.contains_key("z"));
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
