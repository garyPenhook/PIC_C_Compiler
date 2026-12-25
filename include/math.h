/* <math.h> (C99 7.12). `float`, `double` and `long double` are all IEEE 754 single precision (DIALECT.md), so each
   function is written once, under its `double` name. The `f` and `l` names have their own types, and a call of one is a
   call of that function: their macros add nothing to the code. The function of such a name is there for `&sinf`.

   There are no subnormal numbers: one given as an argument is read as zero, and a result too small for a normal number is
   zero. A domain error sets `errno` to EDOM and returns a NaN; a pole or an overflow sets ERANGE and returns an infinity;
   a result that underflows sets ERANGE and returns zero. There are no floating-point exception flags. */
#ifndef _CPIC_MATH_H
#define _CPIC_MATH_H
#if __STDC_VERSION__ >= 202311L
#define __STDC_VERSION_MATH_H__ 202311L
#endif

#ifndef _CPIC_ERRNO_OBJECT
#define _CPIC_ERRNO_OBJECT
static int __errno_value;
#endif

typedef float float_t;
typedef double double_t;

/* the 32 bits of a `float`, which the functions work on */
typedef unsigned long __m_u32;
typedef union { float f; __m_u32 u; unsigned char b[4]; /* the low byte first */ } __m_bits;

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

static double fabs(double x) { return __m_f(__m_u(x) & __M_ABS); }

static double copysign(double x, double y) { return __m_f((__m_u(x) & __M_ABS) | (__m_u(y) & __M_SIGN)); }

static double nan(const char *tag)
{
    (void)tag;
    return NAN;
}

/* the next number after x towards y; the numbers next to zero are the smallest normal ones */
static double nextafter(double x, double y)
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

static double fmax(double x, double y)
{
    if (__m_isnan(x))
        return y;
    if (__m_isnan(y))
        return x;
    if (x == y)
        return __m_signbit(x) ? y : x;
    return x > y ? x : y;
}

static double fmin(double x, double y)
{
    if (__m_isnan(x))
        return y;
    if (__m_isnan(y))
        return x;
    if (x == y)
        return __m_signbit(x) ? x : y;
    return x < y ? x : y;
}

static double fdim(double x, double y)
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

static double trunc(double x)
{
    __m_u32 u = __m_u(x);
    int e = (int)((u >> 23) & 0xFF);
    if (e >= 150)
        return x;
    if (e < 127)
        return __m_f(u & __M_SIGN);
    return __m_f(u & ~__M_FRACTION(e));
}

static double floor(double x)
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

static double ceil(double x)
{
    return -floor(-x);
}

/* to the nearest, halves away from zero */
static double round(double x)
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
static double rint(double x)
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

static double nearbyint(double x) { return rint(x); }

/* the whole number `x` as a `long`, with a domain error when it does not fit */
static long __m_tolong(float x)
{
    if (!(x >= -2147483648.0f && x < 2147483648.0f)) {
        __errno_value = 1;
        return __m_signbit(x) ? -2147483647L - 1 : 2147483647L;
    }
    return (long)x;
}

static long lrint(double x) { return __m_tolong(rint(x)); }
static long lround(double x) { return __m_tolong(round(x)); }

static long long __m_tollong(float x)
{
    if (!(x >= -9223372036854775808.0f && x < 9223372036854775808.0f)) {
        __errno_value = 1;
        return __m_signbit(x) ? -9223372036854775807LL - 1 : 9223372036854775807LL;
    }
    return (long long)x;
}

static long long llrint(double x) { return __m_tollong(rint(x)); }
static long long llround(double x) { return __m_tollong(round(x)); }

/* ---- taking a number apart and putting it together ---------------------------------------------------------------- */

static double frexp(double x, int *exp)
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

static double scalbln(double x, long n)
{
    float r = __m_scale(x, n);
    if (__m_isfinite(x) && x != 0.0f) {
        if (__m_isinf(r) || r == 0.0f)
            __errno_value = 2;
    }
    return r;
}

static double scalbn(double x, int n) { return scalbln(x, n); }
static double ldexp(double x, int n) { return scalbln(x, n); }

static int ilogb(double x)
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

static double logb(double x)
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

static double modf(double x, double *whole)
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

static double fmod(double x, double y)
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
static double remquo(double x, double y, int *quo)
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

