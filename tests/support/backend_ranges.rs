use super::*;

#[test]
fn source_initialization_preserves_growth_authority_and_ranges_drop_it() {
    let p = ready(
        "#(datastack:region_size=4K)struct Bytes{data:[u8];new(){}}fn relay(data:[u8])[u8] #(return: data) {return data;}fn main()i64{let bytes=Bytes::new();{let owner:=relay(bytes.data);{let first:=owner[0..0];let second:=owner[0..0];}}return 42;}",
    );
    let sequence = p
        .types()
        .iter()
        .find(|(_, ty)| matches!(ty, types::Type::Sequence(_)))
        .unwrap()
        .0;
    assert_eq!(
        p.memory()
            .unwrap()
            .layouts
            .get(sequence)
            .unwrap()
            .layout
            .size,
        16
    );
    let source = format!(
        r#"
#include <corbo/runtime.h>
#include <cassert>
static CorboBinding original{{}};
static CorboBinding original_holder{{}};
static uint64_t original_link=0;
static unsigned originals=0,derived=0;
static void observe_original(CorboStack* s,CorboAddress holder,uint64_t link,CorboPositionBinding p) noexcept {{
  auto before=corbo_stack_info(p.current.stack).committed_bytes;
  corbo_position_binding_set(s,holder,link,p);
  auto saved=corbo_position_binding(s,holder,link);
  assert(saved.growth_limit.stack && corbo_address_info(saved.current.stack,saved.current.address).size==0);
  assert(corbo_address_info(saved.growth_limit.stack,saved.growth_limit.address).size==4096);
  assert(corbo_stack_info(p.current.stack).committed_bytes==before);
  original=saved.growth_limit;original_holder=CorboBinding{{s,holder}};original_link=link;++originals;
}}
static void observe_binding(CorboStack* s,CorboAddress holder,uint64_t link,CorboBinding binding) noexcept {{
  corbo_component_binding_set(s,holder,link,binding);
  if(original.stack && binding.stack==original.stack && binding.address.slot==original.address.slot){{
    auto incoming=corbo_address_info(binding.stack,binding.address);
    auto storage=corbo_address_info(original.stack,original.address);
    if(incoming.offset==storage.offset && incoming.size==0){{
      assert(!corbo_position_binding(s,holder,link).growth_limit.stack);++derived;
      assert(corbo_position_binding(original_holder.stack,original_holder.address,original_link).growth_limit.address.view==original.address.view);
    }}
  }}
}}
#define corbo_position_binding_set observe_original
#define corbo_component_binding_set observe_binding
#define CORBO_NO_MAIN
{cpp}
#undef corbo_position_binding_set
#undef corbo_component_binding_set
int main() noexcept {{
  auto* s=corbo_stack_open(1024*1024);
  assert(corbo_entry(s)==42);assert(originals==1 && derived==2);
  assert(corbo_stack_info(s).live_slots==0);corbo_stack_reclaim(s);corbo_stack_close(s);
}}
"#,
        cpp = p.backend().unwrap().emit_cpp()
    );
    for output in native_runs(&source, &["normal"]) {
        assert!(output.status.success(), "{output:?}");
    }
}

#[test]
fn range_calls_pass_integer_arguments_and_preserve_index_dispatch() {
    returns_parts(
        &[
            "struct Data{new(){}fn index(self: read,pos:usize)i64{return 7;}fn range(self: read,start:i64,end:i64)i64{return end-start;}}",
            "fn main()i64{let data=Data::new();let i=data[1];let count=data[2..6];return i+count;}",
        ],
        11,
    );
    returns_parts(
        &[
            "struct Data{new(){}fn range(self: read,start:u8,end:u8)u8{return end-start;}}",
            "fn main()u8{let data=Data::new();return data[2..6];}",
        ],
        4,
    );
    returns_parts(
        &[
            "struct Data{new(){}#(type:I is i64|u8)fn range(self: read,start:I,end:I)I{return end-start;}}",
            "fn main()i64{let data=Data::new();return data[2..6];}",
        ],
        4,
    );
}

#[test]
fn range_receiver_and_endpoints_evaluate_once_in_order() {
    returns_parts(
        &[
            "struct Data{new(){}fn range(self: read,start:i64,end:i64)i64{return start*10+end;}}",
            "fn make(n:i64)Data{n=n*10+1;return Data::new();}",
            "fn endpoint(n:i64)i64{n=n*10+2;let value=n;return value;}",
            "fn main()i64{let n=0;let result=make(n)[endpoint(n)..endpoint(n)];return n;}",
        ],
        122,
    );
    returns_parts(
        &[
            "struct Data{new(){}fn range(self: read,start:i64,end:i64){start+=end;}}",
            "fn main()i64{let data=Data::new();let start=1;let end=3;data[start..end];return start;}",
        ],
        4,
    );
}

