/* Protocols made in software on port pins: one-wire thermometer, LED strip, shift registers, matrix keypad. Size only. */
#include <xc.h>
#include <stdint.h>
#ifndef _XTAL_FREQ
#define _XTAL_FREQ 32000000UL
#endif

#define OW_LOW() (LATBbits.LATB0 = 0, TRISBbits.TRISB0 = 0)
#define OW_REL() (TRISBbits.TRISB0 = 1)
#define OW_IN PORTBbits.RB0
#define LED LATBbits.LATB1
#define SDA LATBbits.LATB2
#define SCK LATBbits.LATB3
#define LAT LATBbits.LATB4

struct rgb { uint8_t r, g, b; };
static struct rgb strip[8];
static uint8_t rom[9];
static int16_t temp;

static uint8_t ow_reset(void)
{
    uint8_t p;
    OW_LOW();
    __delay_us(480);
    OW_REL();
    __delay_us(70);
    p = !OW_IN;
    __delay_us(410);
    return p;
}

static uint8_t ow_bit(uint8_t b)
{
    uint8_t r;
    OW_LOW();
    __delay_us(3);
    if (b) OW_REL();
    __delay_us(10);
    r = OW_IN;
    __delay_us(50);
    OW_REL();
    return r;
}

static uint8_t ow_byte(uint8_t v)
{
    for (uint8_t i = 0; i < 8; i++) {
        uint8_t r = ow_bit(v & 1);
        v >>= 1;
        if (r) v |= 0x80;
    }
    return v;
}

static uint8_t crc8(const uint8_t *p, uint8_t n)
{
    uint8_t c = 0;
    while (n--) {
        uint8_t b = *p++;
        for (uint8_t i = 0; i < 8; i++) {
            uint8_t m = (c ^ b) & 1;
            c >>= 1;
            if (m) c ^= 0x8C;
            b >>= 1;
        }
    }
    return c;
}

static uint8_t read_temp(void)
{
    if (!ow_reset()) return 0;
    ow_byte(0xCC);
    ow_byte(0xBE);
    for (uint8_t i = 0; i < 9; i++) rom[i] = ow_byte(0xFF);
    if (crc8(rom, 8) != rom[8]) return 0;
    temp = (int16_t)((uint16_t)rom[1] << 8 | rom[0]);
    ow_reset();
    ow_byte(0xCC);
    ow_byte(0x44);
    return 1;
}

static void led_byte(uint8_t v)
{
    for (uint8_t i = 8; i; i--) {
        LED = 1;
        if (v & 0x80) { NOP(); NOP(); NOP(); }
        LED = 0;
        v <<= 1;
    }
}

static void strip_show(void)
{
    INTCONbits.GIE = 0;
    for (uint8_t i = 0; i < 8; i++) {
        led_byte(strip[i].g);
        led_byte(strip[i].r);
        led_byte(strip[i].b);
    }
    INTCONbits.GIE = 1;
    __delay_us(60);
}

static void shift16(uint16_t v)
{
    LAT = 0;
    for (uint8_t i = 0; i < 16; i++) {
        SDA = (v & 0x8000) != 0;
        SCK = 1;
        v <<= 1;
        SCK = 0;
    }
    LAT = 1;
}

static uint8_t key_scan(void)
{
    static const char map[17] = "123A456B789C*0#D";
    for (uint8_t row = 0; row < 4; row++) {
        LATC = (uint8_t)~(1 << row);
        __delay_us(5);
        uint8_t col = (PORTC >> 4) & 0x0F;
        if (col != 0x0F) {
            uint8_t c = 0;
            while (col & 1) { col >>= 1; c++; }
            return map[row * 4 + c];
        }
    }
    return 0;
}

void main(void)
{
    uint8_t k, last = 0, n = 0;
    ANSELB = 0; ANSELC = 0;
    TRISB = 0x01; TRISC = 0xF0;
    WPUC = 0xF0;
    for (;;) {
        k = key_scan();
        if (k && k != last) {
            if (k >= '0' && k <= '9') n = n * 10 + (k - '0');
            else if (k == '#') n = 0;
        }
        last = k;
        if (read_temp()) {
            uint8_t deg = temp >> 4;
            for (uint8_t i = 0; i < 8; i++) {
                strip[i].r = deg > 20 + i ? 64 : 0;
                strip[i].g = i == (n & 7) ? 32 : 0;
                strip[i].b = temp < 0 ? 64 : 4;
            }
            strip_show();
        }
        shift16((uint16_t)n << 8 | (uint8_t)(temp >> 4));
        __delay_ms(20);
    }
}
