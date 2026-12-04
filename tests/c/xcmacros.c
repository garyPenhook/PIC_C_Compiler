// results: res:12/4
// expect: res[0]=1 res[1]=0 res[2]=7
// The instruction macros of <xc.h>: NOP, CLRWDT, ei and di.
#include <xc.h>
volatile long res[3];
int main(void)
{
    NOP();
    CLRWDT();
    ei();
    res[0] = INTCONbits.GIE;
    di();
    res[1] = INTCONbits.GIE;
    NOP();
    res[2] = 7;
    return 0;
}