#[test]
fn range_results_preserve_existing_component_storage_and_restitution() {
    returns_parts(
        &[
            "struct Part{value:i64;new(value:i64){self.value=value;}}",
            "struct Data{part:Part;new(){self.part=Part::new(4);}fn range(self,start:i64,end:i64)Part #(return:self.part){return self.part;}}",
            "fn main()i64{let data=Data::new();{let part:=data[0..1];part.value=9;}let result=data.part.value;return result;}",
        ],
        9,
    );
}

#[test]
fn range_calls_work_with_let_conditions_and_question_propagation() {
    returns_parts(
        &[
            "enum Maybe{Value(i64),#(?)Empty}",
            "struct Data{value:i64;new(){self.value=0;}fn range(self,start:i64,end:i64)Maybe{if self.value<end{self.value+=1;let value=self.value;return Maybe::Value(value);}return Maybe::Empty;}}",
            "fn main()i64{let data=Data::new();let sum=0;while let value=data[0..3]{sum+=value;}if let value=data[0..4]{sum+=value;}return sum;}",
        ],
        10,
    );
    returns_parts(
        &[
            "enum Maybe{Value(i64),#(?)Empty}",
            "struct Data{new(){}fn range(self: read,start:i64,end:i64)Maybe{return Maybe::Value(end-start);}}",
            "fn read(data:Data)Maybe{let n=data[2..6]?;return Maybe::Value(n+1);}",
            "fn main()i64{let data=Data::new();let n=0;if let value=read(data){n=value;}return n;}",
        ],
        5,
    );
}

#[test]
fn chained_range_calls_keep_one_source_owner_and_restitution_destination() {
    returns_parts(
        &[
            "struct Data{value:i64;new(){self.value=1;}fn range(self,start:i64,end:i64)Data #(return: self) {return self;}}",
            "fn main()i64{let data=Data::new();{let part:=data[0..1][0..1];part.value=8;}let n=data.value;return n;}",
        ],
        8,
    );
}

#[test]
fn byte_ranges_execute_over_shared_empty_sequence_backing() {
    let output = run(
        "#(datastack:region_size=4K)struct Bytes{data:[u8];new(){}fn part(self)[u8] #(return:self.data){return self.data[0..0];}}fn main()i64{let bytes=Bytes::new();{let empty:=bytes.part();}{let first:=bytes.data[0..0];let second:=bytes.data[0..0];}return 7;}",
    );
    assert_eq!(output.status.code(), Some(7), "{output:?}");
}

