// results: res:96/2
// expect: res[0]=6 res[1]=6 res[2]=1 res[3]=1 res[4]=41 res[5]=107 res[6]=109 res[7]=35712 res[8]=8 res[9]=65533 res[10]=109 res[11]=41 res[12]=1 res[13]=6 res[14]=6 res[15]=12 res[16]=32 res[17]=2200 res[18]=2202 res[19]=38929 res[20]=2 res[21]=65530 res[22]=1000 res[23]=9 res[24]=1 res[25]=6 res[26]=6 res[27]=6 res[28]=36 res[29]=4200 res[30]=4200 res[31]=7857 res[32]=4 res[33]=0 res[34]=2000 res[35]=3 res[36]=1 res[37]=6 res[38]=6 res[39]=9 res[40]=29 res[41]=6200 res[42]=6201 res[43]=42321 res[44]=5 res[45]=65533 res[46]=3000 res[47]=6
// A conditional expression assigned to a variable: each arm writes the variable itself. Arms that read the variable they
// assign, nested and chained conditionals, pointers and 8-, 16- and 32-bit values.
#include <stdint.h>
typedef struct { uint8_t b[4]; uint8_t h; } rb_t;
static rb_t q1 = {{1, 2, 3, 4}, 0}, q2 = {{5, 6, 7, 8}, 1};
volatile uint8_t v, u;
volatile uint16_t w;
volatile uint32_t l;
volatile uint16_t res[48];

static uint8_t first(rb_t *r) { return r->b[0] + r->h; }

static void run(uint8_t k) {
    volatile uint16_t *res_ = res + k * 12;
    rb_t *p = v ? &q1 : &q2;
    uint8_t a = u + 2;
    uint16_t x = w + 100;
    uint32_t y = l + 70000UL;
    int8_t s = (int8_t)(u - 3);
    res_[0] = first(p);
    p = v ? &q2 : p;
    res_[1] = first(p);
    p = u ? p : &q1;
    res_[2] = first(p);
    a = v ? a + 1 : a - 1;
    res_[3] = a;
    a = (u > 5) ? ((v > 5) ? a + 10 : a + 20) : ((v > 5) ? a + 30 : a + 40);
    res_[4] = a;
    x = v ? x * 2 : x + 7;
    res_[5] = x;
    x = (v > 3) ? x : (v > 1) ? x + 1 : x + 2;
    res_[6] = x;
    y = v ? y + 1 : y << 3;
    res_[7] = (uint16_t)y;
    res_[8] = (uint16_t)(y >> 16);
    s = (u > 0) ? -s : s;
    res_[9] = (uint16_t)(int16_t)s;
    x = v ? w : (uint16_t)(x - w);
    res_[10] = x;
    a = v ? u : a;
    res_[11] = a;
}

int main(void) {
    uint8_t k;
    static const uint8_t vs[4] = {0, 1, 7, 2}, us[4] = {0, 9, 3, 6};
    for (k = 0; k < 4; k++) {
        v = vs[k]; u = us[k]; w = (uint16_t)(k * 1000); l = k * 100000UL;
        run(k);
    }
    return 0;
}
