/* 18F46K22: character display on a port, menu from tables, clock from Timer1, sounder, relay outputs. Size only. */
#include <xc.h>
#include <stdint.h>
#include <stdbool.h>

#define RS LATEbits.LATE0
#define EN LATEbits.LATE1
struct item { const char *name; uint8_t *value; uint8_t min, max, step; };
static uint8_t hour = 12, minute, second, on_hour = 7, off_hour = 22, level = 5, zone, beep_on = 1;
static volatile uint8_t tick, beep;
static const struct item menu[] = {
    {"Hour", &hour, 0, 23, 1}, {"Minute", &minute, 0, 59, 1}, {"On at", &on_hour, 0, 23, 1},
    {"Off at", &off_hour, 0, 23, 1}, {"Level", &level, 0, 100, 5}, {"Zone", &zone, 0, 3, 1}, {"Beep", &beep_on, 0, 1, 1}
};
#define ITEMS (sizeof menu / sizeof menu[0])

void __interrupt() isr(void)
{
    if (PIR1bits.TMR1IF) {
        PIR1bits.TMR1IF = 0;
        TMR1H |= 0x80;
        tick = 1;
    }
    if (PIR1bits.TMR2IF) {
        PIR1bits.TMR2IF = 0;
        if (beep) { beep--; LATCbits.LATC2 ^= 1; }
    }
}

static void lcd_write(uint8_t v, bool data)
{
    RS = data;
    LATD = v;
    EN = 1;
    NOP();
    EN = 0;
    __delay_us(40);
}
static void lcd_init(void)
{
    static const uint8_t seq[] = {0x38, 0x38, 0x38, 0x0C, 0x06, 0x01};
    __delay_ms(20);
    for (uint8_t i = 0; i < sizeof seq; i++) { lcd_write(seq[i], 0); __delay_ms(5); }
}
static uint8_t lcd_puts(const char *s)
{
    uint8_t n = 0;
    while (*s) { lcd_write(*s++, 1); n++; }
    return n;
}
static void lcd_2(uint8_t v)
{
    lcd_write('0' + v / 10, 1);
    lcd_write('0' + v % 10, 1);
}
static void lcd_3(uint8_t v)
{
    if (v >= 100) { lcd_write('1', 1); v -= 100; } else lcd_write(' ', 1);
    lcd_2(v);
}

static void show_clock(void)
{
    lcd_write(0x80, 0);
    lcd_2(hour); lcd_write(second & 1 ? ':' : ' ', 1); lcd_2(minute);
    lcd_write(' ', 1);
    lcd_puts(PORTCbits.RC3 ? "heating" : "idle   ");
}
static void show_item(uint8_t i)
{
    uint8_t n;
    lcd_write(0xC0, 0);
    n = lcd_puts(menu[i].name);
    while (n++ < 12) lcd_write(' ', 1);
    lcd_3(*menu[i].value);
}

static uint8_t key(void)
{
    static uint8_t old, same;
    uint8_t k = ~PORTB & 0x0F;
    if (k != old) { old = k; same = 0; return 0; }
    if (same < 200) same++;
    return same == 20 ? k : 0;
}

static bool active(void)
{
    if (on_hour == off_hour) return 0;
    if (on_hour < off_hour) return hour >= on_hour && hour < off_hour;
    return hour >= on_hour || hour < off_hour;
}

static void change(uint8_t i, bool up)
{
    const struct item *m = &menu[i];
    uint8_t v = *m->value;
    if (up) v = v >= m->max ? m->min : v + m->step;
    else v = v <= m->min ? m->max : v - m->step;
    *m->value = v;
}

void main(void)
{
    uint8_t cur = 0;
    ANSELB = 0; ANSELC = 0; ANSELD = 0; ANSELE = 0;
    TRISB = 0x0F; TRISC = 0x03; TRISD = 0; TRISE = 0;
    INTCON2bits.nRBPU = 0; WPUB = 0x0F;
    T1CON = 0x8B; T2CON = 0x7E; PR2 = 124;
    PIE1bits.TMR1IE = 1; PIE1bits.TMR2IE = 1; INTCONbits.PEIE = 1; INTCONbits.GIE = 1;
    lcd_init();
    show_item(0);
    for (;;) {
        uint8_t k = key();
        if (tick) {
            tick = 0;
            if (++second == 60) {
                second = 0;
                if (++minute == 60) { minute = 0; if (++hour == 24) hour = 0; }
            }
            show_clock();
            LATCbits.LATC3 = active();
            LATC = (LATC & 0x0F) | (uint8_t)(1 << zone) << 4;
        }
        if (k) {
            if (beep_on) beep = 100;
            if (k & 1) cur = cur ? cur - 1 : ITEMS - 1;
            if (k & 2) { if (++cur == ITEMS) cur = 0; }
            if (k & 4) change(cur, 1);
            if (k & 8) change(cur, 0);
            show_item(cur);
        }
        __delay_ms(1);
    }
}
