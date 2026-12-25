/* <tgmath.h> (C99 7.22). `float`, `double` and `long double` share a representation here, so a real argument takes the
   function of <math.h> and a complex one that of <complex.h>, whichever of the three types it has; the result is then given the type of the arguments, which
   adds nothing to the code. */
#ifndef _CPIC_TGMATH_H
#define _CPIC_TGMATH_H
#if __STDC_VERSION__ >= 202311L
#define __STDC_VERSION_TGMATH_H__ 202311L
#endif
#include <complex.h>

/* a zero of the type the result has, for `typeof`, which does not evaluate it; an integer argument counts as `double` */
#define __tg_zero(x) _Generic((x), float _Complex: (float _Complex)0, double _Complex: (double _Complex)0, \
    long double _Complex: (long double _Complex)0, float: 0.0f, long double: 0.0L, default: 0.0)
#define __tg_real(x) _Generic((x), float: 0.0f, long double: 0.0L, default: 0.0)
/* a zero of the real type that goes with a real or complex argument */
#define __tg_part(x) _Generic((x), float _Complex: 0.0f, float: 0.0f, long double _Complex: 0.0L, long double: 0.0L, default: 0.0)
/* `c` for a complex argument of any of the three types, `f` for a real one */
#define __tg_pick(x, f, c) _Generic((x), float _Complex: c, double _Complex: c, long double _Complex: c, default: f)
#define __tg_as(zero, value) ((__cpic_typeof(zero))(value))
#define __tg(f, c, x) __tg_as(__tg_zero(x), __tg_pick(x, f, c)(x))
#define acos(x) __tg(acos, cacos, x)
#define asin(x) __tg(asin, casin, x)
#define atan(x) __tg(atan, catan, x)
#define acosh(x) __tg(acosh, cacosh, x)
#define asinh(x) __tg(asinh, casinh, x)
#define atanh(x) __tg(atanh, catanh, x)
#define cos(x) __tg(cos, ccos, x)
#define sin(x) __tg(sin, csin, x)
#define tan(x) __tg(tan, ctan, x)
#define cosh(x) __tg(cosh, ccosh, x)
#define sinh(x) __tg(sinh, csinh, x)
#define tanh(x) __tg(tanh, ctanh, x)
#define exp(x) __tg(exp, cexp, x)
#define log(x) __tg(log, clog, x)
#define sqrt(x) __tg(sqrt, csqrt, x)
#define fabs(x) __tg_as(__tg_part(x), __tg_pick(x, fabs, cabs)(x))
#define pow(x, y) \
    __tg_as(__tg_zero(x) + __tg_zero(y), __tg_pick((x) + (y), pow, cpow)((x), (y)))
/* those of <complex.h> alone, which take a real argument too */
#define carg(z) __tg_as(__tg_part(z), (carg)(z))
#define cimag(z) __tg_as(__tg_part(z), (cimag)(z))
#define creal(z) __tg_as(__tg_part(z), (creal)(z))
#define conj(z) __tg_as(__tg_part(z) + (float _Complex)0, (conj)(z))
#define cproj(z) __tg_as(__tg_part(z) + (float _Complex)0, (cproj)(z))
#define cbrt(x) __tg_as(__tg_real(x), (cbrt)(x))
#define ceil(x) __tg_as(__tg_real(x), (ceil)(x))
#define erf(x) __tg_as(__tg_real(x), (erf)(x))
#define erfc(x) __tg_as(__tg_real(x), (erfc)(x))
#define exp2(x) __tg_as(__tg_real(x), (exp2)(x))
#define expm1(x) __tg_as(__tg_real(x), (expm1)(x))
#define floor(x) __tg_as(__tg_real(x), (floor)(x))
#define lgamma(x) __tg_as(__tg_real(x), (lgamma)(x))
#define log10(x) __tg_as(__tg_real(x), (log10)(x))
#define log1p(x) __tg_as(__tg_real(x), (log1p)(x))
#define log2(x) __tg_as(__tg_real(x), (log2)(x))
#define logb(x) __tg_as(__tg_real(x), (logb)(x))
#define nearbyint(x) __tg_as(__tg_real(x), (nearbyint)(x))
#define rint(x) __tg_as(__tg_real(x), (rint)(x))
#define round(x) __tg_as(__tg_real(x), (round)(x))
#define tgamma(x) __tg_as(__tg_real(x), (tgamma)(x))
#define trunc(x) __tg_as(__tg_real(x), (trunc)(x))
#define atan2(x, y) __tg_as(__tg_real(x) + __tg_real(y), (atan2)((x), (y)))
#define copysign(x, y) __tg_as(__tg_real(x) + __tg_real(y), (copysign)((x), (y)))
#define fdim(x, y) __tg_as(__tg_real(x) + __tg_real(y), (fdim)((x), (y)))
#define fmax(x, y) __tg_as(__tg_real(x) + __tg_real(y), (fmax)((x), (y)))
#define fmin(x, y) __tg_as(__tg_real(x) + __tg_real(y), (fmin)((x), (y)))
#define fmod(x, y) __tg_as(__tg_real(x) + __tg_real(y), (fmod)((x), (y)))
#define hypot(x, y) __tg_as(__tg_real(x) + __tg_real(y), (hypot)((x), (y)))
#define nextafter(x, y) __tg_as(__tg_real(x) + __tg_real(y), (nextafter)((x), (y)))
#define remainder(x, y) __tg_as(__tg_real(x) + __tg_real(y), (remainder)((x), (y)))
#define fma(x, y, z) __tg_as(__tg_real(x) + __tg_real(y) + __tg_real(z), (fma)((x), (y), (z)))
#define frexp(x, e) __tg_as(__tg_real(x), (frexp)((x), (e)))
#define ldexp(x, n) __tg_as(__tg_real(x), (ldexp)((x), (n)))
#define scalbn(x, n) __tg_as(__tg_real(x), (scalbn)((x), (n)))
#define scalbln(x, n) __tg_as(__tg_real(x), (scalbln)((x), (n)))
#define remquo(x, y, q) __tg_as(__tg_real(x) + __tg_real(y), (remquo)((x), (y), (q)))
#undef nexttoward
#define nexttoward(x, y) __tg_as(__tg_real(x), (nextafter)((x), (y)))

#endif
