// results: bad:2/2 seen:2/2
// expect: bad=0 seen=1
// no-oracle
// di() while a fast timer interrupts: afterwards the enable is clear, whenever the request arrives. On the controller of
// the Q10 an interrupt taken as the bit is cleared returns with it set again, so di() has to look.
#include <cpic.h>
#include "parts.h"
#if defined(PART_Q41)
#pragma config MVECEN = OFF
#endif

volatile unsigned int bad, seen;
static volatile unsigned char ticks, from, to;

void __interrupt() isr(void)
{
    TMR0_FLAG = 0;
    ticks++;
#if defined(PART_K22)
    TMR0L = 160;
#endif
}

int main(void)
{
    unsigned int i;
    unsigned char k;
#if defined(PART_K22)
    T0CON = 0xC8;           /* on, 8-bit, FOSC/4, 1:1; the period is the reload in isr() */
#else
    T0CON1 = 0x40;          /* FOSC/4, synchronised, 1:1 */
    TMR0H = 96;             /* 8-bit mode: the period */
    T0CON0 = 0x80;          /* on */
#endif
    TMR0_FLAG = 0;
    TMR0_ENABLE = 1;
    ei();
    for (i = 0; i < 1500; i++) {
        for (k = i % 13; k; k--)
            NOP();
        to = from;          /* a two-cycle instruction before di(): a request in its first cycle gets through */
        di();
        if (GLOBAL_ENABLE)
            bad++;
        ei();
    }
    di();
    seen = ticks != 0;
    return 0;
}
