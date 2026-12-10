/* <math.h> (C99 7.12). `float`, `double` and `long double` are all IEEE 754 single precision (DIALECT.md), so each
   function is written once, under its `double` name, and the `f` and `l` names are the same function.

   There are no subnormal numbers: one given as an argument is read as zero, and a result too small for a normal number is
   zero. A domain error sets `errno` to EDOM and returns a NaN; a pole or an overflow sets ERANGE and returns an infinity;
   a result that underflows sets ERANGE and returns zero. There are no floating-point exception flags. */
#ifndef _CPIC_MATH_H
#define _CPIC_MATH_H

#ifndef _CPIC_ERRNO_OBJECT
#define _CPIC_ERRNO_OBJECT
static int __errno_value;
#endif

typedef float float_t;
typedef float double_t;

/* the 32 bits of a `float`, which the functions work on */
typedef unsigned long __m_u32;
typedef union { float f; __m_u32 u; } __m_bits;

#define __M_SIGN ((__m_u32)0x80000000UL)
#define __M_ABS ((__m_u32)0x7FFFFFFFUL)
#define __M_EXP ((__m_u32)0x7F800000UL)
#define __M_MANT ((__m_u32)0x007FFFFFUL)
#define __M_ONE ((__m_u32)0x3F800000UL)

static __m_u32 __m_u(float x)
{
    __m_bits b;
    b.f = x;
    return b.u;
}

static float __m_f(__m_u32 u)
{
    __m_bits b;
    b.u = u;
    return b.f;
}

/* constant expressions, so that they can initialise static objects */
#define INFINITY (1.0f / 0.0f)
#define NAN (0.0f / 0.0f)
#define HUGE_VAL INFINITY
#define HUGE_VALF INFINITY
#define HUGE_VALL INFINITY

#define FP_NAN 0
#define FP_INFINITE 1
#define FP_ZERO 2
#define FP_SUBNORMAL 3
#define FP_NORMAL 4
#define FP_ILOGB0 (-32767 - 1)
#define FP_ILOGBNAN 32767
#define MATH_ERRNO 1
#define MATH_ERREXCEPT 2
#define math_errhandling MATH_ERRNO

static int __m_fpclassify(float x)
{
    __m_u32 a = __m_u(x) & __M_ABS;
    if (a > __M_EXP)
        return FP_NAN;
    if (a == __M_EXP)
        return FP_INFINITE;
    return (a & __M_EXP) ? FP_NORMAL : FP_ZERO;
}

static int __m_isnan(float x) { return (__m_u(x) & __M_ABS) > __M_EXP; }
static int __m_isinf(float x) { return (__m_u(x) & __M_ABS) == __M_EXP; }
static int __m_isfinite(float x) { return (__m_u(x) & __M_EXP) != __M_EXP; }
static int __m_signbit(float x) { return (__m_u(x) & __M_SIGN) != 0; }
static int __m_isnormal(float x) { return __m_fpclassify(x) == FP_NORMAL; }
static int __m_islessgreater(float x, float y) { return x < y || x > y; }
static int __m_isunordered(float x, float y) { return __m_isnan(x) || __m_isnan(y); }

#define fpclassify(x) __m_fpclassify(x)
#define isnan(x) __m_isnan(x)
#define isinf(x) __m_isinf(x)
#define isfinite(x) __m_isfinite(x)
#define isnormal(x) __m_isnormal(x)
#define signbit(x) __m_signbit(x)
#define isgreater(x, y) ((x) > (y))
#define isgreaterequal(x, y) ((x) >= (y))
#define isless(x, y) ((x) < (y))
#define islessequal(x, y) ((x) <= (y))
#define islessgreater(x, y) __m_islessgreater((x), (y))
#define isunordered(x, y) __m_isunordered((x), (y))

/* ---- the errors -------------------------------------------------------------------------------------------------- */

static float __m_domain(void)
{
    __errno_value = 1;
    return NAN;
}

/* a pole or an overflow: an infinity of the sign given */
static float __m_range(__m_u32 sign)
{
    __errno_value = 2;
    return __m_f(sign | __M_EXP);
}

static float __m_underflow(__m_u32 sign)
{
    __errno_value = 2;
    return __m_f(sign);
}

/* ---- sign, neighbours, comparisons ------------------------------------------------------------------------------- */

static float fabs(float x) { return __m_f(__m_u(x) & __M_ABS); }

static float copysign(float x, float y) { return __m_f((__m_u(x) & __M_ABS) | (__m_u(y) & __M_SIGN)); }

static float nan(const char *tag)
{
    (void)tag;
    return NAN;
}

/* the next number after x towards y; the numbers next to zero are the smallest normal ones */
static float nextafter(float x, float y)
{
    __m_u32 u = __m_u(x), a = u & __M_ABS, v = __m_u(y);
    if (a > __M_EXP || (v & __M_ABS) > __M_EXP)
        return NAN;
    if (x == y)
        return y;
    if ((a & __M_EXP) == 0)
        return __m_f((v & __M_SIGN) | (__m_u32)0x00800000UL);
    if ((x < y) == !(u & __M_SIGN))
        u++;
    else
        u--;
    a = u & __M_ABS;
    if (a == __M_EXP) {
        __errno_value = 2;
    } else if ((a & __M_EXP) == 0) {
        __errno_value = 2;
        u &= __M_SIGN;
    }
    return __m_f(u);
}

static float fmax(float x, float y)
{
    if (__m_isnan(x))
        return y;
    if (__m_isnan(y))
        return x;
    if (x == y)
        return __m_signbit(x) ? y : x;
    return x > y ? x : y;
}

static float fmin(float x, float y)
{
    if (__m_isnan(x))
        return y;
    if (__m_isnan(y))
        return x;
    if (x == y)
        return __m_signbit(x) ? x : y;
    return x < y ? x : y;
}

static float fdim(float x, float y)
{
    float r;
    if (__m_isnan(x) || __m_isnan(y))
        return NAN;
    if (!(x > y))
        return 0.0f;
    r = x - y;
    if (__m_isinf(r) && __m_isfinite(x) && __m_isfinite(y))
        __errno_value = 2;
    return r;
}

/* ---- rounding to a whole number ---------------------------------------------------------------------------------- */

/* the fraction bits of a magnitude below 2^23; for one below 1 all of it is fraction and this is not asked */
#define __M_FRACTION(e) (__M_MANT >> ((e) - 127))

static float trunc(float x)
{
    __m_u32 u = __m_u(x);
    int e = (int)((u >> 23) & 0xFF);
    if (e >= 150)
        return x;
    if (e < 127)
        return __m_f(u & __M_SIGN);
    return __m_f(u & ~__M_FRACTION(e));
}

static float floor(float x)
{
    __m_u32 u = __m_u(x);
    int e = (int)((u >> 23) & 0xFF);
    if (e >= 150)
        return x;
    if (e < 127) {
        if (e == 0 || !(u & __M_SIGN))
            return __m_f(u & __M_SIGN);
        return -1.0f;
    }
    if (u & __M_FRACTION(e)) {
        if (u & __M_SIGN)
            u += __M_FRACTION(e);
        u &= ~__M_FRACTION(e);
    }
    return __m_f(u);
}

static float ceil(float x)
{
    return -floor(-x);
}

