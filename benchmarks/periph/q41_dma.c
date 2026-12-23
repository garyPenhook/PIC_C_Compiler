/* 18F16Q41: UART frames moved by DMA, CRC module, vectored interrupts, low-voltage detect. Size only. */
#include <xc.h>
#include <stdint.h>
#include <stdbool.h>

#define FRAME 24
static uint8_t rx[FRAME], tx[FRAME];
static volatile uint8_t rx_ready, idle, tx_busy;
static volatile uint16_t tick;
static uint8_t node = 0x11;
static uint16_t bad, good;
static bool low_volt;

void __interrupt(irq(TMR0)) on_tick(void)
{
    PIR3bits.TMR0IF = 0;
    tick++;
    if (idle && --idle == 0) rx_ready = 1;
}

void __interrupt(irq(U1RX)) on_byte(void)
{
    idle = 4;
    PIR4bits.U1RXIF = 0;
}

void __interrupt(irq(DMA2SCNT)) on_sent(void)
{
    PIR6bits.DMA2SCNTIF = 0;
    tx_busy = 0;
}

void __interrupt(irq(HLVD)) on_low(void)
{
    PIR0bits.HLVDIF = 0;
    low_volt = 1;
}

static void uart_init(void)
{
    U1BRGL = 0x44; U1BRGH = 0x03;
    U1CON0 = 0; U1CON0bits.BRGS = 1; U1CON0bits.TXEN = 1; U1CON0bits.RXEN = 1;
    U1CON2 = 0;
    U1CON1bits.ON = 1;
}

static void dma_rx_init(void)
{
    DMASELECT = 0;
    DMAnCON0 = 0;
    DMAnCON1 = 0x60;
    DMAnSSA = (uint16_t)&U1RXB;
    DMAnSSZ = 1;
    DMAnDSA = (uint16_t)rx;
    DMAnDSZ = FRAME;
    DMAnSIRQ = IRQ_U1RX;
    DMAnCON0 = 0xC0;
}

static void dma_tx_init(void)
{
    DMASELECT = 1;
    DMAnCON0 = 0;
    DMAnCON1 = 0x03;
    DMAnDSA = (uint16_t)&U1TXB;
    DMAnDSZ = 1;
    DMAnSIRQ = IRQ_U1TX;
}

static void dma_send(uint8_t n)
{
    while (tx_busy)
        ;
    tx_busy = 1;
    DMASELECT = 1;
    DMAnCON0bits.EN = 0;
    DMAnSSA = (uint16_t)tx;
    DMAnSSZ = n;
    DMAnCON0bits.EN = 1;
    DMAnCON0bits.SIRQEN = 1;
}

static uint16_t crc(const uint8_t *p, uint8_t n)
{
    CRCCON0 = 0x80;
    CRCCON1 = 15; CRCCON2 = 7;
    CRCCON0bits.SETUP = 2; CRCXORH = 0x80; CRCXORL = 0x05;
    CRCCON0bits.SETUP = 0; CRCOUTH = 0xFF; CRCOUTL = 0xFF;
    CRCCON0bits.CRCGO = 1;
    while (n--) {
        while (CRCCON0bits.FULL)
            ;
        CRCDATAL = *p++;
    }
    while (CRCCON0bits.CRCBUSY)
        ;
    return (uint16_t)CRCOUTH << 8 | CRCOUTL;
}

static void put16(uint8_t *p, uint16_t v) { p[0] = v >> 8; p[1] = (uint8_t)v; }

static uint8_t answer(void)
{
    switch (rx[1]) {
    case 1:
        put16(&tx[2], tick);
        put16(&tx[4], good);
        put16(&tx[6], bad);
        tx[8] = low_volt;
        return 9;
    case 2:
        LATC = rx[2];
        tx[2] = PORTC;
        return 3;
    case 3:
        if (rx[2] < 0x20) { tx[2] = (uint8_t)~rx[2]; node = rx[2]; return 3; }
        break;
    case 4:
        for (uint8_t i = 0; i < 16; i++) tx[2 + i] = rx[2 + i];
        return 18;
    }
    tx[1] |= 0x80;
    return 2;
}

void main(void)
{
    ANSELA = 0; ANSELB = 0; ANSELC = 0;
    TRISC = 0; TRISB = 0x20;
    U1RXPPS = 0x0D; RB7PPS = 0x10;
    T0CON1 = 0x44; TMR0H = 249; T0CON0 = 0x80;
    HLVDCON1 = 9; HLVDCON0bits.INTL = 1; HLVDCON0bits.EN = 1;
    uart_init(); dma_rx_init(); dma_tx_init();
    PIE3bits.TMR0IE = 1; PIE4bits.U1RXIE = 1; PIE6bits.DMA2SCNTIE = 1; PIE0bits.HLVDIE = 1;
    INTCON0bits.GIE = 1;
    for (;;) {
        uint8_t n;
        if (!rx_ready) continue;
        rx_ready = 0;
        DMASELECT = 0;
        n = (uint8_t)(DMAnDPTR - (uint16_t)rx);
        if (n > 3 && rx[0] == node) {
            uint16_t c = crc(rx, n - 2);
            if (rx[n - 2] == (c >> 8) && rx[n - 1] == (uint8_t)c) {
                good++;
                tx[0] = node; tx[1] = rx[1];
                n = answer();
                c = crc(tx, n);
                put16(tx + n, c);
                dma_send(n + 2);
            } else bad++;
        }
        dma_rx_init();
    }
}
