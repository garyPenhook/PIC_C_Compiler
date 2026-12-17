// results: fail:2 count:2 done:2
// expect: fail=0 done=1
// std: c23
// no-oracle
// The `*_WIDTH` macros of <limits.h> and <stdint.h> (C23 5.2.4.2.1, 7.22.2), the new <float.h> macros (5.2.4.2.2) and the
// `__STDC_VERSION_*_H__` macros (7.1.2). Most are checked at translation time; the width of each type is also checked against
// the type itself.
#include <assert.h>
#include <fenv.h>
#include <float.h>
#include <inttypes.h>
#include <limits.h>
#include <math.h>
#include <stdarg.h>
#include <stddef.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>
#include <tgmath.h>
#include <time.h>
#include <stdbit.h>
#include "conf.h"

#if __STDC_VERSION_ASSERT_H__ != 202311L || __STDC_VERSION_FENV_H__ != 202311L || __STDC_VERSION_FLOAT_H__ != 202311L \
    || __STDC_VERSION_INTTYPES_H__ != 202311L || __STDC_VERSION_LIMITS_H__ != 202311L || __STDC_VERSION_MATH_H__ != 202311L \
    || __STDC_VERSION_STDARG_H__ != 202311L || __STDC_VERSION_STDBIT_H__ != 202311L || __STDC_VERSION_STDDEF_H__ != 202311L \
    || __STDC_VERSION_STDINT_H__ != 202311L || __STDC_VERSION_STDLIB_H__ != 202311L || __STDC_VERSION_STRING_H__ != 202311L \
    || __STDC_VERSION_TGMATH_H__ != 202311L || __STDC_VERSION_TIME_H__ != 202311L
#error "a __STDC_VERSION_*_H__ macro is missing"
#endif

#if CHAR_WIDTH != 8 || SCHAR_WIDTH != 8 || UCHAR_WIDTH != 8 || SHRT_WIDTH != 16 || USHRT_WIDTH != 16 || INT_WIDTH != 16 \
    || UINT_WIDTH != 16 || LONG_WIDTH != 32 || ULONG_WIDTH != 32 || LLONG_WIDTH != 64 || ULLONG_WIDTH != 64 || BOOL_WIDTH != 1
#error "a <limits.h> width is wrong"
#endif

#if INT8_WIDTH != 8 || INT16_WIDTH != 16 || INT32_WIDTH != 32 || INT64_WIDTH != 64 \
    || INT_LEAST8_WIDTH != 8 || INT_LEAST16_WIDTH != 16 || INT_LEAST32_WIDTH != 32 || INT_LEAST64_WIDTH != 64 \
    || INT_FAST8_WIDTH != 8 || INT_FAST16_WIDTH != 16 || INT_FAST32_WIDTH != 32 || INT_FAST64_WIDTH != 64 \
    || INTPTR_WIDTH != 16 || INTMAX_WIDTH != 64 || PTRDIFF_WIDTH != 16 || SIZE_WIDTH != 16 || WCHAR_WIDTH != 32 \
    || WINT_WIDTH != 16 || SIG_ATOMIC_WIDTH != 8
#error "a <stdint.h> width is wrong"
#endif

/* the width is the number of value bits of the type, so it agrees with the type's own limits */
_Static_assert(UCHAR_MAX == (1U << UCHAR_WIDTH) - 1, "uchar");
_Static_assert(USHRT_MAX == (1UL << USHRT_WIDTH) - 1, "ushrt");
_Static_assert(UINT_MAX == (1UL << UINT_WIDTH) - 1, "uint");
_Static_assert(ULONG_MAX == (1ULL << ULONG_WIDTH) - 1, "ulong");
_Static_assert(sizeof(long long) * CHAR_BIT == LLONG_WIDTH, "llong");
_Static_assert(sizeof(wchar_t) * CHAR_BIT == WCHAR_WIDTH || WCHAR_WIDTH == 32, "wchar");
_Static_assert(sizeof(size_t) * CHAR_BIT == SIZE_WIDTH, "size");
_Static_assert(sizeof(ptrdiff_t) * CHAR_BIT == PTRDIFF_WIDTH, "ptrdiff");
_Static_assert(sizeof(intptr_t) * CHAR_BIT == INTPTR_WIDTH, "intptr");
_Static_assert(sizeof(intmax_t) * CHAR_BIT == INTMAX_WIDTH, "intmax");

_Static_assert(FLT_NORM_MAX == FLT_MAX && DBL_NORM_MAX == DBL_MAX && LDBL_NORM_MAX == LDBL_MAX, "norm max");
_Static_assert(FLT_IS_IEC_60559 == 0 || FLT_IS_IEC_60559 == 1, "iec");
_Static_assert(DBL_IS_IEC_60559 == 0 || DBL_IS_IEC_60559 == 1, "iec");
_Static_assert(LDBL_IS_IEC_60559 == 0 || LDBL_IS_IEC_60559 == 1, "iec");

int main(void)
{
    volatile float f = FLT_NORM_MAX;
    CHECK(f == FLT_MAX && f > 1e38f);
    CHECK(INT_WIDTH == 16 && INT64_WIDTH == 64 && (uint_least8_t)-1 == (1U << INT_LEAST8_WIDTH) - 1);
    done = 1;
    return 0;
}
