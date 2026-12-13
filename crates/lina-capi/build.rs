//! The WebAssembly build gets a larger shadow stack than the linker's
//! 1 MiB default: Lina cannot grow its stack there (`stacker` needs
//! `mmap`), and deeply nested data and scripts need the room.

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    if std::env::var("CARGO_CFG_TARGET_FAMILY").as_deref() == Ok("wasm") {
        println!("cargo:rustc-link-arg-cdylib=-zstack-size=33554432");
    }
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("macos") {
        // ld otherwise puts the absolute path of the build output in LC_ID_DYLIB.
        println!("cargo:rustc-link-arg-cdylib=-Wl,-install_name,@rpath/liblina_capi.dylib");
    }
}
