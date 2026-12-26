use std::{
    io::{BufRead, BufReader},
    path::PathBuf,
    process::{Child, Command, Output, Stdio},
    sync::{
        atomic::{AtomicUsize, Ordering},
        mpsc,
    },
    time::{Duration, Instant},
};
struct Temp(PathBuf);
impl Temp {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let path = std::env::temp_dir().join(format!(
            "corbo package cli {} {}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir(&path).unwrap();
        Self(path)
    }
    fn write(&self, path: &str, text: &str) {
        let p = self.0.join(path);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, text).unwrap();
    }
    fn command(&self) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_corboc-rs"));
        command
            .current_dir(&self.0)
            .env_remove("CORBO_STDLIB_DIR")
            .env("CORBO_CACHE_DIR", self.0.join("cache"));
        command
    }
    fn run(&self, args: &[&str]) -> Output {
        self.command().args(args).output().unwrap()
    }
}
impl Drop for Temp {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}
fn success(o: Output) {
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
}
fn timing_stages(stderr: &[u8]) -> Vec<String> {
    let text = String::from_utf8_lossy(stderr);
    let mut pending = std::collections::BTreeMap::new();
    let mut stages = vec![];
    for line in text
        .lines()
        .filter(|line| line.starts_with("corboc-timing\t"))
    {
        let fields = line.split('\t').collect::<Vec<_>>();
        match fields[1] {
            "begin" => {
                assert_eq!(fields.len(), 6);
                let id = fields[2].parse::<u64>().unwrap();
                let parent = fields[3].parse::<u64>().unwrap();
                assert!(parent == 0 || pending.contains_key(&parent));
                assert!(pending.insert(id, fields[4].to_owned()).is_none());
                fields[5].parse::<u128>().unwrap();
            }
            "end" => {
                assert_eq!(fields.len(), 4);
                let id = fields[2].parse::<u64>().unwrap();
                fields[3].parse::<u128>().unwrap();
                stages.push(pending.remove(&id).expect("stage ended without beginning"));
            }
            _ => panic!("unknown timing record"),
        }
    }
    assert!(pending.is_empty(), "unfinished timing spans: {pending:?}");
    stages
}
fn inspection_runs(path: &std::path::Path) -> Vec<PathBuf> {
    let mut runs = std::fs::read_dir(path)
        .unwrap()
        .map(|e| e.unwrap().path())
        .collect::<Vec<_>>();
    runs.sort();
    runs
}
fn inspection_index(
    run: &std::path::Path,
) -> (String, std::collections::BTreeMap<String, PathBuf>) {
    let index = std::fs::read_to_string(run.join("index.tsv")).unwrap();
    let mut stages = std::collections::BTreeMap::new();
    for line in index.lines().filter(|l| !l.starts_with('#')) {
        let columns = line.split('\t').collect::<Vec<_>>();
        assert_eq!(columns.len(), 4);
        let file = run.join(columns[0]);
        assert_eq!(
            std::fs::metadata(&file).unwrap().len(),
            columns[3].parse::<u64>().unwrap()
        );
        stages.insert(columns[1].into(), file);
    }
    assert!(
        std::fs::read_dir(run).unwrap().all(|e| e
            .unwrap()
            .path()
            .extension()
            .is_none_or(|s| s != "tmp"))
    );
    (index, stages)
}
#[test]
fn stage_inspection_persists_actual_outputs_without_changing_cpp_or_publishing_failed_stages() {
    let t = Temp::new();
    t.write("main.crb", "fn main()i64{return 42;}");
    let plain = t.run(&["emit-cpp", "main.crb"]);
    assert!(plain.status.success());
    assert!(!t.0.join("dumps").exists());
    let saved = t.run(&["emit-cpp", "main.crb", "--dump-stages", "dumps"]);
    assert!(
        saved.status.success(),
        "{}",
        String::from_utf8_lossy(&saved.stderr)
    );
    assert_eq!(plain.stdout, saved.stdout);
    let runs = inspection_runs(&t.0.join("dumps"));
    assert_eq!(runs.len(), 1);
    let (index, stages) = inspection_index(&runs[0]);
    assert!(index.contains("# status\tcomplete"));
    for stage in [
        "grammar",
        "source",
        "cst",
        "ast",
        "program",
        "symbols",
        "types",
        "ownership",
        "memory",
        "constants",
        "backend_ir",
        "cpp",
    ] {
        assert!(stages.contains_key(stage), "missing {stage}");
    }
    assert_eq!(std::fs::read(&stages["cpp"]).unwrap(), plain.stdout);
    assert!(
        std::fs::read_to_string(&stages["ownership"])
            .unwrap()
            .contains("GuardedBodyProof")
    );
    assert!(
        std::fs::read_to_string(&stages["memory"])
            .unwrap()
            .contains("reservations")
    );
    assert!(!stages.contains_key("native"));
    t.write("bad.crb", "fn main()i64{return missing;}");
    assert!(
        !t.run(&["build", "bad.crb", "-o", "bad", "--dump-stages", "failed"])
            .status
            .success()
    );
    let runs = inspection_runs(&t.0.join("failed"));
    let (index, stages) = inspection_index(&runs[0]);
    assert!(index.contains("# status\tfailed"));
    assert!(stages.contains_key("program"));
    for stage in [
        "symbols",
        "types",
        "ownership",
        "memory",
        "constants",
        "backend_ir",
        "cpp",
        "native",
    ] {
        assert!(
            !stages.contains_key(stage),
            "failed stage published {stage}"
        );
    }
    assert!(!t.0.join("bad").exists());
    t.write("blocked", "not a directory");
    assert!(
        !t.run(&[
            "build",
            "main.crb",
            "-o",
            "blocked-output",
            "--dump-stages",
            "blocked"
        ])
        .status
        .success()
    );
    assert!(!t.0.join("blocked-output").exists());
}
#[test]
fn ownership_checks_each_body_once_before_the_single_memory_walk() {
    let t = Temp::new();
    for carry in [
        "fn carry(value:i64)i64 #(return: value) {return value;}",
        "fn carry(value:i64)i64{return value+1;}",
    ] {
        t.write(
            "main.crb",
            &format!("{carry}fn main()i64{{let n=41;return carry(n);}}"),
        );
        let checked = t
            .command()
            .env("CORBO_TIMINGS", "1")
            .args(["check", "main.crb"])
            .output()
            .unwrap();
        assert!(
            checked.status.success(),
            "{}",
            String::from_utf8_lossy(&checked.stderr)
        );
        let stages = timing_stages(&checked.stderr);
        let bodies: Vec<_> = stages
            .iter()
            .enumerate()
            .filter(|(_, name)| name.starts_with("ownership.mutations.body."))
            .collect();
        assert_eq!(bodies.len(), 2);
        assert_ne!(bodies[0].1, bodies[1].1);
        let index = |name| stages.iter().position(|v| v == name).unwrap();
        // timing_stages lists completed spans, so each body precedes its level.
        assert!(bodies[0].0 < index("ownership.mutations.level.0"));
        assert!(index("ownership.mutations.level.0") < bodies[1].0);
        assert!(bodies[1].0 < index("ownership.mutations.level.1"));
        assert!(index("ownership.mutations.level.1") < index("memory.flow"));
        assert_eq!(stages.iter().filter(|s| *s == "memory.flow").count(), 1);
        assert!(!stages.iter().any(|name| matches!(
            name.as_str(),
            "ownership.call_graph" | "memory.ownership_consumers" | "memory.project"
        )));
    }
}

