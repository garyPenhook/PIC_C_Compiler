// results: r:4 u:4 s:2 ticks_ok:1 done:1
// expect: r=4167384666 u=1303709860 s=23193 ticks_ok=1 done=1
// no-oracle
// Copies, sums and comparisons of wide values in many places, so that the rows of bytes are made calls of shared routines: in loops,
// around pointers that are in use and with flags that are read afterwards, while a fast timer interrupts to do the same.
#include <cpic.h>
#include "parts.h"
#if defined(PART_Q41)
#pragma config MVECEN = OFF
#endif
#include <stdint.h>

volatile uint32_t r, u;
volatile uint16_t s;
volatile uint8_t ticks_ok, done;

static uint32_t now, last, step = 0x00010001UL, total;
static uint32_t log4[4];
static uint16_t turnno;
uint32_t a, b, c, d, e, f, g, h;
int32_t m, n;
uint32_t box[6];
struct pair { uint32_t lo, hi; uint16_t k; } p1, p2, p3;

static void mix(uint32_t x)
{
    r = (r << 3 | r >> 29) ^ x;
    u += r;
}

static void turn(void)
{
    uint32_t t = a;
    a = b; b = c; c = d; d = e; e = f; f = g; g = h; h = t;
}

static uint32_t sum(const uint32_t *p, uint8_t k)
{
    uint32_t t = 0;
    while (k--) {
        uint32_t v = *p++;
        t += v;
        e = t;
        if (v > d) f = v;
        if (t == g) s++;
        h ^= v;
    }
    return t;
}

static uint8_t order(void)
{
    uint8_t w = 0;
    if (a < b) w |= 1;
    if (c <= d) w |= 2;
    if (m < n) w |= 4;
    if (e == f) w |= 8;
    if (n >= m) w |= 16;
    if (g != h) w |= 32;
    return w;
}

static void pairs(uint8_t k)
{
    p2 = p1;
    p1.lo += p3.hi;
    p1.hi -= p2.lo;
    p3.lo ^= p1.hi;
    p3.hi |= p2.hi;
    p1.k += (uint16_t)p3.lo;
    p3.k = p1.k ^ k;
    if (p2.hi > p3.lo) p2.k++;
}

void __interrupt() isr(void)
{
    TMR0_FLAG = 0;
    last = now;
    now += step;
    total ^= last;
    log4[turnno & 3] = now;
    turnno++;
#if defined(PART_K22)
    TMR0L = 60;
#endif
}

int main(void)
{
    uint8_t i;
#if defined(PART_K22)
    T0CON = 0xC8;           /* on, 8-bit, FOSC/4, 1:1; the period is the reload in isr() */
#else
    T0CON1 = 0x40;          /* FOSC/4, synchronised, 1:1 */
    TMR0H = 196;            /* 8-bit mode: the period */
    T0CON0 = 0x80;          /* on */
#endif
    TMR0_FLAG = 0;
    TMR0_ENABLE = 1;
    ei();
    a = 0x01020304UL; b = 0xF0E0D0C0UL; c = 0x00FF00FFUL; d = 0x80000001UL;
    e = 0x12345678UL; f = 0x00000100UL; g = 0xFFFFFFFFUL; h = 0x7FFFFFFFUL;
    m = -5; n = 100000L;
    p1.lo = a; p1.hi = b; p1.k = 7; p2 = p1; p3.lo = c; p3.hi = d; p3.k = 9;
    for (i = 0; i < 6; i++) box[i] = 0x10203UL * i + b;
    for (i = 0; i < 20; i++) {
        turn();
        a += c;
        b -= d;
        m -= (int32_t)c;
        n ^= (int32_t)b;
        box[i % 6] = a;
        mix(sum(box, 6));
        s += order();
        pairs(i);
        mix(p1.lo);
        mix(p3.lo);
        mix(p2.hi);
        s ^= p3.k;
        s += p2.k;
    }
    mix(e); mix(f); mix(g); mix(h); mix((uint32_t)m); mix((uint32_t)n);
    di();
    /* `now` went up by the step each time, and the log holds the last of its values */
    ticks_ok = turnno > 40 && now == last + step && log4[(turnno - 1) & 3] == now && log4[(turnno - 2) & 3] == last;
    done = 1;
    return 0;
}
