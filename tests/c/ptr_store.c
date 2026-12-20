// results: res:48/2
// expect: res[0]=9923 res[1]=3067 res[2]=4858 res[3]=18599 res[4]=30839 res[5]=29521 res[6]=6075 res[7]=2025 res[8]=974 res[9]=0 res[10]=60861 res[11]=12 res[12]=4 res[13]=1791 res[14]=327 res[15]=207 res[16]=52564 res[17]=3 res[18]=5 res[19]=18408 res[20]=18408 res[21]=0 res[22]=784 res[23]=10
// One byte stored through a pointer: the value waits in WREG while the pointer is loaded, or is worked out after it. The
// value may read through a pointer, call a routine, read the byte it replaces or the pointer itself, and the place may
// have an offset or an index that needs WREG.
#include <stdint.h>
volatile uint16_t res[24];
struct rec { uint8_t a; uint16_t w; uint8_t b; uint8_t t[6]; };
struct rec recs[4];
uint8_t buf[40], src[12] = { 9, 8, 7, 6, 5, 4, 3, 2, 1, 0, 77, 200 };
uint8_t far_buf[200];
volatile uint8_t in = 5;
uint8_t calls;

static uint16_t sum(const uint8_t *p, uint8_t n) { uint16_t s = 0; while (n--) s = s * 3 + *p++; return s; }
uint8_t next(uint8_t k) { calls++; return (uint8_t)(k * 3 + calls); }
void plain(uint8_t *p, uint8_t v, uint8_t n) { *p++ = v + 1; *p++ = v ^ n; *p++ = v >> 4; *p++ = v << 3; *p++ = -v; *p++ = ~v; *p = v - n; }
void narrow(uint8_t *p, uint16_t w, uint8_t s) { *p++ = w >> 4; *p++ = (w + 300) >> 8; *p++ = w << s; *p++ = (uint8_t)w >> s; *p = w & 0x3C; }
void through(uint8_t *p, const uint8_t *s, uint8_t n) { while (n--) *p++ = *s++; *p = *s + 1; }
void fields(struct rec *r, uint8_t v, uint8_t i) { r->a = v + 1; r->b = v ^ 0x0F; r->t[i] = v - 3; r->t[i + 1] = v | 0x40; r->b = r->b + v; }
void indexed(uint8_t *p, uint8_t i, uint16_t j, uint8_t v) { p[i] = v + 2; p[j] = v ^ 0xA5; far_buf[j + 100] = v + 7; far_buf[i] = v - 1; buf[i & 7] = v + i; }
void called(uint8_t *p, uint8_t v) { *p++ = next(v); *p++ = next(v) + 1; p[next(0) & 3] = 9; *p = v * 7 / 3; }
uint8_t text(char *p, uint16_t n) { uint8_t k = 0; do { *p++ = '0' + n % 10; n /= 10; k++; } while (n); *p = 0; return k; }
void copy(char *d, const char *s) { while ((*d++ = *s++)) ; }

int main(void)
{
    uint8_t i, v = in, *p;
    plain(buf, v, 3); res[0] = sum(buf, 7);
    plain(buf + 1, 250, v); res[1] = sum(buf, 8);
    narrow(buf, 0x1234, v - 2); res[2] = sum(buf, 5);
    narrow(buf + 3, 0xFEDC, v); res[3] = sum(buf, 8);
    through(buf, src, 11); res[4] = sum(buf, 12);
    through(buf + 1, buf, 6); res[5] = sum(buf, 8);
    for (i = 0; i < 4; i++) fields(&recs[i], i * 50 + v, i);
    res[6] = sum(recs[0].t, 6); res[7] = sum(recs[3].t, 6);
    res[8] = recs[0].a + recs[1].a * 2 + recs[2].b * 3 + recs[3].b * 5; res[9] = recs[2].w;
    indexed(buf, 20, 30, v); res[10] = sum(buf + 18, 14); res[11] = far_buf[130]; res[12] = far_buf[20];
    indexed(far_buf, 150, 60, 200); res[13] = sum(far_buf + 148, 5); res[14] = sum(far_buf + 58, 4); res[15] = far_buf[160];
    called(buf, v); res[16] = sum(buf, 8); res[17] = calls;
    res[18] = text((char *)buf, 40961); res[19] = sum(buf, 6);
    copy((char *)buf + 10, (const char *)buf); res[20] = sum(buf + 10, 6);
    p = buf; *p = *p + v; p[1] = p[1] - p[0]; *p = p[1]; res[21] = sum(buf, 2);
    for (p = buf; p < buf + 5; p++) *p = v++ + 1; res[22] = sum(buf, 5); res[23] = v;
    return 0;
}
