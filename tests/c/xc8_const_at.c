// results: r:8/1
// expect: r[0]=5 r[1]=10 r[2]=104 r[3]=105 r[4]=7 r[5]=3 r[6]=101 r[7]=99
// Initialised `const` objects at fixed addresses in program memory (XC8's `__at`), read by name, by index, through a
// pointer and through a second declaration.
#include <xc.h>

volatile unsigned char r[8];
volatile unsigned char i = 2;

extern const char name[] __at(0x604);
const int settings[] __at(0x600) = { 5, 10 };
const char name[] __at(0x604) = "hi!";
static const struct { char c; int n; } rec __at(0x700) = { 7, 3 };
const unsigned char one __at(0x702 + 8) = 99;

static char at(const char *p, unsigned char k) { return p[k]; }

int main(void)
{
    r[0] = settings[0];
    r[1] = settings[1];
    r[2] = name[0];
    r[3] = at(name, 1);
    r[4] = rec.c;
    r[5] = rec.n;
    r[6] = sizeof name * 25 + 1;
    r[7] = one;
    return 0;
}
