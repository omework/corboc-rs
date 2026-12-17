//! Explicit compiler command driver; compilation stages never load predecessors.
fn main() {
    std::process::exit(corboc_rs::driver::run(std::env::args_os().skip(1)));
}
