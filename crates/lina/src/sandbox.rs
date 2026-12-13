//! The one way a script reaches a file: imports, external schemas, the
//! resources formats name, `readUrl` and `Multipart::file` all read through
//! [`read`], confined to the directories the host grants (the module roots,
//! the script's directory, the file root).
//!
//! A path is checked twice. First by its text: `.` and `..` are resolved
//! without touching the file system, and a path that is then not inside an
//! allowed directory is refused, whether or not something exists there, so
//! a refusal tells nothing about the files outside. Then the file is opened
//! relative to an open handle of its directory with `cap-std`, one
//! component at a time: a symbolic link is followed only when it is
//! relative and stays inside that directory, and no component can be
//! swapped for a link between the check and the open, because there is no
//! separate check. Only a regular file is read: a directory, a FIFO, a
//! socket or a device is not there, and opening one never blocks.

use std::io::{self, Read};
use std::path::{Component, Path, PathBuf};

/// Why a file a script names is not read.
#[derive(Debug)]
pub(crate) enum Denied {
    /// The path leaves the allowed directories, by its text or through a
    /// symbolic link.
    Outside,
    /// No regular file is there.
    Missing,
    /// The file is larger than the limit, in bytes.
    TooLarge(u64),
    /// The file is there but cannot be read.
    Unreadable(io::Error),
}

/// `path` with `.` and `..` resolved by its text, or `None` when it climbs
/// above the file system's root or holds a NUL byte.
pub(crate) fn normalize(path: &Path) -> Option<PathBuf> {
    if path.as_os_str().as_encoded_bytes().contains(&0) {
        return None;
    }
    let mut out = PathBuf::new();
    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                if !matches!(out.components().next_back(), Some(Component::Normal(_))) {
                    return None;
                }
                out.pop();
            }
            other => out.push(other.as_os_str()),
        }
    }
    Some(out)
}

/// The directory of `dirs` that `path` (absolute) is inside, and the path
/// relative to it. A path counts as written, with `.` and `..` resolved by
/// its text, and as its canonical form, and so does a directory, so
/// `/tmp/x/a` is inside a root `/private/tmp/x` on macOS. A path inside no
/// directory gives `None`, whether or not something is there.
pub(crate) fn locate<'d>(dirs: &'d [PathBuf], path: &Path) -> Option<(&'d Path, PathBuf)> {
    let written = normalize(path).filter(|path| path.is_absolute())?;
    let inside = |path: &Path| {
        dirs.iter().find_map(|dir| {
            let given = normalize(dir).filter(|dir| dir.is_absolute())?;
            let canonical = dir.canonicalize().ok();
            [Some(given), canonical]
                .into_iter()
                .flatten()
                .find_map(|form| {
                    let relative = path.strip_prefix(&form).ok()?;
                    Some((dir.as_path(), relative.to_path_buf()))
                })
        })
    };
    inside(&written).or_else(|| inside(&written.canonicalize().ok()?))
}

/// The bytes of the regular file `relative` under `dir`, at most `limit`
/// of them. `relative` must be a path inside `dir` by its text, as
/// [`locate`] or a check for `..` gives it.
pub(crate) fn read(dir: &Path, relative: &Path, limit: Option<u64>) -> Result<Vec<u8>, Denied> {
    read_checked(dir, relative, limit, &mut || Ok(()))
}

/// [`read`], calling `between` before every MiB of the file: a run reads
/// a file of any size within its deadline and memory limit. An error of
/// `between` ends the read as [`Denied::Unreadable`].
pub(crate) fn read_checked(
    dir: &Path,
    relative: &Path,
    limit: Option<u64>,
    between: &mut dyn FnMut() -> io::Result<()>,
) -> Result<Vec<u8>, Denied> {
    let relative = normalize(relative).ok_or(Denied::Outside)?;
    if relative.is_absolute() || relative.has_root() {
        return Err(Denied::Outside);
    }
    if relative.as_os_str().is_empty() {
        return Err(Denied::Missing);
    }
    let file = open(dir, &relative)?;
    let mut bytes = Vec::new();
    match limit {
        Some(limit) => {
            file.take(limit.saturating_add(1))
                .read_to_end(&mut bytes)
                .map_err(Denied::Unreadable)?;
            if bytes.len() as u64 > limit {
                return Err(Denied::TooLarge(limit));
            }
        }
        None => {
            let mut file = file;
            loop {
                between().map_err(Denied::Unreadable)?;
                let read = (&mut file)
                    .take(1 << 20)
                    .read_to_end(&mut bytes)
                    .map_err(Denied::Unreadable)?;
                if read == 0 {
                    break;
                }
            }
        }
    }
    Ok(bytes)
}

