/* <stdlib.h> (C99 7.20), the parts that need no heap, no floating point and no operating system. `malloc`, the
   floating-point conversions and the `long long` functions are not provided. */
#ifndef _CPIC_STDLIB_H
#define _CPIC_STDLIB_H
#include <stddef.h>
#include <ctype.h>

#define EXIT_SUCCESS 0
#define EXIT_FAILURE 1
#define RAND_MAX 32767

typedef struct { int quot; int rem; } div_t;
typedef struct { long quot; long rem; } ldiv_t;

static int abs(int x) { return x < 0 ? -x : x; }
static long labs(long x) { return x < 0 ? -x : x; }

/* the quotient rounded towards zero and the remainder with the sign of the dividend, as `/` and `%` give them (C99 7.20.6.2) */
static div_t div(int n, int d)
{
    div_t r;
    r.quot = n / d;
    r.rem = n % d;
    return r;
}

static ldiv_t ldiv(long n, long d)
{
    ldiv_t r;
    r.quot = n / d;
    r.rem = n % d;
    return r;
}

/* The digits shared by `strtol` and `strtoul`. `*end` is left after the last digit, or at `s` when there is none.
   `flags` gets 1 for a minus sign and 2 when the magnitude does not fit in 32 bits. */
static unsigned long __strtou(const char *s, const char **end, int base, unsigned char *flags)
{
    unsigned long v = 0, lo, hi;
    const char *p = s;
    unsigned char fl = 0, any = 0;
    int d;
    while (isspace(*p))
        p++;
    if (*p == '-') {
        fl = 1;
        p++;
    } else if (*p == '+') {
        p++;
    }
    if ((base == 0 || base == 16) && p[0] == '0' && (p[1] == 'x' || p[1] == 'X') && isxdigit(p[2])) {
        p += 2;
        base = 16;
    } else if (base == 0) {
        base = p[0] == '0' ? 8 : 10;
    }
    if (base >= 2 && base <= 36) {
        for (;; p++) {
            if (isdigit(*p))
                d = *p - '0';
            else if (isalpha(*p))
                d = tolower(*p) - 'a' + 10;
            else
                break;
            if (d >= base)
                break;
            /* v * base + d in two halves, so that what does not fit shows */
            lo = (v & 0xFFFFUL) * (unsigned long)base + (unsigned long)d;
            hi = (v >> 16) * (unsigned long)base + (lo >> 16);
            if (hi > 0xFFFFUL)
                fl |= 2;
            v = (hi << 16) | (lo & 0xFFFFUL);
            any = 1;
        }
    }
    *end = any ? p : s;
    *flags = fl;
    return v;
}

/* A `char *` cannot point into program memory (ADR 0003): for a string there, `char **end` receives a null pointer.
   Pass a `const char **` to get a usable end pointer for a string in either memory. */
static unsigned long __strtoul_c(const char *s, const char **end, int base)
{
    const char *e;
    unsigned char fl;
    unsigned long v = __strtou(s, &e, base, &fl);
    if (end)
        *end = e;
    if (fl & 2)
        return 0xFFFFFFFFUL;
    return (fl & 1) ? -v : v;
}

static long __strtol_c(const char *s, const char **end, int base)
{
    const char *e;
    unsigned char fl;
    unsigned long v = __strtou(s, &e, base, &fl);
    if (end)
        *end = e;
    if (fl & 1) {
        if ((fl & 2) || v > 0x80000000UL)
            v = 0x80000000UL;
        else
            v = -v;
    } else if ((fl & 2) || v > 0x7FFFFFFFUL) {
        v = 0x7FFFFFFFUL;
    }
    return (long)v;
}

static char *__str_data(const char *p)
{
    return ((unsigned long)p & 0x800000UL) ? (char *)p : (char *)0;
}

static unsigned long strtoul(const char *s, char **end, int base)
{
    const char *e;
    unsigned long v = __strtoul_c(s, &e, base);
    if (end)
        *end = __str_data(e);
    return v;
}

static long strtol(const char *s, char **end, int base)
{
    const char *e;
    long v = __strtol_c(s, &e, base);
    if (end)
        *end = __str_data(e);
    return v;
}

#define strtoul(s, end, base) _Generic((end), const char **: __strtoul_c, default: strtoul)((s), (end), (base))
#define strtol(s, end, base) _Generic((end), const char **: __strtol_c, default: strtol)((s), (end), (base))

/* `__strtou` stores into `s` through `end`, which is null here: the compiler knows that `__atol` keeps no pointer. */
static long __atol(const char *s) { return __strtol_c(s, 0, 10); }
static int atoi(const char *s) { return (int)__atol(s); }
static long atol(const char *s) { return __atol(s); }

static unsigned long __rand_state = 1;
static void srand(unsigned int seed) { __rand_state = seed; }
static int rand(void)
{
    __rand_state = __rand_state * 1103515245UL + 12345UL;
    return (int)((__rand_state >> 16) & 0x7FFF);
}

/* XC8's non-standard conversions: the digits are written to `buf`, which is returned. */
static char *ultoa(char *buf, unsigned long v, int base)
{
    char tmp[33];
    unsigned char n = 0, i = 0;
    do {
        unsigned char d = (unsigned char)(v % (unsigned long)base);
        tmp[n++] = (char)(d < 10 ? '0' + d : 'a' + d - 10);
        v /= (unsigned long)base;
    } while (v);
    while (n)
        buf[i++] = tmp[--n];
    buf[i] = 0;
    return buf;
}

static char *ltoa(char *buf, long v, int base)
{
    if (v < 0 && base == 10) {
        buf[0] = '-';
        ultoa(buf + 1, -(unsigned long)v, base);
        return buf;
    }
    return ultoa(buf, (unsigned long)v, base);
}

static char *utoa(char *buf, unsigned int v, int base) { return ultoa(buf, v, base); }
static char *itoa(char *buf, int v, int base)
{
    if (v < 0 && base == 10) {
        buf[0] = '-';
        ultoa(buf + 1, -(unsigned long)v, base);
        return buf;
    }
    return ultoa(buf, (unsigned long)(unsigned int)v, base);
}

static void qsort(void *base, size_t n, size_t size, int (*cmp)(const void *, const void *))
{
    unsigned char *b = (unsigned char *)base;
    size_t i, j, k;
    unsigned char t;
    for (i = 1; i < n; i++) {
        for (j = i; j > 0 && cmp(b + (j - 1) * size, b + j * size) > 0; j--) {
            for (k = 0; k < size; k++) {
                t = b[(j - 1) * size + k];
                b[(j - 1) * size + k] = b[j * size + k];
                b[j * size + k] = t;
            }
        }
    }
}

static const void *bsearch(const void *key, const void *base, size_t n, size_t size, int (*cmp)(const void *, const void *))
{
    size_t lo = 0, hi = n, mid;
    int c;
    while (lo < hi) {
        mid = lo + (hi - lo) / 2;
        c = cmp(key, (const unsigned char *)base + mid * size);
        if (c == 0)
            return (const unsigned char *)base + mid * size;
        if (c < 0)
            hi = mid;
        else
            lo = mid + 1;
    }
    return 0;
}

static void exit(int status)
{
    (void)status;
    for (;;)
        ;
}
static void abort(void)
{
    for (;;)
        ;
}
#endif
