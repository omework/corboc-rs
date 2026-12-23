use super::*;

#[test]
fn unit_and_payload_variants_use_runtime_tags() {
    returns_parts(
        &[
            "enum Choice{Empty,Value(i64),Pair(i64,i64)}",
            "fn select(flag:bool)Choice{if flag{return Choice::Pair(3,4);}return Choice::Empty;}",
            "fn main()i64{let result=0;let a=select(1==1);match a{Choice::Empty=>{result=1;},Choice::Value(n)=>{result=n;},Choice::Pair(a,b)=>{result=a+b;}}return result;}",
        ],
        7,
    );
    returns_parts(
        &[
            "enum Choice{Empty,Value(i64)}",
            "fn main()i64{let result=0;let a=Choice::Empty;match a{Choice::Value(n)=>{result=n;},Choice::Empty=>{result=9;}}return result;}",
        ],
        9,
    );
}

#[test]
fn let_conditions_extract_only_success_payloads() {
    for (flag, expected) in [("1==1", 6), ("1==0", 2)] {
        returns_parts(
            &[
                "enum Maybe{Some(i64),#(?)None}",
                "fn get(flag:bool)Maybe{if flag{return Maybe::Some(6);}return Maybe::None;}",
                &format!(
                    "fn main()i64{{let n=0;if let value=get({flag}){{n=value;}}else{{n=2;}}return n;}}"
                ),
            ],
            expected,
        );
    }
}

#[test]
fn while_let_calls_again_and_exits_on_failure() {
    returns_parts(
        &[
            "enum Maybe{Some(i64),#(?)None}",
            "fn next(n:i64)Maybe{if n>0{n-=1;return Maybe::Some(n);}return Maybe::None;}",
            "fn main()i64{let left=4;let sum=0;while let value=next(left){sum+=value;}return sum;}",
        ],
        6,
    );
}

#[test]
fn question_extracts_or_propagates_the_same_enum() {
    for (flag, expected) in [("1==1", 8), ("1==0", 3)] {
        returns_parts(
            &[
                "enum Maybe{Some(i64),#(?)None}",
                "fn get(flag:bool)Maybe{if flag{return Maybe::Some(7);}return Maybe::None;}",
                "fn add(flag:bool)Maybe{let n=get(flag)?;return Maybe::Some(n+1);}",
                &format!(
                    "fn main()i64{{let n=0;if let value=add({flag}){{n=value;}}else{{n=3;}}return n;}}"
                ),
            ],
            expected,
        );
    }
}

#[test]
fn nested_variant_and_scalar_patterns_preserve_arm_order() {
    returns_parts(
        &[
            "enum Inner{Value(i64),Empty}",
            "enum Outer{Wrapped(Inner),Empty}",
            "fn main()i64{let value=Outer::Wrapped(Inner::Value(-3));let n=0;match value{Outer::Wrapped(Inner::Value(2))=>{n=1;},Outer::Wrapped(Inner::Value(-3))=>{n=7;},_=>{n=4;}}return n;}",
        ],
        7,
    );
}

#[test]
fn question_control_suffixes_are_lazy_and_unwind_scopes() {
    returns_parts(
        &[
            "enum Maybe{Some(i64),#(?)None}",
            "fn get(flag:bool)Maybe{if flag{return Maybe::Some(5);}return Maybe::None;}",
            "fn side(n:i64)i64{n+=1;return 9;}",
            "fn run(flag:bool,n:i64)i64{let x=get(flag)?.return(side(n));return x;}",
            "fn main()i64{let n=0;let a=run(1==1,n);let b=run(1==0,n);return a+b+n;}",
        ],
        15,
    );
    returns_parts(
        &[
            "enum Maybe{Some(i64),#(?)None}",
            "fn get(flag:bool)Maybe{if flag{return Maybe::Some(5);}return Maybe::None;}",
            "fn main()i64{let n=0;let total=0;while n<5{n+=1;let a=get(n>2)?.continue;total+=a;let b=get(n<4)?.break;total+=b;}return total;}",
        ],
        15,
    );
    returns_parts(
        &[
            "enum Maybe{Some(i64),#(?)None}",
            "fn get()Maybe{return Maybe::None;}",
            "fn early(n:i64){n+=1;let x=get()?.return;n+=9;}",
            "fn main()i64{let n=0;early(n);return n;}",
        ],
        1,
    );
}

