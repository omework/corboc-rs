use super::*;

#[test]
fn native_cpp_address_bindings_are_constant_pointers_and_mutate_existing_payload() {
    let source = r#"fn main()i64{
        let value=1;
        unchecked {
            let pointer=addrof(value);
            @c++(includes={"stdint.h","type_traits"}) {
                static_assert(std::is_const_v<std::remove_reference_t<decltype((${pointer}))>>);
                static_assert(std::is_pointer_v<std::remove_cv_t<std::remove_reference_t<decltype((${pointer}))>>>);
                *static_cast<int64_t*>(${pointer})=42;
            }
        }
        return value;
    }"#;
    for optimized in [false, true] {
        let program = ready(source);
        assert!(
            program
                .backend()
                .unwrap()
                .emit_cpp()
                .contains("void* const __corbo_native_operand_")
        );
        let output = run_program(program, optimized);
        assert_eq!(output.status.code(), Some(42), "{output:?}");
    }
}

#[test]
fn native_cpp_pointer_copies_are_local_and_do_not_rebind_corbo_addresses() {
    let source = r#"fn main()i64{
        let first=1;let second=2;
        unchecked {
            let p=addrof(first);let q=addrof(second);
            @c++ { auto local=${p};local=${q};*static_cast<int64_t*>(local)=41; }
            @c++ { *static_cast<int64_t*>(${p})+=1; }
        }
        return first+second;
    }"#;
    assert_eq!(run(source).status.code(), Some(43));
}

#[test]
fn native_cpp_rebinding_a_corbo_pointer_is_a_native_compile_error() {
    let program = ready(
        "fn main(){let a=1;let b=2;unchecked{let p=addrof(a);let q=addrof(b);@c++ { ${p}=${q}; }}}",
    );
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let dir = std::env::temp_dir().join(format!(
        "corbo-native-pointer-diagnostic-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    std::fs::create_dir(&dir).unwrap();
    let cpp = dir.join("program.cpp");
    std::fs::write(&cpp, program.backend().unwrap().emit_cpp()).unwrap();
    let output = Command::new(std::env::var_os("CXX").unwrap_or("c++".into()))
        .args(["-std=c++17", "-fsyntax-only", "-I"])
        .arg(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("stdlib/native/runtime/include"))
        .arg(&cpp)
        .output()
        .unwrap();
    std::fs::remove_dir_all(&dir).unwrap();
    assert!(!output.status.success());
    let error = String::from_utf8_lossy(&output.stderr);
    assert!(
        error.contains("const") || error.contains("read-only"),
        "{error}"
    );
    assert!(error.contains("__corbo_native_operand_"), "{error}");
}

#[test]
fn native_cpp_addresses_follow_partial_component_storage_and_restitution() {
    let source = "struct Data{a:i64;b:i64;new(){self.a=1;self.b=2;}}fn update(data:Data{a}){unchecked{let p=addrof(data.a);@c++ { *static_cast<int64_t*>(${p})=40; }}}fn main()i64{let data=Data::new();update(data);return data.a+data.b;}";
    assert_eq!(run(source).status.code(), Some(42));
}

#[test]
fn native_cpp_pointer_copies_keep_constness_and_calls_invalidate_scalar_facts() {
    let source = r#"fn update(value:bool){unchecked{let pointer=addrof(value);let copy=pointer;@c++(includes={"type_traits"}){static_assert(std::is_const_v<std::remove_reference_t<decltype((${copy}))>>);*static_cast<bool*>(${copy})=true;}}}fn main()i64{let flag=false;update(flag);if flag{return 42;}return 1;}"#;
    for optimized in [false, true] {
        assert_eq!(
            run_program(ready(source), optimized).status.code(),
            Some(42)
        );
    }
}
