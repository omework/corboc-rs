use super::*;

#[test]
fn sequence_cleanup_callbacks_receive_the_saved_region_capacity() {
    let p = ready(concat!(
        "#(datastack:region_size=4K)struct Blob{data:[u8];new(){}}",
        "struct Item{counter:i64;blob:Blob;new(counter:i64){self.counter:=counter;self.blob=Blob::new();}fn clean(self){self.blob=Blob::new();self.counter+=1;}}",
        "struct List{items:[Item];new(){}}",
        "fn consume(list:retain List){}fn forward(list:retain List){consume(list);}",
        "fn main()i64{let list=List::new();forward(list);return 3;}"
    ));
    let output = run_program(p.clone(), false);
    assert_eq!(output.status.code(), Some(3), "{output:?}");
    let named = |name| {
        p.type_of_symbol(p.symbols().lookup(p.root_scope(), name).unwrap())
            .unwrap()
    };
    let item = named("Item");
    let blob = named("Blob");
    let list = named("List");
    let memory = p.memory().unwrap();
    let item_layout = memory.layouts.get(item).unwrap();
    let blob_layout = memory.layouts.get(blob).unwrap();
    let list_layout = memory.layouts.get(list).unwrap();
    let stored = memory
        .bodies()
        .flat_map(|b| &b.regions)
        .find(|r| r.element == item)
        .unwrap()
        .element_cell;
    let counter = item_layout.fields.values().find(|f| f.ty != blob).unwrap();
    let member = item_layout.fields.values().find(|f| f.ty == blob).unwrap();
    let bytes = blob_layout.fields.values().next().unwrap();
    let items = list_layout.fields.values().next().unwrap();
    let declaration = p
        .symbols()
        .symbol(p.symbols().lookup(p.root_scope(), "forward").unwrap())
        .unwrap()
        .declaration;
    let (function, forward) = p
        .backend()
        .unwrap()
        .functions
        .iter()
        .enumerate()
        .find(|(_, f)| f.key.declaration == declaration)
        .unwrap();
    assert!(forward.requirements.is_empty());
    let ownership = vec!["true"; forward.ownership_inputs.len()].join(",");
    let source = format!(
        r#"
#include <corbo/runtime.h>
#include <cassert>
static unsigned inherited_allocations=0;
static CorboAddress observe_reserve(CorboStack* s,uint64_t size,uint64_t alignment,uint64_t tail) noexcept {{
 if(size==8192 && tail==1)++inherited_allocations;
 return corbo_stack_reserve(s,size,alignment,tail);
}}
#define corbo_stack_reserve observe_reserve
#define CORBO_NO_MAIN
{cpp}
#undef corbo_stack_reserve
int main() noexcept {{
 using namespace corbo_generated;
 auto* stack=corbo_stack_open(1024*1024);
 Ref root,elements,original_bytes,count;reserve(stack,root,{list_size},8,0);reserve(stack,elements,{stride},8,0);reserve(stack,original_bytes,4096,1,1);reserve(stack,count,8,8,0);store(stack,count,K{{64,0}},0);
 Cell element{{0,{inline},{item_size},8}},counter{{{counter_link},{counter_inline},8,8}},blob{{{blob_link},{blob_inline},{blob_size},8}},bytes{{{bytes_link},{bytes_inline},16,8}},items{{{items_link},{items_inline},16,8}};
 clear_cell(stack,elements,0);auto value=component(stack,elements,element);
 clear_cell(stack,value,counter.link);auto loan=count;loan.definitive=false;bind_cell(stack,value,counter,loan);
 clear_cell(stack,value,blob.link);auto data=component(stack,value,blob);clear_cell(stack,data,bytes.link);
 bind_backing(stack,component(stack,data,bytes),view(stack,original_bytes,0,0,1),0);
 clear_cell(stack,root,items.link);bind_backing(stack,component(stack,root,items),elements,1);
 auto live=corbo_stack_info(stack).live_slots;
 const bool ownership[]={{ {ownership} }};
 (void)f{function}(stack,Ref{{}},root,argument_payload(root),ownership,8192);
 assert(load(stack,count,K{{64,0}})==1);assert(inherited_allocations==1);
 assert(corbo_stack_info(stack).live_slots==live);
 release(stack,count);release(stack,original_bytes);release(stack,elements);release(stack,root);corbo_stack_reclaim(stack);corbo_stack_close(stack);
}}
"#,
        cpp = p.backend().unwrap().emit_cpp(),
        list_size = list_layout.layout.size,
        stride = stored.size,
        inline = memory::Layout::align_up(8, item_layout.layout.align).unwrap(),
        item_size = item_layout.layout.size,
        counter_link = counter.link_offset,
        counter_inline = counter.inline_offset.unwrap(),
        blob_link = member.link_offset,
        blob_inline = member.inline_offset.unwrap(),
        blob_size = blob_layout.layout.size,
        bytes_link = bytes.link_offset,
        bytes_inline = bytes.inline_offset.unwrap(),
        items_link = items.link_offset,
        items_inline = items.inline_offset.unwrap(),
    );
    for output in native_runs(&source, &["normal"]) {
        assert!(output.status.success(), "{output:?}");
    }
}

