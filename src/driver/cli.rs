use super::*;
use std::{
    ffi::OsString,
    io::{IsTerminal, Write},
    time::Duration,
};

const USAGE: &str = "usage: corboc-rs new NAME\n       corboc-rs check [FILE|PACKAGE] [--watch] [--stdlib-dir DIR] [--target OS-ARCH] [--dump-stages DIR]\n       corboc-rs build [FILE|PACKAGE] [-o OUTPUT] [--stdlib-dir DIR] [--cxx COMPILER] [--profile debug|release] [--cpu CPU] [--tune CPU] [--target OS-ARCH] [--dump-stages DIR]\n       corboc-rs emit-cpp [FILE|PACKAGE] [-o OUTPUT] [--stdlib-dir DIR] [--target OS-ARCH] [--dump-stages DIR]";

#[derive(Debug)]
struct Options {
    command: String,
    input: PathBuf,
    output: Option<PathBuf>,
    dump_stages: Option<PathBuf>,
    watch: bool,
    target: Option<package::Target>,
    load: LoadOptions,
    cxx: Option<OsString>,
    compilation: Option<Target>,
    optimization: profile::OptimizationOptions,
}

fn parse(mut args: impl Iterator<Item = OsString>) -> Result<Options, String> {
    let command = args
        .next()
        .and_then(|s| s.into_string().ok())
        .ok_or(USAGE)?;
    if !matches!(command.as_str(), "new" | "check" | "build" | "emit-cpp") {
        return Err(USAGE.into());
    }
    let mut result = Options {
        command,
        input: PathBuf::from("."),
        output: None,
        dump_stages: None,
        watch: false,
        target: None,
        load: LoadOptions::default(),
        cxx: None,
        compilation: None,
        optimization: profile::OptimizationOptions::default(),
    };
    let mut input = false;
    let mut stdlib = false;
    let mut end_options = false;
    let mut build_profile = false;
    while let Some(arg) = args.next() {
        let text = arg.to_str().unwrap_or("");
        if !end_options && text == "--" {
            end_options = true;
            continue;
        }
        if !end_options && text.starts_with('-') {
            match text {
                "--dump-stages" if result.command != "new" && result.dump_stages.is_none() => {
                    result.dump_stages = Some(PathBuf::from(
                        args.next().ok_or("missing stage-output directory")?,
                    ));
                }
                "--watch" if result.command == "check" && !result.watch => result.watch = true,
                "-o" if matches!(result.command.as_str(), "build" | "emit-cpp")
                    && result.output.is_none() =>
                {
                    result.output = Some(PathBuf::from(args.next().ok_or("missing output path")?))
                }
                "--stdlib-dir" if result.command != "new" && !stdlib => {
                    result.load.stdlib =
                        Some(PathBuf::from(args.next().ok_or("missing STD directory")?));
                    stdlib = true;
                }
                "--profile" if result.command == "build" && !build_profile => {
                    result.optimization.profile =
                        match args.next().and_then(|s| s.into_string().ok()).as_deref() {
                            Some("debug") => profile::BuildProfile::Debug,
                            Some("release") => profile::BuildProfile::Release,
                            _ => return Err("profile must be debug or release".into()),
                        };
                    build_profile = true;
                }
                "--cpu" if result.command == "build" && result.optimization.cpu.is_none() => {
                    result.optimization.cpu = Some(
                        args.next()
                            .and_then(|s| s.into_string().ok())
                            .ok_or("missing CPU name")?,
                    );
                }
                "--tune" if result.command == "build" && result.optimization.tune.is_none() => {
                    result.optimization.tune = Some(
                        args.next()
                            .and_then(|s| s.into_string().ok())
                            .ok_or("missing tuning name")?,
                    );
                }
                "--target" if result.command != "new" && result.compilation.is_none() => {
                    result.compilation = Some(profile::parse_target(
                        &args
                            .next()
                            .and_then(|s| s.into_string().ok())
                            .ok_or("missing target")?,
                    )?);
                }
                "--cxx" if result.command == "build" && result.cxx.is_none() => {
                    result.cxx = Some(args.next().ok_or("missing C++ compiler")?)
                }
                _ => return Err(format!("unsupported or duplicate option {text:?}\n{USAGE}")),
            }
        } else {
            if input {
                return Err(format!("unexpected extra target {:?}\n{USAGE}", arg));
            }
            result.input = PathBuf::from(arg);
            input = true;
        }
    }
    if result.command == "new" && !input {
        return Err("new requires one package name".into());
    }
    Ok(result)
}

