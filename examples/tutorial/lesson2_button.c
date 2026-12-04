/* Tutorial 2: the LED on RB0 follows a button on RB1 */
#include <cpic.h>

#pragma config FEXTOSC = OFF, RSTOSC = HFINTOSC_64MHZ, WDTE = OFF

int main(void)
{
    ANSELBbits.ANSELB1 = 0;         /* digital input buffer on (the reset state is analog) */
    TRISBbits.TRISB1 = 1;           /* RB1 is an input */
    TRISBbits.TRISB0 = 0;           /* RB0 is an output */
    for (;;)
        LATBbits.LATB0 = PORTBbits.RB1;
}
