// A median of three takes out the spikes; a moving average of eight smooths what is left.
#include "filter.h"

#define WINDOW 8

static u16 last1[CHANNELS], last2[CHANNELS];
static u16 ring[CHANNELS * WINDOW];
static u16 sum[CHANNELS];
static u8 pos[CHANNELS];

void filter_init(void)
{
    u8 i;
    for (i = 0; i < CHANNELS * WINDOW; i++)
        ring[i] = 0;
    for (i = 0; i < CHANNELS; i++) {
        last1[i] = 0;
        last2[i] = 0;
        sum[i] = 0;
        pos[i] = 0;
    }
}

static u16 median3(u16 a, u16 b, u16 c)
{
    u16 t;
    if (a > b) { t = a; a = b; b = t; }
    if (b > c) b = c;
    if (a > b)
        return a;
    return b;
}

u16 filter_step(u8 ch, u16 x)
{
    u16 m = median3(x, last1[ch], last2[ch]);
    u8 at = (u8)(ch * WINDOW) + pos[ch];
    last2[ch] = last1[ch];
    last1[ch] = x;
    sum[ch] = sum[ch] - ring[at] + m;
    ring[at] = m;
    pos[ch] = (pos[ch] + 1) & (WINDOW - 1);
    return sum[ch] >> 3;
}
