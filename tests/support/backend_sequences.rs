use super::*;

#[test]
fn sparse_metadata_updates_skip_raw_cells_inside_variant_guards() {
    let p = ready(concat!(
        "#(datastack:region_size=1K)struct Bytes{data:[u8];new(){self.data.push(7);}}",
        "enum Wrapped{Present(Bytes),Absent}",
        "fn main()i64{let value=Wrapped::Present(Bytes::new());",
        "match value{Wrapped::Present(bytes)=>{if bytes.data[0]==7{return 42;}},_=>{}}return 1;}"
    ));
    assert_eq!(run_program(p, false).status.code(), Some(42));
}

#[test]
fn sequence_cleanup_callbacks_receive_the_saved_region_capacity() {
    let p = ready(concat!(
        "#(datastack:region_size=4K)struct Blob{data:[u8];new(){}}",
        "struct Item{counter:i64;blob:Blob;new(counter:i64){self.counter=counter;self.blob=Blob::new();}fn clean(self){self.blob=Blob::new();self.counter+=1;}}",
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
 Ref root,elements,original_bytes;reserve(stack,root,{list_size},8,0);reserve(stack,elements,{stride},8,0);reserve(stack,original_bytes,4096,1,1);
 Cell element{{0,{inline},{item_size},8}},counter{{{counter_link},{counter_inline},8,8}},blob{{{blob_link},{blob_inline},{blob_size},8}},bytes{{{bytes_link},{bytes_inline},16,8}},items{{{items_link},{items_inline},16,8}};
 clear_cell(stack,elements,0);auto value=component(stack,elements,element);
 clear_cell(stack,value,counter.link);auto count=component(stack,value,counter);store(stack,count,K{{64,0}},0);
 clear_cell(stack,value,blob.link);auto data=component(stack,value,blob);clear_cell(stack,data,bytes.link);
 bind_backing(stack,component(stack,data,bytes),view(stack,original_bytes,0,0,1),0);
 clear_cell(stack,root,items.link);bind_backing(stack,component(stack,root,items),elements,1);
 auto live=corbo_stack_info(stack).live_slots;
 const bool ownership[]={{ {ownership} }};
 (void)f{function}(stack,Ref{{}},root,argument_payload(root),ownership,8192);
 assert(load(stack,count,K{{64,0}})==1);assert(inherited_allocations==1);
 assert(corbo_stack_info(stack).live_slots==live);
 release(stack,original_bytes);release(stack,elements);release(stack,root);corbo_stack_reclaim(stack);corbo_stack_close(stack);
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
    // A variant can carry a temporary input or an owned item. A struct
    // field would require the item to be definitive on both paths.
    for (flag, expected) in [("1==1", &[11, 20, 21][..]), ("1==0", &[20, 21][..])] {
        let source = "
            struct Item{
                counter:i64;
                new(counter:i64){self.counter=counter;}
                fn clean(self){self.counter+=1;mark(self.counter);}
            }
            enum Wrap{Value(Item)}
            fn choose(flag:bool,old:Item,count:i64)Item #(return:old){
                if flag{return Item::new(count);}return old;
            }
            fn prepare(flag:bool,old:Item,count:i64)Wrap #(return:old){
                let selected=choose(flag,old,count);
                return Wrap::Value(selected);
            }
            fn main()i64{
                let old=Item::new(20);
                {let wrapped=prepare(FLAG,old,10);}
                mark(old.counter);
                return 42;
            }"
            .replace("FLAG", flag);
        assert_trace(&source, 42, expected);
    }
}
#[test]
fn stored_general_and_recursive_sequence_descriptors_execute_shared_finalizers() {
    let output = run(
        "#(datastack:region_size=4K)struct Data{items:[i64];new(){}}fn main()i64{let data=Data::new();{let loan:=data;}return 3;}",
    );
    assert_eq!(output.status.code(), Some(3), "{output:?}");
    assert_trace(
        "#(datastack:region_size=4K)
        struct Node{
            counter:i64;
            children:[Node];
            new(counter:i64){self.counter=counter;}
            fn clean(self){self.counter+=1;mark(self.counter);}
        }
        fn main()i64{let count=0;{let node=Node::new(count);}return count;}",
        0,
        &[1],
    );
}

