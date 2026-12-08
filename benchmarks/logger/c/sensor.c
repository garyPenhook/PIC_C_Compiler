// Three simulated 10-bit channels: a triangle wave of its own period plus noise, with an occasional spike.
#include "sensor.h"

static u16 lfsr;

void sensor_init(u16 seed) { lfsr = seed; }

static u16 noise(void)
{
    u8 low_bit = lfsr & 1;
    lfsr >>= 1;
    if (low_bit)
        lfsr ^= 0xB400;
    return lfsr;
}

u16 sensor_read(u8 ch, u16 tick)
{
    u16 phase = (u16)(tick << (u8)(ch + 3)) & 1023;
    u16 v;
    u16 n;
    if (phase < 512)
        v = phase;
    else
        v = 1023 - phase;
    n = noise();
    v = v + 200 + (n & 31);
    if ((n & 0x3F00) == 0)
        v = 1023;
    return v;
}
