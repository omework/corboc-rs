use super::*;
#[test]
fn decoded_literals_and_static_constants_keep_bounded_byte_storage() {
    let output =
        run("fn main()i64{let text=\"a\\nb\";match text{\"a\\nb\"=>{return 7;},_=>{return 2;}}}");
    assert_eq!(output.status.code(), Some(7), "{output:?}");
    returns_parts(
        &[
            "const TEXT:str=\"é🦀\\0\";",
            "fn inspect(value:read str)i64{match value{\"é🦀\\0\"=>{return 9;},_=>{return 1;}}}",
            "fn main()i64{return inspect(TEXT);}",
        ],
        9,
    );
}
