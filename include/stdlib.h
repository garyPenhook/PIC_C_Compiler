/* <stdlib.h> (C99 7.20), the parts that need no operating system. */
#ifndef _CPIC_STDLIB_H
#define _CPIC_STDLIB_H
#if __STDC_VERSION__ >= 202311L
#define __STDC_VERSION_STDLIB_H__ 202311L
#endif
#include <stddef.h>
#include <ctype.h>

#ifndef _CPIC_ERRNO_OBJECT
#define _CPIC_ERRNO_OBJECT
static int __errno_value;
#endif

#define EXIT_SUCCESS 0
#define EXIT_FAILURE 1
#define RAND_MAX 32767

typedef struct { int quot; int rem; } div_t;
typedef struct { long quot; long rem; } ldiv_t;

/* C23 7.24.2.1: the alignment of an address, the largest power of two that divides it, or 0 for a null pointer (at most 0x8000, which
   is as much as a `size_t` holds). Bit 23 of a
   generic pointer says data or program memory (ADR 0003) and is not part of the address. */
static size_t memalignment(const void *p)
{
    unsigned long a = (unsigned long)p & 0x7FFFFFul;
    unsigned long low = a & (0ul - a);
    return (size_t)(low > 0x8000ul ? 0x8000ul : low);
}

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

#include <__strtoll.h>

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

typedef struct { long long quot; long long rem; } lldiv_t;

static long long llabs(long long x) { return x < 0 ? -x : x; }

static lldiv_t lldiv(long long n, long long d)
{
    lldiv_t r;
    r.quot = n / d;
    r.rem = n % d;
    return r;
}

/* -- floating-point conversions ------------------------------------------------------------------------------ */
typedef union { float f; unsigned long u; } __stdlib_float;

/* `word` (lower case) at `p`, in either case: what follows it, else a null pointer. */
static const char *__strtod_word(const char *p, const char *word)
{
    while (*word) {
        if (tolower(*p) != *word)
            return 0;
        p++;
        word++;
    }
    return p;
}

/* The `float` nearest to m * 2^e2 (`sticky`: a little more than that), with the sign bit `sign`. A result too large is
   an infinity and one too small is zero (there are no subnormal numbers), and either sets `errno` to ERANGE (2). */
static float __strtod_pack(unsigned long long m, int e2, unsigned char sticky, unsigned long sign)
{
    __stdlib_float r;
    unsigned long mant, rest;
    if (!m) {
        r.u = sign;
        return r.f;
    }
    while (!(m & 0x8000000000000000ULL)) {
        m <<= 1;
        e2--;
    }
    e2 += 63;
    mant = (unsigned long)(m >> 40);
    rest = (unsigned long)(m >> 8);
    if ((unsigned long)m & 0xFFUL)
        sticky = 1;
    if (rest > 0x80000000UL || (rest == 0x80000000UL && (sticky || (mant & 1))))
        mant++;
    if (mant == 0x1000000UL) {
        mant >>= 1;
        e2++;
    }
    if (e2 > 127) {
        __errno_value = 2;
        r.u = sign | 0x7F800000UL;
    } else if (e2 < -126) {
        __errno_value = 2;
        r.u = sign;
    } else {
        r.u = sign | ((unsigned long)(e2 + 127) << 23) | (mant & 0x7FFFFFUL);
    }
    return r.f;
}

static float __strtod_c(const char *s, const char **end)
{
    const char *p = s, *q;
    unsigned long long m = 0;
    unsigned long sign = 0;
    int e2 = 0, e10 = 0, x = 0, d;
    unsigned char any = 0, point = 0, sticky = 0, hex = 0, down;
    __stdlib_float special;
    while (isspace(*p))
        p++;
    if (*p == '-') {
        sign = 0x80000000UL;
        p++;
    } else if (*p == '+') {
        p++;
    }
    q = __strtod_word(p, "inf");
    if (q) {
        const char *longer = __strtod_word(q, "inity");
        if (end)
            *end = longer ? longer : q;
        special.u = sign | 0x7F800000UL;
        return special.f;
    }
    q = __strtod_word(p, "nan");
    if (q) {
        if (*q == '(') {
            const char *t = q + 1;
            while (isalnum(*t) || *t == '_')
                t++;
            if (*t == ')')
                q = t + 1;
        }
        if (end)
            *end = q;
        special.u = sign | 0x7FC00000UL;
        return special.f;
    }
    if (p[0] == '0' && (p[1] == 'x' || p[1] == 'X') && (isxdigit(p[2]) || (p[2] == '.' && isxdigit(p[3])))) {
        hex = 1;
        p += 2;
    }
    for (;; p++) {
        if (*p == '.' && !point) {
            point = 1;
            continue;
        }
        if (isdigit(*p))
            d = *p - '0';
        else if (hex && isxdigit(*p))
            d = tolower(*p) - 'a' + 10;
        else
            break;
        any = 1;
        /* digits are taken while they fit; of the rest only whether one is not zero is kept */
        if (m < (hex ? 0x1000000000000000ULL : 1000000000000000000ULL)) {
            if (hex) {
                m = (m << 4) | (unsigned)d;
                if (point)
                    e2 -= 4;
            } else {
                m = m * 10 + (unsigned)d;
                if (point)
                    e10--;
            }
        } else {
            if (d)
                sticky = 1;
            if (!point) {
                if (hex)
                    e2 += 4;
                else
                    e10++;
            }
        }
    }
    if (!any) {
        if (end)
            *end = s;
        return 0.0f;
    }
    if (tolower(*p) == (hex ? 'p' : 'e')) {
        q = p + 1;
        down = *q == '-';
        if (*q == '-' || *q == '+')
            q++;
        if (isdigit(*q)) {
            for (; isdigit(*q); q++)
                if (x < 3000)
                    x = x * 10 + (*q - '0');
            if (down)
                x = -x;
            if (hex)
                e2 += x;
            else
                e10 += x;
            p = q;
        }
    }
    if (end)
        *end = p;
    if (!m) {
        e10 = 0;
    } else if (e10 > 40) {
        e10 = 0;
        e2 = 1000;
    } else if (e10 < -70) {
        e10 = 0;
        e2 = -1000;
    }
    /* by ten as by five and by two, keeping the 64 bits as full as they can be */
    for (; e10 > 0; e10--) {
        while (m >= 0x2000000000000000ULL) {
            if (m & 1)
                sticky = 1;
            m >>= 1;
            e2++;
        }
        m *= 5;
        e2++;
    }
    for (; e10 < 0; e10++) {
        while (!(m & 0x8000000000000000ULL)) {
            m <<= 1;
            e2--;
        }
        if (m % 5)
            sticky = 1;
        m /= 5;
        e2--;
    }
    return __strtod_pack(m, e2, sticky, sign);
}

