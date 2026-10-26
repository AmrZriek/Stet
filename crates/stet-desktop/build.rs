fn main() {
    tauri_build::build();
    // MSVC writes the current time into the PE header by default, so identical source built
    // twice produced different bytes. /Brepro replaces that clock with a content hash.
    println!("cargo:rustc-link-arg-bins=/Brepro");
}
