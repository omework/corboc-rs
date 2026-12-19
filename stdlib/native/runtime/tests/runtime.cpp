#include "corbo/runtime.h"
#define CHECK(condition)                                                       \
  do {                                                                         \
    if (!(condition)) {                                                        \
      std::fprintf(stderr, "test failed: %s (%s:%d)\n", #condition, __FILE__,  \
                   __LINE__);                                                  \
      std::abort();                                                            \
    }                                                                          \
  } while (false)
#include <atomic>
#include <chrono>
#include <condition_variable>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <deque>
#include <mutex>
#include <new>
#include <thread>
#include <vector>
#ifndef _WIN32
#include <sys/resource.h>
#endif
using namespace std::chrono_literals;
static CorboRuntimeConfig config(uint32_t workers = 2) {
  return {CORBO_RUNTIME_ABI_VERSION, workers, 1u << 20};
}
static void memory() {
  auto s = corbo_stack_open(1u << 24);
  auto page = corbo_stack_info(s).page_size;
  CHECK(corbo_stack_info(s).committed_bytes == 0);
  auto mark = corbo_stack_mark(s);
  auto a = corbo_stack_reserve(s, 32, 8, 0);
  auto gap = corbo_stack_reserve(s, 4 * page, page, page);
  auto b = corbo_stack_reserve(s, page, page, 0);
  CHECK(corbo_stack_info(s).committed_bytes == 0);
  auto view = corbo_address_derive(s, a, 8, 8, 8);
  CHECK(corbo_address_info(s, view).size == 8);
  *static_cast<uint64_t *>(corbo_address_access(s, view, 0, 8, 8)) = 42;
  *static_cast<uint8_t *>(corbo_address_access(s, b, 0, 1, 1)) = 9;
  CHECK(corbo_stack_info(s).committed_bytes == 2 * page);
  CHECK(*static_cast<uint64_t *>(corbo_address_access(s, a, 8, 8, 8)) == 42);
  corbo_address_check(s, a, 32, 0, 1);
  corbo_address_access(s, a, 32, 0, 1);
  CHECK(corbo_stack_info(s).committed_bytes == 2 * page);
  auto cursor = corbo_stack_info(s).cursor;
  corbo_stack_release(s, a);
  CHECK(corbo_stack_info(s).cursor == cursor);
  CHECK(corbo_stack_reclaim(s) == 0);
  corbo_stack_release(s, b);
  corbo_stack_release(s, gap);
  corbo_stack_reset(s, mark);
  CHECK(corbo_stack_info(s).cursor == 0);
  CHECK(corbo_stack_info(s).committed_bytes == 2 * page);
  CHECK(corbo_stack_reclaim(s) == 2 * page);
  auto z1 = corbo_stack_reserve(s, 0, 1, 0),
       z2 = corbo_stack_reserve(s, 0, 1, 0);
  CHECK(corbo_address_info(s, z1).offset != corbo_address_info(s, z2).offset);
  corbo_stack_release(s, z2);
  corbo_stack_release(s, z1);
  // Reused whole tail pages are protected even if an old payload committed
  // them.
  auto old = corbo_stack_reserve(s, 3 * page, page, 0);
  std::memset(corbo_address_access(s, old, 0, 3 * page, 1), 77, 3 * page);
  corbo_stack_release(s, old);
  auto guarded = corbo_stack_reserve(s, page, page, page);
  CHECK(corbo_stack_info(s).committed_bytes == 2 * page);
  corbo_stack_release(s, guarded);
  corbo_stack_reclaim(s);
  corbo_stack_close(s);
  // Marks prevent automatic rewinds below an active boundary.
  s = corbo_stack_open(1024);
  auto item = corbo_stack_reserve(s, 32, 8, 0);
  mark = corbo_stack_mark(s);
  corbo_stack_release(s, item);
  CHECK(corbo_stack_info(s).cursor == 32);
  corbo_stack_reset(s, mark);
  corbo_stack_close(s);
}
static void component_operands() {
  auto* s=corbo_stack_open(16384);
  auto cell=corbo_stack_reserve(s,16,8,0);
  auto payload=corbo_stack_reserve(s,8,8,0);
  corbo_component_operand_set(s,cell,0,CorboOperand{nullptr,{},UINT64_MAX,1,0});
  auto constant=corbo_component_operand(s,cell,0,8,8);
  CHECK(constant.is_constant && constant.constant==UINT64_MAX && !constant.stack && !constant.definitive);
  CHECK(corbo_stack_info(s).committed_bytes==0);
  corbo_component_binding_set(s,cell,0,CorboBinding{s,payload});
  auto owned=corbo_component_operand(s,cell,0,8,8);
  CHECK(!owned.is_constant && owned.stack==s && owned.address.slot==payload.slot);
  corbo_component_clear(s,cell,0);
  auto empty=corbo_component_operand(s,cell,0,8,8);
  CHECK(!empty.is_constant && !empty.stack);
  corbo_component_operand_set(s,cell,0,CorboOperand{nullptr,{},7,1,0});
  corbo_stack_release(s,cell);
  auto replacement=corbo_stack_reserve(s,16,8,0);
  CHECK(!corbo_component_operand(s,replacement,0,8,8).is_constant);
  CHECK(corbo_stack_info(s).committed_bytes==0);
  corbo_stack_release(s,replacement);corbo_stack_release(s,payload);corbo_stack_close(s);
}
struct Counts {
  std::atomic<int> polls{0}, takes{0}, drops{0}, reason{-1};
};

