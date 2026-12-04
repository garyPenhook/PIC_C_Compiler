// results: res:4/2
// no-oracle
#include <cpic.h>
#define _XTAL_FREQ 64000000
volatile unsigned res[2];
int main(void)
{
    unsigned char n = 3;
    __delay_us(10);
    __delay_ms(2);
    __delay_us(n);
    res[0] = 1;
    return 0;
}
