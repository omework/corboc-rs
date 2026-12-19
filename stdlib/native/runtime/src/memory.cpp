#include "internal.hpp"
struct Slot {
  uint64_t start, end, usable, rewind, pins;
  bool live;
  const uint8_t* external = nullptr;
};
struct View {
  uint64_t slot, start, size, alignment;
};
struct CorboStack {
  std::mutex lock;
  uint8_t *base;
  uint64_t id, capacity, mapped, page, cursor = 0, committed = 0;
  std::unordered_map<uint64_t, Slot> slots;
  std::unordered_map<uint64_t, View> views;
  std::vector<uint64_t> order;
  std::map<std::pair<uint64_t,uint64_t>,bool> dispositions;
  std::map<std::pair<uint64_t,uint64_t>,CorboOperand> bindings;
  // Current bounds use the ordinary binding table; only original growth
  // authority is additional metadata, never another mutable copy of current.
  std::map<std::pair<uint64_t,uint64_t>,CorboBinding> growth_limits;
  std::vector<std::pair<uint64_t, uint64_t>> marks;
  /* Sparse, coalesced accessible page ranges. Never a bitmap of virtual
   * capacity. */
  std::map<uint64_t, uint64_t> pages;
  std::map<std::tuple<uint64_t, uint64_t, uint64_t>, CorboAddress> links;
};
namespace {
using namespace corbo;
CorboStack* static_storage() {
  static CorboStack* storage=[] {auto* s=new CorboStack{};s->id=identity();return s;}();
  return storage;
}
CorboStack* storage(CorboStack* s,CorboAddress a) {
  auto* literals=static_storage();return a.stack==literals->id?literals:s;
}
const uint8_t* base(CorboStack* s,CorboAddress a) {
  auto &slot=s->slots.at(a.slot);return slot.external?slot.external:s->base;
}
View &view(CorboStack *s, CorboAddress a) {
  if (!s || a.stack != s->id)
    fail("foreign datastack address");
  auto v = s->views.find(a.view);
  if (v == s->views.end() || v->second.slot != a.slot)
    fail("unknown address view");
  auto slot = s->slots.find(a.slot);
  if (slot == s->slots.end() || !slot->second.live)
    fail("dead allocation");
  return v->second;
}
uint64_t check(CorboStack *s, CorboAddress a, uint64_t offset, uint64_t size,
               uint64_t alignment) {
  auto &v = view(s, a);
  if (add(offset, size) > v.size)
    fail("address out of bounds");
  auto at = add(v.start, offset);
  if (!power2(alignment) || (uintptr_t(base(s,a)) + at) % alignment)
    fail("misaligned address");
  return at;
}
void committed(CorboStack *s, uint64_t start, uint64_t end) {
  if (start == end)
    return;
  uint64_t lo = start & ~(s->page - 1), hi = aligned(end, s->page), at = lo;
  auto it = s->pages.lower_bound(lo);
  if (it != s->pages.begin()) {
    auto previous = std::prev(it);
    if (previous->second >= lo)
      it = previous;
  }
  std::vector<std::pair<uint64_t, uint64_t>> gaps;
  for (auto scan = it; scan != s->pages.end() && scan->first <= hi; ++scan) {
    if (scan->first > at)
      gaps.push_back({at, std::min(scan->first, hi)});
    at = std::max(at, scan->second);
    if (at >= hi)
      break;
  }
  if (at < hi)
    gaps.push_back({at, hi});
  for (auto gap : gaps) {
    commit(s->base, gap.first, gap.second - gap.first);
    s->committed = add(s->committed, gap.second - gap.first);
  }
  while (it != s->pages.end() && it->first <= hi) {
    lo = std::min(lo, it->first);
    hi = std::max(hi, it->second);
    it = s->pages.erase(it);
  }
  s->pages.emplace(lo, hi);
}
uint64_t decommitted(CorboStack *s, uint64_t start, uint64_t end) {
  auto lo = aligned(start, s->page), hi = end & ~(s->page - 1);
  if (lo >= hi)
    return 0;
  uint64_t bytes = 0;
  std::vector<std::pair<uint64_t, uint64_t>> keep;
  auto it = s->pages.lower_bound(lo);
  if (it != s->pages.begin())
    --it;
  while (it != s->pages.end() && it->first < hi) {
    auto a = it->first, b = it->second;
    if (b <= lo) {
      ++it;
      continue;
    }
    auto x = std::max(a, lo), y = std::min(b, hi);
    decommit(s->base, x, y - x);
    bytes = add(bytes, y - x);
    if (a < x)
      keep.push_back({a, x});
    if (y < b)
      keep.push_back({y, b});
    it = s->pages.erase(it);
  }
  for (auto range : keep)
    s->pages.emplace(range);
  s->committed -= bytes;
  return bytes;
}
} // namespace
extern "C" uint32_t corbo_runtime_abi_version() noexcept try {
  return CORBO_RUNTIME_ABI_VERSION;
} catch (...) {
  corbo::fail("native runtime exception");
}
extern "C" CorboStack *corbo_stack_open(uint64_t capacity) noexcept try {
  auto s = new CorboStack{};
  s->id = corbo::identity();
  s->page = corbo::page_size();
  s->capacity = capacity ? capacity : corbo::default_capacity();
  s->mapped = corbo::add(corbo::aligned(s->capacity, s->page),
                         s->page); /* final OS guard */
  s->base = corbo::map(s->mapped);
  return s;
} catch (...) {
  corbo::fail("native runtime exception");
}
extern "C" void corbo_stack_close(CorboStack *s) noexcept try {
  if (!s)
    return;
  {
    std::lock_guard<std::mutex> guard(s->lock);
    for (auto &slot : s->slots)
      if (slot.second.live)
        corbo::fail("closing live datastack");
    corbo::unmap(s->base, s->mapped);
  }
  delete s;
} catch (...) {
  corbo::fail("native runtime exception");
}
extern "C" CorboAddress corbo_stack_reserve(CorboStack *s, uint64_t size,
                                            uint64_t alignment,
                                            uint64_t tail) noexcept try {
  if (!s)
    corbo::fail("null datastack");
  std::lock_guard<std::mutex> guard(s->lock);
  auto absolute =
      corbo::aligned(corbo::add(uintptr_t(s->base), s->cursor), alignment);
  auto start = absolute - uintptr_t(s->base), usable = corbo::add(start, size);
  auto end = corbo::add(start, std::max(uint64_t(1), corbo::add(size, tail)));
  if (end > s->capacity)
    corbo::fail("datastack capacity exceeded");
  if (tail)
    decommitted(s, usable, end);
  auto slot = corbo::identity(), v = corbo::identity();
  s->slots.emplace(slot, Slot{start, end, usable, s->cursor, 0, true});
  s->views.emplace(v, View{slot, start, size, alignment});
  s->order.push_back(slot);
  s->cursor = end;
  return {s->id, slot, v};
} catch (...) {
  corbo::fail("native runtime exception");
}
extern "C" CorboAddress corbo_address_derive(CorboStack *s, CorboAddress a,
                                             uint64_t offset, uint64_t size,
                                             uint64_t alignment) noexcept try {
  s=storage(s,a);
  std::lock_guard<std::mutex> guard(s->lock);
  auto at = check(s, a, offset, size, alignment), v = corbo::identity();
  s->views.emplace(v, View{a.slot, at, size, alignment});
  return {s->id, a.slot, v};
} catch (...) {
  corbo::fail("native runtime exception");
}
extern "C" CorboAddressInfo corbo_address_info(CorboStack *s,
                                               CorboAddress a) noexcept try {
  s=storage(s,a);
  std::lock_guard<std::mutex> guard(s->lock);
  auto &v = view(s, a);
  return {v.start, v.size, v.alignment};
} catch (...) {
  corbo::fail("native runtime exception");
}
extern "C" void corbo_address_check(CorboStack *s, CorboAddress a,
                                    uint64_t offset, uint64_t size,
                                    uint64_t alignment) noexcept try {
  s=storage(s,a);
  std::lock_guard<std::mutex> guard(s->lock);
  check(s, a, offset, size, alignment);
} catch (...) {
  corbo::fail("native runtime exception");
}
extern "C" void *corbo_address_access(CorboStack *s, CorboAddress a,
                                      uint64_t offset, uint64_t size,
                                      uint64_t alignment) noexcept try {
  s=storage(s,a);
  std::lock_guard<std::mutex> guard(s->lock);
  auto at = check(s, a, offset, size, alignment);
  if(s->slots.at(a.slot).external)corbo::fail("write access to immutable static storage");
  committed(s, at, corbo::add(at, size));
  return s->base + at;
} catch (...) {
  corbo::fail("native runtime exception");
}
extern "C" void *corbo_address_pointer(CorboStack *s, CorboAddress a,
                                       uint64_t offset, uint64_t size,
                                       uint64_t alignment) noexcept try {
  s=storage(s,a);
  std::lock_guard<std::mutex> guard(s->lock);
  auto at=check(s,a,offset,size,alignment);
  return const_cast<uint8_t*>(base(s,a)+at);
} catch (...) {
  corbo::fail("native runtime exception");
}
extern "C" uint64_t corbo_address_export(CorboStack *s, CorboAddress a) noexcept
    try {
  s=storage(s,a);
  std::lock_guard<std::mutex> guard(s->lock);
  auto v = view(s, a);
  auto word = uint64_t(uintptr_t(base(s,a) + v.start));
  s->links[{word, v.size, v.alignment}] = a;
  return word;
} catch (...) {
  corbo::fail("native runtime exception");
}
extern "C" CorboAddress corbo_address_import(CorboStack *s, uint64_t word,
                                             uint64_t size,uint64_t alignment) noexcept try {
  CorboAddress result{};
  {
    std::lock_guard<std::mutex> guard(s->lock);
    auto it=s->links.find({word,size,alignment});
    if(it!=s->links.end())result=it->second;
  }
  if(!result.stack) {
    auto* literals=static_storage();std::lock_guard<std::mutex> guard(literals->lock);
    auto it=literals->links.find({word,size,alignment});
    if(it==literals->links.end())corbo::fail("unknown bounded component link");
    result=it->second;
  }
  corbo_address_check(s,result,0,size,alignment);return result;
} catch (...) {corbo::fail("native runtime exception");}
extern "C" CorboAddress corbo_address_static(const void* data,uint64_t size,uint64_t alignment) noexcept try {
  using namespace corbo;
  if(!data || !power2(alignment) || uintptr_t(data)%alignment)fail("invalid static address");
  (void)add(uint64_t(uintptr_t(data)),size);
  auto* s=static_storage();std::lock_guard<std::mutex> guard(s->lock);
  auto key=std::make_tuple(uint64_t(uintptr_t(data)),size,alignment);
  auto previous=s->links.find(key);if(previous!=s->links.end())return previous->second;
  auto slot=identity(),v=identity();
  s->slots.emplace(slot,Slot{0,size,size,0,0,true,static_cast<const uint8_t*>(data)});
  s->views.emplace(v,View{slot,0,size,alignment});
  CorboAddress address{s->id,slot,v};s->links.emplace(key,address);return address;
} catch (...) {corbo::fail("native runtime exception");}
extern "C" const void* corbo_address_read(CorboStack* s,CorboAddress a,uint64_t offset,uint64_t size,uint64_t alignment) noexcept try {
  s=storage(s,a);std::lock_guard<std::mutex> guard(s->lock);
  auto at=check(s,a,offset,size,alignment);
  if(!s->slots.at(a.slot).external)committed(s,at,corbo::add(at,size));
  return base(s,a)+at;
} catch (...) {corbo::fail("native runtime exception");}

