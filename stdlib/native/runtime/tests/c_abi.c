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
  CorboAddress holder = corbo_stack_reserve(stack, 16, 8, 0);
  CorboAddress empty = corbo_address_derive(stack, value, 0, 0, 8);
  CorboPositionBinding position = {{stack, empty}, {stack, value}};
  corbo_position_binding_set(stack, holder, 0, position);
  CorboBinding prepared = corbo_position_prepare(stack, holder, 0, 8, 8);
  position = corbo_position_commit(stack, holder, 0, prepared);
  if (corbo_address_info(stack, position.current.address).size != 8 ||
      position.growth_limit.address.slot != value.slot)
    return 2;
  corbo_stack_release(stack, holder);
  corbo_stack_release(stack, value);
  corbo_stack_close(stack);
  corbo_runtime_close(runtime);
  return 0;
}
