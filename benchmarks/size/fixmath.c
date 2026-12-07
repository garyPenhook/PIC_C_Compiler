/* fixmath.c - size benchmark: integer and fixed-point arithmetic.
 *
 * Exercises the 16/32-bit multiply, divide and shift helpers, the kind of
 * code a sensor or control loop spends its flash on. Portable C; see
 * benchmarks/size/README.md.
 */
#include <stdint.h>

volatile int16_t in16;
volatile uint32_t in32;
volatile int16_t out16;
volatile uint16_t outu16;
volatile uint8_t out8;

/* x * num / den with a 32-bit intermediate (ADC counts to engineering units). */
int16_t scale(int16_t x, int16_t num, int16_t den)
{
    return (int16_t)((int32_t)x * num / den);
}

/* Integer square root, bit by bit. */
uint16_t isqrt(uint32_t v)
{
    uint32_t res = 0;
    uint32_t bit = 1UL << 30;
    while (bit > v)
        bit >>= 2;
    while (bit) {
        if (v >= res + bit) {
            v -= res + bit;
            res = (res >> 1) + bit;
        } else {
            res >>= 1;
        }
        bit >>= 2;
    }
    return (uint16_t)res;
}

/* Q8.8 multiply with rounding. */
int16_t q8_mul(int16_t a, int16_t b)
{
    int32_t p = (int32_t)a * b;
    return (int16_t)((p + 0x80) >> 8);
}

/* First-order IIR low-pass, alpha = 1/8, state kept in Q8.8. */
static int16_t lp_state;
int16_t lowpass(int16_t sample)
{
    lp_state += ((sample << 8) - lp_state) >> 3;
    return lp_state >> 8;
}

/* Binary to packed BCD for 0..99. */
uint8_t to_bcd(uint8_t v)
{
    return (uint8_t)(((v / 10) << 4) | (v % 10));
}

void main(void)
{
    out16 = scale(in16, 3300, 4095);
    outu16 = isqrt(in32);
    out16 = q8_mul(in16, 0x0180);
    for (uint8_t i = 0; i < 4; i++)
        out16 = lowpass(in16);
    out8 = to_bcd((uint8_t)in16);
    for (;;)
        ;
}