#[test]
fn returned_wrapper_preserves_path_dependent_component_restitution() {
    for (flag, expected) in [("1==1", 11), ("1==0", 1)] {
        returns_parts(
            &[
                "struct Item{counter:i64;new(counter:i64){self.counter:=counter;}fn clean(self){self.counter+=1;}}",
                "struct Wrap{item:Item;new(item:Item){self.item:=item;}}",
                "fn choose(flag:bool,old:Item,count:i64)Item{if flag{return Item::new(count);}return old;}",
                "fn prepare(flag:bool,old:Item,count:i64)Wrap{let selected=choose(flag,old,count);return Wrap::new(selected);}",
                &format!(
                    "fn main()i64{{let count=0;let previous=0;{{let old=Item::new(previous);{{let wrapped=prepare({flag},old,count);}}}}return count*10+previous;}}"
                ),
            ],
            expected,
        );
    }
}
#[test]
fn stored_general_and_recursive_sequence_descriptors_execute_shared_finalizers() {
    let output = run(
        "#(datastack:region_size=4K)struct Data{items:[i64];new(){}}fn main()i64{let data=Data::new();{let loan:=data;}return 3;}",
    );
    assert_eq!(output.status.code(), Some(3), "{output:?}");
    let output = run(
        "#(datastack:region_size=4K)struct Node{counter:i64;children:[Node];new(counter:i64){self.counter:=counter;}fn clean(self){self.counter+=1;}}fn main()i64{let count=0;{let node=Node::new(count);}return count;}",
    );
    assert_eq!(output.status.code(), Some(1), "{output:?}");
}

#[test]
fn nonempty_sequence_callbacks_preserve_borrowed_elements_and_cross_workspace_fields() {
    let p = ready(
        "#(datastack:region_size=4K)struct Item{counter:i64;new(counter:i64){self.counter:=counter;}fn clean(self){self.counter+=1;}}struct Data{items:[Item];new(){}}fn consume(data:retain Data){}fn main(){let data=Data::new();consume(data);}",
    );
    let item = p
        .type_of_symbol(p.symbols().lookup(p.root_scope(), "Item").unwrap())
        .unwrap();
    let data = p
        .type_of_symbol(p.symbols().lookup(p.root_scope(), "Data").unwrap())
        .unwrap();
    let item_layout = p.memory().unwrap().layouts.get(item).unwrap();
    let data_layout = p.memory().unwrap().layouts.get(data).unwrap();
    let cell = p
        .memory()
        .unwrap()
        .bodies()
        .flat_map(|b| &b.regions)
        .find(|r| r.element == item)
        .unwrap()
        .element_cell;
    let counter = item_layout.fields.values().next().unwrap();
    let items = data_layout.fields.values().next().unwrap();
    let decl = p
        .symbols()
        .symbol(p.symbols().lookup(p.root_scope(), "consume").unwrap())
        .unwrap()
        .declaration;
    let module = p.backend().unwrap();
    let (function, consume) = module
        .functions
        .iter()
        .enumerate()
        .find(|(_, f)| f.key.declaration == decl)
        .unwrap();
    assert!(consume.requirements.is_empty());
    let ownership = vec!["true"; consume.ownership_inputs.len()].join(",");
    let cpp = module.emit_cpp();
    let source = format!(
        r#"
#define CORBO_NO_MAIN
{cpp}
#include <cassert>
int main() noexcept {{
 using namespace corbo_generated;
 auto* stack=corbo_stack_open(1024*1024);auto* other=corbo_stack_open(1024*1024);
 Ref root,data,counters,borrowed;reserve(stack,root,{root_size},8,0);reserve(stack,data,{data_size},8,{stride});reserve(other,counters,16,8,0);reserve(other,borrowed,{item_size},8,0);
 auto first=view(other,counters,0,8,8),second=view(other,counters,8,8,8);store(other,first,K{{64,0}},0);store(other,second,K{{64,0}},0);
 Cell element{{0,{inline},{item_size},8}},counter{{{counter_link},{counter_inline},8,8}},items{{{items_link},{items_inline},16,8}};
 auto one=view(stack,data,0,{stride},8),two=view(stack,data,{stride},{stride},8);clear_cell(stack,one,0);clear_cell(stack,two,0);
 auto owned=component(stack,one,element);clear_cell(stack,owned,counter.link);clear_cell(other,borrowed,counter.link);
 first.definitive=false;second.definitive=false;bind_cell(stack,owned,counter,first);bind_cell(other,borrowed,counter,second);
 auto loan=borrowed;loan.definitive=false;bind_cell(stack,two,element,loan);
 clear_cell(stack,root,items.link);auto descriptor=component(stack,root,items);bind_backing(stack,descriptor,data,2);
 const bool ownership[]={{ {ownership} }};
 (void)f{function}(stack,Ref{{}},root,argument_payload(root),ownership);
 assert(load(other,first,K{{64,0}})==1);assert(load(other,second,K{{64,0}})==0);
 finalize_{item_id}(other,borrowed);assert(load(other,second,K{{64,0}})==1);
 release(other,borrowed);release(other,counters);release(stack,data);release(stack,root);
 corbo_stack_reclaim(other);corbo_stack_close(other);corbo_stack_reclaim(stack);corbo_stack_close(stack);
}}
"#,
        root_size = data_layout.layout.size,
        data_size = cell.size * 2,
        stride = cell.size,
        item_size = item_layout.layout.size,
        inline = memory::Layout::align_up(8, item_layout.layout.align).unwrap(),
        counter_link = counter.link_offset,
        counter_inline = counter.inline_offset.unwrap(),
        items_link = items.link_offset,
        items_inline = items.inline_offset.unwrap(),
        item_id = item.index()
    );
    for output in native_runs(&source, &["normal"]) {
        assert!(output.status.success(), "{output:?}");
    }
}