#[cfg(not(target_family = "wasm"))]
fn open(dir: &Path, relative: &Path) -> Result<std::fs::File, Denied> {
    let root = cap_std::fs::Dir::open_ambient_dir(dir, cap_std::ambient_authority())
        .map_err(|_| Denied::Missing)?;
    // Opening some devices acts on them (a tape rewinds), so only a path
    // that names a regular file is opened. The file's type is checked
    // again once it is open, in case another replaced it in between.
    let is_file = |metadata: cap_std::fs::Metadata| metadata.file_type().is_file();
    if !root
        .metadata(relative)
        .map(is_file)
        .map_err(|error| denied(&error))?
    {
        return Err(Denied::Missing);
    }
    let mut options = cap_std::fs::OpenOptions::new();
    options.read(true);
    // Opening a FIFO for reading waits for a writer, and a terminal could
    // become the process's own; neither may happen.
    #[cfg(unix)]
    {
        use cap_std::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NONBLOCK | libc::O_NOCTTY);
    }
    let file = root
        .open_with(relative, &options)
        .map_err(|error| denied(&error))?;
    if !file.metadata().map(is_file).map_err(Denied::Unreadable)? {
        return Err(Denied::Missing);
    }
    Ok(file.into_std())
}

/// WebAssembly builds have no file system; their files are in memory.
#[cfg(target_family = "wasm")]
fn open(_dir: &Path, _relative: &Path) -> Result<std::fs::File, Denied> {
    Err(Denied::Missing)
}

