// results: fail:2 count:2 done:2
// expect: fail=0 done=1
// std: c23
// no-oracle
// <stdbit.h> (C23 7.18): every function for each unsigned type, against a plain bit-by-bit reference, and the type-generic
// macros. The same file is built with the host's `gcc -std=c23` to check the reference itself.
#include <stdbit.h>
#include "conf.h"

typedef unsigned long u64; /* the reference works on 32 bits: a 64-bit one costs the simulator too much */

static unsigned bit(u64 x, unsigned i) { return (unsigned)((x >> i) & 1); }

/* reference: W is the width, v the value as u64 */
static unsigned r_lz(u64 v, unsigned w) { unsigned n = 0; while (n < w && !bit(v, w - 1 - n)) n++; return n; }
static unsigned r_lo(u64 v, unsigned w) { unsigned n = 0; while (n < w && bit(v, w - 1 - n)) n++; return n; }
static unsigned r_tz(u64 v, unsigned w) { unsigned n = 0; while (n < w && !bit(v, n)) n++; return n; }
static unsigned r_to(u64 v, unsigned w) { unsigned n = 0; while (n < w && bit(v, n)) n++; return n; }
static unsigned r_ones(u64 v, unsigned w) { unsigned n = 0, i; for (i = 0; i < w; i++) n += bit(v, i); return n; }
static unsigned r_fl1(u64 v, unsigned w) { unsigned n = r_lz(v, w); return n == w ? 0 : n + 1; }
static unsigned r_fl0(u64 v, unsigned w) { unsigned n = r_lo(v, w); return n == w ? 0 : n + 1; }
static unsigned r_ft1(u64 v, unsigned w) { unsigned n = r_tz(v, w); return n == w ? 0 : n + 1; }
static unsigned r_ft0(u64 v, unsigned w) { unsigned n = r_to(v, w); return n == w ? 0 : n + 1; }
static u64 r_floor(u64 v, unsigned w) { return v ? (u64)1 << (w - r_lz(v, w) - 1) : 0; }
static u64 r_ceil(u64 v, unsigned w) { u64 p = 1; while (p < v) p <<= 1; (void)w; return p; }

