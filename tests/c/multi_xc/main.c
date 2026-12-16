// results: res:20/4
// expect: res[0]=3 res[1]=1 res[2]=2 res[3]=51 res[4]=65
// also: isr.c
// A program in two files that both include <cpic.h> and <stdio.h>: one set of registers, one `printf`, the interrupt
// routine and the table in the second file, and `extern` names that nothing defines or uses.
#include "board.h"
#include "../parts.h"
#if defined(PART_Q41)
#pragma config MVECEN = OFF
#endif
#if defined(_18F23K22) || defined(_18F24K22) || defined(_18F25K22) || defined(_18F26K22) || defined(_18F43K22) || \
    defined(_18F44K22) || defined(_18F45K22) || defined(_18F46K22)
#pragma config WDTEN = OFF
#else
#pragma config WDTE = OFF
#endif
volatile long res[5];
char text[24];

void putch(char c) { (void)c; }

int main(void)
{
    unsigned int n;
    unsigned char i;
    TMR0_ENABLE = 1;
    PERIPHERALS_ON();
    GLOBAL_ENABLE = 1;
    for (n = 0; n < 3; n++) {
        TMR0_FLAG = 1;
        while (ticks == n) ;
    }
    GLOBAL_ENABLE = 0;
    res[0] = ticks;
    pins();
    res[1] = LATCbits.LATC0;
    res[2] = LATC >> 0 & 3 ? 2 : 0;
    __delay_us(5);
    format(42);
    for (i = 0; text[i]; i++) ;
    res[3] = text[1] + i - 2;
    res[4] = font[i - 3];
    sprintf(text, "%d", 5);
    printf("%d\n", 1);
    return 0;
}
