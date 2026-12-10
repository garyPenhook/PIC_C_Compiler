/* The accuracy of include/math.h, measured on the host. tests/mathlib.rs copies the header beside this file as
   cpic_math.h, with its 32-bit type made `uint32_t` and its functions renamed `m_...`, and compiles it with single
   precision constants and no contraction, so that the same operations are done as on the part (where there are no
   subnormal numbers: the host flushes them too). The reference is the host's double precision libm.

   Usage: math_host STRIDE PAIRS. Every STRIDE-th bit pattern goes into each function of one argument, and PAIRS random
   pairs and triples into the others, beside a list of special values. One line per function:
   name, the largest error in units of the last place of the reference, and the arguments where it is. */
#include <math.h>
#include <float.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <xmmintrin.h>
#include <pmmintrin.h>

#include "rename.h"
#include "cpic_math.h"
#include "unrename.h"

static float bitf(uint32_t u) { float f; memcpy(&f, &u, 4); return f; }
static uint32_t fbit(float f) { uint32_t u; memcpy(&u, &f, 4); return u; }

/* the error of `got` against `ref` in units of the last place of a float near `ref`; 1e9 for the wrong kind */
static double ulps(float got, double ref)
{
    if (ref == 0 && got == 0 && !signbit(ref) != !signbit(got))
        return 1e9;
    if (isnan(ref))
        return isnan(got) ? 0 : 1e9;
    if (isnan(got))
        return 1e9;
    if (fabs(ref) >= (double)FLT_MAX + 0x1p103)
        return isinf(got) && (got > 0) == (ref > 0) ? 0 : 1e9;
    if (isinf(got))
        return fabs(ref) > FLT_MAX && (got > 0) == (ref > 0) ? 0 : 1e9;
    if (fabs(ref) < FLT_MIN) {
        /* too small for a normal number: zero, or the smallest normal number when it rounds there */
        if (got == 0)
            return 0;
        return fabs((double)got - ref) / 0x1p-149;
    }
    int e;
    frexp(ref, &e);
    return fabs((double)got - ref) / ldexp(1.0, e - 24);
}

struct worst { double err; uint32_t a, b, c; };

static void note(struct worst *w, double err, uint32_t a, uint32_t b, uint32_t c)
{
    if (err > w->err) {
        w->err = err; w->a = a; w->b = b; w->c = c;
    }
}

static void report(const char *name, struct worst w)
{
    printf("%s %.4f %08X %08X %08X\n", name, w.err, w.a, w.b, w.c);
    fflush(stdout);
}

static const uint32_t special[] = {
    0x00000000, 0x80000000, 0x00800000, 0x80800000, 0x33800000, 0x39800000, 0x3F000000, 0xBF000000, 0x3F400000,
    0x3F490FDA, 0x3F490FDB, 0x3F7FFFFF, 0x3F800000, 0xBF800000, 0x3F800001, 0x3FC00000, 0x3FC90FDB, 0x40000000,
    0xC0000000, 0x40200000, 0x40400000, 0xC0400000, 0x40490FDB, 0x40C90FDB, 0x41000000, 0x42B00000, 0x42B17218,
    0x42B17217, 0x420C245A, 0xC2AEAC50, 0x42FE0000, 0x43000000, 0xC2FC0000, 0x4B000000, 0x4B800000, 0x5F000000, 0x7F000000,
    0x7F7FFFFF, 0xFF7FFFFF, 0x7F800000, 0xFF800000, 0x7FC00000,
};
#define NSPECIAL (sizeof special / sizeof special[0])

static uint64_t state = 0x9E3779B97F4A7C15ull;
static uint32_t rnd32(void)
{
    state ^= state << 13; state ^= state >> 7; state ^= state << 17;
    return (uint32_t)(state >> 11);
}

/* an operand: any pattern, a number of moderate size, or a small whole number or half */
static uint32_t operand(void)
{
    uint32_t r = rnd32();
    switch (r & 3) {
    case 0: return rnd32();
    case 1: return (rnd32() & 0x807FFFFF) | ((110 + rnd32() % 36) << 23);
    case 2: return fbit((float)((int)(rnd32() % 81) - 40) * 0.5f);
    default: return (rnd32() & 0x807FFFFF) | ((124 + rnd32() % 8) << 23);
    }
}

