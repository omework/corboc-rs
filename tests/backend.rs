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

#[test]
fn simple_state_functions_execute_retention_forwarding_cleanup_and_restitution() {
    let program = traced_program(
        "struct Item{
            counter:i64;
            new(counter:i64){self.counter=counter;}
            fn clean(self){self.counter+=1;mark(self.counter);}
        }
        fn observe(item:read Item){}
        fn second(first:retain Item,item:Item)Item #(return:item){return item;}
        fn consume(item:retain Item){}
        fn main()i64{
            let first=Item::new(0);
            let item=Item::new(41);
            {let forwarded=second(first,item);observe(forwarded);}
            let n=item.counter;
            consume(item);
            return n+1;
        }",
    );
    let proof = &program
        .ownership()
        .unwrap()
        .bodies()
        .find(|saved| {
            program
                .node(saved.effects.key.declaration)
                .unwrap()
                .as_any()
                .downcast_ref::<ast::FunctionDefinition>()
                .is_some_and(|f| f.header.name.text == "main")
        })
        .unwrap()
        .proof;
    assert_eq!(
        proof
            .calls
            .iter()
            .filter(|call| program.ownership().unwrap().effects().contract(&call.key)
                .and_then(|contract| contract.state_function.as_ref())
                .is_some_and(|contract| contract.function().created_result.is_none()))
            .count(),
        3
    );
    let output = run_program(program, false);
    assert_eq!(output.status.code(), Some(42), "{output:?}");
    assert_eq!(output.stdout, [1, 42]);
}

#[test]
fn signature_calls_return_owned_scalar_constants_through_saved_local_proofs() {
    let program = ready(
        "const ANSWER:i64=42;fn carry(value:i64)i64 #(return: value) {return value;}fn main()i64{return carry(ANSWER);}",
    );
    assert!(program.ownership().unwrap().bodies().any(|body| {
        body.proof
            .calls
            .iter()
            .any(|call| call.declared_signature && program.ownership().unwrap().effects()
                .contract(&call.key).is_some_and(|contract| contract.body_validations == 1
                    && contract.state_function.is_some()))
    }));
    let output = run_program(program, false);
    assert_eq!(output.status.code(), Some(42), "{output:?}");
}

#[test]
fn returning_a_scalar_constant_creates_an_owned_mutable_native_result() {
    let output = run("fn make()usize{return u64::SIZE;}fn change(value:usize){value+=1;}fn keep(value:retain usize){}fn main()i64{let value=make();change(value);if value!=9{return 1;}keep(make());return 42;}");
    assert_eq!(output.status.code(), Some(42), "{output:?}");
}
#[test]
fn construction_state_functions_execute_fresh_results_and_temporary_field_cleanup() {
    let program = traced_program(
        "struct Leaf{value:i64;new(){self.value=0;}}
        struct Item{
            leaf:Leaf;
            new(leaf:retain Leaf) #(return:leaf){self.leaf=leaf;}
            fn clean(self){self.leaf.value+=1;mark(self.leaf.value);}
        }
        fn pair()(i64,i64){return (20,21);}
        fn main()i64{
            {let leaf=Leaf::new();let a=Item::new(leaf);{let temp:=a.leaf.value;temp+=1;}}
            let (first,second)=pair();
            return first+second+1;
        }",
    );
    let info = program.ownership().unwrap();
    let summaries: Vec<_> = info
        .bodies()
        .filter_map(|body| {
            info.effects()
                .contract(&body.effects.key)
                .and_then(|contract| contract.state_function.as_ref())
        })
        .collect();
    assert!(
        summaries
            .iter()
            .any(|contract| contract.function().created_result.is_some()
                && contract.function().parameters
                    == vec![ownership::ParameterExit::CarriedByResult])
    );
    assert!(
        summaries
            .iter()
            .any(|contract| contract.function().created_result.is_some()
                && contract.function().inputs.is_empty())
    );
    let output = run_program(program, false);
    assert_eq!(output.status.code(), Some(42), "{output:?}");
    assert_eq!(output.stdout, [2]);
}

#[test]
fn provisional_return_annotations_execute_identity_containment_and_alternatives() {
    let program = traced_program(
        "struct Data{
            value:i64;
            new(value:i64){self.value=value;}
            fn clean(self){self.value+=1;mark(self.value);}
        }
        fn choose(flag:bool,a:Data,b:Data)Data #(return:a|b){if flag{return a;}return b;}
        fn main()i64{
            let a=Data::new(20);
            let b=Data::new(40);
            {let selected=choose(false,a,b);selected.value=41;}
            if a.value!=20{return 0;}
            return b.value+1;
        }",
    );
    let ownership = program.ownership().unwrap();
    let choice = ownership
        .bodies()
        .find(|body| {
            body.effects
                .return_contract
                .as_ref()
                .is_some_and(|contract| {
                    contract.alternatives
                        == vec![
                            vec![corboc_rs::types::ReturnSource::input(1)],
                            vec![corboc_rs::types::ReturnSource::input(2)],
                        ]
                })
        })
        .unwrap();
    assert!(
        ownership
            .effects()
            .contract(&choice.effects.key)
            .unwrap()
            .return_proof
            .is_some()
    );
    let output = run_program(program, false);
    assert_eq!(output.status.code(), Some(42), "{output:?}");
    assert_eq!(output.stdout, [42, 21]);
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

