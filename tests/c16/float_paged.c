// results: bad:2 sum:2 done:1
// expect: bad=0 sum=1024 done=1
// no-oracle
// A PIC16 program of more than one page that multiplies, adds and divides floats once each, so that each routine is
// moved into its one call: page selection has to stay right around the skips in them, and stay worked out (not a movlp
// before every call and goto). The operands reach the special cases: infinities, NaNs, zeros and the ends of the range.
const unsigned long a[18] = {
    0x7F800000UL, 0xFF800000UL, 0x7FC00000UL, 0x3F800000UL, 0x7F800000UL, 0x3F800000UL,
    0x00000000UL, 0x80000000UL, 0x3F800000UL, 0x00000000UL, 0x3F800000UL, 0x40400000UL,
    0x43B18000UL, 0x7F7FFFFFUL, 0x00800000UL, 0x7F000000UL, 0x00800000UL, 0x3F800001UL
};
const unsigned long b[18] = {
    0xFF800000UL, 0xFF800000UL, 0x3F800000UL, 0x7FC00000UL, 0x3F800000UL, 0x7F800000UL,
    0x00000000UL, 0x80000000UL, 0xBF800000UL, 0x7F800000UL, 0x00000000UL, 0x40E00000UL,
    0x42E20000UL, 0x7F7FFFFFUL, 0x00800000UL, 0x00800000UL, 0x7F000000UL, 0xC0400000UL
};
const unsigned long sums[18] = {
    0x7FC00000UL, 0xFF800000UL, 0x7FC00000UL, 0x7FC00000UL, 0x7F800000UL, 0x7F800000UL,
    0x00000000UL, 0x80000000UL, 0x00000000UL, 0x7F800000UL, 0x3F800000UL, 0x41200000UL,
    0x43EA0000UL, 0x7F800000UL, 0x01000000UL, 0x7F000000UL, 0x7F000000UL, 0xBFFFFFFFUL
};
const unsigned long products[18] = {
    0xFF800000UL, 0x7F800000UL, 0x7FC00000UL, 0x7FC00000UL, 0x7F800000UL, 0x7F800000UL,
    0x00000000UL, 0x00000000UL, 0xBF800000UL, 0x7FC00000UL, 0x00000000UL, 0x41A80000UL,
    0x471CB300UL, 0x7F800000UL, 0x00000000UL, 0x40000000UL, 0x40000000UL, 0xC0400002UL
};
const unsigned long quotients[18] = {
    0x7FC00000UL, 0x7FC00000UL, 0x7FC00000UL, 0x7FC00000UL, 0x7F800000UL, 0x00000000UL,
    0x7FC00000UL, 0x7FC00000UL, 0xBF800000UL, 0x00000000UL, 0x7F800000UL, 0x3EDB6DB7UL,
    0x40490FDCUL, 0x3F800000UL, 0x3F800000UL, 0x7F800000UL, 0x00000000UL, 0xBEAAAAACUL
};
volatile unsigned int bad, sum;
volatile unsigned char done;

/* a union, not a pointer: a program that goes through pointers has its pages selected at every call anyway */
typedef union { float f; unsigned long u; } word;

/* bulk, to make the program longer than the first page */
#define ONE sum = sum + 1;
#define FOUR ONE ONE ONE ONE
#define SIXTEEN FOUR FOUR FOUR FOUR
#define BULK SIXTEEN SIXTEEN SIXTEEN SIXTEEN
static void first(void) { BULK BULK BULK BULK BULK BULK BULK BULK }
static void second(void) { BULK BULK BULK BULK BULK BULK BULK BULK }

/* calls one after another: once the pages are followed, only the first can need one selected */
static void tick(void) { sum = sum + 1; sum = sum - 1; sum = sum + 1; sum = sum - 1; }
#define TICKS tick(); tick(); tick(); tick(); tick(); tick(); tick(); tick();

int main(void)
{
    unsigned char k;
    first();
    for (k = 0; k < 18; k++) {
        word x, y, r;
        x.u = a[k];
        y.u = b[k];
        r.f = x.f + y.f;
        if (r.u != sums[k]) bad++;
        r.f = x.f * y.f;
        if (r.u != products[k]) bad++;
        r.f = x.f / y.f;
        if (r.u != quotients[k]) bad++;
    }
    second();
    TICKS
    done = 1;
    return 0;
}
