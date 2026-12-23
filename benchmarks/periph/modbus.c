/* A Modbus RTU slave on the first EUSART: framing by timer, CRC in software, registers and coils. Size only. */
#include <xc.h>
#include <stdint.h>
#include <stdbool.h>

#if defined(__18F27Q10) || defined(_18F27Q10)
#define T_IF PIR4bits.TMR2IF
#define T_IE PIE4bits.TMR2IE
#define T_SET() (T2CLKCON = 1, T2PR = 218, T2CON = 0xC3)
#define TM T2TMR
#define RC_IF PIR3bits.RC1IF
#define RC_IE PIE3bits.RC1IE
#define TX_IF PIR3bits.TX1IF
#define TX_IE PIE3bits.TX1IE
#elif defined(__18F46K22) || defined(_18F46K22)
#define T_IF PIR1bits.TMR2IF
#define T_IE PIE1bits.TMR2IE
#define T_SET() (PR2 = 218, T2CON = 0x1E)
#define TM TMR2
#define RC_IF PIR1bits.RC1IF
#define RC_IE PIE1bits.RC1IE
#define TX_IF PIR1bits.TX1IF
#define TX_IE PIE1bits.TX1IE
#else
#define T_IF PIR1bits.TMR2IF
#define T_IE PIE1bits.TMR2IE
#define T_SET() (T2CLKCON = 1, T2PR = 218, T2CON = 0xC3)
#define TM T2TMR
#define RC_IF PIR3bits.RC1IF
#define RC_IE PIE3bits.RC1IE
#define TX_IF PIR3bits.TX1IF
#define TX_IE PIE3bits.TX1IE
#endif

#define REGS 16
#define BUF 40
static uint16_t reg[REGS];
static uint8_t coil[2];
static uint8_t buf[BUF];
static volatile uint8_t len, pos, count, frame;
static uint8_t address = 7;
static uint16_t errors;
#define DE LATCbits.LATC5

void __interrupt() isr(void)
{
    if (RC_IE && RC_IF) {
        uint8_t c = RC1REG;
        if (!frame && len < BUF) buf[len++] = c;
        TM = 0;
        T_IF = 0;
        T_IE = 1;
    }
    if (T_IE && T_IF) {
        T_IF = 0;
        T_IE = 0;
        frame = 1;
    }
    if (TX_IE && TX_IF) {
        TX1REG = buf[pos++];
        if (pos == count) TX_IE = 0;
    }
}

static uint16_t crc16(uint8_t n)
{
    uint16_t c = 0xFFFF;
    const uint8_t *p = buf;
    while (n--) {
        c ^= *p++;
        for (uint8_t i = 0; i < 8; i++) {
            if (c & 1) c = (c >> 1) ^ 0xA001;
            else c >>= 1;
        }
    }
    return c;
}

static void reply(uint8_t n)
{
    uint16_t c = crc16(n);
    buf[n++] = (uint8_t)c;
    buf[n++] = c >> 8;
    DE = 1;
    count = n;
    pos = 0;
    TX_IE = 1;
    while (TX_IE || !TX1STAbits.TRMT)
        ;
    DE = 0;
}

static uint16_t word(uint8_t i) { return (uint16_t)buf[i] << 8 | buf[i + 1]; }

static uint8_t except(uint8_t code)
{
    buf[1] |= 0x80;
    buf[2] = code;
    return 3;
}

static uint8_t handle(uint8_t n)
{
    uint16_t a = word(2), q = word(4);
    switch (buf[1]) {
    case 1:
        if (a + q > 16 || q == 0) return except(2);
        buf[2] = (uint8_t)((q + 7) / 8);
        buf[3] = 0; buf[4] = 0;
        for (uint8_t i = 0; i < (uint8_t)q; i++) {
            uint8_t s = (uint8_t)a + i;
            if (coil[s >> 3] & (1 << (s & 7))) buf[3 + (i >> 3)] |= 1 << (i & 7);
        }
        return 3 + buf[2];
    case 3:
    case 4:
        if (a >= REGS || q > REGS - a) return except(2);
        buf[2] = (uint8_t)q * 2;
        for (uint8_t i = 0; i < (uint8_t)q; i++) {
            uint16_t v = reg[(uint8_t)a + i];
            buf[3 + i * 2] = v >> 8;
            buf[4 + i * 2] = (uint8_t)v;
        }
        return 3 + buf[2];
    case 5:
        if (a >= 16) return except(2);
        if (q == 0xFF00) coil[a >> 3] |= 1 << (a & 7);
        else if (q == 0) coil[a >> 3] &= ~(1 << (a & 7));
        else return except(3);
        return 6;
    case 6:
        if (a >= REGS) return except(2);
        reg[a] = q;
        return 6;
    case 16:
        if (a >= REGS || q > REGS - a || buf[6] != (uint8_t)(q * 2) || n != 7 + buf[6]) return except(3);
        for (uint8_t i = 0; i < (uint8_t)q; i++) reg[(uint8_t)a + i] = word(7 + i * 2);
        return 6;
    }
    return except(1);
}

void main(void)
{
    ANSELC = 0; TRISC = 0x80;
    T_SET();
#if defined(__18F46K22) || defined(_18F46K22)
    BAUDCON1 = 8; SPBRGH1 = 3; SPBRG1 = 0x40; TXSTA1 = 0x24; RCSTA1 = 0x90;
#else
    RC6PPS = 9; BAUD1CON = 8; SP1BRGH = 3; SP1BRGL = 0x40; TX1STA = 0x24; RC1STA = 0x90;
#endif
    RC_IE = 1; INTCONbits.PEIE = 1; INTCONbits.GIE = 1;
    for (;;) {
        CLRWDT();
        reg[0] = PORTB;
        LATA = coil[0];
        if (frame) {
            uint8_t n = len;
            if (n >= 8 && (buf[0] == address || buf[0] == 0)) {
                if (crc16(n) == 0) {
                    bool all = buf[0] == 0;
                    n = handle(n - 2);
                    if (!all) reply(n);
                } else errors++;
            }
            reg[1] = errors;
            len = 0;
            frame = 0;
        }
    }
}
