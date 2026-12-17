// results: fail:2 count:2 done:2
// expect: fail=0 done=1
// std: c23
// no-oracle
// Identifiers of letters beyond ASCII, as UTF-8 or as universal character names (C23 6.4.3, UAX #31): the two spellings of a
// character are one name, and a name of either kind can be a global, a static, a function, a member and a macro. The target's
// own compiler is no oracle for C23.
#include "conf.h"

int π = 3;
static int größe = 10;
static const unsigned char 表[3] = { 4, 5, 6 };
struct 点 { int x, ŷ; };

static int 加(int ä, int b)
{
    return ä + b;
}

#define 二倍(v) ((v) * 2)

int main(void)
{
    struct 点 p = { 1, 2 };
    int caf\u00e9 = 8;
    CHECK(π == 3);
    CHECK(π + größe == 13);
    CHECK(表[0] + 表[2] == 10);
    CHECK(加(2, 3) == 5);
    CHECK(p.x + p.ŷ == 3);
    CHECK(café == 8);
    CHECK(caf\u00e9 + 1 == 9);
    CHECK(二倍(π) == 6);
    done = 1;
    return 0;
}