#[test]
fn nonempty_sequence_callbacks_preserve_temporarily_acquired_elements_and_cross_workspace_fields() {
    let p = ready(
        "#(datastack:region_size=4K)struct Item{counter:i64;new(counter:i64){self.counter=counter;}fn clean(self){self.counter+=1;}}struct Data{items:[Item];new(){}}fn consume(data:retain Data){}fn main(){let data=Data::new();consume(data);}",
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
 Ref root,data,counters,remote_item;reserve(stack,root,{root_size},8,0);reserve(stack,data,{data_size},8,{stride});reserve(other,counters,16,8,0);reserve(other,remote_item,{item_size},8,0);
 auto first=view(other,counters,0,8,8),second=view(other,counters,8,8,8);store(other,first,K{{64,0}},0);store(other,second,K{{64,0}},0);
 Cell element{{0,{inline},{item_size},8}},counter{{{counter_link},{counter_inline},8,8}},items{{{items_link},{items_inline},16,8}};
 auto one=view(stack,data,0,{stride},8),two=view(stack,data,{stride},{stride},8);clear_cell(stack,one,0);clear_cell(stack,two,0);
 auto owned=component(stack,one,element);clear_cell(stack,owned,counter.link);clear_cell(other,remote_item,counter.link);
 assert(first.definitive && second.definitive);bind_cell(stack,owned,counter,first);bind_cell(other,remote_item,counter,second);
 bind_cell(stack,two,element,remote_item);
 clear_cell(stack,root,items.link);auto descriptor=component(stack,root,items);bind_backing(stack,descriptor,data,2);
 // Both elements belong to the sequence. Only the temporary acquisition
 // from its second cell has to relinquish the value without cleaning it.
 {{
   auto temporary=component(stack,two,element);
   assert(temporary.definitive && same_binding(temporary,remote_item));
   temporary.definitive=false;
   finalize_{item_id}(stack,temporary);
 }}
 assert(load(other,second,K{{64,0}})==0);
 assert(component(stack,two,element).definitive);
 const bool ownership[]={{ {ownership} }};
 (void)f{function}(stack,Ref{{}},root,argument_payload(root),ownership);
 assert(load(other,first,K{{64,0}})==1);assert(load(other,second,K{{64,0}})==1);
 release(other,remote_item);release(other,counters);release(stack,data);release(stack,root);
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
        "#(datastack:region_size=4K)struct Node{counter:i64;children:[Node];new(counter:i64){self.counter=counter;}fn clean(self){self.counter+=1;}}fn consume(node:retain Node){}fn main(){let count=0;let root=Node::new(count);consume(root);}",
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
   auto count=view(other,counters,i*8,8,8);store(other,count,K{{64,0}},0);assert(count.definitive);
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

#[test]
fn finite_byte_push_and_saved_index_selection_execute_through_the_pipeline() {
    returns(
        "#(datastack:region_size=1K)struct Bytes{data:[u8];new(){}}fn main()i64{let bytes=Bytes::new();bytes.data.push(7);bytes.data.push(9);let index:usize=0;{let first:=bytes.data[index];index=1;first=3;}if bytes.data[0]!=3{return 1;}if bytes.data[1]!=9{return 2;}let a=bytes.data[0];let b=bytes.data[0];if a!=b{return 3;}return 42;}",
        42,
    );
}

#[test]
fn finite_scalar_cells_and_disjoint_byte_regions_execute_without_relocation() {
    returns(
        "#(datastack:region_size=1K)struct Values{data:[i64];new(){}}fn append(data:[i64],item:retain i64){data.push(item);}fn main()i64{let values=Values::new();append(values.data,10);append(values.data,20);{let a:=values.data[0];let b:=values.data[1];a+=2;b+=3;}return values.data[0]+values.data[1];}",
        35,
    );
    returns(
        "#(datastack:region_size=1K)struct Bytes{data:[u8];new(){}}fn main()i64{let bytes=Bytes::new();bytes.data.push(7);bytes.data.push(8);bytes.data.push(9);{let first:=bytes.data[0];let tail:=bytes.data[1..3];first=4;tail[0]=5;tail[1]=6;}if bytes.data[0]!=4{return 1;}if bytes.data[1]!=5{return 2;}if bytes.data[2]!=6{return 3;}return 42;}",
        42,
    );
}

#[test]
fn appended_composites_keep_their_payload_address_cleanup_and_restitution() {
    let common = concat!(
        "#(datastack:region_size=1K)",
        "struct Item{counter:i64;new(counter:i64){self.counter=counter;}",
        "fn clean(self){let value=self.counter;unchecked{let p=addrof(value);",
        "@c++(includes={\"stdio.h\",\"stdint.h\"}){putchar(*static_cast<int64_t*>(${p}));}}}}",
        "struct Store{items:[Item];new(){}}",
    );
    for scenario in [
        concat!(
            "fn address(item:read Item)usize{let value:usize=0;unchecked{let p=addrof(item);let out=addrof(value);@c++(includes={\"stdint.h\"}){*static_cast<uint64_t*>(${out})=reinterpret_cast<uintptr_t>(${p});}}return value;}",
            "fn main()i64{let counter=63;{let store=Store::new();let item=Item::new(counter);",
            "let before=address(item);store.items.push(item);let after=address(store.items[0]);",
            "if before!=after{return 9;}{let acquired:=store.items[0];acquired.counter+=2;}",
            "if store.items[0].counter!=65{return 10;}}return counter;}"
        ),
        concat!(
            "fn pack(counter:i64)Store{let store=Store::new();store.items.push(Item::new(counter));return store;}",
            "fn main()i64{let counter=63;{let store=pack(counter);",
            "{let acquired:=store.items[0];acquired.counter+=2;}",
            "if store.items[0].counter!=65{return 10;}}return counter;}"
        ),
    ] {
        let output = run_program(ready(&format!("{common}{scenario}")), false);
        assert_eq!(output.status.code(), Some(63), "{output:?}");
        assert_eq!(
            output.stdout, b"A",
            "clean sees the restored element exactly once"
        );
    }
}

#[test]
fn sequence_growth_and_dynamic_index_bounds_fail_fatally() {
    for source in [
        "#(datastack:region_size=1K)struct Bytes{data:[u8];new(){}}fn main(){let bytes=Bytes::new();let index:usize=0;let invalid=bytes.data[index];}",
        "#(datastack:region_size=1K)struct Bytes{data:[u8];new(){}}fn main(){let bytes=Bytes::new();bytes.data.push(1);let index:usize=2;let invalid=bytes.data[index];}",
        "#(datastack:region_size=1K)struct Bytes{data:[u8];new(){}}fn main(){let bytes=Bytes::new();let part:=bytes.data[0..0];let index:usize=0;let invalid=part[index];}",
    ] {
        let output = run(source);
        assert!(!output.status.success(), "{output:?}");
        assert!(
            String::from_utf8_lossy(&output.stderr).contains("sequence index out of bounds"),
            "{output:?}"
        );
    }
}

#[test]
fn sequence_queries_preserve_original_capacity_and_limit_derived_views() {
    returns(
        "#(datastack:region_size=1K)struct Values{data:[i64];new(){}}fn main()i64{let values=Values::new();if values.data.len()!=0{return 1;}if values.data.capacity()!=64{return 2;}values.data.push(7);if values.data.len()!=1{return 3;}if values.data.capacity()!=64{return 4;}return 42;}",
        42,
    );
}

#[test]
fn one_item_larger_than_the_region_fails_before_publication() {
    let fields = (0..65).map(|i| format!("v{i}:u64;")).collect::<String>();
    let initialization = (0..65).map(|i| format!("self.v{i}=0;")).collect::<String>();
    let source = format!(
        "#(datastack:region_size=1K)struct Large{{{fields}new(){{{initialization}}}}}struct Store{{items:[Large];new(){{}}}}fn main(){{let store=Store::new();store.items.push(Large::new());}}"
    );
    let output = run(&source);
    assert!(!output.status.success(), "{output:?}");
    assert!(
        String::from_utf8_lossy(&output.stderr).contains("region capacity exceeded"),
        "{output:?}"
    );
}

#[test]
fn sequence_scalar_writes_finish_projections_and_preserve_enclosing_receipts() {
    returns(
        "#(datastack:region_size=1K)struct Bytes{data:[u8];new(){}}fn change(data:[u8])u8{data[0]=1;return 2;}fn fill(data:[u8]){let i:usize=0;while i<data.len(){data[i]=3;i+=1;}}fn main()i64{let bytes=Bytes::new();bytes.data.push(0);bytes.data.push(0);bytes.data[0]=change(bytes.data);if bytes.data[0]!=2{return 1;}fill(bytes.data);if bytes.data[0]!=3 || bytes.data[1]!=3{return 2;}return 42;}",
        42,
    );
    returns(
        "#(datastack:region_size=1K)struct Bits{data:[bool];new(){}}fn main()i64{let bits=Bits::new();bits.data.push(true);bits.data[0]=true;let index:usize=0;bits.data[index]=false;if bits.data[0]{return 1;}return 42;}",
        42,
    );
}

#[test]
fn recursive_index_results_preserve_the_selected_callee_binding() {
    returns(
        "#(datastack:region_size=1K)struct Values{data:[i64];new(){}}fn choose(data:[i64],again:bool)i64 #(return:partial data){if again{return choose(data,false);}return data[0];}fn main()i64{let values=Values::new();values.data.push(42);let copied=choose(values.data,true);return copied;}",
        42,
    );
}

#[test]
fn declared_call_result_keeps_its_supplied_storage_and_owned_backing() {
    returns(
        "#(datastack:region_size=1K)struct Bytes{data:[u8];new(){}}fn four(a:retain u8,b:retain u8,c:retain u8,d:retain u8)Bytes{let value=Bytes::new();value.data.push(a);value.data.push(b);value.data.push(c);value.data.push(d);return value;}fn main()i64{let value=four(90,90,90,90);if value.data.len()!=4{return 1;}if value.data[3]!=90{return 2;}return 42;}",
        42,
    );
}

#[test]
fn unknown_prefix_and_local_insertion_run_each_item_cleanup_once() {
    let program = ready(concat!(
        "#(datastack:region_size=4K)struct Item{new(){}",
        "fn clean(self){unchecked{@c++(includes={\"stdio.h\"}){putchar(88);}}}}",
        "struct Store{items:[Item];new(){self.items.push(Item::new());}}",
        "fn main()i64{{let store=Store::new();",
        "store.items.push(Item::new());}return 42;}"
    ));
    let output = run_program(program, false);
    assert_eq!(output.status.code(), Some(42), "{output:?}");
    assert_eq!(output.stdout, b"XX");
}

#[test]
fn mutual_recursion_restitutes_the_callers_value() {
    returns(
        concat!(
            "fn left(value:i64){if value<42{value+=1;right(value);}}",
            "fn right(value:i64){if value<42{value+=1;left(value);}}",
            "fn main()i64{let value=37;left(value);return value;}"
        ),
        42,
    );
}

#[test]
fn inserted_items_outlive_the_helper_and_are_cleaned_by_the_caller() {
    for helper in ["append", "forward"] {
        let program = ready(&format!(
            concat!(
                "#(datastack:region_size=4K)",
                "struct Item{{new(){{}}fn clean(self){{unchecked{{@c++(includes={{\"stdio.h\"}}){{putchar(88);}}}}}}}}",
                "struct Store{{items:[Item];new(){{}}}}",
                "fn append(items:[Item]){{items.push(Item::new());}}",
                "fn forward(items:[Item]){{append(items);}}",
                "fn main()i64{{{{let store=Store::new();{0}(store.items);{0}(store.items);",
                "if store.items.len()!=2{{return 1;}}unchecked{{@c++(includes={{\"stdio.h\"}}){{putchar(65);}}}}}}return 42;}}"
            ),
            helper
        ));
        let output = run_program(program, false);
        assert_eq!(output.status.code(), Some(42), "{output:?}");
        assert_eq!(output.stdout, b"AXX", "{helper}");
    }
}

#[test]
fn unique_partial_returns_keep_disjoint_items_live_and_restitute_on_exit() {
    returns(
        concat!(
            "#(datastack:region_size=1K)struct Values{data:[i64];new(){}}",
            "fn get(data:[i64],i:usize)i64 #(return: partial data in scope(i: unique)){return data[i];}",
            "fn main()i64{let v=Values::new();v.data.push(39);v.data.push(2);",
            "{let item:=get(v.data,0);item+=1;}",
            "let a:=get(v.data,0);let b:=get(v.data,1);return a+b;}"
        ),
        42,
    );
}

#[test]
fn computed_unique_key_and_direct_index_share_the_same_selection() {
    returns(
        concat!(
            "#(datastack:region_size=1K)struct Values{data:[i64];new(){}}",
            "fn get(data:[i64],i:usize)i64 #(return: partial data in scope(i%2: unique)){return data[i%2];}",
            "fn main()i64{let v=Values::new();v.data.push(40);v.data.push(2);",
            "let a:=get(v.data,4);let b:=v.data[1];return a+b;}"
        ),
        42,
    );
}

#[test]
fn unique_method_keys_reuse_the_frozen_receiver_and_nested_sequence() {
    returns(
        concat!(
            "#(datastack:region_size=1K)struct Values{data:[i64];new(){}",
            "fn index(self,i:usize)i64 #(return: partial self in scope(i: unique)){return self.data[i];}}",
            "fn main()i64{let v=Values::new();v.data.push(40);v.data.push(2);",
            "let a:=v[0];let b:=v[1];return a+b;}"
        ),
        42,
    );
}
