// results: ticks:2/2
// expect: ticks=5
// no-halt
// no-oracle
/* Tutorial 3: Timer0 interrupt counts overflows */
#include <cpic.h>

#pragma config FEXTOSC = OFF, RSTOSC = HFINTOSC_64MHZ, WDTE = OFF

volatile unsigned int ticks;

void __interrupt() isr(void)
{
    if (PIR0bits.TMR0IF) {
        PIR0bits.TMR0IF = 0;        /* the flag is cleared by software */
        ticks++;
    }
}

int main(void)
{
    T0CON1 = 0x43;                  /* T0CS = 010 (FOSC/4), T0ASYNC = 0, T0CKPS = 0011 (1:8) */
    T0CON0 = 0x90;                  /* T0EN = 1, T016BIT = 1, T0OUTPS = 0000 (1:1) */
    PIR0bits.TMR0IF = 0;
    PIE0bits.TMR0IE = 1;
    INTCONbits.GIE = 1;
    TRISBbits.TRISB0 = 0;
    for (;;) {
        unsigned int t;
        di();
        t = ticks;
        ei();
        LATBbits.LATB0 = (t >> 4) & 1;
    }
}
