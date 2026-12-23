use super::*;

#[test]
fn callable_descriptors_execute_named_aliases_and_captured_closures() {
    returns_parts(
        &[
            "fn helper()i64{return 4;}",
            "fn main()i64{let f=helper;return f();}",
        ],
        4,
    );
    let output = run("fn main()i64{let n=7;let f=|x:i64|{n+x};return f(3);}");
    assert_eq!(output.status.code(), Some(10), "{output:?}");
}

#[test]
fn callable_parameters_results_and_repeated_capture_state_use_saved_contracts() {
    returns_parts(
        &[
            "fn helper(n:i64)i64{return n+2;}",
            "#(type:F)fn identity(value:F)F #(return: value) {return value;}",
            "#(type:F)fn apply(f:F,n:i64)i64 #(return:n){return f(n);}",
            "fn main()i64{let f=identity(helper);return apply(f,5);}",
        ],
        7,
    );
    let output = run(
        "fn main()i64{let n=7;let f=|x:i64|{n+=x;let r=n;return r;};let a=f(2);let b=f(3);return a+b+n;}",
    );
    assert_eq!(output.status.code(), Some(28), "{output:?}");
    returns_parts(
        &[
            "struct Data{value:i64;new(){self.value=1;}}",
            "fn main()i64{let data=Data::new();{let action=|n:i64|{data.value+=n;};action(4);}let result=data.value;return result;}",
        ],
        5,
    );
}

#[test]
fn generic_callable_alias_uses_each_saved_concrete_specialization() {
    returns_parts(
        &[
            "#(type:T)fn identity(value:T)T #(return: value) {return value;}",
            "fn main()i64{let f=identity;let a=f(4);let b=f<u8>(3);if b==3{a+=1;}return a;}",
        ],
        5,
    );
    returns_parts(
        &[
            "#(type:T)fn identity(value:T)T #(return: value) {return value;}",
            "#(type:F)fn forward(value:F)F #(return: value) {return value;}",
            "#(type:F)fn apply(f:F,n:i64)i64 #(return:n){return f(n);}",
            "fn main()i64{let f=forward(identity);let a=apply(f,5);let b=f<u8>(3);if b==3{a+=1;}return a;}",
        ],
        6,
    );
}
