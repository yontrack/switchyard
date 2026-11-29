fn main() {
    let code = switchyard_fake_cli::runtime::run(std::env::args().skip(1).collect());
    std::process::exit(code);
}
