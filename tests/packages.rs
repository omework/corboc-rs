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
    t.write("generic.corbo", "#(type:T)fn identity(value:T)T{return value;}fn main()i64{let f=identity;let a=f(4);let b=f<u8>(3);if b==3{a+=1;}return a;}");
    success(t.run(&["check", "generic.corbo"]));
    success(t.run(&["build", "generic.corbo", "-o", "generic"]));
    assert_eq!(
        Command::new(t.0.join("generic")).status().unwrap().code(),
        Some(5)
    );
}