#[test]
fn pipeline_timings_are_opt_in_and_preserve_emitted_cpp_and_failure_boundaries() {
    let t = Temp::new();
    t.write("main.crb", "fn main()i64{return 42;}");
    let plain = t
        .command()
        .env_remove("CORBO_TIMINGS")
        .args(["emit-cpp", "main.crb"])
        .output()
        .unwrap();
    assert!(plain.status.success());
    assert!(timing_stages(&plain.stderr).is_empty());
    let details = |stderr: &[u8]| {
        String::from_utf8_lossy(stderr)
            .lines()
            .filter_map(|line| line.strip_prefix("corboc-address\t"))
            .map(|record| {
                let mut fields = record.split('\t');
                let phase = fields.next().unwrap().to_string();
                let calls = fields.next().unwrap().parse::<u64>().unwrap();
                let elapsed = fields.next().unwrap().parse::<u128>().unwrap();
                let own = fields.next().unwrap().parse::<u128>().unwrap();
                assert!(fields.next().is_none());
                assert!(own <= elapsed);
                (phase, (calls, elapsed, own))
            })
            .collect::<std::collections::BTreeMap<_, _>>()
    };
    assert!(details(&plain.stderr).is_empty());
    let timed = t
        .command()
        .env_remove("CORBO_ADDRESS_TIMINGS")
        .env("CORBO_TIMINGS", "1")
        .args(["emit-cpp", "main.crb"])
        .output()
        .unwrap();
    assert!(
        timed.status.success(),
        "{}",
        String::from_utf8_lossy(&timed.stderr)
    );
    assert_eq!(plain.stdout, timed.stdout);
    let detailed = t
        .command()
        .env("CORBO_TIMINGS", "1")
        .env("CORBO_ADDRESS_TIMINGS", "1")
        .args(["emit-cpp", "main.crb"])
        .output()
        .unwrap();
    assert!(detailed.status.success());
    assert_eq!(plain.stdout, detailed.stdout);
    assert!(details(&timed.stderr).is_empty());
    let samples = details(&detailed.stderr);
    // No implicit scan of all slots or projections during address construction.
    assert_eq!(samples.len(), 4);
    for phase in ["Reservations", "Values", "Dependencies", "Bounds"] {
        assert!(samples[phase].0 > 0, "missing {phase}");
    }
    let stages = timing_stages(&timed.stderr);
    for name in [
        "compilation",
        "package_graph",
        "source_loading",
        "grammar",
        "cst",
        "ast",
        "program",
        "symbols",
        "types",
        "ownership",
        "memory",
        "constants",
        "backend_ir",
        "cpp_emission",
    ] {
        assert!(stages.iter().any(|stage| stage == name), "missing {name}");
    }
    assert!(!stages.iter().any(|name| name.starts_with("native")));
    t.write("bad.crb", "fn main()i64{return missing;}");
    let bad = t
        .command()
        .env("CORBO_TIMINGS", "1")
        .args(["build", "bad.crb", "-o", "bad"])
        .output()
        .unwrap();
    assert!(!bad.status.success());
    let stages = timing_stages(&bad.stderr);
    assert!(stages.iter().any(|name| name == "symbols"));
    assert!(
        !stages
            .iter()
            .any(|name| name == "types" || name == "backend_ir" || name == "native")
    );
    assert!(!t.0.join("bad").exists());
}
#[test]
fn pipeline_timings_cover_native_units_and_linking_without_changing_execution() {
    if !cfg!(all(
        any(target_os = "macos", target_os = "linux"),
        any(target_arch = "x86_64", target_arch = "aarch64")
    )) {
        return;
    }
    let t = Temp::new();
    t.write("main.crb", "fn main()i64{return 42;}");
    let built = t
        .command()
        .env("CORBO_TIMINGS", "1")
        // The reverted production worker setting no longer configures analysis.
        .env("CORBO_OWNERSHIP_WORKERS", "not-a-worker-count")
        .args(["build", "main.crb", "-o", "main", "--dump-stages", "dumps"])
        .output()
        .unwrap();
    assert!(
        built.status.success(),
        "{}",
        String::from_utf8_lossy(&built.stderr)
    );
    let stages = timing_stages(&built.stderr);
    for name in [
        "native",
        "native.setup",
        "native.program",
        "native.runtime.platform",
        "native.runtime.memory",
        "native.runtime.async",
        "native.link",
    ] {
        assert!(stages.iter().any(|stage| stage == name), "missing {name}");
    }
    assert_eq!(
        Command::new(t.0.join("main")).status().unwrap().code(),
        Some(42)
    );
    let runs = inspection_runs(&t.0.join("dumps"));
    let (index, outputs) = inspection_index(&runs[0]);
    assert!(index.contains("# status\tcomplete"));
    assert!(outputs.contains_key("native"));
    let ownership=std::fs::read_to_string(&outputs["ownership"]).unwrap();
    assert!(ownership.contains("LocalOwnershipEvidence"));
    assert!(ownership.contains("conditional_stack_graph"));

    assert_eq!(
        std::fs::read(&outputs["native"]).unwrap(),
        std::fs::read(t.0.join("main")).unwrap()
    );
    assert_eq!(
        Command::new(&outputs["native"]).status().unwrap().code(),
        Some(42)
    );
    for name in [
        "ownership.inputs",
        "ownership.shapes",
        "ownership.lowering",
        "ownership.mutations.level.0",
        "memory.flow",
        "memory.placement",
        "memory.linking",
        "memory.addresses",
        "dump.ownership",
    ] {
        assert!(stages.iter().any(|stage| stage == name), "missing {name}");
    }
    assert!(
        stages
            .iter()
            .all(|stage| !stage.starts_with("ownership.round."))
    );
    assert!(
        stages
            .iter()
            .any(|stage| stage.starts_with("ownership.mutations.body."))
    );
    assert!(!stages.iter().any(|stage| {
        stage.starts_with("ownership.parallel_body.")
            || stage.starts_with("ownership.dependency_frontier.")
    }));
}
#[test]
fn new_check_and_legacy_emission_work_without_a_native_toolchain() {
    let t = Temp::new();
    success(t.run(&["new", "demo"]));
    assert!(!t.0.join("demo/.git").exists());
    let saved = std::fs::read(t.0.join("demo/package.toml")).unwrap();
    assert!(!t.run(&["new", "demo"]).status.success());
    assert_eq!(std::fs::read(t.0.join("demo/package.toml")).unwrap(), saved);
    let checked = t
        .command()
        .env("PATH", "")
        .args(["check", "demo"])
        .output()
        .unwrap();
    success(checked);
    assert!(!t.0.join("demo/build").exists());
    success(t.run(&["emit-cpp", "demo/src/main.crb", "-o", "main.cpp"]));
    assert!(
        std::fs::read_to_string(t.0.join("main.cpp"))
            .unwrap()
            .contains("corbo_entry")
    );
    t.write("standalone.corbo", "fn library(){}");
    success(
        t.command()
            .env("PATH", "")
            .args(["check", "standalone.corbo"])
            .output()
            .unwrap(),
    );
    for args in [
        vec!["build", "--watch"],
        vec!["check", "-o", "bad"],
        vec!["check", "demo", "extra"],
        vec!["new", "../escape"],
        vec!["build", "-o"],
        vec!["check", "--watch", "--watch"],
    ] {
        assert!(!t.run(&args).status.success(), "{args:?}");
    }
}
#[test]
fn native_build_defaults_overrides_and_failure_publication() {
    if !cfg!(all(
        any(target_os = "macos", target_os = "linux"),
        any(target_arch = "x86_64", target_arch = "aarch64")
    )) {
        return;
    }
    let t = Temp::new();
    success(t.run(&["new", "demo"]));
    t.write(
        "demo/package.toml",
        "[package]\nname='demo'\n[bin]\nname='chosen-name'\n",
    );
    t.write(
        "demo/src/main.crb",
        "use demo::math::value;fn main()i64{return value();}",
    );
    t.write("demo/src/math/a.crb", "pub fn value()i64{return 42;}");
    success(t.run(&["build", "demo"]));
    let binary = t.0.join("demo/build/chosen-name");
    assert_eq!(Command::new(&binary).status().unwrap().code(), Some(42));
    let saved = std::fs::read(&binary).unwrap();
    let failure = t
        .command()
        .env("CXX", "/not/a/compiler")
        .args(["build", "demo"])
        .output()
        .unwrap();
    assert!(!failure.status.success());
    assert_eq!(std::fs::read(&binary).unwrap(), saved);
    assert!(
        std::fs::read_dir(binary.parent().unwrap())
            .unwrap()
            .all(|e| !e
                .unwrap()
                .file_name()
                .to_string_lossy()
                .starts_with(".corboc-"))
    );
    success(t.run(&["build", "demo", "-o", "explicit program"]));
    assert_eq!(
        Command::new(t.0.join("explicit program"))
            .status()
            .unwrap()
            .code(),
        Some(42)
    );
    t.write("single.corbo", "fn main()i64{return 7;}");
    success(t.run(&[
        "build",
        "single.corbo",
        "--profile",
        "debug",
        "--cpu",
        "native",
        "--tune",
        "native",
    ]));
    assert_eq!(
        Command::new(t.0.join("build/single"))
            .status()
            .unwrap()
            .code(),
        Some(7)
    );
    assert!(
        !t.run(&["build", "single.corbo", "-o", "missing/parent/program"])
            .status
            .success()
    );
}
struct Watch {
    child: Child,
    lines: mpsc::Receiver<String>,
}
impl Watch {
    fn start(t: &Temp, args: &[&str]) -> Self {
        let mut child = t
            .command()
            .args(args)
            .stderr(Stdio::piped())
            .stdout(Stdio::null())
            .spawn()
            .unwrap();
        let stderr = child.stderr.take().unwrap();
        let (send, lines) = mpsc::channel();
        std::thread::spawn(move || {
            for line in BufReader::new(stderr).lines() {
                let Ok(line) = line else { break };
                if send.send(line).is_err() {
                    break;
                }
            }
        });
        Self { child, lines }
    }
    fn pass(&mut self) -> String {
        let end = Instant::now() + Duration::from_secs(30);
        let mut output = String::new();
        loop {
            let line = self
                .lines
                .recv_timeout(end.saturating_duration_since(Instant::now()))
                .unwrap_or_else(|e| panic!("watch timeout {e}: {output}"));
            output.push_str(&line);
            output.push('\n');
            if line.starts_with("Watching ") {
                return output;
            }
        }
    }
    fn quiet(&self) {
        assert!(
            self.lines.recv_timeout(Duration::from_millis(850)).is_err(),
            "ignored input triggered a watch check"
        );
    }
}
impl Drop for Watch {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}
#[test]
fn standalone_watch_recovers_from_errors_atomic_saves_and_deletion() {
    let t = Temp::new();
    t.write("single.crb", "fn main(){missing;}");
    let mut w = Watch::start(&t, &["check", "--watch", "single.crb"]);
    let initial = w.pass();
    assert!(initial.contains("syntax"), "{initial}");
    t.write("single.crb", "fn main(){}");
    assert!(w.pass().contains("Finished check"));
    t.write("unrelated.crb", "bad syntax");
    w.quiet();
    t.write("replacement.tmp", "fn main()i64{return unknown;}");
    std::fs::rename(t.0.join("replacement.tmp"), t.0.join("single.crb")).unwrap();
    let error = w.pass();
    assert!(error.contains("unknown name"), "{error}");
    std::fs::remove_file(t.0.join("single.crb")).unwrap();
    assert!(w.pass().contains("selected source file is missing"));
    t.write("single.crb", "fn main(){}");
    assert!(w.pass().contains("Finished check"));
    assert!(!t.0.join("build").exists());
}
#[test]
fn package_file_watch_refreshes_dependencies_and_preserves_manifest_context() {
    let t = Temp::new();
    t.write(
        "app/package.toml",
        "[package]\nname='app'\n[dependencies]\nlib={path='../a'}",
    );
    t.write("app/src/main.crb", "broken unrelated main");
    t.write(
        "app/src/selected/a.crb",
        "use lib::value;fn selected()i64{return value();}",
    );
    for folder in ["a", "b"] {
        t.write(&format!("{folder}/package.toml"), "[package]\nname='lib'");
        t.write(
            &format!("{folder}/src/a.crb"),
            "pub fn value()i64{return 1;}",
        );
    }
    t.write(
        "a/package.toml",
        "[package]\nname='lib'\n[dependencies]\nleaf={path='../leaf'}",
    );
    t.write(
        "a/src/a.crb",
        "use leaf::answer;pub fn value()i64{return answer();}",
    );
    t.write("leaf/package.toml", "[package]\nname='leaf'");
    t.write("leaf/src/a.crb", "pub fn answer()i64{return 1;}");
    let mut w = Watch::start(&t, &["check", "app/src/selected/a.crb", "--watch"]);
    assert!(w.pass().contains("Finished check"));
    t.write("leaf/src/a.crb", "pub fn answer()i64{return missing;}");
    assert!(w.pass().contains("leaf/src/a.crb"));
    t.write("leaf/src/a.crb", "pub fn answer()i64{return 2;}");
    assert!(w.pass().contains("Finished check"));
    t.write("a/src/a.crb", "pub fn value()i64{return unknown;}");
    let error = w.pass();
    assert!(
        error.contains("a/src/a.crb") && error.contains("unknown name"),
        "{error}"
    );
    t.write(
        "app/package.toml",
        "[package]\nname='app'\n[dependencies]\nlib={path='../b'}",
    );
    assert!(w.pass().contains("Finished check"));
    t.write("b/src/a.crb", "pub fn value()i64{return missing;}");
    assert!(w.pass().contains("b/src/a.crb"));
    t.write("b/src/a.crb", "pub fn value()i64{return 2;}");
    assert!(w.pass().contains("Finished check"));
    t.write("leaf/src/a.crb", "pub fn answer()i64{return unknown;}");
    w.quiet();
    for folder in ["app/build", "app/target", "app/.hidden", "app/node_modules"] {
        t.write(&format!("{folder}/bad.crb"), "bad");
    }
    w.quiet();
    std::fs::remove_file(t.0.join("app/package.toml")).unwrap();
    let error = w.pass();
    assert!(
        error.contains("package.toml") && !error.contains("Finished check"),
        "{error}"
    );
    t.write(
        "app/package.toml",
        "[package]\nname='app'\n[dependencies]\nlib={path='../b'}",
    );
    assert!(w.pass().contains("Finished check"));
}
#[test]
fn pinned_git_dependencies_are_cached_by_commit_and_checked_for_mutations() {
    let t = Temp::new();
    t.write("repo/package.toml", "[package]\nname='lib'");
    t.write("repo/src/a.crb", "pub fn value()i64{return 4;}");
    let git = |args: &[&str]| {
        let o = Command::new("git")
            .current_dir(t.0.join("repo"))
            .args(args)
            .env("GIT_AUTHOR_NAME", "Jabar")
            .env("GIT_COMMITTER_NAME", "Jabar")
            .env("GIT_AUTHOR_EMAIL", "fixture@example.invalid")
            .env("GIT_COMMITTER_EMAIL", "fixture@example.invalid")
            .output()
            .unwrap();
        assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
        String::from_utf8_lossy(&o.stdout).trim().to_owned()
    };
    git(&["init", "--quiet"]);
    git(&["add", "."]);
    git(&["commit", "--quiet", "-m", "fixture"]);
    let rev = git(&["rev-parse", "HEAD"]);
    t.write(
        "app/package.toml",
        &format!("[package]\nname='app'\n[dependencies]\nlib={{git='../repo',rev='{rev}'}}"),
    );
    t.write(
        "app/src/main.crb",
        "use lib::value;fn main()i64{return value();}",
    );
    success(t.run(&["check", "app"]));
    std::fs::remove_dir_all(t.0.join("repo")).unwrap();
    success(t.run(&["check", "app"]));
    let cached = std::fs::read_dir(t.0.join("cache"))
        .unwrap()
        .map(|e| e.unwrap().path())
        .find(|p| p.join("src/a.crb").exists())
        .unwrap();
    std::fs::write(cached.join("src/a.crb"), "tampered").unwrap();
    let error = t.run(&["check", "app"]);
    assert!(!error.status.success());
    assert!(String::from_utf8_lossy(&error.stderr).contains("local modifications"));
}

