#include "internal.hpp"
#if defined(_WIN32)
#ifndef NOMINMAX
#define NOMINMAX
#endif
#include <windows.h>
#else
#include <sys/mman.h>
#include <unistd.h>
#if defined(__APPLE__)
#include <mach/mach.h>
#endif
#endif
namespace corbo {
uint64_t identity() {
  static std::atomic<uint64_t> next{1};
  auto n = next.load();
  do {
    if (n == UINT64_MAX)
      fail("identity space exhausted");
  } while (!next.compare_exchange_weak(n, n + 1));
  return n;
}
uint64_t page_size() {
#ifdef _WIN32
  SYSTEM_INFO info{};
  GetSystemInfo(&info);
  uint64_t n = info.dwPageSize;
#else
  auto raw = sysconf(_SC_PAGESIZE);
  if (raw <= 0)
    fail("cannot determine page size");
  uint64_t n = raw;
#endif
  if (!power2(n))
    fail("invalid OS page size");
  return n;
}
uint64_t default_capacity() {
  uint64_t cpus = std::max(1u, std::thread::hardware_concurrency()), bytes;
#ifdef _WIN32
  MEMORYSTATUSEX m{};
  m.dwLength = sizeof m;
  if (!GlobalMemoryStatusEx(&m))
    fail("cannot determine available memory");
  bytes = m.ullAvailPhys;
#elif defined(__APPLE__)
  vm_statistics64_data_t m{};
  mach_msg_type_number_t count = HOST_VM_INFO64_COUNT;
  auto host = mach_host_self();
  auto status = host_statistics64(host, HOST_VM_INFO64,
                                  reinterpret_cast<host_info64_t>(&m), &count);
  mach_port_deallocate(mach_task_self(), host);
  if (status != KERN_SUCCESS)
    fail("cannot determine available memory");
  uint64_t pages = add(m.free_count, m.inactive_count), page = page_size();
  if (pages > UINT64_MAX / page)
    fail("memory capacity overflow");
  bytes = pages * page;
#else
  auto pages = sysconf(_SC_AVPHYS_PAGES);
  if (pages <= 0)
    fail("cannot determine available memory");
  auto page = page_size();
  if (uint64_t(pages) > UINT64_MAX / page)
    fail("memory capacity overflow");
  bytes = uint64_t(pages) * page;
#endif
  auto result = bytes / cpus;
  if (!result)
    fail("empty default datastack");
  return result;
}
uint8_t *map(uint64_t bytes) {
#ifdef _WIN32
  auto p = VirtualAlloc(nullptr, size_t(bytes), MEM_RESERVE, PAGE_NOACCESS);
  if (!p)
    fail("virtual reservation failed");
#else
  auto p = mmap(nullptr, size_t(bytes), PROT_NONE, MAP_PRIVATE | MAP_ANONYMOUS,
                -1, 0);
  if (p == MAP_FAILED || !p)
    fail("virtual reservation failed");
#endif
  return static_cast<uint8_t *>(p);
}
void unmap(uint8_t *p, uint64_t bytes) {
#ifdef _WIN32
  (void)bytes;
  if (!VirtualFree(p, 0, MEM_RELEASE))
    fail("virtual release failed");
#else
  if (munmap(p, size_t(bytes)))
    fail("virtual release failed");
#endif
}
void commit(uint8_t *base, uint64_t offset, uint64_t bytes) {
  if (!bytes)
    return;
#ifdef _WIN32
  if (!VirtualAlloc(base + offset, size_t(bytes), MEM_COMMIT, PAGE_READWRITE))
    fail("page commitment failed");
#else
  if (mprotect(base + offset, size_t(bytes), PROT_READ | PROT_WRITE))
    fail("page commitment failed");
#endif
}
void decommit(uint8_t *base, uint64_t offset, uint64_t bytes) {
  if (!bytes)
    return;
#ifdef _WIN32
  if (!VirtualFree(base + offset, size_t(bytes), MEM_DECOMMIT))
    fail("page decommit failed");
#else
  /* Replace only pages inside our own reserved mapping. This preserves virtual
     addresses, discards backing and guarantees fresh zero pages on recommit. */
  if (mmap(base + offset, size_t(bytes), PROT_NONE,
           MAP_PRIVATE | MAP_ANONYMOUS | MAP_FIXED, -1, 0) == MAP_FAILED)
    fail("page decommit failed");
#endif
}
} // namespace corbo
