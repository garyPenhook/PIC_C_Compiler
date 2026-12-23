// results: r:4 k:2 done:1
// expect: r=2574913413 k=42663 done=1
// Routines whose result always goes to the same variable, which they may build it in: a copy of a parameter, the parameter itself, a
// value nobody wants, a global that the routine or one it calls reads, and variables that share their place with others.
#include <stdint.h>

volatile uint32_t r;
volatile uint16_t k;
volatile uint8_t done;
volatile uint8_t n5 = 5;
volatile uint16_t vin = 0x1234;

static uint8_t t[9];
static uint16_t sum;
static uint32_t wide;

static void mix(uint16_t x) { r = (r << 5 | r >> 27) ^ x; }

/* one caller each, so that each has one place for its result */
#define STEP(name) \
static uint16_t name(uint16_t v, uint8_t c) \
{ \
    uint16_t q = v; \
    uint8_t i; \
    for (i = 0; i < c; i++) { q = (uint16_t)(q * 3 + i); if (q & 0x100) q ^= 0x55; t[i & 7] += (uint8_t)q; } \
    return q; \
}
STEP(step_a) STEP(step_b) STEP(step_c) STEP(step_d) STEP(step_e)

/* `l` starts as a copy of the parameter, and the calls leave their value in `l` */
static void copied(uint16_t p, uint8_t m)
{
    uint16_t l = p;
    t[0]++;
    while (m--) { l = step_a(l, m); t[1] ^= (uint8_t)l; }
    k += l;
}
/* the parameter itself takes the results; the caller's variable may become the parameter */
static void inner(uint16_t p, uint8_t m)
{
    t[0]++;
    while (m--) { p = step_b(p, m); t[1] ^= (uint8_t)p; if (t[1] & 1) k += p; }
    k += p;
}
static void outer(uint16_t o, uint8_t m)
{
    o ^= 0x0F0F;
    t[3] += (uint8_t)o;
    if (o > 0x100) t[4]++;
    inner(o, m);
}
/* the last value of `x` is not wanted: `y` may not share its place */
static uint16_t unwanted(uint8_t m)
{
    uint16_t x = vin, y;
    mix(x);
    y = (uint16_t)(vin + m);
    x = step_c(y, m);
    mix(y);
    t[2] += (uint8_t)y;
    return y;
}
/* the global keeps its old value until the routine is done with it, and with those it calls */
static uint8_t peek(void) { return (uint8_t)(sum >> 4); }
static uint16_t reads_it(uint8_t m) { uint16_t q = m; q += 300; q += peek(); return (uint16_t)(q * 2); }
static uint16_t reads_it_itself(uint8_t m) { uint16_t q = m; q <<= 3; q ^= sum; return q; }
static void globals(void)
{
    uint8_t i;
    sum = 0x4321;
    for (i = 0; i < 4; i++) { sum = reads_it(i); mix(sum); }
    mix(sum);
}
static uint16_t sum2;
static uint16_t other(uint8_t m) { uint16_t q = m; q += 7; while (m--) q += t[m & 7]; return q; }
static void plain_global(void)
{
    uint8_t i;
    for (i = 0; i < 9; i++) { sum2 = other(i); mix(sum2); }
}
/* four bytes, with a result half made when the routine leaves early */
static uint32_t early(uint16_t a, uint8_t b)
{
    uint32_t q = a;
    q <<= 8;
    if (b & 1) return q | 0x55;
    q += b;
    if (b & 2) return ~q;
    return q * 5;
}
static void wides(void)
{
    uint8_t i;
    for (i = 0; i < 6; i++) { wide = early((uint16_t)(vin + i), i); mix((uint16_t)wide); mix((uint16_t)(wide >> 16)); }
}
/* the call is an operand of its own destination */
static void in_itself(void)
{
    uint16_t x = 9;
    uint8_t i;
    for (i = 0; i < 5; i++) { x = step_d((uint16_t)(x + 1), (uint8_t)(x & 3)); mix(x); }
}
/* a routine that calls itself keeps its variables (XC8 has no recursion here: the same sum in a loop) */
#ifndef __CPIC__
static uint16_t depth(uint8_t m) { uint16_t x = 1; for (; m; m--) x += step_e(m, 2); return x; }
#else
static uint16_t depth(uint8_t m)
{
    uint16_t x;
    if (m == 0) return 1;
    x = step_e(m, 2);
    x += depth((uint8_t)(m - 1));
    return x;
}
#endif
/* the destination is read again after the next call has been made ready */
static uint16_t pair(uint8_t m) { uint16_t q = 0; do q = (uint16_t)(q * 7 + m); while (m--); return q; }
static uint16_t pairs(void)
{
    uint16_t x, old = 0;
    uint8_t i;
    for (i = 0; i < 5; i++) { x = pair(i); old += x; x = pair((uint8_t)(old & 7)); mix(x); }
    return (uint16_t)(x + old);
}

int main(void)
{
    uint8_t i;
    copied(vin, n5); copied((uint16_t)(vin + 1), 3); copied(77, 2);
    mix(k);
    outer(vin, n5); outer((uint16_t)(vin + 1), 3); outer(77, 2);
    mix(k);
    k += unwanted(4); k += unwanted(n5);
    globals();
    sum = 0x7777;
    sum = reads_it_itself(n5); mix(sum); sum = reads_it_itself(3); mix(sum);
    plain_global();
    wides();
    in_itself();
    mix(depth(5));
    mix(pairs());
    for (i = 0; i < 9; i++) mix(t[i]);
    done = 1;
    return 0;
}
