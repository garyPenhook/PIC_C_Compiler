/* 18F16Q41: I2C host with byte count, a pressure sensor, SPI flash with transfer counter, data EEPROM. Size only. */
#include <xc.h>
#include <stdint.h>
#include <stdbool.h>

#define CS LATCbits.LATC6
struct calib { uint16_t t1; int16_t t2, t3; uint16_t p1; int16_t p2, p3; };
static struct calib cal;
static uint8_t raw[8];
static int32_t t_fine;
static int16_t temp;
struct rec { uint16_t seq; int16_t temp; uint32_t press; };
static struct rec last;
static uint32_t at;

static bool i2c_done(void)
{
    uint16_t n = 0;
    while (!I2C1PIRbits.PCIF) {
        if (I2C1ERRbits.NACKIF || ++n == 5000) { I2C1ERR = 0; I2C1CON0bits.EN = 0; I2C1CON0bits.EN = 1; return false; }
    }
    I2C1PIRbits.PCIF = 0;
    return true;
}

static bool reg_write(uint8_t reg, uint8_t v)
{
    I2C1ADB1 = 0xEC;
    I2C1CNTL = 2;
    I2C1TXB = reg;
    I2C1CON0bits.S = 1;
    while (!I2C1STAT1bits.TXBE)
        ;
    I2C1TXB = v;
    return i2c_done();
}

static bool reg_read(uint8_t reg, uint8_t *to, uint8_t n)
{
    I2C1CON0bits.RSEN = 1;
    I2C1ADB1 = 0xEC;
    I2C1CNTL = 1;
    I2C1TXB = reg;
    I2C1CON0bits.S = 1;
    while (!I2C1CON0bits.MDR)
        ;
    I2C1CON0bits.RSEN = 0;
    I2C1ADB1 = 0xED;
    I2C1CNTL = n;
    I2C1CON0bits.S = 1;
    while (n) {
        if (I2C1STAT1bits.RXBF) { *to++ = I2C1RXB; n--; }
        if (I2C1ERRbits.NACKIF) break;
    }
    return i2c_done();
}

static int32_t compensate_t(int32_t adc)
{
    int32_t a = ((adc >> 3) - ((int32_t)cal.t1 << 1)) * cal.t2 >> 11;
    int32_t b = (adc >> 4) - (int32_t)cal.t1;
    b = ((b * b >> 12) * cal.t3) >> 14;
    t_fine = a + b;
    return (t_fine * 5 + 128) >> 8;
}

static uint32_t raw20(const uint8_t *p)
{
    return (uint32_t)p[0] << 12 | (uint16_t)p[1] << 4 | p[2] >> 4;
}

static uint8_t spi(uint8_t v)
{
    SPI1TCNTL = 1;
    SPI1TXB = v;
    while (!PIR3bits.SPI1RXIF)
        ;
    return SPI1RXB;
}

static void nor_start(uint8_t cmd, uint32_t a)
{
    CS = 0;
    spi(cmd);
    spi((uint8_t)(a >> 16));
    spi((uint8_t)(a >> 8));
    spi((uint8_t)a);
}

static void nor_write(uint32_t a, const void *from, uint8_t n)
{
    const uint8_t *p = from;
    CS = 0; spi(0x06); CS = 1;
    nor_start(0x02, a);
    while (n--) spi(*p++);
    CS = 1;
    CS = 0; spi(0x05);
    while (spi(0) & 1)
        ;
    CS = 1;
}

static uint8_t ee_read(uint16_t a)
{
    NVMADRU = 0x38; NVMADRH = a >> 8; NVMADRL = (uint8_t)a;
    NVMCON1bits.CMD = 0;
    NVMCON0bits.GO = 1;
    while (NVMCON0bits.GO)
        ;
    return NVMDATL;
}

static void ee_write(uint16_t a, uint8_t v)
{
    NVMADRU = 0x38; NVMADRH = a >> 8; NVMADRL = (uint8_t)a;
    NVMDATL = v;
    NVMCON1bits.CMD = 3;
    INTCON0bits.GIE = 0;
    NVMLOCK = 0x55; NVMLOCK = 0xAA;
    NVMCON0bits.GO = 1;
    INTCON0bits.GIE = 1;
    while (NVMCON0bits.GO)
        ;
    NVMCON1bits.CMD = 0;
}

void main(void)
{
    ANSELB = 0; ANSELC = 0; TRISC = 0x20; CS = 1;
    ODCONBbits.ODCB4 = 1; ODCONBbits.ODCB6 = 1;
    RB4I2C = 0x05; RB6I2C = 0x05;
    I2C1SDAPPS = 0x0C; I2C1SCLPPS = 0x0E; RB4PPS = 0x22; RB6PPS = 0x21;
    I2C1CON0 = 0x04; I2C1CON1 = 0x80; I2C1CON2 = 0; I2C1CLK = 1; I2C1BAUD = 0x7F;
    I2C1CON0bits.EN = 1;
    SPI1CON0 = 0x02; SPI1CON1 = 0x40; SPI1CON2 = 0x03; SPI1CLK = 0; SPI1BAUD = 3;
    SPI1CON0bits.EN = 1;
    last.seq = ee_read(0) | (uint16_t)ee_read(1) << 8;
    at = (uint32_t)(last.seq & 0x1FFF) * sizeof last;
    reg_read(0x88, (uint8_t *)&cal, sizeof cal);
    reg_write(0xF4, 0x27);
    for (;;) {
        CLRWDT();
        if (!reg_read(0xF7, raw, 6)) { LATCbits.LATC7 = 1; continue; }
        LATCbits.LATC7 = 0;
        temp = (int16_t)compensate_t((int32_t)raw20(raw + 3));
        last.temp = temp;
        last.press = raw20(raw);
        last.seq++;
        nor_write(at, &last, sizeof last);
        at += sizeof last;
        if (at >= 0x100000UL) at = 0;
        if ((last.seq & 0xFF) == 0) { ee_write(0, last.seq & 0xFF); ee_write(1, last.seq >> 8); }
        __delay_ms(100);
    }
}
