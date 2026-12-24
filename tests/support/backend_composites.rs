use super::*;
#[test]
fn constructs_and_reads_fixed_structs_and_tuples() {
    returns_parts(
        &[
            "struct Cell{value:i64;new(){self.value=7;}}",
            "fn main()i64{let c=Cell::new();let n=c.value;return n;}",
        ],
        7,
    );
    returns_parts(
        &[
            "struct Cell:read{value:i64;new(value:i64){self.value=value;}}",
            "fn main()i64{let c=Cell::new(9);let n=c.value;return n;}",
        ],
        9,
    );
    returns_parts(
        &["fn main()i64{let pair=(2,3);let(a,b)=pair;return a+b;}"],
        5,
    );
}
#[test]
fn nested_construction_and_component_mutation() {
    returns_parts(
        &[
            "struct Leaf{n:i64;new(v:i64){self.n=v;}}",
            "struct Box{item:Leaf;new(){self.item=Leaf::new(4);}}",
            "fn main()i64{let b=Box::new();b.item.n+=3;let n=b.item.n;return n;}",
        ],
        7,
    );
}
#[test]
fn cleanup_mutates_owned_component_after_restitution() {
    assert_trace(
        "struct Box{
            n:i64;
            new(n:i64){self.n=n;}
            fn clean(self){self.n+=4;mark(self.n);}
        }
        fn main()i64{
            let n=1;
            {let b=Box::new(n);{let temp:=b.n;temp+=2;}if b.n!=3{return 0;}}
            return n;
        }",
        1,
        &[7],
    );
}
#[test]
fn replacement_uses_saved_linked_reservations() {
    returns_parts(
        &[
            "struct Leaf{n:i64;new(n:i64){self.n=n;}}",
            "struct Box{leaf:Leaf;new(){self.leaf=Leaf::new(1);self.leaf=Leaf::new(2);}}",
            "fn main()i64{let b=Box::new();let n=b.leaf.n;return n;}",
        ],
        2,
    );
}
#[test]
fn composite_parameters_methods_returns_and_scalar_component_arguments() {
    returns_parts(
        &[
            "struct Item{n:i64;new(n:i64){self.n=n;}fn get(self:read)i64{let n=self.n;return n;}}",
            "fn make()Item{return Item::new(6);}",
            "fn change(value:Item){value.n+=2;}",
            "fn increment(value:i64){value+=1;}",
            "fn main()i64{let item=make();change(item);increment(item.n);return item.get();}",
        ],
        9,
    );
    returns_parts(
        &[
            "struct Item{n:i64;new(){self.n=5;}}",
            "fn identity(value:Item)Item #(return: value) {return value;}",
            "fn main()i64{let item=Item::new();{let temporary=identity(item);temporary.n=8;}let n=item.n;return n;}",
        ],
        8,
    );
}
#[test]
fn generic_constructors_and_retained_components() {
    returns_parts(
        &[
            "#(type:T)struct Box{value:T;new(value:T){self.value=value;}}",
            "fn main()i64{let n=6;{let b=Box<i64>::new(n);b.value+=1;if n!=6{return 0;}let result=b.value;return result;}}",
        ],
        7,
    );
    returns_parts(
        &[
            "struct Leaf{n:i64;new(){self.n=3;}}",
            "struct Box{leaf:Leaf;new(leaf:retain Leaf) #(return: leaf) {self.leaf=leaf;}}",
            "fn main()i64{let leaf=Leaf::new();let b=Box::new(leaf);let n=b.leaf.n;return n;}",
        ],
        3,
    );
}
#[test]
fn tuples_support_nested_components_arguments_and_returns() {
    returns_parts(
        &[
            "fn pair()(i64,i64){let p=(2,7);return p;}",
            "fn sum(value:(i64,i64))i64{let(a,b):=value;return a+b;}",
            "fn main()i64{let value=pair();return sum(value);}",
        ],
        9,
    );
    returns_parts(
        &[
            "struct Leaf{n:i64;new(){self.n=4;}}",
            "fn main()i64{let pair=(Leaf::new(),3);let(a,b)=pair;let n=a.n;return n+b;}",
        ],
        7,
    );
}
#[test]
fn replacing_a_temporary_restitutes_its_previous_value() {
    returns_parts(
        &[
            "struct Leaf{n:i64;new(n:i64){self.n=n;}}",
            "struct Box{leaf:Leaf;new(){self.leaf=Leaf::new(1);}}",
            "fn main()i64{let b=Box::new();{let t:=b.leaf;t=Leaf::new(9);}let n=b.leaf.n;return n;}",
        ],
        1,
    );
}
#[test]
fn linked_requirements_forward_through_input_calls() {
    returns_parts(
        &[
            "struct Leaf{n:i64;new(n:i64){self.n=n;}}",
            "struct Box{leaf:Leaf;new(){self.leaf=Leaf::new(1);}}",
            "fn change(value:Box){value.leaf=Leaf::new(8);}",
            "fn main()i64{let b=Box::new();change(b);let n=b.leaf.n;return n;}",
        ],
        8,
    );
}
#[test]
fn branch_initialization_and_repeated_constructor_instances() {
    returns_parts(
        &[
            "struct Cell{n:i64;new(flag:bool){if flag{self.n=2;}else{self.n=3;}}}",
            "fn main()i64{let n=0;while n<12{let c=Cell::new(1==1);n+=c.n;}return n;}",
        ],
        12,
    );
    returns_parts(
        &[
            "struct Cell:read{n:i64;new(flag:bool){if flag{self.n=7;return;}self.n=9;}}",
            "fn main()i64{let c=Cell::new(1==0);let n=c.n;return n;}",
        ],
        9,
    );
}
#[test]
fn parent_clean_runs_before_nested_component_clean() {
    assert_trace(
        "struct Leaf{
            n:i64;
            new(n:i64){self.n=n;}
            fn clean(self){self.n+=2;mark(self.n);}
        }
        struct Box{
            leaf:Leaf;
            new(leaf:retain Leaf) #(return:leaf){self.leaf=leaf;}
            fn clean(self){self.leaf.n+=3;mark(self.leaf.n);}
        }
        fn main()i64{let n=1;{let leaf=Leaf::new(n);let b=Box::new(leaf);}return n;}",
        1,
        &[4, 6],
    );
}
#[test]
fn acquired_component_targets_use_the_saved_predecessor() {
    returns_parts(
        &[
            "struct Leaf{n:i64;new(n:i64){self.n=n;}}",
            "struct Box{leaf:Leaf;new(){self.leaf=Leaf::new(1);}fn index(self,position:usize)Leaf #(return:self.leaf){let part:=self.leaf;return part;}}",
            "fn main()i64{let b=Box::new();b[0]=Leaf::new(9);let n=b.leaf.n;return n;}",
        ],
        9,
    );
}
#[test]
fn temporary_receiver_replaces_only_the_owned_subtree() {
    assert_trace(
        "struct Leaf{n:i64;new(n:i64){self.n=n;}fn clean(self){mark(self.n);}}
        struct Holder{
            leaf:Leaf;
            new(){self.leaf=Leaf::new(1);}
            fn reset(self){self.leaf=Leaf::new(3);mark(2);}
        }
        fn main()i64{
            let holder=Holder::new();
            holder.reset();
            let n=holder.leaf.n;
            return n;
        }",
        3,
        &[1, 2, 3],
    );
}