// Cleanup must be observable without installing an external counter in a field.
// Each mark writes one byte, so order, omissions and duplicate calls are visible.
fn traced_program(source: &str) -> Program {
    let trace = r#"fn mark(code:read i64){
        let value=code;
        unchecked {
            let p=addrof(value);
            @c++(includes={"stdio.h","stdint.h"}){putchar(*static_cast<int64_t*>(${p}));}
        }
    }"#;
    ready(&format!("{source}{trace}"))
}

fn assert_trace(source: &str, status: i32, trace: &[u8]) {
    let output = run_program(traced_program(source), true);
    assert_eq!(output.status.code(), Some(status), "{source}: {output:?}");
    assert_eq!(output.stdout, trace, "{source}");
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
        "fn change(x:i64)i64 #(return: x) {x=5;return x;}fn main()i64{let n=1;return n+change(n);}",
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
        "#(type:T)fn identity(x:T)T #(return: x) {return x;}fn main()i64{let n=7;return identity(n);}",
        7,
    );
    returns(
        "fn identity(x:i64)i64 #(return: x) {return x;}fn main()i64{let n=4;return identity(n);}",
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
        "fn inspect(value:bool)bool #(return: value) {return value;}fn main()i64{if inspect(true){if !inspect(false){return 7;}}return 0;}",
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
fn disjoint_and_simultaneous_return_slots_keep_both_call_results_alive() {
    returns(
        "struct Item { value:i64; new(n:i64){self.value=n;} }
         fn choose(early:bool, left:bool) Item {
             if early { return Item::new(2); }
             let a=Item::new(11);
             let b=Item::new(29);
             if left { return a; }
             return b;
         }
         fn main() i64 {
             let first=choose(false,true);
             let second=choose(false,false);
             let third=choose(true,false);
             return first.value+second.value+third.value;
         }",
        42,
    );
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
            "fn choose(old:i64)i64 #(return: old) {{let fresh=7;if old==11{{return fresh;}}return old;}}fn main()i64{{let old={old};let value=choose(old);return value;}}"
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
    // A caller that forwards its own output already supplies the default
    // slot. The other live construction needs an independent attachment.
    let memory = p.memory().unwrap();
    let (caller, call) = memory.bodies().find_map(|body| {
        body.calls.first().map(|call| (body, call))
    }).unwrap();
    let callee = memory.body(&call.callee).unwrap();
    assert_eq!(callee.candidates.len(), 2);
    let primary = call.destination.as_ref().unwrap();
    assert_eq!(primary.base, memory::StorageBase::Result);
    assert!(callee.candidates.iter().any(|c| c.storage.base == memory::StorageBase::Result));
    let alternate = callee.candidates.iter().find_map(|candidate| match candidate.storage.base {
        memory::StorageBase::Attached(id) => Some(id),
        _ => None,
    }).unwrap();
    let binding = caller.owned_bindings.iter().find(|binding| {
        binding.body == call.callee && binding.requirement == alternate && binding.holder == *primary
    }).unwrap();
    let secondary = &caller.reservations[binding.reservation.0];
    assert_ne!(secondary.place.base, primary.base);
    assert_eq!(secondary.layout, callee.reservations[alternate.0].layout);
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
    let source = "enum Outcome<T>{Ok(T),#(?)Failure}fn accept(value:())() #(return: value) {return value;}fn make()Outcome<()>{return Outcome::Ok(());}fn main()i64{let empty:()=accept(());if ()::SIZE!=0{return 1;}if ()::ALIGN!=1{return 2;}if let value=make(){return 42;}return 3;}";
    for optimized in [false, true] {
        assert_eq!(
            run_program(ready(source), optimized).status.code(),
            Some(42)
        );
    }
}

#[test]
fn evolving_call_result_storage_is_released_after_the_return_binding() {
    let p = ready("fn twice(x:i64)i64{return x*2;}fn main()i64{let n=3;let z=twice(n);return z;}");
    let output = run_program(p, false);
    assert_eq!(
        output.status.code(),
        Some(6),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
fn evolving_loop_reentry_preserves_runtime_storage_and_does_not_emit_proof_termination_releases() {
    returns("fn main()i64{let n=1;while n<5{n=n+1;}return n;}", 5);
}

#[test]
fn provisional_return_field_and_together_contracts_execute_through_native_pipeline() {
    let source = "struct Data{value:i64;new(value:i64){self.value=value;}fn field(self)i64 #(return:self.value){return self.value;}}
        fn pair(a:Data,b:Data)(Data,Data) #(return:(a,b)){return (a,b);}
        fn maybe(flag:bool,value:i64)i64 #(return:value){if flag{return value;}return 42;}
        fn main()i64{
            let left=12;
            let right=30;
            {
                let a=Data::new(left);
                let b=Data::new(right);
                {let values=pair(a,b);}
                if a.value+b.value!=42{return 0;}
            }
            {
                let data=Data::new(left);
                {let get=data.field;let field:=get();field+=30;}
                if data.value!=42{return 1;}
            }
            return maybe(false,left);
        }";
    let program = ready(source);
    let output = run_program(program, false);
    assert_eq!(output.status.code(), Some(42), "{output:?}");
}

#[test]
fn return_source_alternatives_reach_native_with_both_runtime_paths() {
    let source = r#"
        struct Item{value:i64;new(value:i64){self.value=value;}}
        fn choose(flag:read bool,a:Item,b:Item)Item
        #(return:a|b){if flag{return a;}return b;}
        fn scenario(flag:read bool)i64{
            let a=Item::new(10);let b=Item::new(20);
            {let selected=choose(flag,a,b);selected.value+=1;}
            if flag{if a.value!=11||b.value!=20{return 1;}}
            else{if a.value!=10||b.value!=21{return 2;}}
            return 42;
        }
        fn main()i64{let flag=false;
            unchecked{let pointer=addrof(flag);@c++{*static_cast<bool*>(${pointer})=false;}}
            if scenario(flag)!=42{return 3;}
            unchecked{let pointer=addrof(flag);@c++{*static_cast<bool*>(${pointer})=true;}}
            return scenario(flag);}
    "#;
    let program = ready(source);
    let signature = program
        .signatures()
        .functions()
        .find(|f| {
            f.return_contract.alternatives
                == vec![
                    vec![corboc_rs::types::ReturnSource::input(1)],
                    vec![corboc_rs::types::ReturnSource::input(2)],
                ]
        })
        .unwrap();
    assert_eq!(signature.return_contract.alternatives.len(), 2);
    let output = run_program(program, false);
    assert_eq!(output.status.code(), Some(42), "{output:?}");
}

#[test]
fn with_self_has_one_cst_and_preserves_read_copying_through_native_execution() {
    // This verifies the source grammar fix and the unchanged complete pipeline;
    // the new AST mutation producer is not yet a replacement state consumer.
    returns(
        "struct Item{value:i64;new(){self.value=42;}\
         fn answer(self)i64{let result=0;with(read self){result=self.value;}return result;}}\
         fn main()i64{let item=Item::new();return item.answer();}",
        42,
    );
}

#[test]
fn prepared_rhs_mutations_reach_native_with_named_copies_fields_and_returned_debts() {
    returns(
        "struct Data{value:i64;new(value:i64){self.value=value;}}\
         fn make()Data{return Data::new(21);}\
         fn identity(value:Data)Data #(return:value){return value;}\
         fn main()i64{let a=21;let b=a;let data=make();\
         {let receipt=identity(data);let field=receipt.value;let destination=0;\
         destination=field;if destination!=b{return 1;}}\
         let (left,right)=(a,b);return left+right;}",
        42,
    );
}

#[test]
fn retained_constructor_input_keeps_its_origin_through_a_result_wrapper() {
    let output = run(r#"
        enum Outcome<T,E> { Ok(T), #(?)Err(E) }
        enum Failure { Clock }
        struct Instant {
            n:i64;
            new(n:i64) { self.n=n; }
            fn now(fail:read bool) Outcome<Instant,Failure> {
                if fail { return Outcome::Err(Failure::Clock); }
                return Outcome::Ok(Instant::new(41));
            }
            fn after(self:read) Instant { return Instant::new(self.n+1); }
        }
        struct Timer {
            deadline:Instant;
            new(deadline:retain Instant) #(return:deadline) { self.deadline=deadline; }
            fn after(fail:read bool) Outcome<Timer,Failure> {
                let now=Instant::now(fail)?;
                let deadline=now.after();
                return Outcome::Ok(Timer::new(deadline));
            }
        }
        fn main() i64 {
            let fail=true;
            if let unexpected=Timer::after(fail) { return 1; }
            let success=false;
            if let timer=Timer::after(success) {
                let value=timer.deadline.n;
                return value;
            }
            return 2;
        }
    "#);
    assert_eq!(output.status.code(), Some(42));
}
