// results: r:4 h:4 k:2 done:1
// expect: r=1324304560 h=6048 k=60638 done=1
// Loops that end at a power of two, pointer steps after a call, results built where they are wanted, elements changed through the pointer,
// shifts by a variable count, `switch` chains, elements compared as they are read, volatile variables shifted where they are.
#include <stdint.h>

volatile uint32_t r, h;
volatile uint16_t k;
volatile uint8_t done;
volatile uint8_t vb, one = 1;
volatile uint32_t v32;
volatile uint16_t v16;
volatile int16_t vs;

static uint8_t buf[40], out[40], map[4];
static uint16_t w[10];
static uint32_t d[6];
static uint8_t trace;

static void mix(uint16_t x) { r = (r << 5 | r >> 27) ^ x; }

/* ---- loops: up to 2^k, down to 0, with a start that is no constant, signed, with early ends */
static void loops(uint8_t from)
{
    uint8_t i; uint16_t j; int8_t s; uint32_t l; int16_t q;
    for (i = 0; i < 32; i++) mix(i);
    for (i = from; i < 16; i++) mix(i ^ 0x55);
    for (i = 0; i < 128; i++) k += i;
    for (i = 15; i != 0; i--) mix(i);
    for (s = 7; s >= 0; s--) mix((uint8_t)s);
    for (s = -3; s < 8; s++) mix((uint8_t)s);
    for (j = 0; j < 512; j++) k ^= j;
    for (j = 250; j < 256; j++) mix(j);
    for (q = 260; q >= 0; q -= 1) k += (uint16_t)q;
    for (l = 0; l < 64; l++) h += l;
    for (i = 0; i < 16; i++) {
        if (i == from) continue;
        if (i == 13) break;
        mix(i);
    }
    mix(i);
    for (i = from; i < 8; i++) ;
    mix(i);
}

/* ---- a pointer stepped after what uses it */
static uint8_t swap(uint8_t x) { trace++; return (uint8_t)(x << 4 | x >> 4) ^ trace; }
static void send(uint8_t x) { out[trace & 31] = x; trace += 3; }
static void fill(uint8_t *to, uint8_t n) { do *to++ = swap(0x5A); while (--n); }
static void text(const char *s) { while (*s) send((uint8_t)*s++); }
static uint8_t *global_p;
static uint8_t moves(uint8_t x) { global_p += 2; return x; }
static void shared_pointer(void)
{
    global_p = buf;
    *global_p++ = 1;          /* the routine below moves the same pointer */
    *global_p = moves(9);
    mix((uint16_t)(global_p - buf));
}

/* ---- wide results that every call puts in the same variable */
static uint16_t total;
static uint16_t sum(uint8_t n) { uint16_t t = 0; while (n--) t += buf[n]; return t; }
static uint32_t widen(uint16_t a, uint8_t b) { uint32_t t = a; if (b & 1) return t * 3; t <<= 4; return t + b; }
static uint16_t reads_total(uint8_t n) { uint16_t t = n; t += total; return t ^ 0x0F0F; }
static void results(void)
{
    uint8_t i; uint32_t x = 5;
    for (i = 1; i < 6; i++) {
        total = sum((uint8_t)(i * 5));
        mix(total);
        x = widen((uint16_t)(total + (uint16_t)x), i);
        mix((uint16_t)x); mix((uint16_t)(x >> 16));
    }
    total = reads_total(vb);
    mix(total);
    if (sum(3) == 0x1234) mix(1);
    if (sum(4) != 0) mix(2);
}

