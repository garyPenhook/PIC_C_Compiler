// results: fail:2 count:2 sum:4 done:2
// expect: fail=0 count=20 sum=22730626 done=1
// XC8 4.00 fails `(ten - 20) % 8 == -2`, which C99 6.5.5 and a host compiler have true.
// oracle-skip: fail
// Unsigned division and remainder by a constant power of two, which the compiler turns into a shift and a mask: every
// width, the edge values, a narrow operand promoted to int, and a sum over a range so that a wrong bit anywhere shows.
#include "conf.h"

volatile unsigned char b = 255;
volatile unsigned int w = 65535u;
volatile __uint24 t = 0xABCDEFu;
volatile unsigned long l = 0xFEDCBA98ul;
unsigned long sum;
volatile unsigned char seven = 7, ten = 10;
volatile signed char minus9 = -9;
volatile int minus100 = -100;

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
    /* signed in C and never negative: made unsigned */
    CHECK((b + 1) % 8 == 0 && (b + 1) / 8 == 32 && (seven + 1) % 8 == 0 && (seven + b) % 16 == 6);
    CHECK((b + 1) % 256 == 0 && (b + b) % 512 == 510 && (b + b) / 256 == 1 && (b * 100) % 16 == 12);
    CHECK((unsigned char)(b + ten) % 16 == 9 && (b & 0x7F) % 4 == 3 && ((b + 1) % 32 + 1) % 8 == 1);
    CHECK((long)(b + 1) % 128L == 0L && (long)w / 16L == 4095L && (long)w % 16L == 15L);
    /* may be negative: the remainder keeps the sign of the dividend and the quotient rounds toward zero */
    CHECK((ten - 20) % 8 == -2 && (ten - 20) / 8 == -1 && (seven - ten) % 2 == -1);
    CHECK(minus9 % 8 == -1 && minus9 / 8 == -1 && (signed char)b % 8 == -1);
    CHECK(minus100 % 16 == -4 && minus100 / 16 == -6 && (minus100 + 1) % 8 == -3);
    /* unsigned remainders wider than the mask */
    CHECK(l % 8ul == 0 && l % 256ul == 0x98ul && t % 32u == 15u && w % 512u == 511u);
    done = 1;
    return 0;
}
