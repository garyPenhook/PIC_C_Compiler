// results: res:40/2
// expect: res[0]=22297 res[1]=56479 res[2]=33458 res[3]=210 res[4]=5202 res[5]=6086 res[6]=2705 res[7]=2108 res[8]=62701 res[9]=2765 res[10]=11698 res[11]=20560
// Elements copied into a small local array picked by a byte variable, from a pointer, a global array or another local
// array (2- and 4-byte elements, a 3-byte structure, arrays over 128 bytes, an index that is an expression), and a loaded
// value stored in the next statement.
#include <stdint.h>
typedef struct { uint8_t a, b, c; } tri_t;
static int16_t g16[40];
static int32_t g32[20];
static tri_t gt[20];
volatile uint8_t vn;
volatile uint16_t res[20];

static int16_t via_ptr(const int16_t *v) {
    int16_t a[5]; uint8_t i;
    for (i = 0; i < 5; i++) a[i] = v[i];
    return a[0] + a[1] * 2 + a[2] * 3 + a[3] * 5 + a[4] * 7;
}
static int32_t via_ptr32(const int32_t *v, uint8_t n) {
    int32_t a[6]; uint8_t i; int32_t s = 0;
    for (i = 0; i < n; i++) a[i] = v[i];
    for (i = 0; i < n; i++) s += a[i] * (i + 1);
    return s;
}
static uint16_t via_tri(tri_t *v) {
    tri_t a[4]; uint8_t i; uint16_t s = 0;
    for (i = 0; i < 4; i++) a[i] = v[i];
    for (i = 0; i < 4; i++) s += a[i].a + a[i].b * 3 + a[i].c * 5;
    return s;
}
static int16_t big(const int16_t *v) {
    int16_t a[70]; uint8_t i; int16_t s = 0;
    for (i = 0; i < 70; i++) a[i] = v[i % 40];
    for (i = 0; i < 70; i += 7) s += a[i];
    return s;
}
static int16_t local_to_local(void) {
    int16_t a[6], b[6]; uint8_t i;
    for (i = 0; i < 6; i++) a[i] = (int16_t)(i * 300 - 500);
    for (i = 0; i < 6; i++) b[i] = a[5 - i];
    for (i = 1; i < 6; i++) b[i] = b[i - 1] + a[i];
    return b[5] ^ b[2];
}
static int16_t shifted(int16_t *p, uint8_t n) {
    uint8_t i;
    for (i = 0; i + 1 < n; i++) p[i] = p[i + 1];
    return p[0] + p[n - 2];
}
static int16_t index_expr(const int16_t *v, uint8_t k) {
    int16_t a[8]; uint8_t i;
    for (i = 0; i < 4; i++) { a[i + 1] = v[i + k]; a[i + 4] = v[k - i + 3]; }
    return a[1] + a[2] * 2 + a[3] * 3 + a[4] * 5 + a[5] * 7 + a[6] * 11 + a[7] * 13;
}

int main(void) {
    uint8_t i;
    for (i = 0; i < 40; i++) g16[i] = (int16_t)(i * 211 - 3000);
    for (i = 0; i < 20; i++) { g32[i] = (int32_t)i * 100003L - 700000L; gt[i].a = i; gt[i].b = (uint8_t)(i * 7); gt[i].c = (uint8_t)(255 - i); }
    res[0] = (uint16_t)via_ptr(g16);
    res[1] = (uint16_t)via_ptr(g16 + 9);
    res[2] = (uint16_t)via_ptr32(g32, 6);
    res[3] = (uint16_t)via_ptr32(g32 + 5, 4);
    res[4] = via_tri(gt);
    res[5] = via_tri(gt + 13);
    res[6] = (uint16_t)big(g16);
    res[7] = (uint16_t)local_to_local();
    res[8] = (uint16_t)shifted(g16 + 3, 9);
    res[9] = g16[3] ^ g16[10];
    res[10] = (uint16_t)index_expr(g16, 6);
    res[11] = (uint16_t)index_expr(g16 + 2, 5);
    return 0;
}
