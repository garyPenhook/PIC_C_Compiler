// results: r:4/1
// expect: r[0]=1 r[1]=1 r[2]=2 r[3]=0
// no-oracle
// ei() and di() on each kind of interrupt controller. No #pragma config: a program with a handler works as it is, also on
// the parts whose vector table is on when unprogrammed (PIC18-Q41, DS40002214G p.46 and p.114).
#include <cpic.h>

#if defined(_18F16Q41)
#define FLAG PIR3bits.TMR0IF
#define ENABLE PIE3bits.TMR0IE
#elif defined(_18F46K22)
#define FLAG INTCONbits.TMR0IF
#define ENABLE INTCONbits.TMR0IE
#else
#define FLAG PIR0bits.TMR0IF
#define ENABLE PIE0bits.TMR0IE
#endif

volatile unsigned char r[4];
static volatile unsigned char ticks;

void __interrupt() isr(void)
{
    if (FLAG) {
        FLAG = 0;
        ticks++;
    }
}

static void request(void)
{
    FLAG = 1;
    NOP(); NOP(); NOP(); NOP();
}

int main(void)
{
    ENABLE = 1;
    ei();
    request();
    r[0] = ticks;           /* taken */
    di();
    request();
    r[1] = ticks;           /* held off */
    ei();
    NOP(); NOP(); NOP(); NOP();
    r[2] = ticks;           /* the pending request is taken */
    r[3] = FLAG;
    return 0;
}
