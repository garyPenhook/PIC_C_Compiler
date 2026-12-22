/* Analogue and timing modules: ADC scan with averaging, comparator, PWM duty, capture, a fan controller. Size only. */
#include <xc.h>
#include <stdint.h>

#if defined(__18F27Q10) || defined(_18F27Q10)
#define AD_IF PIR1bits.ADIF
#define TMR1_IF PIR4bits.TMR1IF
#define CCP1_IF PIR6bits.CCP1IF
#define CCP1_IE PIE6bits.CCP1IE
#define AD_SETUP() (ADCON0bits.ADFM = 1, ADCON0bits.ADCS = 1, ADCON0bits.ADON = 1)
#else
#define AD_IF PIR4bits.ADIF
#define TMR1_IF PIR1bits.TMR1IF
#define CCP1_IF PIR2bits.CCP1IF
#define CCP1_IE PIE2bits.CCP1IE
#define AD_SETUP() (ADCON0bits.FM = 1, ADCON0bits.CS = 1, ADCON0bits.ON = 1)
#endif

#define CH 4
static uint16_t avg[CH];
static uint8_t duty;
static volatile uint16_t period, last_cap;
static volatile uint8_t caps;

void __interrupt() isr(void)
{
    if (AD_IF) AD_IF = 0;
    if (TMR1_IF) { TMR1_IF = 0; caps = 0; }
    if (CCP1_IF) {
        uint16_t now = CCPR1;
        CCP1_IF = 0;
        period = now - last_cap;
        last_cap = now;
        if (caps != 255) caps++;
    }
}

static uint16_t adc_read(uint8_t ch)
{
    ADPCH = ch;
    ADCON0bits.GO = 1;
    while (ADCON0bits.GO)
        ;
    return ((uint16_t)ADRESH << 8) | ADRESL;
}

static void pwm_set(uint16_t d)
{
    PWM3DCH = d >> 2;
    PWM3DCL = (d & 3) << 6;
}

static void scan(void)
{
    static const uint8_t pin[CH] = {0x00, 0x01, 0x0A, 0x3C};
    for (uint8_t i = 0; i < CH; i++) {
        uint16_t v = adc_read(pin[i]) & 0x3FF;
        avg[i] += v - (avg[i] >> 3);
    }
}

static void control(void)
{
    uint16_t t = avg[0] >> 3, set = avg[1] >> 3;
    if (t > set + 8) { if (duty < 250) duty += 5; }
    else if (t + 8 < set) { if (duty >= 5) duty -= 5; }
    pwm_set((uint16_t)duty << 2);
    LATCbits.LATC0 = duty > 200;
    LATCbits.LATC1 = CM1CON0bits.OUT;
    LATCbits.LATC2 = t > 900 || set < 20;
    if (caps < 3 && duty)
        LATC |= 0x20;
    else
        LATC &= ~0x20;
}

static uint16_t rpm(void)
{
    uint16_t p;
    CCP1_IE = 0;
    p = period;
    CCP1_IE = 1;
    return p ? (uint16_t)(1875000UL / p) : 0;
}

int main(void)
{
    TRISC &= 0xD8; ANSELA |= 0x03;
    FVRCONbits.ADFVR = 2; FVRCONbits.EN = 1;
    AD_SETUP();
    T2CONbits.CKPS = 3; T2CONbits.ON = 1; PWM3CONbits.EN = 1;
    CCP1CONbits.MODE = 5; CCP1CONbits.EN = 1;
    CCP1_IE = 1; INTCONbits.PEIE = 1; INTCONbits.GIE = 1;
    for (;;) {
        uint16_t r;
        scan();
        control();
        r = rpm();
        if (r > 6000) LATBbits.LATB3 = 1;
        else if (r < 500) LATBbits.LATB3 = 0;
        CLRWDT();
    }
}