/* ---- elements changed in place */
static void elements(uint8_t i, uint16_t x)
{
    map[i >> 3] |= (uint8_t)(1 << (i & 7));
    map[(uint8_t)(i + 1) & 3] ^= (uint8_t)(x + i);
    buf[i] += (uint8_t)x; buf[i + 1] -= i; buf[i + 2] &= 0x3C; buf[i + 3]++; buf[i + 4]--;
    w[i & 7] += x; w[(i + 1) & 7] -= (uint16_t)(x * 2); w[i & 3]++; w[i & 7] |= 0x100; w[(i + 2) & 7] &= 0xFF0F; w[(i + 3) & 7] ^= x;
    d[i & 3] += x; d[(i + 1) & 3] -= 70000UL; d[i & 1]++; d[(i + 2) & 3] ^= 0x01000001UL; d[3] += 0x00FF0000UL;
}
static uint8_t same(uint8_t i, uint16_t a, uint32_t b)
{
    uint8_t n = 0;
    if (w[i & 7] == a) n |= 1;
    if (w[i & 7] != 0) n |= 2;
    if (d[i & 3] == b) n |= 4;
    if (d[i & 3] != 0x100) n |= 8;
    if (w[(i + 1) & 7] == 0) n |= 16;
    if (d[(i + 1) & 3] == 0x00010000UL) n |= 32;
    return n;
}

/* ---- shifts */
static uint8_t bit(uint8_t n) { return (uint8_t)(1 << n); }
static uint8_t down(uint8_t x, uint8_t n) { return x >> n; }
static int8_t sdown(int8_t x, uint8_t n) { return (int8_t)(x >> n); }
static uint16_t up16(uint16_t x, uint8_t n) { return (uint16_t)(x << (n & 15)); }
static uint32_t down32(uint32_t x, uint8_t n) { return x >> n; }

static uint8_t pick(uint8_t x)
{
    switch (x) {
    case 1: return 11;
    case 3: case 4: return 22;
    case 5: return 33;
    case 6: return 44;
    case 0x10: return 55;
    case 255: return 66;
    default: return 0;
    }
}

int main(void)
{
    uint8_t i;

    loops(4); loops(0); loops(15);
    fill(buf, 9); fill(buf + 9, 1); text("Hello, flash"); shared_pointer();
    for (i = 0; i < 40; i++) { mix(buf[i]); mix(out[i]); }
    results();
    for (i = 0; i < 31; i++) elements(i, (uint16_t)(i * 2311u + 255u));
    for (i = 0; i < 4; i++) mix(map[i]);
    for (i = 0; i < 40; i++) mix(buf[i]);
    for (i = 0; i < 10; i++) mix(w[i]);
    for (i = 0; i < 4; i++) { mix((uint16_t)d[i]); mix((uint16_t)(d[i] >> 16)); }
    w[2] = 0x0102; w[3] = 0; d[2] = 0x01020304UL; d[3] = 0x00010000UL;
    mix(same(2, 0x0102, 0x01020304UL)); mix(same(2, 0x0103, 0x02020304UL)); mix(same(2, 0x0202, 0x01020305UL)); mix(same(3, 0, 0x00010000UL));
    for (i = 0; i < 8; i++) {
        mix(bit(i)); mix(down(0xB7, i)); mix((uint8_t)sdown((int8_t)0x93, i));
        mix(up16(0x8421, i)); mix(up16(0x8421, (uint8_t)(i + 8)));
        mix((uint16_t)down32(0x92345678UL, (uint8_t)(i * 4))); mix((uint16_t)(down32(0x92345678UL, (uint8_t)(i * 4)) >> 16));
    }
    v32 = 0x81234567UL; v32 >>= one; v32 >>= 1; mix((uint16_t)(v32 >> 16)); mix((uint16_t)v32); v32 <<= 1; mix((uint16_t)(v32 >> 16));
    v16 = 0x8001; v16 >>= 1; mix(v16); v16 <<= 1; v16 <<= 1; mix(v16);
    vs = -1234; vs >>= 1; mix((uint16_t)vs); vb = 0x81; vb >>= 1; mix(vb); vb <<= 1; mix(vb);
    for (i = 0; i < 20; i++) mix(pick(i));
    mix(pick(255)); mix(pick(vb));
    done = 1;
    return 0;
}
