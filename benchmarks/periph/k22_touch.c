/* 18F46K22: touch keys with the CTMU, comparators and SR latch, enhanced PWM with steering, low-voltage detect. Size only. */
#include <xc.h>
#include <stdint.h>
#include <stdbool.h>

#define KEYS 6
static uint16_t base[KEYS];
static uint8_t count[KEYS];
static uint8_t held, changed;
static uint8_t bright = 128;
static volatile uint16_t ms;
static volatile uint8_t supply_low;

void __interrupt(high_priority) fast(void)
{
    if (INTCONbits.TMR0IF) {
        INTCONbits.TMR0IF = 0;
        TMR0L = 6;
        ms++;
    }
}
void __interrupt(low_priority) slow(void)
{
    if (PIR2bits.HLVDIF) {
        PIR2bits.HLVDIF = 0;
        supply_low = 1;
        CCP1CON = 0;
    }
    if (PIR2bits.C1IF) { PIR2bits.C1IF = 0; SRCON0bits.SRPR = 1; }
}

static uint16_t adc(void)
{
    ADCON0bits.GO = 1;
    while (ADCON0bits.GO)
        ;
    return ADRES;
}

static uint16_t measure(uint8_t ch)
{
    uint16_t sum = 0;
    ADCON0 = (uint8_t)(ch << 2) | 1;
    for (uint8_t i = 0; i < 8; i++) {
        CTMUCONHbits.IDISSEN = 1;
        __delay_us(10);
        CTMUCONHbits.IDISSEN = 0;
        CTMUCONLbits.EDG1STAT = 1;
        __delay_us(4);
        CTMUCONLbits.EDG1STAT = 0;
        sum += adc();
    }
    return sum;
}

static void scan(void)
{
    static const uint8_t chan[KEYS] = {8, 9, 10, 11, 12, 13};
    uint8_t mask = 1;
    changed = 0;
    for (uint8_t k = 0; k < KEYS; k++) {
        uint16_t v = measure(chan[k]);
        bool touch = v + (base[k] >> 4) < base[k];
        if (touch == ((held & mask) != 0)) {
            count[k] = 0;
            if (!touch) {
                if (v > base[k]) base[k]++;
                else if (v < base[k]) base[k]--;
            }
        } else if (++count[k] >= 3) {
            count[k] = 0;
            held ^= mask;
            changed |= mask;
        }
        mask <<= 1;
    }
}

static void pwm_set(uint8_t v)
{
    CCPR1L = v >> 2;
    CCP1CONbits.DC1B = v & 3;
}

static uint8_t ee_read(uint8_t a)
{
    EEADR = a;
    EECON1bits.EEPGD = 0; EECON1bits.CFGS = 0;
    EECON1bits.RD = 1;
    return EEDATA;
}
static void ee_write(uint8_t a, uint8_t v)
{
    EEADR = a; EEDATA = v;
    EECON1bits.EEPGD = 0; EECON1bits.CFGS = 0; EECON1bits.WREN = 1;
    INTCONbits.GIEH = 0;
    EECON2 = 0x55; EECON2 = 0xAA; EECON1bits.WR = 1;
    INTCONbits.GIEH = 1;
    while (EECON1bits.WR)
        ;
    EECON1bits.WREN = 0;
}

void main(void)
{
    uint16_t next = 0;
    OSCCONbits.IRCF = 7; OSCTUNEbits.PLLEN = 1;
    ANSELA = 0; ANSELB = 0x3F; ANSELC = 0; ANSELD = 0; ANSELE = 0;
    TRISA = 0x2F; TRISB = 0x3F; TRISC = 0; TRISD = 0; TRISE = 0; LATD = 0;
    T0CON = 0xC5; T2CON = 0x05; PR2 = 63;
    CCP1CON = 0x0C; PSTR1CON = 0x01; ECCP1AS = 0; PWM1CON = 0x80;
    VREFCON0 = 0x90; VREFCON1 = 0x88; VREFCON2 = 12;
    CM1CON0 = 0x8C; CM2CON0 = 0; CM2CON1 = 0; SRCON0 = 0xB8; SRCON1 = 0x10;
    HLVDCON = 0x1A;
    ADCON1 = 0; ADCON2 = 0xBE;
    CTMUCONH = 0x80; CTMUCONL = 0x90; CTMUICON = 0x02;
    bright = ee_read(0);
    for (uint8_t k = 0; k < KEYS; k++) base[k] = measure(8 + k);
    RCONbits.IPEN = 1; IPR2bits.HLVDIP = 0; IPR2bits.C1IP = 0;
    PIE2bits.HLVDIE = 1; PIE2bits.C1IE = 1; INTCONbits.TMR0IE = 1;
    INTCONbits.GIEH = 1; INTCONbits.GIEL = 1;
    for (;;) {
        uint16_t now;
        INTCONbits.GIEH = 0;
        now = ms;
        INTCONbits.GIEH = 1;
        if ((int16_t)(now - next) < 0) continue;
        next = now + 20;
        scan();
        if (changed & held) {
            uint8_t hit = changed & held;
            if (hit & 0x01) bright = bright > 240 ? 255 : bright + 15;
            if (hit & 0x02) bright = bright < 15 ? 0 : bright - 15;
            if (hit & 0x04) PSTR1CON ^= 0x03;
            if (hit & 0x08) ee_write(0, bright);
            if (hit & 0x10) bright = 0;
            if (hit & 0x20) bright = 255;
        }
        pwm_set(supply_low ? 0 : bright);
        LATD = held;
        LATEbits.LATE0 = supply_low;
    }
}
