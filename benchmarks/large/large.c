// results: res:64/4
// A large firmware-like program for studying the generated code: containers, checksums, fixed point, parsing,
// scheduling, graphics and sorting. Every module leaves a value in res[], to compare against another compiler.
// It uses no device header, so the same source builds with cpic and XC8.
#include <stdint.h>
#include <string.h>

volatile uint32_t res[16];
volatile uint8_t seed = 7;

/* ---- pseudo random ---- */
static uint16_t lfsr = 0xACE1u;
static uint8_t rnd8(void) {
    uint8_t i;
    for (i = 0; i < 8; i++) {
        uint16_t lsb = lfsr & 1u;
        lfsr >>= 1;
        if (lsb) lfsr ^= 0xB400u;
    }
    return (uint8_t)lfsr;
}

/* ---- ring buffer ---- */
typedef struct {
    uint8_t data[32];
    uint8_t head, tail, count;
    uint16_t dropped;
} ring_t;
static ring_t rx, tx;

static void ring_init(ring_t *r) { r->head = r->tail = r->count = 0; r->dropped = 0; }
static uint8_t ring_put(ring_t *r, uint8_t c) {
    if (r->count == sizeof r->data) { r->dropped++; return 0; }
    r->data[r->head] = c;
    r->head = (r->head + 1) & 31;
    r->count++;
    return 1;
}
static int ring_get(ring_t *r) {
    uint8_t c;
    if (r->count == 0) return -1;
    c = r->data[r->tail];
    r->tail = (r->tail + 1) & 31;
    r->count--;
    return c;
}

/* ---- checksums ---- */
static uint8_t crc8(const uint8_t *p, uint8_t n) {
    uint8_t crc = 0, i;
    while (n--) {
        crc ^= *p++;
        for (i = 0; i < 8; i++)
            crc = (crc & 0x80) ? (uint8_t)((crc << 1) ^ 0x07) : (uint8_t)(crc << 1);
    }
    return crc;
}
static uint16_t crc16(const uint8_t *p, uint16_t n) {
    uint16_t crc = 0xFFFF;
    uint8_t i;
    while (n--) {
        crc ^= (uint16_t)*p++ << 8;
        for (i = 0; i < 8; i++)
            crc = (crc & 0x8000u) ? (crc << 1) ^ 0x1021u : crc << 1;
    }
    return crc;
}
static const uint32_t crc_nib[16] = {
    0x00000000, 0x1DB71064, 0x3B6E20C8, 0x26D930AC, 0x76DC4190, 0x6B6B51F4, 0x4DB26158, 0x5005713C,
    0xEDB88320, 0xF00F9344, 0xD6D6A3E8, 0xCB61B38C, 0x9B64C2B0, 0x86D3D2D4, 0xA00AE278, 0xBDBDF21C };
static uint32_t crc32(const uint8_t *p, uint16_t n) {
    uint32_t c = 0xFFFFFFFFUL;
    while (n--) {
        c ^= *p++;
        c = (c >> 4) ^ crc_nib[c & 15];
        c = (c >> 4) ^ crc_nib[c & 15];
    }
    return ~c;
}
static uint16_t fletcher16(const uint8_t *p, uint16_t n) {
    uint16_t a = 0, b = 0, i;
    for (i = 0; i < n; i++) { a = (a + p[i]) % 255; b = (b + a) % 255; }
    return (b << 8) | a;
}

/* ---- fixed point and control ---- */
typedef int16_t q8_t;
static q8_t qmul(q8_t a, q8_t b) { return (q8_t)(((int32_t)a * b) >> 8); }

typedef struct {
    q8_t kp, ki, kd;
    int32_t integ;
    int16_t last, lo, hi;
} pid_ctl_t;
static pid_ctl_t pid_a = { 0x0180, 0x0020, 0x0040, 0, 0, -1000, 1000 };
static pid_ctl_t pid_b = { 0x0100, 0x0010, 0x0000, 0, 0, 0, 255 };

