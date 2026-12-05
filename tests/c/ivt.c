// results: fail:2 count:2 done:2
// no-oracle
// expect: fail=0 count=12 done=1
// The vectored interrupt controller (XC8 DS-50002737L 5.9.1.4; DS40002214G 11.3): a routine for each source, one routine for
// two sources that is told which called it, a `default` routine, two priorities, a table away from 000008h, and a function
// the routines share with the main line. The sources are raised from timer flags: the MPLAB X simulator (6.35) does not take
// the software interrupt, vector 0.
#include <xc.h>
#include "conf.h"

volatile unsigned char timer0, soft, timers, odd_source, last_source, high_seen_low;
volatile unsigned char in_low;
volatile unsigned char wsave, bsave;

static unsigned char bump(unsigned char x) { return x + 1; }

void __interrupt(irq(TMR0), base(0x100)) on_timer0(void)
{
    PIR3bits.TMR0IF = 0;
    timer0 = bump(timer0);
    if (in_low)
        high_seen_low = 1;
}

void __interrupt(__irq(IRQ_TMR3, TMR2), __base(0x100), low_priority) on_two(unsigned char source)
{
    unsigned char i;
    in_low = 1;
    if (source == IRQ_TMR3) {
        PIR4bits.TMR3IF = 0;
        soft = bump(soft);
        PIR3bits.TMR0IF = 1;            /* the high-priority routine comes in between */
        for (i = 0; i < 4; i++)
            ;
    } else if (source == IRQ_TMR2) {
        PIR3bits.TMR2IF = 0;
        timers = bump(timers);
    } else {
        odd_source = 1;
    }
    last_source = source;
    in_low = 0;
}

volatile unsigned char other, other_source;
void __interrupt(irq(default), base(0x100), low_priority) other_sources(unsigned char n)
{
    other_source = n;
    PIR3bits.TMR1IF = 0;
    other++;
}

int main(void)
{
    volatile unsigned char i;
    IPR4bits.TMR3IP = 0;
    IPR3bits.TMR2IP = 0;
    IPR3bits.TMR1IP = 0;
    PIE3bits.TMR0IE = 1;
    PIE4bits.TMR3IE = 1;
    PIE3bits.TMR2IE = 1;
    PIE3bits.TMR1IE = 1;
    INTCON0bits.GIEL = 1;
    ei();
    PIR3bits.TMR0IF = 1;
    for (i = 0; i < 20; i++) ;
    CHECK(timer0 == 1 && soft == 0);
    PIR4bits.TMR3IF = 1;
    for (i = 0; i < 40; i++) ;
    CHECK(soft == 1 && last_source == IRQ_TMR3);
    CHECK(timer0 == 2 && high_seen_low == 1);
    PIR3bits.TMR2IF = 1;
    for (i = 0; i < 20; i++) ;
    CHECK(timers == 1 && last_source == IRQ_TMR2 && !odd_source);
    PIR3bits.TMR1IF = 1;
    for (i = 0; i < 20; i++) ;
    CHECK(other == 1 && other_source == IRQ_TMR1);
    CHECK(IVTBASEL == 0x00 && IVTBASEH == 0x01 && IVTBASEU == 0);
    CHECK(bump(41) == 42);
    CHECK(timer0 == 2 && soft == 1 && timers == 1);
    /* the interrupted code finds `WREG` and `BSR` as it left them, although the controller put the vector number in `WREG` */
    asm("movlb 5");
    asm("movlw 0x5A");
    asm("bsf PIR3, 7, c");              /* TMR0IF */
    asm("nop");
    asm("nop");
    asm("nop");
    asm("movff WREG, C_wsave");
    asm("movff BSR, C_bsave");
    CHECK(timer0 == 3 && wsave == 0x5A && bsave == 5);
    asm("movlb 5");
    asm("movlw 0xA5");
    asm("bsf PIR3, 3, c");              /* TMR2IF: the routine with the source number */
    asm("nop");
    asm("nop");
    asm("nop");
    asm("movff WREG, C_wsave");
    asm("movff BSR, C_bsave");
    CHECK(timers == 2 && wsave == 0xA5 && bsave == 5);
    CHECK(!odd_source);
    CHECK(last_source == IRQ_TMR2);
    done = 1;
    return 0;
}