static double remainder(double x, double y)
{
    int q;
    return remquo(x, y, &q);
}

/* ---- sums and products with their rounding errors ----------------------------------------------------------------- */

/* The exact product of a and b as p + (the value returned in *e), when nothing overflows or underflows (Dekker). */
static float __m_twoprod(float a, float b, float *e)
{
    float p = a * b;
#ifdef __PIC18__
    /* the hardware multiplier gives the error at once */
    *e = __m_f(__fmulerr(__m_u(a), __m_u(b)));
#else
    float ah, al, bh, bl;
    ah = __m_f(__m_u(a) & (__m_u32)0xFFFFF000UL);
    al = a - ah;
    bh = __m_f(__m_u(b) & (__m_u32)0xFFFFF000UL);
    bl = b - bh;
    *e = ((ah * bh - p) + ah * bl + al * bh) + al * bl;
#endif
    return p;
}

/* The exact sum as s + *e (Knuth) */
static float __m_twosum(float a, float b, float *e)
{
    float s = a + b, t = s - a;
    *e = (a - (s - t)) + (b - t);
    return s;
}

/* The same for an `a` that is zero or not smaller in magnitude than `b` (Dekker): half the operations */
static float __m_fastsum(float a, float b, float *e)
{
    float s = a + b;
    *e = b - (s - a);
    return s;
}

/* ---- roots -------------------------------------------------------------------------------------------------------- */

/* correctly rounded: the root of the mantissa, one bit at a time */
static double sqrt(double x)
{
    __m_u32 u = __m_u(x), m, q = 0, rem = 0;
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
    /* The 25-bit root of m * 2^25: 24 bits of the result and the bit that rounds it, two bits of m * 2^25 a pass,
       taken from the top of m as it is shifted up (a shift by a count is slow). q is four times the root found so
       far, which is what a pass compares with. */
    m <<= 7;
    for (i = 0; i < 25; i++) {
        rem <<= 1;
        if (m & __M_SIGN)
            rem |= 1;
        m <<= 1;
        rem <<= 1;
        if (m & __M_SIGN)
            rem |= 1;
        m <<= 1;
        if (rem > q) {
            rem -= q;
            rem--;
            q |= 2;
        }
        q <<= 1;
    }
    q >>= 2;
    q = (q >> 1) + (q & 1);
    return __m_f(((__m_u32)(e / 2 + 126) << 23) + q);
}

static double cbrt(double x)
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

static double hypot(double x, double y)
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

static double fma(double x, double y, double z)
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

/* y * 2^n with the sign given, for a y from 1/2 up to 2: __m_scale without what only other arguments need */
static float __m_expscale(float y, int n, __m_u32 sign)
{
    __m_bits b;
    int e;
    b.f = y;
    e = (int)((unsigned int)(b.u >> 16) >> 7) + n;
    if (e >= 255)
        return __m_range(sign);
    if (e <= 0) {
        /* one just below the smallest normal number still rounds up to it */
        if (e == 0 && (b.u & __M_MANT) == __M_MANT)
            return __m_f(sign | (__m_u32)0x00800000UL);
        return __m_underflow(sign);
    }
    b.u = (b.u + ((__m_u32)(long)n << 23)) | sign;
    return b.f;
}

/* e^(hi + lo), the result of exp, exp2, exp10 and pow: |hi| below 128 */
static float __m_expsum(float hi, float lo, __m_u32 sign)
{
    __m_bits w;
    float k, r, s, t;
    int n;
    if (hi > 88.73f)
        return __m_range(sign);
    if (hi < -87.34f)
        return __m_underflow(sign);
    /* adding 1.5 * 2^23 rounds to a whole number and leaves it, in two's complement, in the low bits */
    w.f = hi * 1.4426950408889634f + 12582912.0f;
    n = (short)(unsigned short)w.u;
    k = w.f - 12582912.0f;
    r = hi - k * __M_LN2_HI;             /* exact: k has at most 8 bits and LN2_HI 16 */
    t = lo - k * __M_LN2_LO;
    s = r + t;
    return __m_expscale(__m_expk(s, t - (s - r)), n, sign);
}

static double exp(double x)
{
    __m_u32 u = __m_u(x), a = u & __M_ABS;
    if (a >= __M_EXP)                    /* a NaN or an infinity */
        return a == __M_EXP && (u & __M_SIGN) ? 0.0f : x;
    return __m_expsum(x, 0.0f, 0);
}

