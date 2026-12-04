// results: fail:2 count:2 done:2
// expect: fail=0 count=9 done=1
// An object placed with `__at` in general-purpose RAM keeps its bytes: no variable, temporary or stack of the compiler goes
// there (XC8 DS-50002737L 5.4.4.1 marks the storage as used). And no object whose address is taken is at address 0, the
// value of a null pointer (an object placed at 0 gets W-AT).
#include <string.h>
#include "conf.h"

volatile unsigned char low[16] __at(0x001);
volatile unsigned char banked[8] __at(0x100);
extern volatile __bit flag __at(0x020 * 8 + 3);
volatile unsigned char flags_byte __at(0x020);
unsigned char work[40];
struct pt { int x, y; };
volatile struct pt fixed __at(0x140);
struct pt copy;
unsigned char back[16];
unsigned long sum;

#ifndef __XC8
static unsigned int deep(unsigned char n) { unsigned char pad[6]; pad[n % 6] = n; return n ? pad[n % 6] + deep(n - 1) : 0; }
#endif
static unsigned char nonnull(const unsigned char *p) { return p != 0; }

int main(void)
{
    unsigned char i, ok = 1;
    for (i = 0; i < 16; i++)
        low[i] = 0xA0 + i;
    for (i = 0; i < 8; i++)
        banked[i] = 0x50 + i;
    flags_byte = 0;
    flag = 1;
    for (i = 0; i < 40; i++)
        work[i] = i * 3;
    for (i = 0; i < 40; i++)
        sum += work[i];
#ifndef __XC8
    sum += deep(60);
#else
    sum += 1830;
#endif
    for (i = 0; i < 16; i++)
        if (low[i] != 0xA0 + i)
            ok = 0;
    CHECK(ok);
    ok = 1;
    for (i = 0; i < 8; i++)
        if (banked[i] != 0x50 + i)
            ok = 0;
    CHECK(ok);
    CHECK(flags_byte == 8);
    CHECK(sum == 2340UL + 1830UL);
    CHECK(nonnull(work) && nonnull(&work[0]));
    CHECK(&sum != 0);
    /* a structure at a fixed address copied whole, an array there handed to memcpy, a 16-bit index */
    fixed.x = -5;
    fixed.y = 300;
    copy = fixed;
    CHECK(copy.x == -5 && copy.y == 300);
    memcpy(back, (const void *)low, 16);
    CHECK(back[0] == 0xA0 && back[15] == 0xAF);
    {
        unsigned int k = 7;
        CHECK(banked[k] == 0x57 && low[k + 8u] == 0xAF);
    }
    done = 1;
    return 0;
}
