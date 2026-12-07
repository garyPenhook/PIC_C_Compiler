/* textproto.c - size benchmark: a small text command protocol.
 *
 * Number formatting, a character-driven state machine and string tables in
 * program memory: typical of a UART command interface. Portable C; see
 * benchmarks/size/README.md.
 */
#include <stdint.h>

volatile char rx;              /* next received character */
volatile char tx;              /* last transmitted character */
volatile uint16_t reg_value[4];

static const char *const names[4] = { "rate", "gain", "mode", "trim" };

static void putc_(char c) { tx = c; }

static void puts_(const char *s)
{
    while (*s)
        putc_(*s++);
}

/* Unsigned decimal, no leading zeros. */
static void put_u16(uint16_t v)
{
    char digits[5];
    uint8_t n = 0;
    do {
        digits[n++] = (char)('0' + v % 10);
        v /= 10;
    } while (v);
    while (n)
        putc_(digits[--n]);
}

static int8_t find_name(const char *s, uint8_t len)
{
    for (uint8_t i = 0; i < 4; i++) {
        const char *n = names[i];
        uint8_t k = 0;
        while (k < len && n[k] == s[k])
            k++;
        if (k == len && n[k] == '\0')
            return (int8_t)i;
    }
    return -1;
}

/* Parses "name=123\n" (set) or "name?\n" (get), one character per call. */
enum { S_NAME, S_VALUE, S_SKIP };
static uint8_t state, name_len;
static char name_buf[8];
static uint16_t value;

void feed(char c)
{
    switch (state) {
    case S_NAME:
        if (c == '=' || c == '?') {
            int8_t idx = find_name(name_buf, name_len);
            if (idx < 0) {
                puts_("ERR\n");
                state = S_SKIP;
            } else if (c == '?') {
                puts_(names[idx]);
                putc_('=');
                put_u16(reg_value[idx]);
                putc_('\n');
                state = S_SKIP;
            } else {
                value = 0;
                state = S_VALUE;
            }
        } else if (name_len < sizeof name_buf) {
            name_buf[name_len++] = c;
        } else {
            state = S_SKIP;
        }
        break;
    case S_VALUE:
        if (c >= '0' && c <= '9') {
            value = value * 10 + (uint16_t)(c - '0');
        } else if (c == '\n') {
            int8_t idx = find_name(name_buf, name_len);
            reg_value[idx] = value;
            puts_("OK\n");
            name_len = 0;
            state = S_NAME;
        } else {
            state = S_SKIP;
        }
        break;
    default:
        if (c == '\n') {
            name_len = 0;
            state = S_NAME;
        }
        break;
    }
}

void main(void)
{
    for (;;)
        feed(rx);
}
