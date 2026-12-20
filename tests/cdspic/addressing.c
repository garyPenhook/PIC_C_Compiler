// results: res:80/2
// expect: res[0]=628 res[1]=1280 res[2]=2189 res[3]=2841 res[4]=3494 res[5]=4536 res[6]=64744 res[7]=49623 res[8]=25223 res[9]=57078 res[10]=205 res[11]=43982 res[12]=3 res[13]=43981 res[14]=510 res[15]=21990 res[16]=18 res[17]=59189 res[18]=33326 res[19]=64148 res[20]=46085 res[21]=46959 res[22]=2390 res[23]=14530 res[24]=3768 res[25]=34591 res[26]=0 res[27]=49052 res[28]=4730 res[29]=19688 res[30]=32680 res[31]=888 res[32]=1455 res[33]=51040 res[34]=4 res[35]=5714 res[36]=59838 res[37]=65531 res[38]=125 res[39]=18852
// How the dsPIC33 reaches its operands: a small offset and an index in the instruction, the second operand of an operation
// worked out in its own register, and stores that keep the value in W0. With odd addresses, offsets on both sides of 512,
// data above the first 8 Kbytes, 32-bit values beside an index, and reads whose order shows.
#include <stdint.h>
volatile uint16_t res[40];
struct small { uint8_t a, b; uint16_t w; int8_t s; uint8_t t[5]; uint32_t l; };
struct big { uint8_t head[506]; uint16_t w1, w2, w3, w4; uint8_t b1, b2; uint32_t l1; uint8_t mid[500]; uint16_t w5, w6; uint8_t b3; };
struct small sm[5];
struct big bg;
uint8_t bytes[60];
uint16_t words[40];
int16_t ints[20];
uint32_t longs[12];
int8_t sbytes[16];
uint8_t fill[5200];
uint8_t far_b[40];
uint16_t far_w[20];
uint8_t far_one;
volatile uint8_t in = 5;
volatile uint16_t vin = 700;
uint8_t log_at;

static uint16_t sum8(const uint8_t *p, uint16_t n) { uint16_t s = 0; while (n--) s = (uint16_t)(s * 3u + *p++); return s; }
static uint16_t sum16(const uint16_t *p, uint8_t n) { uint16_t s = 0; while (n--) s = (uint16_t)(s * 5u + *p++); return s; }
static uint8_t step(uint8_t k) { log_at++; words[log_at & 7] += k; return (uint8_t)(log_at + k); }
void fields(struct small *p, uint8_t v, uint16_t w) { p->a = v + 1; p->b = p->a ^ v; p->w = w + p->b; p->s = -(int8_t)v; p->t[4] = w >> 3; p->l = (uint32_t)w * v + p->w; p->l += p->s; p->w -= p->t[4]; }
void around(struct big *p, uint16_t w) { p->head[505] = w; p->w1 = w + 1; p->w2 = w ^ p->w1; p->w3 = w - 3; p->w4 = p->w3 + p->w2; p->b1 = w >> 2; p->b2 = p->b1 + 9; p->l1 = (uint32_t)w << 7; p->w5 = p->w4 + 5; p->w6 = p->w5 & w; p->b3 = p->b2 ^ p->b1; }
void index8(uint8_t *p, uint8_t i, uint16_t j, int8_t k, uint8_t v) { p[i] = v + 3; p[j] = p[i] ^ v; p[j + 1] = v; p[i + 2] = p[j] + p[i]; bytes[i + k] = p[j] - v; bytes[j] = bytes[i] + v; bytes[(i & 7) + 30] = v * i; }
void index16(uint16_t *p, uint8_t i, uint16_t j, uint16_t v) { p[i] = v + 3; p[j] = p[i] ^ v; words[i + 4] = p[j] * i; words[j >> 1] += v; ints[i] = words[i + 4] - p[i]; words[(uint8_t)(i * 3) & 15] = v / 7; }
void index32(uint32_t *p, uint8_t i, uint16_t j, uint32_t v) { p[i] = v + 3; p[j] = p[i] ^ v; longs[i + 1] = p[j] - i; longs[j] += (uint32_t)v * 3u; p[0] = longs[i] + p[j]; }
uint16_t mixed(const uint8_t *p, uint8_t i, uint16_t w, uint32_t l) { uint16_t r = w; r += p[i]; r ^= (uint16_t)(p[i + 1] << 4); r -= (uint16_t)(p[2] >> 1); r += (uint16_t)(w - (i + 1)); r ^= (uint16_t)(l + p[i]); r += (uint16_t)((l - (uint32_t)sbytes[i & 15]) >> 3); if (w > (uint16_t)(p[i] + 600)) r++; if (p[i] < p[i + 1]) r += 2; return r; }
int32_t wide(int8_t a, int16_t b, uint8_t c, int32_t l) { return l + a - b + ((int32_t)c ^ l) + (int32_t)(int16_t)(b >> 3) * a; }
uint16_t odd(uint8_t *raw, uint16_t v) { raw[0] = v; raw[1] = v >> 8; raw[2] = raw[0] + raw[1]; return (uint16_t)(raw[0] | (uint16_t)(raw[1] << 8)) + raw[2]; }

