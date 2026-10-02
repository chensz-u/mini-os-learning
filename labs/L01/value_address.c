#include <assert.h>
#include <inttypes.h>
#include <stdint.h>
#include <stdio.h>

int main(void) {
    int value = 42;
    int copy = value;
    int *p = &value;
    uintptr_t address_bits = (uintptr_t)p;
    printf("before value=%d copy=%d p=%p &value=%p bits=0x%" PRIxPTR "\n",
           value, copy, (void *)p, (void *)&value, address_bits);
    *p = 7;
    printf("after value=%d copy=%d p=%p &value=%p\n",
           value, copy, (void *)p, (void *)&value);
    assert(value == 7 && copy == 42 && p == &value);
    return 0;
}
