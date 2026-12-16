// results: r:2/1
// also: xc8_powerup_boot.S
// expect: r[0]=90 r[1]=7
// XC8's `powerup` routine, in an assembly module: it runs before the start-up code, which then initialises `seven`.
#include <xc.h>
#include "parts.h"
#if defined(PART_Q41)
#pragma config MVECEN = OFF
#endif

volatile unsigned char mark __at(0x500);
volatile unsigned char seven = 7;
volatile unsigned char r[2];

// never enabled: it is here for the layout, the jump to `powerup` having to fit below the vector
void __interrupt() isr(void) { r[0] = 0; }

int main(void)
{
    r[0] = mark;
    r[1] = seven;
    return 0;
}
