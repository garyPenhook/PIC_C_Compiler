// results: fail:2 count:2 done:2
// expect: fail=0 count=6 done=1
// XC8's qualifiers that say where an object goes (DS-50002737L 5.3.9). `__persistent` objects are not cleared at start-up,
// so they keep what they held before a reset; the rest are cleared or initialised again. `__near`, `__far` and `__bank`
// change nothing, as in XC8 without -maddrqual.
#include <xc.h>
#include "conf.h"

__persistent unsigned char boots;
static __persistent unsigned int magic;
unsigned char __persistent history[20];
unsigned char before[8], after[8];      /* neighbours that are cleared */
unsigned char again = 7;
__near unsigned char quick;
unsigned int __far distant;
__bank(1) unsigned char banked;

static unsigned char bump(void)
{
    static __persistent unsigned char calls;
    if (magic != 0xBEEF)
        calls = 0;
    return ++calls;
}

int main(void)
{
    unsigned char i, ok = 1, n;
    if (magic != 0xBEEF) {              /* the first time round: RAM holds anything */
        boots = 0;
        for (i = 0; i < 20; i++)
            history[i] = 0;
    }
    n = bump();
    magic = 0xBEEF;
    history[boots] = 0x40 + boots;
    boots++;
    for (i = 0; i < 8; i++) {
        if (before[i] || after[i])
            ok = 0;
        before[i] = after[i] = 0xFF;
    }
    if (again != 7)
        ok = 0;
    again = 0;
    if (boots < 3) {
        if (!ok)
            done = 2;
        asm("reset");
    }
    CHECK(ok);
    CHECK(boots == 3);
    CHECK(n == 3);
    CHECK(history[0] == 0x40 && history[1] == 0x41 && history[2] == 0x42 && history[3] == 0);
    quick = 3;
    distant = 400;
    banked = 5;
    CHECK(quick == 3 && distant == 400);
    CHECK(banked == 5);
    done = 1;
    return 0;
}