fn clear_terminal() {
    if std::io::stderr().is_terminal()
        && std::env::var("TERM").is_ok_and(|s| !s.is_empty() && s != "dumb")
    {
        eprint!("\x1b[2J\x1b[H");
        let _ = std::io::stderr().flush();
    }
}

fn diagnostics(errors: Vec<Diagnostic>) {
    for error in errors {
        eprint!("{error}");
    }
}

// Run one compilation attempt. Watch mode calls this again after a stable change.
fn once(options: &Options) -> (bool, watch::Tracker) {
    let _timing = crate::timing::Span::new("compilation");
    let mut tracker = watch::Tracker::default();
    let dumps = match options
        .dump_stages
        .as_deref()
        .map(dump::Session::start)
        .transpose()
    {
        Ok(session) => session,
        Err(error) => {
            eprintln!("stage output: {error}");
            return (false, tracker);
        }
    };
    if let Some(session) = &dumps {
        tracker.exclude(session.root());
    }
    if options.watch && options.target.is_none() {
        // Observe an unresolved identity before trying it, including permission
        // failures, so recovery cannot be absorbed into a newer error baseline.
        if package::is_source(&options.input) {
            let _ = tracker.file(&options.input);
        } else {
            let _ = tracker.root(&options.input);
        }
    }
    eprintln!("Checking {}", options.input.display());
    let checked = (|| {
        let target = options
            .target
            .clone()
            .map(Ok)
            .unwrap_or_else(|| package::Target::resolve(&options.input))
            .map_err(|e| vec![e.into()])?;
        let compilation = options
            .compilation
            .map(Ok)
            .unwrap_or_else(native_target)
            .map_err(|e| vec![e.into()])?;
        // Start the shared compilation pipeline: packages, CST/AST/Program,
        // symbols, types, ownership, memory planning and constant evaluation.
        check_target_for(&target, &options.load, &mut tracker, compilation)
    })();
    let result = (|| -> Result<(), Vec<Diagnostic>> {
        let mut checked = checked?;
        let scan_errors = tracker
            .before
            .errors()
            .map(Diagnostic::from)
            .collect::<Vec<_>>();
        if !scan_errors.is_empty() {
            return Err(scan_errors);
        }
        if options.command == "check" {
            eprintln!("Finished check: {}", options.input.display());
            return Ok(());
        }
        // Continue the same pipeline with executable backend IR and C++ emission.
        let cpp = emit(&mut checked)?;
        dump::text("cpp", None, &cpp).map_err(|e| {
            vec![PackageError::new(&options.input, format!("stage output: {e}")).into()]
        })?;
        if options.command == "emit-cpp" {
            if let Some(path) = &options.output {
                native::write_cpp(path, &cpp).map_err(|e| vec![e.into()])?;
            } else {
                std::io::stdout()
                    .write_all(cpp.as_bytes())
                    .map_err(|e| vec![PackageError::io(Path::new("<stdout>"), e).into()])?;
            }
        } else {
            let output = options
                .output
                .clone()
                .unwrap_or_else(|| default_output(&checked));
            if options.output.is_none() {
                std::fs::create_dir_all(output.parent().unwrap())
                    .map_err(|e| vec![PackageError::io(&output, e).into()])?;
            }
            // Finish the build pipeline by compiling and linking the generated C++.
            crate::timing::measure("native", || {
                native::build(
                    &output,
                    &cpp,
                    options.cxx.as_deref(),
                    &options.optimization,
                    checked.loaded.program.target().unwrap(),
                )
            })
            .map_err(|e| vec![e.into()])?;
            dump::native(&output).map_err(|e| {
                vec![PackageError::new(&output, format!("stage output: {e}")).into()]
            })?;
            eprintln!("Built {}", output.display());
        }
        Ok(())
    })();
    if let Some(session) = &dumps {
        if let Err(error) = session.finish(result.is_ok()) {
            eprintln!("stage output: {error}");
            return (false, tracker);
        }
    }
    match result {
        Ok(()) => (true, tracker),
        Err(errors) => {
            diagnostics(errors);
            (false, tracker)
        }
    }
}
/// CLI status only. Library stages remain explicit and transactional.

