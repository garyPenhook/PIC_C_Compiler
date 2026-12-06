// results: res:80/4
// expect: res[0]=45006 res[1]=110003 res[2]=45042 res[3]=285010 res[4]=63051 res[5]=9474072 res[6]=1261500 res[7]=4896 res[8]=600060 res[9]=5 res[10]=85 res[11]=0 res[12]=-300 res[13]=5 res[14]=90 res[15]=21 res[16]=6 res[17]=6 res[18]=40 res[19]=41
// Counted `for` loops of every shape the optimiser turns into a counting loop (up and down, steps, `continue`, `break`,
// signed and unsigned counters of 8, 16 and 32 bits, a limit at the top of the type) and the ones it must leave alone
// (the counter read after the loop, written in the body, or its address taken). The sums are those of the loops run by
// the rules of C.
#include <stdint.h>
volatile long res[20];
volatile uint8_t sink;
static uint8_t arr[8] = { 1, 2, 3, 4, 5, 6, 7, 8 };
static uint8_t dst[8];
static uint16_t table[5] = { 100, 200, 300, 400, 500 };

static void poke(uint8_t *p) { *p = (uint8_t)(*p + 3); }

int main(void)
{
    uint8_t i; uint16_t w; int8_t s; int16_t t; uint32_t q;
    long a;

    a = 0; for (i = 0; i < 10; i++) a += i;                       res[0] = a;     /* 45 */
    a = 0; for (i = 1; i <= 10; i++) a += i * 2;                  res[1] = a;     /* 110 */
    a = 0; for (i = 9; i > 0; i--) a += i;                        res[2] = a;     /* 45 */
    a = 0; for (i = 9; i >= 1; i--) a += i * i;                   res[3] = a;     /* 285 */
    a = 0; for (i = 0; i < 20; i += 3) a += i;                    res[4] = a;     /* 0+3+..+18 = 63 */
    a = 0; for (i = 20; i > 0; i -= 7) a += i;                    res[5] = a;     /* 20+13+6 = 39, then 6-7 wraps to 255 and the loop goes on: the sum is of the C loop, not of the arithmetic one */
    a = 0; for (i = 250; i < 255; i++) a += i;                    res[6] = a;     /* 250..254 = 1260 */
    a = 0; for (i = 251; i <= 254; i++) a++;                      res[7] = a;     /* 4 */
    a = 0; for (w = 0; w < 400; w++) a += (w & 3);                res[8] = a;     /* 100 * 6 = 600 */
    a = 0; for (w = 65530; w < 65535; w++) a++;                   res[9] = a;     /* 5 */
    a = 0; for (s = -5; s < 5; s++) a += s * s;                   res[10] = a;    /* 25+16+9+4+1+0+1+4+9+16 = 85 */
    a = 0; for (s = 5; s >= -5; s--) a += s;                      res[11] = a;    /* 0 */
    a = 0; for (t = -300; t < 300; t += 100) a += t;              res[12] = a;    /* -300 -200 -100 0 100 200 = -300 */
    a = 0; for (q = 1; q < 100000UL; q *= 10) a++;                res[13] = a;    /* not a counting loop: 5 */
    a = 0; for (i = 0; i < 20; i++) { if (i & 1) continue; a += i; }  res[14] = a; /* 0+2+..+18 = 90 */
    a = 0; for (i = 0; i < 200; i++) { if (i == 7) break; a += i; }   res[15] = a; /* 21 */
    res[0] += 0;

    /* the counter read after the loop, so it is not a counting loop */
    for (i = 0; i < 6; i++) ;
    res[0] = res[0] * 1000 + i;                                    /* 45006 */
    for (i = 10; i > 3; i--) ;
    res[1] = res[1] * 1000 + i;                                    /* 110003 */
    for (i = 0; i < 100; i++) if (i == 42) break;
    res[2] = res[2] * 1000 + i;                                    /* 45042 */

    /* the counter changed in the body */
    a = 0; for (i = 0; i < 20; i++) { a++; if (i == 4) i += 10; }  res[3] = res[3] * 1000 + a;  /* 285000 + 7 */
    /* the address of the counter taken in the body */
    a = 0; for (i = 0; i < 12; i++) { a += i; if (i == 3) poke(&i); } res[4] = res[4] * 1000 + a;  /* i: 0,1,2,3->6,7..11: 0+1+2+3+7+8+9+10+11 = 51 */
    /* array indexed by the counter, copying and summing */
    for (i = 0; i < 8; i++) dst[i] = arr[i] * 2;
    a = 0; for (i = 0; i < 8; i++) a += dst[i];                    res[5] = res[5] * 1000 + a;  /* 72 */
    a = 0; for (i = 0; i < 5; i++) a += table[i];                  res[6] = res[6] * 1000 + a;  /* 1500 */
    a = 0; for (i = 7; i > 0; i--) a = a * 2 + arr[i];             res[7] = res[7] * 1000 + (a & 0xFFF);
    /* nested */
    a = 0; for (i = 0; i < 4; i++) for (w = 0; w < 5; w++) a += i * w; res[8] = res[8] * 1000 + a;  /* 6 * 10 = 60 */
    /* a `while` whose `continue` skips the step written at the end of its body is not a counting loop */
    { volatile uint8_t vf = 1; a = 0; i = 0; while (i < 6) { if (vf) { vf = 0; continue; } a++; i += 1; } res[16] = a; }
    { volatile uint8_t vf = 1; a = 0; for (i = 0; i < 6; ) { if (vf) { vf = 0; continue; } a++; i += 1; } res[17] = a; }
    /* a label at the end of the body of a `for` is where `continue` goes */
    a = 0; for (i = 0; i < 5; i++) { if (i == 2) goto skip; a += 10; skip: ; }  res[18] = a;
    a = 0; for (i = 0; i < 5; i++) { if (i == 3) goto skip2; a += 10; skip2: ; if (i == 4) a += 1; }  res[19] = a;
    return 0;
}
