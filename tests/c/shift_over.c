// results: res:12/2 ok:1
// expect: res[0]=0 res[1]=0 res[2]=0 res[3]=0 res[4]=0 res[5]=0 ok=1
// no-oracle
// A count of the width or more, known only at run time, gives 0, or all ones for `>>` of a negative value (manual
// section 5.5; C leaves it undefined, so there is no reference compiler to compare with).
#include <stdint.h>
volatile int res[6];
volatile unsigned char ok;
volatile uint16_t w = 0xFEDC;
volatile int16_t s = -300;
volatile uint32_t l = 0xFEDCBA98;
volatile int32_t t = -70000;

int main(void)
{
    uint8_t n, good = 1;
    uint16_t k;
    for (k = 16; k < 256; k++) {
        n = (uint8_t)k;
        res[0] |= (int)(uint16_t)(w << n);
        res[1] |= (int)(uint16_t)(w >> n);
        if ((int16_t)(s >> n) != -1) good = 0;
        if (k < 32)
            continue;
        res[2] |= (int)((l << n) != 0);
        res[3] |= (int)((l >> n) != 0);
        res[4] |= (int)((t >> n) != -1);
        res[5] |= (int)((l >> n) >> 16);
    }
    ok = good;
    return 0;
}