extern "C" void corbo_component_operand_set(CorboStack* s,CorboAddress a,uint64_t link,CorboOperand source) noexcept try {
  if(source.is_constant) {
    if(source.stack || source.address.stack || source.address.slot || source.address.view || source.definitive)corbo::fail("invalid constant operand");
  } else {
    source.stack=storage(source.stack,source.address);
    corbo_address_check(source.stack,source.address,0,0,1);
  }
  s=storage(s,a);std::lock_guard<std::mutex> guard(s->lock);auto at=check(s,a,link,8,8);
  if(s->slots.at(a.slot).external)corbo::fail("static binding mutation");
  s->bindings[{a.slot,at}]=source;
  s->growth_limits.erase({a.slot,at});
} catch (...) {corbo::fail("native runtime exception");}
extern "C" CorboOperand corbo_component_operand(CorboStack* s,CorboAddress a,uint64_t link,uint64_t size,uint64_t alignment) noexcept try {
  s=storage(s,a);CorboOperand result{};
  {std::lock_guard<std::mutex> guard(s->lock);auto at=check(s,a,link,8,8);auto found=s->bindings.find({a.slot,at});if(found!=s->bindings.end())result=found->second;}
  if(result.stack)corbo_address_check(result.stack,result.address,0,size,alignment);
  return result;
} catch (...) {corbo::fail("native runtime exception");}
extern "C" void corbo_component_binding_set(CorboStack* s,CorboAddress a,uint64_t link,CorboBinding source) noexcept {
  corbo_component_operand_set(s,a,link,CorboOperand{source.stack,source.address,0,0,0});
}
extern "C" CorboBinding corbo_component_binding(CorboStack* s,CorboAddress a,uint64_t link,uint64_t size,uint64_t alignment) noexcept {
  auto value=corbo_component_operand(s,a,link,size,alignment);return {value.stack,value.address};
}
extern "C" void corbo_component_clear(CorboStack* s,CorboAddress a,uint64_t link) noexcept try {
  s=storage(s,a);std::lock_guard<std::mutex> guard(s->lock);auto at=check(s,a,link,8,8);
  if(s->slots.at(a.slot).external)corbo::fail("static component mutation");
  s->dispositions.erase({a.slot,at});s->bindings.erase({a.slot,at});s->growth_limits.erase({a.slot,at});
} catch (...) {corbo::fail("native runtime exception");}
extern "C" void corbo_component_disposition_set(CorboStack* s,CorboAddress a,uint64_t link,uint32_t definitive) noexcept try {
  s=storage(s,a);std::lock_guard<std::mutex> guard(s->lock);
  auto offset=check(s,a,link,8,8);
  if(s->slots.at(a.slot).external)corbo::fail("static disposition mutation");
  s->dispositions[{a.slot,offset}]=definitive!=0;
} catch (...) {corbo::fail("native runtime exception");}
extern "C" uint32_t corbo_component_disposition(CorboStack* s,CorboAddress a,uint64_t link) noexcept try {
  s=storage(s,a);std::lock_guard<std::mutex> guard(s->lock);
  auto offset=check(s,a,link,8,8);auto found=s->dispositions.find({a.slot,offset});
  return found==s->dispositions.end()?1:found->second;
} catch (...) {corbo::fail("native runtime exception");}
namespace corbo {
void *pointer(CorboStack *s, CorboAddress a) {
  return corbo_address_pointer(s, a, 0, 0, 1);
}
} // namespace corbo
extern "C" void corbo_address_pin(CorboStack *s, CorboAddress a) noexcept try {
  s=storage(s,a);
  std::lock_guard<std::mutex> guard(s->lock);
  view(s, a);
  auto &pins = s->slots.at(a.slot).pins;
  pins = corbo::add(pins, 1);
} catch (...) {
  corbo::fail("native runtime exception");
}
extern "C" void corbo_address_unpin(CorboStack *s, CorboAddress a) noexcept
    try {
  s=storage(s,a);
  std::lock_guard<std::mutex> guard(s->lock);
  view(s, a);
  auto &pins = s->slots.at(a.slot).pins;
  if (!pins)
    corbo::fail("unbalanced address unpin");
  --pins;
} catch (...) {
  corbo::fail("native runtime exception");
}
extern "C" void corbo_stack_release(CorboStack *s, CorboAddress a) noexcept
    try {
  std::lock_guard<std::mutex> guard(s->lock);
  auto &v = view(s, a);
  auto &slot = s->slots.at(a.slot);
  if(slot.external)corbo::fail("release of immutable static storage");
  if (v.start != slot.start || v.size != slot.usable - slot.start)
    corbo::fail("release requires whole reservation");
  if (slot.pins)
    corbo::fail("release of pinned storage");
  slot.live = false;
  auto disposition=s->dispositions.lower_bound({a.slot,0});
  while(disposition!=s->dispositions.end() && disposition->first.first==a.slot)disposition=s->dispositions.erase(disposition);
  auto binding=s->bindings.lower_bound({a.slot,0});
  while(binding!=s->bindings.end() && binding->first.first==a.slot)binding=s->bindings.erase(binding);
  auto growth=s->growth_limits.lower_bound({a.slot,0});
  while(growth!=s->growth_limits.end() && growth->first.first==a.slot)growth=s->growth_limits.erase(growth);
  while (!s->order.empty() && !s->slots.at(s->order.back()).live) {
    auto id = s->order.back();
    auto rewind = s->slots.at(id).rewind;
    if (!s->marks.empty() && rewind < s->marks.back().second)
      break;
    s->cursor = rewind;
    s->order.pop_back();
    s->slots.erase(id);
  }
  for (auto it = s->views.begin(); it != s->views.end();) {
    if (it->second.slot == a.slot)
      it = s->views.erase(it);
    else
      ++it;
  }
} catch (...) {
  corbo::fail("native runtime exception");
}
extern "C" CorboMark corbo_stack_mark(CorboStack *s) noexcept try {
  std::lock_guard<std::mutex> guard(s->lock);
  auto id = corbo::identity();
  s->marks.push_back({id, s->cursor});
  return {s->id, id};
} catch (...) {
  corbo::fail("native runtime exception");
}
extern "C" void corbo_stack_reset(CorboStack *s, CorboMark mark) noexcept try {
  std::lock_guard<std::mutex> guard(s->lock);
  if (mark.stack != s->id || s->marks.empty() ||
      s->marks.back().first != mark.id)
    corbo::fail("foreign or out-of-order mark");
  auto at = s->marks.back().second;
  if (at > s->cursor)
    corbo::fail("forward cursor reset");
  for (auto &entry : s->slots)
    if (entry.second.live && entry.second.end > at)
      corbo::fail("reset across live storage");
  s->order.erase(std::remove_if(s->order.begin(), s->order.end(),
                                [&](uint64_t id) {
                                  if (s->slots.at(id).start >= at) {
                                    s->slots.erase(id);
                                    return true;
                                  }
                                  return false;
                                }),
                 s->order.end());
  s->cursor = at;
  s->marks.pop_back();
} catch (...) {
  corbo::fail("native runtime exception");
}
extern "C" uint64_t corbo_stack_reclaim(CorboStack *s) noexcept try {
  std::lock_guard<std::mutex> guard(s->lock);
  auto at = s->cursor;
  for (auto &entry : s->slots)
    if (entry.second.live)
      at = std::max(at, entry.second.end);
  return decommitted(s, at, s->mapped - s->page);
} catch (...) {
  corbo::fail("native runtime exception");
}
extern "C" CorboStackInfo corbo_stack_info(CorboStack *s) noexcept try {
  std::lock_guard<std::mutex> guard(s->lock);
  uint64_t live = 0;
  for (auto &entry : s->slots)
    live += entry.second.live;
  return {s->capacity, s->cursor, s->page, s->committed, live};
} catch (...) {
  corbo::fail("native runtime exception");
}

