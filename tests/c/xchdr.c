// results: res:24/4
// expect: res[0]=15 res[1]=1 res[2]=1 res[3]=0 res[4]=2 res[5]=1
// <cpic.h>: the device header of the part, with its register objects, bit-field views and `__bit` flags.
#include <cpic.h>
volatile long res[6];

int main(void)
{
    TRISB = 0x0F;                 /* RB0-RB3 inputs, the rest outputs */
    res[0] = TRISB & 0x0F;
    LATBbits.LATB0 = 1;
    res[1] = LATB & 1;
    res[2] = LATBbits.LATB0;
    LATBbits.LATB0 = 0;
    res[3] = LATBbits.LATB0;
    LATB = 0x00;
    LATBbits.LATB1 = 1;
    res[4] = LATB;
    res[5] = TRISBbits.TRISB0;
    return 0;
}
