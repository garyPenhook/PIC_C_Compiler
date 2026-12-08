// One alarm a channel, with hysteresis and a debounce of three samples. The mask is shown on port C.
#include <xc.h>
#include "alarm.h"

static const u16 high_at[CHANNELS] = { 700, 900, 1000 };
static const u16 low_at[CHANNELS] = { 600, 780, 920 };

static u8 count[CHANNELS];
static u8 mask;
u16 alarm_changes;

void alarm_init(void)
{
    u8 i;
    for (i = 0; i < CHANNELS; i++)
        count[i] = 0;
    mask = 0;
    alarm_changes = 0;
    ANSELC = 0;
    TRISC = 0xF8;
    LATC = 0;
}

u8 alarm_update(u8 ch, u16 value)
{
    u8 bit = (u8)(1 << ch);
    u8 want = 0;
    if (mask & bit) {
        if (value < low_at[ch])
            want = 1;
    } else {
        if (value > high_at[ch])
            want = 1;
    }
    if (want) {
        if (++count[ch] == 3) {
            mask ^= bit;
            count[ch] = 0;
            alarm_changes++;
            LATC = mask;
        }
    } else {
        count[ch] = 0;
    }
    return mask;
}
