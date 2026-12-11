// results: res:32/2
// expect: res[0]=65535 res[1]=253 res[2]=65533 res[3]=251 res[4]=65511 res[5]=475 res[6]=975 res[7]=65511 res[8]=196 res[9]=5 res[10]=35 res[11]=50 res[12]=10 res[13]=65 res[14]=0 res[15]=20
// Address of an array plus a computed index: struct arrays, 2-D arrays, a non-zero offset into an object, a
// pointer returned by a function, and a register address.
#include <stdint.h>
typedef struct { int16_t lo, hi; uint8_t on; } ch_t;
static ch_t chans[4] = {{1, -100, 100}, {2, 0, 1023}, {3, -50, 50}, {4, 0, 255}};
static int16_t grid[4][5];
static uint8_t bytes[40];
volatile uint8_t vi, vj;
volatile uint16_t res[16];

static int16_t span(const ch_t *c) { return c->hi - c->lo + c->on; }
static int16_t sum5(const int16_t *p) { return p[0] + p[1] + p[2] + p[3] + p[4]; }
static uint8_t *at(uint8_t k) { return &bytes[k * 3 + 1]; }

int main(void) {
    uint8_t i, j;
    for (i = 0; i < 4; i++) for (j = 0; j < 5; j++) grid[i][j] = (int16_t)(i * 100 + j - 7);
    for (i = 0; i < 40; i++) bytes[i] = (uint8_t)(i * 5);
    i = vi + 2;
    j = vj + 3;
    res[0] = (uint16_t)span(&chans[i - 2]);
    res[1] = (uint16_t)span(&chans[i - 1]);
    res[2] = (uint16_t)span(&chans[i]);
    res[3] = (uint16_t)span(&chans[i + 1]);
    res[4] = (uint16_t)sum5(grid[i - 2]);
    res[5] = (uint16_t)sum5(grid[i - 1]);
    res[6] = (uint16_t)sum5(grid[i]);
    res[7] = (uint16_t)sum5(&grid[i - 2][j - 3]);
    res[8] = (uint16_t)grid[i][j];
    res[9] = *at(i - 2);
    res[10] = *at(i);
    res[11] = *at(j);
    res[12] = *(&bytes[2] + (j - 3) * 7);
    res[13] = *(&bytes[5] + i * 4);
    res[14] = (uint16_t)(&chans[i - 2].on - &chans[0].on);
    res[15] = (uint16_t)((uint8_t *)&grid[i] - (uint8_t *)&grid[0]);
    return 0;
}
