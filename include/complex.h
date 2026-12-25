/* <complex.h> (C99 7.3). `float`, `double` and `long double` are all IEEE 754 single precision, so each function is
   written once, under its plain (`double _Complex`) name, and the functions of <math.h> do the work, so this header
   declares those too. The `f` and `l` names have their own types, and a call of one is a call of that function: their
   macros add nothing to the code. The function of such a name is there for a call written `(csinf)(z)`. */
#ifndef _CPIC_COMPLEX_H
#define _CPIC_COMPLEX_H
#include <math.h>

#define complex _Complex
#define _Complex_I __builtin_complex(0.0f, 1.0f)
#define I _Complex_I
#define CMPLX(x, y) __builtin_complex((double)(x), (double)(y))
#define CMPLXF(x, y) __builtin_complex((float)(x), (float)(y))
#define CMPLXL(x, y) __builtin_complex((long double)(x), (long double)(y))

union __cx_parts { double _Complex z; float p[2]; };

static double creal(double _Complex z) { return (double)z; }
static double cimag(double _Complex z) { union __cx_parts u; u.z = z; return u.p[1]; }
static double cabs(double _Complex z) { return hypot(creal(z), cimag(z)); }
static double carg(double _Complex z) { return atan2(cimag(z), creal(z)); }
static double _Complex conj(double _Complex z) { return CMPLX(creal(z), -cimag(z)); }

static double _Complex cproj(double _Complex z)
{
    if (isinf(creal(z)) || isinf(cimag(z)))
        return CMPLX(INFINITY, copysign(0.0f, cimag(z)));
    return z;
}

static double _Complex cexp(double _Complex z)
{
    float x = creal(z), y = cimag(z), h;
    if (y == 0.0f)
        return CMPLX(exp(x), y);
    if (x > 80.0f && !isinf(x)) {       /* exp(x) alone may be too large where the result is not */
        h = exp(x * 0.5f);
        return CMPLX(h * cos(y) * h, h * sin(y) * h);
    }
    h = exp(x);
    return CMPLX(h * cos(y), h * sin(y));
}

static double _Complex clog(double _Complex z) { return CMPLX(log(cabs(z)), carg(z)); }

static double _Complex csqrt(double _Complex z)
{
    float x = creal(z), y = cimag(z), m, a, b;
    if (y == 0.0f) {
        if (x < 0.0f)
            return CMPLX(0.0f, copysign(sqrt(-x), y));
        return CMPLX(sqrt(x), y);
    }
    m = hypot(x, y);
    if (x >= 0.0f) {
        a = sqrt(m * 0.5f + x * 0.5f);
        return CMPLX(a, y * 0.5f / a);
    }
    b = sqrt(m * 0.5f - x * 0.5f);
    a = fabs(y) * 0.5f / b;
    return CMPLX(a, copysign(b, y));
}

static double _Complex cpow(double _Complex x, double _Complex y)
{
    if (!x && creal(y) > 0.0f)
        return CMPLX(0.0f, 0.0f);
    return cexp(y * clog(x));
}

static double _Complex csinh(double _Complex z)
{
    float x = creal(z), y = cimag(z);
    return CMPLX(sinh(x) * cos(y), cosh(x) * sin(y));
}

static double _Complex ccosh(double _Complex z)
{
    float x = creal(z), y = cimag(z);
    return CMPLX(cosh(x) * cos(y), sinh(x) * sin(y));
}

static double _Complex csin(double _Complex z)
{
    float x = creal(z), y = cimag(z);
    return CMPLX(sin(x) * cosh(y), cos(x) * sinh(y));
}

static double _Complex ccos(double _Complex z)
{
    float x = creal(z), y = cimag(z);
    return CMPLX(cos(x) * cosh(y), -sin(x) * sinh(y));
}

/* Kahan's form, which stays in range for a large real part. */
static double _Complex ctanh(double _Complex z)
{
    float x = creal(z), y = cimag(z), t, beta, s, rho, den;
    if (fabs(x) > 10.0f) {
        den = exp(-2.0f * fabs(x));
        return CMPLX(copysign(1.0f, x), 4.0f * sin(y) * cos(y) * den);
    }
    t = tan(y);
    beta = 1.0f + t * t;
    s = sinh(x);
    rho = sqrt(1.0f + s * s);
    den = 1.0f + beta * s * s;
    return CMPLX(beta * rho * s / den, t / den);
}

static double _Complex ctan(double _Complex z)
{
    double _Complex w = ctanh(CMPLX(-cimag(z), creal(z)));
    return CMPLX(cimag(w), -creal(w));
}

