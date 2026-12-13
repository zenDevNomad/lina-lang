fn main() {
    napi_build::setup();
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("macos") {
        // ld otherwise puts the absolute path of the build output in LC_ID_DYLIB.
        println!("cargo:rustc-link-arg-cdylib=-Wl,-install_name,@rpath/lina.node");
    }
}