#[test]
fn composite_payload_cleanup_selects_the_active_variant() {
    for (flag, expected) in [("1==1", 4), ("1==0", 7)] {
        let source = "
            struct A{n:i64;new(n:i64){self.n=n;}fn clean(self){self.n+=3;mark(self.n);}}
            struct B{n:i64;new(n:i64){self.n=n;}fn clean(self){self.n+=6;mark(self.n);}}
            enum Choice{First(A),Second(B),Empty}
            fn get(flag:bool,n:i64)Choice{
                if flag{return Choice::First(A::new(n));}
                return Choice::Second(B::new(n));
            }
            fn main()i64{let n=1;{let value=get(FLAG,n);}return n;}"
            .replace("FLAG", flag);
        assert_trace(&source, 1, &[expected]);
    }
}

#[test]
fn generic_multi_payload_and_borrowed_enum_arguments() {
    returns_parts(
        &[
            "enum Maybe<T>{Some(T),#(?)None}",
            "fn get()Maybe<i64>{return Maybe<i64>::Some(8);}",
            "fn main()i64{let result=0;if let value=get(){result=value;}return result;}",
        ],
        8,
    );
    returns_parts(
        &[
            "enum Pair{Value(i64,i64),#(?)Empty}",
            "fn get()Pair{return Pair::Value(3,8);}",
            "fn main()i64{let n=0;if let pair=get(){let(a,b)=pair;n=a+b;}return n;}",
        ],
        11,
    );
    returns_parts(
        &[
            "enum Choice{Value(i64),Empty}",
            "fn change(value:Choice){match value{Choice::Value(n)=>{n+=3;},_=>{}}}",
            "fn main()i64{let value=Choice::Value(4);change(value);let result=0;match value{Choice::Value(n)=>{result=n;},_=>{}}return result;}",
        ],
        4,
    );
    returns_parts(
        &[
            "struct Item{n:i64;new(){self.n=4;}}",
            "enum Choice{Value(Item),Empty}",
            "fn change(value:Choice){match value{Choice::Value(item)=>{item.n+=3;},_=>{}}}",
            "fn main()i64{let value=Choice::Value(Item::new());change(value);let result=0;match value{Choice::Value(item)=>{result=item.n;},_=>{}}return result;}",
        ],
        7,
    );
}

#[test]
fn scalar_pattern_widths_characters_floats_and_booleans() {
    for (ty, value, pattern, expected) in [
        ("i8", "-128", "-128", 8),
        ("u64", "18446744073709551615", "18446744073709551615", 8),
        ("f32", "-1.5", "-1.5", 8),
        ("f64", "2.5", "1.5", 3),
        ("char", "'é'", "'é'", 8),
        ("bool", "1==1", "false", 3),
    ] {
        returns_parts(
            &[
                &format!("enum Choice{{Value({ty}),Empty}}"),
                &format!(
                    "fn main()i64{{let value=Choice::Value({value});let result=0;match value{{Choice::Value({pattern})=>{{result=8;}},_=>{{result=3;}}}}return result;}}"
                ),
            ],
            expected,
        );
    }
}

#[test]
fn while_let_break_continue_and_early_return_keep_the_saved_edges() {
    returns_parts(
        &[
            "enum Maybe{Some(i64),#(?)None}",
            "fn next(n:i64)Maybe{if n>0{n-=1;return Maybe::Some(n);}return Maybe::None;}",
            "fn main()i64{let left=5;let sum=0;while let value=next(left){if value==4{continue;}if value==1{break;}sum+=value;}return sum+left;}",
        ],
        6,
    );
    returns_parts(
        &[
            "enum Maybe{Some(i64),#(?)None}",
            "fn next(n:i64)Maybe{if n>0{n-=1;return Maybe::Some(n);}return Maybe::None;}",
            "fn main()i64{let left=5;while let value=next(left){return value;}return 0;}",
        ],
        4,
    );
}

#[test]
fn question_failure_payloads_and_success_loans_survive_returns() {
    for (flag, expected) in [("1==1", 6), ("1==0", 9)] {
        returns_parts(
            &[
                "enum Result{Value(i64),#(?)Failure(i64)}",
                "fn get(flag:bool)Result{if flag{return Result::Value(5);}return Result::Failure(9);}",
                "fn next(flag:bool)Result{let n=get(flag)?;return Result::Value(n+1);}",
                &format!(
                    "fn main()i64{{let value=next({flag});let result=0;match value{{Result::Value(n)=>{{result=n;}},Result::Failure(n)=>{{result=n;}}}}return result;}}"
                ),
            ],
            expected,
        );
    }
    returns_parts(
        &[
            "struct Item{n:i64;new(){self.n=2;}}",
            "enum Maybe{Some(Item),#(?)None}",
            "fn get(value:Item)Maybe #(return:value){return Maybe::Some(value);}",
            "fn extract(value:Item)Item #(return:value){let result=get(value)?.return(Item::new());return result;}",
            "fn main()i64{let item=Item::new();{let temporary=extract(item);temporary.n+=5;}let result=item.n;return result;}",
        ],
        7,
    );
}

