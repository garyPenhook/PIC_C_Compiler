// results: fail:2 count:2 done:2
// expect: fail=0 count=7 done=1
// An object placed with `__at` in general-purpose RAM keeps its bytes: no variable, temporary or stack of the compiler
// goes there. The enhanced mid-range banks hold GPR at 20h-6Fh, A0h-EFh, 120h-16Fh (80 bytes each); every part of the
// family has these three and the 16 bytes of common RAM at 70h-7Fh.
#include <string.h>
#include "conf.h"

volatile unsigned char low[16] __at(0x030);
volatile unsigned char banked[8] __at(0x0A0);
extern volatile __bit flag __at(0x040 * 8 + 3);
volatile unsigned char flags_byte __at(0x040);
volatile unsigned char mirrored[4] __at(0x0F4);   /* common RAM as bank 1 sees it: the bytes at 74h-77h in every bank */
unsigned char work[40];
struct pt { int x, y; };
volatile struct pt fixed __at(0x120);
struct pt copy;
unsigned long sum;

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
    CHECK(sum == 2340UL);
    fixed.x = -5;
    fixed.y = 300;
    copy = fixed;
    CHECK(copy.x == -5 && copy.y == 300);
    for (i = 0; i < 4; i++)
        mirrored[i] = 0x90 + i;
    for (i = 0; i < 40; i++)
        work[i] = i;
    for (ok = 1, i = 0; i < 4; i++)
        if (mirrored[i] != 0x90 + i)
            ok = 0;
    CHECK(ok);
    memcpy(work, (const void *)banked, 8);
    CHECK(work[0] == 0x50 && work[7] == 0x57);
    done = 1;
    return 0;
}
