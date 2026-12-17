/* <tgmath.h> (C99 7.22). `float`, `double` and `long double` are one type here, so a real argument takes the function of
   <math.h>; a complex one takes that of <complex.h>. */
#ifndef _CPIC_TGMATH_H
#define _CPIC_TGMATH_H
#if __STDC_VERSION__ >= 202311L
#define __STDC_VERSION_TGMATH_H__ 202311L
#endif
#include <complex.h>

#define __tg(f, c, x) _Generic((x), float _Complex: c, default: f)(x)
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
#define fabs(x) __tg(fabs, cabs, x)
#define pow(x, y) _Generic((x) + (y), float _Complex: cpow, default: pow)((x), (y))

#endif
