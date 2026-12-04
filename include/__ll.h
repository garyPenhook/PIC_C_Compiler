/* The 64-bit integer library: `long long` and `unsigned long long` are eight bytes (low word first) whose arithmetic is done by
   the routines below (ADR 0005). The compiler adds this file in front of a program that has `long long` in it, and turns the
   operators and conversions into calls of these routines on the addresses of hidden temporaries. Nothing here costs anything
   unless a program calls it. The pointers are not `const`: a `const` pointer is a 24-bit generic pointer, through which a
   structure cannot be copied.

   A shift count of 64 or more gives 0 (all ones for `>>` of a negative value); division by zero gives all ones with the
   remainder equal to the dividend; neither traps (DIALECT.md). Results do not depend on whether `r` is also an operand. */
#ifndef _CPIC_LL_H
#define _CPIC_LL_H

typedef struct {
    unsigned long lo, hi;
} __ll_t;

static void __ll_add(__ll_t *r, __ll_t *a, __ll_t *b)
{
    unsigned long lo = a->lo + b->lo;
    unsigned long hi = a->hi + b->hi + (lo < a->lo);
    r->lo = lo;
    r->hi = hi;
}

static void __ll_sub(__ll_t *r, __ll_t *a, __ll_t *b)
{
    unsigned long lo = a->lo - b->lo;
    unsigned long hi = a->hi - b->hi - (a->lo < b->lo);
    r->lo = lo;
    r->hi = hi;
}

static void __ll_and(__ll_t *r, __ll_t *a, __ll_t *b)
{
    r->lo = a->lo & b->lo;
    r->hi = a->hi & b->hi;
}

static void __ll_or(__ll_t *r, __ll_t *a, __ll_t *b)
{
    r->lo = a->lo | b->lo;
    r->hi = a->hi | b->hi;
}

static void __ll_xor(__ll_t *r, __ll_t *a, __ll_t *b)
{
    r->lo = a->lo ^ b->lo;
    r->hi = a->hi ^ b->hi;
}

static void __ll_not(__ll_t *r, __ll_t *a)
{
    r->lo = ~a->lo;
    r->hi = ~a->hi;
}

static void __ll_neg(__ll_t *r, __ll_t *a)
{
    unsigned long lo = 0UL - a->lo;
    unsigned long hi = ~a->hi + (a->lo == 0);
    r->lo = lo;
    r->hi = hi;
}

static void __ll_from_s(__ll_t *r, long v)
{
    r->lo = (unsigned long)v;
    r->hi = v < 0 ? 0xFFFFFFFFUL : 0UL;
}

static void __ll_from_u(__ll_t *r, unsigned long v)
{
    r->lo = v;
    r->hi = 0UL;
}

static unsigned char __ll_eq(__ll_t *a, __ll_t *b)
{
    return a->lo == b->lo && a->hi == b->hi;
}

static unsigned char __ll_ltu(__ll_t *a, __ll_t *b)
{
    return a->hi < b->hi || (a->hi == b->hi && a->lo < b->lo);
}

static unsigned char __ll_lts(__ll_t *a, __ll_t *b)
{
    return (long)a->hi < (long)b->hi || (a->hi == b->hi && a->lo < b->lo);
}

static void __ll_shl(__ll_t *r, __ll_t *a, unsigned int n)
{
    unsigned long lo = a->lo, hi = a->hi;
    if (n >= 64) {
        lo = 0;
        hi = 0;
    } else if (n >= 32) {
        hi = lo << (n - 32);
        lo = 0;
    } else if (n) {
        hi = (hi << n) | (lo >> (32 - n));
        lo <<= n;
    }
    r->lo = lo;
    r->hi = hi;
}

static void __ll_shr(__ll_t *r, __ll_t *a, unsigned int n)
{
    unsigned long lo = a->lo, hi = a->hi;
    if (n >= 64) {
        lo = 0;
        hi = 0;
    } else if (n >= 32) {
        lo = hi >> (n - 32);
        hi = 0;
    } else if (n) {
        lo = (lo >> n) | (hi << (32 - n));
        hi >>= n;
    }
    r->lo = lo;
    r->hi = hi;
}

/* an arithmetic shift right: the sign bit is copied in */
static void __ll_sar(__ll_t *r, __ll_t *a, unsigned int n)
{
    unsigned long lo = a->lo, hi = a->hi;
    unsigned long fill = (hi & 0x80000000UL) ? 0xFFFFFFFFUL : 0UL;
    if (n >= 64) {
        lo = fill;
        hi = fill;
    } else if (n >= 32) {
        lo = n == 32 ? hi : ((hi >> (n - 32)) | (fill << (64 - n)));
        hi = fill;
    } else if (n) {
        lo = (lo >> n) | (hi << (32 - n));
        hi = (hi >> n) | (fill << (32 - n));
    }
    r->lo = lo;
    r->hi = hi;
}

/* the 64-bit product of two 32-bit numbers: the low word is returned, the high word stored */
static unsigned long __ll_mul32(unsigned long a, unsigned long b, unsigned long *hi)
{
    unsigned long a0 = a & 0xFFFFUL, a1 = a >> 16, b0 = b & 0xFFFFUL, b1 = b >> 16;
    unsigned long p00 = a0 * b0, p01 = a0 * b1, p10 = a1 * b0, p11 = a1 * b1;
    unsigned long mid = (p00 >> 16) + (p01 & 0xFFFFUL) + (p10 & 0xFFFFUL);
    *hi = p11 + (p01 >> 16) + (p10 >> 16) + (mid >> 16);
    return (p00 & 0xFFFFUL) | (mid << 16);
}

