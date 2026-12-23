// results: r:4 a4:2 done:1
// expect: r=39867 a4=40318 done=1
// A parameter that takes the result of every call of a routine, and is made one with the variable the caller hands over.
#include <stdint.h>
volatile uint32_t r;
volatile uint8_t done, n = 5;
volatile uint16_t vin = 0x1234, a4;
static uint8_t t[9];
static uint16_t step(uint16_t v, uint8_t k) { uint16_t q = v; uint8_t i; for (i = 0; i < k; i++) { q = (uint16_t)(q * 3 + i); if (q & 0x100) q ^= 0x55; t[i & 7] += (uint8_t)q; } return q; }
static void inner(uint16_t p, uint8_t m)
{
    t[0]++;
    while (m--) { p = step(p, m); t[1] ^= (uint8_t)p; if (t[1] & 1) a4 += p; }
    a4 += p;
}
static void outer(uint16_t o, uint8_t m)
{
    o ^= 0x0F0F;
    t[3] += (uint8_t)o;
    if (o > 0x100) t[4]++;
    inner(o, m);
}
int main(void)
{
    outer(vin, n); outer((uint16_t)(vin + 1), 3); outer(77, 2);
    r = a4;
    a4 += t[0] + t[1] + t[2] + t[3] + t[4];
    done = 1;
    return 0;
}
