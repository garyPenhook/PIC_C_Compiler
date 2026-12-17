// results: fail:2 count:2 done:2
// expect: fail=0 done=1
// std: c23
// no-oracle
// `_BitInt(N)` (C23 6.2.5.2, Modern C 5.7.7): an integer of exactly N bits, not promoted, wrapping at N bits when unsigned.
#include "conf.h"
#include <limits.h>

typedef unsigned _BitInt(3) u3;
typedef _BitInt(5) s5;
typedef unsigned _BitInt(12) u12;
typedef _BitInt(20) s20;
typedef unsigned _BitInt(32) u32b;

struct packed { u3 a; s5 b; u12 c; };

static u12 twice(u12 x) { return x + x; }
static s20 neg(s20 x) { return -x; }

int main(void)
{
    u3 a = 7;
    a = a + 1;                       /* wraps: 8 mod 8 */
    u3 b = 2;
    b -= 3;                          /* 7 */
    s5 c = 15;
    c++;                             /* -16 */
    s5 d = -16;
    d--;                             /* 15 */
    u12 e = 4095;
    e += 2;                          /* 1 */
    s20 f = 500000;
    f = f + f;                       /* 1000000 does not fit 20 bits: -48576 */
    u32b g = 4000000000u;
    g += 500000000u;                 /* wraps at 32 bits */
    CHECK(a == 0 && b == 7 && c == -16 && d == 15 && e == 1);
    CHECK(f == -48576 && g == 205032704u);
    CHECK(sizeof(u3) == 1 && sizeof(s5) == 1 && sizeof(u12) == 2 && sizeof(s20) == 3 && sizeof(u32b) == 4);
    CHECK(sizeof(struct packed) == 4);
    struct packed p = { 5, -3, 4000 };
    p.a += 4;                        /* 9 mod 8 = 1 */
    p.b *= 7;                        /* -21 wraps to 11 */
    p.c <<= 1;                       /* 8000 mod 4096 */
    CHECK(p.a == 1 && p.b == 11 && p.c == 3904);
    CHECK(twice(2100) == 104 && neg(5) == -5 && neg(-524288) == -524288);
    u3 x = 5, y = 3;
    CHECK((x & y) == 1 && (x | y) == 7 && (x ^ y) == 6 && (~x) == 2 && (x >> 1) == 2 && (x << 1) == 2);
    CHECK((x * y) == 7 && (x / y) == 1 && (x % y) == 2 && x > y && !(x < y) && x != y);
    s5 sn = -7;
    CHECK((sn >> 1) == -4 && (sn / 2) == -3 && (sn % 4) == -3 && -sn == 7 && ~sn == 6);
    int wide = 300;
    CHECK(((u3)wide) == 4 && ((s5)wide) == 12 && ((s5)200) == 8 && ((s5)208) == -16 && ((unsigned char)(u12)5000) == 136);
    CHECK(sizeof(x + y) == 1 && sizeof(x + 1) == 2 && sizeof(x + 1L) == 4);
    CHECK((_Generic(x + y, u3: 1, default: 0)) == 1 && (_Generic(x + 1, int: 1, default: 0)) == 1);
    CHECK(5wb == 5 && sizeof(5wb) == 1 && 5uwb == 5u && sizeof(300uwb) == 2 && -1wb < 0);
    CHECK((_Generic(5wb, _BitInt(4): 1, default: 0)) == 1 && (_Generic(5uwb, unsigned _BitInt(3): 1, default: 0)) == 1);
    CHECK(BITINT_MAXWIDTH == 32);
    float fl = 2.5f;
    s5 fromf = (s5)fl;
    CHECK(fromf == 2 && (float)(s5)-3 == -3.0f && (fl + (u3)1) == 3.5f);
    s5 tern = x > y ? 3 : -4;
    CHECK(tern == 3);
    long lg = 70000L;
    CHECK(((u12)lg) == 70000L % 4096 && (u12)lg + 1L == 70000L % 4096 + 1);
    done = 1;
    return 0;
}
