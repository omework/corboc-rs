use super::*;
fn module() -> String {
    super::ready_parts(&[
        "fn f(a:u32,b:u32)u32{let x=a;b=10;return x+a;}",
        "fn main()u32{let a:u32=2;let b:u32=3;return f(a,b);}",
    ])
    .backend()
    .unwrap()
    .emit_cpp()
}
fn signature(cpp: &str) -> String {
    cpp.lines()
        .find(|line| line.starts_with("static Ref f1(") && line.ends_with(") noexcept {"))
        .unwrap()
        .strip_suffix(" {")
        .unwrap()
        .to_owned()
}
fn probes(cpp: &str) -> String {
    let sig = signature(cpp);
    let make = |name: &str, restricted: bool, body: &str| {
        let mut signature = sig.replace(
            "static Ref f1",
            &format!("extern \"C\" [[gnu::nonnull(5,6)]] uint64_t {name}"),
        );
        if !restricted {
            signature = signature.replace("__restrict__", "");
        }
        format!("{signature} {{ (void)stack;(void)result;(void)a0;(void)a1; {body} }}\n")
    };
    let mut result = String::from(
        "using namespace corbo_generated;\nextern \"C\" { auto inspect_acquisition=&corbo_generated::f1; }\n",
    );
    let sample = "auto x=load_payload(p0,K{32,0});store_payload(p1,K{32,0},10);return x+load_payload(p0,K{32,0});";
    result += &make("probe_normal", false, sample);
    result += &make("probe_exclusive", true, sample);
    result += "extern \"C\" __attribute__((noinline)) void touch_other(unsigned char* p) noexcept {store_payload(p,K{32,0},10);}\n";
    result += &make(
        "probe_disjoint_call",
        true,
        "auto x=load_payload(p0,K{32,0});touch_other(p1);return x+load_payload(p0,K{32,0});",
    );
    result += &make(
        "probe_dead",
        true,
        "(void)p0;store_payload(p1,K{32,0},10);store_payload(p1,K{32,0},20);return load_payload(p1,K{32,0});",
    );
    result += "extern \"C\" uint64_t observe(unsigned char*) noexcept;\n";
    result += &make(
        "probe_observed",
        true,
        "(void)p0;store_payload(p1,K{32,0},10);auto seen=observe(p1);store_payload(p1,K{32,0},20);return seen+load_payload(p1,K{32,0});",
    );
    result += &make(
        "probe_rhs",
        true,
        "(void)p0;store_payload(p1,K{32,0},observe(p1));store_payload(p1,K{32,0},20);return load_payload(p1,K{32,0});",
    );
    result += &make(
        "probe_conditional",
        true,
        "(void)p0;store_payload(p1,K{32,0},10);if(a0.bits)store_payload(p1,K{32,0},20);return load_payload(p1,K{32,0});",
    );
    result
}
fn function<'a>(ir: &'a str, name: &str) -> &'a str {
    let start = ir.find(&format!("@{name}(")).unwrap();
    let start = ir[..start].rfind("define ").unwrap();
    let end = start + ir[start..].find("\n}").unwrap() + 2;
    &ir[start..end]
}
#[test]
fn emitted_access_surface_exposes_load_and_dead_store_elimination() {
    let cpp = module();
    let dir = std::env::temp_dir().join(format!("corbo-optimization-ir-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let source = dir.join("probe.cpp");
    let output = dir.join("probe.ll");
    std::fs::write(
        &source,
        format!("#define CORBO_NO_MAIN\n{cpp}\n{}", probes(&cpp)),
    )
    .unwrap();
    let compiler = std::env::var_os("CLANGXX").unwrap_or_else(|| "clang++".into());
    let result = Command::new(compiler)
        .args([
            "-std=c++17",
            "-O3",
            "-fno-exceptions",
            "-ffp-contract=off",
            "-fno-discard-value-names",
            "-S",
            "-emit-llvm",
            "-I",
        ])
        .arg(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("stdlib/native/runtime/include"))
        .arg(&source)
        .arg("-o")
        .arg(&output)
        .output()
        .expect("Clang required for optimized IR inspection (set CLANGXX)");
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    let ir = std::fs::read_to_string(&output).unwrap();
    let normal = function(&ir, "probe_normal");
    let exclusive = function(&ir, "probe_exclusive");
    assert_eq!(normal.matches("load i32,").count(), 2, "{normal}");
    assert_eq!(exclusive.matches("load i32,").count(), 1, "{exclusive}");
    let call = function(&ir, "probe_disjoint_call");
    assert_eq!(call.matches("load i32,").count(), 1, "{call}");
    assert!(call.contains("@touch_other"));
    let dead = function(&ir, "probe_dead");
    assert_eq!(dead.matches("store i32").count(), 1, "{dead}");
    assert!(dead.contains("store i32 20"));
    let observed = function(&ir, "probe_observed");
    assert_eq!(observed.matches("store i32").count(), 2, "{observed}");
    assert!(observed.contains("@observe"));
    let rhs = function(&ir, "probe_rhs");
    assert_eq!(rhs.matches("store i32").count(), 1, "{rhs}");
    assert!(
        rhs.contains("@observe"),
        "observable RHS disappeared: {rhs}"
    );
    let conditional = function(&ir, "probe_conditional");
    assert!(
        conditional.contains("10") && conditional.contains("20"),
        "{conditional}"
    );
    let production = ir
        .lines()
        .find(|line| line.starts_with("define ") && line.contains("L2f1E"))
        .unwrap();
    for name in ["%p0", "%p1"] {
        let param = production.split(',').find(|s| s.contains(name)).unwrap();
        assert!(
            param.contains("noalias") && param.contains("nonnull"),
            "{production}"
        );
    }
    std::fs::remove_dir_all(dir).unwrap();
}
#[test]
fn scalar_scopes_restitution_same_owner_effects_and_constant_operands() {
    returns_parts(
        &[
            "fn update(a:u32){a=9;}",
            "fn f(a:u32,b:u32)u32{let old=a;update(a);b=10;return old+a;}",
            "fn main()u32{let a:u32=2;let b:u32=3;let r=f(a,b);return r+a+b;}",
        ],
        30,
    );
    returns_parts(
        &[
            "const N:u32=4;",
            "fn add(a:read u32,b:read u32)u32{return a+b;}",
            "fn main()u32{return add(N,N);}",
        ],
        8,
    );
    returns_parts(
        &[
            "fn next(n:u32)u32 #(return: n) {n=n+1;return n;}",
            "fn main()u32{let n:u32=0;let value:u32=0;value=next(n);value=20;return n+value;}",
        ],
        21,
    );
    returns_parts(
        &[
            "fn f(a:u32,b:u32)u32{let old=a;{let temporary:=a;temporary=7;}b=10;return old+a;}",
            "fn main()u32{let a:u32=2;let b:u32=3;return f(a,b);}",
        ],
        9,
    );
    returns_parts(
        &[
            "const N:u32=4;",
            "fn identity(value:read u32)u32 #(return: value) {return value;}",
            // The outer read call can carry the inner materialized
            // scalar. Copy it before exporting an unrestricted result.
            "fn main()u32{let copy=identity(identity(N));return copy;}",
        ],
        4,
    );
    returns_parts(
        &[
            "fn f(value:u32){unchecked {value=9;}}",
            "fn main()u32{let n:u32=1;f(n);return n;}",
        ],
        9,
    );
    returns_parts(
        &["fn main()u32{let n:u32=0;{let x:u32=2;n=x;}{let y:u32=3;n+=y;}return n;}"],
        5,
    );
}

#[test]
fn virtual_pointers_preserve_bounds_derivation_commitment_and_exception_boundary() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let dir = std::env::temp_dir().join(format!("corbo-access-runtime-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let exe = dir.join("access");
    let result = super::compile_with_sdk(|sdk| {
        let mut command = Command::new(std::env::var_os("CXX").unwrap_or("c++".into()));
        command
            .args(["-std=c++17", "-O3", "-fexceptions", "-I"])
            .arg(root.join("stdlib/native/runtime/include"))
            .arg(root.join("tests/support/access_runtime.cpp"))
            .arg(root.join("stdlib/native/runtime/src/memory.cpp"))
            .arg(root.join("stdlib/native/runtime/src/platform.cpp"))
            .args(["-pthread", "-o"])
            .arg(&exe);
        if let Some(sdk) = sdk {
            command.arg("-isysroot").arg(sdk);
        }
        command.output().unwrap()
    });
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    let result = Command::new(&exe).output().unwrap();
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    for (mode, diagnostic) in [
        ("allocation", "native runtime exception"),
        ("static-write", "immutable static storage"),
        ("static-bounds", "out of bounds"),
        ("bounds", "out of bounds"),
        ("tail", "out of bounds"),
        ("stale", "unknown address view"),
        ("link-bounds", "unknown bounded component link"),
        ("link-stale", "unknown address view"),
        ("position-count", "sequence initialized bounds mismatch"),
        ("position-derived", "no growth authority"),
    ] {
        let output = Command::new(&exe).arg(mode).output().unwrap();
        assert!(!output.status.success());
        assert!(
            String::from_utf8_lossy(&output.stderr).contains(diagnostic),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
    }
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn generated_acquisition_entry_does_not_commit_unaccessed_pages() {
    let cpp = super::ready_parts(&[
        "fn f(a:read u32,b:read u32){}",
        "fn g(value:read u32)u32 #(return: value) {return value;}",
        "fn main(){let a:u32=1;let b:u32=2;f(a,b);g(a);}",
    ])
    .backend()
    .unwrap()
    .emit_cpp();
    assert!(!cpp.contains("_checked") && !cpp.contains("_exclusive"));
    assert!(signature(&cpp).contains("unsigned char* __restrict__ p0"));
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let dir =
        std::env::temp_dir().join(format!("corbo-unbacked-acquisition-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let source = dir.join("entry.cpp");
    let exe = dir.join("entry");
    std::fs::write(
        &source,
        format!(
            r#"
#define CORBO_NO_MAIN
{cpp}
#include <cassert>
int main() noexcept {{
    using namespace corbo_generated;
    auto* s=corbo_stack_open(1024*1024);
    auto page=corbo_stack_info(s).page_size;
    Ref parent; reserve(s,parent,page*4,8,page);
    auto left=view(s,parent,0,4,4);
    auto right=view(s,parent,page*3,4,4);
    auto* first=argument_payload(left); auto* second=argument_payload(right);
    assert(first!=nullptr&&second!=nullptr&&first!=second);
    assert(corbo_stack_info(s).committed_bytes==0);
    f1(s,Ref{{}},left,right,first,second);
    assert(corbo_stack_info(s).committed_bytes==0);
    store(s,right,K{{32,0}},9);
    assert(corbo_stack_info(s).committed_bytes==page);
    f1(s,Ref{{}},left,right,first,second);
    assert(corbo_stack_info(s).committed_bytes==page);
    assert(argument_payload(left)==first&&argument_payload(right)==second);
    auto returned=f2(s,Ref{{}},right,second);
    assert(!returned.immediate&&returned.data==second);
    assert(corbo_stack_info(s).committed_bytes==page);
    auto immutable=constant(7);
    f1(s,Ref{{}},immutable,immutable,argument_payload(immutable),argument_payload(immutable));
    Ref scalar_result;reserve(s,scalar_result,4,4,0);
    assert(corbo_stack_info(s).committed_bytes==page);
    // Returning a scalar constant materializes an owned result. Reservation
    // alone commits no page; this actual result write commits its own page.
    auto immediate=f2(s,scalar_result,immutable,argument_payload(immutable));
    assert(!immediate.immediate&&load(s,immediate,K{{32,0}})==7);
    assert(immediate.address.slot==scalar_result.address.slot);
    assert(corbo_stack_info(s).committed_bytes==page*2);
    auto again=f2(s,Ref{{}},immediate,argument_payload(immediate));
    assert(!again.immediate&&again.data==immediate.data);
    assert(corbo_stack_info(s).committed_bytes==page*2);
    release(s,scalar_result);
    release(s,parent);corbo_stack_reclaim(s);corbo_stack_close(s);
}}
"#
        ),
    )
    .unwrap();
    let result = super::compile_with_sdk(|sdk| {
        let mut command = Command::new(std::env::var_os("CXX").unwrap_or("c++".into()));
        command
            .args([
                "-std=c++17",
                "-O3",
                "-ffp-contract=off",
                "-Wall",
                "-Wextra",
                "-Werror",
                "-pthread",
                "-I",
            ])
            .arg(root.join("stdlib/native/runtime/include"))
            .arg(&source)
            .arg(root.join("stdlib/native/runtime/src/memory.cpp"))
            .arg(root.join("stdlib/native/runtime/src/platform.cpp"))
            .arg("-o")
            .arg(&exe);
        if let Some(sdk) = sdk {
            command.arg("-isysroot").arg(sdk);
        }
        command.output().unwrap()
    });
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    let output = Command::new(&exe).output().unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    std::fs::remove_dir_all(dir).unwrap();
}
