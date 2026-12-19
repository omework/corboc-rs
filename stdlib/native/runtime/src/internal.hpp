#ifndef CORBO_RUNTIME_INTERNAL_HPP
#define CORBO_RUNTIME_INTERNAL_HPP
#include "corbo/runtime.h"
#include <algorithm>
#include <atomic>
#include <condition_variable>
#include <cstdio>
#include <cstdlib>
#include <deque>
#include <functional>
#include <limits>
#include <map>
#include <memory>
#include <mutex>
#include <thread>
#include <tuple>
#include <unordered_map>
#include <vector>
static_assert(sizeof(void *) == 8 && sizeof(size_t) == 8 &&
                  sizeof(uint64_t) == 8,
              "Corbo runtime requires a supported 64-bit target");
namespace corbo {
[[noreturn]] inline void fail(const char *message) {
  std::fprintf(stderr, "corbo runtime: %s\n", message);
  std::fflush(stderr);
  std::abort();
}
inline uint64_t add(uint64_t a, uint64_t b) {
  if (b > UINT64_MAX - a)
    fail("integer overflow");
  return a + b;
}
inline bool power2(uint64_t n) { return n && !(n & (n - 1)); }
inline uint64_t aligned(uint64_t n, uint64_t a) {
  if (!power2(a))
    fail("invalid alignment");
  return add(n, a - 1) & ~(a - 1);
}
uint64_t identity();
uint64_t page_size();
uint64_t default_capacity();
uint8_t *map(uint64_t bytes);
void unmap(uint8_t *, uint64_t bytes);
void commit(uint8_t *, uint64_t offset, uint64_t bytes);
void decommit(uint8_t *, uint64_t offset, uint64_t bytes);
/* Internal pointer lookup is pure: generated typed callbacks commit actual
 * spans. */
void *pointer(CorboStack *, CorboAddress);
} // namespace corbo
#endif
