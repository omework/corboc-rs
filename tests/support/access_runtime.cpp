#include "../../src/backend/support.hpp"
#include <cassert>
#include <new>
#include <string>
static bool fail_allocation = false;
void *operator new(std::size_t n) {
  if (fail_allocation)
    throw std::bad_alloc();
  if (auto *p = std::malloc(n ? n : 1))
    return p;
  throw std::bad_alloc();
}
void operator delete(void *p) noexcept { std::free(p); }
void operator delete(void *p, std::size_t) noexcept { std::free(p); }
static_assert(noexcept(corbo_stack_open(1)),
              "runtime C ABI must not propagate exceptions");
int main(int argc, char **argv) {
  if (argc > 1 && std::string(argv[1]) == "allocation") {
    fail_allocation = true;
    corbo_stack_open(4096);
    return 3;
  }
  using namespace corbo_generated;
  auto *s = corbo_stack_open(1024 * 1024);
  auto page = corbo_stack_info(s).page_size;
  Ref root;
  reserve(s, root, page * 3, 8, page);
  auto *reserved = corbo_address_pointer(s, root.address, 0, page * 3, 8);
  assert(reserved == root.data);
  auto owner = view(s, root, page * 2, 8, 8);
  auto child = view(s, owner, 4, 4, 4);
  assert(owner.data == root.data + page * 2);
  assert(child.data == owner.data + 4);
  assert(argument_payload(owner) == owner.data);
  assert(corbo_stack_info(s).committed_bytes == 0);
  // Non-null roots exist before backing; derived access commits only its span.
  store(s, owner, K{64, 0}, 5);
  assert(corbo_stack_info(s).committed_bytes == page);
  assert(corbo_address_pointer(s, root.address, 0, page * 3, 8) == reserved);
  assert(corbo_stack_info(s).committed_bytes == page);
  if (argc > 1 && std::string(argv[1]) == "bounds") {
    load(s, child, K{64, 0});
    return 3;
  }
  if (argc > 1 && std::string(argv[1]) == "tail") {
    corbo_address_pointer(s, root.address, page * 3, 1, 1);
    return 3;
  }
  store(s, child, K{32, 0}, 9);
  assert(load(s, owner, K{64, 0}) == ((uint64_t(9) << 32) | 5));
  auto stale = root.address;
  release(s, root);
  if (argc > 1 && std::string(argv[1]) == "stale") {
    corbo_address_pointer(s, stale, 0, 8, 8);
    return 3;
  }
  corbo_stack_reclaim(s);
  corbo_stack_close(s);
}
