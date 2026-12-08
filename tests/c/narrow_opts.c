// results: res:96/2
// expect: res[0]=3873 res[1]=10031 res[2]=0 res[3]=9380 res[4]=3216 res[5]=24444 res[6]=379 res[7]=16 res[8]=305 res[9]=142 res[10]=47 res[11]=81 res[12]=41 res[13]=7 res[14]=4 res[15]=11 res[16]=4 res[17]=27358 res[18]=50 res[19]=555 res[20]=616 res[21]=694 res[22]=3 res[23]=78 res[24]=22 res[25]=25
// Programs for five rewrites that must not change what they compute: the low byte of a 16-bit shift taken byte by byte,
// a bitwise AND tested in a narrower width, a pointer parameter every call sets to one object, `a[n++]` without a copy
// of `n`, and `for` loops counted down or freed one at a time.
#include <stdint.h>
volatile int16_t res[48];
static uint8_t nres;
static void put(int16_t v) { res[nres++] = v; }

/* ---- the low byte of a 16-bit shift ---- */
static uint16_t words[5] = { 0, 0xFFFF, 0x8000, 0x1234, 0xABCD };
static uint16_t shifted(uint16_t x, int16_t y)
{
    uint8_t a = x >> 4, b = x >> 5, c = x >> 6, d = x >> 7, e = y >> 6;
    int8_t f = (int8_t)(y >> 5);
    return (uint16_t)(a * 3u + b * 5u + c * 7u + d * 11u + e * 13u + (uint8_t)f * 17u);
}
static uint16_t in_place(uint16_t x)
{
    uint16_t v = x;
    v = (uint8_t)(v >> 6);      /* the destination holds the bytes being read */
    x = (uint16_t)((uint8_t)(x >> 5) << 8) | (uint8_t)x;
    return (uint16_t)(v + x);
}

/* ---- AND in a condition ---- */
static uint16_t tests(int8_t s, uint8_t u, uint16_t w, int16_t n, int32_t l)
{
    uint16_t r = 0;
    if (s & 0x100) r |= 1;              /* -1 sign extends: bit 8 is set */
    if ((s & 0xFF) == 255) r |= 2;
    if ((w & u) > 200) r |= 4;
    if ((n & n) < 0) r |= 8;
    if ((u & s) != 0) r |= 16;
    if (u & w) r |= 32;
    if ((l & 0xFF) == 0x78) r |= 64;
    if ((l & s) < 0) r |= 128;
    if ((w & 0x8000u) != 0) r |= 256;
    return r;
}

/* ---- pointer parameters that are always one object ---- */
static uint8_t one[6];
static struct pair { uint16_t a, b; } pr;
static uint8_t two[6];
static uint8_t same(uint8_t *p) { return p == one; }
static uint16_t fill(uint8_t *p, uint8_t n)
{
    uint8_t k; uint16_t s = 0;
    for (k = 0; k < n; k++) { p[k] = (uint8_t)(k * 9 + 1); s += p[k]; one[k] ^= 1; s += *p; }
    s += same(p);
    return s;
}
static void fields(struct pair *p, uint16_t v) { p->a = v; p->b = p->a + 1; pr.a += p->b; }
static uint8_t walks(uint8_t *p) { uint8_t s = *p; p++; s += *p; return s; }        /* writes p */
static uint8_t before(uint8_t *p) { return p[-1]; }                                 /* an offset into the object */
static uint8_t either(uint8_t *p) { return p[1]; }                                  /* two different objects */

