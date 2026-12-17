//! Explicit compiler driver. Individual stages only read their saved predecessors.
use corboc_rs::{
    program::{Architecture, OperatingSystem, Target},
    *,
};
use std::{error::Error, path::PathBuf};
fn main() {
    if let Err(error) = run() {
        eprintln!("{error}");
        std::process::exit(1);
    }
}
fn run() -> Result<(), Box<dyn Error>> {
    let mut args = std::env::args().skip(1);
    if args.next().as_deref() != Some("emit-cpp") {
        return Err("usage: corboc-rs emit-cpp <source.corbo> [-o output.cpp]".into());
    }
    let input = PathBuf::from(args.next().ok_or("missing Corbo source path")?);
    let output = match args.next().as_deref() {
        None => None,
        Some("-o") => Some(PathBuf::from(args.next().ok_or("missing output path")?)),
        _ => return Err("expected -o output.cpp".into()),
    };
    if args.next().is_some() {
        return Err("unexpected extra argument".into());
    }
    let source = std::fs::read_to_string(input)?;
    let mut grammar = grammar::Parser::new(include_str!("corbo.ebnf"));
    grammar.parse().map_err(|e| format!("grammar: {e:?}"))?;
    let mut input = cst::consumer::Source::new(&source);
    let cst = cst::consumer::Parser::new(grammar.grammar, &mut input).parse()?;
    let mut program = Program::new(ast::Builder::new().source_file(&cst)?);
    let os = if cfg!(target_os = "macos") {
        OperatingSystem::Macos
    } else if cfg!(target_os = "linux") {
        OperatingSystem::Linux
    } else {
        return Err("native emission currently supports macOS and Linux".into());
    };
    let arch = if cfg!(target_arch = "aarch64") {
        Architecture::Aarch64
    } else if cfg!(target_arch = "x86_64") {
        Architecture::X86_64
    } else {
        return Err("native emission requires an x86_64 or aarch64 target".into());
    };
    program.set_target(Target { os, arch });
    macro_rules! stage {
        ($pass:expr) => {
            $pass.map_err(|errors| {
                errors
                    .iter()
                    .map(ToString::to_string)
                    .collect::<Vec<_>>()
                    .join("\n")
            })?
        };
    }
    stage!(resolver::Resolver::new().resolve(&mut program));
    stage!(type_analysis::TypeAnalyzer::new().resolve(&mut program));
    stage!(ownership::OwnershipAnalyzer::new().resolve(&mut program));
    stage!(memory::MemoryPlanner::new().plan(&mut program));
    stage!(constant_eval::ConstantEvaluator::new().evaluate(&mut program));
    stage!(backend::Backend::new().lower(&mut program));
    let cpp = program.backend().unwrap().emit_cpp();
    if let Some(output) = output {
        std::fs::write(output, cpp)?;
    } else {
        use std::io::Write;
        std::io::stdout().write_all(cpp.as_bytes())?;
    }
    Ok(())
}
