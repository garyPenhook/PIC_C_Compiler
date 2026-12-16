/* thermostat.c - size benchmark: a temperature controller with a data log.
 *
 * Filtering, table interpolation, a hysteresis state machine, a ring buffer of
 * structures, a command table of function pointers and a checksummed packet.
 * Portable C; see benchmarks/size/README.md. `cc -DHOST thermostat.c` prints
 * the results that a PIC build must leave in `result`.
 */
#include <stdint.h>

#define LOG_SIZE 16
#define WINDOW 8

typedef struct {
    uint16_t tick;
    int16_t temp; /* tenths of a degree */
    uint8_t mode;
} record_t;

enum { IDLE, HEATING, COOLING, FAULT };

/* Temperature, in tenths of a degree, at every 64th step of a 10-bit reading. */
static const int16_t curve[17] = {
    -400, -251, -144, -68, -5, 51, 102, 151, 199, 247, 297, 351, 411, 483, 576, 719, 1250
};

static record_t records[LOG_SIZE];
static uint8_t head, count;
static uint16_t window[WINDOW];
static uint8_t window_at;
static uint32_t window_sum;
static uint8_t mode;
static int16_t setpoint = 215;
static uint16_t lfsr = 0xACE1;

volatile uint16_t adc; /* stands for the converter's result register */
volatile uint8_t outputs;
volatile uint8_t tx;
volatile struct {
    int16_t min, max, mean;
    uint16_t changes;
    uint8_t checksum;
} result;

static uint16_t noise(void)
{
    uint8_t lsb = lfsr & 1;
    lfsr >>= 1;
    if (lsb)
        lfsr ^= 0xB400;
    return lfsr;
}

static uint16_t smooth(uint16_t sample)
{
    window_sum -= window[window_at];
    window[window_at] = sample;
    window_sum += sample;
    window_at = (window_at + 1) % WINDOW;
    return (uint16_t)(window_sum / WINDOW);
}

static int16_t to_tenths(uint16_t raw)
{
    uint8_t i = raw >> 6;
    uint8_t frac = raw & 63;
    int16_t lo = curve[i];
    return lo + (int16_t)((int32_t)(curve[i + 1] - lo) * frac / 64);
}

static uint8_t control(int16_t temp)
{
    switch (mode) {
    case IDLE:
        if (temp < setpoint - 10)
            return HEATING;
        if (temp > setpoint + 10)
            return COOLING;
        break;
    case HEATING:
        if (temp >= setpoint)
            return IDLE;
        break;
    case COOLING:
        if (temp <= setpoint)
            return IDLE;
        break;
    default:
        return FAULT;
    }
    return mode;
}

static void log_add(uint16_t tick, int16_t temp)
{
    record_t *r = &records[head];
    r->tick = tick;
    r->temp = temp;
    r->mode = mode;
    head = (head + 1) % LOG_SIZE;
    if (count < LOG_SIZE)
        count++;
}

static void log_stats(void)
{
    int16_t min = 32767, max = -32767 - 1;
    int32_t sum = 0;
    for (uint8_t i = 0; i < count; i++) {
        int16_t t = records[i].temp;
        if (t < min)
            min = t;
        if (t > max)
            max = t;
        sum += t;
    }
    result.min = min;
    result.max = max;
    result.mean = count ? (int16_t)(sum / count) : 0;
}

static void send(uint8_t b)
{
    tx = b;
    result.checksum = (uint8_t)((result.checksum << 1 | result.checksum >> 7) ^ b);
}

static void send_hex(uint16_t v)
{
    static const char hex[] = "0123456789ABCDEF";
    for (uint8_t shift = 16; shift; shift -= 4)
        send(hex[(v >> (shift - 4)) & 15]);
}

static void cmd_stats(void)
{
    log_stats();
    send('S');
    send_hex((uint16_t)result.min);
    send_hex((uint16_t)result.max);
    send_hex((uint16_t)result.mean);
}

static void cmd_dump(void)
{
    for (uint8_t i = 0; i < count; i++) {
        const record_t *r = &records[(uint8_t)(head + LOG_SIZE - count + i) % LOG_SIZE];
        send_hex(r->tick);
        send_hex((uint16_t)r->temp);
        send('0' + r->mode);
    }
}

static void cmd_warmer(void) { setpoint += 5; }
static void cmd_cooler(void) { setpoint -= 5; }

static const struct {
    char key;
    void (*run)(void);
} commands[] = {
    { 's', cmd_stats },
    { 'd', cmd_dump },
    { '+', cmd_warmer },
    { '-', cmd_cooler },
};

static void command(char c)
{
    for (uint8_t i = 0; i < sizeof commands / sizeof commands[0]; i++)
        if (commands[i].key == c)
            commands[i].run();
}

static void run(void)
{
    static const char script[] = "s++d-s";
    uint8_t next = 0;
    for (uint16_t tick = 0; tick < 600; tick++) {
        adc = 448 + (noise() & 255);
        int16_t temp = to_tenths(smooth(adc));
        uint8_t now = control(temp);
        if (now != mode) {
            mode = now;
            result.changes++;
        }
        outputs = (uint8_t)(1u << mode);
        if (tick % 25 == 0)
            log_add(tick, temp);
        if (tick % 100 == 99)
            command(script[next++]);
    }
}

#ifdef HOST
#include <stdio.h>
int main(void)
{
    run();
    printf("min %d max %d mean %d changes %u checksum %u\n", result.min, result.max, result.mean,
           result.changes, result.checksum);
    return 0;
}
#else
void main(void)
{
    run();
    for (;;)
        ;
}
#endif