#[test]
fn unpacked_call_result_keeps_each_child_until_its_new_owner_ends() {
    assert_trace(
        "struct Item{n:i64;new(n:i64){self.n=n;}fn clean(self){mark(self.n);}}
        fn pair()(Item,Item){return (Item::new(1),Item::new(2));}
        fn consume(item:retain Item){}
        fn main()i64{
            let (a,b)=pair();
            mark(3);
            consume(a);
            mark(4);
            consume(b);
            return 42;
        }",
        42,
        &[3, 1, 4, 2],
    );
}

#[test]
fn cleanup_can_replace_a_component_using_saved_storage() {
    assert_trace(
        "struct Leaf{n:i64;new(n:i64){self.n=n;}fn clean(self){mark(self.n);}}
        struct Box{
            leaf:Leaf;
            count:i64;
            new(count:i64){self.leaf=Leaf::new(1);self.count=count;}
            fn clean(self){self.leaf=Leaf::new(9);self.count+=3;mark(self.count);}
        }
        fn main()i64{let n=1;{let b=Box::new(n);}return n;}",
        1,
        &[1, 4, 9],
    );
}
#[test]
fn linked_results_forward_across_wrappers_and_distinct_calls() {
    returns_parts(
        &[
            "struct Leaf{n:i64;new(n:i64){self.n=n;}}",
            "struct Box{leaf:Leaf;new(){self.leaf=Leaf::new(1);self.leaf=Leaf::new(2);}}",
            "fn make()Box{return Box::new();}",
            "fn main()i64{let a=make();let b=make();a.leaf.n+=3;let n=a.leaf.n+b.leaf.n;return n;}",
        ],
        7,
    );
}
#[test]
fn tuple_constants_and_empty_structs_use_existing_operand_contracts() {
    returns_parts(
        &[
            "const N:i64=4;",
            "fn main()i64{let pair=(N,3);let(a,b)=pair;return a+b;}",
        ],
        7,
    );
    returns_parts(
        &[
            "struct Empty{new(){}}",
            "fn main()i64{let pair=(Empty::new(),8);let(a,b)=pair;return b;}",
        ],
        8,
    );
}

