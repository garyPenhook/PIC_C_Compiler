// results: fail:2 count:2 done:2
// expect: fail=0 done=1
// no-oracle: XC8 v4.00 refuses bit-fields wider than 8 bits and makes signed ones unsigned (with a warning)
// Bit-fields beyond XC8's (ADR 0012): signed fields, fields wider than a byte, and how their values promote.
#include "conf.h"

enum colour { RED, GREEN, BLUE, WHITE };

struct s {
    signed int lo : 4;          /* byte 0, bits 0-3 */
    signed int hi : 4;          /* byte 0, bits 4-7: the sign bit is the top of the byte */
    unsigned wide : 12;         /* bytes 1-2, bits 0-11 */
    unsigned tail : 3;          /* byte 2, bits 4-6: in what the wide field left */
    signed int sw : 12;         /* bytes 3-4 */
    int plain : 4;              /* byte 4, bits 4-7: plain int is unsigned */
    unsigned long big : 20;     /* bytes 5-7 */
    long sbig : 24;             /* bytes 8-10 */
    unsigned full : 16;         /* bytes 11-12 */
    signed char one : 1;        /* byte 13, bit 0: 0 or -1 */
    enum colour c : 2;          /* byte 13, bits 1-2: unsigned */
    short sh : 7;               /* byte 13 is full after 3 bits: byte 14 */
};

union u {
    unsigned long all;
    struct { unsigned a : 10; signed b : 10; } f;
};

struct s g = { -3, 7, 0xABC, 5, -2000, 15, 0xFEDCB, -5000000, 0xFFFF, -1, WHITE, -64 };
const struct s rom = { 7, -8, 4095, 1, 2047, 3, 1, -1, 0x1234, 0, BLUE, 63 };
struct s arr[3];
union u un;

static int get_sw(const struct s *p) { return p->sw; }
static void put_wide(struct s *p, unsigned v) { p->wide = v; }

int main(void)
{
    struct s a = { 1, -1, 4095, 0, -1, 9, 0x80000, 0, 0, 0, RED, 0 };
    struct s *p = &arr[1];
    unsigned char i = 2;
    int x;
    long l;
    const unsigned char *b = (const unsigned char *)&g;

    CHECK(sizeof(struct s) == 15 && sizeof(union u) == 4);
    /* the static image: every field in its bytes */
    CHECK(b[0] == 0x7D && b[1] == 0xBC && b[2] == 0x5A);
    CHECK(b[3] == 0x30 && b[4] == 0xF8 && b[5] == 0xCB && b[6] == 0xED && b[7] == 0x0F);
    CHECK(b[13] == 0x07 && b[14] == 0x40);
    /* reads: signed fields are extended, wide ones whole */
    CHECK(g.lo == -3 && g.hi == 7 && g.wide == 0xABC && g.tail == 5 && g.sw == -2000);
    CHECK(g.plain == 15 && g.big == 0xFEDCBUL && g.sbig == -5000000L && g.full == 0xFFFFu);
    CHECK(g.one == -1 && g.c == WHITE && g.sh == -64);
    /* the same through a pointer to const in program memory */
    CHECK(rom.lo == 7 && rom.hi == -8 && rom.wide == 4095 && rom.sw == 2047 && rom.sbig == -1 && rom.full == 0x1234);
    CHECK(rom.c == BLUE && rom.sh == 63 && rom.one == 0);
    /* automatic objects */
    CHECK(a.lo == 1 && a.hi == -1 && a.wide == 4095 && a.sw == -1 && a.plain == 9 && a.big == 0x80000UL);
    /* promotions: a field narrower than int is an int, whatever its type */
    CHECK(a.wide - 4096 < 0);
    CHECK(g.full + 1u == 0);
    CHECK(a.big - 0x80001UL > 0);
    CHECK(sizeof(a.wide + 0) == 2 && sizeof(a.big + 0) == 4 && sizeof(g.lo + 0) == 2);
    /* stores wrap within the field and leave the neighbours alone */
    g.wide = 0x1FFF;
    CHECK(g.wide == 0xFFF && g.tail == 5 && g.hi == 7 && g.sw == -2000);
    g.sw = 2048;
    CHECK(g.sw == -2048 && g.plain == 15);
    g.hi = 8;
    CHECK(g.hi == -8 && g.lo == -3);
    g.big = 0x123456UL;
    CHECK(g.big == 0x23456UL && g.sbig == -5000000L);
    g.sbig = 8388607L;
    g.sbig++;
    CHECK(g.sbig == -8388608L && g.full == 0xFFFF);
    /* compound assignment, ++ and -- */
    a.sw -= 2047;
    CHECK(a.sw == -2048);
    a.sw--;
    CHECK(a.sw == 2047);
    x = a.lo++;
    CHECK(x == 1 && a.lo == 2);
    a.lo = 7;
    x = ++a.lo;
    CHECK(x == -8 && a.lo == -8);
    a.wide += 2;
    CHECK(a.wide == 1);
    a.wide <<= 11;
    CHECK(a.wide == 0x800);
    a.wide >>= 3;
    CHECK(a.wide == 0x100);
    x = (a.sw = -7);
    CHECK(x == -7);
    a.one = 1;
    CHECK(a.one == -1);
    a.one = 0;
    CHECK(a.one == 0);
    /* through pointers and run-time indexes */
    put_wide(p, 0xF0F);
    p->sw = -1234;
    CHECK(arr[1].wide == 0xF0F && get_sw(&arr[1]) == -1234 && arr[0].wide == 0 && arr[2].sw == 0);
    arr[i].sbig = -77;
    arr[i].big = 0xFFFFF;
    arr[i].tail = 7;
    CHECK(arr[2].sbig == -77 && arr[2].big == 0xFFFFFUL && arr[2].tail == 7 && arr[2].wide == 0);
    for (i = 0; i < 3; i++)
        arr[i].sh = -(int)i;
    l = 0;
    for (i = 0; i < 3; i++)
        l += arr[i].sh;
    CHECK(l == -3);
    /* a union of a long and two 10-bit fields */
    un.all = 0;
    un.f.b = -1;
    CHECK(un.all == 0x03FF0000UL && un.f.a == 0);       /* b starts byte 2 */
    un.all = 0x3FFUL;
    CHECK(un.f.a == 1023 && un.f.b == 0);
    un.all = 0x02000000UL;
    CHECK(un.f.b == -512);
    done = 1;
    return 0;
}
