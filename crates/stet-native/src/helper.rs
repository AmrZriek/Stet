fn main() {
    if std::env::args().nth(1).as_deref() != Some("clip-materialize") {
        std::process::exit(2);
    }
    std::process::exit(stet_v2_native::clipboard_helper_entry());
}