pub fn run(args: impl IntoIterator<Item = OsString>) -> i32 {
    let args = args.into_iter().collect::<Vec<_>>();
    if args.len() == 1 && matches!(args[0].to_str(), Some("--help" | "-h")) {
        println!("{USAGE}");
        return 0;
    }

    if args.len() == 1 && args[0] == "--version" {
        println!("corboc-rs {}", env!("CARGO_PKG_VERSION"));
        return 0;
    }

    let mut options = match parse(args.into_iter()) {
        Ok(o) => o,
        Err(e) => {
            eprintln!("{e}");
            return 2;
        }
    };

    if options.command == "new" {
        let Some(name) = options.input.to_str() else {
            eprintln!("package name must be ASCII");
            return 2;
        };
        let cwd = match std::env::current_dir() {
            Ok(p) => p,
            Err(e) => {
                eprintln!("{e}");
                return 1;
            }
        };
        return match package::create(&cwd, name) {
            Ok(path) => {
                eprintln!("Created {}", path.display());
                0
            }
            Err(e) => {
                eprintln!("{e}");
                1
            }
        };
    }

    options.target = package::Target::resolve(&options.input).ok();
    if !options.watch {
        return if once(&options).0 { 0 } else { 1 };
    }
    clear_terminal();
    let (_, mut tracker) = once(&options);
    // A target resolution failure still watches its original identity.
    if tracker.inputs.roots.is_empty() && tracker.inputs.files.is_empty() {
        if package::is_source(&options.input) {
            let _ = tracker.file(&options.input);
        } else {
            let _ = tracker.root(&options.input);
        }
    }
    let mut debounce = watch::Debounce::new(tracker.before.clone());
    eprintln!(
        "Watching {} (250ms; Ctrl-C to stop)",
        options.input.display()
    );
    loop {
        std::thread::sleep(Duration::from_millis(250));
        if debounce.update(tracker.inputs.snapshot()) {
            if options.target.is_none() {
                options.target = package::Target::resolve(&options.input).ok();
            }
            clear_terminal();
            let (_, mut next) = once(&options);
            if next.inputs.roots.is_empty() && next.inputs.files.is_empty() {
                next = tracker;
                next.before = next.inputs.snapshot();
            }
            tracker = next;
            debounce = watch::Debounce::new(tracker.before.clone());
            eprintln!(
                "Watching {} (250ms; Ctrl-C to stop)",
                options.input.display()
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn options(args: &[&str]) -> Result<Options, String> {
        parse(args.iter().map(OsString::from))
    }
    #[test]
    fn build_profiles_and_targets_are_explicit_and_options_are_scoped() {
        let o = options(&[
            "build",
            "--profile",
            "debug",
            "--cpu",
            "native",
            "--tune",
            "generic",
            "--target",
            "macos-aarch64",
        ])
        .unwrap();
        assert_eq!(o.optimization.profile, profile::BuildProfile::Debug);
        assert_eq!(o.optimization.cpu.as_deref(), Some("native"));
        assert_eq!(
            o.compilation,
            Some(profile::parse_target("macos-aarch64").unwrap())
        );
        assert_eq!(
            options(&["build"]).unwrap().optimization.profile,
            profile::BuildProfile::Release
        );
        for args in [
            vec!["check", "--profile", "release"],
            vec!["emit-cpp", "--cpu", "native"],
            vec!["new", "p", "--target", "linux-x86_64"],
            vec!["build", "--profile", "fast"],
            vec!["build", "--cpu"],
            vec!["check", "--target", "wrong"],
            vec!["build", "--profile", "debug", "--profile", "release"],
        ] {
            assert!(options(&args).is_err(), "{args:?}");
        }
    }
}
