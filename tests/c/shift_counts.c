// results: res:64/4
// expect: res[0]=1300144362 res[1]=480808289 res[2]=4267359811 res[3]=463086558 res[4]=1054463190 res[5]=1845087117 res[6]=1361950670 res[7]=911001079 res[8]=911001079 res[9]=2928150493 res[10]=3783397312 res[11]=3058461764 res[12]=122351040 res[13]=352508109 res[14]=130096485 res[15]=470542874 
// cycles: 30000000
#include <stdint.h>
// Shifts by every constant count and by run-time counts, of every width and sign.
volatile uint32_t res[16];
volatile uint32_t seeds[6] = { 0x00000000, 0xFFFFFFFF, 0x80018001, 0x5AA53CC3, 0x12345678, 0xFEDCBA98 };

#ifdef HOST
typedef uint32_t u24;
#define U24(x) ((uint32_t)(x) & 0xFFFFFFu)
#else
typedef __uint24 u24;
#define U24(x) ((u24)(x))
#endif

#define MIX(v) (h = h * 31 + (uint32_t)(v))

static void g0(uint8_t b, uint16_t w, int16_t s, uint32_t l)
{
    uint32_t h = res[0];
    uint16_t y; int16_t t; uint8_t c; int8_t d; uint32_t m;
    (void)b; (void)w; (void)s; (void)l; (void)y; (void)t; (void)c; (void)d; (void)m;
    MIX((uint16_t)((uint16_t)b << 1));
    MIX((uint16_t)((uint16_t)b << 2));
    MIX((uint16_t)((uint16_t)b << 3));
    MIX((uint16_t)((uint16_t)b << 4));
    MIX((uint16_t)((uint16_t)b << 5));
    MIX((uint16_t)((uint16_t)b << 6));
    MIX((uint16_t)((uint16_t)b << 7));
    MIX((uint16_t)((uint16_t)b << 8));
    MIX((uint16_t)((uint16_t)b << 9));
    MIX((uint16_t)((uint16_t)b << 10));
    MIX((uint16_t)((uint16_t)b << 11));
    MIX((uint16_t)((uint16_t)b << 12));
    MIX((uint16_t)((uint16_t)b << 13));
    MIX((uint16_t)((uint16_t)b << 14));
    MIX((uint16_t)((uint16_t)b << 15));
    res[0] = h;
}

static void g1(uint8_t b, uint16_t w, int16_t s, uint32_t l)
{
    uint32_t h = res[1];
    uint16_t y; int16_t t; uint8_t c; int8_t d; uint32_t m;
    (void)b; (void)w; (void)s; (void)l; (void)y; (void)t; (void)c; (void)d; (void)m;
    MIX((uint16_t)((uint16_t)b >> 1));
    MIX((uint16_t)((uint16_t)b >> 2));
    MIX((uint16_t)((uint16_t)b >> 3));
    MIX((uint16_t)((uint16_t)b >> 4));
    MIX((uint16_t)((uint16_t)b >> 5));
    MIX((uint16_t)((uint16_t)b >> 6));
    MIX((uint16_t)((uint16_t)b >> 7));
    MIX((uint16_t)((uint16_t)b >> 8));
    MIX((uint16_t)((uint16_t)b >> 9));
    MIX((uint16_t)((uint16_t)b >> 10));
    MIX((uint16_t)((uint16_t)b >> 11));
    MIX((uint16_t)((uint16_t)b >> 12));
    MIX((uint16_t)((uint16_t)b >> 13));
    MIX((uint16_t)((uint16_t)b >> 14));
    MIX((uint16_t)((uint16_t)b >> 15));
    res[1] = h;
}

