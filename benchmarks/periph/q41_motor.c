/* 18F16Q41: three 16-bit PWMs, hall commutation, op amp and ADC current sense, PI speed control, comparator trip. Size only. */
#include <xc.h>
#include <stdint.h>
#include <stdbool.h>

struct pi { int16_t kp, ki; int32_t sum; int16_t lo, hi; };
static struct pi speed = {120, 14, 0, 0, 1000}, current = {80, 30, 0, 0, 1000};
static volatile uint16_t hall_time, hall_period, amps, ticks;
static volatile uint8_t step, tripped;
static uint16_t target;
static uint8_t dir;

struct phase { uint8_t steer, polarity; };
static const struct phase commute[8] = {
    {0, 0}, {0x21, 0x02}, {0x0A, 0x20}, {0x22, 0x01}, {0x14, 0x08}, {0x11, 0x04}, {0x0C, 0x10}, {0, 0}
};

static void set_duty(uint16_t d)
{
    PWM1S1P1 = d;
    PWM2S1P1 = d;
    PWM3S1P1 = d;
    PWMLOAD = 0x07;
}

static void apply(void)
{
    uint8_t h = PORTA & 7;
    if (dir) h ^= 7;
    step = h;
    LATC = (LATC & 0xC0) | commute[h].steer;
    TRISC = (TRISC & 0xC0) | (uint8_t)~(commute[h].steer | commute[h].polarity) & 0x3F;
}

void __interrupt(irq(IOC)) on_hall(void)
{
    uint16_t now = TMR1;
    IOCAF = 0;
    hall_period = now - hall_time;
    hall_time = now;
    apply();
}

void __interrupt(irq(AD)) on_adc(void)
{
    PIR1bits.ADIF = 0;
    amps = ADRES;
}

void __interrupt(irq(CMP1), high_priority) on_trip(void)
{
    PIR1bits.C1IF = 0;
    PWMEN = 0;
    LATC &= 0xC0;
    tripped = 1;
}

void __interrupt(irq(TMR2)) on_tick(void)
{
    PIR3bits.TMR2IF = 0;
    ticks++;
    ADCON0bits.GO = 1;
}

static int16_t pi_step(struct pi *c, int16_t err)
{
    int32_t out;
    c->sum += (int32_t)err * c->ki;
    if (c->sum > (int32_t)c->hi << 8) c->sum = (int32_t)c->hi << 8;
    if (c->sum < (int32_t)c->lo << 8) c->sum = (int32_t)c->lo << 8;
    out = ((int32_t)err * c->kp + c->sum) >> 8;
    if (out > c->hi) return c->hi;
    if (out < c->lo) return c->lo;
    return (int16_t)out;
}

static uint16_t rpm(void)
{
    uint16_t p;
    INTCON0bits.GIE = 0;
    p = hall_period;
    INTCON0bits.GIE = 1;
    return p < 100 ? 0 : (uint16_t)(5000000UL / p);
}

static void pwm_init(void)
{
    PWM1CLK = 2; PWM1LDS = 0; PWM1PR = 999; PWM1CPRE = 0; PWM1PIPOS = 0; PWM1S1CFG = 0; PWM1S1P1 = 0; PWM1S1P2 = 0;
    PWM2CLK = 2; PWM2LDS = 0; PWM2PR = 999; PWM2CPRE = 0; PWM2PIPOS = 0; PWM2S1CFG = 0; PWM2S1P1 = 0; PWM2S1P2 = 0;
    PWM3CLK = 2; PWM3LDS = 0; PWM3PR = 999; PWM3CPRE = 0; PWM3PIPOS = 0; PWM3S1CFG = 0; PWM3S1P1 = 0; PWM3S1P2 = 0;
    PWMEN = 0x07;
}

static void analog_init(void)
{
    OPA1CON0 = 0; OPA1CON1 = 0x10; OPA1CON2 = 0x02; OPA1CON3 = 0; OPA1CON0bits.EN = 1;
    FVRCON = 0x82;
    DAC2CON = 0x80; DAC2DATL = 180;
    CM1NCH = 0; CM1PCH = 5; CM1CON1 = 0x02; CM1CON0 = 0x90;
    ADCLK = 0x0F; ADREF = 0; ADPCH = 0x0E; ADCON0 = 0x04; ADCON0bits.ON = 1;
}

void main(void)
{
    uint8_t seen = 0;
    ANSELA = 0x10; ANSELB = 0x10; ANSELC = 0;
    TRISA = 0x37; TRISC = 0x3F;
    IOCAP = 7; IOCAN = 7;
    T1CLK = 1; T1CON = 0x33;
    T2CLKCON = 1; T2PR = 249; T2CON = 0xC0;
    pwm_init(); analog_init();
    PIE0bits.IOCIE = 1; PIE1bits.ADIE = 1; PIE1bits.C1IE = 1; PIE3bits.TMR2IE = 1;
    INTCON0bits.GIE = 1;
    apply();
    for (;;) {
        if ((uint8_t)ticks == seen) continue;
        seen = (uint8_t)ticks;
        if (tripped) {
            if (!PORTBbits.RB5) { tripped = 0; speed.sum = 0; current.sum = 0; PWMEN = 7; apply(); }
            continue;
        }
        if ((seen & 15) == 0) {
            int16_t limit = pi_step(&speed, (int16_t)(target - rpm()));
            current.hi = limit;
            if (PORTBbits.RB6) { if (target < 4000) target += 10; }
            else if (target > 10) target -= 10;
            dir = PORTBbits.RB7;
        }
        set_duty((uint16_t)pi_step(&current, (int16_t)(speed.sum >> 8) - (int16_t)amps));
    }
}
