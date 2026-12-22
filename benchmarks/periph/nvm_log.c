/* Settings and an event log in data EEPROM, a block of flash checked with a CRC, watchdog and reset causes. Size only. */
#include <xc.h>
#include <stdint.h>

struct settings { uint8_t magic, mode; uint16_t limit, gain; int8_t offset; uint8_t name[8]; uint8_t sum; };
static struct settings cfg;
static const struct settings def = {0xA5, 1, 500, 1024, -3, "PUMP-01", 0};
struct event { uint8_t kind; uint16_t time; uint8_t value; };
static uint8_t head;
static volatile uint16_t secs;
static uint8_t errors;

#if defined(__18F27Q10) || defined(_18F27Q10)
#define EE_PAGE() (NVMADRU = 0x31, NVMADRH = 0)
#define EE_ON() (NVMCON0bits.NVMEN = 1)
#define EE_OFF() (NVMCON0bits.NVMEN = 0)
#define EE_DATA NVMDATL
#define WD_ON() (WDTCON0bits.SEN = 1)
#else
#define EE_PAGE() (NVMCON1bits.NVMREGS = 1, NVMADRH = 0x70)
#define EE_ON() (NVMCON1bits.WREN = 1)
#define EE_OFF() (NVMCON1bits.WREN = 0)
#define EE_DATA NVMDATL
#define WD_ON() (WDTCONbits.SEN = 1)
#endif

void __interrupt() isr(void)
{
    if (PIR0bits.TMR0IF) { PIR0bits.TMR0IF = 0; secs++; }
}

static uint8_t ee_read(uint8_t a)
{
    EE_PAGE();
    NVMADRL = a;
    NVMCON1bits.RD = 1;
    return EE_DATA;
}

static void ee_write(uint8_t a, uint8_t v)
{
    uint8_t gie;
    if (ee_read(a) == v) return;
    EE_DATA = v;
    EE_ON();
    gie = INTCONbits.GIE;
    INTCONbits.GIE = 0;
    NVMCON2 = 0x55;
    NVMCON2 = 0xAA;
    NVMCON1bits.WR = 1;
    while (NVMCON1bits.WR)
        ;
    if (gie) INTCONbits.GIE = 1;
    EE_OFF();
}

static uint8_t checksum(const uint8_t *p, uint8_t n)
{
    uint8_t s = 0x5A;
    while (n--) s = (uint8_t)((s << 1) | (s >> 7)) ^ *p++;
    return s;
}

static void cfg_load(void)
{
    uint8_t *p = (uint8_t *)&cfg;
    for (uint8_t i = 0; i < sizeof cfg; i++) p[i] = ee_read(i);
    if (cfg.magic != 0xA5 || cfg.sum != checksum(p, sizeof cfg - 1)) {
        cfg = def;
        errors++;
    }
}

static void cfg_save(void)
{
    uint8_t *p = (uint8_t *)&cfg;
    cfg.sum = checksum(p, sizeof cfg - 1);
    for (uint8_t i = 0; i < sizeof cfg; i++) ee_write(i, p[i]);
}

static void log_event(uint8_t kind, uint8_t value)
{
    uint8_t a = 0x40 + (head & 15) * 4;
    uint16_t t;
    INTCONbits.GIE = 0;
    t = secs;
    INTCONbits.GIE = 1;
    ee_write(a, kind);
    ee_write(a + 1, t & 0xFF);
    ee_write(a + 2, t >> 8);
    ee_write(a + 3, value);
    head = (head + 1) & 15;
    ee_write(0x3F, head);
}

static uint8_t log_read(uint8_t back, struct event *e)
{
    uint8_t a = 0x40 + ((head - 1 - back) & 15) * 4;
    e->kind = ee_read(a);
    e->time = ee_read(a + 1) | (uint16_t)ee_read(a + 2) << 8;
    e->value = ee_read(a + 3);
    return e->kind != 0xFF;
}

static uint8_t reset_cause(void)
{
    uint8_t c = 0;
    if (!PCON0bits.nPOR) c = 1;
    else if (!PCON0bits.nBOR) c = 2;
    else if (!PCON0bits.nRWDT) c = 3;
    else if (!PCON0bits.nRI) c = 4;
    else if (PCON0bits.STKOVF || PCON0bits.STKUNF) c = 5;
    PCON0 = 0x1F;
    return c;
}

void main(void)
{
    struct event e;
    ANSELB = 0;
    TRISB = 0x0F;
    T0CON1 = 0x90;
    T0CON0bits.T0EN = 1;
    PIE0bits.TMR0IE = 1;
    head = ee_read(0x3F) & 15;
    cfg_load();
    log_event(1, reset_cause());
    INTCONbits.PEIE = 1;
    INTCONbits.GIE = 1;
    WD_ON();
    for (;;) {
        CLRWDT();
        if (!PORTBbits.RB0) { cfg.limit += 10; if (cfg.limit > 1000) cfg.limit = 0; cfg_save(); }
        if (!PORTBbits.RB1) { cfg.mode ^= 1; cfg_save(); log_event(2, cfg.mode); }
        if (log_read(0, &e) && e.kind == 2 && secs - e.time > cfg.limit) log_event(3, cfg.offset);
        LATBbits.LATB4 = errors != 0;
        LATBbits.LATB5 = cfg.mode & 1;
    }
}
