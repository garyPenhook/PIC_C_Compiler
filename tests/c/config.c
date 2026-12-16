// results: res:4/4
// expect: res[0]=1
// `#pragma config`: settings by name and by number, and a whole register. The program must still run.
#include <cpic.h>
#include "parts.h"
#if defined(PART_K22)
#pragma config FOSC = INTIO67, PLLCFG = OFF
#pragma config "WDTEN = OFF"
#pragma config CONFIG4L = 0x85
#else
#pragma config FEXTOSC = OFF, RSTOSC = HFINTOSC_64MHZ
#pragma config "WDTE = OFF"
#if defined(PART_Q41)
#pragma config CONFIG2 = 0xFF
#else
#pragma config CONFIG1H = 0xFF
#endif
#endif
volatile long res[1];
int main(void)
{
    res[0] = 1;
    return 0;
}
