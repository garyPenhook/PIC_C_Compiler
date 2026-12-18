// results: res:48/2
// expect: res[0]=32496 res[1]=4773 res[2]=240 res[3]=165 res[4]=65520 res[5]=4608 res[6]=165 res[7]=239 res[8]=16 res[9]=90 res[10]=239 res[11]=2 res[12]=3 res[13]=6 res[14]=8 res[15]=10 res[16]=15 res[17]=26 res[18]=37 res[19]=45 res[20]=76 res[21]=107 res[22]=255 res[23]=48879
// Byte-wide work: bytes joined into a 32-bit value (stored byte by byte), a bit test with a mask shifted in a byte, array
// indexes masked to a byte, a conditional that sets or clears a bit, a 32-bit value tested for zero, and a copy of a
// structure array element at masked indexes.
#include <stdint.h>
typedef struct { uint16_t a, b, c; } rec_t;
static rec_t recs[16];
static uint32_t joined, zero_one;
volatile uint8_t va, vb, vc, vd, vi;
volatile uint16_t res[24];

static uint8_t pick(uint8_t a, uint8_t b) { return a & 1 ? b | 0x10 : b & ~0x10; }
static uint8_t bit_of(uint8_t g, uint8_t i) { return (g & (1 << (i & 7))) ? 1 : 0; }

int main(void) {
    uint8_t i, n;
    uint32_t w;
    for (i = 0; i < 16; i++) { recs[i].a = i * 3; recs[i].b = i * 5 + 1; recs[i].c = i * 7 + 2; }
    va = 0x12; vb = 0xA5; vc = 0x7E; vd = 0xF0; vi = 0x35;
    joined = (uint32_t)va << 24 | (uint32_t)vb << 16 | (uint32_t)vc << 8 | vd;
    res[0] = (uint16_t)joined; res[1] = (uint16_t)(joined >> 16);
    joined = (uint32_t)vb << 16 | vd;
    res[2] = (uint16_t)joined; res[3] = (uint16_t)(joined >> 16);
    joined = (uint32_t)va << 24 | 0x0000FF00UL | vd;
    res[4] = (uint16_t)joined; res[5] = (uint16_t)(joined >> 16);
    n = 0;
    for (i = 0; i < 16; i++) n |= (uint8_t)(bit_of(vb, i) << (i & 7));
    res[6] = n;
    res[7] = pick(0, 0xFF); res[8] = pick(1, 0x00); res[9] = pick(3, 0x5A); res[10] = pick(2, 0xFF);
    zero_one = 0; res[11] = zero_one ? 1 : 2;
    zero_one = 0x00010000UL; res[12] = zero_one ? 3 : 4;
    zero_one = 0x01000000UL; res[13] = zero_one == 0 ? 5 : 6;
    w = 0; res[14] = (w != 0) ? 7 : 8;
    w = 0x80; res[15] = (w == 0) ? 9 : 10;
    recs[vi & 15] = recs[vb & 15];
    res[16] = recs[5].a; res[17] = recs[5].b; res[18] = recs[5].c;
    recs[(vd + 1) & 15] = recs[(vc >> 1) & 15];
    res[19] = recs[1].a; res[20] = recs[1].b; res[21] = recs[1].c;
    res[22] = (uint16_t)(joined >> 8);
    res[23] = 0xBEEF;
    return 0;
}
