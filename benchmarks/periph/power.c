/* Power stage: complementary outputs with dead time and shutdown, zero-cross, reference, logic cells. Size only. */
#include <xc.h>
#include <stdint.h>

#if defined(__18F27Q10) || defined(_18F27Q10)
#define ZC_IF PIR2bits.ZCDIF
#define ZC_IE PIE2bits.ZCDIE
#define T1_IF PIR4bits.TMR1IF
#define T1_IE PIE4bits.TMR1IE
#define CWG_IF PIR7bits.CWG1IF
#define DAC_ON() (DAC1CON0bits.PSS = 2, DAC1CON0bits.OE1 = 1, DAC1CON0bits.EN = 1)
#define DAC_OUT DAC1CON1
#define CWG_IN CWG1ISM
#else
#define ZC_IF PIR4bits.ZCDIF
#define ZC_IE PIE4bits.ZCDIE
#define T1_IF PIR1bits.TMR1IF
#define T1_IE PIE1bits.TMR1IE
#define CWG_IF PIR2bits.CWG1IF
#define DAC_ON() (DAC1CONbits.PSS = 2, DAC1CONbits.OE = 1, DAC1CONbits.EN = 1)
#define DAC_OUT DAC1DATL
#define CWG_IN CWG1ISM
#endif

enum state { OFF, SOFT, RUN, FAULT };
static enum state st;
static volatile uint16_t delay = 60000;
static volatile uint8_t cycles, trips;
static uint8_t level, target, retry;

void __interrupt() isr(void)
{
    if (ZC_IE && ZC_IF) {
        ZC_IF = 0;
        T1CONbits.ON = 0;
        TMR1H = delay >> 8;
        TMR1L = delay & 0xFF;
        T1CONbits.ON = 1;
        LATCbits.LATC3 = 0;
        cycles++;
    }
    if (T1_IE && T1_IF) {
        T1_IF = 0;
        T1CONbits.ON = 0;
        LATCbits.LATC3 = 1;
    }
    if (CWG_IF) {
        CWG_IF = 0;
        trips++;
    }
}

static void bridge_init(void)
{
    CWG1CON0 = 0;
    CWG1CON0bits.MODE = 4;
    CWG1CLKCON = 1;
    CWG_IN = 3;
    CWG1DBR = 10;
    CWG1DBF = 12;
    CWG1CON1 = 0;
    CWG1AS0 = 0;
    CWG1AS0bits.LSAC = 2;
    CWG1AS0bits.LSBD = 2;
    CWG1AS0bits.REN = 0;
    CWG1AS1 = 0x01;
    CWG1STR = 0x0F;
    CWG1CON0bits.EN = 1;
}

#if defined(__18F27Q10) || defined(_18F27Q10)
static void logic_init(void)
{
    CLC1CON = 0;
    CLC1SEL0 = 0x05; CLC1SEL1 = 0x10; CLC1SEL2 = 0; CLC1SEL3 = 0;
    CLC1GLS0 = 0x02; CLC1GLS1 = 0x08; CLC1GLS2 = 0; CLC1GLS3 = 0;
    CLC1POL = 0x0C;
    CLC1CONbits.MODE = 2;
    CLC1CONbits.EN = 1;
    CLC2CON = 0;
    CLC2SEL0 = 0x06; CLC2SEL1 = 0x11; CLC2SEL2 = 0; CLC2SEL3 = 0;
    CLC2GLS0 = 0x02; CLC2GLS1 = 0x08; CLC2GLS2 = 0; CLC2GLS3 = 0;
    CLC2POL = 0x8C;
    CLC2CON = 0x82;
}
#else
static void logic_init(void)
{
    static const uint8_t in[2] = {0x05, 0x06};
    for (uint8_t i = 0; i < 2; i++) {
        CLCSELECT = i;
        CLCnCON = 0;
        CLCnSEL0 = in[i]; CLCnSEL1 = 0x10 + i; CLCnSEL2 = 0; CLCnSEL3 = 0;
        CLCnGLS0 = 0x02; CLCnGLS1 = 0x08; CLCnGLS2 = 0; CLCnGLS3 = 0;
        CLCnPOL = 0x0C;
        CLCnCONbits.MODE = 2;
        CLCnCONbits.EN = 1;
    }
}
#endif

static void set_level(uint8_t v)
{
    uint16_t d = 65535 - (uint16_t)(255 - v) * 36;
    uint8_t gie = INTCONbits.GIE;
    INTCONbits.GIE = 0;
    delay = d;
    INTCONbits.GIE = gie;
    DAC_OUT = v >> 3;
}

static void step(void)
{
    switch (st) {
    case OFF:
        CWG1CON0bits.EN = 0;
        level = 0;
        if (target) { st = SOFT; CWG1CON0bits.EN = 1; }
        break;
    case SOFT:
        if (level < target) level++;
        else st = RUN;
        break;
    case RUN:
        if (level > target) level--;
        else if (level < target) st = SOFT;
        if (!target && !level) st = OFF;
        break;
    case FAULT:
        level = 0;
        if (++retry > 100) {
            retry = 0;
            CWG1AS0bits.SHUTDOWN = 0;
            if (!CWG1AS0bits.SHUTDOWN) st = OFF;
        }
        break;
    }
    if (CWG1AS0bits.SHUTDOWN && st != FAULT) { st = FAULT; retry = 0; }
    set_level(level);
}

void main(void)
{
    ANSELC = 0;
    TRISC = 0xC0;
    ZCDCONbits.INTP = 1;
    ZCDCONbits.INTN = 1;
    ZCDCONbits.SEN = 1;
    DAC_ON();
    T1CLK = 1;
    T1CONbits.CKPS = 2;
    T1CONbits.RD16 = 1;
    bridge_init();
    logic_init();
    ZC_IE = 1;
    T1_IE = 1;
    INTCONbits.PEIE = 1;
    INTCONbits.GIE = 1;
    for (;;) {
        if (cycles >= 2) {
            cycles = 0;
            target = PORTCbits.RC6 ? 200 : PORTCbits.RC7 ? 80 : 0;
            step();
            LATCbits.LATC4 = st == RUN;
            LATCbits.LATC5 = st == FAULT || trips > 3;
        }
    }
}
