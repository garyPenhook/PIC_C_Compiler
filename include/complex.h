/* <complex.h> (C99 7.3). `float`, `double` and `long double` are one type, so there is one complex type and the `f` and
   `l` names are the plain ones. The functions of <math.h> do the work, so this header declares those too. */
#ifndef _CPIC_COMPLEX_H
#define _CPIC_COMPLEX_H
#include <math.h>

#define complex _Complex
#define _Complex_I __builtin_complex(0.0f, 1.0f)
#define I _Complex_I
#define CMPLX(x, y) __builtin_complex((x), (y))
#define CMPLXF(x, y) __builtin_complex((x), (y))
#define CMPLXL(x, y) __builtin_complex((x), (y))

union __cx_parts { float _Complex z; float p[2]; };

static double creal(float _Complex z) { return (float)z; }
static double cimag(float _Complex z) { union __cx_parts u; u.z = z; return u.p[1]; }
static double cabs(float _Complex z) { return hypot(creal(z), cimag(z)); }
static double carg(float _Complex z) { return atan2(cimag(z), creal(z)); }
static float _Complex conj(float _Complex z) { return CMPLX(creal(z), -cimag(z)); }

static float _Complex cproj(float _Complex z)
{
    if (isinf(creal(z)) || isinf(cimag(z)))
        return CMPLX(INFINITY, copysign(0.0f, cimag(z)));
    return z;
}

static float _Complex cexp(float _Complex z)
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

static float _Complex clog(float _Complex z) { return CMPLX(log(cabs(z)), carg(z)); }

static float _Complex csqrt(float _Complex z)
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

static float _Complex cpow(float _Complex x, float _Complex y)
{
    if (!x && creal(y) > 0.0f)
        return CMPLX(0.0f, 0.0f);
    return cexp(y * clog(x));
}

static float _Complex csinh(float _Complex z)
{
    float x = creal(z), y = cimag(z);
    return CMPLX(sinh(x) * cos(y), cosh(x) * sin(y));
}

static float _Complex ccosh(float _Complex z)
{
    float x = creal(z), y = cimag(z);
    return CMPLX(cosh(x) * cos(y), sinh(x) * sin(y));
}

static float _Complex csin(float _Complex z)
{
    float x = creal(z), y = cimag(z);
    return CMPLX(sin(x) * cosh(y), cos(x) * sinh(y));
}

static float _Complex ccos(float _Complex z)
{
    float x = creal(z), y = cimag(z);
    return CMPLX(cos(x) * cosh(y), -sin(x) * sinh(y));
}

/* Kahan's form, which stays in range for a large real part. */
static float _Complex ctanh(float _Complex z)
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

static float _Complex ctan(float _Complex z)
{
    float _Complex w = ctanh(CMPLX(-cimag(z), creal(z)));
    return CMPLX(cimag(w), -creal(w));
}

/* The inverse functions by Kahan's formulas, which keep the branch cuts of C99. */
static float _Complex cacos(float _Complex z)
{
    float _Complex s = csqrt(CMPLX(1.0f - creal(z), -cimag(z)));
    float _Complex t = csqrt(CMPLX(1.0f + creal(z), cimag(z)));
    return CMPLX(2.0f * atan2(creal(s), creal(t)), asinh(cimag(conj(t) * s)));
}

static float _Complex casin(float _Complex z)
{
    float _Complex s = csqrt(CMPLX(1.0f - creal(z), -cimag(z)));
    float _Complex t = csqrt(CMPLX(1.0f + creal(z), cimag(z)));
    return CMPLX(atan2(creal(z), creal(s * t)), asinh(cimag(conj(s) * t)));
}

static float _Complex cacosh(float _Complex z)
{
    float _Complex s = csqrt(CMPLX(creal(z) - 1.0f, cimag(z)));
    float _Complex t = csqrt(CMPLX(creal(z) + 1.0f, cimag(z)));
    return CMPLX(asinh(creal(conj(s) * t)), 2.0f * atan2(cimag(s), creal(t)));
}

static float _Complex casinh(float _Complex z)
{
    float _Complex w = casin(CMPLX(-cimag(z), creal(z)));
    return CMPLX(cimag(w), -creal(w));
}

static float _Complex catanh(float _Complex z)
{
    float x = creal(z), y = cimag(z), m;
    if (fabs(x) > 1e18f || fabs(y) > 1e18f) {   /* the squares would not be finite */
        m = hypot(x, y);
        return CMPLX(x / m / m, copysign(1.5707963267948966f, y));
    }
    m = (1.0f - x) * (1.0f - x) + y * y;
    return CMPLX(0.25f * log1p(4.0f * x / m), 0.5f * atan2(2.0f * y, (1.0f - x) * (1.0f + x) - y * y));
}

static float _Complex catan(float _Complex z)
{
    float _Complex w = catanh(CMPLX(-cimag(z), creal(z)));
    return CMPLX(cimag(w), -creal(w));
}

static float crealf(float _Complex z) { return (float)(creal)(z); }
#define crealf(z) ((float)(creal)((z)))
static long double creall(float _Complex z) { return (long double)(creal)(z); }
#define creall(z) ((long double)(creal)((z)))
static float cimagf(float _Complex z) { return (float)(cimag)(z); }
#define cimagf(z) ((float)(cimag)((z)))
static long double cimagl(float _Complex z) { return (long double)(cimag)(z); }
#define cimagl(z) ((long double)(cimag)((z)))
static float cabsf(float _Complex z) { return (float)(cabs)(z); }
#define cabsf(z) ((float)(cabs)((z)))
static long double cabsl(float _Complex z) { return (long double)(cabs)(z); }
#define cabsl(z) ((long double)(cabs)((z)))
static float cargf(float _Complex z) { return (float)(carg)(z); }
#define cargf(z) ((float)(carg)((z)))
static long double cargl(float _Complex z) { return (long double)(carg)(z); }
#define cargl(z) ((long double)(carg)((z)))
#define conjf conj
#define conjl conj
#define cprojf cproj
#define cprojl cproj
#define cexpf cexp
#define cexpl cexp
#define clogf clog
#define clogl clog
#define csqrtf csqrt
#define csqrtl csqrt
#define cpowf cpow
#define cpowl cpow
#define csinf csin
#define csinl csin
#define ccosf ccos
#define ccosl ccos
#define ctanf ctan
#define ctanl ctan
#define casinf casin
#define casinl casin
#define cacosf cacos
#define cacosl cacos
#define catanf catan
#define catanl catan
#define csinhf csinh
#define csinhl csinh
#define ccoshf ccosh
#define ccoshl ccosh
#define ctanhf ctanh
#define ctanhl ctanh
#define casinhf casinh
#define casinhl casinh
#define cacoshf cacosh
#define cacoshl cacosh
#define catanhf catanh
#define catanhl catanh

#endif
