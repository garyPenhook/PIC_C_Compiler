// results: res:24/4
// expect: res[0]=15 res[1]=1 res[2]=1 res[3]=0 res[4]=2 res[5]=1
// <cpic.h>: the device header of the part, with its register objects, bit-field views and `__bit` flags.
#include <cpic.h>
volatile long res[6];

int main(void)
{
    TRISC = 0x0F;                 /* RC0-RC3 inputs, the rest outputs */
    res[0] = TRISC & 0x0F;
    LATCbits.LATC0 = 1;
    res[1] = LATC & 1;
    res[2] = LATCbits.LATC0;
    LATCbits.LATC0 = 0;
    res[3] = LATCbits.LATC0;
    LATC = 0x00;
    LATCbits.LATC1 = 1;
    res[4] = LATC;
    res[5] = TRISCbits.TRISC0;
    return 0;
}