static int16_t pid_step(pid_ctl_t *c, int16_t set, int16_t meas) {
    int16_t err = set - meas;
    int32_t out;
    c->integ += err;
    if (c->integ > 20000) c->integ = 20000;
    if (c->integ < -20000) c->integ = -20000;
    out = (int32_t)c->kp * err + (int32_t)c->ki * c->integ + (int32_t)c->kd * (err - c->last);
    c->last = err;
    out >>= 8;
    if (out > c->hi) out = c->hi;
    if (out < c->lo) out = c->lo;
    return (int16_t)out;
}

static uint16_t isqrt32(uint32_t v) {
    uint32_t bit = 1UL << 30, r = 0;
    while (bit > v) bit >>= 2;
    while (bit) {
        if (v >= r + bit) { v -= r + bit; r = (r >> 1) + bit; }
        else r >>= 1;
        bit >>= 2;
    }
    return (uint16_t)r;
}

/* ---- moving average and statistics ---- */
#define NSAMP 48
static int16_t samples[NSAMP];
static struct { int16_t min, max, mean; uint32_t var; } stats;

static void make_samples(void) {
    uint8_t i;
    for (i = 0; i < NSAMP; i++) samples[i] = (int16_t)(rnd8() * 4) - 512 + i * 3;
}
static void do_stats(const int16_t *s, uint8_t n) {
    uint8_t i;
    int32_t sum = 0;
    uint32_t sq = 0;
    stats.min = 32767;
    stats.max = -32767;
    for (i = 0; i < n; i++) {
        if (s[i] < stats.min) stats.min = s[i];
        if (s[i] > stats.max) stats.max = s[i];
        sum += s[i];
    }
    stats.mean = (int16_t)(sum / n);
    for (i = 0; i < n; i++) {
        int16_t d = s[i] - stats.mean;
        sq += (int32_t)d * d;
    }
    stats.var = sq / n;
}

/* ---- sorting and searching ---- */
static void insertion_sort(int16_t *a, uint8_t n) {
    uint8_t i, j;
    for (i = 1; i < n; i++) {
        int16_t k = a[i];
        for (j = i; j > 0 && a[j - 1] > k; j--) a[j] = a[j - 1];
        a[j] = k;
    }
}
static int16_t bsearch16(const int16_t *a, uint8_t n, int16_t key) {
    int16_t lo = 0, hi = (int16_t)n - 1;
    while (lo <= hi) {
        int16_t mid = (lo + hi) >> 1;
        if (a[mid] == key) return mid;
        if (a[mid] < key) lo = mid + 1;
        else hi = mid - 1;
    }
    return -1;
}

/* ---- command parser ---- */
typedef enum { S_IDLE, S_NAME, S_ARG, S_DONE, S_ERR } pstate_t;
typedef struct {
    pstate_t state;
    char name[8];
    uint8_t len;
    int16_t arg;
    uint8_t neg;
} parser_t;
static parser_t parser;
static uint16_t regs[8];
static uint16_t errors;

static void cmd_set(int16_t a) { regs[a & 7] = (uint16_t)a; }
static void cmd_add(int16_t a) { regs[0] += (uint16_t)a; }
static void cmd_xor(int16_t a) { regs[1] ^= (uint16_t)a; }
static void cmd_rot(int16_t a) { uint8_t n = a & 15; regs[2] = (regs[2] << n) | (regs[2] >> ((16 - n) & 15)); regs[2]++; }
static void cmd_clr(int16_t a) { (void)a; memset(regs, 0, sizeof regs); }
static void cmd_dbl(int16_t a) { regs[a & 7] <<= 1; }

static const struct { char name[6]; void (*fn)(int16_t); } commands[] = {
    { "set", cmd_set }, { "add", cmd_add }, { "xor", cmd_xor }, { "rot", cmd_rot }, { "clr", cmd_clr }, { "dbl", cmd_dbl },
};

