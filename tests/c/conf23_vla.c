// results: fail:2 count:2 done:2
// expect: fail=0 done=1
// std: c23
// no-oracle
// A variable length array may be initialised with `{}` (C23 6.7.11, Modern C 6.1.3): every element is zero. The pool the
// arrays live in is dirtied first, so that a zero is not luck. The target's own compiler is no oracle for C23.
#include "conf.h"

static void dirty(unsigned n)
{
    unsigned char a[n];
    for (unsigned i = 0; i < n; i++)
        a[i] = 0xAA;
    CHECK(a[n - 1] == 0xAA);
}

static unsigned sum_zeroed(unsigned n)
{
    unsigned char a[n] = {};
    unsigned s = 0;
    for (unsigned i = 0; i < n; i++)
        s += a[i];
    return s;
}

static long wide_zeroed(unsigned n)
{
    long a[n] = {};
    long s = 0;
    for (unsigned i = 0; i < n; i++)
        s |= a[i];
    a[n - 1] = 5;
    return s + a[n - 1];
}

static unsigned two_d(unsigned n, unsigned m)
{
    int a[n][m] = {};
    unsigned s = 0;
    for (unsigned i = 0; i < n; i++)
        for (unsigned j = 0; j < m; j++)
            s |= (unsigned)a[i][j];
    return s;
}

static unsigned empty_size(unsigned n)
{
    char a[n] = {};
    return sizeof a;
}

int main(void)
{
    dirty(40);
    CHECK(sum_zeroed(40) == 0);
    dirty(30);
    CHECK(wide_zeroed(5) == 5);
    dirty(40);
    CHECK(two_d(3, 4) == 0);
    CHECK(empty_size(7) == 7);
    CHECK(sum_zeroed(1) == 0);
    for (unsigned k = 1; k < 4; k++) {
        dirty(20);
        CHECK(sum_zeroed(k * 5) == 0);
    }
    done = 1;
    return 0;
}
