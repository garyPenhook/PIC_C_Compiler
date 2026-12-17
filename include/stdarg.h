/* <stdarg.h> (C99 7.15): variable arguments (ADR 0006). A call of a variadic function stores its variable arguments, after
   the default promotions, one after the other in a hidden area of the function; a `va_list` points into that area.

   va_start(ap, last)  points ap at the first variable argument; `last` names the last parameter before the `...`.
   va_arg(ap, T)       the next argument, of type T, which is a type an argument has after the promotions: `int` for a
                       `char`, `short` or `_Bool` argument, `double` (here the same as `float`) for a `float` one.
   va_copy(dst, src)   dst continues from where src is.
   va_end(ap)          nothing is left to do; written for portability. */
#ifndef _CPIC_STDARG_H
#define _CPIC_STDARG_H
#if __STDC_VERSION__ >= 202311L
#define __STDC_VERSION_STDARG_H__ 202311L
#endif
typedef unsigned char *va_list;
#if __STDC_VERSION__ >= 202311L
/* C23: the second argument is not needed, and is not used if given (7.16.1.4) */
#define va_start(ap, ...) ((void)((ap) = __builtin_va_start(__VA_ARGS__)))
#else
#define va_start(ap, last) ((void)((ap) = __builtin_va_start(last)))
#endif
#define va_arg(ap, T) (*__builtin_va_arg(&(ap), (T *)0))
#define va_end(ap) ((void)(ap))
#define va_copy(dst, src) ((void)((dst) = (src)))
#define __va_copy(dst, src) va_copy(dst, src)
#endif