static void dispatch(void) {
    uint8_t i;
    for (i = 0; i < sizeof commands / sizeof commands[0]; i++) {
        if (strcmp(parser.name, commands[i].name) == 0) {
            commands[i].fn(parser.neg ? -parser.arg : parser.arg);
            return;
        }
    }
    errors++;
}
static void parse_char(char c) {
    switch (parser.state) {
    case S_IDLE:
        if (c >= 'a' && c <= 'z') { parser.name[0] = c; parser.len = 1; parser.arg = 0; parser.neg = 0; parser.state = S_NAME; }
        else if (c != ' ' && c != '\n') parser.state = S_ERR;
        break;
    case S_NAME:
        if (c >= 'a' && c <= 'z') {
            if (parser.len < sizeof parser.name - 1) parser.name[parser.len++] = c;
            else parser.state = S_ERR;
        } else if (c == ' ') { parser.name[parser.len] = 0; parser.state = S_ARG; }
        else if (c == '\n') { parser.name[parser.len] = 0; dispatch(); parser.state = S_IDLE; }
        else parser.state = S_ERR;
        break;
    case S_ARG:
        if (c >= '0' && c <= '9') parser.arg = parser.arg * 10 + (c - '0');
        else if (c == '-') parser.neg = 1;
        else if (c == '\n') { dispatch(); parser.state = S_IDLE; }
        else parser.state = S_ERR;
        break;
    default:
        if (c == '\n') { errors++; parser.state = S_IDLE; }
        break;
    }
}
static const char script[] =
    "set 3\nadd 1000\nxor 255\nrot 5\nadd -7\ndbl 3\nbogus 1\nset 14\nrot 11\n??\nxor 4095\nadd 32000\n";

/* ---- cooperative scheduler ---- */
typedef struct task {
    uint16_t period, due;
    uint16_t runs;
    uint8_t enabled : 1;
    uint8_t prio : 3;
    uint8_t flags : 4;
    void (*run)(struct task *);
} task_t;
static uint32_t acc;
static void t_blink(task_t *t) { t->flags ^= 1; acc += t->flags; }
static void t_count(task_t *t) { acc += t->runs; }
static void t_prio(task_t *t) { acc += (uint16_t)t->prio * 100; if (t->runs > 5) t->enabled = 0; }
static void t_slow(task_t *t) { acc ^= (uint32_t)t->due << 8; }
static task_t tasks[4] = {
    { 3, 0, 0, 1, 1, 0, t_blink }, { 5, 0, 0, 1, 2, 0, t_count },
    { 7, 0, 0, 1, 5, 0, t_prio }, { 50, 0, 0, 1, 7, 0, t_slow },
};
static void scheduler(uint16_t ticks) {
    uint16_t now;
    uint8_t i;
    for (now = 0; now < ticks; now++) {
        for (i = 0; i < 4; i++) {
            task_t *t = &tasks[i];
            if (t->enabled && now >= t->due) {
                t->due += t->period;
                t->runs++;
                t->run(t);
            }
        }
    }
}

/* ---- linked list on a static pool ---- */
typedef struct node { int16_t key; uint8_t val; struct node *next; } node_t;
static node_t pool[16];
static node_t *free_list, *used;

static void list_init(void) {
    uint8_t i;
    for (i = 0; i < 15; i++) pool[i].next = &pool[i + 1];
    pool[15].next = 0;
    free_list = pool;
    used = 0;
}
static void list_insert(int16_t key, uint8_t val) {
    node_t *n = free_list, **pp;
    if (!n) return;
    free_list = n->next;
    n->key = key;
    n->val = val;
    for (pp = &used; *pp && (*pp)->key < key; pp = &(*pp)->next) { }
    n->next = *pp;
    *pp = n;
}
static void list_remove_odd(void) {
    node_t **pp = &used;
    while (*pp) {
        node_t *n = *pp;
        if (n->key & 1) { *pp = n->next; n->next = free_list; free_list = n; }
        else pp = &n->next;
    }
}
static uint32_t list_sum(void) {
    const node_t *n;
    uint32_t s = 0;
    uint8_t pos = 1;
    for (n = used; n; n = n->next, pos++) s += (int32_t)n->key * pos + n->val;
    return s;
}

/* ---- framebuffer graphics ---- */
static uint8_t fb[8][16];
static const uint8_t font[5][5] = {
    { 0x7E, 0x11, 0x11, 0x11, 0x7E }, { 0x7F, 0x49, 0x49, 0x49, 0x36 }, { 0x3E, 0x41, 0x41, 0x41, 0x22 },
    { 0x7F, 0x41, 0x41, 0x22, 0x1C }, { 0x7F, 0x49, 0x49, 0x49, 0x41 } };