/* to the nearest, halves away from zero */
static float round(float x)
{
    __m_u32 u = __m_u(x);
    int e = (int)((u >> 23) & 0xFF);
    if (e >= 150)
        return x;
    if (e < 126)
        return __m_f(u & __M_SIGN);
    if (e == 126)
        return __m_f((u & __M_SIGN) | __M_ONE);
    u += (__m_u32)0x00400000UL >> (e - 127);
    return __m_f(u & ~__M_FRACTION(e));
}

/* to the nearest, halves to even: the rounding the arithmetic uses */
static float rint(float x)
{
    __m_u32 u = __m_u(x), f, half;
    int e = (int)((u >> 23) & 0xFF);
    if (e >= 150)
        return x;
    if (e < 126 || (e == 126 && !(u & __M_MANT)))
        return __m_f(u & __M_SIGN);
    if (e == 126)
        return __m_f((u & __M_SIGN) | __M_ONE);
    f = u & __M_FRACTION(e);
    half = (__m_u32)0x00400000UL >> (e - 127);
    u -= f;
    /* the bit above the fraction is the last bit of the whole number (the implicit one when the number is 1 to 2) */
    if (f > half || (f == half && (e == 127 || (u & (half << 1)))))
        u += half << 1;
    return __m_f(u);
}

static float nearbyint(float x) { return rint(x); }

/* the whole number `x` as a `long`, with a domain error when it does not fit */
static long __m_tolong(float x)
{
    if (!(x >= -2147483648.0f && x < 2147483648.0f)) {
        __errno_value = 1;
        return __m_signbit(x) ? -2147483647L - 1 : 2147483647L;
    }
    return (long)x;
}

static long lrint(float x) { return __m_tolong(rint(x)); }
static long lround(float x) { return __m_tolong(round(x)); }

static long long __m_tollong(float x)
{
    if (!(x >= -9223372036854775808.0f && x < 9223372036854775808.0f)) {
        __errno_value = 1;
        return __m_signbit(x) ? -9223372036854775807LL - 1 : 9223372036854775807LL;
    }
    return (long long)x;
}

static long long llrint(float x) { return __m_tollong(rint(x)); }
static long long llround(float x) { return __m_tollong(round(x)); }

/* ---- taking a number apart and putting it together ---------------------------------------------------------------- */

static float frexp(float x, int *exp)
{
    __m_u32 u = __m_u(x);
    int e = (int)((u >> 23) & 0xFF);
    *exp = 0;
    if (e == 255)
        return x;
    if (e == 0)
        return __m_f(u & __M_SIGN);
    *exp = e - 126;
    return __m_f((u & (__M_SIGN | __M_MANT)) | (__m_u32)0x3F000000UL);
}

/* x * 2^n, rounded once. No errno: what the callers compute with it set it themselves. */
static float __m_scale(float x, long n)
{
    __m_u32 u = __m_u(x), s = u & __M_SIGN;
    int e = (int)((u >> 23) & 0xFF);
    long k;
    if (e == 255 || e == 0)
        return e == 0 ? __m_f(s) : x;
    if (n > 600)
        n = 600;
    if (n < -600)
        n = -600;
    k = e + n;
    if (k >= 255)
        return __m_f(s | __M_EXP);
    if (k >= 1)
        return __m_f((u & (__M_SIGN | __M_MANT)) | ((__m_u32)k << 23));
    /* below the smallest normal number; one just below it can still round up to it */
    if (k == 0 && (u & __M_MANT) == __M_MANT)
        return __m_f(s | (__m_u32)0x00800000UL);
    return __m_f(s);
}

static float scalbln(float x, long n)
{
    float r = __m_scale(x, n);
    if (__m_isfinite(x) && x != 0.0f) {
        if (__m_isinf(r) || r == 0.0f)
            __errno_value = 2;
    }
    return r;
}

static float scalbn(float x, int n) { return scalbln(x, n); }
static float ldexp(float x, int n) { return scalbln(x, n); }

static int ilogb(float x)
{
    __m_u32 a = __m_u(x) & __M_ABS;
    if (a > __M_EXP) {
        __errno_value = 1;
        return FP_ILOGBNAN;
    }
    if (a == __M_EXP) {
        __errno_value = 1;
        return 32767;
    }
    if (!(a & __M_EXP)) {
        __errno_value = 1;
        return FP_ILOGB0;
    }
    return (int)(a >> 23) - 127;
}

static float logb(float x)
{
    __m_u32 a = __m_u(x) & __M_ABS;
    if (a > __M_EXP)
        return x;
    if (a == __M_EXP)
        return INFINITY;
    if (!(a & __M_EXP))
        return __m_range(__M_SIGN);
    return (float)((int)(a >> 23) - 127);
}

static float modf(float x, float *whole)
{
    float w;
    if (__m_isinf(x)) {
        *whole = x;
        return copysign(0.0f, x);
    }
    w = trunc(x);
    *whole = w;
    if (__m_isnan(x))
        return x;
    return copysign(x - w, x);
}

/* ---- remainders: exact, on the bits ------------------------------------------------------------------------------- */

/* |x| - n * |y| with 0 <= result < |y| for finite non-zero x and y, and the low bits of n in *q */
static float __m_mod(__m_u32 x, __m_u32 y, unsigned char *q)
{
    int ex = (int)(x >> 23), ey = (int)(y >> 23);
    __m_u32 mx = (x & __M_MANT) | (__m_u32)0x00800000UL, my = (y & __M_MANT) | (__m_u32)0x00800000UL;
    unsigned char n = 0;
    *q = 0;
    if (x < y)
        return __m_f(x);
    for (;;) {
        n <<= 1;
        if (mx >= my) {
            mx -= my;
            n |= 1;
        }
        if (ex <= ey)
            break;
        mx <<= 1;
        ex--;
    }
    *q = n;
    if (mx == 0)
        return 0.0f;
    while (!(mx & (__m_u32)0x00800000UL)) {
        mx <<= 1;
        ex--;
    }
    if (ex <= 0)
        return 0.0f;
    return __m_f(((__m_u32)ex << 23) | (mx & __M_MANT));
}

static float fmod(float x, float y)
{
    __m_u32 u = __m_u(x), a = u & __M_ABS, b = __m_u(y) & __M_ABS;
    unsigned char q;
    if (a > __M_EXP || b > __M_EXP)
        return NAN;
    if (a == __M_EXP || !(b & __M_EXP))
        return __m_domain();
    if (!(a & __M_EXP))
        return __m_f(u & __M_SIGN);
    if (b == __M_EXP)
        return x;
    return __m_f(__m_u(__m_mod(a, b, &q)) | (u & __M_SIGN));
}

/* x - n * y with n the whole number nearest to x / y, ties to even; *quo gets the sign of x / y and the low 7 bits of |n| */
static float remquo(float x, float y, int *quo)
{
    __m_u32 u = __m_u(x), v = __m_u(y), a = u & __M_ABS, b = v & __M_ABS, s = u & __M_SIGN;
    unsigned char q = 0;
    float r, ay, half;
    *quo = 0;
    if (a > __M_EXP || b > __M_EXP)
        return NAN;
    if (a == __M_EXP || !(b & __M_EXP))
        return __m_domain();
    if (!(a & __M_EXP))
        return __m_f(s);
    if (b == __M_EXP)
        return x;
    ay = __m_f(b);
    if ((int)(a >> 23) < (int)(b >> 23) - 1) {
        r = __m_f(a);
    } else if (a < b) {
        r = __m_f(a);
    } else {
        r = __m_mod(a, b, &q);
    }
    /* r > y/2, or r == y/2 and the quotient is odd; y/2 is exact unless y is the smallest numbers, so compare 2r there */
    if (b >= (__m_u32)0x01000000UL) {
        half = ay * 0.5f;
        if (r > half || (r == half && (q & 1))) {
            r = r - ay;
            q++;
        }
    } else {
        half = r + r;
        if (half > ay || (half == ay && (q & 1))) {
            r = r - ay;
            q++;
        }
    }
    *quo = (int)(q & 0x7F);
    if ((u ^ v) & __M_SIGN)
        *quo = -*quo;
    return __m_f(__m_u(r) ^ s);
}

