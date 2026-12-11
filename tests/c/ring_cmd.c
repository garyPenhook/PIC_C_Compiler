// results: out:48/1 outn:1 med:8/2
// Ring buffers, a command table of function pointers, struct arrays, an insertion-sort median, hex output.
#include <stdint.h>
#include <string.h>

#define RB_SIZE 32
typedef struct { uint8_t buf[RB_SIZE]; uint8_t head, tail; } ring_t;
static ring_t rx, tx;

static uint8_t rb_put(ring_t *r, uint8_t c) {
    uint8_t n = (uint8_t)((r->head + 1) & (RB_SIZE - 1));
    if (n == r->tail) return 0;
    r->buf[r->head] = c; r->head = n; return 1;
}
static int16_t rb_get(ring_t *r) {
    if (r->head == r->tail) return -1;
    uint8_t c = r->buf[r->tail];
    r->tail = (uint8_t)((r->tail + 1) & (RB_SIZE - 1));
    return c;
}

typedef struct { uint16_t id; int16_t min, max; uint8_t flags; } chan_t;
static chan_t chans[4] = {{1,-100,100,1},{2,0,1023,0},{3,-50,50,3},{4,0,255,2}};
static int16_t hist[4][5];
static uint8_t hpos;

static int16_t median5(const int16_t *v) {
    int16_t a[5]; uint8_t i, j;
    for (i = 0; i < 5; i++) a[i] = v[i];
    for (i = 1; i < 5; i++) {
        int16_t k = a[i];
        for (j = i; j > 0 && a[j-1] > k; j--) a[j] = a[j-1];
        a[j] = k;
    }
    return a[2];
}

static int16_t clamp(int16_t x, const chan_t *c) {
    if (x < c->min) return c->min;
    if (x > c->max) return c->max;
    return x;
}

static uint8_t parse_hex(char c) {
    if (c >= '0' && c <= '9') return c - '0';
    if (c >= 'a' && c <= 'f') return c - 'a' + 10;
    if (c >= 'A' && c <= 'F') return c - 'A' + 10;
    return 0xFF;
}

static void tx_str(const char *s) { while (*s) rb_put(&tx, (uint8_t)*s++); }
static void tx_hex(uint16_t v) {
    static const char d[] = "0123456789ABCDEF";
    int8_t s;
    for (s = 12; s >= 0; s -= 4) rb_put(&tx, d[(v >> s) & 15]);
}

typedef void (*cmd_fn)(uint8_t arg);
static void cmd_read(uint8_t ch) {
    if (ch < 4) { tx_str("R"); tx_hex((uint16_t)median5(hist[ch])); tx_str("\r\n"); }
}
static void cmd_flags(uint8_t ch) {
    if (ch < 4) { tx_str("F"); tx_hex(chans[ch].flags); tx_str("\r\n"); }
}
static void cmd_clear(uint8_t ch) { if (ch < 4) memset(hist[ch], 0, sizeof hist[ch]); }
static const struct { char c; cmd_fn f; } cmds[] = {
    {'r', cmd_read}, {'f', cmd_flags}, {'c', cmd_clear},
};

static void sample(uint8_t ch, int16_t raw) {
    hist[ch][hpos % 5] = clamp(raw, &chans[ch]);
    if (ch == 3) hpos++;
}

static void process(void) {
    int16_t c;
    uint8_t cmd = 0, st = 0, i;
    while ((c = rb_get(&rx)) >= 0) {
        if (st == 0) { cmd = (uint8_t)c; st = 1; }
        else {
            uint8_t a = parse_hex((char)c);
            for (i = 0; i < sizeof cmds / sizeof cmds[0]; i++)
                if (cmds[i].c == cmd && a != 0xFF) cmds[i].f(a);
            st = 0;
        }
    }
}


volatile uint8_t out[48];
volatile uint8_t outn;
volatile int16_t med[4];

int main(void)
{
    static const char script[] = "r0r1r2r3f0f2f3c1r1r9rz";
    uint16_t t;
    uint8_t ch, k;
    int16_t c;
    for (t = 0; t < 12; t++)
        for (ch = 0; ch < 4; ch++) sample(ch, (int16_t)((t * (ch + 3)) & 0x3FF) - 200);
    for (ch = 0; ch < 4; ch++) med[ch] = median5(hist[ch]);
    for (k = 0; script[k]; k++) rb_put(&rx, (uint8_t)script[k]);
    process();
    k = 0;
    while ((c = rb_get(&tx)) >= 0 && k < 47) out[k++] = (uint8_t)c;
    outn = k;
    return 0;
}
