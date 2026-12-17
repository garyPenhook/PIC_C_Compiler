// results: fail:2 count:2 done:2
// expect: fail=0 done=1
// std: c23
// no-oracle
// `<stdckdint.h>` (C23 7.20): `ckd_add`, `ckd_sub` and `ckd_mul` over every size of operand and result. Expected values are
// those of the host's `gcc -std=c23` (the same file builds there with -DHOST).
#include <stdckdint.h>
#include <stdint.h>
#include "conf.h"

/* r is stored wrapped, and the return value says whether the exact result did not fit */
#define T(fn, rt, a, b, want, ovf) \
    do { \
        rt r = 77; \
        bool o = fn(&r, a, b); \
        CHECK(o == (ovf) && r == (rt)(want)); \
    } while (0)

static int calls;
static int one(void)
{
    calls++;
    return 100;
}

int main(void)
{
    int8_t s8; uint8_t u8; int16_t s16; uint16_t u16; int32_t s32; uint32_t u32; int64_t s64; uint64_t u64;
    (void)s8; (void)u8; (void)s16; (void)u16; (void)s32; (void)u32; (void)s64; (void)u64;

    /* no overflow */
    T(ckd_add, int16_t, 2, 3, 5, false);
    T(ckd_sub, int16_t, 2, 3, -1, false);
    T(ckd_mul, int16_t, -7, 6, -42, false);
    T(ckd_add, int32_t, 2000000000, 100000000, 2100000000, false);
    T(ckd_mul, int64_t, 3000000000LL, -3, -9000000000LL, false);
    /* result type narrower than the operands */
    T(ckd_add, uint8_t, 200, 55, 255, false);
    T(ckd_add, uint8_t, 200, 56, 0, true);
    T(ckd_add, int8_t, 100, 27, 127, false);
    T(ckd_add, int8_t, 100, 28, -128, true);
    T(ckd_sub, int8_t, -100, 28, -128, false);
    T(ckd_sub, int8_t, -100, 29, 127, true);
    T(ckd_sub, uint8_t, 3, 4, 255, true);
    T(ckd_sub, uint8_t, 4, 4, 0, false);
    T(ckd_mul, uint8_t, 16, 16, 0, true);
    T(ckd_mul, uint8_t, 15, 17, 255, false);
    T(ckd_mul, int8_t, -64, 2, -128, false);
    T(ckd_mul, int8_t, -64, -2, -128, true);
    /* mixed signedness */
    T(ckd_add, uint16_t, -1, 2, 1, false);
    T(ckd_add, uint16_t, -2, 1, 65535, true);
    T(ckd_sub, int16_t, (uint16_t)65535, 0, -1, true);
    T(ckd_add, uint16_t, (int16_t)-5, (uint16_t)7, 2, false);
    T(ckd_mul, uint16_t, -1, 0, 0, false);
    T(ckd_mul, uint16_t, -1, 2, 65534, true);
    /* 16, 32 and 64 bits at the edges */
    T(ckd_add, int16_t, 32767, 1, -32768, true);
    T(ckd_sub, int16_t, -32768, 1, 32767, true);
    T(ckd_mul, int16_t, 256, 128, -32768, true);
    T(ckd_mul, int16_t, 256, -128, -32768, false);
    T(ckd_add, uint16_t, 65535, 1, 0, true);
    T(ckd_add, int32_t, 2147483647L, 1, -2147483647L - 1, true);
    T(ckd_add, uint32_t, 4294967295UL, 1, 0, true);
    T(ckd_sub, uint32_t, 0, 1, 4294967295UL, true);
    T(ckd_mul, uint32_t, 65536UL, 65536UL, 0, true);
    T(ckd_mul, uint32_t, 65535UL, 65537UL, 4294967295UL, false);
    T(ckd_mul, int32_t, -65536L, 32768L, -2147483647L - 1, false);
    T(ckd_add, int64_t, 9223372036854775807LL, 1, -9223372036854775807LL - 1, true);
    T(ckd_add, uint64_t, 18446744073709551615ULL, 1, 0, true);
    T(ckd_sub, uint64_t, 0, 1, 18446744073709551615ULL, true);
    T(ckd_mul, uint64_t, 4294967296ULL, 4294967296ULL, 0, true);
    T(ckd_mul, uint64_t, 4294967295ULL, 4294967297ULL, 18446744073709551615ULL, false);
    T(ckd_mul, int64_t, -4294967296LL, 2147483648LL, -9223372036854775807LL - 1, false);
    T(ckd_sub, int64_t, -9223372036854775807LL - 1, 1, 9223372036854775807LL, true);
    /* a wide operand, a narrow result */
    T(ckd_add, uint8_t, 4294967295UL, 1, 0, true);
    T(ckd_add, uint32_t, (uint64_t)1 << 40, 0, 0, true);
    T(ckd_add, int16_t, (int64_t)-5, (int8_t)3, -2, false);
    /* each argument is evaluated once */
    {
        int16_t r = 0;
        bool o = ckd_add(&r, one(), one());
        CHECK(!o && r == 200 && calls == 2);
    }
    done = 1;
    return 0;
}
