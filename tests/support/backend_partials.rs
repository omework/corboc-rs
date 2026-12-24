use super::*;

#[test]
fn runtime_index_method_results_keep_the_selected_original_component() {
    for (index, expected) in [(0, 2), (1, 7)] {
        returns_parts(
            &[
                "struct Data{a:i64;b:i64;new(){self.a=2;self.b=7;}fn index(self,i:usize)i64 #(return:self.a|self.b){if i==0{return self.a;}return self.b;}}",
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

#[test]
fn selected_scalar_assignments_write_the_actual_component_and_invoke_the_getter_once() {
    for (index, expected) in [(0, 21), (1, 16)] {
        let source = format!(
            "struct Data{{a:i64;b:i64;calls:i64;new(){{self.a=2;self.b=7;self.calls=0;}}fn index(self,i:usize)i64 #(return:self.a|self.b){{self.calls+=1;if i==0{{return self.a;}}return self.b;}}}}fn main()i64{{let data=Data::new();data[{index}]=4;return data.calls*10+data.a+data.b;}}"
        );
        let output = run(&source);
        assert_eq!(output.status.code(), Some(expected), "{source}: {output:?}");
    }
}

#[test]
fn selected_composite_assignments_rebind_only_the_actual_component() {
    for (index, expected) in [(0, 11), (1, 10)] {
        let source = format!(
            "struct Leaf{{n:i64;new(n:i64){{self.n=n;}}}}struct Data{{a:Leaf;b:Leaf;new(){{self.a=Leaf::new(1);self.b=Leaf::new(2);}}fn index(self,i:usize)Leaf #(return:self.a|self.b){{if i==0{{return self.a;}}return self.b;}}}}fn main()i64{{let data=Data::new();data[{index}]=Leaf::new(9);return data.a.n+data.b.n;}}"
        );
        let output = run(&source);
        assert_eq!(output.status.code(), Some(expected), "{source}: {output:?}");
    }
}

#[test]
fn selected_composite_replacement_finalizes_old_and_new_values_once() {
    let prefix = "
        struct Leaf{n:i64;new(n:i64){self.n=n;}fn clean(self){mark(self.n);}}
        struct Data{
            a:Leaf;
            b:Leaf;
            new(){self.a=Leaf::new(1);self.b=Leaf::new(2);}
            fn index(self,i:usize)Leaf #(return:self.a|self.b){
                if i==0{return self.a;}return self.b;
            }
        }";
    for index in [0, 1] {
        let source = format!(
            "{prefix}fn main()i64{{{{let data=Data::new();data[{index}]=Leaf::new(3);mark(4);}}return 3;}}"
        );
        let output = run_program(traced_program(&source), false);
        assert_eq!(output.status.code(), Some(3), "{source}: {output:?}");
        assert_eq!(output.stdout.len(), 4);
        assert_eq!(&output.stdout[..2], &[index + 1, 4]);
        let mut remaining = output.stdout[2..].to_vec();
        remaining.sort_unstable();
        assert_eq!(remaining, [2 - index, 3]);
    }
}

#[test]
fn selected_nested_variant_assignment_checks_tags_before_accessing_payload_cells() {
    let prefix = "struct Leaf{n:i64;new(n:i64){self.n=n;}}struct Wrap{pad:i64;leaf:Leaf;new(){self.pad=0;self.leaf=Leaf::new(2);}}enum Choice{Direct(Leaf),Nested(Wrap)}struct Data{choice:Choice;new(flag:bool){if flag{self.choice=Choice::Direct(Leaf::new(1));}else{self.choice=Choice::Nested(Wrap::new());}}fn index(self,i:usize)Leaf #(return:partial self){match self.choice{Choice::Direct(leaf)=>{return leaf;},Choice::Nested(wrapper)=>{return wrapper.leaf;}}}}";
    for flag in ["true", "false"] {
        let source = format!(
            "{prefix}fn main()i64{{let data=Data::new({flag});data[0]=Leaf::new(9);let selected=data[0];let n=selected.n;return n;}}"
        );
        let output = run(&source);
        assert_eq!(output.status.code(), Some(9), "{source}: {output:?}");
    }
}

#[test]
fn direct_field_lookups_keep_disjoint_field_acquisitions_independent_through_the_pipeline() {
    let source = "struct Data{a:i64;b:i64;c:i64;new(){self.a=1;self.b=2;self.c=3;}}fn update(data:Data{a,c},other:i64){data.a+=other;data.c+=other;other+=1;}fn main()i64{let data=Data::new();{let b:=data.b;update(data,b);b+=1;}return data.a+data.b+data.c;}";
    for optimized in [false, true] {
        let p = ready(source);
        let ir = p.backend().unwrap();
        assert!(
            ir.functions[ir.entry]
                .blocks
                .iter()
                .flat_map(|b| &b.instructions)
                .any(|op| {
                    matches!(&op.instruction, backend::Instruction::View { parts, .. }
                if parts.iter().any(|part| part.fields.len() == 2))
                })
        );
        let output = run_program(p, optimized);
        assert_eq!(output.status.code(), Some(12), "{output:?}");
    }
}

#[test]
fn nested_binding_lookup_follows_replaced_component_storage_and_preserves_omitted_fields() {
    let source = "struct Pair{a:i64;b:i64;new(n:i64){self.a=n;self.b=n;}}struct Data{left:Pair;right:Pair;new(){self.left=Pair::new(1);self.right=Pair::new(2);}}fn update(data:Data{left.a,right.b}){data.left.a=4;data.right.b=5;}fn main()i64{let data=Data::new();data.left=Pair::new(9);update(data);return data.left.a+data.left.b+data.right.a+data.right.b;}";
    let output = run(source);
    assert_eq!(output.status.code(), Some(20), "{output:?}");
}
