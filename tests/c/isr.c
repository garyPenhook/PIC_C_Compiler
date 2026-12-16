// results: res:24/4
// expect: res[0]=1 res[1]=1 res[2]=2 res[3]=0 res[4]=1 res[5]=2
// Dual priority (IPEN = 1): Timer1 is the low-priority source, Timer0 the high one. A flag is set by software (a flag is
// set whatever its enable, DS40002043F p.194); the vectors are 0008h and 0018h.
#include <cpic.h>
#include "parts.h"
#if defined(PART_Q41)
#pragma config MVECEN = OFF
#endif
volatile long res[6];
volatile unsigned char hi, lo, order;

void __interrupt(high_priority) isr_hi(void)
{
    if (TMR0_ENABLE && TMR0_FLAG) {
        TMR0_FLAG = 0;
        hi++;
        if (order == 0) order = 1;
    }
}

void __interrupt(low_priority) isr_lo(void)
{
    if (TMR1_ENABLE && TMR1_FLAG) {
        TMR1_FLAG = 0;
        lo++;
        if (order == 0) order = 2;
    }
}

int main(void)
{
    unsigned int n;
    PRIORITIES_ON();
    TMR0_PRIORITY = 1;
    TMR1_PRIORITY = 0;
    TMR0_ENABLE = 1;
    TMR1_ENABLE = 1;
    HIGH_ENABLE = 1;
    LOW_ENABLE = 1;
    TMR1_FLAG = 1;                      /* low priority */
    for (n = 0; n < 2000 && lo == 0; n++) ;
    res[0] = lo;
    TMR0_FLAG = 1;                      /* high priority */
    for (n = 0; n < 2000 && hi == 0; n++) ;
    res[1] = hi;
    res[2] = order + 1 - 1 + 0;               /* the low one came first */
    res[3] = TMR0_FLAG;
    res[4] = TMR1_FLAG + 1;
    res[5] = lo + hi;
    return 0;
}
