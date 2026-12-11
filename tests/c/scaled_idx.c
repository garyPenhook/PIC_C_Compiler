// results: res:40/2
// expect: res[0]=39232 res[1]=44102 res[2]=4709 res[3]=4743 res[4]=14875 res[5]=15222 res[6]=15317 res[7]=21125 res[8]=585 res[9]=48630 res[10]=17036 res[11]=59039 res[12]=33165 res[13]=10 res[14]=64089 res[15]=61474 res[16]=2140
// Indexes scaled by the element size inside counted loops: the product just fits a byte (127 * 2, 85 * 3) and just does not
// (128 * 2, 86 * 3), a loop variable the body changes or reads after the loop, nested loops, copies between arrays and
// through pointers, and a store whose index is worked out before an unrelated statement.
#include <stdint.h>
typedef struct { uint8_t a, b, c; } tri_t;
static int16_t src[140], dst[140];
static tri_t tri[100];
static uint16_t keep[16];
volatile uint8_t vn;
volatile uint16_t res[20];

static uint16_t sum16(const int16_t *p, uint8_t n) { uint16_t s = 0; uint8_t i; for (i = 0; i < n; i++) s += (uint16_t)p[i]; return s; }

static void copy_to(int16_t *d, const int16_t *s, uint8_t hi) {
    uint8_t i;
    for (i = 0; i <= hi; i++) d[i] = s[i];
}

int main(void) {
    uint8_t i, j, n;
    uint16_t t;
    for (i = 0; i < 140; i++) src[i] = (int16_t)(i * 37 + 5);
    for (i = 0; i < 100; i++) { tri[i].a = i; tri[i].b = (uint8_t)(i * 3); tri[i].c = (uint8_t)(i + 7); }
    n = vn;
    for (i = 0; i < 128; i++) dst[i] = src[i];
    res[0] = sum16(dst, 128);
    for (i = 0; i < 129; i++) dst[i] = src[i] + 1;
    res[1] = sum16(dst, 129);
    for (i = 0; i <= 127; i++) dst[i] = src[i] ^ 0x55;
    res[2] = dst[127] ^ dst[0];
    for (i = 0; i <= 128; i++) dst[i] = src[i] + 2;
    res[3] = dst[128];
    t = 0; for (i = 0; i <= 84; i++) t += tri[i].b + tri[i].c;
    res[4] = t;
    t = 0; for (i = 0; i <= 85; i++) t += tri[i].b + tri[i].c;
    res[5] = t;
    t = 0; for (i = 0; i <= 86; i++) t += tri[i].b + tri[i].c;
    res[6] = t;
    t = 0; for (i = 0; i < 99; i++) t += tri[i + 1].a * 2 + tri[i].b;
    res[7] = t;
    copy_to(dst, src, 5); res[8] = sum16(dst, 6);
    copy_to(dst + 1, src + 3, 126); res[9] = sum16(dst, 128);
    for (i = 0; i < 6; i++) for (j = 0; j < 6; j++) keep[(uint8_t)(i * 2 + j % 2)] += (uint16_t)(src[i * 2 + j] + j);
    t = 0; for (i = 0; i < 16; i++) t += keep[i] * (i + 1);
    res[10] = t;
    for (i = 0; i < 100; i += 3) { src[i] = (int16_t)(i * 2); }
    res[11] = sum16(src, 100);
    for (i = 0; i < 50; i++) { if (i == 20) i += 5; dst[i] = src[i]; }
    res[12] = sum16(dst, 50);
    for (i = 0; i < 10; i++) dst[i] = src[i];
    res[13] = i;
    for (i = 0; i < 100; i++) { int16_t k = src[i]; n = (uint8_t)(n + 1); dst[i] = k + n; }
    res[14] = sum16(dst, 100);
    for (i = 0; i < 100; i++) { int16_t k = src[i]; i = (uint8_t)(i + 1); dst[i] = k; }
    res[15] = sum16(dst, 100);
    for (i = 0; i < 10; i++) { dst[i] = src[i]; n = i; src[n] = (int16_t)(src[n] + 1); }
    res[16] = sum16(dst, 10) + sum16(src, 10);
    return 0;
}
