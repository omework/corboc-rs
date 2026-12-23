use super::*;

#[test]
fn integer_ranges_execute_both_endpoint_forms_and_empty_intervals() {
    for (range, expected) in [
        ("0..4", 6),
        ("0..=4", 10),
        ("3..3", 0),
        ("3..=3", 3),
        ("5..3", 0),
        ("5..=3", 0),
    ] {
        let output = run(&format!(
            "fn main()i64{{let n=0;for i in {range}{{n+=i;}}return n;}}"
        ));
        assert_eq!(output.status.code(), Some(expected), "{range}: {output:?}");
    }
}

#[test]
fn range_continue_break_and_mutated_binding_keep_the_independent_cursor() {
    for (body, expected) in [
        ("if i==2{continue;}n+=i;", 8),
        ("if i==3{break;}n+=i;", 3),
        ("n+=i;i=99;", 10),
    ] {
        let output = run(&format!(
            "fn main()i64{{let n=0;for i in 0..5{{{body}}}return n;}}"
        ));
        assert_eq!(output.status.code(), Some(expected), "{body}: {output:?}");
    }
}

#[test]
fn inclusive_integer_maximum_is_visited_without_incrementing_past_it() {
    let output = run(
        "fn main()i64{let first:u8=254;let last:u8=255;let n=0;for i in first..=last{n+=1;}return n;}",
    );
    assert_eq!(output.status.code(), Some(2), "{output:?}");
}

#[test]
fn range_bounds_are_evaluated_once_in_source_order_and_copied_before_body_changes() {
    for (source, expected) in [
        (
            "fn mark(n:i64)i64{n+=1;let value=n;return value;}fn main()i64{let n=0;let sum=0;for i in mark(n)..mark(n){sum+=i;}return n*10+sum;}",
            21,
        ),
        (
            "fn main()i64{let last=4;let n=0;for i in 0..last{n+=i;last=0;}return n;}",
            6,
        ),
        (
            "fn main()i64{let n=0;for i in 0..3{for j in 0..2{n+=1;}}return n;}",
            6,
        ),
        (
            "fn main()i64{for i in 0..4{if i==2{return i;}}return 9;}",
            2,
        ),
    ] {
        let output = run(source);
        assert_eq!(output.status.code(), Some(expected), "{source}: {output:?}");
    }
}

#[test]
fn range_scopes_finalize_each_constructed_item_on_continue_and_break() {
    assert_trace(
        "struct Mark{n:i64;new(n:i64){self.n=n;}fn clean(self){mark(self.n);}}
        fn main()i64{
            for i in 0..5{let item=Mark::new(i);if i==1{continue;}if i==3{break;}}
            mark(9);
            return 4;
        }",
        4,
        &[0, 1, 2, 3, 9],
    );
}

#[test]
fn integer_ranges_preserve_signed_and_full_width_boundaries() {
    for (ty, first, last, count) in [
        ("i8", "-2", "2", 5),
        ("i8", "127", "127", 1),
        ("u64", "18446744073709551614", "18446744073709551615", 2),
        ("i64", "9223372036854775806", "9223372036854775807", 2),
    ] {
        let source = format!(
            "fn main()i64{{let first:{ty}={first};let last:{ty}={last};let n=0;for i in first..=last{{n+=1;}}return n;}}"
        );
        let output = run(&source);
        assert_eq!(output.status.code(), Some(count), "{source}: {output:?}");
    }
}

#[test]
fn async_range_cursor_bound_and_current_binding_survive_each_suspension() {
    let p = ready(
        "async fn work()i64{let n=0;for i in 0..4{yield;n+=i;}return n;}fn main(){let future=work();}",
    );
    let info = p.backend().unwrap();
    let (index, function) = info
        .functions
        .iter()
        .enumerate()
        .find(|(_, f)| f.deferred.is_some())
        .unwrap();
    let deferred = function.deferred.as_ref().unwrap();
    let mut allocation = String::new();
    let mut release = String::new();
    for r in &function.requirement_resources {
        let backend::CallbackSize::Fixed(size) = r.size else {
            panic!("fixed range state")
        };
        allocation += &format!(
            "reserve(stack,supplied[{}],{size}ULL,{}ULL,{}ULL);",
            r.id, r.alignment, r.tail
        );
        release = format!("release(stack,supplied[{}]);{release}", r.id);
    }
    let source = format!(
        r#"
#include <cassert>
#define CORBO_NO_MAIN
{cpp}
int main() noexcept {{using namespace corbo_generated;auto* stack=corbo_stack_open(1024*1024);deferred_runtime=corbo_runtime_open(CorboRuntimeConfig{{CORBO_RUNTIME_ABI_VERSION,1,1024*1024}});
Ref frame,output,supplied[{count}]{{}};reserve(stack,frame,{frame_size}ULL,{frame_align}ULL,0);reserve(stack,output,8,8,0);{allocation}
create_deferred{index}(stack,frame,output,supplied,nullptr,0,true);CorboTaskResult result{{}};corbo_task_block_on(deferred_control(stack,frame)->task,&result);
Ref selected{{result.address,0,false,true,static_cast<unsigned char*>(corbo_address_pointer(result.stack,result.address,0,8,8))}};selected.home=result.stack;
release(stack,frame);assert(load(stack,selected,K{{64,1}})==6);{release}release(stack,output);corbo_runtime_close(deferred_runtime);deferred_runtime=nullptr;assert(corbo_stack_info(stack).live_slots==0);corbo_stack_close(stack);
}}
"#,
        cpp = info.emit_cpp(),
        count = function.requirements.len().max(1),
        frame_size = deferred.frame.size,
        frame_align = deferred.frame.align
    );
    for result in native_runs(&source, &["normal"]) {
        assert!(result.status.success(), "{result:?}");
    }
}
