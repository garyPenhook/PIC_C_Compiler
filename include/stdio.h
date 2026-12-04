/* <stdio.h> (C99 7.19), the output half, specialised at compile time (ADR 0006). `printf` and `sprintf` are not functions:
   a call whose format is a string literal is expanded into calls of the `__pf_*` routines below, one for each piece of the
   format and each conversion, so a conversion nothing uses costs nothing. Output goes through `putch`, which the program
   defines, as XC8's does:  void putch(char c) { ... }
   Conversions: d i u o x X c s % with the flags - 0 + space #, a width, and the lengths h hh l; and f F, with a precision of
   0 to 9 digits (default 6), for a float or double argument; and the length ll. No other precision, no `*`, no `%e` `%g`, no `%p`, no `%n`, no
   input. */
#ifndef _CPIC_STDIO_H
#define _CPIC_STDIO_H
#include <stddef.h>

#define EOF (-1)

void putch(char c);

static char *__pf_sink;
static unsigned int __pf_count;

static void __pf_out(char c)
{
    if (__pf_sink)
        *__pf_sink++ = c;
    else
        putch(c);
    __pf_count++;
}

static void __pf_begin(char *buf)
{
    __pf_sink = buf;
    __pf_count = 0;
}

static int __pf_end(void)
{
    if (__pf_sink)
        *__pf_sink = 0;
    return (int)__pf_count;
}

static void __pf_pad(unsigned char n, char c)
{
    while (n--)
        __pf_out(c);
}

/* flags: 1 = '-' (left), 2 = '0', 4 = '#' (prefix), 8 = '+', 16 = ' ' */
static void __pf_lit(const char *s)
{
    while (*s)
        __pf_out(*s++);
}

static void __pf_s(const char *s, unsigned char width, unsigned char flags)
{
    unsigned char n = 0;
    while (s[n])
        n++;
    if (!(flags & 1) && width > n)
        __pf_pad(width - n, ' ');
    while (*s)
        __pf_out(*s++);
    if ((flags & 1) && width > n)
        __pf_pad(width - n, ' ');
}

static void __pf_c(int c, unsigned char width, unsigned char flags)
{
    if (!(flags & 1) && width > 1)
        __pf_pad(width - 1, ' ');
    __pf_out((char)c);
    if ((flags & 1) && width > 1)
        __pf_pad(width - 1, ' ');
}

/* the digits of `v` in `base`, signed by `neg`, padded to `width` */
static void __pf_digits(char *tmp, unsigned char n, unsigned char neg, unsigned char base, unsigned char upper,
                        unsigned char width, unsigned char flags, unsigned char zero)
{
    char sign = 0;
    unsigned char prefix = 0, len;
    if (neg)
        sign = '-';
    else if (flags & 8)
        sign = '+';
    else if (flags & 16)
        sign = ' ';
    if ((flags & 4) && !zero && (base == 16 || base == 8))
        prefix = base == 16 ? 2 : 1;
    len = n + (sign ? 1 : 0) + prefix;
    if (!(flags & 1) && !(flags & 2) && width > len)
        __pf_pad(width - len, ' ');
    if (sign)
        __pf_out(sign);
    if (prefix) {
        __pf_out('0');
        if (prefix == 2)
            __pf_out(upper ? 'X' : 'x');
    }
    if (!(flags & 1) && (flags & 2) && width > len)
        __pf_pad(width - len, '0');
    while (n)
        __pf_out(tmp[--n]);
    if ((flags & 1) && width > len)
        __pf_pad(width - len, ' ');
}

static void __pf_u32(unsigned long v, unsigned char neg, unsigned char base, unsigned char upper, unsigned char width, unsigned char flags)
{
    char tmp[11];
    unsigned char n = 0, d;
    unsigned char zero = v == 0;
    do {
        d = (unsigned char)(v % base);
        tmp[n++] = (char)(d < 10 ? '0' + d : (upper ? 'A' : 'a') + d - 10);
        v /= base;
    } while (v);
    __pf_digits(tmp, n, neg, base, upper, width, flags, zero);
}

static void __pf_u16(unsigned int v, unsigned char neg, unsigned char base, unsigned char upper, unsigned char width, unsigned char flags)
{
    char tmp[6];
    unsigned char n = 0, d;
    unsigned char zero = v == 0;
    do {
        d = (unsigned char)(v % base);
        tmp[n++] = (char)(d < 10 ? '0' + d : (upper ? 'A' : 'a') + d - 10);
        v /= base;
    } while (v);
    __pf_digits(tmp, n, neg, base, upper, width, flags, zero);
}

static void __pf_d16(int v, unsigned char width, unsigned char flags)
{
    if (v < 0)
        __pf_u16(-(unsigned int)v, 1, 10, 0, width, flags);
    else
        __pf_u16((unsigned int)v, 0, 10, 0, width, flags);
}

static void __pf_d32(long v, unsigned char width, unsigned char flags)
{
    if (v < 0)
        __pf_u32(-(unsigned long)v, 1, 10, 0, width, flags);
    else
        __pf_u32((unsigned long)v, 0, 10, 0, width, flags);
}

