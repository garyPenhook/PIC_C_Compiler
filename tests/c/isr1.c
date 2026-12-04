// results: res:12/4
// expect: res[0]=3 res[1]=0 res[2]=7
// Single vector (IPEN = 0, all interrupts at 0008h): the routine checks its source, clears the flag and counts.
// Peripheral interrupts need PEIE as well as GIE in this mode (DS40002043F p.193, 15.6).
#include <cpic.h>
volatile long res[3];
volatile unsigned char ticks;

void __interrupt() isr(void)
{
    if (PIE0bits.TMR0IE && PIR0bits.TMR0IF) {
        PIR0bits.TMR0IF = 0;
        ticks++;
    }
}

int main(void)
{
    unsigned int n;
    PIE0bits.TMR0IE = 1;
    INTCONbits.PEIE = 1;
    INTCONbits.GIE = 1;
    for (n = 0; n < 3; n++) {
        PIR0bits.TMR0IF = 1;
        while (ticks == n) ;
    }
    res[0] = ticks;
    res[1] = PIR0bits.TMR0IF;
    INTCONbits.GIE = 0;
    res[2] = ticks + 4;
    return 0;
}