extern "C" CorboBinding corbo_address_binding(CorboStack* s,CorboAddress a) noexcept try {
  s=storage(s,a);std::lock_guard<std::mutex> guard(s->lock);view(s,a);return {s,a};
} catch (...) {corbo::fail("native runtime exception");}

namespace {
bool absent(CorboBinding value) {
  return !value.stack && !value.address.stack && !value.address.slot && !value.address.view;
}
bool same(CorboBinding a, CorboBinding b) {
  return a.stack==b.stack && a.address.stack==b.address.stack &&
      a.address.slot==b.address.slot && a.address.view==b.address.view;
}
CorboPositionBinding checked_position(CorboPositionBinding value) {
  value.current=corbo_address_binding(value.current.stack,value.current.address);
  if(absent(value.growth_limit))return value;
  value.growth_limit=corbo_address_binding(value.growth_limit.stack,value.growth_limit.address);
  auto c=corbo_address_info(value.current.stack,value.current.address);
  auto g=corbo_address_info(value.growth_limit.stack,value.growth_limit.address);
  if(value.current.stack!=value.growth_limit.stack ||
      value.current.address.slot!=value.growth_limit.address.slot ||
      c.offset!=g.offset || c.size>g.size)fail("position bounds do not match growth limit");
  {
    std::lock_guard<std::mutex> guard(value.growth_limit.stack->lock);
    if(value.growth_limit.stack->slots.at(value.growth_limit.address.slot).external)
      fail("immutable position growth limit");
  }
  return value;
}
}

