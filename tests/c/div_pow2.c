// results: fail:2 count:2 sum:4 done:2
// expect: fail=0 count=12 sum=22730626 done=1
// Unsigned division and remainder by a constant power of two, which the compiler turns into a shift and a mask: every
// width, the edge values, a narrow operand promoted to int, and a sum over a range so that a wrong bit anywhere shows.
#include "conf.h"

volatile unsigned char b = 255;
volatile unsigned int w = 65535u;
volatile __uint24 t = 0xABCDEFu;
volatile unsigned long l = 0xFEDCBA98ul;
unsigned long sum;

int main(void)
{
    unsigned int i;
    CHECK(b / 2u == 127 && b % 2u == 1 && b / 128u == 1 && b % 128u == 127);
    CHECK(b / 4 == 63 && b % 4 == 3);               /* b promotes to int, the divisor is int: still non-negative */
    CHECK(w / 256u == 255 && w % 256u == 255 && w / 32768u == 1 && w % 32768u == 32767);
    CHECK(w / 2u == 32767 && w % 8u == 7);
    CHECK(t / 16u == 0xABCDEu && t % 16u == 0xFu && t / 0x10000u == 0xABu);
    CHECK(l / 0x100ul == 0xFEDCBAul && l % 0x100ul == 0x98ul && l / 0x80000000ul == 1ul);
    CHECK(l % 0x80000000ul == 0x7EDCBA98ul && l / 2ul == 0x7F6E5D4Cul);
    CHECK((unsigned long)(w / 1u) == 65535ul);
    for (i = 0; i < 1000; i++) {
        unsigned int x = i * 65u + 7u;
        sum += x / 4u + x % 4u + x / 64u + x % 1024u;
    }
    for (i = 0; i < 300; i++) {
        unsigned long y = (unsigned long)i * 1234567ul;
        sum += y / 4096ul + y % 512ul;
    }
    CHECK(sum != 0);
    CHECK((0u - 1u) / 2u == 32767u);
    CHECK(b / 1u == 255 && w % 1u == 0);
    CHECK((unsigned char)(b / 16u) == 15);
    done = 1;
    return 0;
}