#[cfg(unix)]
#[test]
fn installed_compiler_discovers_std_through_an_executable_alias() {
    let t = Temp::new();
    let installed = t.0.join("install/bin/corboc-rs");
    std::fs::create_dir_all(installed.parent().unwrap()).unwrap();
    std::fs::copy(env!("CARGO_BIN_EXE_corboc-rs"), &installed).unwrap();
    t.write(
        "install/share/corbo/stdlib/src/a.crb",
        "pub fn answer()i64{return 42;}",
    );
    t.write(
        "library.crb",
        "use std::answer;fn library()i64{return answer();}",
    );
    let alias = t.0.join("compiler-alias");
    std::os::unix::fs::symlink(&installed, &alias).unwrap();
    let output = Command::new(alias)
        .current_dir(&t.0)
        .env_remove("CORBO_STDLIB_DIR")
        .args(["check", "library.crb"])
        .output()
        .unwrap();
    success(output);
    assert!(!t.0.join("build").exists());
}

#[test]
fn closure_source_passes_the_shared_pipeline_and_runs_as_native_binary() {
    let t = Temp::new();
    t.write(
        "closure.corbo",
        "fn main()i64{let n=7;let f=|x:i64|{n+x};return f(3);}",
    );
    success(t.run(&["check", "closure.corbo"]));
    success(t.run(&["build", "closure.corbo", "-o", "closure"]));
    assert_eq!(
        Command::new(t.0.join("closure")).status().unwrap().code(),
        Some(10)
    );
}

#[test]
fn generic_alias_specializations_pass_the_shared_pipeline_and_run() {
    let t = Temp::new();
    t.write("generic.corbo", "#(type:T)fn identity(value:T)T #(return: value) {return value;}fn main()i64{let f=identity;let a=f(4);let b=f<u8>(3);if b==3{a+=1;}return a;}");
    success(t.run(&["check", "generic.corbo"]));
    success(t.run(&["build", "generic.corbo", "-o", "generic"]));
    assert_eq!(
        Command::new(t.0.join("generic")).status().unwrap().code(),
        Some(5)
    );
}

#[test]
fn migrated_std_modules_use_the_shared_source_to_binary_pipeline() {
    let t = Temp::new();
    let stdlib = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("stdlib/src");
    t.write(
        "stdlib.crb",
        r#"
use std::num::min_i64;
use std::time::Duration;
use std::text::{SliceError, Utf8Error};
fn main() i64 {
    let left = 7;
    let right = 3;
    let small = min_i64(left, right);
    if small != 3 || left != 7 || right != 3 { return 1; }
    let seconds = Duration::from_secs(2);
    if seconds.as_nanos() != 2000000000 { return 2; }
    let millis = Duration::from_millis(3);
    if millis.as_nanos() != 3000000 { return 3; }
    let nanos = Duration::from_nanos(5);
    if nanos.as_nanos() != 5 { return 4; }
    let result = 0;
    let error = SliceError::OutOfBounds;
    match error {
        SliceError::OutOfBounds => { result += 20; },
        SliceError::NotCharBoundary => { return 5; }
    }
    let other = SliceError::NotCharBoundary;
    match other {
        SliceError::NotCharBoundary => { result += 10; },
        _ => { return 6; }
    }
    let utf8 = Utf8Error::InvalidEncoding;
    match utf8 { Utf8Error::InvalidEncoding => { result += 12; } }
    return result;
}
"#,
    );
    for args in [
        vec!["check", "stdlib.crb"],
        vec!["build", "stdlib.crb", "-o", "stdlib"],
    ] {
        success(
            t.command()
                .env("CORBO_STDLIB_DIR", &stdlib)
                .args(args)
                .output()
                .unwrap(),
        );
    }
    assert_eq!(
        Command::new(t.0.join("stdlib")).status().unwrap().code(),
        Some(42)
    );
}

#[test]
fn migrated_std_duration_preserves_checked_overflow() {
    let t = Temp::new();
    let stdlib = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("stdlib/src");
    t.write("overflow.crb", "use std::time::Duration;fn main()i64{let value=Duration::from_secs(18446744073709551615);return 0;}");
    success(
        t.command()
            .env("CORBO_STDLIB_DIR", &stdlib)
            .args(["build", "overflow.crb", "-o", "overflow"])
            .output()
            .unwrap(),
    );
    let output = Command::new(t.0.join("overflow")).output().unwrap();
    assert!(!output.status.success());
    assert!(
        String::from_utf8_lossy(&output.stderr).contains("overflow"),
        "{output:?}"
    );
}

