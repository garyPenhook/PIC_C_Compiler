/* The reader of `long long` numbers, shared by <stdlib.h> and <inttypes.h>. */
#ifndef _CPIC_STRTOLL_H
#define _CPIC_STRTOLL_H
#include <ctype.h>

static char *__str_data(const char *p)
{
    return ((unsigned long)p & 0x800000UL) ? (char *)p : (char *)0;
}

/* `__strtou` for 64 bits. */
static unsigned long long __strtoull_u(const char *s, const char **end, int base, unsigned char *flags)
{
    unsigned long long v = 0, lim;
    const char *p = s;
    unsigned char fl = 0, any = 0, last;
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
        lim = 0xFFFFFFFFFFFFFFFFULL / (unsigned long long)base;
        last = (unsigned char)(0xFFFFFFFFFFFFFFFFULL % (unsigned long long)base);
        for (;; p++) {
            if (isdigit(*p))
                d = *p - '0';
            else if (isalpha(*p))
                d = tolower(*p) - 'a' + 10;
            else
                break;
            if (d >= base)
                break;
            if (v > lim || (v == lim && d > last))
                fl |= 2;
            v = v * (unsigned long long)base + (unsigned long long)d;
            any = 1;
        }
    }
    *end = any ? p : s;
    *flags = fl;
    return v;
}

static unsigned long long __strtoull_c(const char *s, const char **end, int base)
{
    const char *e;
    unsigned char fl;
    unsigned long long v = __strtoull_u(s, &e, base, &fl);
    if (end)
        *end = e;
    if (fl & 2)
        return 0xFFFFFFFFFFFFFFFFULL;
    return (fl & 1) ? -v : v;
}

static long long __strtoll_c(const char *s, const char **end, int base)
{
    const char *e;
    unsigned char fl;
    unsigned long long v = __strtoull_u(s, &e, base, &fl);
    if (end)
        *end = e;
    if (fl & 1) {
        if ((fl & 2) || v > 0x8000000000000000ULL)
            v = 0x8000000000000000ULL;
        else
            v = -v;
    } else if ((fl & 2) || v > 0x7FFFFFFFFFFFFFFFULL) {
        v = 0x7FFFFFFFFFFFFFFFULL;
    }
    return (long long)v;
}

static unsigned long long strtoull(const char *s, char **end, int base)
{
    const char *e;
    unsigned long long v = __strtoull_c(s, &e, base);
    if (end)
        *end = __str_data(e);
    return v;
}

static long long strtoll(const char *s, char **end, int base)
{
    const char *e;
    long long v = __strtoll_c(s, &e, base);
    if (end)
        *end = __str_data(e);
    return v;
}

#define strtoull(s, end, base) _Generic((end), const char **: __strtoull_c, default: strtoull)((s), (end), (base))
#define strtoll(s, end, base) _Generic((end), const char **: __strtoll_c, default: strtoll)((s), (end), (base))
static long long atoll(const char *s) { return __strtoll_c(s, 0, 10); }

#endif
