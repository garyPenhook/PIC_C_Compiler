// results: res:42/2
// expect: res[0]=285 res[1]=32385 res[2]=32640 res[3]=1042 res[4]=1683 res[5]=6125 res[6]=7 res[7]=1313 res[8]=6 res[9]=5 res[10]=780 res[11]=1305 res[12]=340 res[13]=90 res[14]=35478 res[15]=11225 res[16]=0 res[17]=32640 res[18]=32385 res[19]=1012 res[20]=1936
// Loop counters wider than a byte that only run over small values are kept in a byte: the limits at which that stops (254,
// 255), steps, the value after the loop, a counter in signed arithmetic, `break`, nested and consecutive loops. Each
// case has a counter of its own, so that one that does not qualify does not keep the others from doing so.
volatile unsigned int res[21];
volatile unsigned char sink[300];
volatile unsigned int seed;
static unsigned int c0(void) { int i; unsigned int s = seed; for (i = 0; i < 10; i++) s += i * i; return s; }
static unsigned int c1(void) { int i; unsigned int s = seed; for (i = 0; i <= 254; i++) s += i; return s; }
static unsigned int c2(void) { int i; unsigned int s = seed; for (i = 0; i <= 255; i++) s += i; return s; }
static unsigned int c3(void) { int i; unsigned int s = seed; for (i = 0; i < 300; i++) s += (unsigned)i & 7; return s; }
static unsigned int c4(void) { int i; unsigned int s = seed; for (i = 0; i < 100; i += 3) s += i; return s; }
static unsigned int c5(void) { int i; unsigned int s = seed; for (i = 0; i < 250; i += 5) s += i; return s; }
static unsigned int c6(void) { int i; unsigned int s = seed; for (i = 0; i < 7; i++) {} s = i; return s; }
static unsigned int c7(void) { int i; unsigned int s = seed; for (i = 0; i < 20; i++) { if (i == 13) break; s++; } s = s * 100 + i; return s; }
static unsigned int c8(void) { int i; unsigned int s = seed; for (i = 0; i < 12; i++) s += (unsigned)(i - 5); return s; }
static unsigned int c9(void) { int i; unsigned int s = seed; for (i = 0; i < 12; i++) if (i - 5 < 0) s++; return s; }
static unsigned int c10(void) { unsigned int i; unsigned int s = seed; for (i = 0; i < 40; i++) s += i; return s; }
static unsigned int c11(void) { long i; unsigned int s = seed; for (i = 0; i < 30; i++) s += (unsigned)(i * 3); return s; }
static unsigned int c12(void) { int i; unsigned int s = seed; int j; for (i = 0; i < 4; i++) for (j = 0; j < 5; j++) s += i * 10 + j; return s; }
static unsigned int c13(void) { int i; unsigned int s = seed; for (i = 0; i < 6; i++) s += i; for (i = 10; i < 16; i++) s += i; return s; }
static unsigned int c14(void) { int i; unsigned int s = seed; for (i = 0; i < 300; i++) sink[i] = (unsigned char)(i * 3); for (i = 0; i < 300; i++) s += sink[i]; return s; }
static unsigned int c15(void) { int i; unsigned int s = seed; for (i = 200; i < 250; i++) s += i; return s; }
static unsigned int c16(void) { int i; unsigned int s = seed; for (i = 0; i < 0; i++) s++; s += i; return s; }
static unsigned int c17(void) { int i; unsigned int s = seed; for (i = 0; i < 255; i++) s += i; s += i; return s; }
static unsigned int c18(void) { int i; unsigned int s = seed; for (i = 0; i < 254; i++) s += i; s += i; return s; }
static unsigned int c19(void) { unsigned int i; unsigned int s = seed; for (i = 250; i < 255; i += 2) s += i; s += i; return s; }
static unsigned int c20(void) { long i; unsigned int s = seed; for (i = 0; i < 16; i++) { s += (unsigned)(i << 4); } s += (unsigned)i; return s; }

int main(void)
{
    res[0] = c0();
    res[1] = c1();
    res[2] = c2();
    res[3] = c3();
    res[4] = c4();
    res[5] = c5();
    res[6] = c6();
    res[7] = c7();
    res[8] = c8();
    res[9] = c9();
    res[10] = c10();
    res[11] = c11();
    res[12] = c12();
    res[13] = c13();
    res[14] = c14();
    res[15] = c15();
    res[16] = c16();
    res[17] = c17();
    res[18] = c18();
    res[19] = c19();
    res[20] = c20();
    return 0;
}
