/* 16F17146: weighing scale: op amp, differential ADC with averaging, 16-bit PWM, second EUSART, DAC reference. Size only. */
#include <xc.h>
#include <stdint.h>
#include <stdbool.h>

#define N 8
static int16_t hist[N];
static uint8_t at;
static int32_t sum;
static int16_t zero;
static uint16_t gain = 1843;
static volatile uint8_t tenth;
static bool stable;

void __interrupt() isr(void)
{
    if (PIR2bits.TMR4IF) { PIR2bits.TMR4IF = 0; tenth++; }
}

static int16_t sample(void)
{
    ADCON2bits.ACLR = 1;
    while (ADCON2bits.ACLR)
        ;
    ADCON0bits.GO = 1;
    while (ADCON0bits.GO)
        ;
    return (int16_t)((uint16_t)ADFLTRH << 8 | ADFLTRL);
}

static int16_t filter(int16_t v)
{
    int16_t lo = v, hi = v;
    sum += v - hist[at];
    hist[at] = v;
    at = (at + 1) % N;
    for (uint8_t i = 0; i < N; i++) {
        if (hist[i] < lo) lo = hist[i];
        if (hist[i] > hi) hi = hist[i];
    }
    stable = hi - lo < 4;
    return (int16_t)(sum / N);
}

static int16_t grams(int16_t v)
{
    int32_t g = (int32_t)(v - zero) * gain;
    return (int16_t)((g + 512) >> 10);
}

static void send(char c)
{
    while (!PIR5bits.TX2IF)
        ;
    TX2REG = c;
}

static void send_num(int16_t v)
{
    static const uint16_t pow10[4] = {10000, 1000, 100, 10};
    uint16_t u = v;
    bool any = 0;
    if (v < 0) { send('-'); u = -v; }
    for (uint8_t i = 0; i < 4; i++) {
        char d = '0';
        while (u >= pow10[i]) { u -= pow10[i]; d++; }
        if (d != '0' || any) { send(d); any = 1; }
    }
    send('0' + (uint8_t)u);
}

static void set_pwm(int16_t g)
{
    uint16_t d = 0;
    if (g > 0) d = g > 5000 ? 4999 : (uint16_t)g;
    PWM1S1P1L = d & 0xFF;
    PWM1S1P1H = d >> 8;
    PWM1CONbits.LD = 1;
}

static void adc_init(void)
{
    ADCON0 = 0; ADCON0bits.FM = 1; ADCON0bits.IC = 1; ADCON0bits.CS = 1;
    ADCON1 = 0; ADCON2 = 0; ADCON2bits.MODE = 3; ADCON2bits.CRS = 4;
    ADCON3 = 0; ADRPT = 16; ADREF = 0x03;
    ADPCH = 0x0C; ADNCH = 0x0D;
    ADACQL = 32; ADACQH = 0; ADPREL = 0; ADPREH = 0;
    ADCON0bits.ON = 1;
}

void main(void)
{
    uint8_t done = 0;
    ANSELA = 0x07; ANSELB = 0x30; ANSELC = 0; TRISA = 0x3F; TRISB = 0x70; TRISC = 0x18;
    WPUC = 0x18;
    FVRCON = 0x82;
    OPA1CON0 = 0; OPA1CON1 = 0x70; OPA1CON2 = 0x02; OPA1CON3 = 0x40; OPA1CON0bits.EN = 1;
    DAC2CON = 0; DAC2CONbits.PSS = 2; DAC2DATL = 128; DAC2CONbits.EN = 1;
    PWM1CLK = 2; PWM1PRL = 4999 & 0xFF; PWM1PRH = 4999 >> 8; PWM1CPRE = 0; PWM1S1CFG = 0; PWM1CONbits.EN = 1;
    T4CLKCON = 4; T4PR = 194; T4CON = 0xF7;
    BAUD2CON = 0x08; SP2BRGL = 0x40; SP2BRGH = 0x03; TX2STA = 0x24; RC2STA = 0x90; RC5PPS = 0x15;
    adc_init();
    PIE2bits.TMR4IE = 1; INTCONbits.PEIE = 1; INTCONbits.GIE = 1;
    for (uint8_t i = 0; i < N; i++) filter(sample());
    zero = (int16_t)(sum / N);
    for (;;) {
        int16_t v = filter(sample()), g = grams(v);
        if (!PORTCbits.RC3) zero = v;
        if (!PORTCbits.RC4 && stable && v != zero) gain = (uint16_t)(1024000L / (v - zero));
        if (tenth != done) {
            done = tenth;
            send_num(g); send(' '); send(stable ? 'S' : '~'); send('\r'); send('\n');
            set_pwm(g);
        }
        LATCbits.LATC0 = stable;
        LATCbits.LATC1 = g > 2000;
        LATCbits.LATC2 = g < -20;
    }
}
