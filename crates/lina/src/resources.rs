//! Where the resources formats name are read from: flat file schemas
//! (`schemaPath`), Avro schemas (`schemaUrl`) and Protobuf descriptor sets
//! (`descriptorUrl`).
//!
//! A name may start with `classpath://` or `classpath:`; the rest is a
//! relative path. It is looked up in the script's directory and then in the
//! module roots, and, as for modules, is read inside one of them
//! ([`crate::sandbox`]). Host-supplied files in memory are searched last.

use std::path::{Component, Path, PathBuf};

use lina_formats::{FormatError, MAX_RESOURCE_SIZE, ResourceLoader};

use crate::sandbox::{self, Denied};

/// The relative path a resource name stands for, or `None` for absolute
/// paths, URLs of other schemes and paths that climb out with `..`.
pub(crate) fn relative(name: &str) -> Option<PathBuf> {
    let path = name
        .strip_prefix("classpath://")
        .or_else(|| name.strip_prefix("classpath:"))
        .unwrap_or(name)
        .trim_start_matches('/');
    if path.is_empty() || path.contains("://") {
        return None;
    }
    let relative = Path::new(path);
    relative
        .components()
        .all(|part| matches!(part, Component::Normal(_) | Component::CurDir))
        .then(|| relative.to_path_buf())
}

fn not_found(name: &str) -> FormatError {
    FormatError::new(format!("cannot find the resource `{name}`"))
}

/// Resolve dot components before checking the boundary of the virtual
/// root. No lookup in this map ever opens a path on the host.
pub(crate) fn memory_file<'a>(
    files: &'a crate::MemoryFiles,
    path: &Path,
) -> Result<&'a [u8], Denied> {
    let path = lina_schema::normalize(path);
    if !path
        .components()
        .all(|part| matches!(part, Component::Normal(_)))
    {
        return Err(Denied::Outside);
    }
    let key = path
        .to_str()
        .filter(|key| !key.contains('\0'))
        .ok_or(Denied::Outside)?;
    #[cfg(windows)]
    let key: &str = &key.replace('\\', "/");
    files.get(key).map(AsRef::as_ref).ok_or(Denied::Missing)
}

pub(crate) fn memory_resource(files: &crate::MemoryFiles, path: &Path) -> Result<Vec<u8>, Denied> {
    let bytes = memory_file(files, path)?;
    if bytes.len() > MAX_RESOURCE_SIZE {
        return Err(Denied::TooLarge(MAX_RESOURCE_SIZE as u64));
    }
    Ok(bytes.to_vec())
}

impl ResourceLoader for crate::Classpath {
    fn load(&self, name: &str) -> lina_formats::Result<Vec<u8>> {
        let relative = relative(name).ok_or_else(|| not_found(name))?;
        let reads = self
            .roots
            .iter()
            .map(|dir| sandbox::read(dir, &relative, Some(MAX_RESOURCE_SIZE as u64)))
            .chain(std::iter::once_with(|| {
                memory_resource(&self.files, &relative)
            }));
        for read in reads {
            match read {
                Ok(bytes) => return Ok(bytes),
                Err(Denied::Missing) => continue,
                Err(Denied::Outside) => {
                    return Err(FormatError::new(format!(
                        "the resource `{name}` resolves outside the allowed directories"
                    )));
                }
                Err(Denied::TooLarge(limit)) => {
                    return Err(FormatError::new(format!(
                        "the resource `{name}` is larger than {limit} bytes"
                    )));
                }
                Err(Denied::Unreadable(error)) => {
                    return Err(FormatError::new(format!("cannot read `{name}`: {error}")));
                }
            }
        }
        Err(not_found(name))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_relative_paths() {
        assert_eq!(
            relative("classpath://a/b.ffd"),
            Some(PathBuf::from("a/b.ffd"))
        );
        assert_eq!(relative("classpath:/a.ffd"), Some(PathBuf::from("a.ffd")));
        assert_eq!(relative("a.ffd"), Some(PathBuf::from("a.ffd")));
        assert_eq!(relative("../a.ffd"), None);
        assert_eq!(relative("http://x/a.ffd"), None);
        assert_eq!(relative(""), None);
    }
}
