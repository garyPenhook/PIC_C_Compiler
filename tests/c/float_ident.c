// results: fail:2 count:2 done:2
// no-oracle
// expect: fail=0 done=1
// Algebraic identities that hold for the integers but not for IEEE numbers (Goldberg): `x + 0`, `x - x`, `x * 0`, `x == x`,
// `0 - x`, `x / x`, `-x`, `!x`. Each is written with operands the compiler cannot see through (volatile) and with ones it
// can (locals and constants), so that the folding in the front end and every later pass has to keep them.
#include "conf.h"

volatile float vz = 0.0f, vnz = -0.0f, vone = 1.0f, vinf, vnan, vx = 3.5f;

static unsigned long bits(float f) { union { float f; unsigned long u; } c; c.f = f; return c.u; }
static int isnan_(float f) { return f != f; }

int main(void)
{
    float z = vz, nz = vnz, one = vone, inf, nan, x = vx;
    float a, b;
    inf = one / z;
    nan = z / z;
    CHECK(bits(inf) == 0x7F800000UL && isnan_(nan));

    /* x + 0 is not x for x = -0: the sum is +0 */
    CHECK(bits(nz + z) == 0);
    CHECK(bits(nz + 0.0f) == 0);
    CHECK(bits(nz - z) == 0x80000000UL);       /* -0 - +0 = -0 */
    CHECK(bits(z - z) == 0 && bits(nz - nz) == 0);
    /* x - 0 is x, 0 - x is -x only for x != 0 */
    CHECK(bits(z - z) == 0 && bits(0.0f - z) == 0 && bits(-z) == 0x80000000UL);
    CHECK(bits(x - 0.0f) == bits(x) && bits(0.0f - x) == bits(-x));
    /* x - x is 0 only for finite x */
    a = x - x; CHECK(bits(a) == 0);
    a = inf - inf; CHECK(isnan_(a));
    a = nan - nan; CHECK(isnan_(a));
    b = inf; a = b - b; CHECK(isnan_(a));
    /* x * 0 is 0 only for finite x, and keeps the sign */
    a = inf * z; CHECK(isnan_(a));
    a = nan * 0.0f; CHECK(isnan_(a));
    CHECK(bits(x * 0.0f) == 0 && bits(-x * 0.0f) == 0x80000000UL);
    CHECK(bits(x * z) == 0);
    /* x * 1 and x / 1 are x, x / x is 1 only for finite nonzero x */
    CHECK(bits(x * 1.0f) == bits(x) && bits(x / 1.0f) == bits(x) && x / x == 1.0f);
    a = z / z; CHECK(isnan_(a));
    a = inf / inf; CHECK(isnan_(a));
    a = x / z; CHECK(bits(a) == 0x7F800000UL);
    a = x / nz; CHECK(bits(a) == 0xFF800000UL);
    /* comparisons: NaN is unordered, -0 equals +0 */
    CHECK(nan != nan && !(nan == nan) && !(nan < nan) && !(nan <= nan) && !(nan > nan) && !(nan >= nan));
    CHECK(!(nan < 1.0f) && !(nan > 1.0f) && !(1.0f < nan) && !(1.0f >= nan));
    CHECK(z == nz && !(z != nz) && !(nz < z) && nz <= z && nz >= z);
    CHECK(x == x && x <= x && x >= x && !(x < x) && !(x > x) && !(x != x));
    CHECK(inf == inf && !(inf < inf) && -inf < inf && -inf < x);
    /* truth value: NaN is true, both zeros false */
    CHECK(nan ? 1 : 0);
    CHECK(!z && !nz && !!nan && !!x);
    if (nan) count++; else CHECK(0);
    if (nz) CHECK(0);
    /* negation flips the sign of zero and NaN too */
    CHECK(bits(-z) == 0x80000000UL && bits(-nz) == 0 && bits(-(-x)) == bits(x));
    CHECK(isnan_(-nan));
    /* conversions and ?: */
    CHECK((int)nz == 0 && (long)(x * 1.0f) == 3 && (long)-x == -3);
    CHECK((x < 0 ? -x : x) == x && ((nz < 0) ? 1 : 2) == 2);
    /* the same on constants, which the front end folds */
    CHECK(bits(-0.0f + 0.0f) == 0 && bits(-0.0f - 0.0f) == 0x80000000UL && bits(0.0f * -1.0f) == 0x80000000UL);
    CHECK(isnan_(0.0f / 0.0f) && isnan_((1.0f / 0.0f) - (1.0f / 0.0f)) && isnan_((1.0f / 0.0f) * 0.0f));
    CHECK(!(0.0f / 0.0f == 0.0f / 0.0f) && (0.0f / 0.0f != 0.0f / 0.0f) && 0.0f == -0.0f);
    CHECK(bits(1.0f / -0.0f) == 0xFF800000UL && !(-0.0f) && (0.0f / 0.0f ? 1 : 0));
    done = 1;
    return 0;
}