#[test]
fn recursive_components_preserve_field_restitution_and_stable_storage() {
    for (mode, after) in [("", "let n=item.counter;return n;"), ("retain ", "return 42;")] {
        let source = "
            struct Item{
                counter:i64;
                new(counter:i64){self.counter=counter;}
                fn clean(self){mark(self.counter);}
            }
            fn recur(again:bool,item:MODEItem)Item #(return:item){
                if again{return recur(false,item);}
                return item;
            }
            fn main()i64{
                let item=Item::new(0);
                {let result=recur(true,item);{let n:=result.counter;n+=42;}}
                AFTER
            }"
            .replace("MODE", mode)
            .replace("AFTER", after);
        assert_trace(&source, 42, &[42]);
    }
}
#[test]
fn result_memberships_preserve_same_typed_field_restitution_and_cleanup() {
    assert_trace(
        "struct Item{
            value:i64;
            new(value:i64){self.value=value;}
            fn clean(self){self.value+=10;mark(self.value);}
        }
        struct Pair{
            left:Item;
            right:Item;
            new(item:retain Item) #(return:item){self.left=item;self.right=Item::new(1);}
            fn select(self)Item #(return:self.left){return self.left;}
        }
        fn main()i64{
            let item=Item::new(1);
            let pair=Pair::new(item);
            {let selected=pair.select();selected.value=42;}
            let answer=pair.left.value;
            if pair.right.value!=1{return 0;}
            return answer;
        }",
        42,
        &[11, 52],
    );
}


#[test]
fn conditional_returns_use_the_selected_slot_after_cleanup() {
    // Both results must be constructed before evaluating the condition.
    let p = ready_parts(&[
        "struct Item{n:i64;new(n:i64){self.n=n;}fn clean(self){self.n=0;}}",
        "fn choose(x:i64,y:i64)Item{let a=Item::new(x);let b=Item::new(y);if a.n>b.n{return a;}return b;}",
        "fn main()i64{let left=choose(20,1);let right=choose(2,22);let n=left.n+right.n;return n;}",
    ]);
    let cpp = p.backend().unwrap().emit_cpp();
    assert!(cpp.contains("selected_slot(resource["), "missing planned conditional release");
    let result = run_program(p, true);
    assert_eq!(result.status.code(), Some(42), "{}", String::from_utf8_lossy(&result.stderr));
}