static void positions() {
  auto* data=corbo_stack_open(1u<<20);
  auto* host=corbo_stack_open(1u<<20);
  auto page=corbo_stack_info(data).page_size;
  auto capacity=corbo_stack_reserve(data,4*page,page,page);
  auto holder=corbo_stack_reserve(host,16,8,0);
  auto empty=corbo_address_derive(data,capacity,0,0,8);
  auto before=corbo_stack_info(data);
  auto* pointer=corbo_address_pointer(data,capacity,0,0,1);
  corbo_position_binding_set(host,holder,0,{{data,empty},{data,capacity}});
  auto p=corbo_position_binding(host,holder,0);
  CHECK(p.current.stack==data && p.growth_limit.stack==data);
  CHECK(corbo_address_info(data,p.current.address).size==0);
  CHECK(corbo_address_info(data,p.growth_limit.address).size==4*page);
  auto cell=corbo_position_prepare(host,holder,0,8,8);
  CHECK(corbo_stack_info(data).cursor==before.cursor);
  CHECK(corbo_stack_info(data).committed_bytes==0);
  CHECK(corbo_stack_info(host).committed_bytes==0);
  CHECK(corbo_address_info(data,corbo_position_binding(host,holder,0).current.address).size==0);
  *static_cast<uint64_t*>(corbo_address_access(cell.stack,cell.address,0,8,8))=42;
  p=corbo_position_commit(host,holder,0,cell);
  CHECK(corbo_stack_info(data).committed_bytes==page);
  CHECK(corbo_address_info(data,p.current.address).size==8);
  CHECK(corbo_address_info(data,empty).size==0); // Views themselves never widen.
  CHECK(corbo_address_pointer(data,p.current.address,0,0,1)==pointer);
  CHECK(*static_cast<const uint64_t*>(corbo_address_read(data,p.current.address,0,8,8))==42);
  auto derived=corbo_stack_reserve(host,16,8,0);
  auto narrowed=corbo_address_derive(data,p.current.address,2,3,1);
  corbo_position_binding_set(host,derived,0,{{data,narrowed},{}});
  CHECK(!corbo_position_binding(host,derived,0).growth_limit.stack);
  auto ordinary=corbo_component_binding(host,holder,0,8,8);
  CHECK(ordinary.stack==data && ordinary.address.view==p.current.address.view);
  auto next=corbo_position_prepare(host,holder,0,16,8);
  std::memset(corbo_address_access(data,next.address,0,16,8),7,16);
  p=corbo_position_commit(host,holder,0,next);
  CHECK(corbo_address_info(data,p.current.address).size==24);
  CHECK(corbo_address_info(data,p.growth_limit.address).size==4*page);
  CHECK(corbo_address_info(data,corbo_position_binding(host,derived,0).current.address).size==3);
  // Ordinary replacement and clear cannot retain stale growth authority.
  corbo_component_binding_set(host,holder,0,p.current);
  CHECK(!corbo_position_binding(host,holder,0).growth_limit.stack);
  corbo_position_binding_set(host,holder,0,p);
  corbo_component_operand_set(host,holder,0,{nullptr,{},17,1,0});
  CHECK(!corbo_position_binding(host,holder,0).current.stack);
  corbo_position_binding_set(host,holder,0,p);
  corbo_component_clear(host,holder,0);
  CHECK(!corbo_position_binding(host,holder,0).growth_limit.stack);
  corbo_position_binding_set(host,holder,0,p);
  corbo_stack_release(host,derived);corbo_stack_release(host,holder);
  auto replacement=corbo_stack_reserve(host,16,8,0);
  CHECK(corbo_address_info(host,replacement).offset==0);
  CHECK(!corbo_position_binding(host,replacement,0).current.stack);
  corbo_stack_release(data,capacity);corbo_stack_reclaim(data);
  CHECK(corbo_stack_info(data).committed_bytes==0);
  // Bounds bookkeeping alone does not materialize an initialized prefix. This
  // kernel test supplies extent evidence, not source construction semantics.
  auto sparse=corbo_stack_reserve(data,4*page,page,page);
  auto prefix=corbo_address_derive(data,sparse,0,3*page,8);
  corbo_position_binding_set(host,replacement,0,{{data,prefix},{data,sparse}});
  cell=corbo_position_prepare(host,replacement,0,8,8);
  CHECK(corbo_stack_info(data).committed_bytes==0);
  corbo_address_access(data,cell.address,0,8,8);
  p=corbo_position_commit(host,replacement,0,cell);
  CHECK(corbo_stack_info(data).committed_bytes==page);
  CHECK(corbo_address_info(data,p.current.address).size==3*page+8);
  CHECK(corbo_stack_info(data).cursor==before.cursor);
  corbo_stack_release(host,replacement);corbo_stack_release(data,sparse);
  corbo_stack_reclaim(data);corbo_stack_close(data);corbo_stack_close(host);
}
struct Frame {
  Counts *counts;
  uint64_t value;
  int pc;
  CorboStack *workspace;
  CorboTask child;
  CorboAddress result;
  CorboPollFn body;
  bool taken;
};
static Frame *frame(void *raw, CorboContext *ctx) {
  CHECK(raw == corbo_address_access(ctx->frame_stack, ctx->frame, 0,
                                    sizeof(Frame), alignof(Frame)));
  return static_cast<Frame *>(raw);
}
static CorboPoll yielding(void *raw, CorboContext *ctx) {
  auto f = frame(raw, ctx);
  ++f->counts->polls;
  if (f->workspace)
    CHECK(f->workspace == ctx->stack);
  else
    f->workspace = ctx->stack;
  if (f->pc++ < 3)
    return CORBO_YIELD;
  f->value = 91;
  return CORBO_READY;
}
static CorboPoll waking(void *raw, CorboContext *ctx) {
  auto f = frame(raw, ctx);
  ++f->counts->polls;
  if (f->pc++ == 0) {
    corbo_wake(ctx->waker);
    corbo_wake(ctx->waker);
    return CORBO_PENDING;
  }
  f->value = 73;
  return CORBO_READY;
}
static CorboPoll poll_fixture(void *raw, CorboContext *ctx) {
  auto f = frame(raw,ctx);
  auto status = f->body(raw,ctx);
  if(status==CORBO_READY)
    *static_cast<uint64_t*>(corbo_address_access(ctx->frame_stack,f->result,0,8,8))=f->value;
  return status;
}
static void take(void *raw, CorboContext *ctx, CorboTaskResult *out) {
  auto f=frame(raw,ctx); ++f->counts->takes;f->taken=true;
  *out={ctx->frame_stack,f->result,0,0,1};
}
// These fixtures deliberately copy a scalar after taking its original binding.
// This helper is not the runtime take ABI or a language aggregate transfer.
static uint32_t take_to(CorboTask t,CorboStack*s,CorboAddress destination) {
  CorboTaskResult result{};auto ok=corbo_task_take(t,&result);
  if(ok){*static_cast<uint64_t*>(corbo_address_access(s,destination,0,8,8))=
    *static_cast<const uint64_t*>(corbo_address_read(result.stack,result.address,0,8,8));
    corbo_stack_release(result.stack,result.address);}
  return ok;
}
static uint32_t join_to(CorboTask t,CorboStack*s,CorboAddress destination) {
  CorboTaskResult result{};auto ok=corbo_task_join(t,&result);
  if(ok){*static_cast<uint64_t*>(corbo_address_access(s,destination,0,8,8))=
    *static_cast<const uint64_t*>(corbo_address_read(result.stack,result.address,0,8,8));
    corbo_stack_release(result.stack,result.address);}
  return ok;
}
static void block_on_to(CorboTask t,CorboStack*s,CorboAddress destination) {
  CorboTaskResult result{};corbo_task_block_on(t,&result);
  *static_cast<uint64_t*>(corbo_address_access(s,destination,0,8,8))=
    *static_cast<const uint64_t*>(corbo_address_read(result.stack,result.address,0,8,8));
  corbo_stack_release(result.stack,result.address);
}
static void drop(void *raw, CorboContext *ctx, CorboDropReason reason) {
  auto f = frame(raw, ctx);
  ++f->counts->drops;
  f->counts->reason = reason;
  if (f->child.runtime) {
    corbo_task_drop(f->child);
    f->child = {};
  }
  if(!f->taken)corbo_stack_release(ctx->frame_stack,f->result);
  f->~Frame();
}
static CorboTask task(CorboRuntime *r, CorboStack *s, Counts *c, CorboPollFn fn,
                      bool send = true, CorboTask child = {}) {
  auto result = corbo_stack_reserve(s,8,8,0);
  auto addr = corbo_stack_reserve(s, sizeof(Frame), alignof(Frame), 0);
  auto f = static_cast<Frame *>(
      corbo_address_access(s, addr, 0, sizeof(Frame), alignof(Frame)));
  ::new (f) Frame{c, 0, 0, nullptr, child, result, fn, false};
  return corbo_task_create(r, s, addr, {poll_fixture, take, drop}, {uint32_t(send), 1});
}
static void execution() {
  auto r = corbo_runtime_open(config());
  auto s = corbo_stack_open(1u << 20);
  auto out = corbo_stack_reserve(s, 8, 8, 0);
  Counts lazy;
  auto a = task(r, s, &lazy, yielding, false);
  CHECK(lazy.polls == 0);
  corbo_task_drop(a);
  CHECK(lazy.polls == 0 && lazy.drops == 1 &&
        lazy.reason == CORBO_DROP_UNSTARTED);
  Counts local;
  auto b = task(r, s, &local, yielding, false);
  block_on_to(b, s, out);
  CHECK(local.polls == 4 && local.takes == 1 && local.drops == 1 &&
        local.reason == CORBO_DROP_CONSUMED);
  CHECK(*static_cast<uint64_t *>(corbo_address_access(s, out, 0, 8, 8)) == 91);
  Counts wake;
  auto c = task(r, s, &wake, waking);
  auto stale = c;
  CHECK(corbo_task_spawn(c));
  CHECK(join_to(c, s, out));
  CHECK(wake.polls == 2 && wake.drops == 1);
  corbo_wake(stale);
  Counts abandoned;
  auto d = task(r, s, &abandoned, yielding);
  CHECK(corbo_task_spawn(d));
  corbo_task_drop(d);
  corbo_runtime_close(r);
  CHECK(abandoned.polls == 4 && abandoned.drops == 1 && abandoned.takes == 0);
  corbo_stack_release(s, out);
  CHECK(corbo_stack_info(s).live_slots == 0);
  corbo_stack_close(s);
}
static void stable_result_binding() {
  auto r=corbo_runtime_open(config());auto s=corbo_stack_open(1u<<20);
  Counts counts;auto t=task(r,s,&counts,yielding,false);
  // Creation reserves the result before the first poll; it initializes no result.
  CHECK(counts.polls==0);
  auto expected_frame=corbo_stack_info(s).live_slots;
  CHECK(expected_frame==2);
  CorboTaskResult result{};corbo_task_block_on(t,&result);
  CHECK(result.stack==s && counts.takes==1 && counts.drops==1);
  CHECK(corbo_stack_info(s).live_slots==1); // frame gone, result still live
  auto first=corbo_address_info(s,result.address);
  CHECK(first.size==8);
  CHECK(*static_cast<const uint64_t*>(corbo_address_read(s,result.address,0,8,8))==91);
  auto scratch=corbo_stack_reserve(s,512,8,0);corbo_stack_release(s,scratch);
  auto after=corbo_address_info(s,result.address);
  CHECK(first.offset==after.offset && first.size==after.size);
  corbo_runtime_close(r); // result is independent of task/control/workspace
  CHECK(*static_cast<const uint64_t*>(corbo_address_read(s,result.address,0,8,8))==91);
  corbo_stack_release(s,result.address);CHECK(corbo_stack_info(s).live_slots==0);
  corbo_stack_close(s);
}
static std::atomic<bool> blocking_entered{false}, unblock{false};
static CorboPoll blocking(void *raw, CorboContext *ctx) {
  auto f = frame(raw, ctx);
  ++f->counts->polls;
  blocking_entered = true;
  while (!unblock.load())
    std::this_thread::yield();
  f->value = 22;
  return CORBO_READY;
}
static void blocking_isolation() {
  auto r = corbo_runtime_open(config(1));
  auto s = corbo_stack_open(1u << 20), outstack = corbo_stack_open(64);
  auto out = corbo_stack_reserve(outstack, 8, 8, 0);
  Counts slow, fast;
  auto a = task(r, s, &slow, blocking);
  CHECK(corbo_task_spawn_blocking(a));
  while (!blocking_entered)
    std::this_thread::yield();
  auto b = task(r, s, &fast, waking);
  CHECK(corbo_task_spawn(b));
  CHECK(join_to(b, outstack, out));
  CHECK(!unblock && fast.polls == 2);
  unblock = true;
  CHECK(join_to(a, outstack, out));
  corbo_runtime_close(r);
  corbo_stack_close(s);
  corbo_stack_release(outstack, out);
  corbo_stack_close(outstack);
}
static CorboPoll child_parent(void *raw, CorboContext *ctx) {
  auto f = frame(raw, ctx);
  ++f->counts->polls;
  if (corbo_task_poll_child(f->child, ctx) != CORBO_READY)
    return CORBO_PENDING;
  auto destination = corbo_address_derive(ctx->frame_stack, ctx->frame,
                                          offsetof(Frame, value), 8, 8);
  CHECK(take_to(f->child, ctx->frame_stack, destination));
  f->child = {};
  return CORBO_READY;
}
static void nested() {
  auto r = corbo_runtime_open(config());
  auto s = corbo_stack_open(1u << 20);
  auto out = corbo_stack_reserve(s, 8, 8, 0);
  Counts c, p;
  auto child = task(r, s, &c, waking, false);
  auto parent = task(r, s, &p, child_parent, false, child);
  block_on_to(parent, s, out);
  CHECK(c.polls == 2 && p.polls == 2 && c.drops == 1 && p.drops == 1);
  CHECK(*static_cast<uint64_t *>(corbo_address_access(s, out, 0, 8, 8)) == 73);
  corbo_runtime_close(r);
  corbo_stack_release(s, out);
  corbo_stack_close(s);
}
static CorboPoll waiting_parent(void *raw, CorboContext *ctx) {
  auto f = frame(raw, ctx);
  ++f->counts->polls;
  if (!corbo_task_wait(f->child, ctx))
    return CORBO_PENDING;
  auto destination = corbo_address_derive(ctx->frame_stack, ctx->frame,
                                          offsetof(Frame, value), 8, 8);
  CHECK(take_to(f->child, ctx->frame_stack, destination));
  f->child = {};
  return CORBO_READY;
}
static std::atomic<bool> child_parked{false}, completion_go{false},
    parent_registered{false};
