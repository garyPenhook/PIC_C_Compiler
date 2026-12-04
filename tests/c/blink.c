// results: seen_tris:1 seen_lat:1 toggles:1 lat_after:1 done:1
// expect: seen_tris=0 seen_lat=160 toggles=8 lat_after=161 done=1
// Device registers (TRISB, LATB) through the compatibility fallback of docs/DIALECT.md; a blink loop with a busy-wait delay.
#ifdef __XC8
#include <cpic.h>
#endif
volatile unsigned char seen_tris, seen_lat, toggles, lat_after, done;

static void delay(unsigned int n)
{
    volatile unsigned int d;
    for (d = 0; d < n; d++)
        ;
}

int main(void)
{
    unsigned char i;

    TRISB = 0x00;               /* all of port B are outputs */
    LATB = 0x00;
    for (i = 0; i < 8; i++) {
        LATB ^= 0x01;           /* read-modify-write of a register */
        delay(20);
        toggles++;
    }
    LATB |= 0xA0;
    seen_tris = TRISB;
    seen_lat = LATB;
    LATB ^= 0x01;
    lat_after = LATB;
    done = 1;
    return 0;
}
