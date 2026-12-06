// results: hits:2 seen:2 done:2
// expect: hits=3 seen=1 done=1
// An interrupt routine of the dsPIC33 is named after its source (T1, INT0, U1RX, ...; XC-DSC's `_T1Interrupt` is accepted
// too): the linker script's vector table calls `__T1Interrupt`. A routine runs when its flag and enable bit are set and
// interrupts are enabled, returns with retfie, and the main line goes on with its registers intact.
#include <xc.h>

volatile unsigned int hits, seen, done;

void __interrupt() T1(void)
{
    IFS0bits.T1IF = 0;
    hits++;
}

static unsigned int mix(unsigned int a, unsigned int b) { return (a << 3) ^ (b + 7); }

int main(void)
{
    unsigned int acc = 5, i;
    IEC0bits.T1IE = 1;
    ei();
    for (i = 0; i < 3; i++) {
        IFS0bits.T1IF = 1;
        while (hits == i)
            ;
        acc = mix(acc, i);
    }
    di();
    IFS0bits.T1IF = 1;                  /* disabled: not taken */
    for (i = 0; i < 20; i++)
        acc += 0;
    seen = IFS0bits.T1IF;
    done = acc == mix(mix(mix(5, 0), 1), 2);
    if (!done)
        seen = 99;
    done = 1;
    return 0;
}
