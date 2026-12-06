// results: res:16/4
// expect: res[0]=1 res[1]=3 res[2]=0 res[3]=5
// The enhanced mid-range core has one interrupt vector (0004h) and no priorities. A flag is set by software (a flag
// is set whatever its enable); the routine counts, clears the flag and returns; `di` and `ei` close and open it.
#include <cpic.h>
volatile long res[4];
volatile unsigned char ticks, shared;

void __interrupt() isr(void)
{
    if (PIE0bits.TMR0IE && PIR0bits.TMR0IF) {
        PIR0bits.TMR0IF = 0;
        ticks++;
        shared += 2;
    }
}

int main(void)
{
    unsigned int n;
    PIE0bits.TMR0IE = 1;
    INTCONbits.GIE = 1;
    PIR0bits.TMR0IF = 1;
    for (n = 0; n < 2000 && ticks == 0; n++) ;
    res[0] = ticks;
    shared = 1;
    PIR0bits.TMR0IF = 1;
    for (n = 0; n < 2000 && ticks == 1; n++) ;
    res[1] = shared;                          /* 1 + 2 */
    INTCONbits.GIE = 0;
    PIR0bits.TMR0IF = 1;                      /* pending, but the interrupts are off */
    for (n = 0; n < 200; n++) ;
    res[2] = ticks - 2;
    INTCONbits.GIE = 1;
    for (n = 0; n < 2000 && ticks == 2; n++) ;
    res[3] = ticks + 2;
    return 0;
}
