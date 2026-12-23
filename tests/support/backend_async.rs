use super::*;

#[test]
fn generated_future_callbacks_resume_yields_and_take_the_original_result_binding() {
    let p = ready(
        "async fn value()i64{let n=1;yield;n+=2;yield;return n;}fn main(){let future=value();}",
    );
    let (index, f) = p
        .backend()
        .unwrap()
        .functions
        .iter()
        .enumerate()
        .find(|(_, f)| f.deferred.is_some())
        .unwrap();
    assert!(f.requirements.is_empty());
    let source = format!(
        r#"
#include <cassert>
#define CORBO_NO_MAIN
{cpp}
int main() noexcept {{
 using namespace corbo_generated;
 auto* stack=corbo_stack_open(1024*1024);deferred_runtime=corbo_runtime_open(CorboRuntimeConfig{{CORBO_RUNTIME_ABI_VERSION,1,1024*1024}});
 Ref frame,output;reserve(stack,frame,{frame_size}ULL,{frame_align}ULL,0);reserve(stack,output,{size}ULL,{align}ULL,0);
 create_deferred{index}(stack,frame,output,nullptr,nullptr,0,true);
 auto* control=deferred_control(stack,frame);assert(!control->started && control->pc==0);
 auto task=control->task;CorboTaskResult result{{}};corbo_task_block_on(task,&result);
 assert(result.stack==stack);assert(result.address.stack==output.address.stack && result.address.slot==output.address.slot);
 release(stack,frame);assert(load(stack,output,K{{64,1}})==3);
 corbo_runtime_close(deferred_runtime);deferred_runtime=nullptr;
 assert(load(stack,output,K{{64,1}})==3);release(stack,output);assert(corbo_stack_info(stack).live_slots==0);corbo_stack_close(stack);
}}
"#,
        cpp = p.backend().unwrap().emit_cpp(),
        frame_size = f.deferred.as_ref().unwrap().frame.size,
        frame_align = f.deferred.as_ref().unwrap().frame.align,
        size = f.return_layout.size,
        align = f.return_layout.align
    );
    for result in native_runs(&source, &["normal"]) {
        assert!(result.status.success(), "{result:?}");
    }
}

#[test]
fn generated_await_drives_a_child_and_keeps_each_result_in_saved_storage() {
    for code in [
        "async fn child(n:i64)i64{yield;return n+1;}async fn parent()i64{let result=child(6).await;return result;}fn main(){let future=parent();}",
        "async fn child(n:i64)i64{n+=3;yield;let result=n;return result;}async fn parent()i64{let n=2;return n+child(n).await;}fn main(){let future=parent();}",
        "async fn child(flag:bool)i64{let first=3;let second=7;yield;if flag{return first;}return second;}async fn parent()i64{return child(false).await;}fn main(){let future=parent();}",
        "async fn child(flag:bool)i64{let first=7;let second=3;yield;if flag{return first;}return second;}async fn parent()i64{return child(true).await;}fn main(){let future=parent();}",
        "async fn child(flag:bool)i64{let first=3;let second=7;yield;if flag{return first;}return second;}fn factory()child{return child(false);}async fn parent()i64{return factory().await;}fn main(){let future=parent();}",
    ] {
        let p = ready(code);
        let declaration = p
            .symbols()
            .symbol(p.symbols().lookup(p.root_scope(), "parent").unwrap())
            .unwrap()
            .declaration;
        let (index, f) = p
            .backend()
            .unwrap()
            .functions
            .iter()
            .enumerate()
            .find(|(_, f)| f.key.declaration == declaration)
            .unwrap();
        let plan = p.memory().unwrap().body(&f.key).unwrap();
        let mut allocation = String::new();
        let mut release = String::new();
        for (i, id) in f.requirements.iter().enumerate() {
            let r = &plan.reservations[*id];
            allocation.push_str(&format!(
                "reserve(stack,supplied[{i}],{}ULL,{}ULL,{}ULL);",
                r.size.fixed().unwrap(),
                r.alignment,
                r.forbidden_tail
            ));
            release = format!("release(stack,supplied[{i}]);{release}");
        }
        let source = format!(
            r#"
#include <cassert>
#define CORBO_NO_MAIN
{cpp}
int main() noexcept {{
 using namespace corbo_generated;
 auto* stack=corbo_stack_open(1024*1024);deferred_runtime=corbo_runtime_open(CorboRuntimeConfig{{CORBO_RUNTIME_ABI_VERSION,1,1024*1024}});
 Ref frame,output,supplied[{requirements}]{{}};reserve(stack,frame,{frame_size}ULL,{frame_align}ULL,0);reserve(stack,output,{size}ULL,{align}ULL,0);{allocation}
 create_deferred{index}(stack,frame,output,supplied,nullptr,0,true);
 auto task=deferred_control(stack,frame)->task;CorboTaskResult result{{}};corbo_task_block_on(task,&result);
 Ref selected{{result.address,0,false,true,static_cast<unsigned char*>(corbo_address_pointer(result.stack,result.address,0,8,8))}};selected.home=result.stack;
 assert(load(stack,selected,K{{64,1}})==7);release(stack,frame);assert(load(stack,selected,K{{64,1}})==7);
 corbo_runtime_close(deferred_runtime);deferred_runtime=nullptr;{release}release(stack,output);assert(corbo_stack_info(stack).live_slots==0);corbo_stack_close(stack);
}}
"#,
            cpp = p.backend().unwrap().emit_cpp(),
            requirements = f.requirements.len().max(1),
            frame_size = f.deferred.as_ref().unwrap().frame.size,
            frame_align = f.deferred.as_ref().unwrap().frame.align,
            size = f.return_layout.size,
            align = f.return_layout.align
        );
        for result in native_runs(&source, &["normal"]) {
            assert!(result.status.success(), "{code}: {result:?}");
        }
    }
}

