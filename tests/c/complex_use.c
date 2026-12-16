// results: fail:2 count:2 done:2
// expect: fail=0 done=1
// no-oracle
// `_Complex` where the code generator has its own paths: through pointers to `const` objects, `volatile`, compound
// literals, recursion, EEPROM (where the part has `__eeprom`), and the same arithmetic in an interrupt and outside it.
#include <complex.h>
#include <cpic.h>
#include "parts.h"
#include "conf.h"
#if defined(PART_Q41)
#pragma config MVECEN = OFF
#endif

static const float complex fixed[2] = { 1.0f + 2.0f * I, CMPLXF(3.0f, 4.0f) };
static volatile float complex seen, from_isr;
#if defined(_16F18076)
static __eeprom float complex kept;
#else
static float complex kept;
#endif
static volatile unsigned char ticks;

static float complex add(float complex a, float complex b) { return a + b; }
static float complex read(const float complex *p) { return *p; }
static float complex power(float complex z, unsigned char n) { return n ? z * power(z, n - 1) : 1; }

void __interrupt() isr(void)
{
    TMR0_ENABLE = 0;
    TMR0_FLAG = 0;
    from_isr = add(fixed[0], I) * 2.0f;
    ticks++;
}

int main(void)
{
    float complex z, *p;
    volatile unsigned char one = 1;
    z = read(&fixed[one]);
    CHECK(z == 3.0f + 4.0f * I);
    CHECK(read(&z) == z);
    seen = z;
    seen += 1;
    CHECK(crealf(seen) == 4.0f && cimagf(seen) == 4.0f);
    CHECK(add(z, I) == 3.0f + 5.0f * I);
    CHECK(power(I, 2) == -1);
    CHECK(power(1.0f + I, 4) == -4);
    p = &(float complex){ crealf(z) };
    CHECK(*p == 3);
    kept = z;
    z = 0;
    z = kept;
    CHECK(z == 3.0f + 4.0f * I);
    PERIPHERALS_ON();
    TMR0_ENABLE = 1;
    GLOBAL_ENABLE = 1;
    TMR0_FLAG = 1;
    while (!ticks) ;
    CHECK(from_isr == 2.0f + 6.0f * I);
    CHECK(add(z, z) == 6.0f + 8.0f * I);
    done = 1;
    return 0;
}