static double lg_ref(double x) { int s; return lgamma_r(x, &s); }
/* the poles and the negative whole numbers as the header defines them */
static double tg_ref(double x)
{
    if (x == -INFINITY) return NAN;
    if (x < 0 && x == floor(x)) return NAN;
    return tgamma(x);
}
static double lg_fix(double x) { return x < 0 && x == floor(x) ? INFINITY : lg_ref(x); }

/* left of -2, where lgamma crosses zero again and again, the error is measured against 1 rather than the result */
static double lg_ulps(float x, float got)
{
    double ref = lg_fix((double)x);
    if (x < -2 && isfinite(ref) && fabs(ref) < 1)
        return fabs((double)got - ref) / 0x1p-24;
    return ulps(got, ref);
}

#define UNARY(name, fn, ref)                                                                  \
    do {                                                                                      \
        struct worst w = {0};                                                                 \
        for (size_t i = 0; i < NSPECIAL; i++) {                                               \
            float x = bitf(special[i]);                                                       \
            note(&w, ulps(fn(x), ref((double)x)), special[i], 0, 0);                          \
        }                                                                                     \
        for (uint64_t u = 0; u <= 0xFFFFFFFFull; u += stride) {                               \
            float x = bitf((uint32_t)u);                                                      \
            note(&w, ulps(fn(x), ref((double)x)), (uint32_t)u, 0, 0);                         \
        }                                                                                     \
        report(name, w);                                                                      \
    } while (0)

#define LGAMMA                                                                                \
    do {                                                                                      \
        struct worst w = {0};                                                                 \
        for (size_t i = 0; i < NSPECIAL; i++)                                                 \
            note(&w, lg_ulps(bitf(special[i]), m_lgamma(bitf(special[i]))), special[i], 0, 0); \
        for (uint64_t u = 0; u <= 0xFFFFFFFFull; u += stride)                                 \
            note(&w, lg_ulps(bitf((uint32_t)u), m_lgamma(bitf((uint32_t)u))), (uint32_t)u, 0, 0); \
        report("lgamma", w);                                                                  \
    } while (0)

#define BINARY(name, fn, ref)                                                                 \
    do {                                                                                      \
        struct worst w = {0};                                                                 \
        for (uint64_t i = 0; i < pairs + NSPECIAL * NSPECIAL; i++) {                          \
            uint32_t a = i < NSPECIAL * NSPECIAL ? special[i / NSPECIAL] : operand();         \
            uint32_t b = i < NSPECIAL * NSPECIAL ? special[i % NSPECIAL] : operand();         \
            float x = bitf(a), y = bitf(b);                                                   \
            x = x == 0 ? bitf(a & 0x80000000u) : x;                                           \
            y = y == 0 ? bitf(b & 0x80000000u) : y;                                           \
            note(&w, ulps(fn(x, y), ref((double)x, (double)y)), a, b, 0);                     \
        }                                                                                     \
        report(name, w);                                                                      \
    } while (0)

/* the fused multiply and add of the host rounds once to double; rounding that to float can differ in the last bit only
   when the double is exactly between two floats, so ask the host's float fma, which is exact */
static double fma_ref(double a, double b, double c) { return (double)fmaf((float)a, (float)b, (float)c); }
/* of the two zeros C lets fmax and fmin return either; the header takes +0 as the larger */
static double max_ref(double a, double b) { return a == 0 && b == 0 ? (signbit(a) ? b : a) : fmax(a, b); }
static double min_ref(double a, double b) { return a == 0 && b == 0 ? (signbit(a) ? a : b) : fmin(a, b); }
static double next_ref(double a, double b)
{
    float x = (float)a, y = (float)b;
    if (isnan(x) || isnan(y)) return NAN;
    if (x == y) return y;
    if (x == 0) return copysignf(FLT_MIN, y);
    float r = nextafterf(x, y);
    return fabsf(r) < FLT_MIN ? copysignf(0, r) : r;
}

/* The results of single calls, for the simulator test: lines of `name a b c` in hexadecimal on the input, the bits of
   each result on the output. The names with a suffix give the second result of a function. */
