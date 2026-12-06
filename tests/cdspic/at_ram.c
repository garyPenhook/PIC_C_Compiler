// results: fail:2 count:2 done:2
// expect: fail=0 count=6 done=1
// An object placed with `__at` in the dsPIC33's RAM (which starts at 0x1000) keeps its bytes: nothing the compiler places,
// no variable, temporary or the stack, goes there, and start-up does not clear it. A range that starts or ends on an odd
// address leaves the bytes beside it to the program.
#include <string.h>
#include "conf.h"

volatile unsigned char low[16] __at(0x1000);
volatile unsigned char odd[5] __at(0x1021);
volatile unsigned int words[4] __at(0x1100);
extern volatile __bit flag __at(0x1030UL * 8 + 3);
volatile unsigned char flags_byte __at(0x1030);
unsigned char work[40];
unsigned char back[16];
unsigned long sum;

static unsigned int deep(unsigned char n) { unsigned char pad[6]; pad[n % 6] = n; return n ? pad[n % 6] + deep(n - 1) : 0; }

int main(void)
{
    unsigned char i, ok = 1;
    for (i = 0; i < 16; i++)
        low[i] = 0xA0 + i;
    for (i = 0; i < 5; i++)
        odd[i] = 0x30 + i;
    for (i = 0; i < 4; i++)
        words[i] = 0x1111 * (i + 1);
    flags_byte = 0;
    flag = 1;
    for (i = 0; i < 40; i++)
        work[i] = i * 3;
    for (i = 0; i < 40; i++)
        sum += work[i];
    sum += deep(60);
    for (i = 0; i < 16; i++)
        if (low[i] != 0xA0 + i)
            ok = 0;
    CHECK(ok);
    ok = 1;
    for (i = 0; i < 5; i++)
        if (odd[i] != 0x30 + i)
            ok = 0;
    CHECK(ok);
    CHECK(words[0] == 0x1111 && words[3] == 0x4444);
    CHECK(flags_byte == 8);
    memcpy(back, (const void *)low, 16);
    CHECK(back[0] == 0xA0 && back[15] == 0xAF);
    CHECK(sum == 4170UL);
    done = 1;
    return 0;
}
