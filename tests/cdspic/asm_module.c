// results: fail:2 count:2 done:2
// also: asm_module_swap.S
// no-oracle
// expect: fail=0 count=7 done=1
// A program with an assembly module (assembled by xc-dsc-as). A routine the module defines as `_name:` is the C function
// `name`; the module reads and writes C objects by their assembly names, `C_name`. It keeps no data of its own.
#include "conf.h"

void swap(void);
void sum(void);
void count_up(void);

unsigned char left, right;              /* not written volatile: naming them in a module makes them so */
volatile unsigned char table[8];
unsigned int total;
unsigned char calls;
unsigned char work[120], more[40];

int main(void)
{
    unsigned char i, ok;
    void (*through)(void) = count_up;
    for (i = 0; i < 120; i++)
        work[i] = i;
    for (i = 0; i < 40; i++)
        more[i] = 200 + i;
    for (i = 0; i < 8; i++)
        table[i] = i + 1;
    left = 3;
    right = 9;
    swap();
    CHECK(left == 9 && right == 3);
    sum();
    CHECK(total == 36);
    count_up();
    count_up();
    through();
    CHECK(calls == 3);
    swap();
    CHECK(left == 3 && right == 9);
    for (ok = 1, i = 0; i < 120; i++)
        if (work[i] != i)
            ok = 0;
    CHECK(ok);
    for (ok = 1, i = 0; i < 40; i++)
        if (more[i] != (unsigned char)(200 + i))
            ok = 0;
    CHECK(ok);
    sum();
    CHECK(total == 36);
    done = 1;
    return 0;
}