#[test]
fn ordinary_parser_compiles_question_return_without_member_ambiguity() {
    returns(
        "enum Maybe{Some(i64),#(?)None}fn get()Maybe{return Maybe::None;}fn main()i64{let n=get()?.return(9);return n;}",
        9,
    );
}

#[test]
fn retained_unknown_and_nested_enum_cleanup_uses_short_circuit_guards() {
    for (flag, expected) in [("1==1", &[5][..]), ("1==0", &[])] {
        let source = "
            struct Item{n:i64;new(n:i64){self.n=n;}fn clean(self){self.n+=4;mark(self.n);}}
            enum Inner{Value(Item),Empty}
            enum Outer{Value(Inner),Empty}
            fn make(flag:bool,n:i64)Outer{
                if flag{return Outer::Value(Inner::Value(Item::new(n)));}
                return Outer::Empty;
            }
            fn consume(value:retain Outer){}
            fn main()i64{let n=1;let value=make(FLAG,n);consume(value);return n;}"
            .replace("FLAG", flag);
        assert_trace(&source, 1, expected);
    }
}

#[test]
fn retained_wrappers_preserve_payload_restitution_through_helpers() {
    for (setup, expected) in [
        ("let item=Item::new(n);let wrapped=Choice::Value(item);forward(wrapped);mark(item.n);", &[1,5][..]),
        ("let wrapped=Choice::Value(Item::new(n));forward(wrapped);", &[5][..]),
    ] {
        let source = "
            struct Item{n:i64;new(n:i64){self.n=n;}fn clean(self){self.n+=4;mark(self.n);}}
            enum Choice{Value(Item),Empty}
            fn consume(value:retain Choice){}
            fn forward(value:retain Choice){consume(value);}
            fn main()i64{let n=1;{SETUP}return n;}"
            .replace("SETUP", setup);
        assert_trace(&source, 1, expected);
    }
}

#[test]
fn replacing_an_enum_finalizes_its_old_payload_before_changing_tags() {
    assert_trace(
        "struct Item{n:i64;new(n:i64){self.n=n;}fn clean(self){self.n+=4;mark(self.n);}}
        enum Choice{Value(Item),Empty}
        fn main()i64{let n=1;let value=Choice::Value(Item::new(n));value=Choice::Empty;mark(6);return n;}",
        1,
        &[5, 6],
    );
}

#[test]
fn zero_payload_success_uses_unit_without_materializing_payload_storage() {
    returns_parts(
        &[
            "enum Maybe{Value,#(?)Failure(i64)}",
            "fn get()Maybe{return Maybe::Value;}",
            "fn main()i64{let n=0;if let unit=get(){n=8;}return n;}",
        ],
        8,
    );
}

#[test]
fn annotated_enum_constraints_reuse_concrete_layouts_and_execution() {
    returns_parts(
        &[
            "#(type:I is i64|u8)enum Bound{Unbounded,Included(I),Excluded(I)}",
            "fn main()i64{let bound=Bound<i64>::Included(42);let n=0;match bound{Bound::Included(value)=>{n=value;},_=>{n=1;}}return n;}",
        ],
        42,
    );
    returns(
        "struct Item{value:i64;new(value:i64){self.value=value;}fn get(self: read)i64 #(return:self.value){return self.value;}}#(type:T is Item with {fn get(self: read)i64 #(return:self.value);})enum Box{Value(T),Empty}fn main()i64{let item=Item::new(17);let box=Box<Item>::Value(item);let n=0;match box{Box::Value(value)=>{n=value.get();},_=>{n=1;}}return n;}",
        17,
    );
}

#[test]
fn question_propagation_changes_success_type_without_copying_error_payloads() {
    returns_parts(
        &[
            "enum Maybe<T>{Some(T),#(?)None}",
            "fn none()Maybe<i64>{return Maybe::None;}",
            "fn forward()Maybe<()>{let value=none()?;return Maybe::Some(());}",
            "fn main()i64{if let value=forward(){return 1;}return 42;}",
        ],
        42,
    );
    returns_parts(
        &[
            "enum Outcome<T>{Ok(T),#(?)Err(i64,bool)}",
            "fn fail()Outcome<i64>{return Outcome::Err(40,true);}",
            "fn forward()Outcome<()>{let value=fail()?;return Outcome::Ok(());}",
            "fn main()i64{let result=forward();match result{Outcome::Err(code,flag)=>{if flag{return code+2;}},_=>{return 1;}}return 2;}",
        ],
        42,
    );
    assert_trace(
        "enum Outcome<T,E>{Ok(T),#(?)Err(E)}
        struct Problem{
            counter:i64;
            new(counter:i64){self.counter=counter;}
            fn clean(self){self.counter+=1;mark(self.counter);}
        }
        fn fail(counter:i64)Outcome<i64,Problem>{return Outcome::Err(Problem::new(counter));}
        fn forward(counter:i64)Outcome<(),Problem>{let value=fail(counter)?;return Outcome::Ok(());}
        fn main()i64{
            let result=forward(41);
            match result{Outcome::Err(error)=>{mark(error.counter);},_=>{return 1;}}
            return 42;
        }",
        42,
        &[41, 42],
    );
}