static void g2(uint8_t b, uint16_t w, int16_t s, uint32_t l)
{
    uint32_t h = res[2];
    uint16_t y; int16_t t; uint8_t c; int8_t d; uint32_t m;
    (void)b; (void)w; (void)s; (void)l; (void)y; (void)t; (void)c; (void)d; (void)m;
    MIX((uint16_t)((int16_t)b >> 1));
    MIX((uint16_t)((int16_t)b >> 2));
    MIX((uint16_t)((int16_t)b >> 3));
    MIX((uint16_t)((int16_t)b >> 4));
    MIX((uint16_t)((int16_t)b >> 5));
    MIX((uint16_t)((int16_t)b >> 6));
    MIX((uint16_t)((int16_t)b >> 7));
    MIX((uint16_t)((int16_t)b >> 8));
    MIX((uint16_t)((int16_t)b >> 9));
    MIX((uint16_t)((int16_t)b >> 10));
    MIX((uint16_t)((int16_t)b >> 11));
    MIX((uint16_t)((int16_t)b >> 12));
    MIX((uint16_t)((int16_t)b >> 13));
    MIX((uint16_t)((int16_t)b >> 14));
    MIX((uint16_t)((int16_t)b >> 15));
    MIX((uint16_t)((int16_t)(b & 0x3F) << 1));
    MIX((uint16_t)((int16_t)(b & 0x3F) << 2));
    MIX((uint16_t)((int16_t)(b & 0x3F) << 3));
    MIX((uint16_t)((int16_t)(b & 0x3F) << 4));
    MIX((uint16_t)((int16_t)(b & 0x3F) << 5));
    MIX((uint16_t)((int16_t)(b & 0x3F) << 6));
    MIX((uint16_t)((int16_t)(b & 0x3F) << 7));
    MIX((uint16_t)((int16_t)(b & 0x3F) << 8));
    MIX((uint16_t)((int16_t)(b & 0x3F) << 9));
    res[2] = h;
}

static void g3(uint8_t b, uint16_t w, int16_t s, uint32_t l)
{
    uint32_t h = res[3];
    uint16_t y; int16_t t; uint8_t c; int8_t d; uint32_t m;
    (void)b; (void)w; (void)s; (void)l; (void)y; (void)t; (void)c; (void)d; (void)m;
    MIX((uint16_t)((uint16_t)(w & 0x0F) << 1));
    MIX((uint16_t)((uint16_t)(w & 0x0F) << 2));
    MIX((uint16_t)((uint16_t)(w & 0x0F) << 3));
    MIX((uint16_t)((uint16_t)(w & 0x0F) << 4));
    MIX((uint16_t)((uint16_t)(w & 0x0F) << 5));
    MIX((uint16_t)((uint16_t)(w & 0x0F) << 6));
    MIX((uint16_t)((uint16_t)(w & 0x0F) << 7));
    MIX((uint16_t)((uint16_t)((uint16_t)b >> 3) << 1));
    MIX((uint16_t)((uint16_t)((uint16_t)b >> 3) << 2));
    MIX((uint16_t)((uint16_t)((uint16_t)b >> 3) << 3));
    MIX((uint16_t)((uint16_t)((uint16_t)b >> 3) << 4));
    MIX((uint16_t)((uint16_t)((uint16_t)b >> 3) << 5));
    MIX((uint16_t)((uint16_t)((uint16_t)b >> 3) << 6));
    MIX((uint16_t)((uint16_t)((uint16_t)b >> 3) << 7));
    MIX((uint16_t)((uint16_t)b * 2u));
    MIX((uint16_t)((uint16_t)b * 4u));
    MIX((uint16_t)((uint16_t)b * 8u));
    MIX((uint16_t)((uint16_t)b * 16u));
    MIX((uint16_t)((uint16_t)b * 32u));
    MIX((uint16_t)((uint16_t)b * 64u));
    MIX((uint16_t)((uint16_t)b * 128u));
    res[3] = h;
}

static void g4(uint8_t b, uint16_t w, int16_t s, uint32_t l)
{
    uint32_t h = res[4];
    uint16_t y; int16_t t; uint8_t c; int8_t d; uint32_t m;
    (void)b; (void)w; (void)s; (void)l; (void)y; (void)t; (void)c; (void)d; (void)m;
    MIX((uint16_t)(w << 1));
    MIX((uint16_t)(w << 2));
    MIX((uint16_t)(w << 3));
    MIX((uint16_t)(w << 4));
    MIX((uint16_t)(w << 5));
    MIX((uint16_t)(w << 6));
    MIX((uint16_t)(w << 7));
    MIX((uint16_t)(w << 8));
    MIX((uint16_t)(w << 9));
    MIX((uint16_t)(w << 10));
    MIX((uint16_t)(w << 11));
    MIX((uint16_t)(w << 12));
    MIX((uint16_t)(w << 13));
    MIX((uint16_t)(w << 14));
    MIX((uint16_t)(w << 15));
    res[4] = h;
}

