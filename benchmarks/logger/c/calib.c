// A linearisation table with interpolation, then a gain (in 1/256) and an offset for each channel.
#include "calib.h"

static const u16 curve[17] = { 0, 110, 224, 342, 464, 590, 720, 854, 992, 1134, 1280, 1430, 1584, 1742, 1904, 2070, 2240 };
static const u16 gain[CHANNELS] = { 256, 301, 187 };
static const u16 offset[CHANNELS] = { 0, 40, 500 };

u16 calib_apply(u8 ch, u16 x)
{
    u8 i = x >> 6;
    u8 frac = x & 63;
    u16 lo = curve[i];
    u16 y = lo + (u16)(((curve[i + 1] - lo) * frac) >> 6);
    return (u16)(((u32)y * gain[ch]) >> 8) + offset[ch];
}
