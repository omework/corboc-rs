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
#define CORBO_RUNTIME_ABI_VERSION 1u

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
/* Generated callbacks own typed initialization, restitution, result movement
   and finalization. Raw frame pointers confer no initialization/access
   permission; callbacks must access their actual byte spans through bounded
   addresses. */
typedef CorboPoll (*CorboPollFn)(void *, CorboContext *);
typedef void (*CorboTakeFn)(void *, CorboContext *, CorboStack *, CorboAddress);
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
   retains a consumable/droppable handle and never writes a result. */
uint32_t corbo_task_spawn(CorboTask)
    CORBO_NOEXCEPT; /* requires compiler-certified send */
uint32_t corbo_task_spawn_blocking(CorboTask)
    CORBO_NOEXCEPT; /* dedicated worker; never occupies poll workers */
void corbo_task_block_on(CorboTask, CorboStack *result_stack,
                         CorboAddress result)
    CORBO_NOEXCEPT; /* local; allows !send */
uint32_t corbo_task_join(CorboTask, CorboStack *result_stack,
                         CorboAddress result) CORBO_NOEXCEPT;
/* Direct child execution stays on the parent's poll thread. */
CorboPoll corbo_task_poll_child(CorboTask child,
                                CorboContext *parent) CORBO_NOEXCEPT;
uint32_t corbo_task_take(CorboTask, CorboStack *result_stack,
                         CorboAddress result) CORBO_NOEXCEPT;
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
