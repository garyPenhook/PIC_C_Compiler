// results: res:68/2
// expect: res[0]=27356 res[1]=51364 res[2]=39780 res[3]=33844 res[4]=977 res[5]=11934 res[6]=29870 res[7]=54785 res[8]=5 res[9]=3 res[10]=7 res[11]=1 res[12]=4 res[13]=53 res[14]=52 res[15]=1 res[16]=100 res[17]=100 res[18]=100 res[19]=100 res[20]=100 res[21]=100 res[22]=100 res[23]=7 res[24]=0 res[25]=1 res[26]=1 res[27]=1 res[28]=1 res[29]=1 res[30]=1 res[31]=1 res[32]=100 res[33]=52
// Bit tests and sign tests that jump over an unconditional jump (break, continue, return, goto), in both polarities, in
// loops, nested, and with the jump target before and after the test.
#include <stdint.h>
volatile int16_t feed[8];
volatile uint8_t flags;
volatile uint16_t res[34];

static uint16_t drain(uint8_t n) {
    uint16_t s = 0; uint8_t i;
    for (i = 0; i < n; i++) {
        int16_t c = feed[i];
        if (c < 0) break;
        if (c & 0x4000) continue;
        s += (uint16_t)c;
    }
    return s;
}

static uint8_t bits(uint8_t f) {
    uint8_t n = 0;
    if (f & 0x80) return 100;
    if (!(f & 0x01)) n += 1;
    if (f & 0x02) { n += 2; if (f & 0x04) return n + 50; }
    while (!(f & 0x10)) { f = (uint8_t)(f + 3); n++; if (n > 40) break; }
    return n;
}

static uint8_t state(uint8_t k) {
    uint8_t st = 0, n = 0, c;
    for (c = 0; c < k; c++) {
        int8_t v = (int8_t)(c * 37 - 60);
        if (v < 0) { if (st == 0) { st = 1; continue; } else break; }
        if (st) { n += 5; goto next; }
        n++;
    next:
        n += 2;
    }
    return (uint8_t)(n + st);
}

int main(void) {
    uint8_t k, j;
    for (k = 0; k < 4; k++) {
        for (j = 0; j < 8; j++) feed[j] = (int16_t)((j * 977 + k * 3001) % 20000) - (k == 2 && j == 5 ? 30000 : 0);
        res[k] = drain(8);
        res[4 + k] = drain(k + 2);
    }
    for (k = 0; k < 16; k++) res[8 + k] = bits((uint8_t)(k * 17 + 1));
    for (k = 0; k < 8; k++) res[24 + k] = state(k);
    res[32] = bits(0x85);
    res[33] = bits(0x07);
    return 0;
}