static void g5(uint8_t b, uint16_t w, int16_t s, uint32_t l)
{
    uint32_t h = res[5];
    uint16_t y; int16_t t; uint8_t c; int8_t d; uint32_t m;
    (void)b; (void)w; (void)s; (void)l; (void)y; (void)t; (void)c; (void)d; (void)m;
    MIX((uint16_t)(w >> 1));
    MIX((uint16_t)(w >> 2));
    MIX((uint16_t)(w >> 3));
    MIX((uint16_t)(w >> 4));
    MIX((uint16_t)(w >> 5));
    MIX((uint16_t)(w >> 6));
    MIX((uint16_t)(w >> 7));
    MIX((uint16_t)(w >> 8));
    MIX((uint16_t)(w >> 9));
    MIX((uint16_t)(w >> 10));
    MIX((uint16_t)(w >> 11));
    MIX((uint16_t)(w >> 12));
    MIX((uint16_t)(w >> 13));
    MIX((uint16_t)(w >> 14));
    MIX((uint16_t)(w >> 15));
    res[5] = h;
}

static void g6(uint8_t b, uint16_t w, int16_t s, uint32_t l)
{
    uint32_t h = res[6];
    uint16_t y; int16_t t; uint8_t c; int8_t d; uint32_t m;
    (void)b; (void)w; (void)s; (void)l; (void)y; (void)t; (void)c; (void)d; (void)m;
    MIX((uint16_t)(s >> 1));
    MIX((uint16_t)(s >> 2));
    MIX((uint16_t)(s >> 3));
    MIX((uint16_t)(s >> 4));
    MIX((uint16_t)(s >> 5));
    MIX((uint16_t)(s >> 6));
    MIX((uint16_t)(s >> 7));
    MIX((uint16_t)(s >> 8));
    MIX((uint16_t)(s >> 9));
    MIX((uint16_t)(s >> 10));
    MIX((uint16_t)(s >> 11));
    MIX((uint16_t)(s >> 12));
    MIX((uint16_t)(s >> 13));
    MIX((uint16_t)(s >> 14));
    MIX((uint16_t)(s >> 15));
    res[6] = h;
}

static void g7(uint8_t b, uint16_t w, int16_t s, uint32_t l)
{
    uint32_t h = res[7];
    uint16_t y; int16_t t; uint8_t c; int8_t d; uint32_t m;
    (void)b; (void)w; (void)s; (void)l; (void)y; (void)t; (void)c; (void)d; (void)m;
    y = (uint16_t)(w << 1); MIX(y); y = (uint16_t)(w >> 1); MIX(y); t = (int16_t)(s >> 1); MIX((uint16_t)t);
    y = (uint16_t)(w << 2); MIX(y); y = (uint16_t)(w >> 2); MIX(y); t = (int16_t)(s >> 2); MIX((uint16_t)t);
    y = (uint16_t)(w << 3); MIX(y); y = (uint16_t)(w >> 3); MIX(y); t = (int16_t)(s >> 3); MIX((uint16_t)t);
    y = (uint16_t)(w << 4); MIX(y); y = (uint16_t)(w >> 4); MIX(y); t = (int16_t)(s >> 4); MIX((uint16_t)t);
    y = (uint16_t)(w << 5); MIX(y); y = (uint16_t)(w >> 5); MIX(y); t = (int16_t)(s >> 5); MIX((uint16_t)t);
    y = (uint16_t)(w << 6); MIX(y); y = (uint16_t)(w >> 6); MIX(y); t = (int16_t)(s >> 6); MIX((uint16_t)t);
    y = (uint16_t)(w << 7); MIX(y); y = (uint16_t)(w >> 7); MIX(y); t = (int16_t)(s >> 7); MIX((uint16_t)t);
    y = (uint16_t)(w << 8); MIX(y); y = (uint16_t)(w >> 8); MIX(y); t = (int16_t)(s >> 8); MIX((uint16_t)t);
    y = (uint16_t)(w << 9); MIX(y); y = (uint16_t)(w >> 9); MIX(y); t = (int16_t)(s >> 9); MIX((uint16_t)t);
    y = (uint16_t)(w << 10); MIX(y); y = (uint16_t)(w >> 10); MIX(y); t = (int16_t)(s >> 10); MIX((uint16_t)t);
    y = (uint16_t)(w << 11); MIX(y); y = (uint16_t)(w >> 11); MIX(y); t = (int16_t)(s >> 11); MIX((uint16_t)t);
    y = (uint16_t)(w << 12); MIX(y); y = (uint16_t)(w >> 12); MIX(y); t = (int16_t)(s >> 12); MIX((uint16_t)t);
    y = (uint16_t)(w << 13); MIX(y); y = (uint16_t)(w >> 13); MIX(y); t = (int16_t)(s >> 13); MIX((uint16_t)t);
    y = (uint16_t)(w << 14); MIX(y); y = (uint16_t)(w >> 14); MIX(y); t = (int16_t)(s >> 14); MIX((uint16_t)t);
    y = (uint16_t)(w << 15); MIX(y); y = (uint16_t)(w >> 15); MIX(y); t = (int16_t)(s >> 15); MIX((uint16_t)t);
    res[7] = h;
}