static uint32_t eval(const char *n, uint32_t a, uint32_t b, uint32_t c)
{
    float x = bitf(a), y = bitf(b), z = bitf(c), w;
    int e;
#define E1(f) if (!strcmp(n, #f)) return fbit(m_##f(x))
#define E2(f) if (!strcmp(n, #f)) return fbit(m_##f(x, y))
#define EI(f) if (!strcmp(n, #f)) return (uint32_t)m_##f(x)
    E1(sin); E1(cos); E1(tan); E1(asin); E1(acos); E1(atan); E1(sinh); E1(cosh); E1(tanh); E1(asinh); E1(acosh);
    E1(atanh); E1(exp); E1(exp2); E1(expm1); E1(log); E1(log2); E1(log10); E1(log1p); E1(sqrt); E1(cbrt); E1(erf);
    E1(erfc); E1(tgamma); E1(lgamma); E1(trunc); E1(floor); E1(ceil); E1(round); E1(rint); E1(nearbyint); E1(logb);
    E1(fabs);
    E2(pow); E2(atan2); E2(hypot); E2(fmod); E2(remainder); E2(fdim); E2(fmax); E2(fmin); E2(copysign);
    E2(nextafter);
    EI(ilogb); EI(lrint); EI(lround); EI(llrint); EI(llround);
#define EC(f) if (!strcmp(n, #f)) return (uint32_t)__m_##f(x)
    EC(fpclassify); EC(isnan); EC(isinf); EC(isfinite); EC(isnormal); EC(signbit);
    if (!strcmp(n, "fma")) return fbit(m_fma(x, y, z));
    if (!strcmp(n, "scalbn")) return fbit(m_scalbn(x, (int)b));
    if (!strcmp(n, "ldexp")) return fbit(m_ldexp(x, (int)b));
    if (!strcmp(n, "frexp")) return fbit(m_frexp(x, &e));
    if (!strcmp(n, "frexp_e")) { m_frexp(x, &e); return (uint32_t)e; }
    if (!strcmp(n, "modf")) return fbit(m_modf(x, &w));
    if (!strcmp(n, "modf_i")) { m_modf(x, &w); return fbit(w); }
    if (!strcmp(n, "remquo")) return fbit(m_remquo(x, y, &e));
    if (!strcmp(n, "remquo_q")) { m_remquo(x, y, &e); return (uint32_t)e; }
    fprintf(stderr, "no such function: %s\n", n);
    exit(2);
}

