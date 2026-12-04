/* Blinks the LED on RB0: PIC18F27Q10, any clock.
   Build:  cpic examples/blink.c --device 18F27Q10 -o blink.hex
   The register names come from the device header. */
#include <cpic.h>

static void wait(unsigned int n)
{
    volatile unsigned int d;
    for (d = 0; d < n; d++)
        ;
}

int main(void)
{
    TRISB = 0xFE;               /* RB0 is an output, the rest inputs */
    for (;;) {
        LATB ^= 0x01;
        wait(30000u);
    }
}
