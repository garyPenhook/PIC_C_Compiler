// results: fail:2 count:2 done:2
// no-oracle
// expect: fail=0 count=4 done=1
// Two interrupt routines and the main line sharing functions in a chain: main runs `leaf`; the low handler runs `middle`,
// which runs `leaf`; the high handler runs `middle` too. Each handler needs its own copy of both.
#include <xc.h>
#include "conf.h"

volatile unsigned int lows, highs, during;
volatile unsigned char bad;

static unsigned int leaf(unsigned int x)
{
    volatile unsigned int held = x;
    unsigned char i;
    for (i = 0; i < 40; i++)
        if (held != x)
            bad = 1;
    return held + 1;
}

static unsigned int middle(unsigned int x)
{
    volatile unsigned int held = x;
    unsigned int r = leaf(x + 10);
    if (held != x)
        bad = 1;
    return r + held;
}

void __interrupt(low_priority) low(void)
{
    PIR0bits.TMR0IF = 0;
    TMR0H = 0xC0;                       /* the next one in 16384 instruction cycles */
    TMR0L = 0;
    if (middle(100) != 211)
        bad = 1;
    lows++;
}

void __interrupt(high_priority) high(void)
{
    PIR4bits.TMR2IF = 0;
    if (middle(5000) != 10011)
        bad = 1;
    highs++;
}

int main(void)
{
    unsigned int i;
    unsigned char ok = 1;
    T0CON0 = 0;
    T0CON1 = 0x40;
    TMR0H = 0xFF;
    TMR0L = 0;
    IPR0bits.TMR0IP = 0;
    PIR0bits.TMR0IF = 0;
    PIE0bits.TMR0IE = 1;
    T2CLKCON = 1;                       /* Fosc/4 */
    T2PR = 250;
    IPR4bits.TMR2IP = 1;
    PIR4bits.TMR2IF = 0;
    PIE4bits.TMR2IE = 1;
    INTCONbits.GIEL = 1;
    INTCONbits.GIEH = 1;
    T0CON0 = 0x90;
    T2CON = 0xF7;                       /* on, 1:128 prescale, 1:8 postscale */
    for (i = 0; i < 400; i++)
        if (leaf(i) != i + 1)
            ok = 0;
    during = lows;
    while (lows < 3 || highs < 3)
        ;
    INTCONbits.GIEH = 0;
    CHECK(ok);
    CHECK(!bad);
    CHECK(during >= 1);
    CHECK(highs >= 3 && lows >= 3);
    done = 1;
    return 0;
}
