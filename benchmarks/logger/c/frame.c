// 7E, sequence, three values (high byte first), mask, CRC-8 (polynomial 07h); 7E and 7D inside are escaped.
#include "frame.h"

u8 frame_bytes[FRAME_MAX];
u8 frame_length;
static u8 sequence;
static u8 crc;

static void raw(u8 b) { frame_bytes[frame_length++] = b; }

static void put(u8 b)
{
    u8 i;
    crc ^= b;
    for (i = 0; i < 8; i++)
        {
            if (crc & 0x80)
                crc = (u8)(crc << 1) ^ 0x07;
            else
                crc = crc << 1;
        }
    if (b == 0x7E || b == 0x7D) {
        raw(0x7D);
        b ^= 0x20;
    }
    raw(b);
}

void frame_build(u16 *values, u8 mask)
{
    u8 i;
    u8 check;
    frame_length = 0;
    crc = 0;
    raw(0x7E);
    put(sequence++);
    for (i = 0; i < CHANNELS; i++) {
        put(values[i] >> 8);
        put((u8)values[i]);
    }
    put(mask);
    check = crc;
    put(check);
}
