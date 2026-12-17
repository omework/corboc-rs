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
struct Ref { CorboAddress address{}; uint64_t bits=0; bool immediate=false; bool valid=false; };
[[noreturn]] inline void fail(const char* reason) {
  std::fprintf(stderr,"corbo backend: %s\n",reason); std::abort();
}
inline Ref constant(uint64_t bits) { return Ref{{},bits,true,true}; }
inline uint64_t mask(unsigned bits) { return bits==64 ? UINT64_MAX : ((uint64_t(1)<<bits)-1); }
inline I integer(K k,uint64_t v) {
  v &= mask(k.bits);
  return k.tag==1 && (v & (uint64_t(1)<<(k.bits-1))) ? I(v)-(I(1)<<k.bits) : I(v);
}
inline uint64_t checked(K k,I v) {
  I lo=k.tag==1 ? -(I(1)<<(k.bits-1)) : 0;
  I hi=k.tag==1 ? (I(1)<<(k.bits-1))-1 : (I(1)<<k.bits)-1;
  if(v<lo || v>hi) fail("integer overflow");
  return static_cast<uint64_t>(v)&mask(k.bits);
}
inline Ref view(CorboStack* s,Ref parent,uint64_t offset,uint64_t size,uint64_t align) {
  if(!parent.valid || parent.immediate) fail("missing caller result storage");
  return Ref{corbo_address_derive(s,parent.address,offset,size,align),0,false,true};
}
inline void reserve(CorboStack* s,Ref& target,uint64_t size,uint64_t align,uint64_t tail) {
  if(target.valid) fail("overlapping dynamic allocation at one static site");
  target=Ref{corbo_stack_reserve(s,size,align,tail),0,false,true};
}
inline void release(CorboStack* s,Ref& target) {
  if(target.valid) { if(target.immediate) fail("releasing a constant"); corbo_stack_release(s,target.address); target=Ref{}; }
}
inline uint64_t load(CorboStack* s,Ref value,K k) {
  if(!k.bits) return 0;
  if(!value.valid) fail("read of missing storage");
  if(value.immediate) return value.bits & mask(k.bits);
  uint64_t bits=0;
  std::memcpy(&bits,corbo_address_access(s,value.address,0,k.bits/8,k.bits/8),k.bits/8);
  return bits;
}
inline void store(CorboStack* s,Ref destination,K k,uint64_t bits) {
  if(!destination.valid || destination.immediate) fail("write to missing or constant storage");
  if(k.bits) std::memcpy(corbo_address_access(s,destination.address,0,k.bits/8,k.bits/8),&bits,k.bits/8);
}
enum class Op { neg,inv,not_,add,sub,mul,div,rem,shl,shr,and_,or_,xor_,eq,ne,lt,le,gt,ge,logical };
template<class T> inline T decode(uint64_t bits) { T v; std::memcpy(&v,&bits,sizeof(T));return v; }
template<class T> inline uint64_t encode(T v) { if(!std::isfinite(v))fail("non-finite floating result");uint64_t bits=0;std::memcpy(&bits,&v,sizeof(T));return bits; }
template<class T> inline uint64_t floating(Op op,uint64_t left,uint64_t right) {
  T a=decode<T>(left),b=decode<T>(right);
  switch(op) {
  case Op::eq:return a==b;case Op::ne:return a!=b;case Op::lt:return a<b;case Op::le:return a<=b;case Op::gt:return a>b;case Op::ge:return a>=b;
  case Op::add:return encode<T>(a+b);case Op::sub:return encode<T>(a-b);case Op::mul:return encode<T>(a*b);
  case Op::div:if(b==T(0))fail("division by zero");return encode<T>(a/b);
  default:fail("invalid floating operation");
  }
}
inline uint64_t unary(Op op,K k,uint64_t bits) {
  if(op==Op::not_)return !bits;
  if(op==Op::inv)return (~bits)&mask(k.bits);
  if(op==Op::neg) {
    if(k.tag==2)return k.bits==32 ? encode<float>(-decode<float>(bits)) : encode<double>(-decode<double>(bits));
    return checked(k,-integer(k,bits));
  }
  fail("invalid unary operation");
}
inline uint64_t binary(Op op,K l,K r,uint64_t left,uint64_t right) {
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