static float remainder(float x, float y)
{
    int q;
    return remquo(x, y, &q);
}

/* ---- sums and products with their rounding errors ----------------------------------------------------------------- */

/* The exact product of a and b as p + (the value returned in *e), when nothing overflows or underflows (Dekker). */
static float __m_twoprod(float a, float b, float *e)
{
    float p = a * b, ah, al, bh, bl;
    ah = __m_f(__m_u(a) & (__m_u32)0xFFFFF000UL);
    al = a - ah;
    bh = __m_f(__m_u(b) & (__m_u32)0xFFFFF000UL);
    bl = b - bh;
    *e = ((ah * bh - p) + ah * bl + al * bh) + al * bl;
    return p;
}

/* The exact sum as s + *e (Knuth) */
static float __m_twosum(float a, float b, float *e)
{
    float s = a + b, t = s - a;
    *e = (a - (s - t)) + (b - t);
    return s;
}

/* ---- roots -------------------------------------------------------------------------------------------------------- */

/* correctly rounded: the root of the mantissa, one bit at a time */
static float sqrt(float x)
{
    __m_u32 u = __m_u(x), m, root = 0, rem = 0;
    int e = (int)((u >> 23) & 0xFF);
    unsigned char i;
    if (e == 0)
        return __m_f(u & __M_SIGN);
    if ((u & __M_ABS) > __M_EXP)
        return x;
    if (u & __M_SIGN)
        return __m_domain();
    if (e == 255)
        return x;
    m = (u & __M_MANT) | (__m_u32)0x00800000UL;
    e -= 127;
    if (e & 1) {
        m <<= 1;
        e--;
    }
    /* the 25-bit root of m * 2^25: 24 bits of the result and the bit that rounds it */
    for (i = 0; i < 25; i++) {
        rem <<= 2;
        if (i < 12)
            rem |= (m >> (23 - 2 * i)) & 3;
        else if (i == 12)
            rem |= (m << 1) & 2;
        root <<= 1;
        if (rem > (root << 1)) {
            rem -= (root << 1) | 1;
            root |= 1;
        }
    }
    root = (root >> 1) + (root & 1);
    return __m_f(((__m_u32)(e / 2 + 126) << 23) + root);
}

static float cbrt(float x)
{
    __m_u32 u = __m_u(x), a = u & __M_ABS;
    float v, y, p, pe, q, qe, r;
    int e, k;
    unsigned char i;
    if (a >= __M_EXP || !(a & __M_EXP))
        return a < __M_EXP ? __m_f(u & __M_SIGN) : x;
    /* x = v * 8^k with v in [1, 8) */
    e = (int)(a >> 23) - 127;
    k = (e + 300) / 3 - 100;
    v = __m_f((a & __M_MANT) | ((__m_u32)(127 + e - 3 * k) << 23));
    /* a first value from the bits, within 6%, and Newton */
    y = __m_f(__m_u(v) / 3 + (__m_u32)0x2A514067UL);
    for (i = 0; i < 3; i++)
        y = y - (y - v / (y * y)) * 0.33333334f;
    /* the last step with the residual v - y^3 computed to twice the precision */
    p = __m_twoprod(y, y, &pe);
    q = __m_twoprod(p, y, &qe);
    r = (v - q) - (qe + pe * y);
    y = y + r / (3.0f * p);
    y = __m_scale(y, k);
    return __m_f(__m_u(y) | (u & __M_SIGN));
}

static float hypot(float x, float y)
{
    __m_u32 a = __m_u(x) & __M_ABS, b = __m_u(y) & __M_ABS, t;
    float p, pe, q, qe, s, se, r;
    int e, d;
    if (a == __M_EXP || b == __M_EXP)
        return INFINITY;
    if (a > __M_EXP || b > __M_EXP)
        return NAN;
    if (a < b) {
        t = a; a = b; b = t;
    }
    if (!(b & __M_EXP))
        return __m_f((a & __M_EXP) ? a : 0);
    e = (int)(a >> 23);
    d = e - (int)(b >> 23);
    if (d > 13)
        return __m_f(a);
    /* both scaled by 2^(127-e), so that the larger is in [1, 2) and no square overflows */
    p = __m_f((a & __M_MANT) | __M_ONE);
    q = __m_f((b & __M_MANT) | ((__m_u32)(127 - d) << 23));
    p = __m_twoprod(p, p, &pe);
    q = __m_twoprod(q, q, &qe);
    s = __m_twosum(p, q, &se);
    se = se + pe + qe;
    r = sqrt(s);
    p = __m_twoprod(r, r, &pe);
    r = r + (((s - p) - pe) + se) / (r + r);
    r = __m_scale(r, (long)e - 127);
    if (__m_isinf(r))
        __errno_value = 2;
    return r;
}

/* ---- fused multiply and add: the product exactly, added to z, rounded once ----------------------------------------- */

static float fma(float x, float y, float z)
{
    __m_u32 a = __m_u(x), b = __m_u(y), c = __m_u(z), sp, sc, hi, lo, mid, ph, pl, ch, cl, t, tl;
    int ea = (int)((a >> 23) & 0xFF), eb = (int)((b >> 23) & 0xFF), ec = (int)((c >> 23) & 0xFF), e, d;
    unsigned char r, st = 0;
    if (ea == 255 || eb == 255 || ec == 255 || ea == 0 || eb == 0) {
        /* a NaN, an infinity or a zero product: the two operations give the right answer */
        if (ea != 255 && eb != 255 && ec == 255)
            return z + z;
        return x * y + z;
    }
    sp = (a ^ b) & __M_SIGN;
    sc = c & __M_SIGN;
    /* the 48-bit product, from 12-bit pieces, as the two words (ph, pl) shifted up by 15 */
    a = (a & __M_MANT) | (__m_u32)0x00800000UL;
    b = (b & __M_MANT) | (__m_u32)0x00800000UL;
    mid = (a & 0xFFF) * (b >> 12) + (a >> 12) * (b & 0xFFF);
    lo = (a & 0xFFF) * (b & 0xFFF) + ((mid & 0xFFF) << 12);
    hi = (a >> 12) * (b >> 12) + (mid >> 12) + (lo >> 24);
    lo &= (__m_u32)0x00FFFFFFUL;
    ph = (hi << 7) | (lo >> 17);
    pl = lo << 15;
    /* both values are a 64-bit number with the leading one at bit 61 or 62, times 2^(e - 61 - 127) */
    e = ea + eb - 127;
    if (ec != 0) {
        ch = ((c & __M_MANT) | (__m_u32)0x00800000UL) << 6;
        cl = 0;
        if (ec > e) {
            t = ph; ph = ch; ch = t;
            t = pl; pl = cl; cl = t;
            d = e; e = ec; ec = d;
            t = sp; sp = sc; sc = t;
        }
        /* the smaller one down to the larger one's place, what falls off kept in its lowest bit */
        d = e - ec;
        if (d > 63) {
            ch = 0;
            cl = 1;
        } else if (d) {
            if (d >= 32) {
                t = cl;
                cl = ch;
                ch = 0;
                d -= 32;
                if (t)
                    st = 1;
            }
            if (d) {
                if (cl << (32 - d))
                    st = 1;
                cl = (cl >> d) | (ch << (32 - d));
                ch >>= d;
            }
            if (st)
                cl |= 1;
            st = 0;
        }
        if (sp == sc) {
            tl = pl + cl;
            ph = ph + ch + (tl < pl);
            pl = tl;
        } else if (ph > ch || (ph == ch && pl >= cl)) {
            ph = ph - ch - (pl < cl);
            pl = pl - cl;
        } else {
            ph = ch - ph - (cl < pl);
            pl = cl - pl;
            sp = sc;
        }
    }
    if (!(ph | pl))
        return 0.0f;
    e += 2;
    while (!(ph & __M_SIGN)) {
        ph = (ph << 1) | (pl >> 31);
        pl <<= 1;
        e--;
    }
    /* 24 bits, the rounding bit, and the rest */
    r = (unsigned char)((ph >> 7) & 1);
    st = (unsigned char)((ph & 0x7F) != 0 || pl != 0);
    a = ph >> 8;
    if (r && (st || (a & 1)))
        a++;
    if (a >= (__m_u32)0x01000000UL) {
        a >>= 1;
        e++;
    }
    if (e >= 255)
        return __m_range(sp);
    if (e <= 0)
        return __m_underflow(sp);
    return __m_f(sp | ((__m_u32)e << 23) | (a & __M_MANT));
}

