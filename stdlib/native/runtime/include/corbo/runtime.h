#ifndef CORBO_RUNTIME_H
#define CORBO_RUNTIME_H
#include <stddef.h>
#include <stdint.h>
#ifdef __cplusplus
#define CORBO_NOEXCEPT noexcept
extern "C" {
#else
#define CORBO_NOEXCEPT
#endif
#if defined(__GNUC__) || defined(__clang__)
#define CORBO_RETURNS_NONNULL __attribute__((returns_nonnull))
#else
#define CORBO_RETURNS_NONNULL
#endif
#define CORBO_RUNTIME_ABI_VERSION 3u

typedef struct CorboStack CorboStack;
typedef struct CorboRuntime CorboRuntime;
/* Runtime capabilities, not language object layouts. Bounds stay in immutable
 * records. */
typedef struct {
  uint64_t stack, slot, view;
} CorboAddress;
typedef struct {
  uint64_t stack, id;
} CorboMark;
typedef struct {
  uint64_t offset, size, alignment;
} CorboAddressInfo;
typedef struct {
  uint64_t capacity, cursor, page_size, committed_bytes, live_slots;
} CorboStackInfo;
uint32_t corbo_runtime_abi_version(void) CORBO_NOEXCEPT;
/* Zero selects available memory per online CPU; no payload is committed here.
 */
CorboStack *corbo_stack_open(uint64_t capacity) CORBO_NOEXCEPT;
void corbo_stack_close(CorboStack *) CORBO_NOEXCEPT;
CorboAddress corbo_stack_reserve(CorboStack *, uint64_t size,
                                 uint64_t alignment,
                                 uint64_t forbidden_tail) CORBO_NOEXCEPT;
CorboAddress corbo_address_derive(CorboStack *, CorboAddress, uint64_t offset,
                                  uint64_t size,
                                  uint64_t alignment) CORBO_NOEXCEPT;
/* Immutable executable data. Registration/derivation uses the same bounded
 * address contract; static spans have program lifetime and no datastack charge. */
CorboAddress corbo_address_static(const void *, uint64_t size,
                                   uint64_t alignment) CORBO_NOEXCEPT;
const void *corbo_address_read(CorboStack *, CorboAddress, uint64_t offset,
                                uint64_t size, uint64_t alignment) CORBO_NOEXCEPT;
/* Hidden cross-workspace component binding. The source stack must outlive
 * its validated use; this metadata neither transfers nor validates ownership. */
typedef struct { CorboStack *stack; CorboAddress address; } CorboBinding;
/* Compiler-managed position metadata, not language payload layout. current is
 * initialized storage; a zero growth_limit denotes no growth authority. */
typedef struct {
  CorboBinding current, growth_limit;
} CorboPositionBinding;
/* Trusted initialization/replacement of a previously validated position. A
 * growth limit is explicit original-owner authority; never infer it from current.
 * Both bindings must designate a prefix of the same live usable reservation. */
void corbo_position_binding_set(CorboStack *, CorboAddress holder, uint64_t link,
                                 CorboPositionBinding) CORBO_NOEXCEPT;
CorboPositionBinding corbo_position_binding(CorboStack *, CorboAddress holder,
                                            uint64_t link) CORBO_NOEXCEPT;
/* Check/derive the next span without writing data, changing initialized bounds,
 * committing pages, or advancing the datastack cursor. */
CorboBinding corbo_position_prepare(CorboStack *, CorboAddress holder,
                                     uint64_t link, uint64_t size,
                                     uint64_t alignment) CORBO_NOEXCEPT;
/* Publish only after caller-proved successful construction in the prepared span.
 * Reject nonadjacent, stale, foreign or over-capacity spans. This operation does
 * not construct/finalize values or publish a language descriptor's item count. */
CorboPositionBinding corbo_position_commit(CorboStack *, CorboAddress holder,
                                           uint64_t link,
                                           CorboBinding prepared) CORBO_NOEXCEPT;
/* Native transport for an already validated operand, used by component cells
 * and task results. Constants have no ownership address or payload reservation. */
typedef struct {
  CorboStack *stack;
  CorboAddress address;
  /* Existing immutable constant operands have no ownership address. Their
     already evaluated bits travel as native metadata; the typed caller knows
     their type. This is not storage for a constructed owned runtime value. */
  uint64_t constant;
  uint32_t is_constant;
  /* Transport an already proved root disposition; the runtime does not infer
     ownership or restitution from this metadata. */
  uint32_t definitive;
} CorboOperand;
/* A taken result transfers a bounded binding, never a payload copy. A unit
   result is {NULL,{0,0,0}}. The generated plan retains/reclaims its reservations;
   this record confers no ownership, cleanup or release policy of its own. */
typedef CorboOperand CorboTaskResult;
void corbo_component_operand_set(CorboStack *,CorboAddress,uint64_t link,CorboOperand) CORBO_NOEXCEPT;
CorboOperand corbo_component_operand(CorboStack *,CorboAddress,uint64_t link,uint64_t size,uint64_t alignment) CORBO_NOEXCEPT;
/* Resolve the actual storage context, including program-lifetime static spans.
   Validation/normalization commits no pages and grants no ownership. */
CorboBinding corbo_address_binding(CorboStack *,CorboAddress) CORBO_NOEXCEPT;
void corbo_component_binding_set(CorboStack *,CorboAddress,uint64_t link,CorboBinding) CORBO_NOEXCEPT;
CorboBinding corbo_component_binding(CorboStack *,CorboAddress,uint64_t link,uint64_t size,uint64_t alignment) CORBO_NOEXCEPT;
void corbo_component_clear(CorboStack *,CorboAddress,uint64_t link) CORBO_NOEXCEPT;
/* Transport compiler-proved component finalization disposition, without
 * performing ownership validation or touching payload pages. */
void corbo_component_disposition_set(CorboStack *,CorboAddress,uint64_t link,uint32_t definitive) CORBO_NOEXCEPT;
uint32_t corbo_component_disposition(CorboStack *,CorboAddress,uint64_t link) CORBO_NOEXCEPT;
CorboAddressInfo corbo_address_info(CorboStack *, CorboAddress) CORBO_NOEXCEPT;
void corbo_address_check(CorboStack *, CorboAddress, uint64_t offset,
                         uint64_t size, uint64_t alignment) CORBO_NOEXCEPT;
/* Validate the full span, then make only its intersecting pages accessible. */
CORBO_RETURNS_NONNULL void *
corbo_address_access(CorboStack *, CorboAddress, uint64_t offset, uint64_t size,
                     uint64_t alignment) CORBO_NOEXCEPT;
/* Resolve a live bounded virtual span without reading/committing payload.
 * The result is non-null even before pages are backed. Dereference requires
 * corbo_address_access for the actual byte span first. */
CORBO_RETURNS_NONNULL void *
corbo_address_pointer(CorboStack *, CorboAddress, uint64_t offset,
                      uint64_t size, uint64_t alignment) CORBO_NOEXCEPT;
/* Address-sized component links keep capability metadata outside value bytes.
 * Export/import do not touch payload pages. Imports retain the exported bounds.
 */
uint64_t corbo_address_export(CorboStack *, CorboAddress) CORBO_NOEXCEPT;
CorboAddress corbo_address_import(CorboStack *, uint64_t word, uint64_t size,
                                  uint64_t alignment) CORBO_NOEXCEPT;
void corbo_address_pin(CorboStack *, CorboAddress) CORBO_NOEXCEPT;
void corbo_address_unpin(CorboStack *, CorboAddress) CORBO_NOEXCEPT;
/* Caller has finalized the value before release; no destructor runs implicitly.
 */
void corbo_stack_release(CorboStack *, CorboAddress) CORBO_NOEXCEPT;
CorboMark corbo_stack_mark(CorboStack *) CORBO_NOEXCEPT;
void corbo_stack_reset(CorboStack *, CorboMark) CORBO_NOEXCEPT;
uint64_t corbo_stack_reclaim(CorboStack *) CORBO_NOEXCEPT;
CorboStackInfo corbo_stack_info(CorboStack *) CORBO_NOEXCEPT;

/* Startup configuration. Zero workers selects online CPU count; zero stack uses
   the memory default above. No source annotation or std pool is implied. */
typedef struct {
  uint32_t abi_version, worker_count;
  uint64_t datastack_capacity;
} CorboRuntimeConfig;
typedef struct {
  CorboRuntime *runtime;
  uint64_t id;
} CorboTask;
typedef CorboTask CorboWaker;
typedef struct {
  CorboTask task;
  CorboWaker waker;  /* polling root, preserved through direct child awaits */
  CorboStack *stack; /* task-owned, stable across polls/migration */
  CorboStack *frame_stack;
  CorboAddress frame;
} CorboContext;
typedef enum { CORBO_PENDING = 0, CORBO_YIELD = 1, CORBO_READY = 2 } CorboPoll;
typedef enum {
  CORBO_DROP_UNSTARTED = 0,
  CORBO_DROP_CONSUMED = 1,
  CORBO_DROP_ABANDONED = 2,
  CORBO_DROP_SUSPENDED = 3,
  CORBO_DROP_LAUNCH_FAILED = 4
} CorboDropReason;
/* Generated callbacks own typed initialization, restitution, result binding
   and finalization. Raw frame pointers confer no initialization/access
   permission; callbacks must access their actual byte spans through bounded
   addresses. */
typedef CorboPoll (*CorboPollFn)(void *, CorboContext *);
typedef void (*CorboTakeFn)(void *, CorboContext *, CorboTaskResult *);
typedef void (*CorboDropFn)(void *, CorboContext *, CorboDropReason);
typedef struct {
  CorboPollFn poll;
  CorboTakeFn take;
  CorboDropFn drop;
} CorboTaskCallbacks;
typedef struct {
  uint32_t is_send; /* certified captured inputs and stored suspension state */
  uint32_t release_frame; /* consume whole reservation after typed cleanup; 0
                             for inline/std-owned storage */
} CorboTaskOptions;
CorboRuntime *corbo_runtime_open(CorboRuntimeConfig) CORBO_NOEXCEPT;
/* Drain abandoned launched work, stop/join workers. All owning handles must
   have been consumed/dropped. External wakers must not outlive this runtime. */
void corbo_runtime_close(CorboRuntime *) CORBO_NOEXCEPT;
/* Creation pins already initialized captures and never polls the body. */
CorboTask corbo_task_create(CorboRuntime *, CorboStack *, CorboAddress,
                            CorboTaskCallbacks,
                            CorboTaskOptions) CORBO_NOEXCEPT;
/* Launch/take/join return 1 on success, 0 on launch failure. A failed launch
   retains a consumable/droppable handle and leaves the result record empty. */
uint32_t corbo_task_spawn(CorboTask)
    CORBO_NOEXCEPT; /* requires compiler-certified send */
uint32_t corbo_task_spawn_blocking(CorboTask)
    CORBO_NOEXCEPT; /* dedicated worker; never occupies poll workers */
void corbo_task_block_on(CorboTask, CorboTaskResult *result)
    CORBO_NOEXCEPT; /* local; allows !send */
uint32_t corbo_task_join(CorboTask, CorboTaskResult *result) CORBO_NOEXCEPT;
/* The caller supplies only native binding metadata, not language value storage.
   On success its backing must remain valid after frame/workspace cleanup. */
/* Direct child execution stays on the parent's poll thread. */
CorboPoll corbo_task_poll_child(CorboTask child,
                                CorboContext *parent) CORBO_NOEXCEPT;
uint32_t corbo_task_take(CorboTask, CorboTaskResult *result) CORBO_NOEXCEPT;
void corbo_task_drop(CorboTask) CORBO_NOEXCEPT;
uint32_t corbo_task_wait(CorboTask, CorboContext *parent)
    CORBO_NOEXCEPT; /* completion registration; no blocking */
void corbo_wake(CorboWaker)
    CORBO_NOEXCEPT; /* coalesced, stale task IDs ignored while runtime lives */
/* Replacement scheduler: install once on the startup thread before first
   launch. Hooks are serialized, enqueue-only (never poll inline). Poll outside
   hooks. stop requests exit; the runtime joins workers registered below.
   Runtime retains common task identity, poll exclusion, completion,
   finalization and storage leases. */
typedef struct {
  uint32_t (*spawn)(void *, CorboTask);
  uint32_t (*spawn_blocking)(void *, CorboTask);
  void (*wake)(void *, CorboTask);
  void (*stop)(void *);
} CorboScheduler;
void corbo_runtime_set_scheduler(CorboRuntime *, CorboScheduler,
                                 void *state) CORBO_NOEXCEPT;
typedef void (*CorboWorkerFn)(void *);
uint32_t corbo_runtime_start_worker(CorboRuntime *, CorboWorkerFn,
                                    void *state) CORBO_NOEXCEPT;
CorboPoll corbo_task_poll(CorboTask)
    CORBO_NOEXCEPT; /* replacement scheduler drive primitive */
#ifdef __cplusplus
}
#endif
#undef CORBO_RETURNS_NONNULL
#undef CORBO_NOEXCEPT
#endif