static void g8(uint8_t b, uint16_t w, int16_t s, uint32_t l)
{
    uint32_t h = res[8];
    uint16_t y; int16_t t; uint8_t c; int8_t d; uint32_t m;
    (void)b; (void)w; (void)s; (void)l; (void)y; (void)t; (void)c; (void)d; (void)m;
    y = w; y <<= 1; MIX(y); y = w; y >>= 1; MIX(y); t = s; t >>= 1; MIX((uint16_t)t);
    y = w; y <<= 2; MIX(y); y = w; y >>= 2; MIX(y); t = s; t >>= 2; MIX((uint16_t)t);
    y = w; y <<= 3; MIX(y); y = w; y >>= 3; MIX(y); t = s; t >>= 3; MIX((uint16_t)t);
    y = w; y <<= 4; MIX(y); y = w; y >>= 4; MIX(y); t = s; t >>= 4; MIX((uint16_t)t);
    y = w; y <<= 5; MIX(y); y = w; y >>= 5; MIX(y); t = s; t >>= 5; MIX((uint16_t)t);
    y = w; y <<= 6; MIX(y); y = w; y >>= 6; MIX(y); t = s; t >>= 6; MIX((uint16_t)t);
    y = w; y <<= 7; MIX(y); y = w; y >>= 7; MIX(y); t = s; t >>= 7; MIX((uint16_t)t);
    y = w; y <<= 8; MIX(y); y = w; y >>= 8; MIX(y); t = s; t >>= 8; MIX((uint16_t)t);
    y = w; y <<= 9; MIX(y); y = w; y >>= 9; MIX(y); t = s; t >>= 9; MIX((uint16_t)t);
    y = w; y <<= 10; MIX(y); y = w; y >>= 10; MIX(y); t = s; t >>= 10; MIX((uint16_t)t);
    y = w; y <<= 11; MIX(y); y = w; y >>= 11; MIX(y); t = s; t >>= 11; MIX((uint16_t)t);
    y = w; y <<= 12; MIX(y); y = w; y >>= 12; MIX(y); t = s; t >>= 12; MIX((uint16_t)t);
    y = w; y <<= 13; MIX(y); y = w; y >>= 13; MIX(y); t = s; t >>= 13; MIX((uint16_t)t);
    y = w; y <<= 14; MIX(y); y = w; y >>= 14; MIX(y); t = s; t >>= 14; MIX((uint16_t)t);
    y = w; y <<= 15; MIX(y); y = w; y >>= 15; MIX(y); t = s; t >>= 15; MIX((uint16_t)t);
    res[8] = h;
}

