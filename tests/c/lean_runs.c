// results: sum:2 regs:2 rec:2 gt:4 bytes:2 pick:2 step:2 bits:1 prod:2 chain:2 back:2 null1:1 big:4 done:1
// expect: sum=256 regs=56328 rec=2838 gt=3357845994 bytes=1258 pick=10013 step=775 bits=188 prod=135 chain=32848 back=8515 null1=1 big=2250920151 done=1
// What the leaner forms of common code must still compute: objects reached by name instead of through a pointer that never changes,
// `while (n--)` around a NOP, comparisons with constants at the edges of a type, results left in WREG, single bits, increments that
// carry, products that are added to, tables read by an index, and choices between two constants.
#include <xc.h>
#include <stdint.h>
#ifndef NOP
#define NOP() Nop()
#endif
#ifndef CLRWDT
#define CLRWDT() ClrWdt()
#endif

volatile uint16_t sum, regs, rec, bytes, pick, step, prod, chain, back;
volatile uint32_t gt, big;
volatile uint8_t bits, null1, done;
volatile uint8_t zero;
volatile uint16_t v16;
volatile uint32_t v32;

static struct { uint8_t a, b; uint16_t c; uint8_t d[4]; uint8_t check; } cfg = {1, 2, 0x0304, {5, 6, 7, 8}, 0};
typedef struct { uint8_t kind; uint16_t t; uint8_t arg; } Rec;

/* spread over banks, so that a bank select left out would show */
static uint8_t far1[70], far2[70], far3[70];

static uint8_t checksum(const uint8_t *p, uint8_t n)
{
    uint8_t s = 0x5A;
    while (n--) {
        NOP();
        s = (uint8_t)((uint8_t)(s << 1 | s >> 7) ^ *p++);
    }
    return s;
}
static void seal(void)
{
    const uint8_t *p = (const uint8_t *)&cfg;
    uint8_t i;
    cfg.check = checksum(p, 8);
    for (i = 0; i < 9; i++) {
        CLRWDT();
        sum += p[i];
    }
}
static uint8_t get_rec(uint8_t n, Rec *e)
{
    if (!e)
        return 9;
    e->kind = n + 1;
    e->t = (uint16_t)n << 8 | 0x0A;
    e->arg = n + 2;
    return e->kind != 0xFF;
}
/* one bit for each comparison that holds */
static uint16_t cmp16(uint16_t x)
{
    uint16_t r = 0;
    if (x > 0) r |= 1;
    if (x > 0xFF) r |= 2;
    if (x <= 0xFF) r |= 4;
    if (x > 0xFFFE) r |= 8;
    if (x <= 0xFFFE) r |= 0x10;
    if (x >= 0x100) r |= 0x20;
    if (x < 0xFF00) r |= 0x40;
    if (0x1FF < x) r |= 0x80;
    if (0x1FF >= x) r |= 0x100;
    if (0x200 > x) r |= 0x200;
    if (v16 > 0xFF) r |= 0x400;
    if (v16 <= 0x1FF) r |= 0x800;
    if (v16 >= 0x100) r |= 0x1000;
    if (0xFFFE < v16) r |= 0x2000;
    if (x <= 0xFFFF) r |= 0x4000;
    if (x > 0xFFFF) r |= 0x8000;
    return r;
}
static uint8_t cmp32(uint32_t x)
{
    uint8_t r = 0;
    if (x > 0xFFFF) r |= 1;
    if (x <= 0xFFFFFF) r |= 2;
    if (x > 0xFFFFFFFE) r |= 4;
    if (x < 0x10000) r |= 8;
    if (v32 >= 0x1000000) r |= 0x10;
    if (v32 > 0xFFFFFF) r |= 0x20;
    if (0xFFFF >= v32) r |= 0x40;
    if (0xFFFFFF00 <= x) r |= 0x80;
    return r;
}
static uint8_t kind_of(uint8_t c)
{
    if (c < 10)
        return c;
    if (c == 77)
        return 0;
    far1[3] = c;
    return (uint8_t)(c ^ 0x55);
}
static const uint8_t page[256] = {[0] = 3, [1] = 5, [127] = 7, [128] = 11, [254] = 13, [255] = 17};
static const uint8_t small[10] = {9, 8, 7, 6, 5, 4, 3, 2, 1, 0};

static uint8_t level(uint8_t x)
{
    uint8_t r;
    if (x < 10) r = 1;
    else if (x < 20) r = 2;
    else if (x < 30) r = 4;
    else r = 8;
    return r;
}
static uint16_t behind(uint8_t i)
{
    uint8_t *p = &far2[10];
    p[(int8_t)(i - 5)] = 0x21;         /* far2[7] for i = 2 */
    p[i] = 0x43;
    return (uint16_t)(far2[7] << 8 | far2[12]);
}

int main(void)
{
    static const uint16_t at[] = {0, 1, 0xFF, 0x100, 0x1FF, 0x200, 0xFEFF, 0xFF00, 0xFFFE, 0xFFFF};
    static const uint32_t wide[] = {0, 0xFFFF, 0x10000, 0xFFFFFF, 0x1000000, 0xFFFFFF00, 0xFFFFFFFE, 0xFFFFFFFF};
    Rec e;
    uint8_t i, n;
    uint16_t w, u;

    seal();
    regs = (uint16_t)(cfg.check << 8 | cfg.d[3]);
    if (get_rec(10, &e))
        rec = e.t + e.kind + e.arg - 0x0B;
    rec += (uint16_t)(get_rec(zero, &e) << 8);
    null1 = (&e != 0) + (uint8_t)((&cfg == 0) << 1);

    for (i = 0; i < 10; i++) {
        w = at[i];
        v16 = w;
        gt = (gt << 3 | gt >> 29) ^ cmp16(w);
    }
    for (i = 0; i < 8; i++) {
        v32 = wide[i];
        big = (big << 5 | big >> 27) ^ cmp32(wide[i]);
    }

    for (i = 0; i < 100; i += 7) {
        far3[5] = kind_of(i);
        if (kind_of(i))
            bytes += far3[5];
        bytes += level(i) * 3;
    }
    bytes += far1[3];

    i = zero;
    do {
        pick += page[i] * (uint16_t)(i + 1);
        pick ^= small[i % 10];
    } while (++i);

    step = 0x00FE;
    u = 0x01FD;
    for (n = 0; n < 5; n++) {
        step++;
        u += 1;
        far1[n] = (uint8_t)u;
    }
    step += u + far1[2] + far1[4];

    bits = 0x0F;
    bits ^= 0x80;
    bits |= 0x20;
    bits &= 0xFE;
    bits ^= 0x02;
    far2[60] = zero;
    far2[60] ^= 0x10;
    bits += far2[60];

    n = zero + 23;
    w = (uint16_t)n * 60 + (uint8_t)(zero + 59);
    prod = w;
    w = (uint16_t)n * n + step;
    prod ^= w;

    for (i = 0; i < 40; i += 3) {
        n = (i & 1) ? 0x40 : 0x04;
        chain += n + ((far3[i] > 3) ? 200 : 7);
        chain = (uint16_t)(chain << 1 | (chain >= 0x8000));
        chain += (w > 1000) == (i > 20);
    }
    back = behind(zero + 2);
    done = 1;
    return 0;
}