#[test]
fn unstarted_future_finalizes_retained_capture_once_after_field_restitution() {
    assert_trace(
        "struct Data{
            counter:i64;
            new(counter:i64){self.counter=counter;}
            fn clean(self){self.counter+=1;mark(self.counter);}
        }
        async fn work(value:retain Data){mark(99);yield;}
        fn main()i64{
            let n=0;
            {let data=Data::new(n);{let temp:=data.counter;temp+=1;}let future=work(data);}
            mark(3);
            return n;
        }",
        0,
        &[2, 3],
    );
}

#[test]
fn suspended_parent_cancels_child_and_cleans_retained_non_send_capture_once() {
    let p = traced_program(
        "struct Data:!send{counter:i64;new(counter:i64){self.counter=counter;}fn clean(self){self.counter+=1;mark(self.counter);}}async fn child(value:retain Data){yield;}async fn parent(value:retain Data){child(value).await;}fn main(){let n=0;let value=Data::new(n);let future=parent(value);}",
    );
    let info = p.backend().unwrap();
    let memory = p.memory().unwrap();
    let declaration = p
        .symbols()
        .symbol(p.symbols().lookup(p.root_scope(), "parent").unwrap())
        .unwrap()
        .declaration;
    let (parent, f) = info
        .functions
        .iter()
        .enumerate()
        .find(|(_, f)| f.key.declaration == declaration)
        .unwrap();
    assert!(!f.deferred.as_ref().unwrap().is_send);
    let data = p
        .type_of_symbol(p.symbols().lookup(p.root_scope(), "Data").unwrap())
        .unwrap();
    let data_layout = memory.layouts.get(data).unwrap();
    let (constructor, ctor) = info
        .functions
        .iter()
        .enumerate()
        .find(|(_, f)| {
            p.node(f.key.declaration)
                .unwrap()
                .as_any()
                .is::<ast::ConstructorDefinition>()
        })
        .unwrap();
    assert!(ctor.requirements.is_empty() && ctor.ownership_inputs.is_empty());
    let plan = memory.body(&f.key).unwrap();
    let mut allocation = String::new();
    let mut release = String::new();
    for (i, id) in f.requirements.iter().enumerate() {
        let r = &plan.reservations[*id];
        allocation.push_str(&format!(
            "reserve(stack,supplied[{i}],{}ULL,{}ULL,{}ULL);",
            r.size.fixed().unwrap(),
            r.alignment,
            r.forbidden_tail
        ));
        release = format!("release(stack,supplied[{i}]);{release}");
    }
    let cell = &f.deferred.as_ref().unwrap().captures[0];
    let source = format!(
        r#"
#include <cassert>
#include <new>
#include <cstring>
#define CORBO_NO_MAIN
{cpp}
struct Root{{CorboTask child;bool cancel;}};
static CorboPoll root_poll(void* raw,CorboContext* ctx){{
 auto* r=static_cast<Root*>(corbo_address_access(ctx->frame_stack,ctx->frame,0,sizeof(Root),alignof(Root)));assert(r==raw);
 auto status=corbo_task_poll_child(r->child,ctx);
 if(status!=CORBO_READY){{if(!r->cancel)return CORBO_PENDING;corbo_task_drop(r->child);}}
 else{{CorboTaskResult ignored{{}};assert(corbo_task_take(r->child,&ignored));}}
 r->child={{}};return CORBO_READY;
}}
static void root_take(void*,CorboContext*,CorboTaskResult*){{}}
static void root_drop(void* raw,CorboContext*,CorboDropReason){{static_cast<Root*>(raw)->~Root();}}
int main(int argc,char**argv) noexcept {{
 using namespace corbo_generated;(void)argc;
 auto* stack=corbo_stack_open(1024*1024);deferred_runtime=corbo_runtime_open(CorboRuntimeConfig{{CORBO_RUNTIME_ABI_VERSION,1,1024*1024}});
 Ref count,data,frame,supplied[{requirements}]{{}};reserve(stack,count,8,8,0);store(stack,count,K{{64,1}},0);reserve(stack,data,{data_size},8,0);(void)f{constructor}(stack,data,count,argument_payload(count),0);
 reserve(stack,frame,{frame_size}ULL,{frame_align}ULL,0);{allocation}
 bind_cell(stack,frame,Cell{{{link},{inline},{data_size},8}},data);const bool ownership[]={{ {ownership} }};
 create_deferred{parent}(stack,frame,Ref{{}},supplied,ownership,0,false);
 auto task=deferred_control(stack,frame)->task;
 auto root_address=corbo_stack_reserve(stack,sizeof(Root),alignof(Root),0);::new(corbo_address_access(stack,root_address,0,sizeof(Root),alignof(Root)))Root{{task,!std::strcmp(argv[1],"cancel")}};
 auto root=corbo_task_create(deferred_runtime,stack,root_address,CorboTaskCallbacks{{root_poll,root_take,root_drop}},CorboTaskOptions{{0,1}});CorboTaskResult result{{}};corbo_task_block_on(root,&result);
 assert(load(stack,count,K{{64,1}})==0);release(stack,frame);{release}release(stack,data);release(stack,count);corbo_runtime_close(deferred_runtime);deferred_runtime=nullptr;assert(corbo_stack_info(stack).live_slots==0);corbo_stack_close(stack);
}}
"#,
        cpp = info.emit_cpp(),
        ownership = vec!["true"; f.ownership_inputs.len()].join(","),
        requirements = f.requirements.len().max(1),
        data_size = data_layout.layout.size,
        frame_size = f.deferred.as_ref().unwrap().frame.size,
        frame_align = f.deferred.as_ref().unwrap().frame.align,
        link = cell.link_offset,
        inline = cell.inline_offset.unwrap()
    );
    for result in native_runs(&source, &["normal", "cancel"]) {
        assert!(result.status.success(), "{result:?}");
        assert_eq!(result.stdout, [1]);
    }
}

