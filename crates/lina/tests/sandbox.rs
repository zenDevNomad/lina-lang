//! What a script may read: files under the module roots, the script's
//! directory and the file root, and nothing else (docs/hosts.md, "Files
//! scripts read"). Each test pairs a refused access with one that works.

#![allow(clippy::result_large_err)]
#![cfg(unix)]

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc;
use std::time::Duration;

use lina::{Engine, Inputs, Privileges, RunOptions, StandardHost};

/// A directory with `root/` (a module root), `app/` (the script's
/// directory) and `outside/`, removed when dropped.
struct World(PathBuf);

impl World {
    fn new(name: &str) -> World {
        let dir = std::env::temp_dir().join(format!("lina-sandbox-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        for sub in ["root/sub", "app", "outside"] {
            std::fs::create_dir_all(dir.join(sub)).unwrap();
        }
        let dir = dir.canonicalize().unwrap();
        std::fs::write(dir.join("root/ok.txt"), "ok").unwrap();
        std::fs::write(dir.join("root/sub/inner.txt"), "inner").unwrap();
        std::fs::write(dir.join("outside/secret.txt"), "secret").unwrap();
        World(dir)
    }

    fn path(&self, relative: &str) -> PathBuf {
        self.0.join(relative)
    }

    fn link(&self, target: &str, link: &str) {
        std::os::unix::fs::symlink(target, self.path(link)).unwrap();
    }

    fn fifo(&self, relative: &str) {
        let path =
            std::ffi::CString::new(self.path(relative).into_os_string().into_encoded_bytes())
                .unwrap();
        // SAFETY: a valid NUL-terminated path.
        assert_eq!(unsafe { libc::mkfifo(path.as_ptr(), 0o600) }, 0);
    }
}

impl Drop for World {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// `body` on a thread of its own; it must finish within five seconds.
fn promptly<T: Send + 'static>(body: impl FnOnce() -> T + Send + 'static) -> T {
    let (send, receive) = mpsc::channel();
    std::thread::spawn(move || {
        let _ = send.send(body());
    });
    receive
        .recv_timeout(Duration::from_secs(5))
        .expect("the run did not finish within 5 seconds")
}

/// Runs the script text with `host`; the output, or the error's code and
/// message.
fn run(source: &str, host: StandardHost) -> Result<String, (String, String)> {
    let options = RunOptions {
        host: Arc::new(host),
        ..RunOptions::default()
    };
    Engine::new()
        .compile(&format!(
            "%lina 0.1\noutput application/json indent=false\n---\n{source}"
        ))
        .and_then(|script| script.run(Inputs::new(), &options))
        .map(|output| String::from_utf8(output.bytes).unwrap())
        .map_err(|error| (error.code.to_string(), error.message))
}

/// Compiles `app/main.lina` with the module root `root`; the error's code
/// and message.
fn compile_main(world: &World, header: &str) -> Result<(), (String, String)> {
    std::fs::write(
        world.path("app/main.lina"),
        format!("%lina 0.1\n{header}\noutput application/json\n---\n1\n"),
    )
    .unwrap();
    let root = world.path("root");
    let main = world.path("app/main.lina");
    promptly(move || {
        Engine::with_module_roots(vec![root])
            .compile_file(&main)
            .map(drop)
            .map_err(|error| (error.code.to_string(), error.message))
    })
}

fn classpath(world: &World) -> StandardHost {
    StandardHost {
        classpath: vec![world.path("root")],
        ..StandardHost::default()
    }
}

fn file_root(world: &World) -> StandardHost {
    StandardHost {
        file_root: Some(world.path("root")),
        ..StandardHost::default()
    }
}

fn code(result: Result<String, (String, String)>) -> String {
    match result {
        Ok(output) => output,
        Err((code, _)) => code,
    }
}

#[test]
fn classpath_links_out_of_the_root_are_refused() {
    let world = World::new("classpath-links");
    world.link("../outside/secret.txt", "root/out.txt");
    world.link("../outside", "root/outdir");
    world.link(
        &world.path("root/ok.txt").to_string_lossy(),
        "root/absolute.txt",
    );
    world.link("sub/inner.txt", "root/in.txt");
    let read = |url: &str| code(run(&format!("readUrl(\"{url}\")"), classpath(&world)));
    assert_eq!(read("classpath://out.txt"), "LR009");
    assert_eq!(read("classpath://outdir/secret.txt"), "LR009");
    // An absolute link is refused even when it points inside the root.
    assert_eq!(read("classpath://absolute.txt"), "LR009");
    assert_eq!(read("classpath://../outside/secret.txt"), "LR009");
    assert_eq!(read("classpath://ok.txt"), "\"ok\"");
    assert_eq!(read("classpath://in.txt"), "\"inner\"");
}

#[test]
fn a_hard_link_is_the_file_itself() {
    let world = World::new("hard-link");
    std::fs::hard_link(
        world.path("outside/secret.txt"),
        world.path("root/hard.txt"),
    )
    .unwrap();
    let read = |url: &str| code(run(&format!("readUrl(\"{url}\")"), classpath(&world)));
    assert_eq!(read("classpath://hard.txt"), "\"secret\"");
}

#[test]
fn fifos_are_not_read_by_read_url_and_do_not_block() {
    let world = World::new("fifo-read-url");
    world.fifo("root/fifo.txt");
    let file = file_root(&world);
    let cp = classpath(&world);
    assert_eq!(
        code(promptly(move || run("readUrl(\"file:fifo.txt\")", file))),
        "LR008"
    );
    assert_eq!(
        code(promptly(move || run(
            "readUrl(\"classpath://fifo.txt\")",
            cp
        ))),
        "LR008"
    );
    assert_eq!(
        code(run("readUrl(\"file:ok.txt\")", file_root(&world))),
        "\"ok\""
    );
}

#[test]
fn fifo_modules_are_not_read_and_do_not_block() {
    let world = World::new("fifo-import");
    world.fifo("root/Fifo.lina");
    std::fs::write(
        world.path("root/Ok.lina"),
        "%lina 0.1\nexport var hi = \"hi\"\n",
    )
    .unwrap();
    assert_eq!(
        compile_main(&world, "import * from Fifo").unwrap_err().0,
        "LC013"
    );
    assert_eq!(compile_main(&world, "import * from Ok"), Ok(()));
}

#[test]
fn fifo_schemas_are_not_read_and_do_not_block() {
    let world = World::new("fifo-schema");
    world.fifo("app/fifo.json");
    std::fs::write(world.path("app/s.json"), r#"{"type": "string"}"#).unwrap();
    let schema = |file: &str| format!("schema T from \"./{file}\" format application/json");
    assert_eq!(
        compile_main(&world, &schema("fifo.json")).unwrap_err().0,
        "LC020"
    );
    assert_eq!(compile_main(&world, &schema("s.json")), Ok(()));
}

/// The error for an outside file that exists, and for one that does not,
/// with the file's name replaced.
fn both(probe: impl Fn(&str) -> (String, String)) -> [(String, String); 2] {
    ["secret.txt", "absent.txt"].map(|name| {
        let (code, message) = probe(name);
        (code, message.replace(name, "NAME"))
    })
}

#[test]
fn refusals_tell_nothing_about_files_outside() {
    let world = World::new("existence");
    let outside = world.path("outside");
    std::fs::write(outside.join("secret.lina"), "%lina 0.1\nexport var x = 1\n").unwrap();
    std::fs::write(outside.join("secret.json"), r#"{"type": "string"}"#).unwrap();
    let file_urls = both(|name| {
        let url = format!("file://{}", outside.join(name).display());
        run(&format!("readUrl(\"{url}\")"), file_root(&world)).unwrap_err()
    });
    assert_eq!(file_urls[0], file_urls[1]);
    assert_eq!(file_urls[0].0, "LR009");

    let imports = both(|name| {
        let module = outside.join(name.replace(".txt", ".lina"));
        let (code, message) =
            compile_main(&world, &format!("import * from \"{}\"", module.display())).unwrap_err();
        (code, message.replace(".lina", ".txt"))
    });
    assert_eq!(imports[0], imports[1]);
    assert_eq!(imports[0].0, "LC011");

    let schemas = both(|name| {
        let file = outside.join(name.replace(".txt", ".json"));
        let header = format!(
            "schema T from \"{}\" format application/json",
            file.display()
        );
        let (code, message) = compile_main(&world, &header).unwrap_err();
        (code, message.replace(".json", ".txt"))
    });
    assert_eq!(schemas[0], schemas[1]);
    assert_eq!(schemas[0].0, "LC020");
}

#[test]
fn multipart_files_need_the_resource_privilege() {
    let world = World::new("multipart");
    let source = "import * from lina::module::Multipart\n---\n\
                  file({name: \"a\", path: \"ok.txt\", mime: \"text/plain\"}).content";
    let host = |privileges| StandardHost {
        privileges,
        ..classpath(&world)
    };
    let run_part = |privileges| {
        let options = RunOptions {
            host: Arc::new(host(privileges)),
            ..RunOptions::default()
        };
        Engine::new()
            .compile(&format!("%lina 0.1\noutput text/plain\n{source}"))
            .and_then(|script| script.run(Inputs::new(), &options))
            .map(|output| output.bytes)
            .map_err(|error| error.code.to_string())
    };
    assert_eq!(run_part(Privileges::none()), Err("LR009".to_owned()));
    assert_eq!(run_part(Privileges::default()), Ok(b"ok".to_vec()));
}

#[test]
fn read_schemas_need_the_resource_privilege() {
    let world = World::new("read-schema");
    std::fs::write(world.path("root/book.txt"), "hunter2").unwrap();
    let source = "%lina 0.1\noutput text/plain\nimport try from lina::Runtime\n---\n\
                  try(() -> read(\"abc\", \"application/flatfile\", {schemaPath: \"book.txt\"}))\
                  .error.message";
    let run = |privileges| {
        let options = RunOptions {
            host: Arc::new(StandardHost {
                privileges,
                ..classpath(&world)
            }),
            ..RunOptions::default()
        };
        let output = Engine::new()
            .compile(source)
            .and_then(|script| script.run(Inputs::new(), &options))
            .unwrap();
        String::from_utf8(output.bytes).unwrap().to_lowercase()
    };
    // Without the privilege the error does not show the file's text.
    let denied = run(Privileges::none());
    assert!(
        denied.contains("the host gives no access to resources") && !denied.contains("hunter2"),
        "{denied}"
    );
    let granted = run(Privileges::default());
    assert!(granted.contains("hunter2"), "{granted}");
}