#[test]
fn conditional_result_cleanup_precedes_the_callers_next_instruction() {
    let source = concat!(
        "struct Item{n:i64;new(n:i64){self.n=n;}",
        "fn clean(self){unchecked{@c++(includes={\"stdio.h\"}){putchar(88);}}}}",
        "fn choose(flag:bool)Item{let a=Item::new(20);let b=Item::new(22);if flag{return a;}return b;}",
        "fn main()i64{let sum=0;{let a=choose(true);",
        "unchecked{@c++(includes={\"stdio.h\"}){putchar(65);}}sum+=a.n;}",
        "{let b=choose(false);unchecked{@c++(includes={\"stdio.h\"}){putchar(66);}}sum+=b.n;}return sum;}"
    );
    let output=run(source);
    assert_eq!(output.status.code(),Some(42),"{output:?}");
    assert_eq!(output.stdout,b"XAXXBX");
}

#[test]
fn retained_constructor_input_stays_in_the_original_slot() {
    returns(
        concat!(
            "struct Leaf{n:i64;new(){self.n=42;}}",
            "struct Box{leaf:Leaf;new(leaf:retain Leaf) #(return:leaf){self.leaf=leaf;}}",
            "fn address(item:read Leaf)usize{let value:usize=0;unchecked{let p=addrof(item);let out=addrof(value);@c++(includes={\"stdint.h\"}){*static_cast<uint64_t*>(${out})=reinterpret_cast<uintptr_t>(${p});}}return value;}",
            "fn main()i64{let leaf=Leaf::new();let before=address(leaf);let b=Box::new(leaf);",
            "if before!=address(b.leaf){return 1;}let n=b.leaf.n;return n;}",
        ),
        42,
    );
}

#[test]
fn forwarded_retained_components_keep_distinct_source_addresses() {
    returns(
        concat!(
            "struct Leaf{n:i64;new(n:i64){self.n=n;}}",
            "struct Pair{left:Leaf;right:Leaf;",
            "new(a:retain Leaf,b:retain Leaf) #(return:(a,b)){self.left=b;self.right=a;}}",
            "fn wrap(a:retain Leaf,b:retain Leaf)Pair #(return:(a,b)){return Pair::new(a,b);}",
            "fn address(item:read Leaf)usize{let value:usize=0;unchecked{let p=addrof(item);let out=addrof(value);@c++(includes={\"stdint.h\"}){*static_cast<uint64_t*>(${out})=reinterpret_cast<uintptr_t>(${p});}}return value;}",
            "fn build()Pair{let a=Leaf::new(20);let b=Leaf::new(22);",
            "let left=address(b);let right=address(a);let pair=wrap(a,b);",
            "if left!=address(pair.left){pair.left.n=0;}",
            "if right!=address(pair.right){pair.right.n=0;}return pair;}",
            "fn main()i64{let pair=build();return pair.left.n+pair.right.n;}"
        ),
        42,
    );
}

#[test]
fn component_handoffs_and_branch_replacement_keep_cleanup_order() {
    assert_trace(
        "struct Item{
            n:i64;
            new(n:i64){self.n=n;}
            fn clean(self){mark(self.n);}
        }
        struct Box{item:Item;new(){self.item=Item::new(1);}}
        fn update(b:Box,flag:read bool){
            if flag {let temp:=b.item;temp.n+=2;}
            else {let other:=b.item;other.n+=4;}
            b.item=Item::new(9);
        }
        fn main()i64{
            {let b=Box::new();update(b,true);}
            {let b=Box::new();update(b,false);}
            return 42;
        }",
        42,
        &[3,9,5,9],
    );
}
