/* 16F13145: configurable logic block, CRC check of the program by the scanner, a row of flash, DAC wave table. Size only. */
#include <xc.h>
#include <stdint.h>
#include <stdbool.h>

#define ROW 32
#define STORE 0x1F00
static uint16_t row[ROW];
static volatile uint8_t phase, rate = 1;
static volatile uint8_t edges[4];
static uint8_t error;
static const uint8_t sine[64] = {
    128, 140, 152, 165, 176, 188, 198, 208, 218, 226, 234, 240, 245, 250, 253, 254, 255, 254, 253, 250, 245, 240, 234, 226, 218,
    208, 198, 188, 176, 165, 152, 140, 128, 115, 103, 90, 79, 67, 57, 47, 37, 29, 21, 15, 10, 5, 2, 1, 0, 1, 2, 5, 10, 15, 21, 29,
    37, 47, 57, 67, 79, 90, 103, 115
};

void __interrupt() isr(void)
{
    if (PIR2bits.TMR2IF) {
        PIR2bits.TMR2IF = 0;
        phase += rate;
        DAC1DATL = sine[phase >> 2];
    }
    if (PIR7bits.CLB1IF0) { PIR7bits.CLB1IF0 = 0; edges[0]++; }
    if (PIR7bits.CLB1IF1) { PIR7bits.CLB1IF1 = 0; edges[1]++; }
    if (PIR7bits.CLB1IF2) { PIR7bits.CLB1IF2 = 0; edges[2]++; }
    if (PIR7bits.CLB1IF3) { PIR7bits.CLB1IF3 = 0; edges[3]++; }
}

static uint16_t flash_read(uint16_t a)
{
    NVMCON1bits.NVMREGS = 0;
    NVMADR = a;
    NVMCON1bits.RD = 1;
    NOP(); NOP();
    return NVMDAT;
}
static void unlock(void)
{
    INTCONbits.GIE = 0;
    NVMCON2 = 0x55; NVMCON2 = 0xAA; NVMCON1bits.WR = 1;
    NOP(); NOP();
    INTCONbits.GIE = 1;
}
static void row_write(uint16_t a)
{
    NVMCON1bits.NVMREGS = 0;
    NVMADR = a;
    NVMCON1bits.FREE = 1; NVMCON1bits.WREN = 1;
    unlock();
    NVMCON1bits.WREN = 1; NVMCON1bits.LWLO = 1;
    for (uint8_t i = 0; i < ROW; i++) {
        NVMADR = a + i;
        NVMDAT = row[i];
        if (i == ROW - 1) NVMCON1bits.LWLO = 0;
        unlock();
    }
    NVMCON1bits.WREN = 0;
}

static uint16_t program_crc(uint16_t from, uint16_t to)
{
    CRCCON0 = 0; CRCCON0bits.EN = 1;
    CRCCON1 = 15; CRCCON2 = 13;
    CRCCON0bits.SETUP = 2; CRCXORH = 0x10; CRCXORL = 0x21;
    CRCCON0bits.SETUP = 0; CRCOUTH = 0xFF; CRCOUTL = 0xFF;
    SCANLADRL = (uint8_t)from; SCANLADRH = from >> 8;
    SCANHADRL = (uint8_t)to; SCANHADRH = to >> 8;
    SCANCON0bits.MD = 1; SCANCON0bits.EN = 1;
    CRCCON0bits.GO = 1;
    SCANCON0bits.SGO = 1;
    while (SCANCON0bits.SGO)
        ;
    while (CRCCON0bits.BUSY)
        ;
    return (uint16_t)CRCOUTH << 8 | CRCOUTL;
}

static void clb_input(uint32_t v)
{
    while (CLBCONbits.BUSY)
        ;
    CLBSWINU = v >> 24;
    CLBSWINH = v >> 16;
    CLBSWINM = v >> 8;
    CLBSWINL = v;
}

static uint8_t total(void)
{
    uint8_t s = 0;
    for (uint8_t i = 0; i < 4; i++) s += edges[i];
    return s;
}

void main(void)
{
    uint32_t pattern = 0x00000001UL;
    uint8_t seen = 0;
    ANSELA = 0x01; ANSELB = 0; ANSELC = 0;
    TRISA = 0x3B; TRISB = 0xF0; TRISC = 0;
    CLBIN0PPS = 0x0C; CLBIN1PPS = 0x0D; CLBIN2PPS = 0x0E; CLBIN3PPS = 0x0F;
    CLBCLK = 0; CLBPPSCON1 = 0x10; CLBPPSCON2 = 0x32; CLBPPSCON3 = 0x54; CLBPPSCON4 = 0x76;
    CLBCONbits.EN = 1;
    DAC1CON = 0; DAC1CONbits.OE = 2; DAC1CONbits.EN = 1;
    T2CLKCON = 1; T2PR = 124; T2CON = 0x80;
    for (uint8_t i = 0; i < ROW; i++) row[i] = flash_read(STORE + i);
    error = program_crc(0, STORE - 1) != row[0];
    if (row[1] <= 16) rate = (uint8_t)row[1];
    PIE2bits.TMR2IE = 1; PIE7 = 0x0F; INTCONbits.PEIE = 1; INTCONbits.GIE = 1;
    for (;;) {
        uint8_t t = total();
        CLRWDT();
        if (t != seen) {
            seen = t;
            clb_input(pattern);
            pattern <<= 1;
            if (!pattern) pattern = 1;
        }
        if (!PORTBbits.RB4 && rate < 16) { rate++; row[1] = rate; row_write(STORE); }
        if (!PORTBbits.RB5 && rate > 1) { rate--; row[1] = rate; row_write(STORE); }
        LATCbits.LATC0 = error;
        LATCbits.LATC1 = (pattern >> 16) != 0;
        LATCbits.LATC2 = edges[2] > edges[3];
    }
}