static CorboWaker child_waker{};
static CorboPoll gated_child(void *raw, CorboContext *ctx) {
  auto f = frame(raw, ctx);
  ++f->counts->polls;
  if (!completion_go.load()) {
    child_waker = ctx->waker;
    child_parked.store(true);
    return CORBO_PENDING;
  }
  f->value = 88;
  return CORBO_READY;
}
static CorboPoll registered_parent(void *raw, CorboContext *ctx) {
  auto result = waiting_parent(raw, ctx);
  if (result == CORBO_PENDING)
    parent_registered = true;
  return result;
}
static void completion_wait() {
  auto r = corbo_runtime_open(config(1));
  auto s = corbo_stack_open(1u << 20);
  auto out = corbo_stack_reserve(s, 8, 8, 0);
  Counts c, p;
  auto child = task(r, s, &c, gated_child);
  CHECK(corbo_task_spawn(child));
  while (!child_parked.load())
    std::this_thread::yield();
  auto parent = task(r, s, &p, registered_parent, true, child);
  CHECK(corbo_task_spawn(parent));
  while (!parent_registered.load())
    std::this_thread::yield();
  completion_go = true;
  corbo_wake(child_waker);
  CHECK(join_to(parent, s, out));
  CHECK(c.drops == 1 && p.drops == 1);
  corbo_runtime_close(r);
  corbo_stack_release(s, out);
  corbo_stack_close(s);
}
static CorboPoll pending_child(void *raw, CorboContext *ctx) {
  ++frame(raw, ctx)->counts->polls;
  return CORBO_PENDING;
}
static CorboPoll discard_child(void *raw, CorboContext *ctx) {
  auto f = frame(raw, ctx);
  ++f->counts->polls;
  CHECK(corbo_task_poll_child(f->child, ctx) == CORBO_PENDING);
  return CORBO_READY;
}
static void suspended_destruction() {
  auto r = corbo_runtime_open(config());
  auto s = corbo_stack_open(1u << 20);
  auto out = corbo_stack_reserve(s, 8, 8, 0);
  Counts c, p;
  auto child = task(r, s, &c, pending_child, false);
  auto parent = task(r, s, &p, discard_child, false, child);
  block_on_to(parent, s, out);
  CHECK(c.drops == 1 && c.reason == CORBO_DROP_SUSPENDED);
  corbo_runtime_close(r);
  corbo_stack_release(s, out);
  corbo_stack_close(s);
}
struct Custom {
  std::deque<CorboTask> ready;
  int stopped = 0;
  bool reject = false;
};
static uint32_t submit(void *raw, CorboTask t) {
  auto s = static_cast<Custom *>(raw);
  if (s->reject)
    return 0;
  s->ready.push_back(t);
  return 1;
}
static void wake_custom(void *raw, CorboTask t) {
  static_cast<Custom *>(raw)->ready.push_back(t);
}
static void stop_custom(void *raw) { ++static_cast<Custom *>(raw)->stopped; }
static CorboScheduler custom() {
  return {submit, submit, wake_custom, stop_custom};
}
static void replacement() {
  for (bool reject : {false, true}) {
    auto r = corbo_runtime_open(config());
    auto s = corbo_stack_open(1u << 20);
    auto out = corbo_stack_reserve(s, 8, 8, 0);
    Custom scheduler;
    scheduler.reject = reject;
    corbo_runtime_set_scheduler(r, custom(), &scheduler);
    Counts c;
    auto a = task(r, s, &c, waking);
    CHECK(bool(corbo_task_spawn(a)) == !reject);
    while (!scheduler.ready.empty()) {
      auto t = scheduler.ready.front();
      scheduler.ready.pop_front();
      corbo_task_poll(t);
    }
    CHECK(bool(join_to(a, s, out)) == !reject);
    CHECK(c.drops == 1 && c.reason == (reject ? CORBO_DROP_LAUNCH_FAILED
                                              : CORBO_DROP_CONSUMED));
    corbo_runtime_close(r);
    CHECK(scheduler.stopped == 1);
    corbo_stack_release(s, out);
    corbo_stack_close(s);
  }
}
struct ThreadedCustom {
  CorboRuntime *runtime;
  std::mutex lock;
  std::condition_variable ready;
  std::deque<CorboTask> tasks;
  bool started = false, stopping = false;
  std::atomic<bool> exited{false};
};
static void custom_worker(void *raw) {
  auto s = static_cast<ThreadedCustom *>(raw);
  for (;;) {
    CorboTask t;
    {
      std::unique_lock<std::mutex> guard(s->lock);
      s->ready.wait(guard, [&] { return s->stopping || !s->tasks.empty(); });
      if (s->stopping && s->tasks.empty()) {
        s->exited = true;
        return;
      }
      t = s->tasks.front();
      s->tasks.pop_front();
    }
    corbo_task_poll(t);
  }
}
static uint32_t threaded_submit(void *raw, CorboTask t) {
  auto s = static_cast<ThreadedCustom *>(raw);
  if (!s->started) {
    if (!corbo_runtime_start_worker(s->runtime, custom_worker, s))
      return 0;
    s->started = true;
  }
  {
    std::lock_guard<std::mutex> guard(s->lock);
    s->tasks.push_back(t);
    s->ready.notify_one();
  }
  return 1;
}
static void threaded_wake(void *raw, CorboTask t) {
  CHECK(threaded_submit(raw, t));
}
static void threaded_stop(void *raw) {
  auto s = static_cast<ThreadedCustom *>(raw);
  std::lock_guard<std::mutex> guard(s->lock);
  s->stopping = true;
  s->ready.notify_all();
}
static void registered_scheduler_worker() {
  auto r = corbo_runtime_open(config());
  auto s = corbo_stack_open(1u << 20);
  auto out = corbo_stack_reserve(s, 8, 8, 0);
  ThreadedCustom scheduler;
  scheduler.runtime = r;
  corbo_runtime_set_scheduler(
      r, {threaded_submit, threaded_submit, threaded_wake, threaded_stop},
      &scheduler);
  Counts counts;
  auto t = task(r, s, &counts, yielding);
  CHECK(corbo_task_spawn(t));
  CHECK(join_to(t, s, out));
  corbo_runtime_close(r);
  CHECK(scheduler.exited);
  corbo_stack_release(s, out);
  corbo_stack_close(s);
}
static void contention() {
  auto r = corbo_runtime_open(config(4));
  auto s = corbo_stack_open(1u << 22);
  auto out = corbo_stack_reserve(s, 8, 8, 0);
  Counts counts;
  std::vector<CorboTask> tasks;
  for (int i = 0; i < 200; ++i) {
    auto t = task(r, s, &counts, yielding);
    tasks.push_back(t);
    CHECK(corbo_task_spawn(t));
  }
  std::vector<std::thread> wakers;
  for (int i = 0; i < 4; ++i)
    wakers.emplace_back([&] {
      for (auto t : tasks)
        for (int j = 0; j < 20; ++j)
          corbo_wake(t);
    });
  for (auto &thread : wakers)
    thread.join();
  for (auto t : tasks)
    CHECK(join_to(t, s, out));
  CHECK(counts.polls == 800 && counts.takes == 200 && counts.drops == 200);
  corbo_runtime_close(r);
  corbo_stack_release(s, out);
  corbo_stack_close(s);
}
static void trace() {
  auto s = corbo_stack_open(1u << 24);
  auto page = corbo_stack_info(s).page_size;
  std::printf("page %llu\n", (unsigned long long)page);
  auto print = [&] {
    auto i = corbo_stack_info(s);
    std::printf("%llu %llu\n", (unsigned long long)i.cursor,
                (unsigned long long)i.committed_bytes);
  };
  auto mark = corbo_stack_mark(s);
  auto a = corbo_stack_reserve(s, 24, 8, 0);
  print();
  auto b = corbo_stack_reserve(s, 3 * page, page, page);
  print();
  auto c = corbo_stack_reserve(s, page, page, 0);
  print();
  corbo_address_access(s, a, 8, 8, 8);
  print();
  corbo_address_access(s, c, 0, 1, 1);
  print();
  corbo_stack_release(s, a);
  print();
  corbo_stack_release(s, c);
  print();
  corbo_stack_release(s, b);
  print();
  corbo_stack_reset(s, mark);
  print();
  corbo_stack_reclaim(s);
  print();
  corbo_stack_close(s);
}
static void fatal(const char *which) {
  auto s = corbo_stack_open(1u << 20);
  auto page = corbo_stack_info(s).page_size;
  auto a = corbo_stack_reserve(s, page, page, page);
  if (!std::strcmp(which, "bounds"))
    corbo_address_access(s, a, page, 1, 1);
  if (!std::strcmp(which, "overflow"))
    corbo_address_access(s, a, UINT64_MAX, 2, 1);
  if (!std::strcmp(which, "capacity"))
    corbo_stack_reserve(s, corbo_stack_info(s).capacity + 1, 8, 0);
  if (!std::strcmp(which, "alignment"))
    corbo_address_access(s, a, 1, 8, 8);
  if (!std::strcmp(which, "widen")) {
    auto v = corbo_address_derive(s, a, 1, 8, 1);
    corbo_address_derive(s, v, 0, 9, 1);
  }
  if (!std::strcmp(which, "stale")) {
    corbo_stack_release(s, a);
    corbo_address_access(s, a, 0, 1, 1);
  }
  if (!std::strcmp(which, "foreign")) {
    auto other = corbo_stack_open(4096);
    corbo_address_check(other, a, 0, 1, 1);
  }
  if (!std::strcmp(which, "live-reset")) {
    auto mark = corbo_stack_mark(s);
    corbo_stack_reserve(s, 8, 8, 0);
    corbo_stack_reset(s, mark);
  }
  if (!std::strcmp(which, "mark-order")) {
    auto mark = corbo_stack_mark(s);
    corbo_stack_mark(s);
    corbo_stack_reset(s, mark);
  }
  if (!std::strcmp(which, "pin")) {
    corbo_address_pin(s, a);
    corbo_stack_release(s, a);
  }
  if (!std::strcmp(which, "guard")) {
    auto p =
        static_cast<volatile uint8_t *>(corbo_address_access(s, a, 0, 1, 1));
    p[page] = 1;
  }
  if (!std::strncmp(which,"position-",9)) {
    auto* host=corbo_stack_open(4096);
    auto holder=corbo_stack_reserve(host,16,8,0);
    auto empty=corbo_address_derive(s,a,0,0,8);
    corbo_position_binding_set(host,holder,0,{{s,empty},{s,a}});
    if(!std::strcmp(which,"position-no-growth")) {
      corbo_position_binding_set(host,holder,0,{{s,empty},{}});
      corbo_position_prepare(host,holder,0,1,1);
    }
    if(!std::strcmp(which,"position-import-no-growth")) {
      auto word=corbo_address_export(s,empty);
      auto imported=corbo_address_import(s,word,0,8);
      corbo_component_binding_set(host,holder,0,{s,imported});
      corbo_position_prepare(host,holder,0,1,1);
    }
    if(!std::strcmp(which,"position-capacity")) {
      corbo_position_binding_set(host,holder,0,{{s,a},{s,a}});
      corbo_position_prepare(host,holder,0,1,1);
    }
    if(!std::strcmp(which,"position-overflow")) {
      auto prefix=corbo_address_derive(s,a,0,8,8);
      corbo_position_binding_set(host,holder,0,{{s,prefix},{s,a}});
      corbo_position_prepare(host,holder,0,UINT64_MAX,1);
    }
    if(!std::strcmp(which,"position-alignment")) {
      auto prefix=corbo_address_derive(s,a,0,1,1);
      corbo_position_binding_set(host,holder,0,{{s,prefix},{s,a}});
      corbo_position_prepare(host,holder,0,8,8);
    }
    if(!std::strcmp(which,"position-offset")) {
      auto shifted=corbo_address_derive(s,a,1,1,1);
      corbo_position_binding_set(host,holder,0,{{s,shifted},{s,a}});
    }
    if(!std::strcmp(which,"position-limit")) {
      auto limit=corbo_address_derive(s,a,0,8,8);
      auto too_large=corbo_address_derive(s,a,0,16,8);
      corbo_position_binding_set(host,holder,0,{{s,empty},{s,limit}});
      corbo_position_commit(host,holder,0,{s,too_large});
    }
    if(!std::strcmp(which,"position-shrink-limit")) {
      auto limit=corbo_address_derive(s,a,0,8,8);
      auto larger=corbo_address_derive(s,a,0,16,8);
      corbo_position_binding_set(host,holder,0,{{s,larger},{s,limit}});
    }
    if(!std::strcmp(which,"position-revoked")) {
      auto prepared=corbo_position_prepare(host,holder,0,8,8);
      corbo_component_binding_set(host,holder,0,{s,empty});
      corbo_position_commit(host,holder,0,prepared);
    }
    if(!std::strcmp(which,"position-descriptor-stale")) {
      corbo_stack_release(host,holder);
      corbo_stack_reserve(host,16,8,0);
      corbo_position_prepare(host,holder,0,1,1);
    }
    if(!std::strcmp(which,"position-foreign")) {
      auto other=corbo_stack_reserve(host,8,8,0);
      corbo_position_binding_set(host,holder,0,{{host,other},{s,a}});
    }
    if(!std::strcmp(which,"position-nonadjacent"))
      corbo_position_commit(host,holder,0,{s,corbo_address_derive(s,a,8,8,8)});
    if(!std::strcmp(which,"position-foreign-prepared"))
      corbo_position_commit(host,holder,0,{host,corbo_stack_reserve(host,8,8,0)});
    if(!std::strcmp(which,"position-duplicate")) {
      auto cell=corbo_position_prepare(host,holder,0,8,8);
      corbo_position_commit(host,holder,0,cell);
      corbo_position_commit(host,holder,0,cell);
    }
    if(!std::strcmp(which,"position-empty"))corbo_position_prepare(host,holder,0,0,1);
    if(!std::strcmp(which,"position-stale")) {
      corbo_stack_release(s,a);
      auto replacement=corbo_stack_reserve(s,page,page,page);
      CHECK(corbo_address_info(s,replacement).offset==0);
      corbo_position_prepare(host,holder,0,1,1);
    }
    if(!std::strcmp(which,"position-static")) {
      static const unsigned char literal[]={1,2,3};
      auto read=corbo_address_static(literal,3,1);
      corbo_position_binding_set(host,holder,0,{{nullptr,read},{nullptr,read}});
    }
  }
  auto r = corbo_runtime_open(config());
  if (!std::strcmp(which,"abi")) {
    auto old=config();--old.abi_version;corbo_runtime_open(old);
  }
  Counts counts;
  auto t = task(r, s, &counts, yielding, false);
  if (!std::strcmp(which, "send"))
    corbo_task_spawn(t);
  if (!std::strcmp(which, "double-drop")) {
    corbo_task_drop(t);
    corbo_task_drop(t);
  }
  if (!std::strcmp(which, "live-shutdown"))
    corbo_runtime_close(r);
  if (!std::strcmp(which, "late-scheduler")) {
    auto out = corbo_stack_reserve(s, 8, 8, 0);
    block_on_to(t, s, out);
    Custom c;
    corbo_runtime_set_scheduler(r, custom(), &c);
  }
  std::fprintf(stderr, "fatal scenario did not fail: %s\n", which);
  std::exit(2);
}
int main(int argc, char **argv) {
#ifndef _WIN32
  rlimit core{0, 0};
  setrlimit(RLIMIT_CORE, &core);
#endif
  if (argc == 3 && !std::strcmp(argv[1], "--fatal")) {
    fatal(argv[2]);
    return 2;
  }
  if (argc == 2 && !std::strcmp(argv[1], "--trace")) {
    trace();
    return 0;
  }
  CHECK(corbo_runtime_abi_version() == CORBO_RUNTIME_ABI_VERSION);
  auto run = [](const char *name, void (*fn)()) {
    if (std::getenv("CORBO_RUNTIME_TRACE")) {
      std::fprintf(stderr, "running %s\n", name);
      std::fflush(stderr);
    }
    fn();
  };
  run("memory", memory);
  run("component-operands",component_operands);
  run("positions",positions);
  run("execution", execution);
  run("stable-result",stable_result_binding);
  run("blocking", blocking_isolation);
  run("nested", nested);
  run("completion", completion_wait);
  run("suspended", suspended_destruction);
  run("replacement", replacement);
  run("registered-worker", registered_scheduler_worker);
  run("contention", contention);
  std::puts("native runtime tests passed");
  return 0;
}