static double exp2(double x)
{
    float k, r, hi, lo;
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
    return __m_expscale(__m_expk(hi, lo), (int)k, 0);
}

static double expm1(double x)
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

static double log(double x)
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

static double log2(double x) { return __m_logbase(x, 1.44287109375f, -1.7605285393e-04f, 1.0f, 0.0f); }

static double log10(double x)
{
    return __m_logbase(x, 0.434326171875f, -3.1689971701e-05f, 0.3010253906f, 4.605038981e-06f);
}

static double log1p(double x)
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
    d = __m_fastsum(2.0f, f, &dl);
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
    h = __m_fastsum(2.0f * s, t, &he);
    he = he + tl + 2.0f * sl;
    h = __m_fastsum(h, he, &he);
    /* times 1/ln 2, plus k */
    t = __m_twoprod(h, 1.44269502162933349609375f, &tl);
    tl = tl + h * 1.9259630335e-08f + he * 1.4426950216f;
    t = __m_fastsum(k, t, &he);
    he = he + tl;
    return __m_fastsum(t, he, lo);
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

static double pow(double x, double y)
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

/* the first 192 bits of 2/pi after the binary point */
static const unsigned char __m_2opi[24] = {
    0xA2, 0xF9, 0x83, 0x6E, 0x4E, 0x44, 0x15, 0x29, 0xFC, 0x27, 0x57, 0xD1,
    0xF5, 0x34, 0xDD, 0xC0, 0xDB, 0x62, 0x95, 0x99, 0x3C, 0x43, 0x90, 0x41
};

/* __m_reduce for any |x| >= pi/4, a its bits (Payne and Hanek): x * 2/pi mod 4 from the bits of 2/pi that matter,
   in bytes, the low one first */
static float __m_reducewide(__m_u32 a, float *rl, unsigned char *q)
{
    __m_bits mm;
    unsigned char p[20], i, j, k, at, j0, n, carry, x, neg = 0, lz = 0;
    unsigned int w, c;
    float h, l, t, te;
    /* n is the exponent of x plus 1: 0 to 129, as |x| >= pi/4 */
    n = (unsigned char)(((unsigned int)(a >> 16) >> 7) - 126);
    /* 96 bits of 2/pi from byte j0 on: those before it only add whole multiples of 4 to x * 2/pi */
    j0 = n > 26 ? (unsigned char)((n - 26) >> 3) : 0;
    /* m * 2^n, with which the binary point of the product is at bit 120 */
    n = (unsigned char)(n - (j0 << 3));
    at = n >> 3;
    mm.u = ((a & __M_MANT) | (__m_u32)0x00800000UL) << (n & 7);
    for (k = 0; k < 20; k++)
        p[k] = 0;
    for (i = 0; i < 4; i++) {
        c = 0;
        k = (unsigned char)(at + i);
        j = (unsigned char)(j0 + 11);
        for (n = 12; n; n--, j--, k++) {
            w = (unsigned int)mm.b[i] * __m_2opi[j] + p[k] + c;
            p[k] = (unsigned char)w;
            c = w >> 8;
        }
        p[k] = (unsigned char)c;            /* past p[15] is past what is wanted */
    }
    /* two bits of q above the point, the fraction below it: taken from -1/2 to 1/2 */
    n = p[15];
    if (p[14] & 0x80) {
        n++;
        neg = 1;
        for (k = 0; k < 15; k++)
            p[k] = (unsigned char)~p[k];
    }
    *q = (unsigned char)(n & 3);
    /* the fraction as a float and the part below it: its top 48 bits, after the leading zeros */
    while (!(p[14] & 0x80) && lz < 72) {
        carry = 0;
        for (k = 7; k < 15; k++) {
            x = p[k];
            p[k] = (unsigned char)((x << 1) | carry);
            carry = x >> 7;
        }
        lz++;
    }
    /* Its top 24 bits make h: the first of them is the bit a float leaves out, where the low bit of the exponent
       goes. A byte at a time, which is shorter than shifting 32 bits. */
    n = (unsigned char)(126 - lz);
    mm.b[0] = p[12];
    mm.b[1] = p[13];
    mm.b[2] = (unsigned char)(n & 1 ? p[14] : p[14] & 0x7F);
    mm.b[3] = n >> 1;
    h = mm.f;
    /* the next 23 bits, as the fraction of a number from 1 to 2, which spares a conversion */
    mm.b[0] = p[9];
    mm.b[1] = p[10];
    mm.b[2] = p[11];
    mm.b[3] = 0;
    mm.u = __M_ONE | (mm.u >> 1);
    l = mm.f - 1.0f;
    mm.u = 0;
    n = (unsigned char)(127 - 24 - lz);
    mm.b[2] = (unsigned char)(n << 7);
    mm.b[3] = n >> 1;
    l = l * mm.f;
    /* times pi/2, in three parts: h cut in two halves of 12 bits, so the large products are exact */
    mm.f = h;
    mm.b[0] = 0;
    mm.b[1] &= 0xF0;
    t = mm.f;
    te = h - t;
    l = te * 0.0004837512969970703f + h * 7.549790126404332e-08f + l * 1.5707963705f;
    l = (te * 1.5703125f + t * 0.0004837512969970703f) + l;
    t = t * 1.5703125f;
    h = t + l;
    l = (t - h) + l;
    if (neg) {
        h = -h;
        l = -l;
    }
    *rl = l;
    return h;
}