/* ---- exponentials and logarithms ----------------------------------------------------------------------------------- */

#define __M_LN2_HI 0.693145751953125f
#define __M_LN2_LO 1.4286068203094172e-06f

/* e^(r + c) for |r| <= ln(2)/2, |c| tiny */
static float __m_expk(float r, float c)
{
    float z = r * r;
    float p = ((((0.00019891980628017336f * r + 0.0013934541493654251f) * r + 0.00833331048488617f) * r
                + 0.04166645556688309f) * r + 0.1666666716337204f) * r + 0.5f;
    return 1.0f + (r + (c + z * p));
}

/* e^(hi + lo), the result of exp, exp2, exp10 and pow: |hi| below 128 */
static float __m_expsum(float hi, float lo, __m_u32 sign)
{
    float k, r, s, se, y;
    long n;
    if (hi > 88.73f)
        return __m_range(sign);
    if (hi < -87.34f)
        return __m_underflow(sign);
    k = rint(hi * 1.4426950408889634f);
    n = (long)k;
    r = hi - k * __M_LN2_HI;             /* exact: k has at most 8 bits and LN2_HI 16 */
    s = __m_twosum(r, lo - k * __M_LN2_LO, &se);
    y = __m_scale(__m_expk(s, se), n);
    if (__m_isinf(y))
        return __m_range(sign);
    if (y == 0.0f)
        return __m_underflow(sign);
    return __m_f(__m_u(y) | sign);
}

static float exp(float x)
{
    if (__m_isnan(x))
        return x;
    if (__m_isinf(x))
        return __m_signbit(x) ? 0.0f : x;
    return __m_expsum(x, 0.0f, 0);
}

static float exp2(float x)
{
    float k, r, hi, lo, y;
    if (__m_isnan(x))
        return x;
    if (__m_isinf(x))
        return __m_signbit(x) ? 0.0f : x;
    if (x >= 128.0f)
        return __m_range(0);
    if (x < -126.0f)
        return __m_underflow(0);
    k = rint(x);
    r = x - k;                           /* exact */
    hi = __m_twoprod(r, 0.693147182464599609375f, &lo);
    lo = lo + r * -1.904654323148236e-09f;
    y = __m_scale(__m_expk(hi, lo), (long)k);
    if (__m_isinf(y))
        return __m_range(0);
    return y;
}

static float expm1(float x)
{
    float z, p;
    if (__m_isnan(x))
        return x;
    if (__m_isinf(x))
        return __m_signbit(x) ? -1.0f : x;
    if (x > 88.73f)
        return __m_range(0);
    if (fabs(x) < 2.9802322e-8f)         /* 2^-25: x itself, the sign of a zero kept */
        return x;
    if (fabs(x) < 0.35f) {
        z = x * x;
        p = (((0.0001988596486626193f * x + 0.0013929125852882862f) * x + 0.008333318866789341f) * x
             + 0.04166653752326965f) * x + 0.1666666716337204f;
        return x + (0.5f * z + z * x * p);
    }
    if (x < -18.0f)
        return -1.0f;
    return exp(x) - 1.0f;
}

/* For a positive normal x = 2^k * (1 + f) with 1 + f in [sqrt(1/2), sqrt(2)): k, and f in *f */
static int __m_logsplit(float x, float *f)
{
    __m_u32 u = __m_u(x) + (__m_u32)(0x3F800000UL - 0x3F3504F3UL);
    int k = (int)(u >> 23) - 127;
    u = (u & __M_MANT) + (__m_u32)0x3F3504F3UL;
    *f = __m_f(u) - 1.0f;
    return k;
}

/* ln(1 + f) for the f above, as hi + lo */
static void __m_logk(float f, float *hi, float *lo)
{
    float s = f / (2.0f + f), z = s * s;
    float r = z * ((0.2960079610347748f * z + 0.3998831808567047f) * z + 0.6666668653488159f);
    float h = 0.5f * f * f;
    float t = __m_f(__m_u(f - h) & (__m_u32)0xFFFFF000UL);
    *hi = t;
    *lo = ((f - t) - h) + s * (h + r);
}

/* the errors of the logarithms: true when x is not a positive finite number, with the answer in *y */
static unsigned char __m_logbad(float x, float *y)
{
    __m_u32 u = __m_u(x);
    if ((u & __M_ABS) > __M_EXP)
        *y = x;
    else if (!(u & __M_EXP))
        *y = __m_range(__M_SIGN);
    else if (u & __M_SIGN)
        *y = __m_domain();
    else if (u == __M_EXP)
        *y = x;
    else
        return 0;
    return 1;
}

static float log(float x)
{
    float f, hi, lo, k, y;
    if (__m_logbad(x, &y))
        return y;
    k = (float)__m_logsplit(x, &f);
    __m_logk(f, &hi, &lo);
    return k * __M_LN2_HI + (hi + (lo + k * __M_LN2_LO));
}

/* log to a base: ln(m) * (bh + bl), plus k * (kh + kl) = k * log_base(2) */
static float __m_logbase(float x, float bh, float bl, float kh, float kl)
{
    float f, hi, lo, k, y, a, b, s, se;
    if (__m_logbad(x, &y))
        return y;
    k = (float)__m_logsplit(x, &f);
    __m_logk(f, &hi, &lo);
    a = hi * bh;                         /* exact: hi and bh have 12 bits each */
    b = (lo * bh + hi * bl) + lo * bl + k * kl;
    s = __m_twosum(k * kh, a, &se);
    return s + (se + b);
}

static float log2(float x) { return __m_logbase(x, 1.44287109375f, -1.7605285393e-04f, 1.0f, 0.0f); }

