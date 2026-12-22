/* Measuring: ADC with averaging and limits in hardware, timer gate for pulse width, frequency count, tone out. Size only. */
#include <xc.h>
#include <stdint.h>

#if defined(__18F27Q10) || defined(_18F27Q10)
#define TG_IF PIR5bits.TMR1GIF
#define TG_IE PIE5bits.TMR1GIE
#define T3_IF PIR4bits.TMR3IF
#define ADT_IF PIR1bits.ADTIF
#define AD_INIT() (ADCON0bits.ADFM = 1, ADCON0bits.ADCS = 1, ADCON2bits.ADMD = 3, ADCON2bits.ADCRS = 4, ADCON3bits.ADCALC = 1, ADCON3bits.ADTMD = 4, ADCON0bits.ADON = 1)
#define LOW ADSTATbits.ADLTHR
#define HIGH ADSTATbits.ADUTHR
#define TONE(x) (T4PR = (x) >> 4, T4CONbits.ON = 1)
#define TONE_OFF() (T4CONbits.ON = 0)
#else
#define TG_IF PIR1bits.TMR1GIF
#define TG_IE PIE1bits.TMR1GIE
#define T3_IF PIR1bits.TMR3IF
#define ADT_IF PIR4bits.ADTIF
#define AD_INIT() (ADCON0bits.FM = 1, ADCON0bits.CS = 1, ADCON2bits.MD = 3, ADCON2bits.CRS = 4, ADCON3bits.CALC = 1, ADCON3bits.TMD = 4, ADCON0bits.ON = 1)
#define LOW ADSTATbits.LTHR
#define HIGH ADSTATbits.UTHR
#define TONE(x) (NCO1INCL = (x) & 0xFF, NCO1INCH = (x) >> 8, NCO1INCU = 0, NCO1CONbits.EN = 1)
#define TONE_OFF() (NCO1CONbits.EN = 0)
#endif

struct chan { uint16_t raw, min, max; uint8_t pin, flags; };
static struct chan ch[3];
static const uint8_t pins[3] = {0x02, 0x05, 0x0B};
static volatile uint16_t width;
static volatile uint8_t have, over;
static uint32_t total;

void __interrupt() isr(void)
{
    if (TG_IE && TG_IF) {
        TG_IF = 0;
        width = TMR1;
        TMR1H = 0;
        TMR1L = 0;
        T1GCONbits.T1GGO = 1;
        have = 1;
    }
    if (T3_IF) { T3_IF = 0; over++; }
}

static void sample(struct chan *c)
{
    ADPCH = c->pin;
    ADCON2bits.ADACLR = 1;
    while (ADCON2bits.ADACLR)
        ;
    ADCON0bits.ADGO = 1;
    while (ADCON0bits.ADGO)
        ;
    c->raw = ADFLTR;
    if (c->raw < c->min) c->min = c->raw;
    if (c->raw > c->max) c->max = c->raw;
    if (ADT_IF) {
        ADT_IF = 0;
        if (LOW) c->flags |= 1;
        if (HIGH) c->flags |= 2;
    }
}

static uint16_t millivolts(uint16_t raw)
{
    return ((uint32_t)raw * 3300 + 512) >> 10;
}

static uint32_t pulses(void)
{
    uint8_t o;
    uint16_t t;
    do {
        o = over;
        t = TMR3;
    } while (o != over);
    return (uint32_t)o << 16 | t;
}

static uint16_t distance(uint16_t us)
{
    return us / 58;
}

void main(void)
{
    uint8_t i;
    TRISA = 0xFF;
    ANSELA = 0x24;
    AD_INIT();
    ADRPT = 16;
    ADLTHL = 100; ADLTHH = 0;
    ADUTHL = 900 & 0xFF; ADUTHH = 900 >> 8;
    T1CONbits.RD16 = 1;
    T1GCONbits.GE = 1;
    T1GCONbits.GPOL = 1;
    T1GCONbits.GSPM = 1;
    T1GCONbits.T1GGO = 1;
    T1CONbits.ON = 1;
    T3CLK = 0;
    T3CONbits.RD16 = 1;
    T3CONbits.ON = 1;
    for (i = 0; i < 3; i++) { ch[i].pin = pins[i]; ch[i].min = 0xFFFF; }
    TG_IE = 1;
    INTCONbits.PEIE = 1;
    INTCONbits.GIE = 1;
    for (;;) {
        for (i = 0; i < 3; i++) sample(&ch[i]);
        if (have) {
            uint16_t cm = distance(width);
            have = 0;
            if (cm < 20) TONE(2000 - cm * 50);
            else TONE_OFF();
        }
        total = pulses();
        LATCbits.LATC0 = millivolts(ch[0].raw) > 1500;
        LATCbits.LATC1 = ch[1].flags != 0;
        LATCbits.LATC2 = total > 100000;
        if (ch[2].max - ch[2].min > 50) LATCbits.LATC3 ^= 1;
    }
}