extern "C" void corbo_position_binding_set(CorboStack* s,CorboAddress holder,
    uint64_t link,CorboPositionBinding value) noexcept try {
  value=checked_position(value);
  s=storage(s,holder);std::lock_guard<std::mutex> guard(s->lock);
  auto at=check(s,holder,link,8,8);
  if(s->slots.at(holder.slot).external)fail("static position mutation");
  s->bindings[{holder.slot,at}]=CorboOperand{value.current.stack,value.current.address,0,0,0};
  if(absent(value.growth_limit))s->growth_limits.erase({holder.slot,at});
  else s->growth_limits[{holder.slot,at}]=value.growth_limit;
} catch (...) {corbo::fail("native runtime exception");}

extern "C" CorboPositionBinding corbo_position_binding(CorboStack* s,
    CorboAddress holder,uint64_t link) noexcept try {
  s=storage(s,holder);CorboPositionBinding result{};
  {
    std::lock_guard<std::mutex> guard(s->lock);auto at=check(s,holder,link,8,8);
    auto current=s->bindings.find({holder.slot,at});
    if(current==s->bindings.end() || current->second.is_constant)return {};
    result.current=CorboBinding{current->second.stack,current->second.address};
    auto growth=s->growth_limits.find({holder.slot,at});
    if(growth!=s->growth_limits.end())result.growth_limit=growth->second;
  }
  return checked_position(result);
} catch (...) {corbo::fail("native runtime exception");}

