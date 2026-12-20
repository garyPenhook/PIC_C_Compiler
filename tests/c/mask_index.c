// results: r:48/4
// expect: r[0]=4332068 r[1]=73473 r[2]=131545759 r[3]=655832759 r[4]=1000030 r[5]=11164581 r[6]=328966 r[7]=589 r[8]=649001292 r[9]=328215795 r[10]=600013 r[11]=10497
// An index masked to a byte is worked in a byte, whatever it is masked from: a wider variable, a sum that leaves the byte,
// a negative value, a volatile object (a wide one is still read whole), a call. It is evaluated once.
#include <stdint.h>

volatile uint32_t r[12];
volatile uint8_t v8 = 0xA7;
volatile uint16_t v16 = 0x1235;
volatile int8_t neg = -3;

static uint8_t b[16], big[256];
static uint16_t w[16];
static uint32_t l[8];
static const uint8_t rom[16] = {3, 1, 4, 1, 5, 9, 2, 6, 5, 3, 5, 8, 9, 7, 9, 11};
static struct { uint8_t d[16], head, tail; } q;
static uint8_t calls;

static uint16_t next(void) { calls++; return (uint16_t)(0x0FE + calls); }

static uint8_t through(uint8_t *p, uint8_t i) { return p[(i + 1) & 15]; }

int main(void)
{
    uint8_t i, a;
    uint16_t t;
    int16_t s;
    uint32_t x;

    for (i = 0; i < 16; i++) {
        b[i] = (uint8_t)(i * 5 + 1);
        w[i] = (uint16_t)(i * 1000u + 7);
    }
    for (i = 0; i < 8; i++)
        l[i] = i * 100003UL;
    for (t = 0; t < 256; t++)
        big[t] = (uint8_t)(t ^ 0x5A);

    r[0] = b[v8 & 15] + 256UL * b[v16 & 15] + 65536UL * b[neg & 15];
    a = 255;
    r[1] = b[(a + 1) & 15] + 256UL * b[(a + v8) & 15] + 65536UL * b[(a - v8 - 200) & 15];
    t = 0x1FF;
    r[2] = w[t & 15] + 65536UL * w[(t + 3) & 15];
    s = -2;
    r[3] = w[s & 15] + 65536UL * w[(s * 3) & 15];
    x = 0x12345678UL;
    r[4] = l[x & 7] + l[(x >> 4) & 7] + l[(x >> 9) & 7];
    r[5] = big[t & 0xFF] + 256UL * big[(t + 2) & 0xFF] + 65536UL * big[s & 0xF0];
    r[6] = rom[v8 & 15] + 256UL * rom[(a + 5) & 15] + 65536UL * rom[v16 & 14];
    a = (uint8_t)(b[next() & 15] + b[next() & 15]);
    r[7] = a + 256UL * calls;

    /* stores: a ring buffer that goes round twice, and an update in place */
    for (i = 0; i < 37; i++)
        q.d[q.head++ & 15] = (uint8_t)(i * 3);
    x = 0;
    while (q.tail != 9)
        x = x * 7 + q.d[q.tail++ & 15];
    r[8] = x;
    w[(v8 + 4) & 15] += 500;
    w[neg & 7]++;
    r[9] = w[11] + 65536UL * w[5];
    l[(v16 + 1) & 7] -= 5;
    r[10] = l[6];
    r[11] = through(b, 15) + 256UL * through(b, v8);
    return 0;
}
