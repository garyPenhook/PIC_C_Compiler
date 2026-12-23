/* 16F15376: display on whole ports, calendar in software, serial commands, comparator, logic cell, wake from sleep. Size only. */
#include <xc.h>
#include <stdint.h>
#include <stdbool.h>

struct date { uint8_t sec, min, hour, day, month, year, week; };
static struct date t = {0, 0, 12, 1, 1, 25, 3};
static volatile uint8_t pend;
static uint8_t shown[6];
static char cmd[12];
static uint8_t len;
static uint8_t dim = 3;

void __interrupt() isr(void)
{
    static uint8_t pos;
    if (PIR0bits.TMR0IF) { PIR0bits.TMR0IF = 0; pend++; }
    if (PIR4bits.TMR2IF) {
        PIR4bits.TMR2IF = 0;
        LATE = 0; LATA = 0;
        if (++pos >= 6) pos = 0;
        LATD = shown[pos];
        LATA = 1 << pos;
    }
}

static uint8_t month_days(void)
{
    static const uint8_t n[12] = {31, 28, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31};
    if (t.month == 2 && (t.year & 3) == 0) return 29;
    return n[t.month - 1];
}

static void second(void)
{
    if (++t.sec < 60) return;
    t.sec = 0;
    if (++t.min < 60) return;
    t.min = 0;
    if (++t.hour < 24) return;
    t.hour = 0;
    if (++t.week > 6) t.week = 0;
    if (++t.day <= month_days()) return;
    t.day = 1;
    if (++t.month <= 12) return;
    t.month = 1;
    t.year++;
}

static uint8_t seg(uint8_t d)
{
    static const uint8_t s[10] = {0x3F, 0x06, 0x5B, 0x4F, 0x66, 0x6D, 0x7D, 0x07, 0x7F, 0x6F};
    return s[d];
}
static void show(uint8_t at, uint8_t v)
{
    shown[at] = seg(v / 10);
    shown[at + 1] = seg(v % 10);
}

static void send(char c)
{
    while (!PIR3bits.TX1IF)
        ;
    TX1REG = c;
}
static void send_str(const char *s) { while (*s) send(*s++); }
static void send_2(uint8_t v, char end) { send('0' + v / 10); send('0' + v % 10); if (end) send(end); }

static bool num(uint8_t at, uint8_t max, uint8_t *to)
{
    uint8_t a = cmd[at] - '0', b = cmd[at + 1] - '0', v;
    if (a > 9 || b > 9) return 0;
    v = a * 10 + b;
    if (v > max) return 0;
    *to = v;
    return 1;
}

static void run(void)
{
    static const char days[] = "SunMonTueWedThuFriSat";
    bool ok = 0;
    switch (cmd[0]) {
    case 'T': ok = num(1, 23, &t.hour) && num(3, 59, &t.min) && num(5, 59, &t.sec); break;
    case 'D': ok = num(1, 31, &t.day) && num(3, 12, &t.month) && num(5, 99, &t.year); break;
    case 'L': if (cmd[1] >= '0' && cmd[1] <= '7') { dim = cmd[1] & 7; ok = 1; } break;
    case '?':
        for (uint8_t i = 0; i < 3; i++) send(days[t.week * 3 + i]);
        send(' ');
        send_2(t.day, '/'); send_2(t.month, '/'); send_2(t.year, ' ');
        send_2(t.hour, ':'); send_2(t.min, ':'); send_2(t.sec, 0);
        ok = 1;
        break;
    }
    send_str(ok ? "\r\nok\r\n" : "\r\nerror\r\n");
}

static void receive(void)
{
    char c;
    if (RC1STAbits.OERR) { RC1STAbits.CREN = 0; RC1STAbits.CREN = 1; }
    if (!PIR3bits.RC1IF) return;
    c = RC1REG;
    if (c == '\r') { run(); len = 0; }
    else if (c == 8) { if (len) len--; }
    else if (len < sizeof cmd) cmd[len++] = c;
}

void main(void)
{
    ANSELA = 0; ANSELB = 0; ANSELC = 0; ANSELD = 0; ANSELE = 0;
    TRISA = 0; TRISB = 0xFF; TRISC = 0x83; TRISD = 0; TRISE = 0;
    WPUB = 0xFF; RC6PPS = 0x0F; RX1DTPPS = 0x17;
    T0CON1 = 0x90 | 0x02; TMR0H = 0x7F; T0CON0 = 0x80;
    T2CLKCON = 1; T2PR = 199; T2CON = 0xC0;
    PWM3DCH = 0x20; PWM3DCL = 0; PWM3CON = 0x80; RE0PPS = 0x0B;
    CM1NCH = 1; CM1PCH = 6; CM1CON1 = 0; CM1CON0 = 0x80;
    CLC1SEL0 = 0x20; CLC1SEL1 = 0x18; CLC1SEL2 = 0; CLC1SEL3 = 0;
    CLC1GLS0 = 2; CLC1GLS1 = 8; CLC1GLS2 = 0; CLC1GLS3 = 0; CLC1POL = 0x0C; CLC1CON = 0x82;
    BAUD1CON = 8; SP1BRGL = 0x40; SP1BRGH = 3; TX1STA = 0x24; RC1STA = 0x90;
    PIE0bits.TMR0IE = 1; PIE4bits.TMR2IE = 1; INTCONbits.PEIE = 1; INTCONbits.GIE = 1;
    for (;;) {
        if (pend) {
            pend--;
            second();
            if (PORTBbits.RB0) { show(0, t.hour); show(2, t.min); show(4, t.sec); }
            else { show(0, t.day); show(2, t.month); show(4, t.year); }
            if (t.sec & 1) shown[1] |= 0x80;
        }
        receive();
        PWM3DCH = dim << 4;
        if (CM1CON0bits.OUT) { LATD = 0; PIE4bits.TMR2IE = 0; SLEEP(); NOP(); PIE4bits.TMR2IE = 1; }
    }
}