/* ---- a[n++] ---- */
static uint8_t buf[8], src[8] = { 11, 22, 33, 44, 55, 66, 77, 88 };
static uint8_t gn;
static uint16_t wn;
static uint8_t out[3];
/* `a` is a number used as an address: the copy of it must stay while something reads through it */
static uint8_t through_number(uint16_t a)
{
    uint8_t x, y;
    x = *(uint8_t *)a++;
    y = src[*(uint8_t *)a++ & 7];
    out[1] = (uint8_t)a;
    return (uint8_t)(x + y);
}
static uint8_t next(void) { return (uint8_t)(src[3] / 7); }
static uint16_t steps(uint8_t p)
{
    uint8_t n = 0, m = 2, x, y, k; uint16_t s = 0;
    gn = 0;
    buf[gn++] = 5;
    buf[gn++] = (uint8_t)(src[m++] / 3);
    buf[n++ + 4] = 7;
    buf[gn++] = next();                 /* the step does not move past a call */
    x = src[p++];
    y = src[m--];
    for (k = 3; k; k--) buf[gn++] = src[p++];
    wn = 1;
    buf[wn--] = buf[0] + 1;
    for (k = 0; k < 8; k++) s = (uint16_t)(s * 3 + buf[k]);
    return (uint16_t)(s + n * 100 + m * 10 + p + gn * 1000 + x + y * 2 + wn);
}

/* ---- loops ---- */
static uint8_t limit = 6;
static uint16_t reuse(void)
{
    uint8_t i; uint16_t s = 0;
    for (i = 0; i < 3; i++) s += i;
    for (i = 0; i < limit; i++) s += (uint16_t)(i * 10);
    for (i = 0; i < 4; i++) s += 100;                       /* never reads i: counted down */
    for (i = 2; i < limit; i += 2) { if (i == 4) continue; s += i; }
    return s;
}
static uint16_t read_after(void)
{
    uint8_t i; uint16_t s = 0;
    for (i = 0; i < 5; i++) s++;
    s = (uint16_t)(s * 10 + i);                             /* i is 5 */
    for (i = 0; i < limit; i++) s++;
    return (uint16_t)(s * 10 + i);                          /* i is 6 */
}
static uint16_t counts(void)
{
    uint8_t i; int8_t k; uint16_t s = 0;
    for (i = 0; i < 255; i++) s++;
    for (i = 1; i <= 254; i++) s++;
    for (i = 200; i > 3; i -= 5) s += 2;
    for (i = 5; i < 3; i++) s += 1000;                      /* runs no times */
    for (k = -5; k <= 5; k++) s += 3;
    for (i = 0; i < 1; i++) s += 7;
    for (i = 0; i < 6; i++) { uint8_t j; for (j = 0; j < 6; j++) s++; }
    for (i = 0; i < 9; i++) { if (s & 1) { s += 5; continue; } s++; }
    return s;
}
static uint16_t nested_same(void)
{
    uint8_t i, n = 5; uint16_t c = 0;
    for (i = 0; i < n; i++) { c++; for (i = 2; i < 4; i++) c++; }       /* C leaves i at 4, then 5: once round */
    return c;
}
static uint16_t jumps_in(uint8_t start)
{
    uint8_t i = 0; uint16_t s = 0;
    if (start) { i = start; goto inside; }
    for (i = 0; i < limit; i++) {
        s += 10;
inside:
        s += i;
    }
    for (i = 0; i < 3; i++) s++;
    return s;
}

int main(void)
{
    uint8_t k;
    for (k = 0; k < 5; k++) put((int16_t)shifted(words[k], (int16_t)words[4 - k]));
    put((int16_t)in_place(0xABCD));
    put((int16_t)tests(-1, 200, 0x80FF, -2, 0x12345678L));
    put((int16_t)tests(5, 3, 4, 7, -1L));
    put((int16_t)tests(-128, 128, 0xFFFF, 0, 256L));
    put((int16_t)fill(one, 6));
    put(one[5]);
    fields(&pr, 40);
    put((int16_t)pr.a); put((int16_t)pr.b);
    two[0] = 3; two[1] = 4; two[2] = 9;
    put(walks(two));
    put(before(&two[2]));
    put(either(one)); put(either(two));
    put((int16_t)steps(1));
    out[0] = 40; out[2] = 3;
    { static uint8_t where[2] = { 17, 2 }; put(through_number((uint16_t)where)); }
    put((int16_t)reuse());
    put((int16_t)read_after());
    put((int16_t)counts());
    put((int16_t)nested_same());
    put((int16_t)jumps_in(0));
    put((int16_t)jumps_in(4));
    put(nres);
    return 0;
}
