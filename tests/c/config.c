// results: res:4/4
// expect: res[0]=1
// `#pragma config`: settings by name and by number, and a whole register. The program must still run.
#include <cpic.h>
#pragma config FEXTOSC = OFF, RSTOSC = HFINTOSC_64MHZ
#pragma config "WDTE = OFF"
#pragma config CONFIG1H = 0xFF
volatile long res[1];
int main(void)
{
    res[0] = 1;
    return 0;
}
