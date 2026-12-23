/* 16F18345: infrared remote, sent with the modulator and received with capture; learned codes in data EEPROM. Size only. */
#include <xc.h>
#include <stdint.h>
#include <stdbool.h>

static volatile uint32_t code;
static volatile uint8_t bits, ready, repeats;
static volatile uint16_t last;
static uint32_t learned[4];

void __interrupt() isr(void)
{
    if (PIR4bits.CCP1IF) {
        uint16_t now = CCPR1, w = now - last;
        PIR4bits.CCP1IF = 0;
        last = now;
        if (w > 13000 && w < 14000) { bits = 0; code = 0; }
        else if (w > 10500 && w < 12000) repeats++;
        else if (w > 900 && w < 2500) {
            code >>= 1;
            if (w > 1700) code |= 0x80000000UL;
            if (++bits == 32) { ready = 1; bits = 0; }
        }
    }
    if (PIR0bits.TMR0IF) { PIR0bits.TMR0IF = 0; LATAbits.LATA2 = 0; }
}

static void mark(void) { MDCONbits.MDBIT = 1; }
static void space(void) { MDCONbits.MDBIT = 0; }

static void send_bit(bool b)
{
    mark(); __delay_us(560);
    space(); __delay_us(560);
    if (b) __delay_us(1130);
}

static void send(uint32_t c)
{
    PIE4bits.CCP1IE = 0;
    mark(); __delay_ms(9);
    space(); __delay_us(4500);
    for (uint8_t i = 0; i < 32; i++) { send_bit(c & 1); c >>= 1; }
    mark(); __delay_us(560); space();
    PIE4bits.CCP1IE = 1;
}

static uint8_t ee_read(uint8_t a)
{
    NVMCON1bits.NVMREGS = 1; NVMADRH = 0xF0; NVMADRL = a;
    NVMCON1bits.RD = 1;
    return NVMDATL;
}
static void ee_write(uint8_t a, uint8_t v)
{
    if (ee_read(a) == v) return;
    NVMDATL = v;
    NVMCON1bits.WREN = 1;
    INTCONbits.GIE = 0;
    NVMCON2 = 0x55; NVMCON2 = 0xAA; NVMCON1bits.WR = 1;
    INTCONbits.GIE = 1;
    while (NVMCON1bits.WR)
        ;
    NVMCON1bits.WREN = 0;
}
static void load(void)
{
    uint8_t *p = (uint8_t *)learned;
    for (uint8_t i = 0; i < sizeof learned; i++) *p++ = ee_read(i);
}
static void store(uint8_t n)
{
    const uint8_t *p = (const uint8_t *)&learned[n];
    for (uint8_t i = 0; i < 4; i++) ee_write(n * 4 + i, p[i]);
}

static bool valid(uint32_t c)
{
    uint8_t a = c >> 16, b = c >> 24;
    return a == (uint8_t)~b;
}

void main(void)
{
    uint8_t slot = 0;
    ANSELA = 0; ANSELB = 0; ANSELC = 0;
    TRISA = 0x18; TRISB = 0xF0; TRISC = 0x0F; WPUB = 0xF0;
    CCP1PPS = 0x04; RC4PPS = 0x1F;
    T2CON = 0x04; PR2 = 209; PWM5DCH = 70; PWM5DCL = 0; PWM5CON = 0x80;
    MDSRC = 0; MDCARH = 0x04; MDCARL = 0; MDCONbits.MDEN = 1;
    CLKRCON = 0x94; RC5PPS = 0x1E;
    T1CON = 0x31; CCPTMRS = 0x55; CCP1CON = 0x84;
    T0CON1 = 0x47; T0CON0 = 0x80;
    PIE4bits.CCP1IE = 1; PIE0bits.TMR0IE = 1; INTCONbits.PEIE = 1; INTCONbits.GIE = 1;
    load();
    for (;;) {
        uint8_t k = (uint8_t)~PORTB >> 4;
        slot = PORTC & 3;
        if (ready) {
            uint32_t c;
            INTCONbits.GIE = 0; c = code; ready = 0; INTCONbits.GIE = 1;
            if (valid(c)) {
                LATAbits.LATA2 = 1;
                if (!PORTCbits.RC2) { learned[slot] = c; store(slot); }
                for (uint8_t i = 0; i < 4; i++)
                    if (learned[i] == c) LATC ^= 0x40 << (i & 1);
            }
        }
        if (k & 1) send(learned[slot]);
        if (k & 2) { learned[slot] = 0; store(slot); }
        if (repeats > 5) { repeats = 0; LATCbits.LATC7 = 0; }
        while ((uint8_t)~PORTB >> 4)
            ;
    }
}
