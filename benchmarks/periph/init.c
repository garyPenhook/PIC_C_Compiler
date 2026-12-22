/* Set-up code: many modules configured register by register, the way generated start-up code does it. Size only. */
#include <xc.h>
#include <stdint.h>

#if defined(__18F27Q10) || defined(_18F27Q10)
#define ADPREL ADPRE
#define ADACQL ADACQ
#endif

static void pins_init(void)
{
    LATA = 0x00; LATB = 0x00; LATC = 0x40;
    TRISA = 0x0F; TRISB = 0xF0; TRISC = 0x98;
    ANSELA = 0x0F; ANSELB = 0x00; ANSELC = 0x00;
    WPUA = 0; WPUB = 0xF0; WPUC = 0x18;
    ODCONA = 0; ODCONB = 0; ODCONC = 0x18;
    SLRCONA = 0xFF; SLRCONB = 0xFF; SLRCONC = 0xFF;
    INLVLA = 0xFF; INLVLB = 0xFF; INLVLC = 0xFF;
    RC6PPS = 0x09; RC3PPS = 0x0F; RC4PPS = 0x10; RC2PPS = 0x05;
}

static void timers_init(void)
{
    T0CON1 = 0x43; TMR0H = 0xF0; TMR0L = 0x60; T0CON0 = 0x90;
    T2CLKCON = 0x01; T2HLT = 0; T2RST = 0; T2PR = 0xFF; T2TMR = 0; T2CON = 0x80;
    T1GCON = 0; T1CLK = 0x01; TMR1H = 0; TMR1L = 0; T1CON = 0x31;
}

static void analog_init(void)
{
    FVRCON = 0x82;
    ADCON1 = 0; ADCON2 = 0; ADCON3 = 0; ADREF = 0x03; ADCLK = 0x1F;
    ADPREL = 0; ADACQL = 0x20; ADCAP = 0; ADRPT = 0;
    ADCON0 = 0x84;
    CM1CON0 = 0x80; CM1CON1 = 0; CM1NCH = 0; CM1PCH = 6;
}

static void pwm_init(void)
{
    CCP1CON = 0x8C; CCPR1H = 0x01; CCPR1L = 0x80;
    PWM3CON = 0x80; PWM3DCH = 0x40; PWM3DCL = 0xC0;
}

static void serial_init(void)
{
    BAUD1CON = 0x08; SP1BRGH = 0x01; SP1BRGL = 0xA0; RC1STA = 0x90; TX1STA = 0x24;
    SSP1STAT = 0x80; SSP1CON1 = 0x28; SSP1CON2 = 0; SSP1CON3 = 0; SSP1ADD = 0x9F;
}

static void irq_init(void)
{
    PIR0bits.TMR0IF = 0;
    PIR3bits.SSP1IF = 0;
    PIE0bits.TMR0IE = 1;
    PIE3bits.RC1IE = 1;
    INTCONbits.PEIE = 1;
    INTCONbits.GIE = 1;
}

int main(void)
{
    pins_init(); timers_init(); analog_init(); pwm_init(); serial_init(); irq_init();
    for (;;)
        LATBbits.LATB0 = PORTBbits.RB4;
}
