// results: copy:1 toggle:1 cmp:1 field:1 var:1 calls:1 mixed:1 wide:1 done:1
// expect: copy=165 toggle=90 cmp=53 field=77 var=153 calls=35 mixed=106 wide=11 done=1
// A value stored in one bit is a branch with a set and a clear, or a toggle: the other bits of the byte stay, and what the value
// calls is called once.
#include <stdint.h>
#include <stdbool.h>

typedef union {
    struct { uint8_t b0 : 1, b1 : 1, b2 : 1, b3 : 1, b4 : 1, b5 : 1, b6 : 1, b7 : 1; };
    uint8_t all;
} Bits;

volatile Bits in, out;
volatile uint8_t copy, toggle, cmp, field, var, calls, mixed, wide, done;
volatile uint8_t a8 = 5, zero;
volatile uint16_t a16 = 0x0940;
Bits plain;
static uint8_t n;

static bool step(uint8_t v) { n++; return v & 1; }
static void put(bool x, uint8_t v)
{
    out.b0 = x;
    out.b1 = v;                 /* the lowest bit of v */
    out.b2 = v >> 1;
    out.b3 = v >> 7;
    out.b4 = !x;
    out.b5 = !!v;
    out.b6 = ~v;
    out.b7 = x ^ 1;
}

int main(void)
{
    in.all = 0xA5;
    out.all = 0x5A;
    out.b0 = in.b0; out.b1 = in.b1; out.b2 = in.b2; out.b3 = in.b3;
    out.b4 = in.b4; out.b5 = in.b5; out.b6 = in.b6; out.b7 = in.b7;
    copy = out.all;

    /* all eight toggled, by each spelling */
    out.b0 ^= 1; out.b1 = !out.b1; out.b2 = ~out.b2; out.b3 ^= 1;
    out.b4 = out.b4 ? 0 : 1; out.b5 = out.b5 == 0; out.b6 = 1 - out.b6; out.b7 = out.b7 != 1;
    toggle = out.all;

    out.all = 0xC2;
    out.b0 = a8 > 4;            /* 1 */
    out.b1 = a8 > 5;            /* 0 */
    out.b2 = a8 == 5 && a16 > 0x0900;   /* 1 */
    out.b3 = a8 < 5 || zero;    /* 0 */
    out.b4 = a16 >= 0x0940;     /* 1 */
    out.b5 = (a16 & 0x40) != 0; /* 1 */
    out.b6 = zero;              /* 0 */
    out.b7 = a8 & zero;         /* 0 */
    cmp = out.all;

    /* a bit from its neighbour in the same byte, in order */
    plain.all = 0x26;
    plain.b0 = plain.b1;        /* 0x27 */
    plain.b1 = plain.b4;        /* 0x25 */
    plain.b3 = plain.b2;        /* 0x2D */
    plain.b5 = plain.b7;        /* 0x0D */
    plain.b6 = plain.b6 ^ 1;    /* 0x4D */
    plain.b7 = plain.b7;
    field = plain.all;

    out.all = 0x66;
    put(true, 0x80);            /* 1 0 0 1 0 1 1 0, from b0 */
    var = out.all ^ 0xF0;       /* 0x69 ^ 0xF0 */

    out.all = 0;
    n = 0;
    out.b0 = step(3);
    out.b1 = !step(2);
    out.b2 = step(0) && step(1);
    out.b3 = step(0) | step(0);
    out.b4 = step(1) ^ step(1);
    calls = out.all | (n == 7 ? 0x20 : 0);

    out.all = 0x0A;
    {
        volatile Bits *p = &out;
        p->b5 = in.b0;          /* 0x2A */
        p->b6 = p->b5;          /* 0x6A */
        p->b2 = in.b1;
    }
    mixed = out.all;

    out.all = 0;
    out.b0 = a16 >> 8;          /* 1 */
    out.b1 = a16 >> 11;         /* 1 */
    out.b2 = a16 >> 7;          /* 0 */
    out.b3 = (uint32_t)a16 >> 6; /* 1 */
    out.b4 = (int16_t)a16 >> 15; /* 0 */
    wide = out.all;
    done = 1;
    return 0;
}
