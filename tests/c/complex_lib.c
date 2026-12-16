// results: fail:2 count:2 done:2
// expect: fail=0 done=1
// no-oracle
// The functions of <complex.h> against values of the host's library.
#include <tgmath.h>
#include "conf.h"

static int near(float x, float y)
{
    float d = fabsf(x - y), m = fabsf(y);
    return d <= 3e-4f * (m > 1.0f ? m : 1.0f);
}

static int is(float complex z, float re, float im) { return near(crealf(z), re) && near(cimagf(z), im); }

volatile float vx = 0.5f, vy = 0.75f, big = 3.0f;

int main(void)
{
    float complex z = CMPLX(vx, vy), w = CMPLX(-big, 2.0f);
    CHECK(is(cexp(z), 1.2063510f, 1.1238323f));
    CHECK(is(clog(z), -0.1038197f, 0.9827937f));
    CHECK(is(csqrt(z), 0.8370746f, 0.4479887f));
    CHECK(is(csqrt(w), 0.5502505f, 1.8173540f));
    CHECK(is(cpow(z, w), -0.1912388f, 0.0027594f));
    CHECK(is(csin(z), 0.6207042f, 0.7216508f));
    CHECK(is(ccos(z), 1.1361915f, -0.3942396f));
    CHECK(is(ctan(z), 0.2908935f, 0.7360842f));
    CHECK(is(csinh(z), 0.3812796f, 0.7686336f));
    CHECK(is(ccosh(z), 0.8250714f, 0.3551988f));
    CHECK(is(ctanh(z), 0.7282118f, 0.6180964f));
    CHECK(is(casin(z), 0.3982779f, 0.7433204f));
    CHECK(is(cacos(z), 1.1725185f, -0.7433204f));
    CHECK(is(catan(z), 0.6927242f, 0.5902135f));
    CHECK(is(casinh(z), 0.6063350f, 0.6822040f));
    CHECK(is(cacosh(z), 0.7433204f, 1.1725185f));
    CHECK(is(catanh(z), 0.3104283f, 0.7232207f));
    CHECK(near(cabs(w), 3.6055513f) && near(carg(w), 2.5535900f));
    CHECK(is(conj(z), 0.5f, -0.75f) && is(cproj(z), 0.5f, 0.75f));
    CHECK(isinf(creal(cproj(CMPLX(vx, -INFINITY)))));
    /* <tgmath.h>: the complex function for a complex argument, that of <math.h> for a real one */
    CHECK(sizeof sqrt(z) == 8 && sizeof sqrt(vx) == 4 && sizeof pow(vx, z) == 8 && sizeof exp(2) == 4);
    CHECK(is(sqrt(z), crealf(csqrt(z)), cimagf(csqrt(z))));
    CHECK(near(fabs(w), 3.6055513f) && near(sqrt(big * 3.0f), 3.0f));
    done = 1;
    return 0;
}
