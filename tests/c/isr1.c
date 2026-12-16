// results: res:12/4
// expect: res[0]=3 res[1]=0 res[2]=7
// Single vector (IPEN = 0, all interrupts at 0008h): the routine checks its source, clears the flag and counts.
// Peripheral interrupts need PEIE as well as GIE in this mode (DS40002043F p.193, 15.6).
#include <cpic.h>
#include "parts.h"
#if defined(PART_Q41)
#pragma config MVECEN = OFF
#endif
volatile long res[3];
volatile unsigned char ticks;

void __interrupt() isr(void)
{
    if (TMR0_ENABLE && TMR0_FLAG) {
        TMR0_FLAG = 0;
        ticks++;
    }
}

int main(void)
{
    unsigned int n;
    TMR0_ENABLE = 1;
    PERIPHERALS_ON();
    GLOBAL_ENABLE = 1;
    for (n = 0; n < 3; n++) {
        TMR0_FLAG = 1;
        while (ticks == n) ;
    }
    res[0] = ticks;
    res[1] = TMR0_FLAG;
    GLOBAL_ENABLE = 0;
    res[2] = ticks + 4;
    return 0;
}
