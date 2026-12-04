// results: res:20/4
// expect: res[0]=3 res[1]=1 res[2]=2 res[3]=51 res[4]=65
// also: isr.c
// A program in two files that both include <cpic.h> and <stdio.h>: one set of registers, one `printf`, the interrupt
// routine and the table in the second file, and `extern` names that nothing defines or uses.
#include "board.h"
#pragma config WDTE = OFF
volatile long res[5];
char text[24];

void putch(char c) { (void)c; }

int main(void)
{
    unsigned int n;
    unsigned char i;
    PIE0bits.TMR0IE = 1;
    INTCONbits.PEIE = 1;
    INTCONbits.GIE = 1;
    for (n = 0; n < 3; n++) {
        PIR0bits.TMR0IF = 1;
        while (ticks == n) ;
    }
    INTCONbits.GIE = 0;
    res[0] = ticks;
    pins();
    res[1] = LATBbits.LATB0;
    res[2] = LATB >> 0 & 3 ? 2 : 0;
    __delay_us(5);
    format(42);
    for (i = 0; text[i]; i++) ;
    res[3] = text[1] + i - 2;
    res[4] = font[i - 3];
    sprintf(text, "%d", 5);
    printf("%d\n", 1);
    return 0;
}
