/* The floating-point library: IEEE 754 single precision on 32-bit patterns. The compiler adds this file in front of a program
   that uses `float`, `double` or a floating constant, and turns the operators and conversions into calls of these routines.
   Nothing here costs anything unless a program calls it.

   A float is the unsigned long that holds its bits: sign 1, exponent 8, fraction 23. Round to nearest, ties to even.
   Denormal operands are read as zero and a result too small for a normal number becomes zero (the target's own library does
   the same); infinities and NaNs behave as in IEEE 754 (a NaN compares unequal to everything, itself included). */
#ifndef _CPIC_FLOAT_H
#define _CPIC_FLOAT_H

#define __F_SIGN 0x80000000UL
#define __F_NAN 0x7FC00000UL
#define __F_INF 0x7F800000UL

/* The result of rounding the 24-bit mantissa `m` with the bit below it (`r`) and whether anything lies below that (`s`); `e`
   is the biased exponent. Overflow gives infinity and underflow zero. */
static unsigned long __f_pack(unsigned char neg, int e, unsigned long m, unsigned char r, unsigned char s)
{
    if (r && (s || (m & 1)))
        m++;
    if (m >= 0x1000000UL) {
        m >>= 1;
        e++;
    }
    if (e >= 255)
        return (neg ? __F_SIGN : 0) | __F_INF;
    if (e <= 0)
        return neg ? __F_SIGN : 0;
    return (neg ? __F_SIGN : 0) | ((unsigned long)e << 23) | (m & 0x7FFFFFUL);
}

/* On the PIC18 and PIC16 the compiler puts a routine in assembly in place of this body (crates/backend/src/codegen/float.rs
   and codegen16/float.rs); only the dsPIC33 builds the C. */
static unsigned long __fadd(unsigned long a, unsigned long b)
{
    unsigned char sa = (unsigned char)(a >> 31), sb = (unsigned char)(b >> 31), neg;
    int ea = (int)((a >> 23) & 0xFF), eb = (int)((b >> 23) & 0xFF), e, d;
    unsigned long ma = a & 0x7FFFFFUL, mb = b & 0x7FFFFFUL, m, t;
    if (ea == 255 || eb == 255) {
        if (ea == 255 && ma)
            return a | 0x400000UL;
        if (eb == 255 && mb)
            return b | 0x400000UL;
        if (ea == 255 && eb == 255)
            return sa == sb ? a : __F_NAN;
        return ea == 255 ? a : b;
    }
    if (ea == 0 && eb == 0)
        return (sa && sb) ? __F_SIGN : 0;
    if (ea == 0)
        return b;
    if (eb == 0)
        return a;
    ma = (ma | 0x800000UL) << 3;
    mb = (mb | 0x800000UL) << 3;
    if (ea < eb) {
        t = ma; ma = mb; mb = t;
        e = ea; ea = eb; eb = e;
        neg = sa; sa = sb; sb = neg;
    }
    d = ea - eb;
    if (d > 26)
        mb = 1;
    else if (d) {
        t = mb & ((1UL << d) - 1);
        mb >>= d;
        if (t)
            mb |= 1;
    }
    e = ea;
    if (sa == sb) {
        m = ma + mb;
        neg = sa;
        if (m & 0x8000000UL) {
            m = (m >> 1) | (m & 1);
            e++;
        }
    } else {
        if (ma >= mb) {
            m = ma - mb;
            neg = sa;
        } else {
            m = mb - ma;
            neg = sb;
        }
        if (m == 0)
            return 0;
        while (!(m & 0x4000000UL)) {
            m <<= 1;
            e--;
        }
    }
    /* m holds the mantissa in bits 26..3 and the three bits below it */
    return __f_pack(neg, e, m >> 3, (unsigned char)((m >> 2) & 1), (unsigned char)((m & 3) != 0));
}

static unsigned long __fsub(unsigned long a, unsigned long b)
{
    return __fadd(a, b ^ __F_SIGN);
}

/* Assembly on the PIC18 and PIC16, like __fadd. */
static unsigned long __fmul(unsigned long a, unsigned long b)
{
    unsigned char neg = (unsigned char)((a ^ b) >> 31);
    int ea = (int)((a >> 23) & 0xFF), eb = (int)((b >> 23) & 0xFF), e;
    unsigned long ma = a & 0x7FFFFFUL, mb = b & 0x7FFFFFUL;
    unsigned long a0, a1, b0, b1, mid, lo, hi;
    if (ea == 255 || eb == 255) {
        if ((ea == 255 && ma) || (eb == 255 && mb))
            return __F_NAN;
        if (ea == 0 || eb == 0)
            return __F_NAN;
        return (neg ? __F_SIGN : 0) | __F_INF;
    }
    if (ea == 0 || eb == 0)
        return neg ? __F_SIGN : 0;
    ma |= 0x800000UL;
    mb |= 0x800000UL;
    /* the 48-bit product in two 24-bit halves, from 12-bit pieces */
    a0 = ma & 0xFFF; a1 = ma >> 12;
    b0 = mb & 0xFFF; b1 = mb >> 12;
    mid = a0 * b1 + a1 * b0;
    lo = a0 * b0 + ((mid & 0xFFF) << 12);
    hi = a1 * b1 + (mid >> 12) + (lo >> 24);
    lo &= 0xFFFFFFUL;
    e = ea + eb - 127;
    if (hi & 0x800000UL) {
        e++;
        return __f_pack(neg, e, hi, (unsigned char)((lo >> 23) & 1), (unsigned char)((lo & 0x7FFFFFUL) != 0));
    }
    return __f_pack(neg, e, (hi << 1) | (lo >> 23), (unsigned char)((lo >> 22) & 1), (unsigned char)((lo & 0x3FFFFFUL) != 0));
}

