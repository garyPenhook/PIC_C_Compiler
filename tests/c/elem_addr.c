// results: r:4 k:2 h:4 done:1
// expect: r=1653300093 k=8960 h=1234733145 done=1
// Addresses of array elements: constants in the index, 16-bit indexes, elements of odd sizes, arrays over 128 and 256 bytes, and an
// element that is stored to after a choice.
#include <stdint.h>

typedef struct { uint8_t r, g, b; } Rgb;
typedef struct { uint16_t lo, hi; uint8_t n; } Ch;

volatile uint32_t r, h;
volatile uint16_t k;
volatile uint8_t done;

static Rgb strip[50];
static Ch ch[6];
static uint8_t big[330];
static uint16_t w[20], wide[140];
static uint8_t s[40], idx[8];
volatile uint8_t vi, sel;
volatile uint16_t vj;

static void mix(uint16_t x) { r = (r << 5 | r >> 27) ^ x; }

/* the index changes right after the store */
static void moved(uint8_t i, uint8_t c)
{
    s[i + 2] = c ? 3 : 4;
    i = c ? 7 : i;
    mix(i);
}
static uint8_t bump(void) { return ++vi; }

static void bytes(uint8_t i)
{
    strip[i].g = (sel > i) ? 0x40 : i;
    strip[i + 1].b = i;
    strip[(uint8_t)(i + 40)].r = i ^ 0x33;
    if (i)
        strip[i - 1].g ^= 0x11;
    ch[i].hi = (uint16_t)i * 1000;
    ch[i].n = sel ? 5 : i;
    ch[i].n++;
    w[i + 3] = (sel & 1) ? ch[i].hi : i;
    w[2 * i + 7] += i;
    s[i + 20] = s[i + 1] + 1;
    wide[i * 20 + 9] = (uint16_t)(i + 1) * 257;
}

int main(void)
{
    uint8_t i;
    uint16_t j;
    int8_t n;

    for (i = 0; i < 40; i++)
        s[i] = i * 3;
    for (vj = 0; vj < 330; vj++)
        big[vj] = (uint8_t)(vj ^ vj >> 3);
    for (j = 250; j < 262; j++) {
        big[j + 60] = big[j] + big[j - 200];
        mix(big[j + 60]);
    }
    sel = 2;
    for (i = 0; i < 6; i++) {
        bytes(i);
        sel++;
    }
    moved(3, 1);
    moved(4, 0);

    vi = 5;                             /* volatile index, read once for each element */
    strip[vi].r = sel > 3 ? 9 : 8;
    ch[vi].lo = vj > 3 ? 0x1234 : 0;
    idx[1] = 4;
    strip[idx[1]].b = sel ? 0x77 : 1;
    vi = 1;
    s[bump()] = sel ? 200 : 100;        /* s[2] */
    s[vi + 1] = s[vi];                  /* s[3] */
    n = -2;
    s[n + 12] = 0x99;                   /* s[10] */
    n = 3;
    s[n - 1] ^= 1;

    for (i = 0; i < 50; i++)
        mix((uint16_t)(strip[i].r << 8 | strip[i].g) ^ strip[i].b);
    for (i = 0; i < 6; i++)
        mix(ch[i].lo ^ ch[i].hi ^ ch[i].n);
    for (i = 0; i < 20; i++)
        mix(w[i]);
    for (i = 0; i < 140; i++)
        h = (h << 3 | h >> 29) ^ wide[i];
    for (i = 0; i < 40; i++)
        k = (uint16_t)(k * 5 + s[i]);
    for (j = 0; j < 330; j++)
        k = (uint16_t)(k * 3 + big[j]);
    done = 1;
    return 0;
}
