#include "corbo/runtime.h"
#include <assert.h>
int main(void) {
  CorboRuntimeConfig config = {CORBO_RUNTIME_ABI_VERSION, 1, 4096};
  CorboRuntime *runtime = corbo_runtime_open(config);
  CorboStack *stack = corbo_stack_open(4096);
  CorboAddress value = corbo_stack_reserve(stack, 8, 8, 0);
  uint64_t *number = corbo_address_access(stack, value, 0, 8, 8);
  *number = 42;
  if (*number != 42 || corbo_runtime_abi_version() != CORBO_RUNTIME_ABI_VERSION)
    return 1;
  corbo_stack_release(stack, value);
  corbo_stack_close(stack);
  corbo_runtime_close(runtime);
  return 0;
}
