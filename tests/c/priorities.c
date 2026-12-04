// results: r:6/1
// expect: r[0]=1 r[1]=1 r[2]=1 r[3]=1 r[4]=1 r[5]=2
// Two priorities on each kind of interrupt controller, with no #pragma config and IPEN left to the compiler: Timer1 is the
// low-priority source, Timer0 the high one, both requested by setting the flag. The high one interrupts the low routine,
// and di() holds both off.
#include <cpic.h>

#if defined(_18F16Q41)
#define HI_FLAG PIR3bits.TMR0IF
#define HI_ENABLE PIE3bits.TMR0IE
#define HI_PRIORITY IPR3bits.TMR0IP
#define LO_FLAG PIR3bits.TMR1IF
#define LO_ENABLE PIE3bits.TMR1IE
#define LO_PRIORITY IPR3bits.TMR1IP
#define LOW_ENABLE INTCON0bits.GIEL
#elif defined(_18F46K22)
#define HI_FLAG INTCONbits.TMR0IF
#define HI_ENABLE INTCONbits.TMR0IE
#define HI_PRIORITY INTCON2bits.TMR0IP
#define LO_FLAG PIR1bits.TMR1IF
#define LO_ENABLE PIE1bits.TMR1IE
#define LO_PRIORITY IPR1bits.TMR1IP
#define LOW_ENABLE INTCONbits.GIEL
#else
#define HI_FLAG PIR0bits.TMR0IF
#define HI_ENABLE PIE0bits.TMR0IE
#define HI_PRIORITY IPR0bits.TMR0IP
#define LO_FLAG PIR4bits.TMR1IF
#define LO_ENABLE PIE4bits.TMR1IE
#define LO_PRIORITY IPR4bits.TMR1IP
#define LOW_ENABLE INTCONbits.GIEL
#endif

volatile unsigned char r[6];
static volatile unsigned char hi, lo, nested;

#define WAIT() do { NOP(); NOP(); NOP(); NOP(); } while (0)

void __interrupt(high_priority) isr_hi(void)
{
    if (HI_FLAG) {
        HI_FLAG = 0;
        hi++;
    }
}

void __interrupt(low_priority) isr_lo(void)
{
    if (LO_FLAG) {
        unsigned char before = hi;
        LO_FLAG = 0;
        lo++;
        HI_FLAG = 1;        /* taken inside this routine */
        WAIT();
        nested = hi != before;
    }
}

int main(void)
{
    HI_PRIORITY = 1;
    LO_PRIORITY = 0;
    HI_ENABLE = 1;
    LO_ENABLE = 1;
    ei();
    LOW_ENABLE = 1;
    LO_FLAG = 1;
    WAIT();
    r[0] = lo;
    r[1] = hi;
    r[2] = nested;
    di();
    HI_FLAG = 1;
    LO_FLAG = 1;
    WAIT();
    r[3] = hi == 1 && lo == 1;
    HI_FLAG = 0;
    LO_FLAG = 0;
    ei();
    WAIT();
    r[4] = hi;
    LO_FLAG = 1;
    WAIT();
    r[5] = lo;
    return 0;
}