static void g9(uint8_t b, uint16_t w, int16_t s, uint32_t l)
{
    uint32_t h = res[9];
    uint16_t y; int16_t t; uint8_t c; int8_t d; uint32_t m;
    (void)b; (void)w; (void)s; (void)l; (void)y; (void)t; (void)c; (void)d; (void)m;
    c = b; c <<= 1; MIX(c); c = b; c >>= 1; MIX(c); c = (uint8_t)(b << 1); MIX(c); c = (uint8_t)(b >> 1); MIX(c); d = (int8_t)b; d >>= 1; MIX((uint8_t)d);
    c = b; c <<= 2; MIX(c); c = b; c >>= 2; MIX(c); c = (uint8_t)(b << 2); MIX(c); c = (uint8_t)(b >> 2); MIX(c); d = (int8_t)b; d >>= 2; MIX((uint8_t)d);
    c = b; c <<= 3; MIX(c); c = b; c >>= 3; MIX(c); c = (uint8_t)(b << 3); MIX(c); c = (uint8_t)(b >> 3); MIX(c); d = (int8_t)b; d >>= 3; MIX((uint8_t)d);
    c = b; c <<= 4; MIX(c); c = b; c >>= 4; MIX(c); c = (uint8_t)(b << 4); MIX(c); c = (uint8_t)(b >> 4); MIX(c); d = (int8_t)b; d >>= 4; MIX((uint8_t)d);
    c = b; c <<= 5; MIX(c); c = b; c >>= 5; MIX(c); c = (uint8_t)(b << 5); MIX(c); c = (uint8_t)(b >> 5); MIX(c); d = (int8_t)b; d >>= 5; MIX((uint8_t)d);
    c = b; c <<= 6; MIX(c); c = b; c >>= 6; MIX(c); c = (uint8_t)(b << 6); MIX(c); c = (uint8_t)(b >> 6); MIX(c); d = (int8_t)b; d >>= 6; MIX((uint8_t)d);
    c = b; c <<= 7; MIX(c); c = b; c >>= 7; MIX(c); c = (uint8_t)(b << 7); MIX(c); c = (uint8_t)(b >> 7); MIX(c); d = (int8_t)b; d >>= 7; MIX((uint8_t)d);
    res[9] = h;
}

static void g10(uint8_t b, uint16_t w, int16_t s, uint32_t l)
{
    uint32_t h = res[10];
    uint16_t y; int16_t t; uint8_t c; int8_t d; uint32_t m;
    (void)b; (void)w; (void)s; (void)l; (void)y; (void)t; (void)c; (void)d; (void)m;
    MIX(l << 1); MIX(l >> 1); MIX((uint32_t)((int32_t)l >> 1));
    MIX(l << 2); MIX(l >> 2); MIX((uint32_t)((int32_t)l >> 2));
    MIX(l << 3); MIX(l >> 3); MIX((uint32_t)((int32_t)l >> 3));
    MIX(l << 4); MIX(l >> 4); MIX((uint32_t)((int32_t)l >> 4));
    MIX(l << 5); MIX(l >> 5); MIX((uint32_t)((int32_t)l >> 5));
    MIX(l << 6); MIX(l >> 6); MIX((uint32_t)((int32_t)l >> 6));
    MIX(l << 7); MIX(l >> 7); MIX((uint32_t)((int32_t)l >> 7));
    MIX(l << 8); MIX(l >> 8); MIX((uint32_t)((int32_t)l >> 8));
    MIX(l << 9); MIX(l >> 9); MIX((uint32_t)((int32_t)l >> 9));
    MIX(l << 10); MIX(l >> 10); MIX((uint32_t)((int32_t)l >> 10));
    MIX(l << 11); MIX(l >> 11); MIX((uint32_t)((int32_t)l >> 11));
    MIX(l << 12); MIX(l >> 12); MIX((uint32_t)((int32_t)l >> 12));
    MIX(l << 13); MIX(l >> 13); MIX((uint32_t)((int32_t)l >> 13));
    MIX(l << 14); MIX(l >> 14); MIX((uint32_t)((int32_t)l >> 14));
    MIX(l << 15); MIX(l >> 15); MIX((uint32_t)((int32_t)l >> 15));
    MIX(l << 16); MIX(l >> 16); MIX((uint32_t)((int32_t)l >> 16));
    MIX(l << 17); MIX(l >> 17); MIX((uint32_t)((int32_t)l >> 17));
    MIX(l << 18); MIX(l >> 18); MIX((uint32_t)((int32_t)l >> 18));
    MIX(l << 19); MIX(l >> 19); MIX((uint32_t)((int32_t)l >> 19));
    MIX(l << 20); MIX(l >> 20); MIX((uint32_t)((int32_t)l >> 20));
    MIX(l << 21); MIX(l >> 21); MIX((uint32_t)((int32_t)l >> 21));
    MIX(l << 22); MIX(l >> 22); MIX((uint32_t)((int32_t)l >> 22));
    MIX(l << 23); MIX(l >> 23); MIX((uint32_t)((int32_t)l >> 23));
    MIX(l << 24); MIX(l >> 24); MIX((uint32_t)((int32_t)l >> 24));
    MIX(l << 25); MIX(l >> 25); MIX((uint32_t)((int32_t)l >> 25));
    MIX(l << 26); MIX(l >> 26); MIX((uint32_t)((int32_t)l >> 26));
    MIX(l << 27); MIX(l >> 27); MIX((uint32_t)((int32_t)l >> 27));
    MIX(l << 28); MIX(l >> 28); MIX((uint32_t)((int32_t)l >> 28));
    MIX(l << 29); MIX(l >> 29); MIX((uint32_t)((int32_t)l >> 29));
    MIX(l << 30); MIX(l >> 30); MIX((uint32_t)((int32_t)l >> 30));
    MIX(l << 31); MIX(l >> 31); MIX((uint32_t)((int32_t)l >> 31));
    res[10] = h;
}

