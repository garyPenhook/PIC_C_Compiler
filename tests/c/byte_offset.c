// results: r:16/1 n:16/2
// expect: r[0]=6 r[1]=3 r[2]=31 r[3]=9 r[4]=24 r[5]=12 r[6]=33 r[7]=20 r[8]=7 r[9]=56 r[10]=46 r[11]=2 r[12]=55 r[13]=200 r[14]=99 r[15]=6
// expect: n[0]=4010 n[1]=600 n[2]=3003 n[3]=1300 n[4]=105 n[5]=4005 n[6]=2002 n[7]=13
// An element of an object of at most 256 bytes picked by a run-time index is reached with the low byte of the index
// alone: signed and wide indices, products by small constants, differences, struct members, constant tables, and
// arrays that may cross a 256-byte boundary of the FSR's addresses (two of three 120-byte arrays laid end to end do).
#include <stdint.h>

volatile uint8_t r[16];
volatile uint16_t n[8];
volatile int8_t sx;
volatile uint16_t wx;
volatile uint8_t ux;

typedef struct { uint8_t id; uint16_t value; uint8_t flags; } item_t;
static item_t items[8];
static uint8_t a1[120], a2[120], a3[120];
static uint16_t words[6];
static const struct { uint8_t tag; uint16_t val; } tab[5] = { {1, 1000}, {2, 2002}, {3, 3003}, {4, 4005}, {5, 600} };
static const uint8_t bytes[7] = { 9, 13, 24, 31, 46, 55, 99 };

static uint16_t sum_flagged(void)
{
    uint16_t s = 0;
    for (uint8_t i = 0; i < 8; i++)
        if (items[i].flags & 1)
            s += items[i].value;
    return s;
}

int main(void)
{
    int8_t s;
    uint16_t w;
    uint8_t u;
    for (uint8_t i = 0; i < 8; i++) {
        items[i].id = i;
        items[i].value = (uint16_t)(i * 100 + 5);
        items[i].flags = i & 1;
    }
    for (uint8_t i = 0; i < 120; i++) {
        a1[i] = i;
        a2[i] = (uint8_t)(i + 1);
        a3[i] = (uint8_t)(i + 2);
    }
    for (uint8_t i = 0; i < 6; i++)
        words[i] = (uint16_t)(1000 * i + 10);
    sx = 2; wx = 5; ux = 3;
    s = sx; w = wx; u = ux;
    n[0] = words[s + 2];                 /* signed index: words[4] */
    n[1] = tab[s + 2].val;               /* flash table, member at offset 1, signed index */
    n[2] = tab[(int8_t)(s - 2) + 2].val; /* tab[2] */
    n[3] = sum_flagged();                /* 105 + 305 + 505 + 705 - 320 */
    n[3] = (uint16_t)(n[3] - 320);
    n[4] = items[w - 4].value;           /* 16-bit index: items[1] */
    n[5] = tab[u].val;                   /* unsigned byte index */
    n[6] = tab[(int8_t)(s - 1)].val;     /* tab[1] */
    n[7] = bytes[s - 1];                 /* bytes[1] */
    r[0] = items[u * 2].id;              /* product by a power of two: items[6] */
    r[1] = items[u].id;
    r[2] = bytes[u];                     /* bytes[3] */
    r[3] = bytes[(int8_t)(s - 2)];       /* bytes[0] */
    r[4] = bytes[w - 3];                 /* bytes[2], 16-bit index */
    r[5] = a1[u * 3 + 3];                /* product by three plus a constant */
    r[6] = a2[w * 6 + 2];                /* 16-bit product by six: a2[32] */
    r[7] = a3[(int8_t)(s * 9)];          /* a3[18] */
    r[8] = a2[s + 4];                    /* a2[6] */
    r[9] = a1[(uint16_t)(w * 12 - 4)];   /* a1[56] */
    r[10] = bytes[s * 2];                /* bytes[4] */
    r[11] = a3[s - 2];                   /* a3[0] */
    r[12] = bytes[(uint8_t)(w * 3 - 10)];/* bytes[5] */
    a1[s + 100] = 200;                   /* store through a signed index */
    r[13] = a1[102];
    r[14] = bytes[(int8_t)(-s) + 8];     /* a negative index plus an offset: bytes[6] */
    a2[119 - s] = 6;                     /* a difference with a constant on the left */
    r[15] = a2[117];
    return 0;
}