/* |x| = q * pi/2 + r + *rl with |r| <= pi/4 or a little more, a the bits of a finite |x|; returns r and sets q mod 4 */
static float __m_reduce(__m_u32 a, float *rl, unsigned char *q)
{
    __m_bits w;
    float k, t, v, y;
    *rl = 0.0f;
    *q = 0;
    w.u = a;
    if (a <= (__m_u32)0x3F490FDAUL)       /* pi/4 */
        return w.f;
    if (a < (__m_u32)0x45800000UL) {
        /* Below 4096, in three parts of pi/2 (Cody and Waite): k has 12 bits, as the first two parts have, so those
           products are exact. Adding 1.5 * 2^23 rounds to a whole number and leaves it in the low bits. */
        y = w.f;
        k = y * 0.63661975f + 12582912.0f;
        w.f = k;
        *q = w.b[0] & 3;
        k = k - 12582912.0f;
        t = (y - k * 1.5703125f) - k * 0.0004837512969970703f;
        v = k * 7.549790126404332e-08f;
        y = t - v;
        /* near a multiple of pi/2 too little is left of r for the bits of pi/2 used here */
        w.f = y;
        if ((w.b[3] & 0x7F) >= 0x3B) {  /* |y| >= 2^-9 */
            *rl = (t - y) - v;
            return y;
        }
    }
    return __m_reducewide(a, rl, q);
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
static float __m_sinq(__m_u32 a, unsigned char q0)
{
    float r, rl, y;
    unsigned char q;
    r = __m_reduce(a, &rl, &q);
    q = (unsigned char)((q + q0) & 3);
    y = (q & 1) ? __m_cosk(r, rl) : __m_sink(r, rl);
    return (q & 2) ? -y : y;
}

static double sin(double x)
{
    __m_u32 u = __m_u(x), a = u & __M_ABS;
    if (a >= __M_EXP)
        return a > __M_EXP ? x : __m_domain();
    if (a < (__m_u32)0x39800000UL)
        return x;
    /* sin(-x) = sin(x + 2 quarter turns) */
    return __m_sinq(a, u & __M_SIGN ? 2 : 0);
}

static double cos(double x)
{
    __m_u32 a = __m_u(x) & __M_ABS;
    if (a >= __M_EXP)
        return a > __M_EXP ? x : __m_domain();
    return __m_sinq(a, 1);
}

static double tan(double x)
{
    __m_u32 u = __m_u(x), a = u & __M_ABS;
    float r, rl, s, c, y;
    unsigned char q;
    if (a >= __M_EXP)
        return a > __M_EXP ? x : __m_domain();
    if (a < (__m_u32)0x39800000UL)
        return x;
    r = __m_reduce(a, &rl, &q);
    s = __m_sink(r, rl);
    c = __m_cosk(r, rl);
    if (q & 1) {                         /* -c / s */
        y = s;
        s = -c;
        c = y;
    }
    y = s / c;
    return u & __M_SIGN ? -y : y;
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

static double atan(double x)
{
    if (__m_isnan(x))
        return x;
    return copysign(__m_atank(fabs(x)), x);
}

static double atan2(double y, double x)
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

static double asin(double x)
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

static double acos(double x)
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

static double sinh(double x)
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

static double cosh(double x)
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

static double tanh(double x)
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

static double asinh(double x)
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

static double acosh(double x)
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

static double atanh(double x)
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

static double erf(double x)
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

static double erfc(double x)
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
static double tgamma(double x)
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
    y = __m_sinq(__m_u(h) & __M_ABS, 0);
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

static double lgamma(double x)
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

static float acosf(float x) { return (float)(acos)(x); }
#define acosf(x) ((float)(acos)((float)(x)))
static long double acosl(long double x) { return (long double)(acos)(x); }
#define acosl(x) ((long double)(acos)((long double)(x)))
static float asinf(float x) { return (float)(asin)(x); }
#define asinf(x) ((float)(asin)((float)(x)))
static long double asinl(long double x) { return (long double)(asin)(x); }
#define asinl(x) ((long double)(asin)((long double)(x)))
static float atanf(float x) { return (float)(atan)(x); }
#define atanf(x) ((float)(atan)((float)(x)))
static long double atanl(long double x) { return (long double)(atan)(x); }
#define atanl(x) ((long double)(atan)((long double)(x)))
static float atan2f(float y, float x) { return (float)(atan2)(y, x); }
#define atan2f(y, x) ((float)(atan2)((float)(y), (float)(x)))
static long double atan2l(long double y, long double x) { return (long double)(atan2)(y, x); }
#define atan2l(y, x) ((long double)(atan2)((long double)(y), (long double)(x)))
static float cosf(float x) { return (float)(cos)(x); }
#define cosf(x) ((float)(cos)((float)(x)))
static long double cosl(long double x) { return (long double)(cos)(x); }
#define cosl(x) ((long double)(cos)((long double)(x)))
static float sinf(float x) { return (float)(sin)(x); }
#define sinf(x) ((float)(sin)((float)(x)))
static long double sinl(long double x) { return (long double)(sin)(x); }
#define sinl(x) ((long double)(sin)((long double)(x)))
static float tanf(float x) { return (float)(tan)(x); }
#define tanf(x) ((float)(tan)((float)(x)))
static long double tanl(long double x) { return (long double)(tan)(x); }
#define tanl(x) ((long double)(tan)((long double)(x)))
static float acoshf(float x) { return (float)(acosh)(x); }
#define acoshf(x) ((float)(acosh)((float)(x)))
static long double acoshl(long double x) { return (long double)(acosh)(x); }
#define acoshl(x) ((long double)(acosh)((long double)(x)))
static float asinhf(float x) { return (float)(asinh)(x); }
#define asinhf(x) ((float)(asinh)((float)(x)))
static long double asinhl(long double x) { return (long double)(asinh)(x); }
#define asinhl(x) ((long double)(asinh)((long double)(x)))
static float atanhf(float x) { return (float)(atanh)(x); }
#define atanhf(x) ((float)(atanh)((float)(x)))
static long double atanhl(long double x) { return (long double)(atanh)(x); }
#define atanhl(x) ((long double)(atanh)((long double)(x)))
static float coshf(float x) { return (float)(cosh)(x); }
#define coshf(x) ((float)(cosh)((float)(x)))
static long double coshl(long double x) { return (long double)(cosh)(x); }
#define coshl(x) ((long double)(cosh)((long double)(x)))
static float sinhf(float x) { return (float)(sinh)(x); }
#define sinhf(x) ((float)(sinh)((float)(x)))
static long double sinhl(long double x) { return (long double)(sinh)(x); }
#define sinhl(x) ((long double)(sinh)((long double)(x)))
static float tanhf(float x) { return (float)(tanh)(x); }
#define tanhf(x) ((float)(tanh)((float)(x)))
static long double tanhl(long double x) { return (long double)(tanh)(x); }
#define tanhl(x) ((long double)(tanh)((long double)(x)))
static float expf(float x) { return (float)(exp)(x); }
#define expf(x) ((float)(exp)((float)(x)))
static long double expl(long double x) { return (long double)(exp)(x); }
#define expl(x) ((long double)(exp)((long double)(x)))
static float exp2f(float x) { return (float)(exp2)(x); }
#define exp2f(x) ((float)(exp2)((float)(x)))
static long double exp2l(long double x) { return (long double)(exp2)(x); }
#define exp2l(x) ((long double)(exp2)((long double)(x)))
static float expm1f(float x) { return (float)(expm1)(x); }
#define expm1f(x) ((float)(expm1)((float)(x)))
static long double expm1l(long double x) { return (long double)(expm1)(x); }
#define expm1l(x) ((long double)(expm1)((long double)(x)))
static float frexpf(float x, int *exp) { return (float)(frexp)(x, exp); }
#define frexpf(x, exp) ((float)(frexp)((float)(x), (exp)))
static long double frexpl(long double x, int *exp) { return (long double)(frexp)(x, exp); }
#define frexpl(x, exp) ((long double)(frexp)((long double)(x), (exp)))
static int ilogbf(float x) { return (ilogb)(x); }
#define ilogbf(x) ((ilogb)((float)(x)))
static int ilogbl(long double x) { return (ilogb)(x); }
#define ilogbl(x) ((ilogb)((long double)(x)))
static float ldexpf(float x, int n) { return (float)(ldexp)(x, n); }
#define ldexpf(x, n) ((float)(ldexp)((float)(x), (n)))
static long double ldexpl(long double x, int n) { return (long double)(ldexp)(x, n); }
#define ldexpl(x, n) ((long double)(ldexp)((long double)(x), (n)))
static float logf(float x) { return (float)(log)(x); }
#define logf(x) ((float)(log)((float)(x)))
static long double logl(long double x) { return (long double)(log)(x); }
#define logl(x) ((long double)(log)((long double)(x)))
static float log10f(float x) { return (float)(log10)(x); }
#define log10f(x) ((float)(log10)((float)(x)))
static long double log10l(long double x) { return (long double)(log10)(x); }
#define log10l(x) ((long double)(log10)((long double)(x)))
static float log1pf(float x) { return (float)(log1p)(x); }
#define log1pf(x) ((float)(log1p)((float)(x)))
static long double log1pl(long double x) { return (long double)(log1p)(x); }
#define log1pl(x) ((long double)(log1p)((long double)(x)))
static float log2f(float x) { return (float)(log2)(x); }
#define log2f(x) ((float)(log2)((float)(x)))
static long double log2l(long double x) { return (long double)(log2)(x); }
#define log2l(x) ((long double)(log2)((long double)(x)))
static float logbf(float x) { return (float)(logb)(x); }
#define logbf(x) ((float)(logb)((float)(x)))
static long double logbl(long double x) { return (long double)(logb)(x); }
#define logbl(x) ((long double)(logb)((long double)(x)))
static float modff(float x, float *whole)
{
    double w;
    float r = (float)(modf)(x, &w);
    *whole = (float)w;
    return r;
}
#define modff(x, whole) \
    _Generic((whole), float *: (float)(modf)((float)(x), (double *)(whole)))
static long double modfl(long double x, long double *whole)
{
    double w;
    long double r = (long double)(modf)(x, &w);
    *whole = (long double)w;
    return r;
}
#define modfl(x, whole) \
    _Generic((whole), long double *: (long double)(modf)((long double)(x), (double *)(whole)))
static float scalbnf(float x, int n) { return (float)(scalbn)(x, n); }
#define scalbnf(x, n) ((float)(scalbn)((float)(x), (n)))
static long double scalbnl(long double x, int n) { return (long double)(scalbn)(x, n); }
#define scalbnl(x, n) ((long double)(scalbn)((long double)(x), (n)))
static float scalblnf(float x, long n) { return (float)(scalbln)(x, n); }
#define scalblnf(x, n) ((float)(scalbln)((float)(x), (n)))
static long double scalblnl(long double x, long n) { return (long double)(scalbln)(x, n); }
#define scalblnl(x, n) ((long double)(scalbln)((long double)(x), (n)))
static float cbrtf(float x) { return (float)(cbrt)(x); }
#define cbrtf(x) ((float)(cbrt)((float)(x)))
static long double cbrtl(long double x) { return (long double)(cbrt)(x); }
#define cbrtl(x) ((long double)(cbrt)((long double)(x)))
static float fabsf(float x) { return (float)(fabs)(x); }
#define fabsf(x) ((float)(fabs)((float)(x)))
static long double fabsl(long double x) { return (long double)(fabs)(x); }
#define fabsl(x) ((long double)(fabs)((long double)(x)))
static float hypotf(float x, float y) { return (float)(hypot)(x, y); }
#define hypotf(x, y) ((float)(hypot)((float)(x), (float)(y)))
static long double hypotl(long double x, long double y) { return (long double)(hypot)(x, y); }
#define hypotl(x, y) ((long double)(hypot)((long double)(x), (long double)(y)))
static float powf(float x, float y) { return (float)(pow)(x, y); }
#define powf(x, y) ((float)(pow)((float)(x), (float)(y)))
static long double powl(long double x, long double y) { return (long double)(pow)(x, y); }
#define powl(x, y) ((long double)(pow)((long double)(x), (long double)(y)))
static float sqrtf(float x) { return (float)(sqrt)(x); }
#define sqrtf(x) ((float)(sqrt)((float)(x)))
static long double sqrtl(long double x) { return (long double)(sqrt)(x); }
#define sqrtl(x) ((long double)(sqrt)((long double)(x)))
static float erff(float x) { return (float)(erf)(x); }
#define erff(x) ((float)(erf)((float)(x)))
static long double erfl(long double x) { return (long double)(erf)(x); }
#define erfl(x) ((long double)(erf)((long double)(x)))
static float erfcf(float x) { return (float)(erfc)(x); }
#define erfcf(x) ((float)(erfc)((float)(x)))
static long double erfcl(long double x) { return (long double)(erfc)(x); }
#define erfcl(x) ((long double)(erfc)((long double)(x)))
static float lgammaf(float x) { return (float)(lgamma)(x); }
#define lgammaf(x) ((float)(lgamma)((float)(x)))
static long double lgammal(long double x) { return (long double)(lgamma)(x); }
#define lgammal(x) ((long double)(lgamma)((long double)(x)))
static float tgammaf(float x) { return (float)(tgamma)(x); }
#define tgammaf(x) ((float)(tgamma)((float)(x)))
static long double tgammal(long double x) { return (long double)(tgamma)(x); }
#define tgammal(x) ((long double)(tgamma)((long double)(x)))
static float ceilf(float x) { return (float)(ceil)(x); }
#define ceilf(x) ((float)(ceil)((float)(x)))
static long double ceill(long double x) { return (long double)(ceil)(x); }
#define ceill(x) ((long double)(ceil)((long double)(x)))
static float floorf(float x) { return (float)(floor)(x); }
#define floorf(x) ((float)(floor)((float)(x)))
static long double floorl(long double x) { return (long double)(floor)(x); }
#define floorl(x) ((long double)(floor)((long double)(x)))
static float nearbyintf(float x) { return (float)(nearbyint)(x); }
#define nearbyintf(x) ((float)(nearbyint)((float)(x)))
static long double nearbyintl(long double x) { return (long double)(nearbyint)(x); }
#define nearbyintl(x) ((long double)(nearbyint)((long double)(x)))
static float rintf(float x) { return (float)(rint)(x); }
#define rintf(x) ((float)(rint)((float)(x)))
static long double rintl(long double x) { return (long double)(rint)(x); }
#define rintl(x) ((long double)(rint)((long double)(x)))
static long lrintf(float x) { return (lrint)(x); }
#define lrintf(x) ((lrint)((float)(x)))
static long lrintl(long double x) { return (lrint)(x); }
#define lrintl(x) ((lrint)((long double)(x)))
static long long llrintf(float x) { return (llrint)(x); }
#define llrintf(x) ((llrint)((float)(x)))
static long long llrintl(long double x) { return (llrint)(x); }
#define llrintl(x) ((llrint)((long double)(x)))
static float roundf(float x) { return (float)(round)(x); }
#define roundf(x) ((float)(round)((float)(x)))
static long double roundl(long double x) { return (long double)(round)(x); }
#define roundl(x) ((long double)(round)((long double)(x)))
static long lroundf(float x) { return (lround)(x); }
#define lroundf(x) ((lround)((float)(x)))
static long lroundl(long double x) { return (lround)(x); }
#define lroundl(x) ((lround)((long double)(x)))
static long long llroundf(float x) { return (llround)(x); }
#define llroundf(x) ((llround)((float)(x)))
static long long llroundl(long double x) { return (llround)(x); }
#define llroundl(x) ((llround)((long double)(x)))
static float truncf(float x) { return (float)(trunc)(x); }
#define truncf(x) ((float)(trunc)((float)(x)))
static long double truncl(long double x) { return (long double)(trunc)(x); }
#define truncl(x) ((long double)(trunc)((long double)(x)))
static float fmodf(float x, float y) { return (float)(fmod)(x, y); }
#define fmodf(x, y) ((float)(fmod)((float)(x), (float)(y)))
static long double fmodl(long double x, long double y) { return (long double)(fmod)(x, y); }
#define fmodl(x, y) ((long double)(fmod)((long double)(x), (long double)(y)))
static float remainderf(float x, float y) { return (float)(remainder)(x, y); }
#define remainderf(x, y) ((float)(remainder)((float)(x), (float)(y)))
static long double remainderl(long double x, long double y) { return (long double)(remainder)(x, y); }
#define remainderl(x, y) ((long double)(remainder)((long double)(x), (long double)(y)))
static float remquof(float x, float y, int *quo) { return (float)(remquo)(x, y, quo); }
#define remquof(x, y, quo) ((float)(remquo)((float)(x), (float)(y), (quo)))
static long double remquol(long double x, long double y, int *quo) { return (long double)(remquo)(x, y, quo); }
#define remquol(x, y, quo) ((long double)(remquo)((long double)(x), (long double)(y), (quo)))
static float copysignf(float x, float y) { return (float)(copysign)(x, y); }
#define copysignf(x, y) ((float)(copysign)((float)(x), (float)(y)))
static long double copysignl(long double x, long double y) { return (long double)(copysign)(x, y); }
#define copysignl(x, y) ((long double)(copysign)((long double)(x), (long double)(y)))
static float nanf(const char *tag) { return (float)(nan)(tag); }
#define nanf(tag) ((float)(nan)((tag)))
static long double nanl(const char *tag) { return (long double)(nan)(tag); }
#define nanl(tag) ((long double)(nan)((tag)))
static float nextafterf(float x, float y) { return (float)(nextafter)(x, y); }
#define nextafterf(x, y) ((float)(nextafter)((float)(x), (float)(y)))
static long double nextafterl(long double x, long double y) { return (long double)(nextafter)(x, y); }
#define nextafterl(x, y) ((long double)(nextafter)((long double)(x), (long double)(y)))
#define nexttoward nextafter
static float nexttowardf(float x, long double y) { return (float)(nextafter)(x, y); }
#define nexttowardf(x, y) ((float)(nextafter)((float)(x), (long double)(y)))
static long double nexttowardl(long double x, long double y) { return (long double)(nextafter)(x, y); }
#define nexttowardl(x, y) ((long double)(nextafter)((long double)(x), (long double)(y)))
static float fdimf(float x, float y) { return (float)(fdim)(x, y); }
#define fdimf(x, y) ((float)(fdim)((float)(x), (float)(y)))
static long double fdiml(long double x, long double y) { return (long double)(fdim)(x, y); }
#define fdiml(x, y) ((long double)(fdim)((long double)(x), (long double)(y)))
static float fmaxf(float x, float y) { return (float)(fmax)(x, y); }
#define fmaxf(x, y) ((float)(fmax)((float)(x), (float)(y)))
static long double fmaxl(long double x, long double y) { return (long double)(fmax)(x, y); }
#define fmaxl(x, y) ((long double)(fmax)((long double)(x), (long double)(y)))
static float fminf(float x, float y) { return (float)(fmin)(x, y); }
#define fminf(x, y) ((float)(fmin)((float)(x), (float)(y)))
static long double fminl(long double x, long double y) { return (long double)(fmin)(x, y); }
#define fminl(x, y) ((long double)(fmin)((long double)(x), (long double)(y)))
static float fmaf(float x, float y, float z) { return (float)(fma)(x, y, z); }
#define fmaf(x, y, z) ((float)(fma)((float)(x), (float)(y), (float)(z)))
static long double fmal(long double x, long double y, long double z) { return (long double)(fma)(x, y, z); }
#define fmal(x, y, z) ((long double)(fma)((long double)(x), (long double)(y), (long double)(z)))

#endif
