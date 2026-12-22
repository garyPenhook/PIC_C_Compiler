/* Serial modules: a UART with ring buffers fed by the interrupt, and an I2C master with sensor registers. Size only. */
#include <xc.h>
#include <stdint.h>
#include <stdbool.h>

#define RX_SIZE 16
#define TX_SIZE 32
static volatile uint8_t rx_buf[RX_SIZE], tx_buf[TX_SIZE];
static volatile uint8_t rx_head, rx_tail, tx_head, tx_tail;
static volatile uint16_t ms;
static volatile struct { uint8_t overrun : 1, framing : 1, tick : 1; } flags;

void __interrupt() isr(void)
{
    if (PIR0bits.TMR0IF) {
        PIR0bits.TMR0IF = 0;
        TMR0H = 0xF0; TMR0L = 0x60;
        ms++;
        if ((ms & 0x3FF) == 0)
            flags.tick = 1;
    }
    if (PIE3bits.RC1IE && PIR3bits.RC1IF) {
        if (RC1STAbits.OERR) {
            RC1STAbits.CREN = 0;
            RC1STAbits.CREN = 1;
            flags.overrun = 1;
        } else {
            uint8_t next = (rx_head + 1) & (RX_SIZE - 1);
            if (RC1STAbits.FERR)
                flags.framing = 1;
            uint8_t c = RC1REG;
            if (next != rx_tail) {
                rx_buf[rx_head] = c;
                rx_head = next;
            }
        }
    }
    if (PIE3bits.TX1IE && PIR3bits.TX1IF) {
        if (tx_head == tx_tail) {
            PIE3bits.TX1IE = 0;
        } else {
            TX1REG = tx_buf[tx_tail];
            tx_tail = (tx_tail + 1) % TX_SIZE;
        }
    }
}

static void uart_put(uint8_t c)
{
    uint8_t next = (tx_head + 1) % TX_SIZE;
    while (next == tx_tail)
        ;
    tx_buf[tx_head] = c;
    tx_head = next;
    PIE3bits.TX1IE = 1;
}

static bool uart_get(uint8_t *c)
{
    if (rx_head == rx_tail)
        return false;
    *c = rx_buf[rx_tail];
    rx_tail = (rx_tail + 1) & (RX_SIZE - 1);
    return true;
}

static void uart_text(const char *s) { while (*s) uart_put(*s++); }
static void uart_hex(uint8_t v)
{
    static const char digit[] = "0123456789ABCDEF";
    uart_put(digit[v >> 4]);
    uart_put(digit[v & 15]);
}

static bool i2c_wait(void)
{
    uint8_t n = 255;
    while (!PIR3bits.SSP1IF)
        if (--n == 0)
            return false;
    PIR3bits.SSP1IF = 0;
    return true;
}
static bool i2c_start(uint8_t addr)
{
    PIR3bits.SSP1IF = 0;
    SSP1CON2bits.SEN = 1;
    if (!i2c_wait()) return false;
    SSP1BUF = addr;
    return i2c_wait() && !SSP1CON2bits.ACKSTAT;
}
static bool i2c_write(uint8_t v)
{
    SSP1BUF = v;
    return i2c_wait() && !SSP1CON2bits.ACKSTAT;
}
static uint8_t i2c_read(bool last)
{
    uint8_t v;
    SSP1CON2bits.RCEN = 1;
    i2c_wait();
    v = SSP1BUF;
    SSP1CON2bits.ACKDT = last;
    SSP1CON2bits.ACKEN = 1;
    i2c_wait();
    return v;
}
static void i2c_stop(void) { SSP1CON2bits.PEN = 1; i2c_wait(); }

static bool sensor_read(uint8_t reg, uint8_t *to, uint8_t n)
{
    bool ok = i2c_start(0x90) && i2c_write(reg) && i2c_start(0x91);
    if (ok)
        while (n--)
            *to++ = i2c_read(n == 0);
    i2c_stop();
    return ok;
}

int main(void)
{
    uint8_t c, raw[4];
    SP1BRG = 0x01A0; TX1STA = 0x24; RC1STA = 0x90; SSP1ADD = 0x9F; SSP1CON1 = 0x28;
    PIE0bits.TMR0IE = 1; PIE3bits.RC1IE = 1;
    INTCONbits.PEIE = 1; INTCONbits.GIE = 1;
    for (;;) {
        if (uart_get(&c)) {
            switch (c) {
            case 'r':
                if (sensor_read(0x05, raw, 4)) {
                    uint16_t t = ((uint16_t)raw[0] << 8) | raw[1];
                    uint16_t h = ((uint16_t)raw[2] << 8) | raw[3];
                    uart_text("T=");
                    uart_hex(t >> 8); uart_hex((uint8_t)t);
                    uart_text(" H=");
                    uart_hex(h >> 8); uart_hex((uint8_t)h);
                } else
                    uart_text("nak");
                break;
            case '1': LATBbits.LATB0 = 1; break;
            case '0': LATBbits.LATB0 = 0; break;
            case 't': LATBbits.LATB1 ^= 1; break;
            default: uart_put('?');
            }
            uart_put('\r'); uart_put('\n');
        }
        if (flags.tick) {
            flags.tick = 0;
            LATBbits.LATB2 = !LATBbits.LATB2;
        }
    }
}
