/* <stdio.h> (C99 7.19), the output half, specialised at compile time (ADR 0006). `printf`, `sprintf` and `snprintf` are not
   functions: a call whose format is a string literal is expanded into calls of the `__pf_*` routines below, one for each
   piece of the format and each conversion, so a conversion nothing uses costs nothing. A conversion with no flags and no width (and one
   padded with zeros alone) calls a much smaller routine than the others. Output goes through `putch`, which the program
   defines, as XC8's does:  void putch(char c) { ... }
   Conversions: d i u o x X c s p % with the flags - 0 + space #, a width, and the lengths h hh l ll j z t; and f F e E g G,
   with a precision of 0 to 9 (default 6), for a float or double argument. A width, and the precision of those, may be `*`. No
   other precision, no `%a`, no `%n`, no input.
   `vprintf`, `vsprintf` and `vsnprintf` are functions that read their format when the program runs (`__vpf`, below). */
#ifndef _CPIC_STDIO_H
#define _CPIC_STDIO_H
#include <stddef.h>
#include <stdarg.h>

#define EOF (-1)

void putch(char c);

static char *__pf_sink;
static unsigned int __pf_count;

static void __pf_out(char c)
{
    if (__pf_sink)
        *__pf_sink++ = c;
    else {
        /* a `putch` that formats with `sprintf` leaves the sink on its own buffer and restarts the count: put both back */
        unsigned int n = __pf_count;
        putch(c);
        __pf_sink = 0;
        __pf_count = n;
    }
    __pf_count++;
}

/* `snprintf` and `vsnprintf`: the same, storing no more than the room left. In a program that has one, the compiler makes
   `__pf_out` a call of `__pf_out_n`; in any other the routines of this group are emptied. */
static unsigned int __pf_room = 0xFFFF;     /* what `sprintf` may store: no limit */
static char __pf_none;                      /* where the terminating null goes when the size is 0 */

static void __pf_out_n(char c)
{
    if (__pf_sink) {
        if (__pf_room) {
            __pf_room--;
            *__pf_sink++ = c;
        }
    } else {
        unsigned int n = __pf_count;
        putch(c);
        __pf_sink = 0;
        __pf_count = n;
    }
    __pf_count++;
}

static void __pf_begin_n(char *buf, unsigned int size)
{
    __pf_sink = size ? buf : &__pf_none;
    __pf_room = size ? size - 1 : 0;
    __pf_count = 0;
}

