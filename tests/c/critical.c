// results: r:8/1
// expect: r[0]=0 r[1]=10 r[2]=0 r[3]=1 r[4]=0 r[5]=1 r[6]=1 r[7]=2
// no-oracle
// di_save() and ei_restore(): the enable comes back as it was, sections nest, an interrupt requested inside one is taken
// after it, and one used in an interrupt routine leaves the enable as it found it.
#include <cpic.h>

#if defined(_18F16Q41)
#define FLAG PIR3bits.TMR0IF
#define ENABLE PIE3bits.TMR0IE
#define GIE_BIT INTCON0bits.GIE
#else
#define FLAG PIR0bits.TMR0IF
#define ENABLE PIE0bits.TMR0IE
#define GIE_BIT INTCONbits.GIE
#endif

volatile unsigned char r[8];
static volatile unsigned char ticks;

static void count(void)
{
    unsigned char s;
    di_save(s);
    ticks++;
    ei_restore(s);
}

void __interrupt() isr(void)
{
    unsigned char before = GIE_BIT;
    FLAG = 0;
    count();
    r[6] = GIE_BIT == before;
}

int main(void)
{
    unsigned char outer, inner;
    di();
    di_save(outer);
    ei_restore(outer);
    r[0] = GIE_BIT;
    ENABLE = 1;
    ei();
    di_save(outer);
    r[1] = outer * 10 + GIE_BIT;
    di_save(inner);
    ei_restore(inner);
    r[2] = GIE_BIT;
    FLAG = 1;
    NOP(); NOP(); NOP(); NOP();
    r[4] = ticks;           /* held off */
    ei_restore(outer);
    NOP(); NOP(); NOP(); NOP();
    r[3] = GIE_BIT;
    r[5] = ticks;           /* taken */
    count();                /* the same function from the main line */
    r[7] = ticks;
    return 0;
}
