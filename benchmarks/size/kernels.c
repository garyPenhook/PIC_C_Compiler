/* kernels.c - size benchmark: small loops over bytes, words and structs.
 *
 * Portable C (no device headers) so the same source builds with cpic, XC8
 * and SDCC. Results go to volatile sinks so nothing is optimised away. See
 * benchmarks/size/README.md.
 */
#include <stdint.h>

typedef struct { uint8_t id; uint16_t value; uint8_t flags; } item_t;

item_t items[8];
uint8_t buf[32];
volatile uint8_t sink8;
volatile uint16_t sink16;

/* CRC-16/ARC, bitwise: shifts, XOR, a byte pointer of unspecified space. */
uint16_t crc16(const uint8_t *p, uint8_t n)
{
    uint16_t crc = 0xFFFF;
    while (n--) {
        crc ^= *p++;
        for (uint8_t i = 0; i < 8; i++)
            crc = (crc & 1) ? (crc >> 1) ^ 0xA001 : crc >> 1;
    }
    return crc;
}

/* Struct array walk with a conditional 16-bit sum. */
uint16_t sum_items(void)
{
    uint16_t s = 0;
    for (uint8_t i = 0; i < 8; i++)
        if (items[i].flags & 1)
            s += items[i].value;
    return s;
}

/* Indexed store loop. */
void fill(uint8_t v)
{
    for (uint8_t i = 0; i < sizeof buf; i++)
        buf[i] = v + i;
}

/* Signed compares and narrowing. */
uint8_t clamp(int16_t x)
{
    return x < 0 ? 0 : x > 255 ? 255 : (uint8_t)x;
}

void main(void)
{
    fill(3);
    sink16 = crc16(buf, sizeof buf);
    sink16 = sum_items();
    sink8 = clamp(sink16);
    for (;;)
        ;
}
