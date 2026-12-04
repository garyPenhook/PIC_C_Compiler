/* Tutorial 1: blink an LED on RB0 */
#include <cpic.h>

#pragma config FEXTOSC = OFF, RSTOSC = HFINTOSC_64MHZ, WDTE = OFF

#define _XTAL_FREQ 64000000

int main(void)
{
    TRISBbits.TRISB0 = 0;           /* RB0 is an output */
    for (;;) {
        LATBbits.LATB0 = 1;
        __delay_ms(500);
        LATBbits.LATB0 = 0;
        __delay_ms(500);
    }
}