/// What an error opening a file means for the script.
#[cfg(not(target_family = "wasm"))]
fn denied(error: &io::Error) -> Denied {
    // `cap-std` refuses a path that leads out of its directory with
    // `PermissionDenied` and no OS error.
    if error.kind() == io::ErrorKind::PermissionDenied && error.raw_os_error().is_none() {
        return Denied::Outside;
    }
    match error.kind() {
        io::ErrorKind::NotFound | io::ErrorKind::NotADirectory | io::ErrorKind::IsADirectory => {
            Denied::Missing
        }
        _ => match error.raw_os_error() {
            // A loop of links, or a name too long for the file system.
            #[cfg(unix)]
            Some(libc::ELOOP | libc::ENAMETOOLONG | libc::ENXIO) => Denied::Missing,
            _ => Denied::Unreadable(io::Error::new(error.kind(), error.kind().to_string())),
        },
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    struct Scratch(PathBuf);

    impl Scratch {
        fn new(name: &str) -> Scratch {
            let dir = std::env::temp_dir()
                .join(format!("lina-sandbox-{name}-{}", std::process::id()))
                .canonicalize_or_self();
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(dir.join("root/sub")).unwrap();
            std::fs::create_dir_all(dir.join("outside")).unwrap();
            std::fs::write(dir.join("root/ok.txt"), "ok").unwrap();
            std::fs::write(dir.join("root/sub/inner.txt"), "inner").unwrap();
            std::fs::write(dir.join("outside/secret.txt"), "secret").unwrap();
            Scratch(dir)
        }

        fn root(&self) -> PathBuf {
            self.0.join("root")
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    trait CanonicalizeOrSelf {
        fn canonicalize_or_self(self) -> PathBuf;
    }

    impl CanonicalizeOrSelf for PathBuf {
        fn canonicalize_or_self(self) -> PathBuf {
            std::fs::create_dir_all(&self).unwrap();
            self.canonicalize().unwrap_or(self)
        }
    }

    fn read_text(dir: &Path, relative: &str) -> Result<String, String> {
        read(dir, Path::new(relative), Some(1024))
            .map(|bytes| String::from_utf8(bytes).unwrap())
            .map_err(|denied| format!("{denied:?}"))
    }

    #[test]
    fn paths_are_resolved_by_their_text() {
        assert_eq!(
            normalize(Path::new("/a/./b/../c")),
            Some(PathBuf::from("/a/c"))
        );
        assert_eq!(normalize(Path::new("a/../b")), Some(PathBuf::from("b")));
        assert_eq!(normalize(Path::new("../a")), None);
        assert_eq!(normalize(Path::new("/..")), None);
        assert_eq!(normalize(Path::new("a\0b")), None);
    }

    #[test]
    fn a_path_is_located_in_a_directory_by_its_text() {
        let dirs = vec![PathBuf::from("/srv/modules")];
        let (dir, relative) = locate(&dirs, Path::new("/srv/modules/a/../b.lina")).unwrap();
        assert_eq!(
            (dir, relative.as_path()),
            (Path::new("/srv/modules"), Path::new("b.lina"))
        );
        assert!(locate(&dirs, Path::new("/srv/modules/../secret")).is_none());
        assert!(locate(&dirs, Path::new("/srv/modules-other/a")).is_none());
        assert!(locate(&dirs, Path::new("/etc/passwd")).is_none());
        assert!(locate(&dirs, Path::new("relative")).is_none());
        assert!(locate(&[PathBuf::new()], Path::new("/etc/passwd")).is_none());
    }

    #[test]
    fn files_inside_are_read() {
        let scratch = Scratch::new("inside");
        assert_eq!(read_text(&scratch.root(), "ok.txt"), Ok("ok".into()));
        assert_eq!(
            read_text(&scratch.root(), "sub/../sub/inner.txt"),
            Ok("inner".into())
        );
        std::os::unix::fs::symlink("sub/inner.txt", scratch.root().join("link.txt")).unwrap();
        assert_eq!(read_text(&scratch.root(), "link.txt"), Ok("inner".into()));
    }

    #[test]
    fn links_out_of_the_directory_are_refused() {
        let scratch = Scratch::new("links");
        let root = scratch.root();
        std::os::unix::fs::symlink("../outside/secret.txt", root.join("up.txt")).unwrap();
        std::os::unix::fs::symlink(scratch.0.join("outside/secret.txt"), root.join("abs.txt"))
            .unwrap();
        std::os::unix::fs::symlink("../outside", root.join("dir")).unwrap();
        std::os::unix::fs::symlink("../outside/none.txt", root.join("dangling.txt")).unwrap();
        for name in [
            "up.txt",
            "abs.txt",
            "dir/secret.txt",
            "dangling.txt",
            "../outside/secret.txt",
        ] {
            assert_eq!(read_text(&root, name), Err("Outside".into()), "{name}");
        }
    }

    #[test]
    fn only_regular_files_are_read_and_nothing_blocks() {
        let scratch = Scratch::new("special");
        let root = scratch.root();
        let fifo =
            std::ffi::CString::new(root.join("fifo").as_os_str().as_encoded_bytes()).unwrap();
        // SAFETY: a valid NUL-terminated path.
        assert_eq!(unsafe { libc::mkfifo(fifo.as_ptr(), 0o600) }, 0);
        std::os::unix::fs::symlink("loop", root.join("loop")).unwrap();
        for name in ["fifo", "sub", "loop", "missing", ""] {
            assert_eq!(read_text(&root, name), Err("Missing".into()), "{name}");
        }
        std::fs::write(root.join("big.txt"), vec![b'x'; 2048]).unwrap();
        assert_eq!(read_text(&root, "big.txt"), Err("TooLarge(1024)".into()));
    }

    /// A read checks between every MiB, and a failed check stops it.
    #[test]
    fn reads_check_between_chunks() {
        let scratch = Scratch::new("chunks");
        let root = scratch.root();
        std::fs::write(root.join("large.bin"), vec![0u8; 3 << 20]).unwrap();
        let mut checks = 0;
        let bytes = read_checked(&root, Path::new("large.bin"), None, &mut || {
            checks += 1;
            Ok(())
        })
        .unwrap();
        assert_eq!(bytes.len(), 3 << 20);
        assert!(checks >= 3, "{checks}");
        let mut checks = 0;
        let stopped = read_checked(&root, Path::new("large.bin"), None, &mut || {
            checks += 1;
            if checks > 1 {
                Err(io::Error::other("stopped"))
            } else {
                Ok(())
            }
        });
        assert!(matches!(stopped, Err(Denied::Unreadable(_))), "{stopped:?}");
    }
}
