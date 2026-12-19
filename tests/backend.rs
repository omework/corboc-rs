#![cfg(all(
    any(target_os = "macos", target_os = "linux"),
    any(target_arch = "aarch64", target_arch = "x86_64")
))]
#[path = "support/optimization_fixture.rs"]
mod optimization_fixture;
use corboc_rs::{
    program::{Architecture, OperatingSystem, Target},
    *,
};
use std::{
    path::PathBuf,
    process::Command,
    sync::atomic::{AtomicUsize, Ordering},
};
fn ready(source: &str) -> Program {
    let mut grammar = grammar::Parser::new(include_str!("../src/corbo.ebnf"));
    grammar.parse().unwrap();
    let mut input = cst::consumer::Source::new(source);
    let cst = cst::consumer::Parser::new(grammar.grammar, &mut input)
        .parse()
        .unwrap_or_else(|e| panic!("{source}: {e}"));
    ready_ast(ast::Builder::new().source_file(&cst).unwrap())
}
fn ready_parts(pieces: &[&str]) -> Program {
    let mut ast = None;
    for source in pieces {
        let file = optimization_fixture::syntax(source);
        if let Some(ast) = &mut ast {
            let ast: &mut ast::SourceFile = ast;
            ast.items.extend(file.items);
        } else {
            ast = Some(file);
        }
    }
    ready_ast(ast.unwrap())
}
fn ready_ast(ast: ast::SourceFile) -> Program {
    let mut p = Program::new(ast);
    p.set_target(Target {
        os: if cfg!(target_os = "macos") {
            OperatingSystem::Macos
        } else {
            OperatingSystem::Linux
        },
        arch: if cfg!(target_arch = "aarch64") {
            Architecture::Aarch64
        } else {
            Architecture::X86_64
        },
    });
    resolver::Resolver::new().resolve(&mut p).unwrap();
    type_analysis::TypeAnalyzer::new().resolve(&mut p).unwrap();
    ownership::OwnershipAnalyzer::new().resolve(&mut p).unwrap();
    memory::MemoryPlanner::new().plan(&mut p).unwrap();
    constant_eval::ConstantEvaluator::new()
        .evaluate(&mut p)
        .unwrap();
    backend::Backend::new()
        .lower(&mut p)
        .unwrap_or_else(|e| panic!("{e:?}"));
    p
}
fn run(source: &str) -> std::process::Output {
    run_program(ready(source), false)
}
fn run_program(p: Program, optimized: bool) -> std::process::Output {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let dir = std::env::temp_dir().join(format!(
        "corbo-backend-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    std::fs::create_dir_all(&dir).unwrap();
    let cpp = dir.join("program.cpp");
    let exe = dir.join("program");
    std::fs::write(&cpp, p.backend().unwrap().emit_cpp()).unwrap();
    let compile = |sdk: Option<&std::path::Path>| {
        let mut c = Command::new(std::env::var_os("CXX").unwrap_or("c++".into()));
        c.args([
            "-std=c++17",
            "-Wall",
            "-Wextra",
            "-Werror",
            "-pthread",
            "-I",
        ])
        .arg(root.join("stdlib/native/runtime/include"));
        if optimized {
            c.args(["-O3", "-ffp-contract=off"]);
        }
        c.arg(&cpp)
            .arg(root.join("stdlib/native/runtime/src/memory.cpp"))
            .arg(root.join("stdlib/native/runtime/src/platform.cpp"))
            .arg(root.join("stdlib/native/runtime/src/async.cpp"))
            .arg("-o")
            .arg(&exe);
        if let Some(sdk) = sdk {
            c.arg("-isysroot").arg(sdk);
        }
        c.output().unwrap()
    };
    let output = compile_with_sdk(compile);
    assert!(
        output.status.success(),
        "{}\n{}",
        String::from_utf8_lossy(&output.stderr),
        cpp.display()
    );
    let mut child = Command::new(&exe)
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    let started = std::time::Instant::now();
    while child.try_wait().unwrap().is_none() {
        if started.elapsed() > std::time::Duration::from_secs(30) {
            child.kill().unwrap();
            let output = child.wait_with_output().unwrap();
            panic!(
                "generated program timed out: {}",
                String::from_utf8_lossy(&output.stderr)
            );
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    let output = child.wait_with_output().unwrap();
    std::fs::remove_dir_all(&dir).unwrap();
    output
}
fn compile_with_sdk(
    compile: impl Fn(Option<&std::path::Path>) -> std::process::Output,
) -> std::process::Output {
    let output = compile(None);
    #[cfg(target_os = "macos")]
    let mut output = output;
    #[cfg(target_os = "macos")]
    if !output.status.success()
        && std::env::var_os("SDKROOT").is_none()
        && String::from_utf8_lossy(&output.stderr).contains("unknown architecture")
        && String::from_utf8_lossy(&output.stderr).contains("tapi")
    {
        let sdk = Command::new("xcrun")
            .arg("--show-sdk-path")
            .output()
            .unwrap();
        let sdk = PathBuf::from(String::from_utf8(sdk.stdout).unwrap().trim());
        let mut candidates = std::fs::read_dir(sdk.parent().unwrap())
            .unwrap()
            .filter_map(|e| e.ok().map(|e| e.path()))
            .filter(|p| {
                p.file_name()
                    .unwrap()
                    .to_string_lossy()
                    .starts_with("MacOSX")
                    && p.extension().is_some_and(|s| s == "sdk")
                    && p != &sdk
            })
            .collect::<Vec<_>>();
        candidates.sort();
        candidates.reverse();
        for sdk in candidates {
            output = compile(Some(&sdk));
            if output.status.success() {
                break;
            }
        }
    }
    output
}
fn returns_parts(pieces: &[&str], value: i32) {
    let output = run_program(ready_parts(pieces), true);
    assert_eq!(
        output.status.code(),
        Some(value),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
}
fn returns(source: &str, value: i32) {
    let o = run(source);
    assert_eq!(
        o.status.code(),
        Some(value),
        "{source}: {}",
        String::from_utf8_lossy(&o.stderr)
    );
}
#[test]
fn scalar_arithmetic_calls_and_temporary_argument_mutation() {
    returns(
        "fn increment(x:i64){x=x+1;}fn main()i64{let n=2;increment(n);return n;}",
        3,
    );
    returns(
        "fn twice(x:i64)i64{return x*2;}fn main()i64{let n=3;let z=twice(n);return z;}",
        6,
    );
    returns("fn main(){}", 0);
    returns(
        "fn main()i64{let n=2;{let temporary:=n;temporary=8;}return n;}",
        8,
    );
    returns("fn main()i64{let n=2;let copied=n;copied=8;return n;}", 2);
    returns(
        "fn change(x:i64)i64{x=5;return x;}fn main()i64{let n=1;return n+change(n);}",
        6,
    );
    returns("fn main()i64{let n=1;while n<5{n=n+1;}return n;}", 5);
    returns("fn main()i64{let n=1;n+=4;return n;}", 5);
    returns(
        "#(datastack:size=1K)fn main()i64{let n=0;while n<2000{let a=n+1;n=a;}return n;}",
        208,
    );
    returns(
        "fn count(n:i64){if n>0{n-=1;count(n);}}fn main()i64{let n=5;count(n);return n;}",
        0,
    );
    returns(
        "#(type:T)fn identity(x:T)T{return x;}fn main()i64{let n=7;return identity(n);}",
        7,
    );
    returns(
        "fn identity(x:i64)i64{return x;}fn main()i64{let n=4;return identity(n);}",
        4,
    );
}
#[test]
fn constants_layout_queries_and_scalar_widths() {
    returns("const N:usize=3*7;fn main()usize{return N+u8::SIZE;}", 22);
    returns("const N:i64=3;fn main()i64{let n=N;return n;}", 3);
    returns("fn main()i8{return -128;}", 128);
    returns("fn main()u64{return 18446744073709551615;}", 255);
    returns(
        "fn maximum()u64{return 18446744073709551615;}fn main()i64{let n=maximum();let r=0;if n==18446744073709551615{r=1;}return r;}",
        1,
    );
    returns(
        "fn main()i64{let f:f64=3.0;let r=0;if f/2.0==1.5{r=1;}return r;}",
        1,
    );
    returns(
        "fn main()i64{let c='é';let r=0;if c=='é'{r=1;}return r;}",
        1,
    );
    returns(
        "fn main()i64{let f:f32=1.5;let g:f32=2.0;let n=1;if f*g==3.0{n=7;}return n;}",
        7,
    );
}
#[test]
fn branches_short_circuit_and_scope_cleanup() {
    returns(
        "fn set(x:i64)bool{x=9;return x==9;}fn main()i64{let n=1;let b=(0==1)&&set(n);if b{n=4;}return n;}",
        1,
    );
    returns(
        "fn set(x:i64)bool{x=9;return x==9;}fn main()i64{let n=1;let b=(0==0)&&set(n);return n;}",
        9,
    );
    returns(
        "fn set(x:i64)bool{x=9;return x==9;}fn main()i64{let n=1;let b=(0==0)||set(n);return n;}",
        1,
    );
    returns(
        "fn main()i64{let n=1;if n==1{let m=6;n=m*7;}else{n=2;}return n;}",
        42,
    );
}
#[test]
fn arithmetic_failures_are_fatal() {
    for (source, message) in [
        ("fn main()u8{let x:u8=255;return x+1;}", "integer overflow"),
        ("fn main()i64{let n=0;return 1/n;}", "division by zero"),
        ("fn main()i64{let n=64;return 1<<n;}", "invalid shift count"),
        (
            "fn main()u64{let n:u64=18446744073709551615;return n*n;}",
            "integer overflow",
        ),
    ] {
        use std::os::unix::process::ExitStatusExt;
        let o = run(source);
        assert!(o.status.signal().is_some());
        assert!(
            String::from_utf8_lossy(&o.stderr).contains(message),
            "{}",
            String::from_utf8_lossy(&o.stderr)
        );
    }
}

#[test]
fn cli_emits_only_after_successful_stage_publication() {
    let dir = std::env::temp_dir().join(format!("corbo-backend-cli-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let input = dir.join("main.corbo");
    let output = dir.join("main.cpp");
    std::fs::write(&input, "fn main()i64{return 42;}").unwrap();
    let invoke = || {
        Command::new(env!("CARGO_BIN_EXE_corboc-rs"))
            .arg("emit-cpp")
            .arg(&input)
            .arg("-o")
            .arg(&output)
            .output()
            .unwrap()
    };
    let result = invoke();
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    let saved = std::fs::read_to_string(&output).unwrap();
    assert!(saved.contains("corbo_entry"));
    std::fs::write(&input, "fn main()i64{return unknown;}").unwrap();
    let result = invoke();
    assert!(!result.status.success());
    assert_eq!(std::fs::read_to_string(&output).unwrap(), saved);
    std::fs::write(&input, "struct Node{next:Node;}fn main(){}").unwrap();
    let result = invoke();
    assert!(!result.status.success());
    assert!(String::from_utf8_lossy(&result.stderr).contains("no finite compile-time size"));
    assert_eq!(std::fs::read_to_string(&output).unwrap(), saved);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn unit_bindings_keep_their_saved_transfers() {
    returns("fn helper(){}fn main(){let x=helper();}", 0);
}

#[path = "support/backend_optimizations.rs"]
mod optimizations;

#[path = "support/backend_composites.rs"]
mod composites;

#[path = "support/backend_enums.rs"]
mod enums;

#[path = "support/backend_callables.rs"]
mod callables;
#[path = "support/backend_partials.rs"]
mod partials;
#[path = "support/backend_ranges.rs"]
mod ranges;
#[path = "support/backend_sequences.rs"]
mod sequences;
#[path = "support/backend_strings.rs"]
mod strings;

fn native_runs(source: &str, modes: &[&str]) -> Vec<std::process::Output> {
    static NEXT_NATIVE: AtomicUsize = AtomicUsize::new(0);
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let dir = std::env::temp_dir().join(format!(
        "corbo-native-fixture-{}-{}",
        std::process::id(),
        NEXT_NATIVE.fetch_add(1, Ordering::Relaxed)
    ));
    std::fs::create_dir_all(&dir).unwrap();
    let cpp = dir.join("native.cpp");
    let exe = dir.join("native");
    std::fs::write(&cpp, source).unwrap();
    let compilation = compile_with_sdk(|sdk| {
        let mut command = Command::new(std::env::var_os("CXX").unwrap_or("c++".into()));
        command
            .args([
                "-std=c++17",
                "-O3",
                "-Wall",
                "-Wextra",
                "-Werror",
                "-pthread",
                "-I",
            ])
            .arg(root.join("stdlib/native/runtime/include"))
            .arg(&cpp);
        for file in ["memory.cpp", "platform.cpp", "async.cpp"] {
            command.arg(root.join("stdlib/native/runtime/src").join(file));
        }
        command.arg("-o").arg(&exe);
        if let Some(sdk) = sdk {
            command.arg("-isysroot").arg(sdk);
        }
        command.output().unwrap()
    });
    assert!(
        compilation.status.success(),
        "{}\n{}",
        String::from_utf8_lossy(&compilation.stderr),
        cpp.display()
    );
    let outputs = modes
        .iter()
        .map(|mode| Command::new(&exe).arg(mode).output().unwrap())
        .collect();
    std::fs::remove_dir_all(&dir).unwrap();
    outputs
}

#[test]
fn unstarted_future_uses_shared_pipeline_and_drops_without_running_the_body() {
    let output =
        run("async fn value()i64{yield;return 7;}fn main()i64{let future=value();return 0;}");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
}

#[path = "support/backend_async.rs"]
mod asynchronous;

#[test]
fn reserved_boolean_literals_pass_the_shared_parser_and_native_pipeline() {
    returns(
        "fn inspect(value:bool)bool{return value;}fn main()i64{if inspect(true){if !inspect(false){return 7;}}return 0;}",
        7,
    );
}

#[test]
fn caller_reserves_distinct_result_slots_for_colive_choices() {
    for (flag, expected) in [("true", 11), ("false", 29)] {
        let source = format!(
            "struct Data{{value:i64;new(value:i64){{self.value=value;}}}}fn choose(flag:bool)Data{{let first=Data::new(11);let second=Data::new(29);if flag{{return first;}}return second;}}fn main()i64{{let result=choose({flag});let value=result.value;return value;}}"
        );
        let output = run(&source);
        assert_eq!(
            output.status.code(),
            Some(expected),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
    }
}

#[test]
fn forwarded_result_choices_keep_caller_storage_through_scope_exits() {
    for (flag, expected) in [("true", 11), ("false", 29)] {
        let source = format!(
            "struct Data{{value:i64;new(value:i64){{self.value=value;}}}}fn choose(flag:bool)Data{{let first=Data::new(11);let second=Data::new(29);if flag{{return first;}}return second;}}fn forward(flag:bool)Data{{return choose(flag);}}fn main()i64{{let result=forward({flag});let value=result.value;return value;}}"
        );
        let output = run(&source);
        assert_eq!(
            output.status.code(),
            Some(expected),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
    }
}

#[test]
fn unused_default_result_storage_is_not_the_selected_acquisition() {
    for (old, expected) in [(11, 7), (29, 29)] {
        let source = format!(
            "fn choose(old:i64)i64{{let fresh=7;if old==11{{return fresh;}}return old;}}fn main()i64{{let old={old};let value=choose(old);return value;}}"
        );
        let output = run(&source);
        assert_eq!(
            output.status.code(),
            Some(expected),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
    }
}

#[test]
fn native_entry_supplies_distinct_live_scalar_result_slots() {
    for (flag, expected) in [("true", 11), ("false", 29)] {
        let output = run(&format!(
            "fn main()i64{{let first=11;let second=29;if {flag}{{return first;}}return second;}}"
        ));
        assert_eq!(
            output.status.code(),
            Some(expected),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
    }
}

#[test]
fn known_variant_return_still_supplies_the_unused_default_construction_slot() {
    let source = "enum Choice{First,Second}fn choose(choice:Choice)i64{let first=11;let second=29;match choice{Choice::First=>{return first;},Choice::Second=>{return second;}}}fn main()i64{return choose(Choice::Second);}";
    let p = ready(source);
    assert!(p.memory().unwrap().bodies().any(|b| {
        b.reservations
            .iter()
            .any(|r| r.kind == memory::ReservationKind::CallDestination)
    }));
    let output = run_program(p, false);
    assert_eq!(
        output.status.code(),
        Some(29),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
}

#[path = "support/backend_for.rs"]
mod integer_for;

#[path = "support/backend_native.rs"]
mod native;

#[test]
fn explicit_unit_values_types_payloads_and_layout_queries_use_existing_resources() {
    let source="enum Outcome<T>{Ok(T),#(?)Failure}fn accept(value:())(){return value;}fn make()Outcome<()>{return Outcome::Ok(());}fn main()i64{let empty:()=accept(());if ()::SIZE!=0{return 1;}if ()::ALIGN!=1{return 2;}if let value=make(){return 42;}return 3;}";
    for optimized in [false, true] {
        assert_eq!(
            run_program(ready(source), optimized).status.code(),
            Some(42)
        );
    }
}
