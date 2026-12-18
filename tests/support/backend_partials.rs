use super::*;

#[test]
fn runtime_index_method_results_keep_the_selected_original_component() {
    for (index, expected) in [(0, 2), (1, 7)] {
        returns_parts(
            &[
                "struct Data{a:i64;b:i64;new(){self.a=2;self.b=7;}fn index(self,i:usize)i64{if i==0{return self.a;}return self.b;}}",
                &format!(
                    "fn main()i64{{let data=Data::new();let selected=data[{index}];let copied=selected;return copied;}}"
                ),
            ],
            expected,
        );
    }
}
#[test]
fn partial_parameter_descriptors_preserve_original_component_storage() {
    let output = run(
        "struct Data{a:i64;b:i64;new(){self.a=1;self.b=2;}}fn update(data:Data{a}){data.a=9;}fn main()i64{let data=Data::new();update(data);let n=data.a+data.b;return n;}",
    );
    assert_eq!(output.status.code(), Some(11), "{output:?}");
}

#[test]
fn nested_partial_descriptors_and_with_blocks_reuse_saved_nested_links() {
    let output = run(
        "struct Pair{a:i64;b:i64;new(){self.a=1;self.b=2;}}struct Data{left:Pair;right:Pair;new(){self.left=Pair::new();self.right=Pair::new();}}fn update(data:Data{left.a,right.a}){data.left.a=4;data.right.a=5;}fn main()i64{let data=Data::new();update(data);with(read data{left.b}){let n=data.left.b;}let result=data.left.a+data.right.a;return result;}",
    );
    assert_eq!(output.status.code(), Some(9), "{output:?}");
}