static void fb_pixel(uint8_t x, uint8_t y, uint8_t on) {
    if (x >= 128 || y >= 64) return;
    if (on) fb[y >> 3][x >> 3] |= (uint8_t)(1 << (x & 7));
    else fb[y >> 3][x >> 3] &= (uint8_t)~(1 << (x & 7));
}
static void fb_line(int16_t x0, int16_t y0, int16_t x1, int16_t y1) {
    int16_t dx = x1 > x0 ? x1 - x0 : x0 - x1, sx = x0 < x1 ? 1 : -1;
    int16_t dy = y1 > y0 ? y0 - y1 : y1 - y0, sy = y0 < y1 ? 1 : -1;
    int16_t e = dx + dy, e2;
    for (;;) {
        fb_pixel((uint8_t)x0, (uint8_t)y0, 1);
        if (x0 == x1 && y0 == y1) break;
        e2 = 2 * e;
        if (e2 >= dy) { e += dy; x0 += sx; }
        if (e2 <= dx) { e += dx; y0 += sy; }
    }
}
static void fb_glyph(uint8_t g, uint8_t col, uint8_t row) {
    uint8_t i, j;
    for (i = 0; i < 5; i++) {
        uint8_t bits = font[g][i];
        for (j = 0; j < 7; j++)
            fb_pixel(col + i, row + j, (bits >> j) & 1);
    }
}

/* ---- matrices ---- */
static int16_t ma[6][6], mb[6][6];
static int32_t mc[6][6];
static void matrix(void) {
    uint8_t i, j, k;
    for (i = 0; i < 6; i++)
        for (j = 0; j < 6; j++) { ma[i][j] = (int16_t)(i * 7 - j * 3); mb[i][j] = (int16_t)(i + j * 11); }
    for (i = 0; i < 6; i++)
        for (j = 0; j < 6; j++) {
            int32_t s = 0;
            for (k = 0; k < 6; k++) s += (int32_t)ma[i][k] * mb[k][j];
            mc[i][j] = s;
        }
}

/* ---- life, bit twiddling ---- */
static uint16_t life[16], next_gen[16];
static void life_step(void) {
    uint8_t r, c;
    for (r = 0; r < 16; r++) {
        uint16_t out = 0;
        for (c = 0; c < 16; c++) {
            uint8_t n = 0, live;
            int8_t dr, dc;
            for (dr = -1; dr <= 1; dr++)
                for (dc = -1; dc <= 1; dc++)
                    if ((dr || dc) && (life[(r + dr) & 15] >> ((c + dc) & 15) & 1)) n++;
            live = (life[r] >> c) & 1;
            if (n == 3 || (live && n == 2)) out |= (uint16_t)1 << c;
        }
        next_gen[r] = out;
    }
    memcpy(life, next_gen, sizeof life);
}
static uint8_t popcount16(uint16_t v) { uint8_t n = 0; while (v) { v &= v - 1; n++; } return n; }
static uint32_t reverse32(uint32_t v) {
    uint32_t r = 0;
    uint8_t i;
    for (i = 0; i < 32; i++) { r = (r << 1) | (v & 1); v >>= 1; }
    return r;
}

/* ---- text formatting ---- */
static char *put_udec(char *p, uint32_t v) {
    char tmp[11];
    uint8_t n = 0;
    do { tmp[n++] = (char)('0' + v % 10); v /= 10; } while (v);
    while (n) *p++ = tmp[--n];
    return p;
}
static char *put_hex(char *p, uint16_t v) {
    int8_t s;
    for (s = 12; s >= 0; s -= 4) *p++ = "0123456789ABCDEF"[(v >> s) & 15];
    return p;
}
static char line[80];

/* ---- clock ---- */
typedef struct { uint8_t sec, min, hour, day, month; uint16_t year; } rtc_t;
static rtc_t now_t = { 50, 58, 22, 27, 2, 2028 };
static const uint8_t mdays[12] = { 31, 28, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31 };
static void rtc_tick(rtc_t *t) {
    uint8_t len;
    if (++t->sec < 60) return;
    t->sec = 0;
    if (++t->min < 60) return;
    t->min = 0;
    if (++t->hour < 24) return;
    t->hour = 0;
    len = mdays[t->month - 1];
    if (t->month == 2 && (t->year % 4 == 0 && (t->year % 100 != 0 || t->year % 400 == 0))) len++;
    if (++t->day <= len) return;
    t->day = 1;
    if (++t->month <= 12) return;
    t->month = 1;
    t->year++;
}

