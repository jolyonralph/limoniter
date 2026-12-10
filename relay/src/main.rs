//! The `limoniter-relay` program: see `cli.rs` for its commands.

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    std::process::exit(limoniter_relay::cli::main_with(&args));
}