static float strtof(const char *s, char **end)
{
    const char *e;
    float v = __strtod_c(s, &e);
    if (end)
        *end = __str_data(e);
    return v;
}

#define strtof(s, end) _Generic((end), const char **: __strtod_c, default: strtof)((s), (end))
#define strtod(s, end) ((double)strtof(s, end))
static double atof(const char *s) { return __strtod_c(s, 0); }

static void _Exit(int status)
{
    (void)status;
    for (;;)
        ;
}

/* -- the heap (C99 7.20.3) ------------------------------------------------------------------------------------
   `_CPIC_HEAP_SIZE` bytes, set by a macro defined before this header or with `-D`. A block is a two-byte header (its
   length, with the top bit set while it is in use) and that many bytes; lengths are even, so that on the dsPIC33 every
   block starts on an even address. Free blocks are joined when the heap is next searched. */
#ifndef _CPIC_HEAP_SIZE
#define _CPIC_HEAP_SIZE 256
#endif
#define __HEAP_END (((size_t)(_CPIC_HEAP_SIZE)) & ~(size_t)1)
#define __HEAP_USED 0x8000U
#define __HEAP_AT(p) (*(size_t *)(p))

static unsigned char *__heap(void)
{
    static unsigned char mem[_CPIC_HEAP_SIZE];
    if (!__HEAP_AT(mem))
        __HEAP_AT(mem) = __HEAP_END - 2;
    return mem;
}

/* The length of the free block at `off` with the free blocks after it joined to it. */
static size_t __heap_join(unsigned char *mem, size_t off, size_t len)
{
    size_t next;
    while ((next = off + 2 + len) < __HEAP_END && !(__HEAP_AT(mem + next) & __HEAP_USED))
        len += 2 + __HEAP_AT(mem + next);
    return len;
}

/* Gives the block at `off`, of `len` bytes, its first `need`, leaving the rest free when there is room for a block. */
static void __heap_take(unsigned char *mem, size_t off, size_t len, size_t need)
{
    if (len - need >= 4) {
        __HEAP_AT(mem + off + 2 + need) = len - need - 2;
        len = need;
    }
    __HEAP_AT(mem + off) = len | __HEAP_USED;
}

static void *malloc(size_t n)
{
    unsigned char *mem = __heap();
    size_t off, len, need;
    if (n > __HEAP_END - 2)
        return 0;
    need = n < 2 ? 2 : (n + 1) & ~(size_t)1;
    for (off = 0; off < __HEAP_END; off += 2 + len) {
        len = __HEAP_AT(mem + off);
        if (len & __HEAP_USED) {
            len &= ~__HEAP_USED;
            continue;
        }
        len = __heap_join(mem, off, len);
        __HEAP_AT(mem + off) = len;
        if (len >= need) {
            __heap_take(mem, off, len, need);
            return mem + off + 2;
        }
    }
    return 0;
}

static void free(void *p)
{
    if (p)
        __HEAP_AT((unsigned char *)p - 2) &= ~__HEAP_USED;
}

static void *calloc(size_t count, size_t size)
{
    unsigned char *p;
    size_t i, n;
    if (size && count > (size_t)0xFFFF / size)
        return 0;
    n = count * size;
    p = malloc(n);
    if (p)
        for (i = 0; i < n; i++)
            p[i] = 0;
    return p;
}

/* A size of zero frees the block and gives a null pointer. */
static void *realloc(void *p, size_t n)
{
    unsigned char *mem, *q;
    size_t off, len, need, i;
    if (!p)
        return malloc(n);
    if (!n) {
        free(p);
        return 0;
    }
    if (n > __HEAP_END - 2)
        return 0;
    need = n < 2 ? 2 : (n + 1) & ~(size_t)1;
    mem = __heap();
    off = (size_t)((unsigned char *)p - mem) - 2;
    len = __heap_join(mem, off, __HEAP_AT(mem + off) & ~__HEAP_USED);
    if (len >= need) {
        __heap_take(mem, off, len, need);
        return p;
    }
    __HEAP_AT(mem + off) = len | __HEAP_USED;
    q = malloc(n);
    if (q) {
        for (i = 0; i < len; i++)
            q[i] = ((unsigned char *)p)[i];
        free(p);
    }
    return q;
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
