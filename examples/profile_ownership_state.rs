//! Stage endpoint measurement using the ordinary package/CST/AST/symbol/type
//! prerequisites. Stops after ownership; it does not compile a native binary.
use corboc_rs::{
    driver, ownership::OwnershipAnalyzer, package, resolver::Resolver, type_analysis::TypeAnalyzer,
};
use std::{path::PathBuf, time::Instant};

fn main() {
    let args = std::env::args().skip(1).collect::<Vec<_>>();
    if args.len() != 3 || !matches!(args[2].as_str(), "state" | "normal") {
        eprintln!("usage: profile_ownership_state FILE STDLIB_DIR state|normal");
        std::process::exit(2);
    }
    let file = PathBuf::from(&args[0]);
    let options = package::LoadOptions {
        stdlib: Some(PathBuf::from(&args[1])),
        ..Default::default()
    };
    let started = Instant::now();
    let target = package::Target::resolve(&file).unwrap();
    let graph = package::Graph::standalone(&options, &mut |_| Ok(())).unwrap();
    let graph_ms = started.elapsed().as_secs_f64() * 1000.0;
    let started = Instant::now();
    let mut loaded =
        package::load_sources(&target, &graph, driver::native_target().unwrap()).unwrap();
    let source_ms = started.elapsed().as_secs_f64() * 1000.0;
    let started = Instant::now();
    Resolver::new().resolve(&mut loaded.program).unwrap();
    let symbols_ms = started.elapsed().as_secs_f64() * 1000.0;
    let started = Instant::now();
    TypeAnalyzer::new().resolve(&mut loaded.program).unwrap();
    let types_ms = started.elapsed().as_secs_f64() * 1000.0;
    let started = Instant::now();
    let (result, stats) = if args[2] == "state" {
        match OwnershipAnalyzer::new().check_mutations(&loaded.program) {
            Ok(stats) => (Ok(()), Some(stats)),
            Err(errors) => (Err(errors), None),
        }
    } else {
        (OwnershipAnalyzer::new().resolve(&mut loaded.program), None)
    };
    let ownership_ms = started.elapsed().as_secs_f64() * 1000.0;
    println!(
        "{{\"mode\":\"{}\",\"graph_ms\":{graph_ms},\"source_ms\":{source_ms},\"symbols_ms\":{symbols_ms},\"types_ms\":{types_ms},\"ownership_ms\":{ownership_ms},\"success\":{}}}",
        args[2],
        result.is_ok()
    );
    if let Some(stats) = stats {
        eprintln!("state-only counts: {stats:?}");
    }
    if let Err(errors) = result {
        for error in errors {
            let path = error
                .node
                .or(error.declaration)
                .and_then(|id| loaded.sources.source(id))
                .map(|source| source.path.as_path())
                .unwrap_or(file.as_path());
            eprintln!("{}: {error}", path.display());
        }
        std::process::exit(1);
    }
}