#[test]
fn explicit_error_mapping_calls_an_ordinary_method() {
    returns_parts(
        &[
            "enum Outcome<T,E>{Ok(T),#(?)Err(E)}",
            "enum InnerError{Missing}",
            "struct OuterError{code:i64;new(code:i64){self.code=code;}pub fn from(inner:InnerError)OuterError{return OuterError::new(42);}}",
            "fn read()Outcome<i64,InnerError>{return Outcome::Err(InnerError::Missing);}",
            "fn load()Outcome<i64,OuterError>{let result=read();match result{Outcome::Ok(value)=>{return Outcome::Ok(value);},Outcome::Err(error)=>{return Outcome::Err(OuterError::from(error));}}}",
            "fn main()i64{let result=load();match result{Outcome::Err(error)=>{let code=error.code;return code;},_=>{return 1;}}}",
        ],
        42,
    );
}

#[test]
fn explicit_error_mapping_preserves_nested_restitution_and_cleanup() {
    assert_trace(
        "enum Outcome<T,E>{Ok(T),#(?)Err(E)}
        struct InnerError{
            counter:i64;
            new(counter:i64){self.counter=counter;}
            fn clean(self){self.counter+=1;mark(self.counter);}
        }
        struct OuterError{
            inner:InnerError;
            new(inner:retain InnerError) #(return:inner){self.inner=inner;}
            pub fn from(inner:retain InnerError)OuterError #(return:inner){
                return OuterError::new(inner);
            }
        }
        fn load(counter:i64)OuterError{return OuterError::from(InnerError::new(counter));}
        fn main()i64{
            let error=load(40);
            {let inner:=error.inner;inner.counter+=1;}
            return error.inner.counter+1;
        }",
        42,
        &[42],
    );
}

#[test]
fn explicit_error_mapping_materializes_concrete_generic_method_bodies() {
    returns_parts(
        &[
            "enum Outcome<T,E>{Ok(T),#(?)Err(E)}",
            "enum InnerError{Missing}",
            "struct OuterError{code:i64;new(code:i64){self.code=code;}#(type:E is InnerError)pub fn from(inner:E)OuterError{return OuterError::new(42);}}",
            "fn read()Outcome<i64,InnerError>{return Outcome::Err(InnerError::Missing);}",
            "fn load()Outcome<i64,OuterError>{let result=read();match result{Outcome::Ok(value)=>{return Outcome::Ok(value);},Outcome::Err(error)=>{return Outcome::Err(OuterError::from<InnerError>(error));}}}",
            "fn main()i64{let result=load();match result{Outcome::Err(error)=>{let code=error.code;return code;},_=>{return 1;}}}",
        ],
        42,
    );
}

#[test]
fn explicit_error_mapping_is_not_executed_on_the_success_branch() {
    returns_parts(
        &[
            "enum Outcome<T,E>{Ok(T),#(?)Err(E)}",
            "enum InnerError{Missing}",
            "struct OuterError{code:i64;new(code:i64){self.code=code;}pub fn from(inner:InnerError)OuterError{let zero=0;let failure=1/zero;return OuterError::new(failure);}}",
            "fn read()Outcome<i64,InnerError>{return Outcome::Ok(42);}",
            "fn load()Outcome<i64,OuterError>{let result=read();match result{Outcome::Ok(value)=>{return Outcome::Ok(value);},Outcome::Err(error)=>{return Outcome::Err(OuterError::from(error));}}}",
            "fn main()i64{if let value=load(){return value;}return 1;}",
        ],
        42,
    );
}

#[test]
fn replacing_a_nested_tag_through_an_input_preserves_the_new_payload() {
    returns(
        concat!(
            "enum Choice{Value(i64),Empty}",
            "struct Cell{tag:Choice;new(){self.tag=Choice::Empty;}}",
            "fn change(cell:Cell){cell.tag=Choice::Value(42);}",
            "fn main()i64{let cell=Cell::new();change(cell);let n=0;match cell.tag{Choice::Value(x)=>{n=x;},Choice::Empty=>{n=1;}}return n;}",
        ),
        42,
    );
}
