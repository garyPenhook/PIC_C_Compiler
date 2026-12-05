// results: fail:2 count:2 done:2
// expect: fail=0 done=1
// Variadic functions and <stdarg.h> (C99 7.15, ADR 0006): every kind of argument after the default promotions, a va_list
// handed to another function, va_copy, nested and recursive calls, and arguments with side effects.
#include <stdarg.h>
#include "conf.h"

struct pt { int x; char y; };

static int sum(int n, ...)
{
    va_list ap;
    int s = 0;
    va_start(ap, n);
    while (n--)
        s += va_arg(ap, int);
    va_end(ap);
    return s;
}

/* a format of letters: i int, u unsigned, l long, f double, s string, p struct pt, q long long, c character */
static long vtotal(const char *f, va_list ap)
{
    long t = 0;
    struct pt p;
    for (; *f; f++) {
        switch (*f) {
        case 'i': t += va_arg(ap, int); break;
        case 'u': t += va_arg(ap, unsigned); break;
        case 'l': t += va_arg(ap, long); break;
        case 'f': t += (long)(va_arg(ap, double) * 10); break;
        case 's': { const char *s = va_arg(ap, const char *); while (*s) t += *s++; } break;
#ifndef __XC8                   /* XC8 v4.00 refuses va_arg of a structure */
        case 'p': p = va_arg(ap, struct pt); t += p.x * p.y; break;
#endif
        case 'q': t += (long)(va_arg(ap, long long) >> 32); break;
        case 'c': t += (signed char)va_arg(ap, int); break;
        }
    }
    return t;
}

static long total(const char *f, ...)
{
    va_list ap;
    long t;
    va_start(ap, f);
    t = vtotal(f, ap);
    va_end(ap);
    return t;
}

/* reads the arguments twice, the second time through a copy */
static int twice(int n, ...)
{
    va_list a, b;
    int s = 0, i;
    va_start(a, n);
    va_copy(b, a);
    for (i = 0; i < n; i++)
        s += va_arg(a, int);
    for (i = 0; i < n; i++)
        s += 10 * va_arg(b, int);
    va_end(a);
    va_end(b);
    return s;
}

#ifndef __XC8                   /* XC8 has no recursion */
/* recursive: each level reads its own arguments after the deeper call has returned */
static int depth(int n, ...)
{
    va_list ap;
    int a, b, r = 0;
    va_start(ap, n);
    a = va_arg(ap, int);
    if (n > 0)
        r = depth(n - 1, a + 1, a * 2);
    b = va_arg(ap, int);
    va_end(ap);
    return r + a + b;
}
#endif

static unsigned char bump(unsigned char *p) { return ++*p; }

/* one named parameter that fits in a byte: it must not be the only thing a call passes */
static int byte_count(unsigned char n, ...)
{
    va_list ap;
    int t = 0;
    va_start(ap, n);
    while (n--)
        t += va_arg(ap, int);
    va_end(ap);
    return t;
}
volatile int by_byte;

int main(void)
{
    struct pt p = { 7, 3 };
    float f = 2.5f;
    long long big = 0x1234567800000000LL;
    unsigned char k = 0;
    signed char c = -2;
    _Bool yes = 1;
    struct { unsigned f : 3; unsigned g : 1; } bf = { 5, 1 };

    CHECK(sum(3, 1, 2, 3) == 6);
    CHECK(sum(2, bf.f, bf.g) == 5 + 1);                 /* bit-fields are promoted like the integers they hold */
    CHECK(sum(0) == 0);
    CHECK(sum(4, c, yes, (short)-300, 'A') == -2 + 1 - 300 + 65);
    CHECK(sum(2, sum(2, 10, 20), 4) == 34);
    CHECK(total("iulf", -5, 40000u, 100000L, f) == -5 + 40000L + 100000L + 25);
    CHECK(total("s", "abc") == 'a' + 'b' + 'c');
#ifdef __XC8
    CHECK(1);
#else
    CHECK(total("pi", p, 9) == 21 + 9);
#endif
    CHECK(total("qc", big, c) == 0x12345678L - 2);
    CHECK(twice(3, 1, 2, 3) == 66);
#ifdef __XC8
    CHECK(1);
    CHECK(1);
#else
    CHECK(depth(0, 5, 6) == 11);
    CHECK(depth(2, 1, 100) == (3 + 4) + (2 + 2) + (1 + 100));
#endif
    /* arguments are evaluated once, in order */
    CHECK(sum(3, bump(&k), bump(&k), bump(&k)) == 6 && k == 3);
    by_byte = byte_count(3, 100, 200, 300);
    if (by_byte != 600 || byte_count(2, 1, 2) != 3)
        fail = __LINE__;
    done = 1;
    return 0;
}
