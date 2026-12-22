/* SPI and port pins: a flash chip over the MSSP, a character display on four data lines, keys and a shift register. Size only. */
#include <xc.h>
#include <stdint.h>
#include <stdbool.h>

#define CS LATCbits.LATC2
#define LCD_RS LATBbits.LATB4
#define LCD_E LATBbits.LATB5
#define SDA_LAT LATAbits.LATA4
#define SCK_LAT LATAbits.LATA5

static uint8_t spi(uint8_t v)
{
    SSP1BUF = v;
    while (!SSP1STATbits.BF)
        ;
    return SSP1BUF;
}

static void nor_cmd(uint8_t c, uint32_t a)
{
    CS = 0;
    spi(c); spi((uint8_t)(a >> 16)); spi((uint8_t)(a >> 8)); spi((uint8_t)a);
}
static void nor_read(uint32_t a, uint8_t *to, uint8_t n)
{
    nor_cmd(0x03, a);
    do *to++ = spi(0xFF); while (--n);
    CS = 1;
}
static void nor_wait(void)
{
    uint8_t s;
    do { CS = 0; spi(0x05); s = spi(0xFF); CS = 1; } while (s & 1);
}
static void nor_write(uint32_t a, const uint8_t *from, uint8_t n)
{
    CS = 0; spi(0x06); CS = 1;
    nor_cmd(0x02, a);
    while (n--) spi(*from++);
    CS = 1;
    nor_wait();
}

static void lcd_nibble(uint8_t v)
{
    LATB = (LATB & 0xF0) | (v & 0x0F);
    LCD_E = 1; NOP(); LCD_E = 0;
}
static void lcd_byte(uint8_t v, bool data)
{
    LCD_RS = data;
    lcd_nibble(v >> 4);
    lcd_nibble(v);
}
static void lcd_goto(uint8_t row, uint8_t col) { lcd_byte(0x80 | (row ? 0x40 : 0) | col, 0); }
static void lcd_text(const char *s) { while (*s) lcd_byte(*s++, 1); }
static void lcd_num(uint16_t v)
{
    char b[6]; uint8_t i = 5;
    b[5] = 0;
    do { b[--i] = '0' + v % 10; v /= 10; } while (v);
    lcd_text(b + i);
}

static void shift_out(uint8_t v)
{
    for (uint8_t i = 0; i < 8; i++) {
        SDA_LAT = (v & 0x80) != 0;
        SCK_LAT = 1;
        v <<= 1;
        SCK_LAT = 0;
    }
}

static uint8_t keys(void)
{
    static uint8_t last, count, state;
    uint8_t now = (uint8_t)~PORTA & 0x0F;
    if (now != last) { last = now; count = 0; }
    else if (count < 5 && ++count == 5) { uint8_t hit = now & ~state; state = now; return hit; }
    return 0;
}

static uint8_t page[16];

int main(void)
{
    uint16_t n = 0;
    TRISB = 0; TRISCbits.TRISC2 = 0; CS = 1;
    SSP1STAT = 0x40; SSP1CON1 = 0x22;
    lcd_byte(0x33, 0); lcd_byte(0x32, 0); lcd_byte(0x28, 0); lcd_byte(0x0C, 0); lcd_byte(0x01, 0);
    nor_read(0x001000, page, 16);
    for (;;) {
        uint8_t k = keys();
        if (k & 1) n++;
        if (k & 2) n--;
        if (k & 4) { page[0] = n >> 8; page[1] = (uint8_t)n; nor_write(0x001000UL + n, page, 16); }
        if (k & 8) { nor_read(0x001000, page, 2); n = ((uint16_t)page[0] << 8) | page[1]; }
        if (k) { lcd_goto(0, 3); lcd_text("Count "); lcd_num(n); lcd_goto(1, 0); lcd_text(PORTCbits.RC5 ? "on " : "off"); }
        shift_out((uint8_t)n);
    }
}
