//! Builds `tests/c/smoke.c` against `include/lina.h` and the cdylib, and
//! runs it. Skipped when no C compiler is available. `CFLAGS` adds
//! compiler flags, such as `-fsanitize=address` for the AddressSanitizer
//! run of `xtask memcheck`.

use std::mem::{offset_of, size_of};
use std::path::{Path, PathBuf};
use std::process::Command;

use lina_capi::{LinaInput, LinaProperty, LinaReader, LinaRunOptions, LinaRunStats};

fn compiler() -> Option<String> {
    let candidates = std::env::var("CC")
        .ok()
        .into_iter()
        .chain(["cc", "clang", "gcc"].map(String::from));
    candidates.into_iter().find(|cc| {
        Command::new(cc)
            .arg("--version")
            .output()
            .is_ok_and(|output| output.status.success())
    })
}

/// The directory holding the cdylib built for this test run: next to the
/// test binary in `deps/`, or, where cargo keeps test binaries in a build
/// directory of their own (`debug/build/lina-capi/<hash>/out/` on
/// nightly), the profile directory above it.
fn library_dir() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let name = format!(
        "{}lina_capi{}",
        std::env::consts::DLL_PREFIX,
        std::env::consts::DLL_SUFFIX
    );
    exe.ancestors()
        .skip(1)
        .take(5)
        .find(|dir| dir.join(&name).exists())
        .map(Path::to_path_buf)
}

#[test]
#[cfg_attr(miri, ignore = "Miri cannot start a C compiler")]
#[cfg(unix)]
fn c_host_compiles_links_and_runs() {
    let Some(cc) = compiler() else {
        eprintln!("skipped: no C compiler found");
        return;
    };
    let Some(lib_dir) = library_dir() else {
        eprintln!("skipped: the lina_capi cdylib was not built next to the test binary");
        return;
    };
    let manifest = Path::new(env!("CARGO_MANIFEST_DIR"));
    let out = Path::new(env!("CARGO_TARGET_TMPDIR")).join("lina-smoke");
    let defines = [
        ("RUST_RUN_OPTIONS_SIZE", size_of::<LinaRunOptions>()),
        (
            "RUST_RUN_OPTIONS_TIME_ZONE",
            offset_of!(LinaRunOptions, time_zone),
        ),
        (
            "RUST_RUN_OPTIONS_CANCEL",
            offset_of!(LinaRunOptions, cancel),
        ),
        (
            "RUST_RUN_OPTIONS_PROPERTIES",
            offset_of!(LinaRunOptions, properties),
        ),
        (
            "RUST_RUN_OPTIONS_PROPERTY_USER_DATA",
            offset_of!(LinaRunOptions, property_user_data),
        ),
        ("RUST_PROPERTY_SIZE", size_of::<LinaProperty>()),
        ("RUST_INPUT_SIZE", size_of::<LinaInput>()),
        ("RUST_INPUT_MIME", offset_of!(LinaInput, mime)),
        ("RUST_READER_SIZE", size_of::<LinaReader>()),
        ("RUST_READER_MIME", offset_of!(LinaReader, mime)),
        ("RUST_RUN_STATS_SIZE", size_of::<LinaRunStats>()),
        (
            "RUST_RUN_STATS_ELAPSED",
            offset_of!(LinaRunStats, elapsed_us),
        ),
    ];
    let mut build = Command::new(&cc);
    build
        .args(["-std=c11", "-Wall", "-Wextra", "-Werror", "-pedantic"])
        .arg("-I")
        .arg(manifest.join("include"))
        .arg(manifest.join("tests/c/smoke.c"))
        .arg("-o")
        .arg(&out)
        .arg("-L")
        .arg(&lib_dir)
        .arg("-llina_capi")
        .arg(format!("-Wl,-rpath,{}", lib_dir.display()));
    for (name, value) in defines {
        build.arg(format!("-D{name}={value}"));
    }
    if let Ok(flags) = std::env::var("CFLAGS") {
        build.args(flags.split_whitespace());
    }
    let status = build.status().expect("run the C compiler");
    assert!(status.success(), "the C smoke test failed to build");
    let output = Command::new(&out).output().expect("run the C smoke binary");
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        output.status.success(),
        "stdout: {stdout}\nstderr: {stderr}"
    );
    assert!(stdout.contains("lina smoke ok"), "{stdout}");
}