static float log10(float x)
{
    return __m_logbase(x, 0.434326171875f, -3.1689971701e-05f, 0.3010253906f, 4.605038981e-06f);
}

static float log1p(float x)
{
    float s, c, f, hi, lo, k;
    if (__m_isnan(x))
        return x;
    if (x == -1.0f)
        return __m_range(__M_SIGN);
    if (x < -1.0f)
        return __m_domain();
    if (__m_isinf(x) || (__m_u(x) & __M_ABS) < (__m_u32)0x33800000UL)
        return x;
    /* 1 + x = s + c exactly, and ln(1 + x) = ln(s) + c/s to the precision needed */
    s = __m_twosum(1.0f, x, &c);
    k = (float)__m_logsplit(s, &f);
    __m_logk(f, &hi, &lo);
    return k * __M_LN2_HI + (hi + (lo + (k * __M_LN2_LO + c / s)));
}

/* log2 of a positive normal x as hi + lo, to about 35 bits, for pow */
static float __m_log2wide(float x, float *lo)
{
    float f, s, sl, d, dl, p, pe, z, c, ce, h, he, t, tl, k;
    k = (float)__m_logsplit(x, &f);
    /* s = f / (2 + f) as s + sl */
    d = __m_twosum(2.0f, f, &dl);
    s = f / d;
    p = __m_twoprod(s, d, &pe);
    sl = (((f - p) - pe) - s * dl) / d;
    /* ln(1+f) = 2 s + (2/3) s^3 + s^3 z P(z) */
    z = __m_twoprod(s, s, &pe);
    pe = pe + 2.0f * s * sl;
    c = __m_twoprod(z, s, &ce);
    ce = ce + pe * s + z * sl;
    t = __m_twoprod(c, 0.666666686534881591796875f, &tl);
    tl = tl + c * -1.9868215517e-08f + ce * 0.6666666865f;
    tl = tl + c * z * (((0.19139915704727173f * z + 0.22204039990901947f) * z + 0.28571537137031555f) * z + 0.4000000059604645f);
    h = __m_twosum(2.0f * s, t, &he);
    he = he + tl + 2.0f * sl;
    h = __m_twosum(h, he, &he);
    /* times 1/ln 2, plus k */
    t = __m_twoprod(h, 1.44269502162933349609375f, &tl);
    tl = tl + h * 1.9259630335e-08f + he * 1.4426950216f;
    t = __m_twosum(k, t, &he);
    he = he + tl;
    return __m_twosum(t, he, lo);
}

/* 0: y is not a whole number; 1: an odd one; 2: an even one */
static unsigned char __m_whole(float y)
{
    __m_u32 a = __m_u(y) & __M_ABS;
    int e = (int)(a >> 23);
    if (e >= 151)
        return 2;
    if (e < 127)
        return a ? 0 : 2;
    if (e < 150 && (a & __M_FRACTION(e)))
        return 0;
    return (a >> (150 - e)) & 1 || e == 127 ? 1 : 2;
}

static float pow(float x, float y)
{
    __m_u32 u = __m_u(x), v = __m_u(y), a = u & __M_ABS, b = v & __M_ABS, sign = 0;
    float hi, lo, t, te, th, tl;
    unsigned char w;
    if (!(b & __M_EXP) || u == __M_ONE)
        return 1.0f;
    if (a > __M_EXP || b > __M_EXP)
        return NAN;
    if (b == __M_EXP) {
        if (a == __M_ONE)
            return 1.0f;
        if (!(a & __M_EXP) && (v & __M_SIGN))
            return __m_range(0);
        return ((a > __M_ONE) == !(v & __M_SIGN)) ? INFINITY : 0.0f;
    }
    w = __m_whole(y);
    if (w == 1)
        sign = u & __M_SIGN;
    if (!(a & __M_EXP))
        return (v & __M_SIGN) ? __m_range(sign) : __m_f(sign);
    if (a == __M_EXP)
        return __m_f(sign | ((v & __M_SIGN) ? 0 : __M_EXP));
    if ((u & __M_SIGN) && !w)
        return __m_domain();
    hi = __m_log2wide(__m_f(a), &lo);
    t = y * hi;
    if (!(t < 129.0f))
        return __m_range(sign);
    if (!(t > -151.0f))
        return __m_underflow(sign);
    t = __m_twoprod(y, hi, &te);
    te = te + y * lo;
    /* 2^(t + te) = e^((t + te) ln 2) */
    th = __m_twoprod(t, 0.693147182464599609375f, &tl);
    tl = tl + t * -1.904654323148236e-09f + te * 0.69314718f;
    return __m_expsum(th, tl, sign);
}

/* ---- trigonometry -------------------------------------------------------------------------------------------------- */

/* the bits of 2/pi after the binary point */
static const __m_u32 __m_2opi[9] = {
    0xA2F9836EUL, 0x4E441529UL, 0xFC2757D1UL, 0xF534DDC0UL, 0xDB629599UL, 0x3C439041UL,
    0xFE5163ABUL, 0xDEBBC561UL, 0xB7246E3AUL
};

/* |x| = q * pi/2 + r + *rl with |r| <= pi/4, for finite |x|; returns r and sets q mod 4 (Payne and Hanek) */
static float __m_reduce(float x, float *rl, unsigned char *q)
{
    __m_u32 a = __m_u(x) & __M_ABS, m, w, c, acc, p[4], fh, fl;
    unsigned int limb[6];
    unsigned int col[8];
    int e = (int)(a >> 23) - 127, i0, f, s, n;
    unsigned char i, neg = 0, sh;
    float h, l, t, te;
    *rl = 0.0f;
    *q = 0;
    if (a <= (__m_u32)0x3F490FDAUL)       /* pi/4 */
        return __m_f(a);
    m = (a & __M_MANT) | (__m_u32)0x00800000UL;
    /* 96 bits of 2/pi from bit i0 on: those before it only add whole multiples of 4 to x * 2/pi */
    i0 = e - 24 < 1 ? 1 : e - 24;
    n = (i0 - 1) >> 5;
    sh = (unsigned char)((i0 - 1) & 31);
    for (i = 0; i < 3; i++) {
        w = __m_2opi[n + i] << sh;
        if (sh)
            w |= __m_2opi[n + i + 1] >> (32 - sh);
        limb[5 - 2 * i] = (unsigned int)(w >> 16);
        limb[4 - 2 * i] = (unsigned int)(w & 0xFFFF);
    }
    /* m times the 96 bits, in columns of 16 bits */
    for (i = 0; i < 8; i++)
        col[i] = 0;
    acc = 0;
    c = 0;
    for (i = 0; i < 8; i++) {
        if (i < 6) {
            w = (__m_u32)limb[i] * (m & 0xFFFF);
            acc += w & 0xFFFF;
            c += w >> 16;
        }
        if (i >= 1 && i < 7) {
            w = (__m_u32)limb[i - 1] * (m >> 16);
            acc += w & 0xFFFF;
            c += w >> 16;
        }
        col[i] = (unsigned int)(acc & 0xFFFF);
        acc = (acc >> 16) + c;
        c = 0;
    }
    for (i = 0; i < 4; i++)
        p[i] = (__m_u32)col[2 * i] | ((__m_u32)col[2 * i + 1] << 16);
    /* the binary point is f bits up: two bits of q above it, 64 bits of the fraction below it */
    f = i0 - e + 118;
    s = f - 64;
    n = s >> 5;
    sh = (unsigned char)(s & 31);
    fl = p[n];
    fh = p[n + 1];
    w = n + 2 < 4 ? p[n + 2] : 0;
    if (sh) {
        fl = (fl >> sh) | (fh << (32 - sh));
        fh = (fh >> sh) | (w << (32 - sh));
        w >>= sh;
        if (sh == 31)                    /* the second bit of q is in the next word */
            w |= p[n + 3] << 1;
    }
    *q = (unsigned char)(w & 3);
    if (fh & __M_SIGN) {
        (*q)++;
        fl = ~fl + 1;
        fh = ~fh + (fl == 0);
        neg = 1;
    }
    *q &= 3;
    /* the fraction as a float and the part below it */
    s = 0;
    while (!(fh & __M_SIGN) && s < 64) {
        fh = (fh << 1) | (fl >> 31);
        fl <<= 1;
        s++;
    }
    h = __m_f((__m_u32)(126 - s) << 23 | ((fh >> 8) & __M_MANT));
    l = __m_scale((float)(((fh & 0xFF) << 16) | (fl >> 16)), (long)(-48 - s));
    /* times pi/2 */
    t = __m_twoprod(h, 1.57079637050628662109375f, &te);
    te = te + h * -4.37113900018624283e-8f + l * 1.5707963705f;
    h = __m_twosum(t, te, &l);
    if (neg) {
        h = -h;
        l = -l;
    }
    *rl = l;
    return h;
}