int main(void)
{
    uint8_t i, n = in; uint16_t w = vin; int32_t l;
    for (i = 0; i < 60; i++) bytes[i] = (uint8_t)(i * 7 + n);
    for (i = 0; i < 40; i++) words[i] = (uint16_t)(i * 1001u + w);
    for (i = 0; i < 16; i++) sbytes[i] = (int8_t)(i * 17 - 100);
    for (i = 0; i < 5; i++) fields(&sm[i], (uint8_t)(i * 40 + n), (uint16_t)(w * (i + 1)));
    for (i = 0; i < 5; i++) { res[i] = (uint16_t)(sm[i].a + sm[i].b * 2 + sm[i].w); res[i + 5] = (uint16_t)(sm[i].l + (uint8_t)sm[i].s + sm[i].t[4]); }
    around(&bg, 0xABCD);
    res[10] = sum8(bg.head + 500, 6); res[11] = bg.w1; res[12] = bg.w2; res[13] = bg.w4; res[14] = bg.b1 + bg.b2 + bg.b3; res[15] = (uint16_t)(bg.l1 >> 8); res[16] = bg.w5 ^ bg.w6;
    index8(bytes + 1, n, 20, -2, 99); res[17] = sum8(bytes, 60);
    index16(words + 1, n, 12, w); res[18] = sum16(words, 40); res[19] = (uint16_t)ints[n];
    index32(longs, 2, n, 0x12345678u); for (i = 0; i < 12; i++) res[20] = (uint16_t)(res[20] * 3u + (longs[i] >> 4));
    res[21] = mixed(bytes, n, w, 0x00FEDCBAu); res[22] = mixed(bytes + 1, 11, 900, 0x80000001u);
    l = wide(-100, -3000, 200, 123456789); res[23] = (uint16_t)l; res[24] = (uint16_t)((uint32_t)l >> 16);
    l = wide(100, 3000, 7, -5); res[25] = (uint16_t)l; res[26] = (uint16_t)((uint32_t)l >> 16);
    res[27] = odd(bytes + 3, 0xBEEF); res[28] = odd(bytes + 4, 0x1234);
    for (i = 0; i < 40; i++) far_b[i] = (uint8_t)(i ^ w);
    for (i = 0; i < 20; i++) far_w[i] = (uint16_t)(far_b[i] * 3u + i);
    far_one = far_b[7] + 1; w = (uint16_t)(w + far_one); far_b[far_one & 31] = (uint8_t)(w - far_one);
    res[29] = sum8(far_b, 40); res[30] = sum16(far_w, 20); res[31] = w; res[32] = (uint16_t)(w - far_b[n] + (uint16_t)(far_one << 2));
    i = step(1); bytes[i] = step(2); i = step(0); words[8 + i] = (uint16_t)(step(3) + w); res[33] = sum16(words, 24); res[34] = log_at;
    res[35] = (uint16_t)(words[n] + step(4)); res[36] = (uint16_t)(step(5) - words[n]);
    res[37] = (uint16_t)(vin - (uint16_t)(in + vin)); fill[0] = n; fill[5199] = (uint8_t)w; res[38] = fill[0] + fill[5199];
    res[39] = (uint16_t)(longs[n] / (uint32_t)(n + 2)) + (uint16_t)(w % (uint16_t)(bytes[2] + 1));
    return 0;
}
