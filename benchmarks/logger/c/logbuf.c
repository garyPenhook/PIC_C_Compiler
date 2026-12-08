// The last 32 records in a ring, and the extremes and total of everything ever logged.
#include "logbuf.h"

#define SLOTS 32

static u16 ticks[SLOTS];
static u8 channels[SLOTS];
static u16 values[SLOTS];
static u8 head;
static u16 lowest[CHANNELS], highest[CHANNELS];
static u32 total;

void log_init(void)
{
    u8 i;
    head = 0;
    total = 0;
    for (i = 0; i < SLOTS; i++) {
        ticks[i] = 0;
        channels[i] = 0;
        values[i] = 0;
    }
    for (i = 0; i < CHANNELS; i++) {
        lowest[i] = 0xFFFF;
        highest[i] = 0;
    }
}

void log_put(u16 tick, u8 ch, u16 value)
{
    ticks[head] = tick;
    channels[head] = ch;
    values[head] = value;
    head = (head + 1) & (SLOTS - 1);
    if (value < lowest[ch])
        lowest[ch] = value;
    if (value > highest[ch])
        highest[ch] = value;
    total += value;
}

u16 log_min(u8 ch) { return lowest[ch]; }
u16 log_max(u8 ch) { return highest[ch]; }
u32 log_total(void) { return total; }

u16 log_digest(void)
{
    u16 d = 0;
    u8 i;
    for (i = 0; i < SLOTS; i++) {
        d = (u16)(d << 1) | (d >> 15);
        d ^= values[i] + ticks[i] + channels[i];
    }
    return d;
}
