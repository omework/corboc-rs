#include <corbo/runtime.h>
#include <cmath>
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
  Ref result{corbo_address_derive(s,parent.address,offset,size,align),0,false,true};
  result.data=parent.data+offset;
  return result;
}
inline void reserve(CorboStack* s,Ref& target,uint64_t size,uint64_t align,uint64_t tail) noexcept {
  if(target.valid) fail("overlapping dynamic allocation at one static site");
  auto address=corbo_stack_reserve(s,size,align,tail);
  target=Ref{address,0,false,true,static_cast<unsigned char*>(corbo_address_pointer(s,address,0,size,align))};
}
inline void release(CorboStack* s,Ref& target) noexcept {
  if(target.valid) { if(target.immediate) fail("releasing a constant"); corbo_stack_release(s,target.address); target=Ref{}; }
}
// A virtual pointer exists before backing. Binding and argument preparation do
// not read storage or commit pages. Immediate operands use their native bits,
// without creating a language ownership position or a datastack reservation.
[[gnu::returns_nonnull]] inline unsigned char* argument_payload(Ref& value) noexcept {
  return value.immediate ? reinterpret_cast<unsigned char*>(&value.bits) : value.data;
}
[[gnu::returns_nonnull]] inline unsigned char* payload(CorboStack* s,Ref value,K k) noexcept {
  if(!value.valid || value.immediate || !k.bits) fail("missing ordinary payload");
  const uint64_t bytes=k.bits/8;
  // Retain full bounds/liveness/alignment checks and commit only the accessed
  // span. Use the existing based pointer, not a newly looked-up alias root.
  (void)corbo_address_access(s,value.address,0,bytes,bytes);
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
  if(k.bits) store_payload(payload(s,destination,k),k,bits);
}
struct Cell {uint64_t link,offset,size,align;};
inline void clear_cell(CorboStack* s,Ref parent,uint64_t link) noexcept {store(s,view(s,parent,link,8,8),K{64,0},0);}
inline Ref component(CorboStack* s,Ref parent,Cell c) noexcept {
  auto word=load(s,view(s,parent,c.link,8,8),K{64,0});
  if(!word) {
    if(c.offset==UINT64_MAX)fail("unbound component");
    return view(s,parent,c.offset,c.size,c.align);
  }
  return Ref{corbo_address_import(s,word,c.size,c.align),0,false,true,reinterpret_cast<unsigned char*>(uintptr_t(word))};
}
inline void bind_cell(CorboStack* s,Ref parent,Cell c,Ref value) noexcept {
  if(!c.size && c.offset!=UINT64_MAX) {clear_cell(s,parent,c.link);return;}
  if(!value.valid || value.immediate)fail("component requires saved materialized storage");
  auto word=c.offset!=UINT64_MAX && value.data==parent.data+c.offset ? 0 : corbo_address_export(s,value.address);
  store(s,view(s,parent,c.link,8,8),K{64,0},word);
}
// [u8] has packed byte elements; its compiler ABI descriptor is two words:
// exported bounded initialized-data address and initialized byte count.
inline void initialize_bytes(CorboStack* s,Ref descriptor,Ref backing) noexcept {
  auto empty=corbo_address_derive(s,backing.address,0,0,1);
  store(s,view(s,descriptor,0,8,8),K{64,0},corbo_address_export(s,empty));
  store(s,view(s,descriptor,8,8,8),K{64,0},0);
}
inline uint64_t byte_index(CorboStack* s,Ref value,K k) noexcept {
  auto n=integer(k,load(s,value,k)); if(n<0)fail("negative byte range bound");return static_cast<uint64_t>(n);
}
inline Ref byte_range(CorboStack* s,Ref destination,Ref source,uint64_t start,uint64_t end) noexcept {
  auto length=load(s,view(s,source,8,8,8),K{64,0});
  if(start>end || end>length)fail("byte range out of bounds");
  auto word=load(s,view(s,source,0,8,8),K{64,0});
  auto backing=corbo_address_import(s,word,length,1);
  auto selected=corbo_address_derive(s,backing,start,end-start,1);
  store(s,view(s,destination,0,8,8),K{64,0},corbo_address_export(s,selected));
  store(s,view(s,destination,8,8,8),K{64,0},end-start);
  return destination;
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
