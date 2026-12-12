// results: res:96/2
// expect: res[0]=10135 res[1]=11055 res[2]=2550 res[3]=510 res[4]=512 res[5]=768 res[6]=500 res[7]=320 res[8]=240 res[9]=289 res[10]=638 res[11]=60 res[12]=45 res[13]=20100 res[14]=72 res[15]=210 res[16]=945 res[17]=204 res[18]=116 res[19]=210 res[20]=40 res[21]=459 res[22]=601 res[23]=2224 res[24]=1071 res[25]=8 res[26]=755 res[27]=104 res[28]=10255 res[29]=11175 res[30]=2670 res[31]=630 res[32]=632 res[33]=888 res[34]=620 res[35]=1160 res[36]=360 res[37]=409 res[38]=758 res[39]=180 res[40]=165 res[41]=120 res[42]=192 res[43]=330 res[44]=965 res[45]=324 res[46]=236 res[47]=6552
// Loop counters read after their loop, and counters wider than 16 bits read by byte. The ones that stay wide are as much the
// test as the ones that narrow: the value after the loop reaching 256, a bound or a step that is not a constant, a counter the
// body writes or takes the address of, a count down, a jump into the loop.
#include <stdint.h>
volatile uint8_t seed;
volatile uint16_t res[48];
volatile int16_t vsink;
static void touch(int *p) { *p += 1; }