static float __m_sink(float r, float rl)
{
    float z = r * r;
    float p = ((2.7246869649388827e-06f * z - 0.00019840063760057092f) * z + 0.008333331905305386f) * z
              - 0.1666666716337204f;
    return r + (r * z * p + rl * (1.0f - 0.5f * z));
}

static float __m_cosk(float r, float rl)
{
    float z = r * r, h = 0.5f * z, w = 1.0f - h;
    float p = (2.454541936458554e-05f * z - 0.0013888290850445628f) * z + 0.0416666641831398f;
    return w + (((1.0f - w) - h) + (z * z * p - r * rl));
}

/* sin(|x| + q0 * pi/2) */
static float __m_sinq(float x, unsigned char q0)
{
    float r, rl, y;
    unsigned char q;
    r = __m_reduce(x, &rl, &q);
    q = (unsigned char)((q + q0) & 3);
    y = (q & 1) ? __m_cosk(r, rl) : __m_sink(r, rl);
    return (q & 2) ? -y : y;
}

static float sin(float x)
{
    float y;
    if (!__m_isfinite(x))
        return __m_isnan(x) ? x : __m_domain();
    if ((__m_u(x) & __M_ABS) < (__m_u32)0x39800000UL)
        return x;
    y = __m_sinq(x, 0);
    return __m_signbit(x) ? -y : y;
}

static float cos(float x)
{
    if (!__m_isfinite(x))
        return __m_isnan(x) ? x : __m_domain();
    return __m_sinq(x, 1);
}

static float tan(float x)
{
    float r, rl, s, c, y;
    unsigned char q;
    if (!__m_isfinite(x))
        return __m_isnan(x) ? x : __m_domain();
    if ((__m_u(x) & __M_ABS) < (__m_u32)0x39800000UL)
        return x;
    r = __m_reduce(x, &rl, &q);
    s = __m_sink(r, rl);
    c = __m_cosk(r, rl);
    y = (q & 1) ? -c / s : s / c;
    return __m_signbit(x) ? -y : y;
}

/* pi/2, pi/4 and pi in two parts */
#define __M_PIO2_HI 1.57079637050628662109375f
#define __M_PIO2_LO (-4.37113900018624283e-8f)

static float __m_atanp(float x)
{
    float z = x * x;
    return x * z * ((((-0.06410031020641327f * z + 0.10730962455272675f) * z - 0.14262762665748596f) * z
                     + 0.19999505579471588f) * z - 0.3333333134651184f);
}

/* atan of t >= 0 */
static float __m_atank(float t)
{
    float u;
    if (t > 2.4142135623730951f) {
        u = -1.0f / t;
        return __M_PIO2_HI + (u + (__m_atanp(u) + __M_PIO2_LO));
    }
    if (t > 0.41421356237309503f) {
        u = (t - 1.0f) / (t + 1.0f);
        return 0.785398185253143310546875f + (u + (__m_atanp(u) - 2.18556950009312141e-8f));
    }
    return t + __m_atanp(t);
}

static float atan(float x)
{
    if (__m_isnan(x))
        return x;
    return copysign(__m_atank(fabs(x)), x);
}

static float atan2(float y, float x)
{
    float ax = fabs(x), ay = fabs(y), a;
    if (__m_isnan(x) || __m_isnan(y))
        return NAN;
    if (__m_isinf(ay))
        a = __m_isinf(ax) ? 0.785398185253143310546875f : __M_PIO2_HI;
    else if (ax == 0.0f)
        a = ay == 0.0f ? 0.0f : __M_PIO2_HI;
    else if (__m_isinf(ax))
        a = 0.0f;
    else
        a = __m_atank(ay / ax);
    if (__m_signbit(x)) {
        if (a == __M_PIO2_HI)
            return copysign(a, y);
        a = 3.1415927410125732421875f - (a + 8.74227800037248566e-8f);
    }
    return copysign(a, y);
}

static float __m_asinp(float z)
{
    return z * (((((0.03370072692632675f * z + 0.017143717035651207f) * z + 0.031101727858185768f) * z
                  + 0.044599320739507675f) * z + 0.07500094920396805f) * z + 0.1666666567325592f);
}

/* asin(sqrt((1 - a) / 2)) for a in [1/2, 1], as s + *c */
static float __m_asinhalf(float a, float *c)
{
    float z = (1.0f - a) * 0.5f, s = sqrt(z), p, pe;
    p = __m_twoprod(s, s, &pe);
    *c = s == 0.0f ? 0.0f : ((z - p) - pe) / (s + s);
    return s;
}

static float asin(float x)
{
    float a = fabs(x), s, c, y;
    if (__m_isnan(x))
        return x;
    if (a > 1.0f)
        return __m_domain();
    if (a <= 0.5f)
        return x + x * __m_asinp(x * x);
    s = __m_asinhalf(a, &c);
    y = __M_PIO2_HI - (2.0f * s + (2.0f * (s * __m_asinp((1.0f - a) * 0.5f) + c) - __M_PIO2_LO));
    return copysign(y, x);
}

static float acos(float x)
{
    float a = fabs(x), s, c, w;
    if (__m_isnan(x))
        return x;
    if (a > 1.0f)
        return __m_domain();
    if (a <= 0.5f)
        return __M_PIO2_HI - (x - (__M_PIO2_LO - x * __m_asinp(x * x)));
    s = __m_asinhalf(a, &c);
    w = s * __m_asinp((1.0f - a) * 0.5f) + c;
    if (x > 0.0f)
        return 2.0f * (s + w);
    return 3.1415927410125732421875f - 2.0f * (s + (w + 4.37113900018624283e-8f));
}

/* ---- hyperbolic functions ------------------------------------------------------------------------------------------ */

