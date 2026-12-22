/* Front panel: pin-change interrupts, rotary encoder, debounced keys, multiplexed digits, second EUSART and I2C clock chip. Size only. */
#include <xc.h>
#include <stdint.h>

#if defined(__18F27Q10) || defined(_18F27Q10)
#define T2_IF PIR4bits.TMR2IF
#define T2_IE PIE4bits.TMR2IE
#define SSP_IF PIR3bits.SSP2IF
#define TX_IF PIR3bits.TX2IF
#define RC_IF PIR3bits.RC2IF
#else
#define T2_IF PIR1bits.TMR2IF
#define T2_IE PIE1bits.TMR2IE
#define SSP_IF PIR4bits.SSP2IF
#define TX_IF PIR3bits.TX2IF
#define RC_IF PIR3bits.RC2IF
#endif

static const uint8_t seg[16] = {0x3F, 0x06, 0x5B, 0x4F, 0x66, 0x6D, 0x7D, 0x07, 0x7F, 0x6F, 0x77, 0x7C, 0x39, 0x5E, 0x79, 0x71};
static const int8_t quad[16] = {0, -1, 1, 0, 1, 0, 0, -1, -1, 0, 0, 1, 0, 1, -1, 0};
static volatile uint8_t digit[4], ticks;
static volatile int8_t turn;
static volatile uint8_t keys, pressed;
static uint8_t cur, enc, cnt0, cnt1;
struct clock { uint8_t sec, min, hour, day, date, month, year; };
static struct clock now;
static uint16_t alarm = 7 * 60 + 30;

static void debounce(void)
{
    uint8_t d = keys ^ (uint8_t)~PORTB;
    cnt0 = ~(cnt0 & d);
    cnt1 = cnt0 ^ (cnt1 & d);
    d &= cnt0 & cnt1;
    keys ^= d;
    pressed |= keys & d;
}

void __interrupt() isr(void)
{
    if (PIR0bits.IOCIF) {
        IOCAF = 0;
        enc = (enc << 2 | (PORTA & 3)) & 15;
        turn += quad[enc];
    }
    if (T2_IE && T2_IF) {
        T2_IF = 0;
        LATA |= 0xF0;
        LATC = digit[cur];
        LATA &= ~(0x10 << cur);
        cur = (cur + 1) & 3;
        if (++ticks == 200) ticks = 0;
        if ((ticks & 7) == 0) debounce();
    }
}

static void wait(void)
{
    while (!SSP_IF)
        ;
    SSP_IF = 0;
}

static uint8_t put(uint8_t v)
{
    SSP2BUF = v;
    wait();
    return !SSP2CON2bits.ACKSTAT;
}

static uint8_t get(uint8_t ack)
{
    uint8_t v;
    SSP2CON2bits.RCEN = 1;
    wait();
    v = SSP2BUF;
    SSP2CON2bits.ACKDT = !ack;
    SSP2CON2bits.ACKEN = 1;
    wait();
    return v;
}

static uint8_t from_bcd(uint8_t v) { return (v >> 4) * 10 + (v & 15); }
static uint8_t to_bcd(uint8_t v) { return (uint8_t)(v / 10 << 4) | v % 10; }

static uint8_t clock_read(void)
{
    static const uint8_t mask[7] = {0x7F, 0x7F, 0x3F, 0x07, 0x3F, 0x1F, 0xFF};
    uint8_t *p = (uint8_t *)&now, ok;
    SSP2CON2bits.SEN = 1; wait();
    ok = put(0xD0) && put(0);
    if (ok) {
        SSP2CON2bits.RSEN = 1; wait();
        put(0xD1);
        for (uint8_t i = 0; i < 7; i++) *p++ = from_bcd(get(i != 6) & mask[i]);
    }
    SSP2CON2bits.PEN = 1; wait();
    return ok;
}

static void clock_set(void)
{
    SSP2CON2bits.SEN = 1; wait();
    put(0xD0); put(0);
    put(to_bcd(now.sec)); put(to_bcd(now.min)); put(to_bcd(now.hour));
    SSP2CON2bits.PEN = 1; wait();
}

static void show(uint8_t hi, uint8_t lo, uint8_t dot)
{
    digit[0] = seg[hi / 10];
    digit[1] = seg[hi % 10] | (dot ? 0x80 : 0);
    digit[2] = seg[lo / 10];
    digit[3] = seg[lo % 10];
}

static void send(uint8_t c)
{
    while (!TX_IF)
        ;
    TX2REG = c;
}

static void send2(uint8_t v)
{
    v = to_bcd(v);
    send('0' + (v >> 4));
    send('0' + (v & 15));
}

void main(void)
{
    uint8_t editing = 0;
    ANSELA = 0; ANSELB = 0; ANSELC = 0;
    TRISA = 0x0F; TRISB = 0xFF; TRISC = 0;
    WPUB = 0x0F;
    IOCAP = 3; IOCAN = 3;
    T2CLKCON = 1; T2PR = 249; T2CON = 0xD0;
    SSP2ADD = 79; SSP2CON1 = 0x28;
    SP2BRGL = 68; SP2BRGH = 0; BAUD2CONbits.BRG16 = 1; TX2STA = 0x24; RC2STA = 0x90;
    PIE0bits.IOCIE = 1; T2_IE = 1;
    INTCONbits.PEIE = 1; INTCONbits.GIE = 1;
    for (;;) {
        uint8_t p;
        INTCONbits.GIE = 0;
        p = pressed; pressed = 0;
        INTCONbits.GIE = 1;
        if (p & 1) editing = !editing;
        if (editing) {
            int8_t t = turn;
            turn = 0;
            if (t > 0) { if (++now.min >= 60) now.min = 0; }
            else if (t < 0) now.min = now.min ? now.min - 1 : 59;
            if (p & 2) { if (++now.hour == 24) now.hour = 0; }
            if (p & 4) { clock_set(); editing = 0; }
        } else if (ticks == 0 && clock_read()) {
            send2(now.hour); send(':'); send2(now.min); send(':'); send2(now.sec); send('\r'); send('\n');
        }
        show(now.hour, now.min, now.sec & 1);
        LATBbits.LATB7 = (uint16_t)now.hour * 60 + now.min == alarm;
        if (RC_IF && RC2REG == 'A') alarm = (uint16_t)now.hour * 60 + now.min;
    }
}
