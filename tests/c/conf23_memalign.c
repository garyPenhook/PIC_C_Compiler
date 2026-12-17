// results: fail:2 count:2 done:2
// expect: fail=0 done=1
// std: c23
// no-oracle
// `memalignment` (C23 7.24.2.1) and `unreachable` (7.21). The addresses are the target's, so the checks are of the rule: the
// largest power of two that divides the address.
#include <stddef.h>
#include <stdlib.h>
#include "conf.h"

static char buf[16];
static const char rom[] = "flash";

static int pick(int x)
{
    switch (x) {
    case 0: return 10;
    case 1: return 11;
    default: unreachable();
    }
}

int main(void)
{
    size_t a;
    int i;

    CHECK(memalignment(0) == 0 && memalignment(nullptr) == 0);
    for (i = 0; i < 8; i++) {
        a = memalignment(buf + i);
        /* a power of two that divides the address, and the next power of two does not */
        CHECK(a != 0 && (a & (a - 1)) == 0);
        CHECK(((unsigned long)(buf + i) & (a - 1)) == 0 && ((unsigned long)(buf + i) & a) != 0);
    }
    CHECK(memalignment(buf + 1) == 1 || memalignment(buf) == 1); /* of two neighbours, one has an odd address */
    CHECK(memalignment(rom) != 0 && (memalignment(rom) & (memalignment(rom) - 1)) == 0);
    CHECK(memalignment((void *)0x40) == 0x40 && memalignment((const void *)0x1000) == 0x1000);
    CHECK(memalignment((void *)0x46) == 2 && memalignment((void *)0x8000) == 0x8000);

    CHECK(pick(0) == 10 && pick(1) == 11);
    done = 1;
    return 0;
}