static void g11(uint8_t b, uint16_t w, int16_t s, uint32_t l)
{
    uint32_t h = res[11];
    uint16_t y; int16_t t; uint8_t c; int8_t d; uint32_t m;
    (void)b; (void)w; (void)s; (void)l; (void)y; (void)t; (void)c; (void)d; (void)m;
    m = l; m <<= 1; MIX(m); m = l; m >>= 1; MIX(m);
    m = l; m <<= 3; MIX(m); m = l; m >>= 3; MIX(m);
    m = l; m <<= 4; MIX(m); m = l; m >>= 4; MIX(m);
    m = l; m <<= 5; MIX(m); m = l; m >>= 5; MIX(m);
    m = l; m <<= 7; MIX(m); m = l; m >>= 7; MIX(m);
    m = l; m <<= 9; MIX(m); m = l; m >>= 9; MIX(m);
    m = l; m <<= 12; MIX(m); m = l; m >>= 12; MIX(m);
    m = l; m <<= 13; MIX(m); m = l; m >>= 13; MIX(m);
    m = l; m <<= 15; MIX(m); m = l; m >>= 15; MIX(m);
    m = l; m <<= 17; MIX(m); m = l; m >>= 17; MIX(m);
    m = l; m <<= 20; MIX(m); m = l; m >>= 20; MIX(m);
    m = l; m <<= 23; MIX(m); m = l; m >>= 23; MIX(m);
    m = l; m <<= 25; MIX(m); m = l; m >>= 25; MIX(m);
    m = l; m <<= 28; MIX(m); m = l; m >>= 28; MIX(m);
    m = l; m <<= 31; MIX(m); m = l; m >>= 31; MIX(m);
    res[11] = h;
}

/* counts known only at run time */
static void variable(uint16_t w, int16_t s, uint32_t l)
{
    uint32_t h = res[12];
    uint8_t n;
    for (n = 0; n < 16; n++) {
        MIX((uint16_t)(w << n));
        MIX((uint16_t)(w >> n));
        MIX((uint16_t)(s >> n));
    }
    res[12] = h;
    h = res[13];
    for (n = 0; n < 32; n++) {
        MIX(l << n);
        MIX(l >> n);
        MIX((uint32_t)((int32_t)l >> n));
    }
    res[13] = h;
}

/* the widest and the three-byte type, counts known only at run time */
static void odd_widths(uint32_t l)
{
    uint32_t h = res[14];
    uint64_t q = ((uint64_t)l << 32) | (uint32_t)(l ^ 0x13579BDFu);
    uint8_t n;
    for (n = 0; n < 64; n++) {
        uint64_t a = q << n, b = q >> n, c = (uint64_t)((int64_t)q >> n);
        MIX(a); MIX(a >> 32); MIX(b); MIX(b >> 32); MIX(c); MIX(c >> 32);
    }
    res[14] = h;
    h = res[15];
    for (n = 0; n < 24; n++) {
        u24 v = U24(l);
        MIX(U24(v << n));
        MIX(U24(v >> n));
    }
    res[15] = h;
}

int main(void)
{
    uint8_t i;
    for (i = 0; i < 6; i++) {
        uint32_t l = seeds[i];
        uint8_t b = (uint8_t)(l >> 8);
        uint16_t w = (uint16_t)l;
        int16_t s = (int16_t)(l >> 16);
        g0(b, w, s, l);
        g1(b, w, s, l);
        g2(b, w, s, l);
        g3(b, w, s, l);
        g4(b, w, s, l);
        g5(b, w, s, l);
        g6(b, w, s, l);
        g7(b, w, s, l);
        g8(b, w, s, l);
        g9(b, w, s, l);
        g10(b, w, s, l);
        g11(b, w, s, l);
        variable(w, s, l);
        odd_widths(l);
    }
    return 0;
}