#[test]
fn loop_visits_create_and_drop_distinct_lazy_future_instances() {
    let result = run(
        "async fn value()i64{yield;return 7;}fn main(){let i=0;while i<3{let future=value();i+=1;}}",
    );
    assert!(result.status.success(), "{result:?}");
}

#[test]
fn async_constant_results_preserve_owned_scalars_and_read_text_after_workspace_cleanup() {
    // The entire constant model remains provisional and to be challenged.
    for (code, text) in [
        (
            "const N:i64=9;async fn value()i64{return N;}fn main(){let future=value();}",
            false,
        ),
        (
            "const TEXT:str=\"hello\";async fn value()str{return TEXT;}fn main(){let future=value();}",
            true,
        ),
    ] {
        let p = ready(code);
        let info = p.backend().unwrap();
        let (index, f) = info
            .functions
            .iter()
            .enumerate()
            .find(|(_, f)| f.deferred.is_some())
            .unwrap();
        assert!(f.requirements.is_empty());
        let check = if text {
            "assert(result.stack && !result.is_constant);Ref value{result.address,0,false,true,static_cast<unsigned char*>(corbo_address_pointer(result.stack,result.address,0,16,8))};value.home=result.stack;assert(string_equal(stack,value,reinterpret_cast<const unsigned char*>(\"hello\"),5));"
        } else {
            "assert(result.stack==stack && !result.is_constant && result.definitive);assert(result.address.slot==output.address.slot);assert(load(stack,output,K{64,1})==9);"
        };
        let source = format!(
            r#"
#include <cassert>
#define CORBO_NO_MAIN
{cpp}
int main() noexcept {{using namespace corbo_generated;auto* stack=corbo_stack_open(1024*1024);deferred_runtime=corbo_runtime_open(CorboRuntimeConfig{{CORBO_RUNTIME_ABI_VERSION,1,1024*1024}});Ref frame,output;reserve(stack,frame,{frame_size}ULL,{frame_align}ULL,0);reserve(stack,output,{size}ULL,{align}ULL,0);create_deferred{index}(stack,frame,output,nullptr,nullptr,0,true);CorboTaskResult result{{}};corbo_task_block_on(deferred_control(stack,frame)->task,&result);release(stack,frame);corbo_runtime_close(deferred_runtime);deferred_runtime=nullptr;{check}release(stack,output);assert(corbo_stack_info(stack).live_slots==0);corbo_stack_close(stack);}}
"#,
            cpp = info.emit_cpp(),
            frame_size = f.deferred.as_ref().unwrap().frame.size,
            frame_align = f.deferred.as_ref().unwrap().frame.align,
            size = f.return_layout.size,
            align = f.return_layout.align
        );
        for result in native_runs(&source, &["normal"]) {
            assert!(result.status.success(), "{code}: {result:?}");
        }
    }
}

