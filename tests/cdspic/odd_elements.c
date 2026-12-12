// results: r:14/2
// expect: r[0]=11 r[1]=22 r[2]=1234 r[3]=1235 r[4]=22 r[5]=33 r[6]=4464
// Arrays with 3-byte elements (generic pointers and `__uint24`), so that every other element starts at an odd address,
// where the dsPIC33 reads and writes a word byte by byte: by a run-time index, through a pointer to an element, and as
// a table in program memory.
#include <stdint.h>

volatile unsigned int r[7];
volatile unsigned char sel = 1;

static const int a = 11, b = 22, c = 33;
static const int *lst[3];
static __uint24 wide[3];
static const __uint24 rom[3] = { 100000UL, 70000UL, 5UL };

static void put(__uint24 *p, __uint24 v) { *p = v; }
static __uint24 get(const __uint24 *p) { return *p; }

int main(void)
{
    unsigned char k = sel;
    const int **pp;

    lst[0] = &a;
    lst[1] = &b;
    r[1] = *lst[k];
    r[0] = *lst[k - 1];

    wide[k] = 1234;
    r[2] = (unsigned int)wide[k];
    put(&wide[k], get(&wide[k]) + 1);
    r[3] = (unsigned int)get(&wide[k]);

    pp = &lst[k];
    r[4] = **pp;
    *pp = &c;
    r[5] = *lst[k];

    r[6] = (unsigned int)rom[k];
    return 0;
}