#[test]
fn migrated_std_native_time_uses_constant_pointer_bindings_and_ordinary_results() {
    let t = Temp::new();
    let stdlib = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("stdlib/src");
    t.write("clock.crb", "use std::{Result,Option};use std::sys::time::{clock,pause};use std::time::{Duration,Instant};fn main()i64{let (status,before)=clock();if status!=0{return 1;}let delay:u64=1;if pause(delay)!=0{return 2;}let (after_status,after)=clock();if after_status!=0||after<before{return 3;}if let value=Option::Some(42){if value!=42{return 4;}}else{return 5;}if let instant=Instant::now(){let delta=Duration::from_nanos(0);let deadline=instant.after(delta);if let remaining=deadline.remaining(){if remaining.as_nanos()!=0{return 6;}}else{return 7;}if let elapsed=instant.elapsed(){return 42;}else{return 8;}}return 9;}");
    for args in [
        vec!["check", "clock.crb"],
        vec!["build", "clock.crb", "-o", "clock"],
    ] {
        success(
            t.command()
                .env("CORBO_STDLIB_DIR", &stdlib)
                .args(args)
                .output()
                .unwrap(),
        );
    }
    assert_eq!(
        Command::new(t.0.join("clock")).status().unwrap().code(),
        Some(42)
    );
}

#[test]
fn migrated_std_io_options_preserve_public_flags_metadata_and_variants() {
    let t = Temp::new();
    let stdlib = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("stdlib/src");
    t.write("options.crb","use std::io::{FileStats,FileMode,FilePerm,SeekFrom};fn main()i64{let info=FileStats::new(123);if info.size()!=123{return 1;}if FileMode::CREATE_NEW!=(FileMode::CREATE|FileMode::EXCLUSIVE){return 2;}if FileMode::READ_WRITE!=FileMode::read_write(){return 3;}let permission=FilePerm::Perm(420);let offset=SeekFrom::Current(-7);let result=0;match permission{FilePerm::Perm(bits)=>{if bits==420{result+=35;}else{return 4;}},FilePerm::DefaultMode=>{return 5;}}match offset{SeekFrom::Current(delta)=>{result-=delta;},_=>{return 6;}}return result;}");
    success(
        t.command()
            .env("CORBO_STDLIB_DIR", &stdlib)
            .args(["build", "options.crb", "-o", "options"])
            .output()
            .unwrap(),
    );
    assert_eq!(
        Command::new(t.0.join("options")).status().unwrap().code(),
        Some(42)
    );
}

#[test]
fn migrated_std_result_and_option_use_generic_variants_and_shared_propagation() {
    let t = Temp::new();
    let stdlib = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("stdlib/src");
    t.write(
        "results.crb",
        r#"
use std::{Result, Option};
enum Code { Missing }
fn step(found:read bool) Result<i64,Code> {
    if found { return Result::Ok(21); }
    return Result::Err(Code::Missing);
}
fn propagate(found:read bool) Result<i64,Code> {
    let value=step(found)?;
    return Result::Ok(value*2);
}
fn optional(found:read bool) Option<i64> {
    if found { return Option::Some(42); }
    return Option::None;
}
fn main() i64 {
    let yes=true;
    let no=false;
    if let value=propagate(yes) { if value!=42 { return 1; } } else { return 2; }
    let failure=propagate(no);
    match failure {
        Result::Err(code)=>{match code { Code::Missing=>{} }},
        _=>{return 3;}
    }
    if let value=optional(no) { return 4; }
    if let value=optional(yes) { return value; }
    return 5;
}
"#,
    );
    for args in [
        vec!["check", "results.crb"],
        vec!["build", "results.crb", "-o", "results"],
    ] {
        success(
            t.command()
                .env("CORBO_STDLIB_DIR", &stdlib)
                .args(args)
                .output()
                .unwrap(),
        );
    }
    assert_eq!(
        Command::new(t.0.join("results")).status().unwrap().code(),
        Some(42)
    );
}

#[test]
fn migrated_std_timer_wait_and_sleep_use_shared_planned_storage() {
    let t = Temp::new();
    let stdlib = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("stdlib/src");
    t.write("timer.crb", "use std::time::{Duration,Instant,Timer,sleep};fn main()i64{let zero=Duration::from_nanos(0);if let timer=Timer::after(zero){if let done=timer.wait(){}else{return 1;}if let done=timer.wait(){}else{return 2;}}else{return 3;}if let instant=Instant::now(){let timer=Timer::at(instant);if let done=timer.wait(){}else{return 6;}}else{return 7;}if let done=sleep(zero){}else{return 4;}let short=Duration::from_millis(2);if let done=sleep(short){return 42;}return 5;}");
    for args in [
        vec!["check", "timer.crb"],
        vec!["build", "timer.crb", "-o", "timer"],
    ] {
        success(
            t.command()
                .env("CORBO_STDLIB_DIR", &stdlib)
                .args(args)
                .output()
                .unwrap(),
        );
    }
    assert_eq!(
        Command::new(t.0.join("timer")).status().unwrap().code(),
        Some(42)
    );
}

fn copy_std_sources(source: &std::path::Path, dest: &std::path::Path) {
    std::fs::create_dir_all(dest).unwrap();
    for entry in std::fs::read_dir(source).unwrap() {
        let entry = entry.unwrap();
        let path = entry.path();
        if path.is_dir() {
            copy_std_sources(&path, &dest.join(entry.file_name()));
        } else if path.extension().is_some_and(|s| s == "crb") {
            std::fs::copy(&path, dest.join(entry.file_name())).unwrap();
        }
    }
}

#[test]
fn migrated_std_timer_propagates_clock_failure_and_restores_its_receiver() {
    let t = Temp::new();
    let stdlib = t.0.join("stdlib");
    copy_std_sources(
        &PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("stdlib/src"),
        &stdlib,
    );
    // The real Timer/Instant sources are unchanged. This ordinary test clock
    // succeeds at construction and fails inside wait; it uses the same pipeline.
    std::fs::write(
        stdlib.join("sys/time/time.crb"),
        r#"
        pub fn clock()(i64,u64){
            let status:i64=0;let ticks:u64=0;
            unchecked{let output=addrof(status);@c++(includes={"stdint.h"}){
                static int calls=0;
                if(calls++!=0){*static_cast<int64_t*>(${output})=-1;}
            }}
            return(status,ticks);
        }
        pub fn pause(nanos:read u64)i64{return 0;}
    "#,
    )
    .unwrap();
    t.write("failed_timer.crb", "use std::{Result};use std::time::{Timer,Duration,Error};fn main()i64{let zero=Duration::from_nanos(0);if let timer=Timer::after(zero){let first=timer.wait();match first{Result::Err(error)=>{match error{Error::ClockFailure=>{},_=>{return 1;}}},_=>{return 2;}}let second=timer.wait();match second{Result::Err(error)=>{match error{Error::ClockFailure=>{return 42;},_=>{return 3;}}},_=>{return 4;}}}return 5;}");
    for args in [
        vec!["check", "failed_timer.crb"],
        vec!["build", "failed_timer.crb", "-o", "failed_timer"],
    ] {
        success(
            t.command()
                .env("CORBO_STDLIB_DIR", &stdlib)
                .args(args)
                .output()
                .unwrap(),
        );
    }
    assert_eq!(
        Command::new(t.0.join("failed_timer"))
            .status()
            .unwrap()
            .code(),
        Some(42)
    );
}

#[test]
fn migrated_std_ipv4_preserves_octet_order_ports_and_input_restitution() {
    let t = Temp::new();
    let stdlib = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("stdlib/src");
    t.write(
        "ipv4.crb",
        r#"
use std::net::ipv4::{Addr,SocketAddr,from_parts};
fn main() i64 {
    let a:u8=192;
    let b:u8=168;
    let c:u8=1;
    let d:u8=7;
    let port:u16=65535;
    let ip=Addr::new(a,b,c,d);
    let endpoint=SocketAddr::new(ip,port);
    if endpoint.ipv4_bits()!=3232235783 || endpoint.port()!=65535 { return 1; }
    if a!=192 || b!=168 || c!=1 || d!=7 || port!=65535 { return 2; }
    let again=SocketAddr::new(ip,port);
    if again.ipv4_bits()!=3232235783 { return 3; }
    let all=from_parts(4294967295,65535);
    if all.ipv4_bits()!=4294967295 || all.port()!=65535 { return 4; }
    let zero=from_parts(0,0);
    if zero.ipv4_bits()!=0 || zero.port()!=0 { return 5; }
    let order=from_parts(16909060,80);
    if order.ipv4_bits()!=16909060 || order.port()!=80 { return 6; }
    return 42;
}
"#,
    );
    for args in [
        vec!["check", "ipv4.crb"],
        vec!["build", "ipv4.crb", "-o", "ipv4"],
    ] {
        success(
            t.command()
                .env("CORBO_STDLIB_DIR", &stdlib)
                .args(args)
                .output()
                .unwrap(),
        );
    }
    assert_eq!(
        Command::new(t.0.join("ipv4")).status().unwrap().code(),
        Some(42)
    );
}

