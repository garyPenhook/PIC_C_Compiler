// results: fail:2 count:2 done:2
// no-oracle
// expect: fail=0 count=4 done=1
// Two interrupt routines and the main line sharing functions in a chain: main runs `leaf`; the low handler runs `middle`,
// which runs `leaf`; the high handler runs `middle` too. Each handler needs its own copy of both.
#include <xc.h>
#include "parts.h"
#if defined(PART_Q41)
#pragma config MVECEN = OFF
#endif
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
    TMR0_FLAG = 0;
    TMR0H = 0xC0;                       /* the next one in 16384 instruction cycles */
    TMR0L = 0;
    if (middle(100) != 211)
        bad = 1;
    lows++;
}

void __interrupt(high_priority) high(void)
{
    TMR2_FLAG = 0;
    if (middle(5000) != 10011)
        bad = 1;
    highs++;
}

int main(void)
{
    unsigned int i;
    unsigned char ok = 1;
#if defined(PART_K22)
    T0CON = 0x08;                       /* off, 16 bits, Fosc/4, 1:1 */
#else
    T0CON0 = 0;
    T0CON1 = 0x40;
#endif
    TMR0H = 0xFF;
    TMR0L = 0;
    TMR0_PRIORITY = 0;
    TMR0_FLAG = 0;
    TMR0_ENABLE = 1;
#if defined(PART_K22)
    PR2 = 250;                          /* Timer2 counts Fosc/4 */
#else
    T2CLKCON = 1;                       /* Fosc/4 */
    T2PR = 250;
#endif
    TMR2_PRIORITY = 1;
    TMR2_FLAG = 0;
    TMR2_ENABLE = 1;
    LOW_ENABLE = 1;
    HIGH_ENABLE = 1;
#if defined(PART_K22)
    T0CON = 0x88;
    T2CON = 0x7F;                       /* on, 1:16 prescale, 1:16 postscale */
#else
    T0CON0 = 0x90;
    T2CON = 0xF7;                       /* on, 1:128 prescale, 1:8 postscale */
#endif
    for (i = 0; i < 400; i++)
        if (leaf(i) != i + 1)
            ok = 0;
    during = lows;
    while (lows < 3 || highs < 3)
        ;
    HIGH_ENABLE = 0;
    CHECK(ok);
    CHECK(!bad);
    CHECK(during >= 1);
    CHECK(highs >= 3 && lows >= 3);
    done = 1;
    return 0;
}
