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
struct Token {
    counter:i64;
    new(counter:i64) { self.counter:=counter; }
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
        self.counter+=1;
    }
}
struct Failure {
    counter:i64;
    new(counter:i64) { self.counter:=counter; }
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
        self.counter+=1;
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
    if counter!=7 || left!=0 || !fail { return 5; }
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
    assert_eq!(
        Command::new(t.0.join("retry")).status().unwrap().code(),
        Some(42)
    );
}

#[test]
fn known_nested_error_payload_gap_stops_at_ownership_without_publishing_a_binary() {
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
        diagnostic.contains("ownership:")
            && diagnostic.contains("alternative presence requires a control-flow proof"),
        "{diagnostic}"
    );
    assert!(!t.0.join("nested_error").exists());
}

#[test]
fn sequence_push_stops_at_unimplemented_physical_support_without_a_binary() {
    for (source, expected) in [
        (
            include_str!("../docs/reproducers/sequence-push.crb"),
            "sequence append physical lowering is not yet available",
        ),
        (
            include_str!("../docs/reproducers/sequence-push-retained.crb"),
            "sequence item access physical lowering is not yet available",
        ),
    ] {
        let t = Temp::new();
        t.write("push.crb", source);
        success(t.run(&["check", "push.crb"]));
        let output = t.run(&["build", "push.crb", "-o", "push"]);
        assert!(!output.status.success());
        let diagnostic = String::from_utf8_lossy(&output.stderr);
        assert!(
            diagnostic.contains("backend") && diagnostic.contains(expected),
            "{diagnostic}"
        );
        assert!(!t.0.join("push").exists());
        let output = t.run(&["emit-cpp", "push.crb", "-o", "push.cpp"]);
        assert!(!output.status.success());
        assert!(String::from_utf8_lossy(&output.stderr).contains(expected));
        assert!(!t.0.join("push.cpp").exists());
    }
}

#[test]
fn raw_byte_push_passes_memory_and_stops_at_pending_executable_lowering() {
    let t = Temp::new();
    t.write(
        "raw.crb",
        "#(datastack:region_size=1K)struct Bytes{data:[u8];new(){}}fn append(values:[u8],item:retain u8){values.push(item);}fn main(){let bytes=Bytes::new();append(bytes.data,7);}",
    );
    success(t.run(&["check", "raw.crb"]));
    for args in [
        vec!["build", "raw.crb", "-o", "raw"],
        vec!["emit-cpp", "raw.crb", "-o", "raw.cpp"],
    ] {
        let output = t.run(&args);
        assert!(!output.status.success());
        let diagnostic = String::from_utf8_lossy(&output.stderr);
        assert!(
            diagnostic.contains("backend")
                && (diagnostic.contains("sequence append physical lowering is not yet available")
                    || diagnostic
                        .contains("sequence item access physical lowering is not yet available")),
            "{diagnostic}"
        );
    }
    assert!(!t.0.join("raw").exists());
    assert!(!t.0.join("raw.cpp").exists());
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
fn sequence_partial_regions_use_the_driver_and_stop_at_explicit_backend_boundary() {
    let t = Temp::new();
    t.write("partial.crb", "#(datastack:region_size=1K)struct Bytes{data:[u8];new(){}}fn inspect(data:[u8]){let first:=data[0];let middle:=data[1..3];let last=data[3];}fn main(){let bytes=Bytes::new();bytes.data.push(1);bytes.data.push(2);bytes.data.push(3);bytes.data.push(4);inspect(bytes.data);}");
    success(t.run(&["check", "partial.crb"]));
    for (command, output) in [("build", "partial"), ("emit-cpp", "partial.cpp")] {
        let result = t.run(&[command, "partial.crb", "-o", output]);
        assert!(!result.status.success());
        let message = String::from_utf8_lossy(&result.stderr);
        assert!(
            message.contains("backend")
                && message.contains("physical lowering is not yet available"),
            "{message}"
        );
        assert!(!t.0.join(output).exists());
    }
    t.write(
        "overlap.crb",
        "fn inspect(data:[u8]){let held:=data[0..3];let overlapping:=data[2];}fn main(){}",
    );
    let result = t.run(&["check", "overlap.crb"]);
    assert!(!result.status.success());
    assert!(String::from_utf8_lossy(&result.stderr).contains("ownership"));
}
