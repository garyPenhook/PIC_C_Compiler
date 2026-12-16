#include "board.h"
#include "../parts.h"
#pragma config MCLRE = EXTMCLR

volatile unsigned char ticks;
const unsigned char font[] = { 'A', 'B', 'C' };

void __interrupt() isr(void)
{
    if (TMR0_ENABLE && TMR0_FLAG) {
        TMR0_FLAG = 0;
        ticks++;
    }
}

void pins(void) { TRISC = 0; LATCbits.LATC0 = 1; __delay_us(5); }
void format(int v) { sprintf(text, "%d!", v); }
