fn main() {
    tauri_build::build();
    // MSVC writes the current time into the PE header by default, so identical source built
    // twice produced different bytes. /Brepro replaces that clock with a content hash.
    // Only the MSVC linker understands this flag.
    if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
        println!("cargo:rustc-link-arg-bins=/Brepro");
    }
}
