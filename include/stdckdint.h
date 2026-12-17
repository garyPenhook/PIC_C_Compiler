/* <stdckdint.h> (C23 7.20): checked integer arithmetic. `ckd_add(&r, a, b)`, `ckd_sub` and `ckd_mul` store the exact result
   of the operation, wrapped to the type of *r, and say whether the exact result did not fit.

   No compiler builtin: the operands are turned into a sign and a magnitude in the narrowest of three unsigned types that holds
   every operand and the result (16, 32 or 64 bits), picked by the sizes of the three types, and the helper checks the exact
   result against the range of the result type. Each argument is evaluated once. The helpers are static, so a program that does
   not call one pays nothing, and one that uses only `int` and `char` never has the 64-bit routines in it. The result is
   stored byte by byte, least significant first, which is the byte order of every target. Needs -std=c23 (typeof). */
#ifndef _CPIC_STDCKDINT_H
#define _CPIC_STDCKDINT_H
#if __STDC_VERSION__ >= 202311L
#define __STDC_VERSION_STDCKDINT_H__ 202311L

/* op: 0 add, 1 subtract, 2 multiply. au, bu, ru: the operand or result type is unsigned. rn: bytes of the result type. */
#define _CKD_TIER(S, M, W) \
    static bool _ckd_##S(unsigned char op, void *r, unsigned char rn, unsigned char ru, M a, unsigned char au, M b, \
                         unsigned char bu) \
    { \
        unsigned char sa = !au && (a >> (W - 1)), sb = !bu && (b >> (W - 1)), sr, i, bits = (unsigned char)(rn * 8); \
        M ma = sa ? (M)(0 - a) : a, mb = sb ? (M)(0 - b) : b, mr, w, lim, full; \
        bool ovf = false; \
        w = op == 2 ? (M)(a * b) : op == 0 ? (M)(a + b) : (M)(a - b); \
        if (op == 1 && mb) \
            sb = !sb; \
        if (op == 2) { \
            sr = sa != sb; \
            if (ma && mb > (M)~(M)0 / ma) { \
                ovf = true; \
                mr = 0; \
            } else \
                mr = (M)(ma * mb); \
        } else if (sa == sb) { \
            sr = sa; \
            mr = (M)(ma + mb); \
            ovf = mr < ma; \
        } else if (ma >= mb) { \
            sr = sa; \
            mr = (M)(ma - mb); \
        } else { \
            sr = sb; \
            mr = (M)(mb - ma); \
        } \
        full = bits >= W ? (M)~(M)0 : (M)(((M)1 << bits) - 1); \
        if (!mr) \
            lim = full; \
        else if (sr) \
            lim = ru ? 0 : (M)((M)1 << (bits - 1)); \
        else \
            lim = ru ? full : (M)(((M)1 << (bits - 1)) - 1); \
        if (mr > lim) \
            ovf = true; \
        for (i = 0; i < rn; i++) { \
            ((unsigned char *)r)[i] = (unsigned char)w; \
            w = (M)(w >> 8); \
        } \
        return ovf; \
    }

_CKD_TIER(16, unsigned int, 16)
_CKD_TIER(32, unsigned long, 32)
_CKD_TIER(64, unsigned long long, 64)

#define _CKD_MAX(x, y) ((x) > (y) ? (x) : (y))
#define _CKD_BYTES(r, a, b) _CKD_MAX(_CKD_MAX(sizeof(a), sizeof(b)), sizeof(*(r)))
#define _CKD(op, r, a, b) \
    _Generic((char (*)[1 + (_CKD_BYTES(r, a, b) > 2) + (_CKD_BYTES(r, a, b) > 4)])0, \
             char (*)[1]: _ckd_16, char (*)[2]: _ckd_32, default: _ckd_64)( \
        op, (r), sizeof(*(r)), (typeof(*(r)))-1 > 0, (a), (typeof(a))-1 > 0, (b), (typeof(b))-1 > 0)

#define ckd_add(r, a, b) _CKD(0, r, a, b)
#define ckd_sub(r, a, b) _CKD(1, r, a, b)
#define ckd_mul(r, a, b) _CKD(2, r, a, b)
#else
#error "<stdckdint.h> needs -std=c23"
#endif
#endif