// exits at 10
static uint16_t a0(void) { int i; uint16_t s = seed; for (i = 0; i < 10; i++) s += (uint16_t)i * 3; return s + (uint16_t)i * 1000; }
// <=: exits at 11
static uint16_t a1(void) { int i; uint16_t s = seed; for (i = 0; i <= 10; i++) s += (uint16_t)i; return s + (uint16_t)i * 1000; }
// step 5: exits at 25
static uint16_t a2(void) { int i; uint16_t s = seed; for (i = 0; i < 22; i += 5) s += (uint16_t)i; return s + (uint16_t)i * 100; }
// exit value 255: still a byte
static uint16_t a3(void) { int i; uint16_t s = seed; for (i = 0; i < 255; i++) s += 1; return s + (uint16_t)i; }
// exit value 256: must stay wide
static uint16_t a4(void) { int i; uint16_t s = seed; for (i = 0; i < 256; i++) s += 1; return s + (uint16_t)i; }
// <= 255: exit value 256, wide
static uint16_t a5(void) { int i; uint16_t s = seed; for (i = 0; i <= 255; i++) s += 2; return s + (uint16_t)i; }
// step 100 from 200: exits at 300, wide
static uint16_t a6(void) { int i; uint16_t s = seed; for (i = 200; i < 230; i += 100) s += (uint16_t)i; return s + (uint16_t)i; }
// break: leaves earlier
static uint16_t a7(void) { int i; uint16_t s = seed; for (i = 0; i < 20; i++) { if (s > 40 + (uint16_t)seed) break; s += 9; } return s * 7 + (uint16_t)i; }
// continue
static uint16_t a8(void) { int i; uint16_t s = seed; for (i = 0; i < 30; i++) { if (i & 1) continue; s += (uint16_t)i; } return s + (uint16_t)i; }
// while loop written out
static uint16_t a9(void) { int i = 0; uint16_t s = seed; while (i < 17) { s += (uint16_t)(i * 2); i++; } return s + (uint16_t)i; }
// the counter is also assigned a constant in the loop: wide counters need not narrow, but must be right
static uint16_t b0(void) { int i; uint16_t s = seed; for (i = 0; i < 40; i++) { s += (uint16_t)i; if (i == 7) i = 20; } return s + (uint16_t)i; }
// body writes the counter from a variable: stays wide
static uint16_t b1(void) { int i; uint16_t s = seed; for (i = 0; i < 30; i++) { s++; if (s > 250) i = (int)s; } return s + (uint16_t)i; }
// non-constant bound
static uint16_t b2(uint8_t n) { int i; uint16_t s = seed; for (i = 0; i < n; i++) s += (uint16_t)i; return s + (uint16_t)i; }
// address taken
static uint16_t b3(void) { int i; uint16_t s = seed; for (i = 0; i < 12; i++) { s += (uint16_t)i; if (i == 5) touch(&i); } return s + (uint16_t)i; }
// count down
static uint16_t b4(void) { int i; uint16_t s = seed; for (i = 20; i > 0; i--) s += (uint16_t)i; return s + (uint16_t)i; }
// a jump into the loop
static uint16_t b5(void) { int i = 0; uint16_t s = seed; if (seed > 100) goto mid; while (i < 9) { s += 100; mid: s += (uint16_t)i; i++; } return s + (uint16_t)i; }
// two loops share a counter, the second starts from the first one's end
static uint16_t b6(void) { int i; uint16_t s = seed; for (i = 0; i < 7; i++) s += (uint16_t)i; for (; i < 15; i++) s += (uint16_t)(i * 2); return s + (uint16_t)i; }
// a signed compare of the counter with a negative number after the loop
static uint16_t b7(void) { int i; uint16_t s = seed; for (i = 0; i < 9; i++) s += 1; return s + (i > -3 ? 100 : 0) + (i < 9 ? 50 : 0) + (i == 9 ? 7 : 0); }
// long counters: the low byte, the next byte, the whole
static uint16_t c0(void) { long i; uint16_t s = seed; for (i = 0; i < 20; i++) s += (uint8_t)i; return s + (uint16_t)i; }
static uint16_t c1(void) { long i; uint16_t s = seed; for (i = 0; i < 20; i++) s += (uint16_t)(i >> 8) + 1; return s + (uint16_t)(i >> 16) + (uint16_t)(i >> 24) + (uint16_t)i; }
static uint16_t c2(void) { unsigned long i; uint16_t s = seed; for (i = 0; i < 50; i += 3) s += (uint16_t)(i & 0xFF00UL) + (uint16_t)(i & 0xFF); return s + (uint16_t)i + (uint16_t)(i >> 8); }
static uint16_t c3(void) { long i; uint16_t s = seed; for (i = 0; i < 300; i++) s += 1; return s + (uint16_t)i + (uint16_t)(i >> 8); }
static uint16_t c4(void) { long i; uint16_t s = seed; for (i = 5; i < 100; i += 7) s += (uint16_t)(i * 3); return s + (uint16_t)i + (uint16_t)(i >> 8) * 9; }
static uint16_t c5(void) { long i = 0; uint16_t s = seed; while (i < 21) { s += (uint16_t)(i * 5); i++; } return s + (uint16_t)i + (uint16_t)(i >> 8); }
static uint16_t c6(void) { unsigned long i; uint16_t s = seed; for (i = 0; i < 70; i++) { s ^= (uint16_t)i; } return s + (i > 69UL ? 1 : 0) + (i == 70UL ? 2 : 0) + (i >= 70UL ? 4 : 0); }
// nested loops, inner and outer counters read after
static uint16_t d0(void) { int i, j; uint16_t s = seed; for (i = 0; i < 6; i++) for (j = 0; j < 5; j++) s += (uint16_t)(i * j); return s + (uint16_t)i * 100 + (uint16_t)j; }
// the counter is read inside the loop through a pointer parameter
static uint16_t e0(void) { int i; uint16_t s = seed; for (i = 0; i < 13; i++) s += (uint16_t)(i ^ 5); return s + (uint16_t)i; }

int main(void) {
    res[0] = a0(); res[1] = a1(); res[2] = a2(); res[3] = a3(); res[4] = a4(); res[5] = a5();
    res[6] = a6(); res[7] = a7(); res[8] = a8(); res[9] = a9(); res[10] = b0(); res[11] = b1();
    res[12] = b2(9); res[13] = b2(200); res[14] = b3(); res[15] = b4(); res[16] = b5(); res[17] = b6();
    res[18] = b7(); res[19] = c0(); res[20] = c1(); res[21] = c2(); res[22] = c3(); res[23] = c4();
    res[24] = c5(); res[25] = c6(); res[26] = d0(); res[27] = e0();
    seed = 120;
    res[28] = a0(); res[29] = a1(); res[30] = a2(); res[31] = a3(); res[32] = a4(); res[33] = a5();
    res[34] = a6(); res[35] = a7(); res[36] = a8(); res[37] = a9(); res[38] = b0(); res[39] = b1();
    res[40] = b2(9); res[41] = b2(0); res[42] = b3(); res[43] = b4(); res[44] = b5(); res[45] = b6();
    res[46] = b7(); res[47] = c0() + c1() + c2() + c3() + c4() + c5() + c6() + d0() + e0();
    return 0;
}