static int __pf_end_n(void)
{
    *__pf_sink = 0;
    __pf_room = 0xFFFF;
    return (int)__pf_count;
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

#ifndef __dsPIC33__  /* its code generator keeps routines nothing calls, so these would grow every program */
/* The plain conversions: `%d %i %u %x %X` with no flags and no width, or padded with zeros alone (`%02u`, `%04x`). The
   compiler calls these in place of the general routines below when it can: no division, no buffer, no padding. `min` is the
   least number of digits (1 when no width is given). Their state is in locals, not statics, so that a `putch` that formats
   may use them while they are running. */

static void __pf_pu(unsigned int v, unsigned char min)
{
    /* in the function, so that the table goes when the function does */
    static const unsigned int __pf_pow16[4] = {10, 100, 1000, 10000};
    unsigned char i, d, on = 0;
    for (i = 4; i; i--) {
        unsigned int p = __pf_pow16[i - 1];
        for (d = 0; v >= p; d++)
            v -= p;
        on |= d;
        if (on || i < min)
            __pf_out((char)('0' + d));
    }
    __pf_out((char)('0' + (unsigned char)v));
}

static void __pf_pd(int v)
{
    unsigned int u = (unsigned int)v;
    if (v < 0) {
        __pf_out('-');
        u = -u;
    }
    __pf_pu(u, 1);
}

static void __pf_pul(unsigned long v, unsigned char min)
{
    /* in the function, so that the table goes when the function does */
    static const unsigned long __pf_pow32[9] = {10, 100, 1000, 10000, 100000, 1000000, 10000000, 100000000, 1000000000};
    unsigned char i, d, on = 0;
    for (i = 9; i; i--) {
        unsigned long p = __pf_pow32[i - 1];
        for (d = 0; v >= p; d++)
            v -= p;
        on |= d;
        if (on || i < min)
            __pf_out((char)('0' + d));
    }
    __pf_out((char)('0' + (unsigned char)v));
}

static void __pf_pld(long v)
{
    unsigned long u = (unsigned long)v;
    if (v < 0) {
        __pf_out('-');
        u = -u;
    }
    __pf_pul(u, 1);
}

/* `a` is what is added to a digit of 10 to 15: `'a' - 10` or `'A' - 10` */
static void __pf_px(unsigned int v, unsigned char a, unsigned char min)
{
    unsigned char i, d, on = 0;
    for (i = 4; i; i--) {
        d = (unsigned char)(v >> 12);
        v <<= 4;
        on |= d;
        if (on || i <= min)
            __pf_out((char)(d < 10 ? '0' + d : a + d));
    }
}

static void __pf_pxl(unsigned long v, unsigned char a, unsigned char min)
{
    unsigned char i, d, on = 0;
    for (i = 8; i; i--) {
        d = (unsigned char)(v >> 28);
        v <<= 4;
        on |= d;
        if (on || i <= min)
            __pf_out((char)(d < 10 ? '0' + d : a + d));
    }
}

#endif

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
    /* the length matters only up to the width: a longer string must not wrap the count */
    while (n < width && s[n])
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

/* `*` for a width or a precision: the argument is read when the program runs (C99 7.19.6.1p5). A negative width is the `-`
   flag and a positive width; a negative precision is none. A width is at most 255 and a precision at most 9. */
static unsigned char __pf_sflags(int w, unsigned char flags)
{
    return w < 0 ? flags | 1 : flags;
}

static unsigned char __pf_swidth(int w)
{
    unsigned int u = w < 0 ? -(unsigned int)w : (unsigned int)w;
    return u > 255 ? 255 : (unsigned char)u;
}

static unsigned char __pf_sprec(int p)
{
    return p < 0 ? 6 : p > 9 ? 9 : (unsigned char)p;
}

/* `%p`: the address, as `0x` and hexadecimal. A pointer to `const` holds bit 23 set for an object in data memory (ADR 0003),
   which is left out, so that an object has one text whatever the type of the pointer. */
static void __pf_p(unsigned long v, unsigned char width, unsigned char flags)
{
    char tmp[6];
    unsigned char n = 0, d;
    v &= 0x7FFFFFUL;
    do {
        d = (unsigned char)(v & 15);
        tmp[n++] = (char)(d < 10 ? '0' + d : 'a' + d - 10);
        v >>= 4;
    } while (v);
    __pf_digits(tmp, n, 0, 16, 0, width, (flags & 1) | 4, 0);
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

/* `%e` and `%g`: the float with bits `a` to `prec` significant digits (`%g`) or `prec` digits after the first (`%e`), rounded to
   nearest with ties to even. The value is exact in binary: `ip` holds its integer part (below 2^128) and `fr` its fraction in
   units of 2^-152 (a float has nothing below 2^-149), least significant byte first. */
static void __pf_eg(unsigned long a, unsigned char prec, unsigned char width, unsigned char flags, char conv)
{
    unsigned char ip[16], fr[19], id[39], dig[11];
    char out[20];
    unsigned char neg = (unsigned char)(a >> 31), upper = conv == 'E' || conv == 'G', general = conv == 'g' || conv == 'G';
    int ex = (int)((a >> 23) & 0xFF), x = 0, e2;
    unsigned long m = a & 0x7FFFFFUL;
    unsigned char i, k, n, nid = 0, first = 0, sticky = 0, fixed = 0, nd, len, special = 0;
    unsigned int cur;
    char sign = 0;
    if (neg)
        sign = '-';
    else if (flags & 8)
        sign = '+';
    else if (flags & 16)
        sign = ' ';
    n = 0;
    if (ex == 255) {
        const char *t = m ? (upper ? "NAN" : "nan") : (upper ? "INF" : "inf");
        if (m)
            sign = 0;
        while (n < 3) {
            out[n] = t[n];
            n++;
        }
        special = 1;
    } else {
        if (ex == 0)
            m = 0;
        else
            m |= 0x800000UL;
        for (i = 0; i < 16; i++)
            ip[i] = 0;
        for (i = 0; i < 19; i++)
            fr[i] = 0;
        e2 = ex - 150;
        for (i = 0; i < 24; i++) {
            if (m & (1UL << i)) {
                int p = (int)i + e2;
                if (p >= 0)
                    ip[p >> 3] |= (unsigned char)(1 << (p & 7));
                else {
                    p += 152;
                    if (p >= 0)
                        fr[p >> 3] |= (unsigned char)(1 << (p & 7));
                }
            }
        }
        /* the digits of the integer part, least significant first */
        for (;;) {
            for (i = 0, k = 0; i < 16; i++)
                k |= ip[i];
            if (!k)
                break;
            cur = 0;
            for (i = 16; i; i--) {
                cur = (cur << 8) | ip[i - 1];
                ip[i - 1] = (unsigned char)(cur / 10);
                cur %= 10;
            }
            id[nid++] = (unsigned char)cur;
        }
        /* `%e` shows prec + 1 digits; `%g` shows prec, at least one */
        if (!general)
            nd = prec + 1;
        else
            nd = prec ? prec : 1;
        if (nid)
            x = nid - 1;
        else if (m) {
            /* below 1: the first digit that is not zero */
            x = 0;
            do {
                cur = 0;
                for (i = 0; i < 19; i++) {
                    cur += fr[i] * 10u;
                    fr[i] = (unsigned char)cur;
                    cur >>= 8;
                }
                x--;
                first = (unsigned char)cur;
            } while (!first);
        }
        /* one digit more than is shown, to round by */
        for (k = 0; k <= nd; k++) {
            if (k < nid)
                dig[k] = id[nid - 1 - k];
            else if (first) {
                dig[k] = first;
                first = 0;
            } else {
                cur = 0;
                for (i = 0; i < 19; i++) {
                    cur += fr[i] * 10u;
                    fr[i] = (unsigned char)cur;
                    cur >>= 8;
                }
                dig[k] = (unsigned char)cur;
            }
        }
        for (i = 0; i < 19; i++)
            sticky |= fr[i];
        for (k = nd + 1; k < nid; k++)
            sticky |= id[nid - 1 - k];
        if (dig[nd] > 5 || (dig[nd] == 5 && (sticky || (dig[nd - 1] & 1)))) {
            k = nd;
            while (k && dig[k - 1] == 9)
                dig[--k] = 0;
            if (k)
                dig[k - 1]++;
            else {
                dig[0] = 1;
                x++;
            }
        }
        /* C99 7.19.6.1p8: `%g` is written as `%f` when the exponent is at least -4 and below the precision */
        if (general) {
            fixed = x >= -4 && x < (int)nd;
            if (!(flags & 4)) {
                k = (fixed && x > 0) ? (unsigned char)(x + 1) : 1;
                while (nd > k && !dig[nd - 1])
                    nd--;
            }
        }
        if (fixed && x < 0) {
            out[n++] = '0';
            out[n++] = '.';
            for (k = 1; k < (unsigned char)-x; k++)
                out[n++] = '0';
            for (k = 0; k < nd; k++)
                out[n++] = (char)('0' + dig[k]);
        } else {
            unsigned char whole = fixed ? (unsigned char)(x + 1) : 1;
            for (k = 0; k < nd; k++) {
                if (k == whole)
                    out[n++] = '.';
                out[n++] = (char)('0' + dig[k]);
            }
            if (nd == whole && (flags & 4))
                out[n++] = '.';
            if (!fixed) {
                unsigned char v = (unsigned char)(x < 0 ? -x : x);
                out[n++] = upper ? 'E' : 'e';
                out[n++] = x < 0 ? '-' : '+';
                out[n++] = (char)('0' + v / 10);
                out[n++] = (char)('0' + v % 10);
            }
        }
    }
    len = n + (sign ? 1 : 0);
    if (!(flags & 1) && (!(flags & 2) || special) && width > len)
        __pf_pad(width - len, ' ');
    if (sign)
        __pf_out(sign);
    if (!(flags & 1) && (flags & 2) && !special && width > len)
        __pf_pad(width - len, '0');
    for (k = 0; k < n; k++)
        __pf_out(out[k]);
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

/* The format of `vprintf`, `vsprintf` and `vsnprintf`, read as the program runs. It takes what the expanded `printf` takes,
   and a precision on integers and strings as well. The length `ll` (and `j`), `%a` and `%n` are not provided: from the
   first of them on, the rest of the format is written as it stands and no more arguments are taken. */

/* `%f %e %g`, given the bits of the value: emptied by the compiler in a program that passes no `float` to a variadic
   function. No floating type is named here, which would bring the float library into every program of some parts. */
static void __vpf_float(unsigned long bits, unsigned char prec, unsigned char width, unsigned char flags, char conv)
{
    if (conv == 'f' || conv == 'F')
        __pf_f(bits, prec, width, flags);
    else
        __pf_eg(bits, prec, width, flags, conv);
}

/* `prec` is below 0 when none was given */
static void __vpf_int(unsigned long v, unsigned char neg, unsigned char base, char conv, unsigned char width,
                      unsigned char flags, int prec)
{
    char tmp[11], sign = 0;
    unsigned char n = 0, d, prefix = 0;
    unsigned int zeros = 0, len;
    unsigned char zero = v == 0;
    while (v) {
        d = (unsigned char)(v % base);
        tmp[n++] = (char)(d < 10 ? '0' + d : (conv == 'X' ? 'A' : 'a') + d - 10);
        v /= base;
    }
    if (!n && prec)
        tmp[n++] = '0';
    if (prec > (int)n)
        zeros = (unsigned int)prec - n;
    if (conv == 'd' || conv == 'i') {
        if (neg)
            sign = '-';
        else if (flags & 8)
            sign = '+';
        else if (flags & 16)
            sign = ' ';
    }
    if (flags & 4) {
        if (base == 16 && !zero)
            prefix = 2;
        else if (base == 8 && !zeros && (!n || tmp[n - 1] != '0'))
            zeros = 1;
    }
    len = n + zeros + (sign ? 1 : 0) + prefix;
    if (prec >= 0)
        flags &= (unsigned char)~2;
    if (!(flags & 3) && width > len)
        __pf_pad((unsigned char)(width - len), ' ');
    if (sign)
        __pf_out(sign);
    if (prefix) {
        __pf_out('0');
        __pf_out(conv);
    }
    if ((flags & 3) == 2 && width > len)
        __pf_pad((unsigned char)(width - len), '0');
    while (zeros--)
        __pf_out('0');
    while (n)
        __pf_out(tmp[--n]);
    if ((flags & 1) && width > len)
        __pf_pad((unsigned char)(width - len), ' ');
}

static void __vpf(const char *f, va_list ap)
{
    char c;
    while ((c = *f++) != 0) {
        const char *start = f - 1;
        unsigned char flags = 0, width = 0, h = 0, l = 0, unknown = 0;
        int prec = -1;
        if (c != '%') {
            __pf_out(c);
            continue;
        }
        for (;;) {
            c = *f++;
            if (c == '-')
                flags |= 1;
            else if (c == '0')
                flags |= 2;
            else if (c == '#')
                flags |= 4;
            else if (c == '+')
                flags |= 8;
            else if (c == ' ')
                flags |= 16;
            else
                break;
        }
        if (c == '*') {
            int w = va_arg(ap, int);
            flags = __pf_sflags(w, flags);
            width = __pf_swidth(w);
            c = *f++;
        } else {
            unsigned int w = 0;
            for (; c >= '0' && c <= '9'; c = *f++)
                if (w <= 255)
                    w = w * 10 + (unsigned char)(c - '0');
            width = w > 255 ? 255 : (unsigned char)w;
        }
        if (c == '.') {
            c = *f++;
            prec = 0;
            if (c == '*') {
                prec = va_arg(ap, int);
                if (prec < 0)
                    prec = -1;
                c = *f++;
            } else {
                for (; c >= '0' && c <= '9'; c = *f++)
                    if (prec <= 255)
                        prec = prec * 10 + (c - '0');
            }
        }
        for (;; c = *f++) {
            if (c == 'h')
                h++;
            else if (c == 'l')
                l++;
            else if (c == 'j')
                l += 2;
            else if (c != 'z' && c != 't')
                break;
        }
        if (l > 1)
            unknown = 1;
        else switch (c) {
        case 'd':
        case 'i': {
            long v = l ? va_arg(ap, long) : va_arg(ap, int);
            if (h == 1)
                v = (short)v;
            else if (h)
                v = (signed char)v;
            __vpf_int(v < 0 ? -(unsigned long)v : (unsigned long)v, v < 0, 10, c, width, flags, prec);
            break;
        }
        case 'u':
        case 'o':
        case 'x':
        case 'X': {
            unsigned long v = l ? va_arg(ap, unsigned long) : va_arg(ap, unsigned int);
            if (h == 1)
                v = (unsigned short)v;
            else if (h)
                v = (unsigned char)v;
            __vpf_int(v, 0, c == 'u' ? 10 : c == 'o' ? 8 : 16, c, width, flags, prec);
            break;
        }
        case 'c':
            __pf_c(va_arg(ap, int), width, flags);
            break;
        case 's': {
            const char *s = va_arg(ap, const char *);
            unsigned int n = 0;
            unsigned int most = prec < 0 ? 0xFFFFu : (unsigned int)prec;
            while (n < most && s[n])
                n++;
            if (!(flags & 1) && width > n)
                __pf_pad((unsigned char)(width - n), ' ');
            {
                unsigned int i;
                for (i = 0; i < n; i++)
                    __pf_out(s[i]);
            }
            if ((flags & 1) && width > n)
                __pf_pad((unsigned char)(width - n), ' ');
            break;
        }
        case 'p': {
            const void *p = va_arg(ap, const void *);
            __pf_p((unsigned long)p, width, flags);
            break;
        }
        case 'f':
        case 'F':
        case 'e':
        case 'E':
        case 'g':
        case 'G':
            __vpf_float(va_arg(ap, unsigned long), __pf_sprec(prec), width, flags, c);
            break;
        case '%':
            __pf_out('%');
            break;
        default:
            unknown = 1;
            break;
        }
        if (unknown) {
            __pf_lit(start);
            return;
        }
    }
}

static int vsnprintf(char *s, size_t n, const char *format, va_list ap)
{
    __pf_begin_n(s, n);
    __vpf(format, ap);
    return __pf_end_n();
}

static int vsprintf(char *s, const char *format, va_list ap)
{
    __pf_begin(s);
    __vpf(format, ap);
    return __pf_end();
}

static int vprintf(const char *format, va_list ap)
{
    __pf_begin((char *)0);
    __vpf(format, ap);
    return __pf_end();
}
#endif
