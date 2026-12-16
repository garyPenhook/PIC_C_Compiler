// results: fail:2 count:2 done:2
// expect: fail=0 done=1
// no-oracle
// `_Complex`: the operators, conversions, the places one is stored and passed, and constants.
#include <complex.h>
#include <stdarg.h>
#include "conf.h"

static int is(float _Complex z, float re, float im)
{
    return fabsf(crealf(z) - re) <= 1e-4f && fabsf(cimagf(z) - im) <= 1e-4f;
}

static float _Complex k = 1.0f + 2.0f * I;
static const float _Complex table[3] = { I, 3.0f, -I / 2.0f };
static struct { char c; double complex z; } box = { 'x', CMPLX(5.0f, -6.0f) };
_Static_assert(sizeof(float complex) == 8 && sizeof(long double complex) == 8, "");

static float complex twice(float complex z) { return z * 2; }
static float complex sum(int n, ...)
{
    va_list ap;
    float complex s = 0;
    va_start(ap, n);
    while (n--)
        s += va_arg(ap, float complex);
    va_end(ap);
    return s;
}

volatile float vr = 1.0f, vi = 2.0f;
volatile int two = 2;

int main(void)
{
    float complex a, b, c, *p, arr[2];
    float f;
    int n;
    a = CMPLX(vr, vi);
    b = 3.0f - 4.0f * I;
    CHECK(sizeof a == 8);
    CHECK(is(a, 1, 2));
    CHECK(is(k, 1, 2));
    CHECK(is(table[two], 0, -0.5f));
    CHECK(box.c == 'x' && is(box.z, 5, -6));
    CHECK(is(a + b, 4, -2));
    CHECK(is(a - b, -2, 6));
    CHECK(is(a * b, 11, 2));
    CHECK(is(a / b, -0.2f, 0.4f));
    CHECK(is(a + 1.0f, 2, 2) && is(10 + a, 11, 2));
    CHECK(is(a - 1, 0, 2) && is(1.0f - a, 0, -2));
    CHECK(is(a * two, 2, 4) && is(vi * a, 2, 4));
    CHECK(is(a / 2.0f, 0.5f, 1) && is(5.0f / a, 1, -2));
    CHECK(is(-a, -1, -2) && is(+a, 1, 2));
    CHECK(a == a && !(a != a) && a != b && !(a == b));
    CHECK(a != vr && CMPLX(vr, 0.0f) == vr);
    CHECK(a && !CMPLX(0.0f * vr, -0.0f) && CMPLX(0.0f, vr));
    f = a;
    CHECK(f == 1.0f);
    n = b;
    CHECK(n == 3);
    f = vi;
    f *= a;
    CHECK(f == 2.0f);
    c = vr;
    CHECK(is(c, 1, 0));
    c = two;
    CHECK(is(c, 2, 0));
    c = a; c += b; c -= 1; c *= I; c /= 2.0f;
    CHECK(is(c, 1, 1.5f));
    CHECK(is(twice(a + b), 8, -4));
    CHECK(is(sum(3, a, b, c), 5, -0.5f));
    arr[0] = a; arr[1] = arr[0] * arr[0];
    p = arr;
    CHECK(is(p[1], -3, 4) && is(*p, 1, 2));
    *(p + 1) += I;
    CHECK(is(arr[1], -3, 5));
    CHECK(is(two ? a : b, 1, 2) && is(two - 2 ? a : b, 3, -4) && is(two ? vr : b, 1, 0));
    c = b = a;
    CHECK(is(c, 1, 2) && is(b, 1, 2));
    CHECK(is((float complex)vr * 3, 3, 0));
    CHECK(_Generic(a * vr, float complex: 1, default: 0));
    done = 1;
    return 0;
}
