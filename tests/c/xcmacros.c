// results: res:12/4
// expect: res[0]=1 res[1]=0 res[2]=7
// The instruction macros through <xc.h>, which source written for XC8 includes: NOP, CLRWDT, ei and di.
#include <xc.h>
#include "parts.h"
volatile long res[3];
int main(void)
{
    NOP();
    CLRWDT();
    ei();
    res[0] = GLOBAL_ENABLE;
    di();
    res[1] = GLOBAL_ENABLE;
    NOP();
    res[2] = 7;
    return 0;
}
