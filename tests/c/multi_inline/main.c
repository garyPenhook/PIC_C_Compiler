// results: r:4/2
// expect: r[0]=12 r[1]=14
// also: other.c
// no-oracle
// A plain `inline` function in a header two files include: the program has one copy (XC8 refuses this).
#include "twice.h"
volatile int r[2];
int main(void) { r[0] = twice(6); r[1] = other(); return 0; }