#[test]
fn recursive_sequence_callbacks_visit_each_owned_descendant_once() {
    let p = ready(
        "#(datastack:region_size=4K)struct Node{counter:i64;children:[Node];new(counter:i64){self.counter:=counter;}fn clean(self){self.counter+=1;}}fn consume(node:retain Node){}fn main(){let count=0;let root=Node::new(count);consume(root);}",
    );
    let node = p
        .type_of_symbol(p.symbols().lookup(p.root_scope(), "Node").unwrap())
        .unwrap();
    let layout = p.memory().unwrap().layouts.get(node).unwrap();
    let counter = layout
        .fields
        .values()
        .find(|f| !matches!(p.types().get(f.ty), Some(types::Type::Sequence(_))))
        .unwrap();
    let children = layout.fields.values().find(|f| f.ty != counter.ty).unwrap();
    let cell = p
        .memory()
        .unwrap()
        .bodies()
        .flat_map(|b| &b.regions)
        .find(|r| r.element == node)
        .unwrap()
        .element_cell;
    let decl = p
        .symbols()
        .symbol(p.symbols().lookup(p.root_scope(), "consume").unwrap())
        .unwrap()
        .declaration;
    let module = p.backend().unwrap();
    let (function, consume) = module
        .functions
        .iter()
        .enumerate()
        .find(|(_, f)| f.key.declaration == decl)
        .unwrap();
    assert!(consume.requirements.is_empty());
    let ownership = vec!["true"; consume.ownership_inputs.len()].join(",");
    let cpp = module.emit_cpp();
    let source = format!(
        r#"
#define CORBO_NO_MAIN
{cpp}
#include <cassert>
int main() noexcept {{
 using namespace corbo_generated;
 auto* stack=corbo_stack_open(1024*1024);auto* other=corbo_stack_open(1024*1024);
 Ref root,first_level,second_level,counters;reserve(stack,root,{size},8,0);reserve(stack,first_level,2*{stride},8,0);reserve(stack,second_level,{stride},8,0);reserve(other,counters,32,8,0);
 Cell node{{0,{inline},{size},8}},counter{{{counter_link},{counter_inline},8,8}},children{{{children_link},{children_inline},16,8}};
 auto a=view(stack,first_level,0,{stride},8),b=view(stack,first_level,{stride},{stride},8),c=view(stack,second_level,0,{stride},8);
 clear_cell(stack,a,0);clear_cell(stack,b,0);clear_cell(stack,c,0);
 Ref nodes[]={{root,component(stack,a,node),component(stack,b,node),component(stack,c,node)}};
 for(unsigned i=0;i<4;++i){{
   auto count=view(other,counters,i*8,8,8);store(other,count,K{{64,0}},0);count.definitive=false;
   clear_cell(stack,nodes[i],counter.link);bind_cell(stack,nodes[i],counter,count);
   clear_cell(stack,nodes[i],children.link);auto descriptor=component(stack,nodes[i],children);
   store(stack,view(stack,descriptor,0,8,8),K{{64,0}},0);store(stack,view(stack,descriptor,8,8,8),K{{64,0}},0);
 }}
 bind_backing(stack,component(stack,nodes[0],children),first_level,2);
 bind_backing(stack,component(stack,nodes[1],children),second_level,1);
 const bool ownership[]={{ {ownership} }};
 (void)f{function}(stack,Ref{{}},root,argument_payload(root),ownership);
 for(unsigned i=0;i<4;++i)assert(load(other,view(other,counters,i*8,8,8),K{{64,0}})==1);
 release(stack,second_level);release(stack,first_level);release(stack,root);release(other,counters);
 corbo_stack_reclaim(other);corbo_stack_close(other);corbo_stack_reclaim(stack);corbo_stack_close(stack);
}}
"#,
        size = layout.layout.size,
        stride = cell.size,
        inline = memory::Layout::align_up(8, layout.layout.align).unwrap(),
        counter_link = counter.link_offset,
        counter_inline = counter.inline_offset.unwrap(),
        children_link = children.link_offset,
        children_inline = children.inline_offset.unwrap()
    );
    for output in native_runs(&source, &["normal"]) {
        assert!(output.status.success(), "{output:?}");
    }
}
