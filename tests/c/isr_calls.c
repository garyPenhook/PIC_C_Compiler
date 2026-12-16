// results: res:24/4
// expect: res[0]=39 res[1]=3 res[2]=36 res[3]=1 res[4]=1 res[5]=9
// An interrupt routine that calls functions. What it reaches has storage of its own and nothing else overlays it; the
// registers those functions use (FSR0, the multiplier, TBLPTR through a program-memory table, the scratch bytes) are saved.
// The main line runs similar code while interrupts arrive.
#include <cpic.h>
#include "parts.h"
#if defined(PART_Q41)
#pragma config MVECEN = OFF
#endif
volatile long res[6];
volatile unsigned int total;
volatile unsigned char ticks;
static const unsigned char table[4] = { 5, 6, 7, 8 };
static unsigned char arr[4] = { 1, 2, 3, 4 };
static unsigned char tmp[4];

static unsigned int mix(unsigned int a, unsigned char i)
{
    tmp[i & 3] = (unsigned char)a;               /* FSR0 */
    return a * 3u + table[i & 3];                /* the multiplier and TBLPTR */
}

static void step(void)
{
    total = total + mix(ticks, ticks);
}

void __interrupt() isr(void)
{
    if (TMR0_ENABLE && TMR0_FLAG) {
        TMR0_FLAG = 0;
        ticks++;
        step();
    }
}

static unsigned int main_work(unsigned char n)
{
    unsigned int s = 0;
    unsigned char i, j;
    unsigned char *p = arr;
    for (i = 0; i < n; i++) {
        for (j = 0; j < 4; j++)
        {
            if (i == 0 && j == 1)
                TMR0_FLAG = 1;     /* the interrupt arrives in the middle of this walk */
            s += p[j] * (unsigned int)(j + 1);
        }
    }
    return s;
}

int main(void)
{
    unsigned int w, x;
    TMR0_ENABLE = 1;
    PERIPHERALS_ON();
    GLOBAL_ENABLE = 1;
    w = main_work(1);                  /* 1*1+2*2+3*3+4*4 = 30, an interrupt in the middle */
    while (ticks == 0) ;
    TMR0_FLAG = 1;
    while (ticks == 1) ;
    TMR0_FLAG = 1;
    while (ticks == 2) ;
    GLOBAL_ENABLE = 0;
    res[0] = total;                    /* (1*3+6) + (2*3+7) + (3*3+8) = 9 + 13 + 17 */
    x = w;
    res[1] = ticks;
    res[2] = x + 6;
    res[3] = tmp[1] == 1;              /* the interrupt wrote the elements */
    res[4] = tmp[3] == 3;
    res[5] = ticks * 3;
    return 0;
}
