fn main() {
    if let Err(e) = ichos::standalone::run::<nephele::Nephele>() {
        eprintln!("error: {e}");
        std::process::exit(1);
    }
}