#[test]
fn generic_async_methods_reuse_captured_receiver_and_concrete_signatures() {
    let p = ready(
        "struct Data{value:i64;new(){self.value=4;}#(type:T is i64)async fn inc(self,delta:T)i64{self.value+=delta;yield;let result=self.value;return result;}}fn main(){let data=Data::new();let future=data.inc(2);}",
    );
    let info = p.backend().unwrap();
    let (index, f) = info
        .functions
        .iter()
        .enumerate()
        .find(|(_, f)| f.deferred.is_some())
        .unwrap();
    let deferred = f.deferred.as_ref().unwrap();
    assert!(!f.key.arguments.is_empty());
    assert!(f.requirements.is_empty());
    assert_eq!(deferred.captures.len(), 2);
    let (constructor, _) = info
        .functions
        .iter()
        .enumerate()
        .find(|(_, f)| {
            p.node(f.key.declaration)
                .unwrap()
                .as_any()
                .is::<ast::ConstructorDefinition>()
        })
        .unwrap();
    let cell = &deferred.captures[0];
    let delta = &deferred.captures[1];
    let data = p.memory().unwrap().layouts.get(cell.ty).unwrap();
    let value = data.fields.values().next().unwrap();
    let source = format!(
        r#"
#include <cassert>
#define CORBO_NO_MAIN
{cpp}
int main() noexcept {{using namespace corbo_generated;auto* stack=corbo_stack_open(1024*1024);deferred_runtime=corbo_runtime_open(CorboRuntimeConfig{{CORBO_RUNTIME_ABI_VERSION,1,1024*1024}});
Ref frame,output,data,delta;reserve(stack,data,{data_size},8,0);(void)f{constructor}(stack,data,0);reserve(stack,delta,8,8,0);store(stack,delta,K{{64,1}},2);reserve(stack,frame,{frame_size}ULL,{frame_align}ULL,0);reserve(stack,output,{size}ULL,{align}ULL,0);auto receiver=data;receiver.definitive=false;auto argument=delta;argument.definitive=false;
bind_cell(stack,frame,Cell{{{link},{inline},{data_size},8}},receiver);bind_cell(stack,frame,Cell{{{delta_link},{delta_inline},8,8}},argument);const bool ownership[]={{false}};
create_deferred{index}(stack,frame,output,nullptr,ownership,0,true);CorboTaskResult result{{}};corbo_task_block_on(deferred_control(stack,frame)->task,&result);assert(result.definitive);assert(load(stack,output,K{{64,1}})==6);assert(load(stack,component(stack,data,Cell{{{value_link},{value_inline},8,8}}),K{{64,1}})==6);
release(stack,frame);release(stack,output);release(stack,delta);release(stack,data);corbo_runtime_close(deferred_runtime);deferred_runtime=nullptr;assert(corbo_stack_info(stack).live_slots==0);corbo_stack_close(stack);}}
"#,
        cpp = info.emit_cpp(),
        frame_size = deferred.frame.size,
        frame_align = deferred.frame.align,
        size = f.return_layout.size,
        align = f.return_layout.align,
        data_size = data.layout.size,
        link = cell.link_offset,
        inline = cell.inline_offset.unwrap(),
        delta_link = delta.link_offset,
        delta_inline = delta.inline_offset.unwrap(),
        value_link = value.link_offset,
        value_inline = value.inline_offset.unwrap()
    );
    for result in native_runs(&source, &["normal"]) {
        assert!(result.status.success(), "{result:?}");
    }
}

