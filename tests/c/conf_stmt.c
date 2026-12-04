// results: fail:2 count:2 done:2
// expect: fail=0 done=1
#include "conf.h"
volatile int lim = 10;
int pick(long k) { switch (k) { case 70000L: return 1; case -1: return 2; case 0: case 1: return 3; default: return 4; } }
int big(long long k) { switch (k) { case 1LL << 40: return 1; case 0: return 2; } return 3; }
int main(void)
{
    int i = 0, s = 0;
    while (i < lim) i++;
    CHECK(i == 10);
    do s++; while (0);
    CHECK(s == 1);
    for (int i = 0, j = 10; i < j; i++, j--) s++;
    CHECK(s == 6 && i == 10);
    for (i = 0;; i++) { if (i & 1) continue; if (i > 6) break; s += i; }
    CHECK(i == 8 && s == 18);
    CHECK(pick(70000L) == 1 && pick(-1) == 2 && pick(1) == 3 && pick(5) == 4);
    CHECK(big(1LL << 40) == 1 && big(0) == 2 && big(7) == 3);
    i = 0; again: if (++i < 5) goto again;
    CHECK(i == 5);
    switch (i) { { case 5: s = 50; break; } case 6: s = 60; }
    CHECK(s == 50);
    switch (i) case 5: s = 55;
    CHECK(s == 55);
    switch (i) { int unused; case 4: s = 0; case 5: s++; default: s++; break; case 9: s = 0; }
    CHECK(s == 57);
    if (i) if (!i) s = 0; else s = 99;
    CHECK(s == 99);
    for (i = 0; i < 3; i++) { switch (i) { case 1: continue; default: break; } s++; }
    CHECK(s == 101);
    goto end;
    s = 0;
end:
    CHECK(s == 101);
    done = 1;
    return 0;
}