extern "C" CorboBinding corbo_position_prepare(CorboStack* s,CorboAddress holder,
    uint64_t link,uint64_t size,uint64_t alignment) noexcept try {
  auto position=corbo_position_binding(s,holder,link);
  if(absent(position.growth_limit))fail("position has no growth authority");
  if(!size)fail("empty position extension");
  auto current=corbo_address_info(position.current.stack,position.current.address);
  auto limit=corbo_address_info(position.growth_limit.stack,position.growth_limit.address);
  if(add(current.size,size)>limit.size)fail("region capacity exceeded");
  return {position.growth_limit.stack,corbo_address_derive(position.growth_limit.stack,
      position.growth_limit.address,current.size,size,alignment)};
} catch (...) {corbo::fail("native runtime exception");}

extern "C" CorboPositionBinding corbo_position_commit(CorboStack* s,
    CorboAddress holder,uint64_t link,CorboBinding prepared) noexcept try {
  auto position=corbo_position_binding(s,holder,link);
  if(absent(position.growth_limit))fail("position has no growth authority");
  prepared=corbo_address_binding(prepared.stack,prepared.address);
  auto c=corbo_address_info(position.current.stack,position.current.address);
  auto n=corbo_address_info(prepared.stack,prepared.address);
  auto g=corbo_address_info(position.growth_limit.stack,position.growth_limit.address);
  if(prepared.stack!=position.current.stack || prepared.address.slot!=position.current.address.slot ||
      n.offset!=add(c.offset,c.size) || !n.size || add(c.size,n.size)>g.size)
    fail("invalid prepared position extension");
  auto next=CorboBinding{position.growth_limit.stack,corbo_address_derive(position.growth_limit.stack,
      position.growth_limit.address,0,add(c.size,n.size),c.alignment)};
  s=storage(s,holder);
  {
    std::lock_guard<std::mutex> guard(s->lock);auto at=check(s,holder,link,8,8);
    auto current=s->bindings.find({holder.slot,at});auto growth=s->growth_limits.find({holder.slot,at});
    if(current==s->bindings.end() || current->second.is_constant || growth==s->growth_limits.end() ||
        !same(CorboBinding{current->second.stack,current->second.address},position.current) ||
        !same(growth->second,position.growth_limit))fail("position changed before commit");
    current->second=CorboOperand{next.stack,next.address,0,0,0};
  }
  return {next,position.growth_limit};
} catch (...) {corbo::fail("native runtime exception");}