#[test]
fn async_return_choices_use_separate_caller_reserved_slots_outside_the_state() {
    let p = ready(
        "async fn choose(flag:bool)i64{let first=11;let second=29;yield;if flag{return first;}return second;}fn main(){let future=choose(true);}",
    );
    let info = p.backend().unwrap();
    let (index, f) = info
        .functions
        .iter()
        .enumerate()
        .find(|(_, f)| f.deferred.is_some())
        .unwrap();
    let deferred = f.deferred.as_ref().unwrap();
    assert_eq!(f.requirements.len(), 1);
    let r = &f.requirement_resources[0];
    let backend::CallbackSize::Fixed(extra_size) = r.size else {
        panic!("concrete scalar slot")
    };
    let cell = &deferred.captures[0];
    let source = format!(
        r#"
#include <cassert>
#define CORBO_NO_MAIN
{cpp}
int main() noexcept {{using namespace corbo_generated;
 auto* stack=corbo_stack_open(1024*1024);deferred_runtime=corbo_runtime_open(CorboRuntimeConfig{{CORBO_RUNTIME_ABI_VERSION,1,1024*1024}});
 for(unsigned flag=0;flag!=2;++flag){{
 Ref frame,output,argument,supplied[1]{{}};reserve(stack,argument,1,1,0);store(stack,argument,K{{8,3}},flag);argument.definitive=false;
 reserve(stack,frame,{frame_size}ULL,{frame_align}ULL,0);reserve(stack,output,{size}ULL,{align}ULL,0);reserve(stack,supplied[0],{extra_size}ULL,{extra_align}ULL,0);
 bind_cell(stack,frame,Cell{{{link},{inline},1,1}},argument);create_deferred{index}(stack,frame,output,supplied,nullptr,0,true);
 CorboTaskResult result{{}};corbo_task_block_on(deferred_control(stack,frame)->task,&result);
 assert(result.stack==stack && !result.is_constant);assert(result.address.slot==output.address.slot || result.address.slot==supplied[0].address.slot);
 assert(result.address.slot!=frame.address.slot);Ref selected{{result.address,0,false,true,static_cast<unsigned char*>(corbo_address_pointer(result.stack,result.address,0,8,8))}};selected.home=result.stack;
 release(stack,frame);assert(load(stack,selected,K{{64,1}})==(flag ? 11U : 29U));
 release(stack,supplied[0]);release(stack,output);release(stack,argument);
 }}
 corbo_runtime_close(deferred_runtime);deferred_runtime=nullptr;assert(corbo_stack_info(stack).live_slots==0);corbo_stack_close(stack);
}}
"#,
        cpp = info.emit_cpp(),
        frame_size = deferred.frame.size,
        frame_align = deferred.frame.align,
        size = f.return_layout.size,
        align = f.return_layout.align,
        extra_align = r.alignment,
        link = cell.link_offset,
        inline = cell.inline_offset.unwrap()
    );
    for result in native_runs(&source, &["normal"]) {
        assert!(result.status.success(), "{result:?}");
    }
}