int main(int argc, char **argv)
{
    if (argc > 1 && !strcmp(argv[1], "eval")) {
        char n[32];
        uint32_t a, b, c;
        _MM_SET_FLUSH_ZERO_MODE(_MM_FLUSH_ZERO_ON);
        _MM_SET_DENORMALS_ZERO_MODE(_MM_DENORMALS_ZERO_ON);
        while (scanf("%31s %x %x %x", n, &a, &b, &c) == 4)
            printf("%08X\n", eval(n, a, b, c));
        return 0;
    }
    uint64_t stride = argc > 1 ? strtoull(argv[1], 0, 0) : 65521;
    uint64_t pairs = argc > 2 ? strtoull(argv[2], 0, 0) : 200000;
    const char *only = argc > 3 ? argv[3] : "";
    _MM_SET_FLUSH_ZERO_MODE(_MM_FLUSH_ZERO_ON);
    _MM_SET_DENORMALS_ZERO_MODE(_MM_DENORMALS_ZERO_ON);
#define WANT(n) (!*only || !strcmp(only, n))
#define U(n, ref) if (WANT(#n)) UNARY(#n, m_##n, ref)
#define B(n, ref) if (WANT(#n)) BINARY(#n, m_##n, ref)
    U(sin, sin); U(cos, cos); U(tan, tan); U(asin, asin); U(acos, acos); U(atan, atan);
    U(sinh, sinh); U(cosh, cosh); U(tanh, tanh); U(asinh, asinh); U(acosh, acosh); U(atanh, atanh);
    U(exp, exp); U(exp2, exp2); U(expm1, expm1); U(log, log); U(log2, log2); U(log10, log10); U(log1p, log1p);
    U(sqrt, sqrt); U(cbrt, cbrt); U(erf, erf); U(erfc, erfc); U(tgamma, tg_ref); if (WANT("lgamma")) LGAMMA;
    U(trunc, trunc); U(floor, floor); U(ceil, ceil); U(round, round); U(rint, rint); U(logb, logb);
    B(pow, pow); B(atan2, atan2); B(hypot, hypot); B(fmod, fmod); B(remainder, remainder); B(fdim, fdim);
    B(fmax, max_ref); B(fmin, min_ref); B(copysign, copysign); B(nextafter, next_ref);
    if (WANT("fma")) {
        struct worst w = {0};
        for (uint64_t i = 0; i < pairs * 4; i++) {
            uint32_t a = operand(), b = operand(), c = operand();
            float x = bitf(a), y = bitf(b), z = bitf(c);
            if ((i & 7) == 0) {          /* nearly cancelling */
                z = -(x * y);
                c = fbit(z) + (rnd32() % 3);
                z = bitf(c);
            }
            if (x == 0) x = 0; if (y == 0) y = 0; if (z == 0) z = 0;
            double ref = fma_ref(x, y, z);
            float got = m_fma(x, y, z);
            double e = ulps(got, ref);
            if (isfinite(ref) && fabs(ref) < FLT_MIN) e = fabs(got) <= FLT_MIN ? 0 : e;
            note(&w, e, a, b, c);
        }
        report("fma", w);
    }
    if (WANT("parts")) {                 /* frexp, modf, ilogb, scalbn, remquo, lrint, lround */
        struct worst w = {0};
        for (uint64_t u = 0; u <= 0xFFFFFFFFull; u += stride) {
            float x = bitf((uint32_t)u), y = bitf(operand());
            /* no subnormal numbers: skipped by their bits, since the host reads them as zero */
            if (!(fbit(x) & 0x7F800000u) && (fbit(x) & 0x7FFFFF)) continue;
            if (!(fbit(y) & 0x7F800000u) && (fbit(y) & 0x7FFFFF)) continue;
            int e1 = 0, e2 = 0, q1 = 0, q2 = 0;
            float p, q;
            if (isfinite(x)) {
                float f1 = m_frexp(x, &e1), f2 = frexpf(x, &e2);
                note(&w, fbit(f1) != fbit(f2) || e1 != e2, (uint32_t)u, 0, 1);
                float m1 = m_modf(x, &p), m2 = modff(x, &q);
                note(&w, fbit(m1) != fbit(m2) || fbit(p) != fbit(q), (uint32_t)u, 0, 2);
                if (x != 0)
                    note(&w, m_ilogb(x) != ilogbf(x), (uint32_t)u, 0, 3);
                int n = (int)(rnd32() % 600) - 300;
                float s = scalbnf(x, n);
                if (fabsf(s) >= FLT_MIN || s == 0)
                    note(&w, fabsf(s) > FLT_MIN && fbit(m_scalbn(x, n)) != fbit(s), (uint32_t)u, (uint32_t)n, 4);
                if (isfinite(y) && y != 0) {
                    float r1 = m_remquo(x, y, &q1), r2 = remquof(x, y, &q2);
                    /* a zero of either sign for a zero: the host's flushed remainder can lose the sign */
                    if (fbit(r2) & 0x7F800000u)
                        note(&w, fbit(r1) != fbit(r2) || q1 % 8 != q2 % 8, (uint32_t)u, fbit(y), 5);
                    else if (!(fbit(r2) & 0x7FFFFF))
                        note(&w, (fbit(r1) & 0x7FFFFFFFu) != 0, (uint32_t)u, fbit(y), 5);
                }
            }
            if (fabsf(x) < 2e9f) {
                note(&w, m_lrint(x) != lrintf(x), (uint32_t)u, 0, 6);
                note(&w, m_lround(x) != lroundf(x), (uint32_t)u, 0, 7);
            }
            if (fabsf(x) < 9e18f) {
                note(&w, m_llrint(x) != llrintf(x), (uint32_t)u, 0, 8);
                note(&w, m_llround(x) != llroundf(x), (uint32_t)u, 0, 9);
            }
        }
        report("parts", w);
    }
    return 0;
}
