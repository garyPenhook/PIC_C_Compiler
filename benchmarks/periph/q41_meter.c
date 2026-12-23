/* 18F16Q41: signal measurement timer, NCO, logic cells, clock reference, results as text on UART2. Size only. */
#include <xc.h>
#include <stdint.h>
#include <stdbool.h>

static volatile uint32_t period, width;
static volatile bool fresh, lost;
static uint32_t inc;
static char line[16];

void __interrupt(irq(SMT1PRA)) on_period(void)
{
    PIR1bits.SMT1PRAIF = 0;
    period = SMT1CPR;
    fresh = 1;
    lost = 0;
}
void __interrupt(irq(SMT1PWA)) on_width(void)
{
    PIR1bits.SMT1PWAIF = 0;
    width = SMT1CPW;
}
void __interrupt(irq(SMT1)) on_over(void)
{
    PIR1bits.SMT1IF = 0;
    lost = 1;
}

static void clc_init(uint8_t n, uint8_t a, uint8_t b, uint8_t mode)
{
    CLCSELECT = n;
    CLCnCON = 0;
    CLCnSEL0 = a; CLCnSEL1 = b; CLCnSEL2 = 0; CLCnSEL3 = 0;
    CLCnGLS0 = 0x02; CLCnGLS1 = 0x08; CLCnGLS2 = 0; CLCnGLS3 = 0;
    CLCnPOL = 0;
    CLCnCON = 0x80 | mode;
}

static void nco_set(uint32_t v)
{
    NCO1INCU = v >> 16;
    NCO1INCH = v >> 8;
    NCO1INCL = v;
}

static void putch2(char c)
{
    while (U2FIFObits.TXBF)
        ;
    U2TXB = c;
}
static void text(const char *s) { while (*s) putch2(*s++); }

static void dec(uint32_t v, uint8_t digits, uint8_t point)
{
    uint8_t i = digits;
    line[i] = 0;
    while (i) {
        line[--i] = '0' + v % 10;
        v /= 10;
    }
    for (i = 0; i < digits; i++) {
        if (i == digits - point) putch2('.');
        putch2(line[i]);
    }
}

static uint32_t snapshot(volatile uint32_t *p)
{
    uint32_t v;
    INTCON0bits.GIE = 0;
    v = *p;
    INTCON0bits.GIE = 1;
    return v;
}

static uint8_t command(void)
{
    if (!U2FIFObits.RXBE) return U2RXB;
    return 0;
}

void main(void)
{
    uint8_t mode = 0;
    ANSELA = 0; ANSELB = 0; ANSELC = 0; TRISC = 0x01; TRISB = 0x20;
    U2BRG = 832; U2CON0 = 0xB0; U2CON1bits.ON = 1; U2RXPPS = 0x0D; RB7PPS = 0x13;
    SMT1CON0 = 0x80; SMT1CLK = 0; SMT1SIG = 0; SMT1WIN = 0; SMT1PR = 0xFFFFFF; SMT1SIGPPS = 0x10;
    SMT1CON1 = 0x42; SMT1CON1bits.SMT1GO = 1;
    NCO1CLK = 0; inc = 32768; nco_set(inc); NCO1CONbits.EN = 1; RC3PPS = 0x1A;
    clc_init(0, 0x2A, 0x01, 1);
    clc_init(1, 0x2A, 0x33, 2);
    clc_init(2, 0x33, 0x02, 4);
    CLKRCLK = 0; CLKRCON = 0x93; RC4PPS = 0x21;
    PIE1bits.SMT1PRAIE = 1; PIE1bits.SMT1PWAIE = 1; PIE1bits.SMT1IE = 1;
    INTCON0bits.GIE = 1;
    for (;;) {
        switch (command()) {
        case 'f': mode = 0; break;
        case 'd': mode = 1; break;
        case 'w': mode = 2; break;
        case '+': if (inc < 0xF0000UL) { inc += 256; nco_set(inc); } break;
        case '-': if (inc >= 256) { inc -= 256; nco_set(inc); } break;
        }
        if (lost) { lost = 0; text("no signal\r\n"); }
        if (fresh) {
            uint32_t p = snapshot(&period), w = snapshot(&width);
            fresh = 0;
            if (p == 0) continue;
            if (mode == 0) { text("f="); dec(64000000UL / p, 8, 0); text(" Hz"); }
            else if (mode == 1) { text("d="); dec(w * 100 / p, 3, 0); putch2('%'); }
            else { text("w="); dec(w >> 6, 6, 3); text(" ms"); }
            text("\r\n");
        }
        LATCbits.LATC5 = lost;
        LATCbits.LATC6 ^= 1;
    }
}