static void __ll_mul(__ll_t *r, __ll_t *a, __ll_t *b)
{
    unsigned long hi, lo;
    lo = __ll_mul32(a->lo, b->lo, &hi);
    hi += a->lo * b->hi + a->hi * b->lo;
    r->lo = lo;
    r->hi = hi;
}

/* unsigned division and remainder, a bit at a time; either result may be null */
static void __ll_udivmod(__ll_t *q, __ll_t *m, __ll_t *a, __ll_t *b)
{
    unsigned long nl = a->lo, nh = a->hi, dl = b->lo, dh = b->hi;
    unsigned long ql = 0, qh = 0, rl = 0, rh = 0;
    unsigned char i, top;
    if (dl == 0 && dh == 0) {
        ql = 0xFFFFFFFFUL;
        qh = 0xFFFFFFFFUL;
        rl = nl;
        rh = nh;
    } else {
        for (i = 0; i < 64; i++) {
            top = (unsigned char)(rh >> 31);
            rh = (rh << 1) | (rl >> 31);
            rl = (rl << 1) | (nh >> 31);
            nh = (nh << 1) | (nl >> 31);
            nl <<= 1;
            qh = (qh << 1) | (ql >> 31);
            ql <<= 1;
            if (top || rh > dh || (rh == dh && rl >= dl)) {
                rh = rh - dh - (rl < dl);
                rl = rl - dl;
                ql |= 1;
            }
        }
    }
    if (q) {
        q->lo = ql;
        q->hi = qh;
    }
    if (m) {
        m->lo = rl;
        m->hi = rh;
    }
}

static void __ll_divu(__ll_t *r, __ll_t *a, __ll_t *b)
{
    __ll_t q;
    __ll_udivmod(&q, 0, a, b);
    *r = q;
}

static void __ll_modu(__ll_t *r, __ll_t *a, __ll_t *b)
{
    __ll_t m;
    __ll_udivmod(0, &m, a, b);
    *r = m;
}

/* signed: the quotient is cut towards zero, the remainder has the sign of the dividend */
static void __ll_divmods(__ll_t *q, __ll_t *m, __ll_t *a, __ll_t *b)
{
    __ll_t x = *a, y = *b, qq, mm;
    unsigned char na = (unsigned char)(a->hi >> 31), nb = (unsigned char)(b->hi >> 31);
    if (na)
        __ll_neg(&x, a);
    if (nb)
        __ll_neg(&y, b);
    __ll_udivmod(&qq, &mm, &x, &y);
    if (b->lo == 0 && b->hi == 0) {
        qq.lo = 0xFFFFFFFFUL;
        qq.hi = 0xFFFFFFFFUL;
        mm = *a;
    } else {
        if (na != nb)
            __ll_neg(&qq, &qq);
        if (na)
            __ll_neg(&mm, &mm);
    }
    *q = qq;
    *m = mm;
}

static void __ll_divs(__ll_t *r, __ll_t *a, __ll_t *b)
{
    __ll_t q, m;
    __ll_divmods(&q, &m, a, b);
    *r = q;
}

static void __ll_mods(__ll_t *r, __ll_t *a, __ll_t *b)
{
    __ll_t q, m;
    __ll_divmods(&q, &m, a, b);
    *r = m;
}

#ifdef _CPIC_FLOAT_H
/* a 64-bit integer to a float, rounded to nearest with ties to even; `sgn` says the integer is signed */
static unsigned long __ll_tof(__ll_t *a, unsigned char sgn)
{
    unsigned long lo = a->lo, hi = a->hi;
    unsigned char neg = 0, p = 63, r, s;
    __ll_t t;
    if (sgn && (hi & 0x80000000UL)) {
        neg = 1;
        __ll_neg(&t, a);
        lo = t.lo;
        hi = t.hi;
    }
    if (lo == 0 && hi == 0)
        return 0;
    while (!(hi & 0x80000000UL)) {
        hi = (hi << 1) | (lo >> 31);
        lo <<= 1;
        p--;
    }
    /* the leading one is at bit 63: the mantissa is the top 24 bits */
    r = (unsigned char)((hi >> 7) & 1);
    s = (unsigned char)(((hi & 0x7FUL) != 0) || lo != 0);
    return __f_pack(neg, 127 + p, hi >> 8, r, s);
}

/* a float to a 64-bit integer, cut towards zero; a not-a-number gives 0 and a number out of range the nearest limit */
static void __ll_fromf(__ll_t *r, unsigned long a, unsigned char sgn)
{
    int e = (int)((a >> 23) & 0xFF) - 127;
    unsigned char neg = (unsigned char)(a >> 31);
    __ll_t t;
    r->lo = 0;
    r->hi = 0;
    if (__fnan(a) || e < 0 || (neg && !sgn))
        return;
    if (e >= (sgn ? 63 : 64)) {
        if (sgn && neg) {
            r->hi = 0x80000000UL;
        } else {
            r->lo = 0xFFFFFFFFUL;
            r->hi = sgn ? 0x7FFFFFFFUL : 0xFFFFFFFFUL;
            if (sgn)
                r->lo = 0xFFFFFFFFUL;
        }
        return;
    }
    t.lo = (a & 0x7FFFFFUL) | 0x800000UL;
    t.hi = 0;
    if (e >= 23)
        __ll_shl(r, &t, e - 23);
    else
        __ll_shr(r, &t, 23 - e);
    if (neg)
        __ll_neg(r, r);
}
#endif
#endif