/* The inverse functions by Kahan's formulas, which keep the branch cuts of C99. */
static double _Complex cacos(double _Complex z)
{
    double _Complex s = csqrt(CMPLX(1.0f - creal(z), -cimag(z)));
    double _Complex t = csqrt(CMPLX(1.0f + creal(z), cimag(z)));
    return CMPLX(2.0f * atan2(creal(s), creal(t)), asinh(cimag(conj(t) * s)));
}

static double _Complex casin(double _Complex z)
{
    double _Complex s = csqrt(CMPLX(1.0f - creal(z), -cimag(z)));
    double _Complex t = csqrt(CMPLX(1.0f + creal(z), cimag(z)));
    return CMPLX(atan2(creal(z), creal(s * t)), asinh(cimag(conj(s) * t)));
}

static double _Complex cacosh(double _Complex z)
{
    double _Complex s = csqrt(CMPLX(creal(z) - 1.0f, cimag(z)));
    double _Complex t = csqrt(CMPLX(creal(z) + 1.0f, cimag(z)));
    return CMPLX(asinh(creal(conj(s) * t)), 2.0f * atan2(cimag(s), creal(t)));
}

static double _Complex casinh(double _Complex z)
{
    double _Complex w = casin(CMPLX(-cimag(z), creal(z)));
    return CMPLX(cimag(w), -creal(w));
}

static double _Complex catanh(double _Complex z)
{
    float x = creal(z), y = cimag(z), m;
    if (fabs(x) > 1e18f || fabs(y) > 1e18f) {   /* the squares would not be finite */
        m = hypot(x, y);
        return CMPLX(x / m / m, copysign(1.5707963267948966f, y));
    }
    m = (1.0f - x) * (1.0f - x) + y * y;
    return CMPLX(0.25f * log1p(4.0f * x / m), 0.5f * atan2(2.0f * y, (1.0f - x) * (1.0f + x) - y * y));
}

static double _Complex catan(double _Complex z)
{
    double _Complex w = catanh(CMPLX(-cimag(z), creal(z)));
    return CMPLX(cimag(w), -creal(w));
}

