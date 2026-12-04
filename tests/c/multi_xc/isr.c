#include "board.h"
#pragma config MCLRE = EXTMCLR

volatile unsigned char ticks;
const unsigned char font[] = { 'A', 'B', 'C' };

void __interrupt() isr(void)
{
    if (PIE0bits.TMR0IE && PIR0bits.TMR0IF) {
        PIR0bits.TMR0IF = 0;
        ticks++;
    }
}

void pins(void) { TRISB = 0; LATBbits.LATB0 = 1; __delay_us(5); }
void format(int v) { sprintf(text, "%d!", v); }