#[test]
fn async_callable_adapter_initializes_arguments_and_keeps_saved_sendness() {
    let p = ready("async fn value(n:i64)i64{return n+1;}fn main(){let f=value;let future=f(7);}");
    let info = p.backend().unwrap();
    let (index, f) = info
        .functions
        .iter()
        .enumerate()
        .find(|(_, f)| f.deferred.is_some())
        .unwrap();
    let deferred = f.deferred.as_ref().unwrap();
    assert!(deferred.is_send);
    assert!(f.requirements.is_empty());
    assert!(f.ownership_inputs.is_empty());
    let source = format!(
        r#"
#include <cassert>
#define CORBO_NO_MAIN
{cpp}
int main() noexcept {{using namespace corbo_generated;auto* stack=corbo_stack_open(1024*1024);deferred_runtime=corbo_runtime_open(CorboRuntimeConfig{{CORBO_RUNTIME_ABI_VERSION,1,1024*1024}});
Ref frame,output,args[1]{{}};reserve(stack,frame,{frame_size}ULL,{frame_align}ULL,0);reserve(stack,output,8,8,0);reserve(stack,args[0],8,8,0);store(stack,args[0],K{{64,1}},7);args[0].definitive=false;
bind_cell(stack,frame,Cell{{8,UINT64_MAX,8,8}},output);auto future=invoke{index}(stack,frame,Ref{{}},args,nullptr,nullptr,0);auto* control=deferred_control(stack,future);assert(!control->started);
CorboTaskResult result{{}};corbo_task_block_on(control->task,&result);assert(result.address.slot==output.address.slot);assert(load(stack,output,K{{64,1}})==8);release(stack,frame);release(stack,output);release(stack,args[0]);corbo_runtime_close(deferred_runtime);deferred_runtime=nullptr;assert(corbo_stack_info(stack).live_slots==0);corbo_stack_close(stack);
}}
"#,
        cpp = info.emit_cpp(),
        frame_size = deferred.frame.size,
        frame_align = deferred.frame.align
    );
    for result in native_runs(&source, &["normal"]) {
        assert!(result.status.success(), "{result:?}");
    }
}

// The source defines both construction and nested invocation. The native driver
// supplies only the std executor boundary, driving the emitted outer callbacks.
fn drive_source_body(code: &str, body: &str, check: &str) {
    let p = ready(code);
    let declaration = p
        .symbols()
        .symbol(p.symbols().lookup(p.root_scope(), body).unwrap())
        .unwrap()
        .declaration;
    let info = p.backend().unwrap();
    let (index, f) = info
        .functions
        .iter()
        .enumerate()
        .find(|(_, f)| f.key.declaration == declaration)
        .unwrap();
    assert!(f.deferred.as_ref().unwrap().captures.is_empty());
    let mut allocation = String::new();
    let mut release = String::new();
    for r in &f.requirement_resources {
        let backend::CallbackSize::Fixed(size) = r.size else {
            panic!("fixed test resources")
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
Ref frame,output,supplied[{count}]{{}};reserve(stack,frame,{frame_size}ULL,{frame_align}ULL,0);reserve(stack,output,{size}ULL,{align}ULL,0);{allocation}
create_deferred{index}(stack,frame,output,supplied,nullptr,0,true);CorboTaskResult result{{}};corbo_task_block_on(deferred_control(stack,frame)->task,&result);
release(stack,frame);corbo_runtime_close(deferred_runtime);deferred_runtime=nullptr;{check}{release}release(stack,output);assert(corbo_stack_info(stack).live_slots==0);corbo_stack_close(stack);}}
"#,
        cpp = info.emit_cpp(),
        count = f.requirements.len().max(1),
        frame_size = f.deferred.as_ref().unwrap().frame.size,
        frame_align = f.deferred.as_ref().unwrap().frame.align,
        size = f.return_layout.size,
        align = f.return_layout.align
    );
    for result in native_runs(&source, &["normal"]) {
        assert!(result.status.success(), "{code}: {result:?}");
    }
    let dropped = run_program(p, false);
    assert!(dropped.status.success(), "unstarted: {code}: {dropped:?}");
}

#[test]
fn async_captured_input_requirements_are_reserved_before_creation_and_survive_await() {
    let code = "struct Leaf{n:i64;new(){self.n=9;}}struct Data{leaf:Leaf;new(){self.leaf=Leaf::new();}async fn replace(self){self.leaf=Leaf::new();yield;self.leaf.n+=1;}}async fn parent()i64{let data=Data::new();data.replace().await;yield;let result=data.leaf.n;return result;}fn main(){let future=parent();}";
    drive_source_body(code, "parent", "assert(load(stack,output,K{64,1})==10);");
}

#[test]
fn async_scalar_constant_capture_returns_owned_storage_after_all_frames_end() {
    // The entire constant model remains provisional and to be challenged.
    let code = "const N:i64=7;async fn child(n:read i64)i64 #(return: n) {yield;return n;}async fn parent()i64{return child(N).await;}fn main(){let future=parent();}";
    drive_source_body(
        code,
        "parent",
        "assert(result.stack==stack && !result.is_constant && result.definitive);Ref value{result.address,0,false,true,static_cast<unsigned char*>(corbo_address_pointer(result.stack,result.address,0,8,8))};value.home=result.stack;assert(load(stack,value,K{64,1})==7);",
    );
}