#[test]
fn generated_byte_ranges_preserve_payload_addresses_and_check_runtime_bounds() {
    let p = ready_parts(&[
        "struct Bytes{data:[u8];new(){}}",
        "fn slice(bytes:[u8],start:i64,end:u8)[u8] #(return:bytes){return bytes[start..end];}",
        "fn main(){#(stack_region:max_size=4K){let b=Bytes::new();let bytes:=b.data;let lo=0;let hi:u8=0;{let part:=slice(bytes,lo,hi);}}}",
    ]);
    let declaration = p
        .symbols()
        .symbol(p.symbols().lookup(p.root_scope(), "slice").unwrap())
        .unwrap()
        .declaration;
    let slice_plan = p
        .memory()
        .unwrap()
        .bodies()
        .find(|b| b.key.declaration == declaration)
        .unwrap();
    assert!(
        slice_plan.regions.is_empty(),
        "a range result must not allocate backing"
    );
    assert!(
        p.memory()
            .unwrap()
            .bodies()
            .flat_map(|b| &b.regions)
            .all(|r| r.element_cell == memory::Layout { size: 1, align: 1 })
    );
    let module = p.backend().unwrap();
    let (index, f) = module
        .functions
        .iter()
        .enumerate()
        .find(|(_, f)| f.key.declaration == declaration)
        .unwrap();
    assert!(f.requirements.is_empty());
    let mut args = String::from("s,destination,source,lo,hi");
    for acquisition in &f.access.acquisitions {
        let position = f
            .parameters
            .iter()
            .position(|slot| *slot == acquisition.slot)
            .unwrap();
        args += &format!(",argument_payload({})", ["source", "lo", "hi"][position]);
    }
    if !f.ownership_inputs.is_empty() {
        args += ",ownership";
    }
    let cpp = module.emit_cpp();
    let native = format!(
        r#"
#define CORBO_NO_MAIN
{cpp}
#include <cassert>
#include <string>
int main(int argc,char** argv) noexcept {{
    using namespace corbo_generated;
    std::string mode=argc>1?argv[1]:"ok";
    auto* s=corbo_stack_open(1024*1024);
    auto page=corbo_stack_info(s).page_size;
    Ref payload,descriptor,destination,nested;
    reserve(s,payload,page*3,8,page);
    reserve(s,descriptor,16,8,0);reserve(s,destination,16,8,0);reserve(s,nested,16,8,0);
    auto data=view(s,payload,page*2,16,1);
    for(uint64_t i=0;i<16;++i)store(s,view(s,data,i,1,1),K{{8,0}},i);
    store(s,view(s,descriptor,0,8,8),K{{64,0}},corbo_address_export(s,data.address));
    store(s,view(s,descriptor,8,8,8),K{{64,0}},16);
    Ref source=descriptor,lo=constant(2),hi=constant(6);
    bool ownership[3]={{false,false,false}};(void)ownership;
    if(mode=="negative")lo=constant(UINT64_MAX);
    if(mode=="extent")hi=constant(17);
    if(mode=="reversed")lo=constant(7);
    if(mode=="empty")lo=hi=constant(16);
    const auto committed=corbo_stack_info(s).committed_bytes;
    auto part=f{index}({args});
    assert(load(s,view(s,part,8,8,8),K{{64,0}})==(mode=="empty"?0:4));
    assert(corbo_stack_info(s).committed_bytes==committed);
    auto word=load(s,view(s,part,0,8,8),K{{64,0}});
    auto bounded=corbo_address_import(s,word,mode=="empty"?0:4,1);
    assert(corbo_address_pointer(s,bounded,0,0,1)==data.data+(mode=="empty"?16:2));
    if(mode=="widen")corbo_address_derive(s,bounded,0,5,1);
    if(mode!="empty"){{
        source=part;destination=nested;lo=constant(1);hi=constant(3);
        auto sub=f{index}({args});
        auto subword=load(s,view(s,sub,0,8,8),K{{64,0}});
        auto bytes=corbo_address_import(s,subword,2,1);
        assert(corbo_address_pointer(s,bytes,0,2,1)==data.data+3);
        static_cast<unsigned char*>(corbo_address_access(s,bytes,0,1,1))[0]=99;
        assert(load(s,view(s,data,3,1,1),K{{8,0}})==99);
    }}
    release(s,nested);release(s,part);release(s,descriptor);release(s,payload);
    if(mode=="stale")corbo_address_import(s,word,4,1);
    corbo_stack_reclaim(s);corbo_stack_close(s);
}}
"#
    );
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let dir = std::env::temp_dir().join(format!("corbo-byte-range-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let source = dir.join("range.cpp");
    let exe = dir.join("range");
    std::fs::write(&source, native).unwrap();
    let result = compile_with_sdk(|sdk| {
        let mut c = Command::new(std::env::var_os("CXX").unwrap_or("c++".into()));
        c.args([
            "-std=c++17",
            "-O3",
            "-Wall",
            "-Wextra",
            "-Werror",
            "-pthread",
            "-I",
        ])
        .arg(root.join("stdlib/native/runtime/include"))
        .arg(&source)
        .arg(root.join("stdlib/native/runtime/src/memory.cpp"))
        .arg(root.join("stdlib/native/runtime/src/platform.cpp"))
        .arg("-o")
        .arg(&exe);
        if let Some(sdk) = sdk {
            c.arg("-isysroot").arg(sdk);
        }
        c.output().unwrap()
    });
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    for mode in [
        "ok", "empty", "negative", "extent", "reversed", "widen", "stale",
    ] {
        let output = Command::new(&exe).arg(mode).output().unwrap();
        assert_eq!(
            output.status.success(),
            matches!(mode, "ok" | "empty"),
            "{mode}: {output:?}"
        );
        if !output.status.success() {
            assert!(
                String::from_utf8_lossy(&output.stderr).contains(if mode == "negative" {
                    "negative"
                } else if mode == "stale" {
                    "unknown address view"
                } else {
                    "out of bounds"
                }),
                "{output:?}"
            );
        }
    }
    std::fs::remove_dir_all(dir).unwrap();
}