static float sinh(float x)
{
    float a = fabs(x), t, y;
    if (!__m_isfinite(x))
        return x;
    if (a < 0.000244140625f)
        return x;
    if (a < 17.0f) {
        t = expm1(a);
        y = a < 1.0f ? 0.5f * (2.0f * t - t * t / (t + 1.0f)) : 0.5f * (t + t / (t + 1.0f));
    } else if (a < 88.0f) {
        y = 0.5f * exp(a);
    } else if (a < 89.5f) {
        y = __m_expsum(a - 0.693145751953125f, -__M_LN2_LO, 0);
    } else {
        y = __m_range(0);
    }
    return copysign(y, x);
}

static float cosh(float x)
{
    float a = fabs(x), t;
    if (!__m_isfinite(x))
        return a;
    if (a < 0.34f) {
        t = expm1(a);
        return 1.0f + (t * t) / (2.0f * (1.0f + t));
    }
    if (a < 17.0f) {
        t = exp(a);
        return 0.5f * t + 0.5f / t;
    }
    if (a < 88.0f)
        return 0.5f * exp(a);
    if (a < 89.5f)
        return __m_expsum(a - 0.693145751953125f, -__M_LN2_LO, 0);
    return __m_range(0);
}

static float tanh(float x)
{
    float a = fabs(x), t, y;
    if (__m_isnan(x))
        return x;
    if (a < 0.000244140625f)
        return x;
    if (a > 10.0f) {
        y = 1.0f;
    } else if (a > 0.5493f) {
        t = expm1(2.0f * a);
        y = 1.0f - 2.0f / (t + 2.0f);
    } else {
        t = expm1(-2.0f * a);
        y = -t / (t + 2.0f);
    }
    return copysign(y, x);
}

static float asinh(float x)
{
    float a = fabs(x), y;
    if (!__m_isfinite(x) || a < 0.000244140625f)
        return x;
    if (a > 4096.0f)
        y = log(a) + 0.693147182464599609375f;
    else
        y = log1p(a + a * a / (1.0f + sqrt(1.0f + a * a)));
    return copysign(y, x);
}

static float acosh(float x)
{
    float t;
    if (__m_isnan(x))
        return x;
    if (x < 1.0f)
        return __m_domain();
    if (x > 4096.0f)
        return __m_isinf(x) ? x : log(x) + 0.693147182464599609375f;
    t = x - 1.0f;
    return log1p(t + sqrt(t * t + 2.0f * t));
}

static float atanh(float x)
{
    float a = fabs(x), y;
    if (__m_isnan(x))
        return x;
    if (a > 1.0f)
        return __m_domain();
    if (a == 1.0f)
        return __m_range(__m_u(x) & __M_SIGN);
    if (a < 0.000244140625f)
        return x;
    if (a < 0.5f)
        y = 0.5f * log1p(2.0f * a + 2.0f * a * a / (1.0f - a));
    else
        y = 0.5f * log1p(2.0f * (a / (1.0f - a)));
    return copysign(y, x);
}

/* ---- the error and gamma functions --------------------------------------------------------------------------------- */

/* erf(x) - x for |x| < 0.84375, as x times a polynomial */
static float __m_erfp(float x)
{
    float z = x * x;
    return x * (((((-0.0006353060598485172f * z + 0.0050574433989822865f) * z - 0.02680625207722187f) * z
                  + 0.11282805353403091f) * z - 0.3761257827281952f) * z + 0.12837916612625122f);
}

/* erfc(a) for 0.84 <= a < 10.1: e^(-a^2) / a times a polynomial in 1/a */
static float __m_erfck(float a)
{
    float u = 1.0f / a, p, h, l;
    if (u > 0.5f)
        p = (((((((0.004248480312526226f * u - 0.025520671159029007f) * u + 0.049965329468250275f) * u
                 + 0.01384068839251995f) * u - 0.24126112461090088f) * u + 0.4908084571361542f) * u
              - 0.4602370262145996f) * u + 0.03438303992152214f) * u + 0.5613564252853394f;
    else if (u > 0.25f)
        p = (((((0.1996632069349289f * u - 0.49394363164901733f) * u + 0.38867178559303284f) * u
               + 0.07833991944789886f) * u - 0.30686235427856445f) * u + 0.0034817177802324295f) * u
            + 0.5639976263046265f;
    else
        p = ((((-0.4416143596172333f * u + 0.4971342980861664f) * u - 0.003620538394898176f) * u
              - 0.28256309032440186f) * u + 6.69621440465562e-05f) * u + 0.5641871690750122f;
    h = __m_twoprod(a, a, &l);
    return __m_expsum(-h, -l, 0) * (p * u);
}

static float erf(float x)
{
    float a = fabs(x), y;
    if (__m_isnan(x))
        return x;
    if (a < 0.000244140625f)
        return x * 1.1283791670955126f;
    if (a < 0.84375f)
        return x + __m_erfp(x);
    y = a < 4.0f ? 1.0f - __m_erfck(a) : 1.0f;
    return copysign(y, x);
}

static float erfc(float x)
{
    float a = fabs(x), y;
    if (__m_isnan(x))
        return x;
    if (a < 0.84375f) {
        if (x < 0.25f)
            return 1.0f - (x + __m_erfp(x));
        return 0.5f - ((x - 0.5f) + __m_erfp(x));
    }
    if (x < 0.0f)
        return a < 4.0f ? 2.0f - __m_erfck(a) : 2.0f;
    if (a >= 10.1f)
        return __m_isinf(x) ? 0.0f : __m_underflow(0);
    y = __m_erfck(a);
    if (y == 0.0f)
        __errno_value = 2;
    return y;
}

/* lgamma(1 + t) / (t * (t - 1)) for t in [0, 1] */
static float __m_lg1(float t)
{
    return ((((((((-0.0015029310015961528f * t + 0.009234934113919735f) * t - 0.026544224470853806f) * t
                 + 0.049355898052453995f) * t - 0.07095281779766083f) * t + 0.0907529667019844f) * t
              - 0.1149449273943901f) * t + 0.15542085468769073f) * t - 0.24525108933448792f) * t
           + 0.5772156715393066f;
}

/* Gamma(x), 0 < x < 36 or a negative non-integer above -42, as the product of Gamma(1 + t) and the steps to x, kept to
   twice the precision */
