// results: r:4 a4:2 done:1
// expect: r=25854 a4=26126 done=1
// A local that starts as a copy of the parameter takes the result of every call of a routine: when the local is made one with the
// parameter, the routine that builds its result there has to follow.
#include <stdint.h>
volatile uint32_t r;
volatile uint8_t done, n = 5;
volatile uint16_t vin = 0x1234, a4;
static uint8_t t[9];
static uint16_t step(uint16_t v, uint8_t k) { uint16_t q = v; uint8_t i; for (i = 0; i < k; i++) { q = (uint16_t)(q * 3 + i); if (q & 0x100) q ^= 0x55; t[i & 7] += (uint8_t)q; } return q; }
static void run(uint16_t p, uint8_t m)
{
    uint16_t l = p;
    t[0]++;
    while (m--) { l = step(l, m); t[1] ^= (uint8_t)l; }
    a4 += l;
}
int main(void)
{
    run(vin, n); run((uint16_t)(vin + 1), 3); run(77, 2);
    r = a4;
    a4 += t[0] + t[1] + t[2];
    done = 1;
    return 0;
}