int main(void) {
    static uint8_t buf[128];
    uint16_t i;
    uint32_t sum;
    char *p;
    int c;

    lfsr ^= seed;
    for (i = 0; i < sizeof buf; i++) buf[i] = rnd8();

    ring_init(&rx);
    ring_init(&tx);
    for (i = 0; i < 100; i++) {
        ring_put(&rx, buf[i]);
        if (i % 3 == 0 && (c = ring_get(&rx)) >= 0) ring_put(&tx, (uint8_t)(c ^ 0x5A));
    }
    sum = rx.dropped * 1000UL + tx.dropped;
    while ((c = ring_get(&tx)) >= 0) sum = sum * 31 + c;
    res[0] = sum;

    res[1] = crc8(buf, 100) | ((uint32_t)crc16(buf, sizeof buf) << 8);
    res[2] = crc32(buf, sizeof buf);
    res[3] = fletcher16(buf, sizeof buf);

    sum = 0;
    {
        int16_t pos = 0, duty = 0;
        for (i = 0; i < 40; i++) {
            pos += qmul(pid_step(&pid_a, 500, pos), 0x0030);
            duty = pid_step(&pid_b, 180, duty / 2 + (int16_t)(i & 7));
            sum += (uint16_t)pos + (uint32_t)duty * 3;
        }
    }
    res[4] = sum;

    make_samples();
    do_stats(samples, NSAMP);
    res[5] = stats.var + isqrt32(stats.var) + (uint16_t)stats.mean + (uint16_t)(stats.max - stats.min);
    insertion_sort(samples, NSAMP);
    sum = 0;
    for (i = 0; i < NSAMP; i += 5) sum = sum * 3 + (uint16_t)bsearch16(samples, NSAMP, samples[i]) + (uint16_t)samples[i];
    res[6] = sum;

    for (i = 0; i < sizeof script - 1; i++) parse_char(script[i]);
    res[7] = crc16((const uint8_t *)regs, sizeof regs) | ((uint32_t)errors << 16);

    scheduler(200);
    res[8] = acc + tasks[2].runs * 100000UL + tasks[0].runs;

    list_init();
    for (i = 0; i < 20; i++) list_insert((int16_t)(rnd8() % 97) - 40, (uint8_t)i);
    list_remove_odd();
    list_insert(11, 3);
    res[9] = list_sum();

    fb_line(0, 0, 127, 63);
    fb_line(127, 5, 3, 60);
    for (i = 0; i < 5; i++) fb_glyph((uint8_t)i, (uint8_t)(10 + i * 7), 20);
    res[10] = crc32(&fb[0][0], 1024 / 8);

    matrix();
    sum = 0;
    for (i = 0; i < 6; i++) sum += mc[i][i] * (int32_t)(i + 1) - mc[i][5 - i];
    res[11] = sum;

    life[0] = 0x0002; life[1] = 0x0004; life[2] = 0x0007; life[8] = 0x0070;
    for (i = 0; i < 4; i++) life_step();
    sum = 0;
    for (i = 0; i < 16; i++) sum = sum * 5 + life[i] + popcount16(life[i]);
    res[12] = sum;
    res[13] = reverse32(res[2]) + popcount16((uint16_t)res[2]);

    for (i = 0; i < 400; i++) rtc_tick(&now_t);
    p = put_udec(line, now_t.year);
    *p++ = '-'; p = put_udec(p, now_t.month);
    *p++ = '-'; p = put_udec(p, now_t.day);
    *p++ = ' '; p = put_hex(p, (uint16_t)(now_t.hour * 256 + now_t.min));
    *p++ = ' '; p = put_udec(p, res[2]);
    *p = 0;
    res[14] = crc32((const uint8_t *)line, (uint16_t)strlen(line));
    res[15] = 0x600DF00DUL + memcmp(line, "2028", 4);
    return 0;
}
