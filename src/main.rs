fn main() {
    if let Err(e) = ichos::standalone::run::<anemos::Anemos>() {
        eprintln!("error: {e}");
        std::process::exit(1);
    }
}