#[test]
fn async_constant_captures_preserve_typed_bits_and_program_lifetime_text() {
    for (code, check) in [
        (
            "const N:u8=255;async fn child(n:read u8)u8 #(return: n) {yield;return n;}async fn parent()u8{return child(N).await;}fn main(){let future=parent();}",
            "assert(result.stack==stack && !result.is_constant && result.definitive);Ref value{result.address,0,false,true,static_cast<unsigned char*>(corbo_address_pointer(result.stack,result.address,0,1,1))};value.home=result.stack;assert(load(stack,value,K{8,0})==255);",
        ),
        (
            "const N:bool=true;async fn child(n:read bool)bool #(return: n) {yield;return n;}async fn parent()bool{return child(N).await;}fn main(){let future=parent();}",
            "assert(result.stack==stack && !result.is_constant && result.definitive);Ref value{result.address,0,false,true,static_cast<unsigned char*>(corbo_address_pointer(result.stack,result.address,0,1,1))};value.home=result.stack;assert(load(stack,value,K{8,3})==1);",
        ),
        (
            "const N:f64=1.5;async fn child(n:read f64)f64 #(return: n) {yield;return n;}async fn parent()f64{return child(N).await;}fn main(){let future=parent();}",
            "assert(result.stack==stack && !result.is_constant && result.definitive);Ref value{result.address,0,false,true,static_cast<unsigned char*>(corbo_address_pointer(result.stack,result.address,0,8,8))};value.home=result.stack;assert(decode<double>(load(stack,value,K{64,2}))==1.5);",
        ),
        (
            "const N:str=\"hello\";async fn child(n:read str)str #(return: n) {yield;return n;}async fn parent()str{return child(N).await;}fn main(){let future=parent();}",
            "assert(result.stack && !result.is_constant && !result.definitive);Ref value{result.address,0,false,true,static_cast<unsigned char*>(corbo_address_pointer(result.stack,result.address,0,16,8))};value.home=result.stack;assert(string_equal(stack,value,reinterpret_cast<const unsigned char*>(\"hello\"),5));",
        ),
    ] {
        drive_source_body(code, "parent", check);
    }
}

