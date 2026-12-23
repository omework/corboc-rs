#include <corbo/runtime.h>
#include <cmath>
#include <new>
#include <cstdint>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#if !defined(__SIZEOF_INT128__)
#error Corbo scalar backend requires 128-bit integer intermediates
#endif
#if defined(__BYTE_ORDER__) && __BYTE_ORDER__ != __ORDER_LITTLE_ENDIAN__
#error Corbo scalar backend currently supports little-endian targets
#endif
namespace corbo_generated {
using I = __int128;
using W = unsigned __int128;
struct K { unsigned bits; unsigned tag; }; // 0 unsigned, 1 signed, 2 float, 3 bool
// Hidden access metadata; never embedded in the language ABI. Ordinary positions
// carry a non-null virtual pointer independently of backing. Copies preserve derivation.
struct Ref {
  CorboAddress address{}; uint64_t bits=0; bool immediate=false; bool valid=false;
  unsigned char* data=nullptr;
  bool definitive=true;
  CorboStack* home=nullptr;
};
[[noreturn]] inline void fail(const char* reason) noexcept {
  std::fprintf(stderr,"corbo backend: %s\n",reason); std::abort();
}
inline Ref constant(uint64_t bits) noexcept { return Ref{{},bits,true,true}; }
inline uint64_t mask(unsigned bits) noexcept { return bits==64 ? UINT64_MAX : ((uint64_t(1)<<bits)-1); }
inline I integer(K k,uint64_t v) noexcept {
  v &= mask(k.bits);
  return k.tag==1 && (v & (uint64_t(1)<<(k.bits-1))) ? I(v)-(I(1)<<k.bits) : I(v);
}
inline uint64_t checked(K k,I v) noexcept {
  I lo=k.tag==1 ? -(I(1)<<(k.bits-1)) : 0;
  I hi=k.tag==1 ? (I(1)<<(k.bits-1))-1 : (I(1)<<k.bits)-1;
  if(v<lo || v>hi) fail("integer overflow");
  return static_cast<uint64_t>(v)&mask(k.bits);
}
inline Ref view(CorboStack* s,Ref parent,uint64_t offset,uint64_t size,uint64_t align) noexcept {
  if(!parent.valid || parent.immediate) fail("missing caller result storage");
  auto* home=parent.home?parent.home:s;
  Ref result{corbo_address_derive(home,parent.address,offset,size,align),0,false,true};result.home=home;
  result.data=parent.data+offset;
  return result;
}
inline void reserve(CorboStack* s,Ref& target,uint64_t size,uint64_t align,uint64_t tail) noexcept {
  if(target.valid) fail("overlapping dynamic allocation at one static site");
  auto address=corbo_stack_reserve(s,size,align,tail);
  target=Ref{address,0,false,true,static_cast<unsigned char*>(corbo_address_pointer(s,address,0,size,align))};target.home=s;
}
inline Ref remaining_view(CorboStack* s,Ref parent,uint64_t offset,uint64_t alignment) noexcept {
  if(!parent.valid || parent.immediate)fail("missing bounded storage binding");
  auto size=corbo_address_info(parent.home?parent.home:s,parent.address).size;
  if(offset>size)fail("bounded storage offset overflow");
  return view(s,parent,offset,size-offset,alignment);
}
// Compare an already selected value with saved predecessor candidates. This
// transports a validated selection; it neither calls the getter nor reads payload.
inline bool same_binding(Ref selected,Ref candidate) noexcept {
  if(!selected.valid || !candidate.valid)return false;
  if(selected.immediate || candidate.immediate)return selected.immediate && candidate.immediate && selected.bits==candidate.bits;
  return selected.data==candidate.data;
}
inline uint64_t callback_capacity(uint64_t current,uint64_t fallback) noexcept {
  auto selected=current?current:fallback;
  if(!selected)fail("missing saved callback region capacity");
  return selected;
}
inline void release(CorboStack* s,Ref& target) noexcept {
  if(target.valid) { if(target.immediate) fail("releasing a constant"); corbo_stack_release(target.home?target.home:s,target.address); target=Ref{}; }
}
// A virtual pointer exists before backing. Binding and argument preparation do
// not read storage or commit pages. Immediate operands use their native bits,
// without creating a language ownership position or a datastack reservation.
[[gnu::returns_nonnull]] inline unsigned char* argument_payload(Ref& value) noexcept {
  return value.immediate ? reinterpret_cast<unsigned char*>(&value.bits) : value.data;
}
[[gnu::returns_nonnull]] inline unsigned char* payload(CorboStack* s,Ref value,K k,bool write=false) noexcept {
  if(!value.valid || value.immediate || !k.bits) fail("missing ordinary payload");
  const uint64_t bytes=k.bits/8;
  // Retain full bounds/liveness/alignment checks and commit only the accessed
  // span. Use the existing based pointer, not a newly looked-up alias root.
  auto* home=value.home?value.home:s;
  if(write)(void)corbo_address_access(home,value.address,0,bytes,bytes);
  else (void)corbo_address_read(home,value.address,0,bytes,bytes);
  return value.data;
}
// These access scopes also cover local/result storage without imposing a
// function-wide restriction on reservations whose lifetimes can reuse bytes.
[[gnu::nonnull(1)]] inline uint64_t load_payload(const unsigned char* __restrict__ data,K k) noexcept {
  uint64_t bits=0; std::memcpy(&bits,data,k.bits/8); return bits;
}
[[gnu::nonnull(1)]] inline void store_payload(unsigned char* __restrict__ data,K k,uint64_t bits) noexcept {
  std::memcpy(data,&bits,k.bits/8);
}
inline uint64_t load(CorboStack* s,Ref value,K k) noexcept {
  if(!k.bits) return 0;
  if(!value.valid) fail("read of missing storage");
  if(value.immediate) return value.bits & mask(k.bits);
  return load_payload(payload(s,value,k),k);
}
inline void store(CorboStack* s,Ref destination,K k,uint64_t bits) noexcept {
  if(!k.bits) return;
  if(!destination.valid || destination.immediate) fail("write to missing or constant storage");
  if(k.bits) store_payload(payload(s,destination,k,true),k,bits);
}
struct Cell {uint64_t link,offset,size,align;};
inline void clear_cell(CorboStack* s,Ref parent,uint64_t link) noexcept {store(s,view(s,parent,link,8,8),K{64,0},0);corbo_component_clear(parent.home?parent.home:s,parent.address,link);}
inline Ref component(CorboStack* s,Ref parent,Cell c) noexcept {
  auto* home=parent.home?parent.home:s;
  auto operand=corbo_component_operand(home,parent.address,c.link,c.size,c.align);
  if(operand.is_constant)return constant(operand.constant);
  auto word=load(s,view(s,parent,c.link,8,8),K{64,0});Ref value;
  if(!word) {
    if(c.offset==UINT64_MAX)fail("unbound component");
    value=view(s,parent,c.offset,c.size,c.align);
  } else {
    auto binding=corbo_component_binding(home,parent.address,c.link,c.size,c.align);
    if(!binding.stack)binding=CorboBinding{home,corbo_address_import(home,word,c.size,c.align)};
    value=Ref{binding.address,0,false,true,reinterpret_cast<unsigned char*>(uintptr_t(word))};value.home=binding.stack;
  }
  value.definitive=corbo_component_disposition(home,parent.address,c.link)!=0;return value;
}
inline void bind_cell(CorboStack* s,Ref parent,Cell c,Ref value) noexcept {
  if(!value.valid)fail("component requires saved operand");
  auto* home=parent.home?parent.home:s;auto* source=value.home?value.home:s;
  if(value.immediate) {
    store(s,view(s,parent,c.link,8,8),K{64,0},0);
    corbo_component_operand_set(home,parent.address,c.link,CorboOperand{nullptr,{},value.bits,1,0});
    corbo_component_disposition_set(home,parent.address,c.link,0);return;
  }
  auto word=c.offset!=UINT64_MAX && value.data==parent.data+c.offset ? 0 : corbo_address_export(source,value.address);
  store(s,view(s,parent,c.link,8,8),K{64,0},word);
  corbo_component_binding_set(home,parent.address,c.link,CorboBinding{source,value.address});
  corbo_component_disposition_set(home,parent.address,c.link,value.definitive);
}
inline void set_evidence(CorboStack* s,Ref parent,uint64_t link,bool definitive) noexcept {
  corbo_component_disposition_set(parent.home?parent.home:s,parent.address,link,definitive);
}
// Native control metadata for a generated deferred activation. Language payload
// remains in saved bounded storage; this header owns no payload allocation.
struct DeferredControl {
  CorboTask task{};Ref frame{},output{},result{};
  CorboContext* current=nullptr;
  uint64_t pc=0,cancellation=0,allocation_context=0;
  CorboPoll status=CORBO_PENDING;
  bool started=false,taken=false;
};
inline DeferredControl* deferred_control(CorboStack*s,Ref frame) noexcept {
  auto word=load(s,view(s,frame,0,8,8),K{64,0});
  return reinterpret_cast<DeferredControl*>(uintptr_t(word));
}
inline void drop_deferred(CorboStack*s,Ref frame) noexcept {
  if(auto* control=deferred_control(s,frame))corbo_task_drop(control->task);
}
inline Ref backing(CorboStack* s,Ref descriptor,uint64_t size,uint64_t align) noexcept {
  auto* home=descriptor.home?descriptor.home:s;auto word=load(s,view(s,descriptor,0,8,8),K{64,0});
  auto binding=corbo_component_binding(home,descriptor.address,0,size,align);
  if(!binding.stack)binding=CorboBinding{home,corbo_address_import(home,word,size,align)};
  Ref value{binding.address,0,false,true,reinterpret_cast<unsigned char*>(uintptr_t(word))};value.home=binding.stack;return value;
}
inline void bind_backing(CorboStack* s,Ref descriptor,Ref data,uint64_t length) noexcept {
  auto* home=data.home?data.home:s;
  store(s,view(s,descriptor,0,8,8),K{64,0},corbo_address_export(home,data.address));
  store(s,view(s,descriptor,8,8,8),K{64,0},length);
  corbo_component_binding_set(descriptor.home?descriptor.home:s,descriptor.address,0,CorboBinding{home,data.address});
}
// [u8] has packed byte elements; its compiler ABI descriptor is two words:
// exported bounded initialized-data address and initialized byte count.
inline void initialize_bytes(CorboStack* s,Ref descriptor,Ref backing) noexcept {
  auto* home=backing.home?backing.home:s;auto alignment=corbo_address_info(home,backing.address).alignment;
  auto current=view(s,backing,0,0,alignment);
  bind_backing(s,descriptor,current,0);
  corbo_position_binding_set(descriptor.home?descriptor.home:s,descriptor.address,0,
      CorboPositionBinding{{current.home,current.address},{home,backing.address}});
}
// ABI publication after caller-proved construction. This updates initialized
// bounds and count together without clearing the original growth authority.
inline void commit_backing(CorboStack* s,Ref descriptor,CorboBinding prepared,
    uint64_t count,uint64_t stride) noexcept {
  if(!stride || count>UINT64_MAX/stride)fail("sequence extent overflow");
  auto* home=descriptor.home?descriptor.home:s;
  auto position=corbo_position_binding(home,descriptor.address,0);
  auto current=corbo_address_info(position.current.stack,position.current.address);
  auto cell=corbo_address_info(prepared.stack,prepared.address);
  auto previous=load(s,view(s,descriptor,8,8,8),K{64,0});
  if(previous>UINT64_MAX/stride || previous*stride!=current.size ||
      cell.size>UINT64_MAX-current.size || count*stride!=current.size+cell.size)
    fail("sequence initialized bounds mismatch");
  position=corbo_position_commit(home,descriptor.address,0,prepared);
  store(s,view(s,descriptor,0,8,8),K{64,0},corbo_address_export(position.current.stack,position.current.address));
  store(s,view(s,descriptor,8,8,8),K{64,0},count);
}
// A saved runtime binding becomes an ordinary checked Ref without touching its payload.
inline Ref binding_ref(CorboBinding binding) noexcept {
  auto info=corbo_address_info(binding.stack,binding.address);
  Ref value{binding.address,0,false,true,static_cast<unsigned char*>(corbo_address_pointer(binding.stack,binding.address,0,info.size,info.alignment))};
  value.home=binding.stack;return value;
}
inline uint64_t sequence_query(CorboStack* s,Ref descriptor,uint64_t stride,bool capacity) noexcept {
  auto length=load(s,view(s,descriptor,8,8,8),K{64,0});
  if(!capacity)return length;
  if(!stride)fail("invalid sequence stride");
  auto* home=descriptor.home?descriptor.home:s;
  auto position=corbo_position_binding(home,descriptor.address,0);
  auto permitted=position.growth_limit.stack?position.growth_limit:position.current;
  if(!permitted.stack)fail("missing sequence position binding");
  return corbo_address_info(permitted.stack,permitted.address).size/stride;
}
inline Ref sequence_cell(CorboStack* s,Ref descriptor,uint64_t index,uint64_t stride,uint64_t alignment) noexcept {
  auto length=load(s,view(s,descriptor,8,8,8),K{64,0});
  if(index>=length)fail("sequence index out of bounds");
  if(!stride || length>UINT64_MAX/stride)fail("sequence extent overflow");
  return view(s,backing(s,descriptor,length*stride,alignment),index*stride,stride,alignment);
}
inline uint64_t byte_index(CorboStack* s,Ref value,K k) noexcept {
  auto n=integer(k,load(s,value,k)); if(n<0)fail("negative byte range bound");return static_cast<uint64_t>(n);
}
inline Ref byte_range(CorboStack* s,Ref destination,Ref source,uint64_t start,uint64_t end) noexcept {
  auto length=load(s,view(s,source,8,8,8),K{64,0});
  if(start>end || end>length)fail("byte range out of bounds");
  auto data=backing(s,source,length,1);
  auto selected=view(s,data,start,end-start,1);
  bind_backing(s,destination,selected,end-start);
  return destination;
}
inline bool string_equal(CorboStack* s,Ref value,const unsigned char* bytes,uint64_t size) noexcept {
  auto length=load(s,view(s,value,8,8,8),K{64,0});if(length!=size)return false;
  auto data=backing(s,value,size,1);
  return !size || std::memcmp(corbo_address_read(data.home?data.home:s,data.address,0,size,1),bytes,size)==0;
}
using CallableEntry=Ref(*)(CorboStack*,Ref,Ref,Ref*,const Ref*,const bool*,uint64_t) noexcept;
inline Ref invoke_callable(CorboStack* s,Ref result,Ref descriptor,Ref* arguments,const Ref* attached,const bool* ownership,uint64_t allocation_context) noexcept {
  auto word=load(s,view(s,descriptor,0,8,8),K{64,0});
  auto entry=reinterpret_cast<CallableEntry>(static_cast<uintptr_t>(word));
  return entry(s,result,descriptor,arguments,attached,ownership,allocation_context);
}
enum class Op { neg,inv,not_,add,sub,mul,div,rem,shl,shr,and_,or_,xor_,eq,ne,lt,le,gt,ge,logical };
template<class T> inline T decode(uint64_t bits) noexcept { T v; std::memcpy(&v,&bits,sizeof(T));return v; }
template<class T> inline uint64_t encode(T v) noexcept { if(!std::isfinite(v))fail("non-finite floating result");uint64_t bits=0;std::memcpy(&bits,&v,sizeof(T));return bits; }
template<class T> inline uint64_t floating(Op op,uint64_t left,uint64_t right) noexcept {
  T a=decode<T>(left),b=decode<T>(right);
  switch(op) {
  case Op::eq:return a==b;case Op::ne:return a!=b;case Op::lt:return a<b;case Op::le:return a<=b;case Op::gt:return a>b;case Op::ge:return a>=b;
  case Op::add:return encode<T>(a+b);case Op::sub:return encode<T>(a-b);case Op::mul:return encode<T>(a*b);
  case Op::div:if(b==T(0))fail("division by zero");return encode<T>(a/b);
  default:fail("invalid floating operation");
  }
}
inline uint64_t unary(Op op,K k,uint64_t bits) noexcept {
  if(op==Op::not_)return !bits;
  if(op==Op::inv)return (~bits)&mask(k.bits);
  if(op==Op::neg) {
    if(k.tag==2)return k.bits==32 ? encode<float>(-decode<float>(bits)) : encode<double>(-decode<double>(bits));
    return checked(k,-integer(k,bits));
  }
  fail("invalid unary operation");
}
inline uint64_t binary(Op op,K l,K r,uint64_t left,uint64_t right) noexcept {
  if(l.tag==2)return l.bits==32 ? floating<float>(op,left,right) : floating<double>(op,left,right);
  I a=integer(l,left),b=integer(r,right);
  switch(op) {
  case Op::eq:return a==b;case Op::ne:return a!=b;case Op::lt:return a<b;case Op::le:return a<=b;case Op::gt:return a>b;case Op::ge:return a>=b;
  case Op::and_:return (left&right)&mask(l.bits);case Op::or_:return (left|right)&mask(l.bits);case Op::xor_:return (left^right)&mask(l.bits);
  case Op::add: return checked(l,a+b);
  case Op::sub: return checked(l,a-b);
  case Op::mul:
    if(l.tag!=1) { W v=W(a)*W(b);if(v>W(mask(l.bits)))fail("integer overflow");return static_cast<uint64_t>(v); }
    return checked(l,a*b);
  case Op::div:case Op::rem:
    if(!b)fail("division by zero");
    if(l.tag==1 && a==-(I(1)<<(l.bits-1)) && b==-1)fail("integer overflow");
    return checked(l,op==Op::div ? a/b : a%b);
  case Op::shl:case Op::shr:
    if(b<0 || b>=I(l.bits))fail("invalid shift count");
    if(op==Op::shl)return checked(l,a*(I(1)<<static_cast<unsigned>(b)));
    return checked(l,a>=0 ? a>>static_cast<unsigned>(b) : -1-((-1-a)>>static_cast<unsigned>(b)));
  default:fail("invalid scalar operation");
  }
}
} // namespace corbo_generated