static float tgamma(float x)
{
    float t, g, p, pl, e, v;
    __m_u32 u = __m_u(x), a = u & __M_ABS;
    int scaled = 0;
    if (a > __M_EXP || u == __M_EXP)
        return x;
    if (u == (__M_SIGN | __M_EXP))
        return __m_domain();
    if (!(a & __M_EXP))
        return __m_range(u & __M_SIGN);
    if (a < (__m_u32)0x33000000UL) {     /* |x| < 2^-25 */
        v = 1.0f / x;
        return __m_isinf(v) ? __m_range(u & __M_SIGN) : v;
    }
    if ((u & __M_SIGN) && __m_whole(x))
        return __m_domain();
    if (x > 35.040096f)
        return __m_range(0);
    if (x < -42.0f) {
        /* below the smallest normal number; the sign alternates from one interval to the next */
        t = floor(x);
        return __m_underflow(__m_whole(t) == 1 ? __M_SIGN : 0);
    }
    t = x - floor(x);                    /* in [0, 1), exact for |x| >= 1/2 */
    p = 1.0f;
    pl = 0.0f;
    if (x >= 1.0f) {
        /* Gamma(x) = (x - 1)(x - 2)...(1 + t) Gamma(1 + t) */
        for (v = x - 1.0f; v >= 1.0f; v = v - 1.0f) {
            p = __m_twoprod(p, v, &e);
            pl = pl * v + e;
            if (p > 1.8446744e19f) {     /* the product overflows before Gamma(x) does */
                p = __m_scale(p, -64);
                pl = __m_scale(pl, -64);
                scaled += 64;
            }
        }
    } else {
        /* Gamma(x) = Gamma(1 + t) / (x (x + 1)...t) */
        for (v = x; v < 1.0f; v = v + 1.0f) {
            p = __m_twoprod(p, v, &e);
            pl = pl * v + e;
            if (fabs(p) > 1.8446744e19f) {   /* 2^64: kept in range, and the result scaled to match */
                p = __m_scale(p, -64);
                pl = __m_scale(pl, -64);
                scaled -= 64;
            }
        }
        if (x < 0.0f)
            t = v - 1.0f;
        else
            t = x;
    }
    g = __m_expsum(t * (t - 1.0f) * __m_lg1(t), 0.0f, 0);
    if (x >= 1.0f) {
        v = g * p + g * pl;
        if (scaled)
            v = __m_scale(v, scaled);
        return __m_isinf(v) ? __m_range(0) : v;
    }
    v = g / (p + pl);
    if (scaled)
        v = __m_scale(v, scaled);
    if (__m_isinf(v))
        return __m_range(__m_u(p) & __M_SIGN);
    if ((__m_u(v) & __M_EXP) == 0)
        __errno_value = 2;
    return v;
}

/* sin(pi x) for a non-integer x */
static float __m_sinpi(float x)
{
    float k = rint(x), t = x - k, h, l, y;
    h = __m_twoprod(t, 3.1415927410125732421875f, &l);
    y = __m_sinq(h, 0);
    if (h < 0.0f)
        y = -y;
    y = y + __m_cosk(h, 0.0f) * (l - t * 8.74227800037248566e-8f);
    return __m_whole(k) == 1 ? -y : y;
}

/* lgamma(x) for finite x >= 2^-25 */
static float __m_lgpos(float x)
{
    float r, p, hi, lo, h, l, t, u, f, k, s, se;
    if (x < 0.5f)
        return x * (x - 1.0f) * __m_lg1(x) - log(x);
    if (x < 1.5f) {
        t = x - 1.0f;
        if (t == 0.0f)
            return 0.0f;                 /* +0, which the product would not give */
        if (t > 0.0f)
            return t * (t - 1.0f) * __m_lg1(t);
        return x * t * __m_lg1(x) - log1p(t);
    }
    if (x < 2.5f) {
        t = x - 2.0f;                    /* lgamma(2 + t) = lgamma(1 + t) + ln(1 + t) */
        if (t >= 0.0f)
            return t * (t - 1.0f) * __m_lg1(t) + log1p(t);
        t = x - 1.0f;
        return t * (t - 1.0f) * __m_lg1(t);
    }
    if (x < 8.0f) {
        p = 1.0f;
        for (r = x; r >= 2.0f; r = r - 1.0f)
            p = p * (r - 1.0f);
        t = r - 1.0f;                    /* r in [1, 2) */
        return t * (t - 1.0f) * __m_lg1(t) + log(p);
    }
    if (x > 4.0850e36f)
        return __m_range(0);
    /* Stirling: (x - 1/2)(ln x - 1) + (ln(2 pi) - 1)/2 + 1/(12 x) - 1/(360 x^3) */
    k = (float)__m_logsplit(x, &f);
    __m_logk(f, &hi, &lo);
    s = __m_twosum(k * __M_LN2_HI, hi, &se);
    se = se + lo + k * __M_LN2_LO;
    s = __m_twosum(s, -1.0f, &l);
    se = se + l;
    s = __m_twosum(s, se, &se);
    u = x - 0.5f;
    h = __m_twoprod(u, s, &l);
    l = l + u * se;
    t = 1.0f / x;
    return h + (l + (0.41893854737281799f + t * (0.083333335816860199f - t * t * 0.0027777778450399637f)));
}

static float lgamma(float x)
{
    float a = fabs(x);
    if (__m_isnan(x))
        return x;
    if (__m_isinf(x))
        return a;
    if (a < 2.9802322e-8f)               /* 2^-25 */
        return a == 0.0f ? __m_range(0) : -log(a);
    if (x > 0.0f)
        return __m_lgpos(x);
    if (__m_whole(x))
        return __m_range(0);
    /* reflection: lgamma(x) = ln(pi / |x sin(pi x)|) - lgamma(-x) */
    return log(3.1415927410125732421875f / fabs(x * __m_sinpi(x))) - __m_lgpos(a);
}

/* ---- the names for `float` and `long double` ------------------------------------------------------------------------ */

#define acosf acos
#define acosl acos
#define asinf asin
#define asinl asin
#define atanf atan
#define atanl atan
#define atan2f atan2
#define atan2l atan2
#define cosf cos
#define cosl cos
#define sinf sin
#define sinl sin
#define tanf tan
#define tanl tan
#define acoshf acosh
#define acoshl acosh
#define asinhf asinh
#define asinhl asinh
#define atanhf atanh
#define atanhl atanh
#define coshf cosh
#define coshl cosh
#define sinhf sinh
#define sinhl sinh
#define tanhf tanh
#define tanhl tanh
#define expf exp
#define expl exp
#define exp2f exp2
#define exp2l exp2
#define expm1f expm1
#define expm1l expm1
#define frexpf frexp
#define frexpl frexp
#define ilogbf ilogb
#define ilogbl ilogb
#define ldexpf ldexp
#define ldexpl ldexp
#define logf log
#define logl log
#define log10f log10
#define log10l log10
#define log1pf log1p
#define log1pl log1p
#define log2f log2
#define log2l log2
#define logbf logb
#define logbl logb
#define modff modf
#define modfl modf
#define scalbnf scalbn
#define scalbnl scalbn
#define scalblnf scalbln
#define scalblnl scalbln
#define cbrtf cbrt
#define cbrtl cbrt
#define fabsf fabs
#define fabsl fabs
#define hypotf hypot
#define hypotl hypot
#define powf pow
#define powl pow
#define sqrtf sqrt
#define sqrtl sqrt
#define erff erf
#define erfl erf
#define erfcf erfc
#define erfcl erfc
#define lgammaf lgamma
#define lgammal lgamma
#define tgammaf tgamma
#define tgammal tgamma
#define ceilf ceil
#define ceill ceil
#define floorf floor
#define floorl floor
#define nearbyintf nearbyint
#define nearbyintl nearbyint
#define rintf rint
#define rintl rint
#define lrintf lrint
#define lrintl lrint
#define llrintf llrint
#define llrintl llrint
#define roundf round
#define roundl round
#define lroundf lround
#define lroundl lround
#define llroundf llround
#define llroundl llround
#define truncf trunc
#define truncl trunc
#define fmodf fmod
#define fmodl fmod
#define remainderf remainder
#define remainderl remainder
#define remquof remquo
#define remquol remquo
#define copysignf copysign
#define copysignl copysign
#define nanf nan
#define nanl nan
#define nextafterf nextafter
#define nextafterl nextafter
#define nexttoward nextafter
#define nexttowardf nextafter
#define nexttowardl nextafter
#define fdimf fdim
#define fdiml fdim
#define fmaxf fmax
#define fmaxl fmax
#define fminf fmin
#define fminl fmin
#define fmaf fma
#define fmal fma

#endif
