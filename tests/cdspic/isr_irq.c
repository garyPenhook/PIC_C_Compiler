// results: hits:2 done:2
// expect: hits=2 done=1
// `irq(SOURCE)` names the interrupt source or trap a routine serves, so the routine may have any name.
#include <xc.h>

volatile unsigned int hits, done;

void __interrupt(irq(T1)) on_timer(void)
{
    IFS0bits.T1IF = 0;
    hits++;
}

int main(void)
{
    IEC0bits.T1IE = 1;
    ei();
    IFS0bits.T1IF = 1;
    while (hits < 1)
        ;
    IFS0bits.T1IF = 1;
    while (hits < 2)
        ;
    di();
    done = 1;
    return 0;
}
