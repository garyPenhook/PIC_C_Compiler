// results: res:6/2
// expect: res[0]=21843 res[1]=58216 res[2]=30125
// Signed compares with a constant on either side, every operator, at 8, 16 and 32 bits: against 0 a sign-bit test,
// one byte after flipping the sign bit, wider values by the sign and then an unsigned subtract from the constant's
// first non-zero byte; a byte promoted to int against a constant in its own range is compared as a byte. Plain,
// computed (never overflowing) and volatile operands; constants at the ends of the range. The expected values are
// those of the same code compiled on a host with 32-bit int.
#include <stdint.h>

volatile uint16_t res[3];

#define CMP4(x, K) (uint16_t)(((x) < (K)) | (((x) <= (K)) << 1) | (((x) > (K)) << 2) | (((x) >= (K)) << 3))
#define CMPR(x, K) (uint16_t)(((K) < (x)) | (((K) <= (x)) << 1) | (((K) > (x)) << 2) | (((K) >= (x)) << 3))

static const int8_t s8[] = { -128, -127, -2, -1, 0, 1, 2, 5, 126, 127 };
static const int16_t s16[] = { -32768, -32767, -300, -256, -255, -129, -128, -1, 0, 1, 127, 128, 255, 256, 257, 300, 32766, 32767 };
static const int32_t s32[] = { INT32_MIN, -70000, -65536, -256, -1, 0, 1, 255, 256, 65535, 65536, 70000, INT32_MAX };

static uint16_t mix(uint16_t h, uint16_t v) { return (uint16_t)((h << 3) ^ (h >> 13) ^ v); }

static void run_all(void)
{
    uint16_t h;
    uint8_t i;
    h = 0;
    for (i = 0; i < sizeof s8; i++) {
        int8_t x = s8[i];
        volatile int8_t vx = x;
        h = mix(h, CMP4(x, 0) | CMP4(x, -1) << 4 | CMP4(x, 5) << 8 | CMP4(x, -100) << 12);
        h = mix(h, CMP4(x, 127) | CMP4(x, -128) << 4 | CMP4(x, 126) << 8 | CMP4(x, -127) << 12);
        h = mix(h, CMPR(x, 0) | CMPR(x, -3) << 4 | CMPR(x, 1) << 8);
        h = mix(h, CMP4((int8_t)(x / 2 + 1), 0) | CMP4((int8_t)(x ^ 3), 4) << 4 | CMP4((int8_t)(x / 2 - 1), -2) << 8);
        h = mix(h, CMP4(x, 300) | CMP4(x, -300) << 4 | CMP4(x, 200) << 8 | CMP4(vx, 3) << 12);
    }
    res[0] = h;
    h = 0;
    for (i = 0; i < sizeof s16 / 2; i++) {
        int16_t x = s16[i];
        volatile int16_t vx = x;
        h = mix(h, CMP4(x, 0) | CMP4(x, -1) << 4 | CMP4(x, 255) << 8 | CMP4(x, 256) << 12);
        h = mix(h, CMP4(x, 32767) | CMP4(x, -32768) << 4 | CMP4(x, -256) << 8 | CMP4(x, -255) << 12);
        h = mix(h, CMP4(x, 300) | CMP4(x, -300) << 4 | CMP4(x, 1) << 8 | CMP4(x, 0x7F00) << 12);
        h = mix(h, CMPR(x, 0) | CMPR(x, 256) << 4 | CMPR(x, -129) << 8);
        h = mix(h, CMP4((int16_t)(x / 2 + 1), 0) | CMP4((int16_t)(x / 2 - 3), 255) << 4 | CMP4((int16_t)(x ^ 0x100), -2) << 8);
        h = mix(h, CMP4(vx, 0) | CMP4(vx, 256) << 4 | CMP4(vx, -129) << 8);
    }
    res[1] = h;
    h = 0;
    for (i = 0; i < sizeof s32 / 4; i++) {
        int32_t x = s32[i];
        h = mix(h, CMP4(x, 0) | CMP4(x, -1) << 4 | CMP4(x, 65536) << 8 | CMP4(x, -65536) << 12);
        h = mix(h, CMP4(x, INT32_MAX) | CMP4(x, INT32_MIN) << 4 | CMP4(x, 256) << 8 | CMP4(x, 70000) << 12);
        h = mix(h, CMPR(x, 0) | CMPR(x, -70000) << 4 | CMPR(x, 1) << 8);
        h = mix(h, CMP4((int32_t)(x >> 1), 0) | CMP4((int32_t)(x >> 1), 300) << 4);
    }
    res[2] = h;
}

int main(void)
{
    run_all();
    return 0;
}
