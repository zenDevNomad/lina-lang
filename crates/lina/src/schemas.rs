//! External schemas of Lina modules (`schema Customer from
//! "./customer.schema.json" format application/json`), read with
//! `lina-schema` before the module is compiled.

use std::path::{Path, PathBuf};

use lina_tree::{Directive, Ident, Module, Span, TypeDecl};

use crate::sandbox::Denied;

/// A schema that could not be read, at its declaration.
#[derive(Debug)]
pub(crate) struct SchemaFailure {
    pub message: String,
    pub span: Span,
}

/// Replaces the type of every `schema … from "…"` declaration with the
/// schema's type and declares the types its `$ref`s refer to. A relative
/// path is looked up in `bases` in order (the script's directory, then the
/// module roots), and read from the first that has the file; a file no
/// base has is reported against the first. `read` reads files within the
/// directories the script may read ([`crate::sandbox`]), so the lookup
/// never tells whether a file outside them exists.
pub(crate) fn resolve(
    module: &mut Module,
    bases: &[PathBuf],
    read: &dyn Fn(&Path) -> Result<Vec<u8>, Denied>,
) -> Result<(), SchemaFailure> {
    let reader = |path: &Path| {
        read(path).map_err(|denied| match denied {
            Denied::Outside => lina_schema::Unread::Outside,
            Denied::Missing => lina_schema::Unread::Missing,
            Denied::TooLarge(limit) => {
                lina_schema::Unread::Failed(format!("it is larger than {limit} bytes"))
            }
            Denied::Unreadable(error) => lina_schema::Unread::Failed(error.to_string()),
        })
    };
    let mut definitions = Vec::new();
    for directive in &mut module.directives {
        let Directive::Type(decl) = directive else {
            continue;
        };
        let Some(source) = decl.source.take() else {
            continue;
        };
        let file = source.split('#').next().unwrap_or_default();
        let base_dir = bases
            .iter()
            // Through the sandbox, never the file system directly: a base is
            // skipped when the file is missing there or outside what may be read.
            .find(|base| {
                !matches!(
                    read(&base.join(file)),
                    Err(Denied::Missing | Denied::Outside)
                )
            })
            .or(bases.first())
            .map_or(Path::new(""), PathBuf::as_path);
        let schema = lina_schema::load(
            &decl.name.name,
            &source,
            base_dir,
            &reader,
            lina_schema::Limits::default(),
        )
        .map_err(|error| SchemaFailure {
            message: format!("cannot read the schema `{}`: {error}", decl.name.name),
            span: decl.span,
        })?;
        decl.ty = schema.root;
        for definition in schema.definitions {
            definitions.push(Directive::Type(TypeDecl {
                name: Ident::new(definition.name, decl.name.span),
                type_params: Vec::new(),
                ty: definition.ty,
                exported: false,
                source: None,
                span: decl.span,
            }));
        }
    }
    module.directives.extend(definitions);
    Ok(())
}