#ifdef _CPIC_LL_H
/* `%lld`, `%llu`, `%llx`...: the digits are taken off by dividing four 16-bit limbs by the base */
static void __pf_u64(__ll_t *v, unsigned char neg, unsigned char base, unsigned char upper, unsigned char width, unsigned char flags)
{
    char tmp[22];
    unsigned char n = 0, d, i;
    unsigned int w[4];
    unsigned long cur;
    unsigned char zero = v->lo == 0 && v->hi == 0;
    w[0] = (unsigned int)v->lo;
    w[1] = (unsigned int)(v->lo >> 16);
    w[2] = (unsigned int)v->hi;
    w[3] = (unsigned int)(v->hi >> 16);
    do {
        cur = 0;
        for (i = 4; i; i--) {
            cur = (cur << 16) | w[i - 1];
            w[i - 1] = (unsigned int)(cur / base);
            cur = cur % base;
        }
        d = (unsigned char)cur;
        tmp[n++] = (char)(d < 10 ? '0' + d : (upper ? 'A' : 'a') + d - 10);
    } while (w[0] | w[1] | w[2] | w[3]);
    __pf_digits(tmp, n, neg, base, upper, width, flags, zero);
}

static void __pf_d64(__ll_t *v, unsigned char width, unsigned char flags)
{
    __ll_t m;
    if (v->hi & 0x80000000UL) {
        __ll_neg(&m, v);
        __pf_u64(&m, 1, 10, 0, width, flags);
    } else
        __pf_u64(v, 0, 10, 0, width, flags);
}
#endif

/* `%f`: the float with bits `a` in decimal with `prec` digits after the point, rounded to nearest with ties to even. The integer
   part is exact (a number of 2^32 or more is built digit by digit). The fraction is held in two words of 28 bits (`f` the
   upper, `g` the lower), exact down to 2^-33; anything smaller prints as zero at every precision offered. */
static void __pf_f(unsigned long a, unsigned char prec, unsigned char width, unsigned char flags)
{
    char id[40], fd[10];
    unsigned char neg = (unsigned char)(a >> 31), nid = 0, i, n, len, s = 0;
    int ex = (int)((a >> 23) & 0xFF);
    unsigned long m = a & 0x7FFFFFUL, ip = 0, f = 0, g = 0;
    char sign = 0;
    unsigned char special = 0;
    if (ex == 255) {
        special = 1;
    } else if (ex == 0) {
        m = 0;
    } else {
        m |= 0x800000UL;
        ex -= 127;
        if (ex < 0) {
            s = (unsigned char)(23 - ex);
            if (s > 56) {
                if (s - 56 < 24)
                    g = m >> (s - 56);
                s = 28;
            } else if (s > 28) {
                f = m >> (s - 28);
                g = (m << (56 - s)) & 0x0FFFFFFFUL;
                s = 28;
            } else
                f = m;
        } else if (ex < 23) {
            s = (unsigned char)(23 - ex);
            ip = m >> s;
            f = m & ((1UL << s) - 1);
        } else if (ex < 32) {
            ip = m << (ex - 23);
        }
    }
    if (neg)
        sign = '-';
    else if (flags & 8)
        sign = '+';
    else if (flags & 16)
        sign = ' ';
    if (special) {
        const char *t = (m != 0) ? "nan" : "inf";
        if (m != 0)
            sign = 0;
        len = 3 + (sign ? 1 : 0);
        if (!(flags & 1) && width > len)
            __pf_pad(width - len, ' ');
        if (sign)
            __pf_out(sign);
        __pf_lit(t);
        if ((flags & 1) && width > len)
            __pf_pad(width - len, ' ');
        return;
    }
    /* the digits after the point, then the rounding */
    for (i = 0; i < prec; i++) {
        g *= 10;
        f = f * 10 + (g >> 28);
        g &= 0x0FFFFFFFUL;
        fd[i] = (char)('0' + (unsigned char)(f >> s));
        f &= (1UL << s) - 1;
    }
    if (s) {
        unsigned long half = 1UL << (s - 1);
        unsigned char odd = prec ? (unsigned char)(fd[prec - 1] & 1) : (unsigned char)(ip & 1);
        if (f > half || (f == half && (g || odd))) {
            n = prec;
            while (n) {
                if (fd[n - 1] == '9') {
                    fd[n - 1] = '0';
                    n--;
                } else {
                    fd[n - 1]++;
                    break;
                }
            }
            if (n == 0)
                ip++;
        }
    }
    /* the integer part, least significant digit first */
    if (ex < 32) {
        do {
            id[nid++] = (char)('0' + (unsigned char)(ip % 10));
            ip /= 10;
        } while (ip);
    } else {
        unsigned char k, c, d;
        for (k = 0; m; k++) {
            id[k] = (char)(m % 10);
            m /= 10;
        }
        nid = k;
        for (n = (unsigned char)(ex - 23); n; n--) {
            c = 0;
            for (k = 0; k < nid; k++) {
                d = (unsigned char)(id[k] * 2 + c);
                c = d >= 10;
                id[k] = (char)(c ? d - 10 : d);
            }
            if (c)
                id[nid++] = 1;
        }
        for (k = 0; k < nid; k++)
            id[k] = (char)('0' + id[k]);
    }
    len = nid + (sign ? 1 : 0) + (prec ? 1 + prec : ((flags & 4) ? 1 : 0));
    if (!(flags & 1) && !(flags & 2) && width > len)
        __pf_pad(width - len, ' ');
    if (sign)
        __pf_out(sign);
    if (!(flags & 1) && (flags & 2) && width > len)
        __pf_pad(width - len, '0');
    while (nid)
        __pf_out(id[--nid]);
    if (prec || (flags & 4))
        __pf_out('.');
    for (i = 0; i < prec; i++)
        __pf_out(fd[i]);
    if ((flags & 1) && width > len)
        __pf_pad(width - len, ' ');
}

static int putchar(int c)
{
    putch((char)c);
    return c;
}

static int puts(const char *s)
{
    while (*s)
        putch(*s++);
    putch('\n');
    return 0;
}
#endif