#[test]
fn migrated_std_datagrams_and_socket_errors_use_ordinary_storage_and_variants() {
    let t = Temp::new();
    let stdlib = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("stdlib/src");
    t.write("datagram.crb", r#"
use std::net::{datagram,SocketError};
fn main() i64 {
    let size:u64=123;
    let peer:u64=1108152156240;
    let message=datagram(size,peer);
    if message.count()!=123 || size!=123 || peer!=1108152156240 { return 1; }
    let sender=message.sender();
    if sender.ipv4_bits()!=16909060 || sender.port()!=80 { return 2; }
    let empty=datagram(0,0);
    let zero=empty.sender();
    if empty.count()!=0 || zero.ipv4_bits()!=0 || zero.port()!=0 { return 3; }
    let max=datagram(65535,281474976710655);
    let broadcast=max.sender();
    if max.count()!=65535 || broadcast.ipv4_bits()!=4294967295 || broadcast.port()!=65535 { return 4; }
    let code:i64=-7;
    let error=SocketError::Os(code);
    let total=0;
    match error { SocketError::Os(value)=>{if value!=-7{return 5;}total=20;},_=>{return 6;} }
    let address=SocketError::AddressInUse;
    match address {SocketError::AddressInUse=>{total+=10;},_=>{return 7;}}
    let refused=SocketError::ConnectionRefused;
    match refused {SocketError::ConnectionRefused=>{total+=8;},_=>{return 8;}}
    let large=SocketError::DatagramTooLarge;
    match large {SocketError::DatagramTooLarge=>{total+=4;},_=>{return 9;}}
    if code!=-7 { return 10; }
    return total;
}
"#);
    for args in [
        vec!["check", "datagram.crb"],
        vec!["build", "datagram.crb", "-o", "datagram"],
    ] {
        success(
            t.command()
                .env("CORBO_STDLIB_DIR", &stdlib)
                .args(args)
                .output()
                .unwrap(),
        );
    }
    assert_eq!(
        Command::new(t.0.join("datagram")).status().unwrap().code(),
        Some(42)
    );
}

#[test]
fn repeated_call_results_preserve_cleanup_and_restitution_on_success_and_propagation() {
    let t = Temp::new();
    let stdlib = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("stdlib/src");
    t.write(
        "retry.crb",
        r#"
use std::Result;
fn mark(code:read i64){
    let value=code;
    unchecked {
        let p=addrof(value);
        @c++(includes={"stdio.h","stdint.h"}){putchar(*static_cast<int64_t*>(${p}));}
    }
}
struct Token {
    counter:i64;
    new(counter:i64) { self.counter=counter; }
    fn address_check(self,remember:read bool) bool {
        let same=false;
        unchecked {
            let object=addrof(self);
            let output=addrof(same);
            @c++(includes={"stdint.h"}) {
                static uintptr_t expected=0;
                const uintptr_t actual=reinterpret_cast<uintptr_t>(${object});
                if(${remember}){expected=actual;}
                *static_cast<bool*>(${output})=expected==actual;
            }
        }
        return same;
    }
    fn clean(self) {
        let remember=false;
        if !self.address_check(remember) { let zero=0;let invalid=1/zero; }
        mark(self.counter+1);
    }
}
struct Failure {
    counter:i64;
    new(counter:i64) { self.counter=counter; }
    fn address_check(self,remember:read bool) bool {
        let same=false;
        unchecked {
            let object=addrof(self);
            let output=addrof(same);
            @c++(includes={"stdint.h"}) {
                static uintptr_t expected=0;
                const uintptr_t actual=reinterpret_cast<uintptr_t>(${object});
                if(${remember}){expected=actual;}
                *static_cast<bool*>(${output})=expected==actual;
            }
        }
        return same;
    }
    fn clean(self) {
        let remember=false;
        if !self.address_check(remember) { let zero=0;let invalid=1/zero; }
        mark(self.counter+1);
    }
}
fn step(counter:i64,left:i64,fail:read bool) Result<Token,Failure> {
    left-=1;
    let remember=true;
    if left==0 && fail {
        let error=Failure::new(counter);
        let recorded=error.address_check(remember);
        return Result::Err(error);
    }
    let token=Token::new(counter);
    counter+=1;
    let recorded=token.address_check(remember);
    return Result::Ok(token);
}
fn retry(counter:i64,left:i64,fail:read bool) Result<(),Failure> {
    loop {
        let token=step(counter,left,fail)?;
        if left==0 { return Result::Ok(()); }
    }
}
fn main() i64 {
    let counter=0;
    let left=3;
    let fail=false;
    { let result=retry(counter,left,fail);
      match result { Result::Ok(done)=>{}, _=>{return 1;} }
    }
    if counter!=3 || left!=0 || fail { return 2; }
    left=4;
    fail=true;
    { let result=retry(counter,left,fail);
      match result {
        Result::Err(error)=>{if error.counter!=6{return 3;}},
        _=>{return 4;}
      }
    }
    if counter!=6 || left!=0 || !fail { return 5; }
    return 42;
}
"#,
    );
    for args in [
        vec!["check", "retry.crb"],
        vec!["build", "retry.crb", "-o", "retry"],
    ] {
        success(
            t.command()
                .env("CORBO_STDLIB_DIR", &stdlib)
                .args(args)
                .output()
                .unwrap(),
        );
    }
    let output = Command::new(t.0.join("retry")).output().unwrap();
    assert_eq!(output.status.code(), Some(42));
    // Three successful attempts, three retries and one propagated failure.
    assert_eq!(output.stdout, [1, 2, 3, 4, 5, 6, 7]);
}

#[test]
fn nested_error_payload_with_a_temporary_field_stops_before_planning() {
    let t = Temp::new();
    let stdlib = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("stdlib/src");
    t.write(
        "nested_error.crb",
        include_str!("../docs/reproducers/ownership-nested-error.crb"),
    );
    let output = t
        .command()
        .env("CORBO_STDLIB_DIR", &stdlib)
        .args(["build", "nested_error.crb", "-o", "nested_error"])
        .output()
        .unwrap();
    assert!(!output.status.success());
    let diagnostic = String::from_utf8_lossy(&output.stderr);
    assert!(
        diagnostic.contains("ownership") && diagnostic.contains("CORE-07"),
        "{diagnostic}"
    );
    assert!(!t.0.join("nested_error").exists());
    assert!(!t.0.join("nested_error.cpp").exists());
}

#[test]
fn repeated_escape_stops_at_planning_without_publishing_a_binary() {
    let t = Temp::new();
    t.write(
        "escape.crb",
        concat!(
            "struct Leaf{n:u64;new(){self.n=1;}}struct Holder{leaf:Leaf;}",
            "fn leaf()Leaf{return Leaf::new();}",
            "fn repeat(holder:Holder,n:i64){while n>0{if n>1{holder.leaf=leaf();}n-=1;}}",
            "fn main(){}"
        ),
    );
    let result = t.run(&["build", "escape.crb", "-o", "escape"]);
    assert!(!result.status.success());
    let diagnostic = String::from_utf8_lossy(&result.stderr);
    assert!(
        diagnostic.contains("memory planning") && diagnostic.contains("RepeatedEscape"),
        "{diagnostic}"
    );
    assert!(!t.0.join("escape").exists());
    assert!(!t.0.join("escape.cpp").exists());
}

#[test]
fn finite_sequence_push_and_retained_cleanup_build_through_the_driver() {
    for (source, cleanups) in [
        (include_str!("../docs/reproducers/sequence-push.crb"), 0),
        (
            include_str!("../docs/reproducers/sequence-push-retained.crb"),
            1,
        ),
    ] {
        let t = Temp::new();
        t.write("push.crb", source);
        success(t.run(&["check", "push.crb"]));
        success(t.run(&["build", "push.crb", "-o", "push"]));
        let output = Command::new(t.0.join("push")).output().unwrap();
        assert_eq!(output.status.code(), Some(0));
        assert_eq!(output.stdout, vec![1; cleanups]);
        success(t.run(&["emit-cpp", "push.crb", "-o", "push.cpp"]));
        assert!(t.0.join("push.cpp").exists());
    }
}

#[test]
fn raw_byte_push_and_index_execute_through_the_driver() {
    let t = Temp::new();
    t.write("raw.crb", "#(datastack:region_size=1K)struct Bytes{data:[u8];new(){}}fn append(values:[u8],item:retain u8){values.push(item);}fn main()i64{let bytes=Bytes::new();append(bytes.data,7);if bytes.data[0]!=7{return 1;}return 42;}");
    success(t.run(&["check", "raw.crb"]));
    success(t.run(&["build", "raw.crb", "-o", "raw"]));
    success(t.run(&["emit-cpp", "raw.crb", "-o", "raw.cpp"]));
    assert_eq!(
        Command::new(t.0.join("raw")).status().unwrap().code(),
        Some(42)
    );
}

#[cfg(target_os = "macos")]
#[test]
fn migrated_std_darwin_descriptor_metadata_seek_close_and_errors_run_natively() {
    let t = Temp::new();
    let stdlib = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("stdlib/src");
    t.write(
        "descriptors.crb",
        r#"
use std::sys::unix::native::{stats,seek,close,sync_all,unsupported_permissions};
fn main() i64 {
    let fd:i64=-1;
    unchecked {
        let output=addrof(fd);
        @c++(includes={"stdio.h","unistd.h","stdint.h","stdlib.h"}) {
            FILE* file=tmpfile();
            if(!file){abort();}
            const int handle=dup(fileno(file));
            fclose(file);
            if(handle<0 || ::write(handle,"corbo",5)!=5){abort();}
            *static_cast<int64_t*>(${output})=handle;
        }
    }
    let original=fd;
    let (status,size,permissions)=stats(fd);
    if status!=0 || size!=5 || permissions>511 || fd!=original {return 1;}
    let (begin_status,begin)=seek(fd,0,0);
    if begin_status!=0 || begin!=0 {return 2;}
    let (move_status,moved)=seek(fd,3,1);
    if move_status!=0 || moved!=3 {return 3;}
    let (end_status,end)=seek(fd,-1,2);
    if end_status!=0 || end!=4 {return 4;}
    let invalid:i64=9223372036854775807;
    let (bad_status,bad_size,bad_permissions)=stats(invalid);
    if bad_status>=0 || bad_size!=0 || bad_permissions!=0 {return 5;}
    let (bad_seek,bad_position)=seek(fd,0,invalid);
    if bad_seek>=0 || bad_position!=0 || sync_all(invalid)>=0 {return 6;}
    if unsupported_permissions()!=-45 {return 7;}
    close(fd);
    let (closed_status,closed_size,closed_permissions)=stats(fd);
    if closed_status>=0 || closed_size!=0 || closed_permissions!=0 {return 8;}
    return 42;
}
"#,
    );
    for args in [
        vec!["check", "descriptors.crb"],
        vec!["build", "descriptors.crb", "-o", "descriptors"],
    ] {
        success(
            t.command()
                .env("CORBO_STDLIB_DIR", &stdlib)
                .args(args)
                .output()
                .unwrap(),
        );
    }
    assert_eq!(
        Command::new(t.0.join("descriptors"))
            .status()
            .unwrap()
            .code(),
        Some(42)
    );
}

#[test]
fn sequence_partial_regions_execute_and_overlap_still_stops_the_driver() {
    let t = Temp::new();
    t.write("partial.crb", "#(datastack:region_size=1K)struct Bytes{data:[u8];new(){}}fn inspect(data:[u8]){let first:=data[0];let middle:=data[1..3];let last=data[3];}fn main(){let bytes=Bytes::new();bytes.data.push(1);bytes.data.push(2);bytes.data.push(3);bytes.data.push(4);inspect(bytes.data);}");
    success(t.run(&["check", "partial.crb"]));
    success(t.run(&["build", "partial.crb", "-o", "partial"]));
    success(t.run(&["emit-cpp", "partial.crb", "-o", "partial.cpp"]));
    assert!(
        Command::new(t.0.join("partial"))
            .status()
            .unwrap()
            .success()
    );
    t.write(
        "overlap.crb",
        "fn inspect(data:[u8]){let held:=data[0..3];let overlapping:=data[2];}fn main(){}",
    );
    let result = t.run(&["check", "overlap.crb"]);
    assert!(!result.status.success());
    assert!(String::from_utf8_lossy(&result.stderr).contains("ownership"));
}

#[test]
fn migrated_std_byte_equality_uses_sequence_primitives_through_native_execution() {
    let t = Temp::new();
    let stdlib = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("stdlib/src");
    t.write(
        "bytes.crb",
        r#"
use std::bytes::content_eq;
#(datastack:region_size=1K)
struct Bytes { data:[u8]; new(){} }
fn three(a:retain u8,b:retain u8,c:retain u8) Bytes {
    let value=Bytes::new();
    value.data.push(a);value.data.push(b);value.data.push(c);
    return value;
}
fn main() i64 {
    let empty=Bytes::new();let also_empty=Bytes::new();
    if !content_eq(empty.data,also_empty.data) { return 1; }
    if empty.data.len()!=0 || empty.data.capacity()!=1024 { return 2; }
    let a=three(1,2,3);let b=three(1,2,3);
    if !content_eq(a.data,b.data) { return 3; }
    if a.data.len()!=3 || a.data.capacity()!=1024 { return 4; }
    let first=three(9,2,3);let middle=three(1,9,3);let last=three(1,2,9);
    if content_eq(a.data,first.data) { return 5; }
    if content_eq(a.data,middle.data) { return 6; }
    if content_eq(a.data,last.data) { return 7; }
    if content_eq(a.data,empty.data) { return 8; }
    {
        let left:=a.data[1..3];let right:=b.data[1..3];
        if left.len()!=2 || left.capacity()!=2 { return 9; }
        if !content_eq(left,right) { return 10; }
    }
    if a.data.len()!=3 || a.data.capacity()!=1024 { return 11; }
    {
        let left:=a.data[1..1];let right:=b.data[2..2];
        if left.len()!=0 || left.capacity()!=0 { return 12; }
        if !content_eq(left,right) { return 13; }
    }
    return 42;
}
"#,
    );
    for args in [
        vec!["check", "bytes.crb"],
        vec!["emit-cpp", "bytes.crb", "-o", "bytes.cpp"],
        vec!["build", "bytes.crb", "-o", "bytes"],
    ] {
        success(
            t.command()
                .env("CORBO_STDLIB_DIR", &stdlib)
                .args(args)
                .output()
                .unwrap(),
        );
    }
    assert_eq!(
        Command::new(t.0.join("bytes")).status().unwrap().code(),
        Some(42)
    );
}

#[test]
fn migrated_std_hex_encodes_decodes_and_preserves_output_on_errors() {
    let t = Temp::new();
    let stdlib = t.0.join("stdlib");
    t.write(
        "stdlib/result.crb",
        include_str!("../stdlib/src/result.crb"),
    );
    t.write(
        "stdlib/encoding/hex/hex.crb",
        include_str!("../docs/reproducers/std-hex/hex.crb"),
    );
    t.write(
        "hex.crb",
        include_str!("../docs/reproducers/std-hex/client.crb"),
    );
    success(
        t.command()
            .env("CORBO_STDLIB_DIR", &stdlib)
            .args(["build", "hex.crb", "-o", "hex"])
            .output()
            .unwrap(),
    );
    assert_eq!(
        Command::new(t.0.join("hex")).status().unwrap().code(),
        Some(42)
    );
}

#[test]
fn hex_candidate_keeps_all_placement_proofs_through_native_build() {
    let t = Temp::new();
    let stdlib = t.0.join("stdlib");
    t.write(
        "stdlib/result.crb",
        include_str!("../stdlib/src/result.crb"),
    );
    t.write(
        "stdlib/encoding/hex/hex.crb",
        include_str!("../docs/reproducers/std-hex/hex.crb"),
    );
    t.write(
        "isolated.crb",
        include_str!("../docs/reproducers/std-hex/isolated.crb"),
    );
    let output = t
        .command()
        .env("CORBO_STDLIB_DIR", &stdlib)
        .env("CORBO_TIMINGS", "1")
        .args(["build", "isolated.crb", "-o", "isolated"])
        .output()
        .unwrap();
    let stages = timing_stages(&output.stderr);
    success(output);
    assert_eq!(stages.iter().filter(|s| *s == "grammar.network").count(), 1);
    assert_eq!(stages.iter().filter(|s| *s == "cst").count(), 3);
    assert!(
        stages.iter().position(|s| s == "grammar.network") < stages.iter().position(|s| s == "cst")
    );
    assert!(t.0.join("isolated").exists());
    assert_eq!(
        Command::new(t.0.join("isolated")).status().unwrap().code(),
        Some(0)
    );
}

fn stage_binary_candidate(t: &Temp) -> PathBuf {
    t.write(
        "stdlib/result.crb",
        include_str!("../stdlib/src/result.crb"),
    );
    t.write(
        "stdlib/encoding/binary/binary.crb",
        include_str!("../docs/reproducers/std-binary/binary.crb"),
    );
    t.0.join("stdlib")
}

#[test]
fn migrated_std_binary_bytes_and_booleans_use_shared_storage_and_error_contracts() {
    let t = Temp::new();
    let stdlib = stage_binary_candidate(&t);
    t.write(
        "binary.crb",
        include_str!("../docs/reproducers/std-binary/client.crb"),
    );
    for args in [
        vec!["check", "binary.crb"],
        vec!["emit-cpp", "binary.crb", "-o", "binary.cpp"],
        vec!["build", "binary.crb", "-o", "binary"],
    ] {
        success(
            t.command()
                .env("CORBO_STDLIB_DIR", &stdlib)
                .args(args)
                .output()
                .unwrap(),
        );
    }
    assert_eq!(
        Command::new(t.0.join("binary")).status().unwrap().code(),
        Some(42)
    );
}

#[test]
fn guarded_empty_binary_input_runs_but_unconditional_access_stops_before_planning() {
    let t = Temp::new();
    let stdlib = stage_binary_candidate(&t);
    t.write(
        "guard.crb",
        include_str!("../docs/reproducers/std-binary/empty.crb"),
    );
    success(
        t.command()
            .env("CORBO_STDLIB_DIR", &stdlib)
            .args(["check", "stdlib/encoding/binary/binary.crb"])
            .output()
            .unwrap(),
    );
    let result = t
        .command()
        .env("CORBO_STDLIB_DIR", &stdlib)
        .args(["build", "guard.crb", "-o", "guard"])
        .output()
        .unwrap();
    success(result);
    assert_eq!(
        Command::new(t.0.join("guard")).status().unwrap().code(),
        Some(42)
    );
    t.write("invalid.crb", "#(datastack:region_size=1K)struct Bytes{data:[u8];new(){}}fn main(){let bytes=Bytes::new();let bad=bytes.data[0];}");
    let result = t.run(&["build", "invalid.crb", "-o", "invalid"]);
    assert!(!result.status.success());
    let diagnostic = String::from_utf8_lossy(&result.stderr);
    assert!(
        diagnostic.contains("ownership") && diagnostic.contains("Bounds(OutOfBounds)"),
        "{diagnostic}"
    );
    assert!(!t.0.join("invalid").exists());
}

#[test]
fn conditional_acquisitions_preserve_all_four_native_source_choices_and_restitution() {
    let t = Temp::new();
    t.write(
        "choices.crb",
        r#"
struct Item { value:i64; new(value:read i64){self.value=value;} }
fn choose(flag:read bool,a:Item,b:Item)Item  #(return: a | b) { if flag{return a;}return b; }
fn scenario(g:read bool,h:read bool)i64 {
    let a=Item::new(10);let b=Item::new(20);let c=Item::new(30);let d=Item::new(40);
    {
        let x=choose(g,a,b);let y=choose(h,c,d);
        x.value+=5;y.value+=7;
    }
    if g {let available=b.value;}else{let available=a.value;}
    if h {let available=d.value;}else{let available=c.value;}
    return a.value+2*b.value+3*c.value+4*d.value-300;
}
fn main()i64 {
    let g=false;let h=false;
    unchecked {
        let gp=addrof(g);let hp=addrof(h);
        @c++(includes={"stdlib.h"}) {
            *static_cast<bool*>(${gp})=getenv("CORBO_CHOICE_G")!=nullptr;
            *static_cast<bool*>(${hp})=getenv("CORBO_CHOICE_H")!=nullptr;
        }
    }
    return scenario(g,h);
}
"#,
    );
    for args in [
        vec!["check", "choices.crb"],
        vec!["emit-cpp", "choices.crb", "-o", "choices.cpp"],
        vec!["build", "choices.crb", "-o", "choices"],
    ] {
        success(t.run(&args));
    }
    for (g, h) in [(false, false), (false, true), (true, false), (true, true)] {
        let mut command = Command::new(t.0.join("choices"));
        command
            .env_remove("CORBO_CHOICE_G")
            .env_remove("CORBO_CHOICE_H");
        if g {
            command.env("CORBO_CHOICE_G", "1");
        }
        if h {
            command.env("CORBO_CHOICE_H", "1");
        }
        // Normalize the checksum to the process exit-code range. The four
        // expected sums are distinct and check the exact restituted sources.
        assert_eq!(
            command.status().unwrap().code(),
            Some(if g { 5 } else { 10 } + if h { 21 } else { 28 }),
            "g={g}, h={h}"
        );
    }

    // A broad contract leaves both possible inputs unavailable while the
    // result lives. Keep the historical accesses as a negative fixture.
    t.write(
        "masked.crb",
        include_str!("../docs/reproducers/ownership-canbe/expanded-guards-return-contracts.crb"),
    );
    let masked = t.run(&["check", "masked.crb"]);
    assert!(!masked.status.success());
    assert!(String::from_utf8_lossy(&masked.stderr).contains("Inactive"));

    // Keep the larger reproducer with declared return sources. Its numeric verification
    // branches previously exceeded practical ownership analysis time (OWN-013).
    t.write(
        "expanded.crb",
        include_str!("../docs/reproducers/ownership-canbe/expanded-after-restitution.crb"),
    );
    success(t.run(&["build", "expanded.crb", "-o", "expanded"]));
    for (g, h) in [(false, false), (false, true), (true, false), (true, true)] {
        let mut command = Command::new(t.0.join("expanded"));
        command
            .env_remove("CORBO_CHOICE_G")
            .env_remove("CORBO_CHOICE_H");
        if g {
            command.env("CORBO_CHOICE_G", "1");
        }
        if h {
            command.env("CORBO_CHOICE_H", "1");
        }
        assert_eq!(command.status().unwrap().code(), Some(42), "g={g}, h={h}");
    }
}

#[test]
fn a_call_cannot_widen_a_byte_range_or_grow_a_read_input() {
    let t = Temp::new();
    for (contract, body) in [
        ("read ", "observe(bytes.data); let invalid=bytes.data[0];"),
        (
            "",
            "bytes.data.push(7); let first:=bytes.data[0..1]; observe(first); let invalid=first[1];",
        ),
    ] {
        t.write(
            "bounds.crb",
            &format!(
                r#"
            #(datastack:region_size=1K)
            struct Bytes {{ data:[u8]; new(){{}} }}
            fn observe(data:{contract}[u8]) {{}}
            fn main() {{ let bytes=Bytes::new(); {body} }}
        "#
            ),
        );
        let result = t.run(&["check", "bounds.crb"]);
        let diagnostic = String::from_utf8_lossy(&result.stderr);
        assert!(!result.status.success(), "{body}");
        assert!(
            diagnostic.contains("Bounds(OutOfBounds)"),
            "{body} {diagnostic}"
        );
    }
}

mod scoped_handles {
    use super::*;

    fn compile(source: &str, native: bool) -> (Temp, Output) {
        let t = Temp::new();
        t.write("handle.crb", source);
        let mut command = t.command();
        command.env(
            "CORBO_STDLIB_DIR",
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("stdlib/src"),
        );
        command.args(if native {
            &["build", "handle.crb", "-o", "client"][..]
        } else {
            &["check", "handle.crb"][..]
        });
        let result = command.output().unwrap();
        (t, result)
    }

    fn reject(source: &str, expected: &str) {
        let (_, output) = compile(source, false);
        let message = String::from_utf8_lossy(&output.stderr);
        assert!(
            !output.status.success() && message.contains(expected),
            "{source}\n{message}"
        );
    }

    fn execute(source: &str, trace: &[u8]) {
        let (t, result) = compile(source, true);
        success(result);
        let output = Command::new(t.0.join("client")).output().unwrap();
        assert_eq!(output.status.code(), Some(42), "{source}\n{output:?}");
        assert_eq!(output.stdout, trace);
    }

    #[test]
    fn nested_scoped_target_exists_only_on_the_selected_payload() {
        let declarations = r#"
            use std::{Handle,Result,Option};

            #(datastack:region_size=4K)
            struct Counter {
                n: i64;
                new() { self.n = 40; }
                pub fn increment(self) { self.n += 1; }
            }

            struct Holder {
                counter: Handle<Counter>;
                new(counter: retain Handle<Counter>)
                #(return: counter) { self.counter = counter; }
                pub fn use_counter(self) { self.counter.increment(); }
            }

            fn choose(mode: read i64, counter: retain Handle<Counter>) Result<Option<Holder>,i64>
            #(return: counter) {
                if mode == 0 { return Result::Ok(Option::None); }
                if mode == 1 { return Result::Err(1); }
                return Result::Ok(Option::Some(Holder::new(counter)));
            }
        "#;
        let main = r#"
            fn main() i64 {
                let c = Counter::new();
                match choose(0,Handle::new(c)) {
                    Result::Ok(Option::None) => {},
                    _ => { return 1; }
                }
                match choose(1,Handle::new(c)) {
                    Result::Err(1) => {},
                    _ => { return 2; }
                }
                match choose(2,Handle::new(c)) {
                    Result::Ok(Option::Some(held)) => { held.use_counter(); },
                    _ => { return 3; }
                }
                c.increment();
                let n = c.n;
                return n;
            }
        "#;
        execute(&format!("{declarations}{main}"), &[]);
        let conflict = main.replace("held.use_counter();", "c.increment();");
        reject(&format!("{declarations}{conflict}"), "Inactive");
        let escape = r#"
            fn leak() Result<Option<Holder>,i64> {
                let c = Counter::new();
                return choose(2,Handle::new(c));
            }
            fn main() { let x = leak(); }
        "#;
        reject(&format!("{declarations}{escape}"), "ScopedEscape");
    }

    #[test]
    fn buffered_stream_restitutes_after_nested_retention_and_cleans_once() {
        execute(include_str!("../stdlib/tests/handle.crb"), &[42]);
    }

    #[test]
    fn both_explicit_forms_forwarding_and_repeated_receivers_use_the_same_target() {
        execute(
            r#"
            use std::Handle;
            struct File {
                n:i64;
                new() { self.n=36; }
                pub fn bump(self) { self.n+=1; }
            }
            fn get(h:Handle<File>,calls:i64) Handle<File>
            #(return:h) { calls+=1; return h; }

            fn recurse(h:Handle<File>,i:i64) {
                if i>0 { h.bump(); recurse(h,i-1); }
            }

            fn work(file:File) {
                let h=Handle::new(file);
                let calls=0;
                get(h,calls).bump();
                if calls!=1 { return; }
                h.deref().bump();
                { let y:=*h; y.bump(); }
                recurse(h,2);
                return;
            }

            fn main() i64 {
                let file=File::new();
                work(file);
                file.bump();
                let result=file.n;
                return result;
            }
        "#,
            &[],
        );
    }

    #[test]
    fn scalar_copy_and_address_round_trip() {
        execute(
            r#"
            use std::Handle;
            fn main() i64 {
                let n=40;
                unchecked {
                    const address: Address<i64> = addrof(n);
                    let p = address;
                    let item:=valueof<i64>(p);
                    item+=1;
                }
                {
                    let h=Handle::new(n);
                    let copied=*(h);
                    {let y:=*h; y+=1;}
                    if copied!=41 {return 1;}
                }
                return n;
            }
        "#,
            &[],
        );
    }

    #[test]
    fn cancellation_of_a_lazy_future_restitutes_the_target() {
        execute(
            r#"
            use std::Handle;
            struct File { n:i64; new(){self.n=42;} pub fn bump(self){self.n+=1;} }
            async fn work(h:retain Handle<File>){yield;h.bump();}
            fn main()i64 {
                let file=File::new();
                {let h=Handle::new(file);let future=work(h);}
                let n=file.n;
                return n;
            }
        "#,
            &[],
        );
    }

    #[test]
    fn exclusive_positions_are_restored_only_when_the_active_holder_ends() {
        let prelude = "use std::Handle; struct F{new(){}pub fn b(self){}} fn take(x:retain F){}";
        for (body, reason) in [
            ("let h=Handle::new(F::new());", "NoRestitutionOrigin"),
            ("let h=Handle::new(f);let k=Handle::new(f);", "Inactive"),
            ("let h=Handle::new(f);let y:=*h;h.b();", "Unavailable"),
            ("let h=Handle::new(f);take(*h);", "ExistingObligation"),
            ("let h=Handle::new(f);f.b();", "Inactive"),
        ] {
            reject(
                &format!("{prelude}fn main(){{let f=F::new();{body}}}"),
                reason,
            );
        }
        reject(
            "use std::Handle;struct F{new(){}}fn give(x:send Handle<F>){}fn main(){let f=F::new();let h=Handle::new(f);give(h);}",
            "requires send",
        );
        reject(
            "use std::Handle;struct F{n:i64;new(){self.n=0;}pub fn b(self){self.n+=1;}}fn change(h:read Handle<F>){h.b();}fn main(){let f=F::new();let h=Handle::new(f);change(h);}",
            "ReadOnly",
        );
    }

    #[test]
    fn activation_limits_apply_to_holders_and_assignments() {
        let prelude =
            "struct X:scoped{new(){}} struct R{x:X;new(x:retain X) #(return:x){self.x=x;}}";
        for invalid in [
            "fn fail()X{return X::new();}fn main(){let x=fail();}",
            "fn fail()R{return R::new(X::new());}fn main(){let x=fail();}",
            "fn fail()(X,i64){return (X::new(),1);}fn main(){let t=fail();}",
            "enum E:scoped{A,B}fn fail()E{return E::A;}fn main(){let e=fail();}",
            "fn main(){let x=X::new();{x=X::new();}}",
            "fn mutate(r:R){r.x=X::new();}fn main(){let r=R::new(X::new());mutate(r);}",
        ] {
            reject(&format!("{prelude}{invalid}"), "ScopedEscape");
        }
        let (_, result) = compile(
            &format!(
                "{prelude}fn forward(x:retain X)X #(return:x){{return x;}}fn main(){{let x=X::new();let y=forward(x);}}"
            ),
            false,
        );
        success(result);
    }

    #[test]
    fn raw_addresses_mask_immediately_even_when_unused_or_moved() {
        for body in [
            "const a = addrof(value); const b = addrof(value);",
            "let a = addrof(value); value += 1;",
            "const a = addrof(value); let b = a; let c = addrof(value);",
        ] {
            reject(
                &format!("fn main() {{ let value=42; unchecked {{ {body} }} }}"),
                "Inactive",
            );
        }

        execute(
            r#"
            struct Data { a:i64; b:i64; new(){self.a=39;self.b=1;} }
            fn main() i64 {
                let d=Data::new();
                unchecked {
                    const p=addrof(d.a);
                    const q=addrof(d.b);
                    let x:=valueof<i64>(p);
                    let y:=valueof<i64>(q);
                    x+=1;
                    y+=1;
                }
                return d.a+d.b;
            }
        "#,
            &[],
        );
    }

    #[test]
    fn retained_fields_preserve_exact_bindings_and_direct_methods_win() {
        execute(
            r#"
            struct File {
                n:i64;
                new() {self.n=40;}
                pub fn score(self)i64 {let n=self.n;return n;}
                pub fn bump(self){self.n+=1;}
            }
            struct Wrapper: !send {
                p:Address<File>;
                new(value:File) #(return:value) {unchecked{self.p=addrof(value);}}
                pub fn deref(self) File #(return:self) {unchecked{return valueof<File>(self.p);}}
                fn score(self)i64 {return 1;}
            }
            struct Reader {
                h:Wrapper;
                new(h:retain Wrapper) #(return:h) {self.h=h;}
            }
            fn main()i64 {
                let file=File::new();
                let reader=Reader::new(Wrapper::new(file));
                reader.h.bump();
                return reader.h.score()+(*reader.h).score();
            }
        "#,
            &[],
        );
    }

    #[test]
    fn same_scope_replacement_restores_each_target_before_cleanup() {
        execute(
            r#"
            use std::Handle;
            struct File {
                n:i64;
                new(){self.n=41;}
                pub fn bump(self){self.n+=1;}
                fn clean(self) {
                    unchecked {
                        const p = addrof(self.n);
                        @c++(includes={"stdio.h","stdint.h"}) {
                            putchar(*static_cast<int64_t*>(${p}));
                        }
                    }
                }
            }
            fn main()i64 {
                let a=File::new();
                let h=Handle::new(a);
                let b=File::new();
                h=Handle::new(b);
                h.bump();
                a.bump();
                return 42;
            }
        "#,
            b"**",
        );
    }

    #[test]
    fn scoped_address_checks_apply_before_native_emission() {
        reject(
            r#"
            struct Cell {
                p:Address<i64>;
                new(n:i64) #(return:n) {unchecked{self.p=addrof(n);}}
            }
            fn bad(n:i64) Cell #(return:n) {return Cell::new(n);}
            fn main(){let x=42;let p=bad(x);}
        "#,
            "ScopedEscape",
        );
        reject(
            "fn main(){let x=42;const p=addrof(x);}",
            "enclosing unchecked",
        );
        reject(
            "fn bad(value:i64) Address<i64> #(return:value) {unchecked{return addrof(value);}}fn main(){let x=1;unchecked{let p=bad(x);}}",
            "ScopedEscape",
        );
        reject(
            "fn bad(x:read i64){unchecked{let p=addrof(x);let m:=valueof<i64>(p);m+=1;}}fn main(){let x=42;bad(x);}",
            "ReadOnly",
        );
        reject(
            "fn main(){let x=42;unchecked{let p=addrof(x);let m:=valueof<i64>(p);let z:=valueof<i64>(p);}}",
            "Unavailable",
        );
        reject(
            r#"
            use std::Handle;
            struct File {new(){}}
            struct Reader {
                h:Handle<File>;
                new(h:retain Handle<File>) #(return:h) {self.h=h;}
            }
            fn send_it(x:send Reader){}
            fn main(){let f=File::new();let h=Handle::new(f);let r=Reader::new(h);send_it(r);}
        "#,
            "requires send",
        );
    }

    #[test]
    fn primitive_sequence_methods_use_the_same_forwarded_receiver() {
        execute(
            r#"
            use std::Handle;
            #(datastack:region_size=4K)
            struct Data { bytes:[u8]; new(){} }
            fn main()i64 {
                let d=Data::new();
                {
                    let h=Handle::new(d.bytes);
                    h.push(42);
                    if h.len()!=1 {return 1;}
                    let view=h.range(0,1);
                    if view[0]!=42 {return 3;}
                }
                if d.bytes[0]!=42 {return 2;}
                return 42;
            }
        "#,
            &[],
        );
    }

    #[test]
    fn nested_receivers_follow_each_binding_and_cycles_end_at_resolution() {
        execute(
            r#"
            use std::Handle;
            struct File {
                n:i64;
                new(){self.n=40;}
                pub fn bump(self){self.n+=1;}
            }
            fn bump(h:Handle<Handle<File>>){h.bump();}
            fn main()i64 {
                let f=File::new();
                {
                    let h=Handle::new(f);
                    {let h2=Handle::new(h);bump(h2);}
                    h.bump();
                }
                let r=f.n;
                return r;
            }
        "#,
            &[],
        );
        reject(
            r#"
            struct Cycle:scoped {
                p:Address<Cycle>;
                new(x:Cycle) #(return:x){unchecked{self.p=addrof(x);}}
                fn deref(self) Cycle #(return:self){unchecked{return valueof<Cycle>(self.p);}}
            }
            fn probe(x:Cycle){x.absent();}
            fn main(){}
        "#,
            "cyclic dereference",
        );
    }

    #[test]
    fn address_provenance_and_protocol_are_checked() {
        for (source, reason) in [
            (
                "fn main(){let x:i64=1;unchecked{let p=addrof(x);let m=valueof<bool>(p);}}",
                "expected bool, found i64",
            ),
            (
                "fn main(){let x=1;unchecked{let p=addrof(x);p=addrof(x);}}",
                "ImmutableAddress",
            ),
            (
                "struct H:scoped{a:Address<i64>;new(n:i64,m:i64) #(return:n){unchecked{self.a=addrof(m);}}}fn main(){let a=1;let b=2;let h=H::new(a,b);}",
                "InvalidAddressOrigin",
            ),
            (
                "struct F{new(){}fn deref(self)i64{return 1;}}fn main(){let f=F::new();let x=*f;}",
                "expected deref",
            ),
            (
                "struct H:scoped{a:Address<i64>;new(x:i64) #(return:x){unchecked{self.a=addrof(x);}}fn deref(self)i64 #(return:self){return 1;}}fn main(){let n=1;let h=H::new(n);let x=*h;}",
                "InvalidAddressOrigin",
            ),
        ] {
            reject(source, reason);
        }
    }
}