#ifdef __PIC18__
/* What rounding `a * b` lost, exact, for `__m_twoprod` of <math.h>: assembly alone (crates/backend/src/codegen/float.rs),
   which takes the place of this body. */
static unsigned long __fmulerr(unsigned long a, unsigned long b)
{
    return a & b;
}
#endif

/* Assembly on the PIC18 and PIC16, like __fadd. */
static unsigned long __fdiv(unsigned long a, unsigned long b)
{
    unsigned char neg = (unsigned char)((a ^ b) >> 31), i;
    int ea = (int)((a >> 23) & 0xFF), eb = (int)((b >> 23) & 0xFF), e;
    unsigned long ma = a & 0x7FFFFFUL, mb = b & 0x7FFFFFUL, q = 0, r;
    if ((ea == 255 && ma) || (eb == 255 && mb))
        return __F_NAN;
    if (ea == 255) {
        if (eb == 255)
            return __F_NAN;
        return (neg ? __F_SIGN : 0) | __F_INF;
    }
    if (eb == 255)
        return neg ? __F_SIGN : 0;
    if (eb == 0) {
        if (ea == 0)
            return __F_NAN;
        return (neg ? __F_SIGN : 0) | __F_INF;
    }
    if (ea == 0)
        return neg ? __F_SIGN : 0;
    ma |= 0x800000UL;
    mb |= 0x800000UL;
    /* q = floor(ma / mb * 2^25), 25 or 26 bits, one bit at a time */
    r = ma;
    for (i = 0; i < 26; i++) {
        q <<= 1;
        if (r >= mb) {
            r -= mb;
            q |= 1;
        }
        r <<= 1;
    }
    e = ea - eb + 127;
    if (q & 0x2000000UL)
        return __f_pack(neg, e, q >> 2, (unsigned char)((q >> 1) & 1), (unsigned char)((q & 1) || r));
    return __f_pack(neg, e - 1, q >> 1, (unsigned char)(q & 1), (unsigned char)(r != 0));
}

static unsigned char __fnan(unsigned long a)
{
    return (a & 0x7FFFFFFFUL) > __F_INF;
}

/* a denormal number read as the zero of its sign */
static unsigned long __fz(unsigned long a)
{
    return (a & 0x7F800000UL) ? a : (a & __F_SIGN);
}

static unsigned char __feq(unsigned long a, unsigned long b)
{
    a = __fz(a);
    b = __fz(b);
    if (__fnan(a) || __fnan(b))
        return 0;
    if (((a | b) & 0x7FFFFFFFUL) == 0)
        return 1;
    return a == b;
}

static unsigned char __flt(unsigned long a, unsigned long b)
{
    unsigned char sa, sb;
    a = __fz(a);
    b = __fz(b);
    sa = (unsigned char)(a >> 31);
    sb = (unsigned char)(b >> 31);
    if (__fnan(a) || __fnan(b))
        return 0;
    if (((a | b) & 0x7FFFFFFFUL) == 0)
        return 0;
    if (sa != sb)
        return sa;
    return sa ? a > b : a < b;
}

static unsigned char __fle(unsigned long a, unsigned long b)
{
    return __feq(a, b) || __flt(a, b);
}

/* an unsigned value to a float */
static unsigned long __utof(unsigned long v)
{
    unsigned char p = 31;
    unsigned long m;
    unsigned char r = 0, s = 0, sh;
    if (v == 0)
        return 0;
    while (!(v & 0x80000000UL)) {
        v <<= 1;
        p--;
    }
    /* v has its leading one at bit 31: the mantissa is the top 24 bits */
    m = v >> 8;
    sh = (unsigned char)(v & 0xFF);
    r = (unsigned char)(sh >> 7);
    s = (unsigned char)((sh & 0x7F) != 0);
    return __f_pack(0, 127 + p, m, r, s);
}

static unsigned long __itof(long v)
{
    if (v < 0)
        return __utof(-(unsigned long)v) | __F_SIGN;
    return __utof((unsigned long)v);
}

/* the unsigned value of a float, cut towards zero; a negative number gives 0 and too large a number all ones */
static unsigned long __ftoul(unsigned long a)
{
    int e = (int)((a >> 23) & 0xFF) - 127;
    unsigned long m;
    if ((a & __F_SIGN) || e < 0 || __fnan(a))
        return 0;
    if (e >= 32)
        return 0xFFFFFFFFUL;
    m = (a & 0x7FFFFFUL) | 0x800000UL;
    if (e >= 23)
        return m << (e - 23);
    return m >> (23 - e);
}

/* the signed value of a float, cut towards zero; out of range gives the nearest limit */
static long __ftol(unsigned long a)
{
    int e = (int)((a >> 23) & 0xFF) - 127;
    unsigned long m;
    if (__fnan(a) || e < 0)
        return 0;
    if (e >= 31)
        return (a & __F_SIGN) ? (long)0x80000000UL : 0x7FFFFFFFL;
    m = (a & 0x7FFFFFUL) | 0x800000UL;
    m = e >= 23 ? m << (e - 23) : m >> (23 - e);
    return (a & __F_SIGN) ? -(long)m : (long)m;
}
#endif
