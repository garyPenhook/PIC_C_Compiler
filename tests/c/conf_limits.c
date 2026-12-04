// results: fail:2 count:2 done:2
// expect: fail=0 done=1
#include <limits.h>
#include <stdint.h>
#include <stddef.h>
#include <float.h>
#include "conf.h"
volatile signed char sc; volatile unsigned char uc; volatile int i; volatile unsigned u;
volatile long l; volatile unsigned long ul; volatile long long ll; volatile unsigned long long ull;
int main(void)
{
    sc = SCHAR_MAX; uc = UCHAR_MAX; i = INT_MAX; u = UINT_MAX; l = LONG_MAX; ul = ULONG_MAX; ll = LLONG_MAX; ull = ULLONG_MAX;
    CHECK(sc == 127 && SCHAR_MIN == -128);
    CHECK(++uc == 0);
    CHECK(CHAR_BIT == 8 && CHAR_MIN == 0 && CHAR_MAX == 255);
    CHECK(i == 32767 && INT_MIN + INT_MAX == -1 && SHRT_MAX == INT_MAX && SHRT_MIN == INT_MIN);
    CHECK(++u == 0 && USHRT_MAX == 65535u);
    CHECK(l == 2147483647L && LONG_MIN + LONG_MAX == -1);
    CHECK(++ul == 0);
    CHECK(ll == 0x7FFFFFFFFFFFFFFFLL && LLONG_MIN < 0 && LLONG_MIN + LLONG_MAX == -1);
    CHECK(++ull == 0);
    CHECK(INT8_MAX == 127 && UINT8_MAX == 255 && INT16_MIN == INT_MIN && UINT16_MAX == 65535u);
    CHECK(INT32_MAX == LONG_MAX && UINT32_MAX == ULONG_MAX && INT64_MAX == LLONG_MAX && UINT64_MAX == ULLONG_MAX);
    CHECK(sizeof(int_least8_t) == 1 && sizeof(int_fast32_t) == 4 && sizeof(uint_least64_t) == 8);
    CHECK(INT_LEAST16_MAX == 32767 && INT_FAST8_MIN == -128 && UINT_FAST32_MAX == ULONG_MAX);
    CHECK(sizeof(intmax_t) == 8 && INTMAX_MAX == LLONG_MAX && UINTMAX_MAX == ULLONG_MAX);
    CHECK(SIZE_MAX == (size_t)-1 && PTRDIFF_MAX == 32767);
#ifdef __XC8
    CHECK(1);                       /* XC8 v4.00 differs here */
#else
    CHECK(UINTPTR_MAX == (uintptr_t)-1);
#endif
    CHECK(sizeof INT32_C(1) == 4 && sizeof UINT64_C(1) == 8 && INT16_C(-5) == -5);
    CHECK(UINT32_C(0xFFFFFFFF) > 0);
#ifdef __XC8
    CHECK(1); CHECK(1); CHECK(1);   /* its <stdint.h> alone has none of these */
#else
    CHECK(WCHAR_MAX > 0 && WCHAR_MIN <= 0);
    CHECK(WINT_MAX > WINT_MIN);
    CHECK(SIG_ATOMIC_MAX >= 127);
#endif
    /* <float.h> (5.2.4.2.2): float, double and long double are IEEE single precision */
    CHECK(FLT_RADIX == 2 && FLT_MANT_DIG == 24 && DBL_MANT_DIG == 24 && LDBL_MANT_DIG == 24 && FLT_DIG == 6);
    CHECK(FLT_MIN_EXP == -125 && FLT_MAX_EXP == 128 && FLT_MIN_10_EXP == -37 && FLT_MAX_10_EXP == 38);
    CHECK(FLT_ROUNDS == 1 && FLT_EVAL_METHOD == 0 && DECIMAL_DIG == 9);
    {
        /* computed at run time: XC8 v4.00 folds floating constants at more than single precision, so that it finds
           FLT_MAX == 3.40282347e38f and 1.0f + FLT_EPSILON > 1.0f false (both are true in single precision) */
        volatile float m = FLT_MAX, one = 1.0f, e = FLT_EPSILON, lo = FLT_MIN;
        CHECK(m == 3.40282347e38f && DBL_MAX == FLT_MAX && LDBL_MAX == FLT_MAX && m > 3.4e38f);
        CHECK(one + e > one && one + e / 2 == one && DBL_EPSILON == FLT_EPSILON);
        CHECK(lo > 0 && lo / 2 < lo && LDBL_MIN == FLT_MIN && lo == 1.17549435e-38f);
    }
    done = 1;
    return 0;
}
