// results: bad:2/2 seen:2/2
// expect: bad=0 seen=1
// no-oracle
// di() while a fast timer interrupts: afterwards the enable is clear, whenever the request arrives. On the controller of
// the Q10 an interrupt taken as the bit is cleared returns with it set again, so di() has to look.
#include <cpic.h>

volatile unsigned int bad, seen;
static volatile unsigned char ticks, from, to;

void __interrupt() isr(void)
{
    PIR0bits.TMR0IF = 0;
    ticks++;
}

int main(void)
{
    unsigned int i;
    unsigned char k;
    T0CON1 = 0x40;          /* FOSC/4, synchronised, 1:1 */
    TMR0H = 96;             /* 8-bit mode: the period */
    T0CON0 = 0x80;          /* on */
    PIR0bits.TMR0IF = 0;
    PIE0bits.TMR0IE = 1;
    ei();
    for (i = 0; i < 1500; i++) {
        for (k = i % 13; k; k--)
            NOP();
        to = from;          /* a two-cycle instruction before di(): a request in its first cycle gets through */
        di();
        if (INTCONbits.GIE)
            bad++;
        ei();
    }
    di();
    seen = ticks != 0;
    return 0;
}
