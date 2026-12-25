/* <stdbit.h> (C23 7.18), written in C and compiled with the program: a function that is not called costs nothing.
   Each operation has a function for `unsigned char`, `unsigned short`, `unsigned int`, `unsigned long` and `unsigned long
   long` (suffixes _uc _us _ui _ul _ull), and a type-generic macro `stdc_<name>(x)` that picks one by the type of `x`.
   The counts are of the width of the type that is given, so the 8-bit and 16-bit forms do no 32-bit arithmetic. The 64-bit
   forms are built on the 32-bit ones, a half at a time. Bit-precise integers are not selected (their width is not that of
   the type they are held in). */
#ifndef _CPIC_STDBIT_H
#define _CPIC_STDBIT_H

#define __STDC_VERSION_STDBIT_H__ 202311L

#define __STDC_ENDIAN_LITTLE__ 1234
#define __STDC_ENDIAN_BIG__ 4321
#define __STDC_ENDIAN_NATIVE__ __STDC_ENDIAN_LITTLE__

/* The three counts everything else is made from, for a type T of W bits: the width of the value (0 for 0), the trailing
   zeros (W for 0) and the ones. */
#define _STDBIT_PRIM(S, T, W) \
    static unsigned int _stdbit_width_##S(T x) \
    { \
        unsigned int n = 0; \
        while (x) { \
            n++; \
            x >>= 1; \
        } \
        return n; \
    } \
    static unsigned int _stdbit_tz_##S(T x) \
    { \
        unsigned int n = 0; \
        if (!x) \
            return W; \
        while (!(x & 1)) { \
            n++; \
            x >>= 1; \
        } \
        return n; \
    } \
    static unsigned int _stdbit_ones_##S(T x) \
    { \
        unsigned int n = 0; \
        while (x) { \
            x &= x - 1; \
            n++; \
        } \
        return n; \
    }

_STDBIT_PRIM(uc, unsigned char, 8)
_STDBIT_PRIM(us, unsigned short, 16)
_STDBIT_PRIM(ui, unsigned int, 16)
_STDBIT_PRIM(ul, unsigned long, 32)

static unsigned int _stdbit_width_ull(unsigned long long x)
{
    unsigned long hi = (unsigned long)(x >> 32);
    return hi ? 32 + _stdbit_width_ul(hi) : _stdbit_width_ul((unsigned long)x);
}

static unsigned int _stdbit_tz_ull(unsigned long long x)
{
    unsigned long lo = (unsigned long)x;
    return lo ? _stdbit_tz_ul(lo) : 32 + _stdbit_tz_ul((unsigned long)(x >> 32));
}

static unsigned int _stdbit_ones_ull(unsigned long long x)
{
    return _stdbit_ones_ul((unsigned long)x) + _stdbit_ones_ul((unsigned long)(x >> 32));
}

#define _STDBIT_DERIVED(S, T, W) \
    static unsigned int stdc_leading_zeros_##S(T x) { return W - _stdbit_width_##S(x); } \
    static unsigned int stdc_leading_ones_##S(T x) { return W - _stdbit_width_##S((T) ~x); } \
    static unsigned int stdc_trailing_zeros_##S(T x) { return _stdbit_tz_##S(x); } \
    static unsigned int stdc_trailing_ones_##S(T x) { return _stdbit_tz_##S((T) ~x); } \
    static unsigned int stdc_first_leading_zero_##S(T x) \
    { \
        T y = (T) ~x; \
        return y ? W - _stdbit_width_##S(y) + 1 : 0; \
    } \
    static unsigned int stdc_first_leading_one_##S(T x) { return x ? W - _stdbit_width_##S(x) + 1 : 0; } \
    static unsigned int stdc_first_trailing_zero_##S(T x) \
    { \
        T y = (T) ~x; \
        return y ? _stdbit_tz_##S(y) + 1 : 0; \
    } \
    static unsigned int stdc_first_trailing_one_##S(T x) { return x ? _stdbit_tz_##S(x) + 1 : 0; } \
    static unsigned int stdc_count_zeros_##S(T x) { return W - _stdbit_ones_##S(x); } \
    static unsigned int stdc_count_ones_##S(T x) { return _stdbit_ones_##S(x); } \
    static _Bool stdc_has_single_bit_##S(T x) { return x && !(x & (T)(x - 1)); } \
    static unsigned int stdc_bit_width_##S(T x) { return _stdbit_width_##S(x); } \
    static T stdc_bit_floor_##S(T x) { return x ? (T)((T)1 << (_stdbit_width_##S(x) - 1)) : (T)0; } \
    static T stdc_bit_ceil_##S(T x) { return x <= 1 ? (T)1 : (T)((T)1 << _stdbit_width_##S((T)(x - 1))); }

_STDBIT_DERIVED(uc, unsigned char, 8)
_STDBIT_DERIVED(us, unsigned short, 16)
_STDBIT_DERIVED(ui, unsigned int, 16)
_STDBIT_DERIVED(ul, unsigned long, 32)
_STDBIT_DERIVED(ull, unsigned long long, 64)

#define _STDBIT_GENERIC(name, x) \
    _Generic((x), \
        unsigned char: stdc_##name##_uc, \
        unsigned short: stdc_##name##_us, \
        unsigned int: stdc_##name##_ui, \
        unsigned long: stdc_##name##_ul, \
        unsigned long long: stdc_##name##_ull)(x)

#define stdc_leading_zeros(x) _STDBIT_GENERIC(leading_zeros, x)
#define stdc_leading_ones(x) _STDBIT_GENERIC(leading_ones, x)
#define stdc_trailing_zeros(x) _STDBIT_GENERIC(trailing_zeros, x)
#define stdc_trailing_ones(x) _STDBIT_GENERIC(trailing_ones, x)
#define stdc_first_leading_zero(x) _STDBIT_GENERIC(first_leading_zero, x)
#define stdc_first_leading_one(x) _STDBIT_GENERIC(first_leading_one, x)
#define stdc_first_trailing_zero(x) _STDBIT_GENERIC(first_trailing_zero, x)
#define stdc_first_trailing_one(x) _STDBIT_GENERIC(first_trailing_one, x)
#define stdc_count_zeros(x) _STDBIT_GENERIC(count_zeros, x)
#define stdc_count_ones(x) _STDBIT_GENERIC(count_ones, x)
#define stdc_has_single_bit(x) _STDBIT_GENERIC(has_single_bit, x)
#define stdc_bit_width(x) _STDBIT_GENERIC(bit_width, x)
#define stdc_bit_floor(x) _STDBIT_GENERIC(bit_floor, x)
#define stdc_bit_ceil(x) _STDBIT_GENERIC(bit_ceil, x)

#endif
