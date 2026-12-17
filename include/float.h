/* <float.h> (C99 5.2.4.2.2, C11 5.2.4.2.2): the characteristics of the floating types. `float`, `double` and `long double`
   are all IEEE 754 single precision (DIALECT.md), so the DBL_ and LDBL_ values are the FLT_ ones. Arithmetic rounds to
   nearest, ties to even, at the precision of the type, and has no subnormal numbers: a result too small for a normal number is
   zero. So the smallest positive value, FLT_TRUE_MIN, is FLT_MIN.

   The standard asks a little more of `double` than single precision gives (DBL_DIG of at least 10, DBL_EPSILON of at most
   1E-9): this target's `double` is single precision, as the target's own compiler makes it. */
#ifndef _CPIC_FLOAT_LIMITS_H
#define _CPIC_FLOAT_LIMITS_H
#if __STDC_VERSION__ >= 202311L
#define __STDC_VERSION_FLOAT_H__ 202311L
#endif

#define FLT_ROUNDS 1
#define FLT_EVAL_METHOD 0
#define FLT_RADIX 2
#define DECIMAL_DIG 9

#define FLT_MANT_DIG 24
#define FLT_DIG 6
#define FLT_MIN_EXP (-125)
#define FLT_MIN_10_EXP (-37)
#define FLT_MAX_EXP 128
#define FLT_MAX_10_EXP 38
#define FLT_MAX 3.40282346638528859812e+38F
#define FLT_EPSILON 1.1920928955078125e-07F
#define FLT_MIN 1.17549435082228750797e-38F

#define DBL_MANT_DIG FLT_MANT_DIG
#define DBL_DIG FLT_DIG
#define DBL_MIN_EXP FLT_MIN_EXP
#define DBL_MIN_10_EXP FLT_MIN_10_EXP
#define DBL_MAX_EXP FLT_MAX_EXP
#define DBL_MAX_10_EXP FLT_MAX_10_EXP
#define DBL_MAX 3.40282346638528859812e+38
#define DBL_EPSILON 1.1920928955078125e-07
#define DBL_MIN 1.17549435082228750797e-38

#define LDBL_MANT_DIG FLT_MANT_DIG
#define LDBL_DIG FLT_DIG
#define LDBL_MIN_EXP FLT_MIN_EXP
#define LDBL_MIN_10_EXP FLT_MIN_10_EXP
#define LDBL_MAX_EXP FLT_MAX_EXP
#define LDBL_MAX_10_EXP FLT_MAX_10_EXP
#define LDBL_MAX 3.40282346638528859812e+38L
#define LDBL_EPSILON 1.1920928955078125e-07L
#define LDBL_MIN 1.17549435082228750797e-38L

#if __STDC_VERSION__ >= 201112L
#define FLT_DECIMAL_DIG 9
#define DBL_DECIMAL_DIG 9
#define LDBL_DECIMAL_DIG 9
#define FLT_HAS_SUBNORM 0
#define DBL_HAS_SUBNORM 0
#define LDBL_HAS_SUBNORM 0
#define FLT_TRUE_MIN FLT_MIN
#define DBL_TRUE_MIN DBL_MIN
#define LDBL_TRUE_MIN LDBL_MIN
#endif

#if __STDC_VERSION__ >= 202311L
/* C23 5.2.4.2.2. With no subnormal numbers the largest normal number is the largest number. The format is IEC 60559 binary32,
   but the arithmetic is not all of it (no subnormal results), so the _IS_IEC_60559 macros say 0; no signalling NaN is
   supported, so the _SNAN macros stay undefined. */
#define FLT_NORM_MAX FLT_MAX
#define DBL_NORM_MAX DBL_MAX
#define LDBL_NORM_MAX LDBL_MAX
#define FLT_IS_IEC_60559 0
#define DBL_IS_IEC_60559 0
#define LDBL_IS_IEC_60559 0
#endif

#endif
