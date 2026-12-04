// results: res:24/4
// expect: res[0]=1 res[1]=1 res[2]=2 res[3]=0 res[4]=1 res[5]=2
// Dual priority (IPEN = 1): Timer1 is the low-priority source, Timer0 the high one. A flag is set by software (a flag is
// set whatever its enable, DS40002043F p.194); the vectors are 0008h and 0018h.
#include <cpic.h>
volatile long res[6];
volatile unsigned char hi, lo, order;

void __interrupt(high_priority) isr_hi(void)
{
    if (PIE0bits.TMR0IE && PIR0bits.TMR0IF) {
        PIR0bits.TMR0IF = 0;
        hi++;
        if (order == 0) order = 1;
    }
}

void __interrupt(low_priority) isr_lo(void)
{
    if (PIE4bits.TMR1IE && PIR4bits.TMR1IF) {
        PIR4bits.TMR1IF = 0;
        lo++;
        if (order == 0) order = 2;
    }
}

int main(void)
{
    unsigned int n;
    INTCONbits.IPEN = 1;
    IPR0bits.TMR0IP = 1;
    IPR4bits.TMR1IP = 0;
    PIE0bits.TMR0IE = 1;
    PIE4bits.TMR1IE = 1;
    INTCONbits.GIEH = 1;
    INTCONbits.GIEL = 1;
    PIR4bits.TMR1IF = 1;                      /* low priority */
    for (n = 0; n < 2000 && lo == 0; n++) ;
    res[0] = lo;
    PIR0bits.TMR0IF = 1;                      /* high priority */
    for (n = 0; n < 2000 && hi == 0; n++) ;
    res[1] = hi;
    res[2] = order + 1 - 1 + 0;               /* the low one came first */
    res[3] = PIR0bits.TMR0IF;
    res[4] = PIR4bits.TMR1IF + 1;
    res[5] = lo + hi;
    return 0;
}
