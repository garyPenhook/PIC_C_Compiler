// results: fail:2 count:2 done:2
// expect: fail=0 done=1
// std: c23
// no-oracle
// Bit-fields of `_BitInt` type (C23 6.7.3.2): at most N bits wide, and a read of one is a `_BitInt` of its own width.
#include "conf.h"
struct F { unsigned _BitInt(3) a : 3; signed _BitInt(5) b : 5; unsigned _BitInt(12) c : 10; _BitInt(2) d : 2; unsigned char e; };
int main(void) {
    struct F f = {0};
    f.a = 7; f.b = -3; f.c = 1000; f.d = -2; f.e = 9;
    f.a += 2;
    CHECK(f.a == 1 && f.b == -3 && f.c == 1000 && f.d == -2 && f.e == 9);
    f.b = 15; f.b++;
    CHECK(f.b == -16);
    CHECK(sizeof(struct F) == 4);
    CHECK(_Generic(f.a, unsigned _BitInt(3): 1, default: 0) == 1);
    CHECK(_Generic(f.c, unsigned _BitInt(10): 1, default: 0) == 1);
    done = 1;
    return 0;
}