#define ALL(S, T, W) \
    static int check_##S(T x) \
    { \
        u64 v = (u64)x; \
        if (stdc_leading_zeros_##S(x) != r_lz(v, W)) return 1; \
        if (stdc_leading_ones_##S(x) != r_lo(v, W)) return 2; \
        if (stdc_trailing_zeros_##S(x) != r_tz(v, W)) return 3; \
        if (stdc_trailing_ones_##S(x) != r_to(v, W)) return 4; \
        if (stdc_first_leading_zero_##S(x) != r_fl0(v, W)) return 5; \
        if (stdc_first_leading_one_##S(x) != r_fl1(v, W)) return 6; \
        if (stdc_first_trailing_zero_##S(x) != r_ft0(v, W)) return 7; \
        if (stdc_first_trailing_one_##S(x) != r_ft1(v, W)) return 8; \
        if (stdc_count_zeros_##S(x) != W - r_ones(v, W)) return 9; \
        if (stdc_count_ones_##S(x) != r_ones(v, W)) return 10; \
        if (stdc_has_single_bit_##S(x) != (r_ones(v, W) == 1)) return 11; \
        if (stdc_bit_width_##S(x) != W - r_lz(v, W)) return 12; \
        if ((u64)stdc_bit_floor_##S(x) != r_floor(v, W)) return 13; \
        if (v <= ((u64)1 << (W - 1)) && (u64)stdc_bit_ceil_##S(x) != r_ceil(v, W)) return 14; \
        return 0; \
    }

ALL(uc, unsigned char, 8)
ALL(us, unsigned short, 16)
ALL(ui, unsigned int, sizeof(unsigned int) * 8)
ALL(ul, unsigned long, sizeof(unsigned long) * 8)

int main(void)
{
    unsigned i;
    unsigned char c;
    union { unsigned long l; unsigned char b[4]; } u;

    /* 8-bit values around every bit position and a few odd ones; the wider types at the edges of each position (the
       reference is slow, and the simulator has a budget) */
    for (i = 0; i < 8; i++) {
        c = (unsigned char)(1u << i);
        CHECK(check_uc(c) == 0 && check_uc((unsigned char)(c - 1)) == 0 && check_uc((unsigned char)~c) == 0);
    }
    CHECK(check_uc(0) == 0 && check_uc(255) == 0 && check_uc(0x5A) == 0 && check_uc(0xA5) == 0 && check_uc(7) == 0);
    for (i = 0; i < 32; i += 3) {
        u64 p = (u64)1 << i;
        if (i < sizeof(unsigned) * 8) { CHECK(check_us((unsigned short)p) == 0); CHECK(check_ui((unsigned int)(p + 1)) == 0); }
        if (i < sizeof(unsigned long) * 8) CHECK(check_ul((unsigned long)(p - 1)) == 0);
    }
    CHECK(check_us(0) == 0 && check_ui(0) == 0 && check_ul(0) == 0);
    /* 64 bits, by value */
    {
        unsigned long long a = 0x00FF00FF12345678ull, b = 0x8000000000000001ull, z = 0, h = 0x100000000ull;
        CHECK(stdc_leading_zeros_ull(a) == 8 && stdc_leading_ones_ull(b) == 1 && stdc_leading_ones_ull(~z) == 64);
        CHECK(stdc_trailing_zeros_ull(a) == 3 && stdc_trailing_zeros_ull(h) == 32 && stdc_trailing_zeros_ull(z) == 64);
        CHECK(stdc_trailing_ones_ull(b) == 1 && stdc_trailing_ones_ull(~z) == 64 && stdc_leading_zeros_ull(z) == 64);
        CHECK(stdc_first_leading_one_ull(a) == 9 && stdc_first_leading_zero_ull(b) == 2 && stdc_first_leading_zero_ull(~z) == 0);
        CHECK(stdc_first_trailing_one_ull(h) == 33 && stdc_first_trailing_zero_ull(b) == 2 && stdc_first_trailing_one_ull(z) == 0);
        CHECK(stdc_count_ones_ull(a) == 29 && stdc_count_ones_ull(b) == 2 && stdc_count_zeros_ull(a) == 35);
        CHECK(stdc_has_single_bit_ull(h) && !stdc_has_single_bit_ull(b) && !stdc_has_single_bit_ull(z));
        CHECK(stdc_bit_width_ull(a) == 56 && stdc_bit_width_ull(z) == 0 && stdc_bit_width_ull(h) == 33);
        CHECK(stdc_bit_floor_ull(a) == 0x0080000000000000ull && stdc_bit_floor_ull(z) == 0);
        CHECK(stdc_bit_ceil_ull(h + 1) == 0x200000000ull && stdc_bit_ceil_ull(h) == h && stdc_bit_ceil_ull(z) == 1);
    }

    /* the generic macros pick by type and keep the type of the result */
    CHECK(stdc_leading_zeros((unsigned char)1) == 7);
    CHECK(stdc_leading_zeros((unsigned short)1) == 15);
    CHECK(stdc_leading_zeros(1u) == sizeof(int) * 8 - 1);
    CHECK(stdc_leading_zeros(1ul) == sizeof(long) * 8 - 1);
    CHECK(stdc_leading_zeros(1ull) == 63);
    CHECK(stdc_count_ones(0xF0F0u) == 8 && stdc_count_ones(0xF0F0F0F0ul) == 16 && stdc_count_zeros((unsigned char)3) == 6);
    CHECK(stdc_bit_width(1000u) == 10 && stdc_first_leading_one(0x10u) == sizeof(int) * 8 - 4 && stdc_first_trailing_one(0x10u) == 5);
    CHECK(stdc_has_single_bit(64u) && !stdc_has_single_bit(0u) && !stdc_has_single_bit(6ul));
    CHECK(sizeof(stdc_bit_floor((unsigned char)9)) == 1 && stdc_bit_floor((unsigned char)9) == 8);
    CHECK(sizeof(stdc_bit_ceil(9ul)) == sizeof(long) && stdc_bit_ceil(9ul) == 16 && stdc_bit_ceil(0u) == 1);
    CHECK(stdc_bit_ceil((unsigned short)300) == 512 && stdc_bit_floor(0x1234567890ull) == 0x1000000000ull);
    CHECK(_Generic(stdc_count_ones(1u), unsigned int: 1, default: 0));
    CHECK(_Generic(stdc_bit_floor(1u), unsigned int: 1, default: 0));
    CHECK(_Generic(stdc_bit_floor(1ul), unsigned long: 1, default: 0));

    /* the macros of the header */
    CHECK(__STDC_VERSION_STDBIT_H__ == 202311L);
    CHECK(__STDC_ENDIAN_NATIVE__ == __STDC_ENDIAN_LITTLE__ && __STDC_ENDIAN_LITTLE__ != __STDC_ENDIAN_BIG__);
    u.l = 0x04030201ul;
    CHECK(u.b[0] == 1 && u.b[3] == 4); /* the native order really is little-endian */

    done = 1;
    return 0;
}
