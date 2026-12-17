// results: fail:2 count:2 done:2
// expect: fail=0 done=1
// std: c23
// no-oracle
// C23 variable arguments (6.7.7.4, 7.16.1.4): `va_start(ap)` with no second argument, a second argument that is not used, and
// a function whose parameters are only `...`. The target's own compiler is no oracle for C23.
#include <stdarg.h>
#include "conf.h"

static int sum(int n, ...)
{
    va_list ap;
    int s = 0;
    va_start(ap);
    while (n--)
        s += va_arg(ap, int);
    va_end(ap);
    return s;
}

static long only(...)
{
    va_list ap;
    va_start(ap);
    long a = va_arg(ap, long);
    int b = va_arg(ap, int);
    va_end(ap);
    return a + b;
}

static int unused_second(int n, ...)
{
    va_list ap;
    va_start(ap, n, 99);
    int a = va_arg(ap, int);
    va_end(ap);
    return a + n;
}

static int old_form(int n, ...)
{
    va_list ap;
    va_start(ap, n);
    int a = va_arg(ap, int);
    va_end(ap);
    return a - n;
}

int main(void)
{
    CHECK(sum(3, 10, 20, 30) == 60);
    CHECK(sum(0) == 0);
    CHECK(only(100000L, 7) == 100007L);
    CHECK(unused_second(5, 6) == 11);
    CHECK(old_form(2, 9) == 7);
    done = 1;
    return 0;
}
