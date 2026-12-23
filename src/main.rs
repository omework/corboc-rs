//! Explicit compiler command driver; compilation stages never load predecessors.
fn main() {
    // Enter CLI handling; driver::cli::once starts the compilation pipeline.
    std::process::exit(corboc_rs::driver::run(std::env::args_os().skip(1)));
}