static float crealf(float _Complex z) { return (float)(creal)(z); }
#define crealf(z) ((float)(creal)((z)))
static long double creall(long double _Complex z) { return (long double)(creal)(z); }
#define creall(z) ((long double)(creal)((z)))
static float cimagf(float _Complex z) { return (float)(cimag)(z); }
#define cimagf(z) ((float)(cimag)((z)))
static long double cimagl(long double _Complex z) { return (long double)(cimag)(z); }
#define cimagl(z) ((long double)(cimag)((z)))
static float cabsf(float _Complex z) { return (float)(cabs)(z); }
#define cabsf(z) ((float)(cabs)((z)))
static long double cabsl(long double _Complex z) { return (long double)(cabs)(z); }
#define cabsl(z) ((long double)(cabs)((z)))
static float cargf(float _Complex z) { return (float)(carg)(z); }
#define cargf(z) ((float)(carg)((z)))
static long double cargl(long double _Complex z) { return (long double)(carg)(z); }
#define cargl(z) ((long double)(carg)((z)))
static float _Complex conjf(float _Complex z) { return (float _Complex)(conj)(z); }
#define conjf(z) ((float _Complex)(conj)((z)))
static long double _Complex conjl(long double _Complex z) { return (long double _Complex)(conj)(z); }
#define conjl(z) ((long double _Complex)(conj)((z)))
static float _Complex cprojf(float _Complex z) { return (float _Complex)(cproj)(z); }
#define cprojf(z) ((float _Complex)(cproj)((z)))
static long double _Complex cprojl(long double _Complex z) { return (long double _Complex)(cproj)(z); }
#define cprojl(z) ((long double _Complex)(cproj)((z)))
static float _Complex cexpf(float _Complex z) { return (float _Complex)(cexp)(z); }
#define cexpf(z) ((float _Complex)(cexp)((z)))
static long double _Complex cexpl(long double _Complex z) { return (long double _Complex)(cexp)(z); }
#define cexpl(z) ((long double _Complex)(cexp)((z)))
static float _Complex clogf(float _Complex z) { return (float _Complex)(clog)(z); }
#define clogf(z) ((float _Complex)(clog)((z)))
static long double _Complex clogl(long double _Complex z) { return (long double _Complex)(clog)(z); }
#define clogl(z) ((long double _Complex)(clog)((z)))
static float _Complex csqrtf(float _Complex z) { return (float _Complex)(csqrt)(z); }
#define csqrtf(z) ((float _Complex)(csqrt)((z)))
static long double _Complex csqrtl(long double _Complex z) { return (long double _Complex)(csqrt)(z); }
#define csqrtl(z) ((long double _Complex)(csqrt)((z)))
static float _Complex csinf(float _Complex z) { return (float _Complex)(csin)(z); }
#define csinf(z) ((float _Complex)(csin)((z)))
static long double _Complex csinl(long double _Complex z) { return (long double _Complex)(csin)(z); }
#define csinl(z) ((long double _Complex)(csin)((z)))
static float _Complex ccosf(float _Complex z) { return (float _Complex)(ccos)(z); }
#define ccosf(z) ((float _Complex)(ccos)((z)))
static long double _Complex ccosl(long double _Complex z) { return (long double _Complex)(ccos)(z); }
#define ccosl(z) ((long double _Complex)(ccos)((z)))
static float _Complex ctanf(float _Complex z) { return (float _Complex)(ctan)(z); }
#define ctanf(z) ((float _Complex)(ctan)((z)))
static long double _Complex ctanl(long double _Complex z) { return (long double _Complex)(ctan)(z); }
#define ctanl(z) ((long double _Complex)(ctan)((z)))
static float _Complex casinf(float _Complex z) { return (float _Complex)(casin)(z); }
#define casinf(z) ((float _Complex)(casin)((z)))
static long double _Complex casinl(long double _Complex z) { return (long double _Complex)(casin)(z); }
#define casinl(z) ((long double _Complex)(casin)((z)))
static float _Complex cacosf(float _Complex z) { return (float _Complex)(cacos)(z); }
#define cacosf(z) ((float _Complex)(cacos)((z)))
static long double _Complex cacosl(long double _Complex z) { return (long double _Complex)(cacos)(z); }
#define cacosl(z) ((long double _Complex)(cacos)((z)))
static float _Complex catanf(float _Complex z) { return (float _Complex)(catan)(z); }
#define catanf(z) ((float _Complex)(catan)((z)))
static long double _Complex catanl(long double _Complex z) { return (long double _Complex)(catan)(z); }
#define catanl(z) ((long double _Complex)(catan)((z)))
static float _Complex csinhf(float _Complex z) { return (float _Complex)(csinh)(z); }
#define csinhf(z) ((float _Complex)(csinh)((z)))
static long double _Complex csinhl(long double _Complex z) { return (long double _Complex)(csinh)(z); }
#define csinhl(z) ((long double _Complex)(csinh)((z)))
static float _Complex ccoshf(float _Complex z) { return (float _Complex)(ccosh)(z); }
#define ccoshf(z) ((float _Complex)(ccosh)((z)))
static long double _Complex ccoshl(long double _Complex z) { return (long double _Complex)(ccosh)(z); }
#define ccoshl(z) ((long double _Complex)(ccosh)((z)))
static float _Complex ctanhf(float _Complex z) { return (float _Complex)(ctanh)(z); }
#define ctanhf(z) ((float _Complex)(ctanh)((z)))
static long double _Complex ctanhl(long double _Complex z) { return (long double _Complex)(ctanh)(z); }
#define ctanhl(z) ((long double _Complex)(ctanh)((z)))
static float _Complex casinhf(float _Complex z) { return (float _Complex)(casinh)(z); }
#define casinhf(z) ((float _Complex)(casinh)((z)))
static long double _Complex casinhl(long double _Complex z) { return (long double _Complex)(casinh)(z); }
#define casinhl(z) ((long double _Complex)(casinh)((z)))
static float _Complex cacoshf(float _Complex z) { return (float _Complex)(cacosh)(z); }
#define cacoshf(z) ((float _Complex)(cacosh)((z)))
static long double _Complex cacoshl(long double _Complex z) { return (long double _Complex)(cacosh)(z); }
#define cacoshl(z) ((long double _Complex)(cacosh)((z)))
static float _Complex catanhf(float _Complex z) { return (float _Complex)(catanh)(z); }
#define catanhf(z) ((float _Complex)(catanh)((z)))
static long double _Complex catanhl(long double _Complex z) { return (long double _Complex)(catanh)(z); }
#define catanhl(z) ((long double _Complex)(catanh)((z)))
static float _Complex cpowf(float _Complex x, float _Complex y) { return (float _Complex)(cpow)(x, y); }
#define cpowf(x, y) ((float _Complex)(cpow)((x), (y)))
static long double _Complex cpowl(long double _Complex x, long double _Complex y) { return (long double _Complex)(cpow)(x, y); }
#define cpowl(x, y) ((long double _Complex)(cpow)((x), (y)))

#endif