#[test]
fn async_input_replacement_keeps_its_bounded_storage_after_completion_and_cancellation() {
    let p = ready(
        "struct Leaf{n:i64;new(n:i64){self.n=n;}}struct Data{leaf:Leaf;new(){self.leaf=Leaf::new(1);}async fn replace(self){self.leaf=Leaf::new(9);yield;}}fn main()i64{let data=Data::new();{let future=data.replace();}let n=data.leaf.n;return n;}",
    );
    let info = p.backend().unwrap();
    let (index, f) = info
        .functions
        .iter()
        .enumerate()
        .find(|(_, f)| f.deferred.is_some())
        .unwrap();
    let deferred = f.deferred.as_ref().unwrap();
    let capture = &deferred.captures[0];
    assert!(!f.requirements.is_empty());
    let data = p.memory().unwrap().layouts.get(capture.ty).unwrap();
    let leaf = data.fields.values().next().unwrap();
    let leaf_layout = p.memory().unwrap().layouts.get(leaf.ty).unwrap();
    let number = leaf_layout.fields.values().next().unwrap();
    let constructor = info
        .functions
        .iter()
        .position(|f| {
            p.node(f.key.declaration)
                .unwrap()
                .as_any()
                .is::<ast::ConstructorDefinition>()
                && p.ownership()
                    .unwrap()
                    .effects()
                    .get(&f.key)
                    .unwrap()
                    .return_type
                    == capture.ty
        })
        .unwrap();
    let mut allocation = String::new();
    let mut release = String::new();
    for r in &f.requirement_resources {
        let backend::CallbackSize::Fixed(size) = r.size else {
            panic!("fixed replacement resources")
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
struct Root{{CorboTask child;}};
static CorboPoll root_poll(void* raw,CorboContext* ctx){{auto* root=static_cast<Root*>(corbo_address_access(ctx->frame_stack,ctx->frame,0,sizeof(Root),alignof(Root)));assert(root==raw);assert(corbo_task_poll_child(root->child,ctx)==CORBO_PENDING);corbo_task_drop(root->child);root->child={{}};return CORBO_READY;}}
static void root_take(void*,CorboContext*,CorboTaskResult*){{}}
static void root_drop(void* raw,CorboContext*,CorboDropReason){{static_cast<Root*>(raw)->~Root();}}
int main(int argc,char** argv) noexcept {{using namespace corbo_generated;bool lazy=argc>1 && std::strcmp(argv[1],"lazy")==0;bool cancel=argc>1 && std::strcmp(argv[1],"cancel")==0;auto* stack=corbo_stack_open(1024*1024);deferred_runtime=corbo_runtime_open(CorboRuntimeConfig{{CORBO_RUNTIME_ABI_VERSION,1,1024*1024}});
Ref frame,data,supplied[{count}]{{}};reserve(stack,data,{data_size},8,0);(void)f{constructor}(stack,data,0);{allocation}reserve(stack,frame,{frame_size}ULL,{frame_align}ULL,0);
auto receiver=data;receiver.definitive=false;bind_cell(stack,frame,Cell{{{capture_link},{capture_inline},{data_size},8}},receiver);const bool ownership[]={{false,true,true}};create_deferred{index}(stack,frame,Ref{{}},supplied,ownership,0,true);auto* control=deferred_control(stack,frame);
if(lazy)drop_deferred(stack,frame);else if(cancel){{auto root_address=corbo_stack_reserve(stack,sizeof(Root),alignof(Root),0);::new(corbo_address_access(stack,root_address,0,sizeof(Root),alignof(Root)))Root{{control->task}};auto root=corbo_task_create(deferred_runtime,stack,root_address,CorboTaskCallbacks{{root_poll,root_take,root_drop}},CorboTaskOptions{{0,1}});CorboTaskResult result{{}};corbo_task_block_on(root,&result);}}else{{CorboTaskResult result{{}};corbo_task_block_on(control->task,&result);}}
release(stack,frame);corbo_runtime_close(deferred_runtime);deferred_runtime=nullptr;
auto selected=component(stack,data,Cell{{{leaf_link},{leaf_inline},{leaf_size},8}});assert(load(stack,component(stack,selected,Cell{{{number_link},{number_inline},8,8}}),K{{64,1}})==(lazy?1U:9U));
finalize_{ty}(stack,data,0);{release}release(stack,data);assert(corbo_stack_info(stack).live_slots==0);corbo_stack_close(stack);}}
"#,
        cpp = info.emit_cpp(),
        count = f.requirements.len().max(1),
        data_size = data.layout.size,
        frame_size = deferred.frame.size,
        frame_align = deferred.frame.align,
        capture_link = capture.link_offset,
        capture_inline = capture.inline_offset.unwrap(),
        leaf_link = leaf.link_offset,
        leaf_inline = leaf.inline_offset.unwrap(),
        leaf_size = leaf_layout.layout.size,
        number_link = number.link_offset,
        number_inline = number.inline_offset.unwrap(),
        ty = capture.ty.index()
    );
    for output in native_runs(&source, &["normal", "cancel", "lazy"]) {
        assert!(output.status.success(), "{output:?}");
    }
    let output = run_program(p, false);
    assert_eq!(output.status.code(), Some(1), "{output:?}");
}

#[test]
fn async_selected_receiver_preserves_its_saved_input_and_replacement_binding() {
    let prefix = "struct Leaf{n:i64;new(n:i64){self.n=n;}}struct Part{leaf:Leaf;new(){self.leaf=Leaf::new(1);}async fn replace(self){self.leaf=Leaf::new(9);yield;}}struct Data{a:Part;b:Part;new(){self.a=Part::new();self.b=Part::new();}fn index(self,i:usize)Part #(return:self.a|self.b){if i==0{return self.a;}return self.b;}}";
    for (index, expected) in [(0, 91), (1, 19)] {
        let code = format!(
            "{prefix}async fn parent()i64{{let data=Data::new();{{let selected=data[{index}];selected.replace().await;}}return data.a.leaf.n*10+data.b.leaf.n;}}fn main(){{let future=parent();}}"
        );
        drive_source_body(
            &code,
            "parent",
            &format!("assert(load(stack,output,K{{64,1}})=={expected});"),
        );
    }
}

#[test]
fn unstarted_future_enum_capture_finalization_uses_the_future_root_guards() {
    for variant in ["First", "Second"] {
        let source = "struct Item{
            counter:i64;
            new(counter:i64){self.counter=counter;}
            fn clean(self){self.counter+=1;mark(self.counter);}
        }
        enum Choice{First(Item),Second(Item)}
        async fn work(value:retain Choice){yield;}
        fn main()i64{let counter=0;{let future=work(Choice::VARIANT(Item::new(counter)));}return counter;}"
            .replace("VARIANT", variant);
        assert_trace(&source, 0, &[1]);
    }
}
