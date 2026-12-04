// results: fail:2 count:2 done:2
// expect: fail=0 count=4 done=1
// The length modifiers of printf (C99 7.19.6.1p7): `hh` prints the argument converted to `char`, `h` to `short` (16 bits
// here), `l` takes a `long`.
#include <stdio.h>
#include <string.h>
#include "conf.h"

volatile unsigned int w = 300;
volatile int m = -1;
volatile long big = 100000L;
static char buf[48];
void putch(char c) { (void)c; }

int main(void)
{
    CHECK(sprintf(buf, "%hhu %hhd %hhx", w, w, m) == 8 && strcmp(buf, "44 44 ff") == 0);
    CHECK(sprintf(buf, "%hhd|%hho", m, w) == 5 && strcmp(buf, "-1|54") == 0);
    CHECK(sprintf(buf, "%hu %hd %ld", m, m, big) == 15 && strcmp(buf, "65535 -1 100000") == 0);
    CHECK(sprintf(buf, "%lx %lu", -1L, 4000000000ul) == 19 && strcmp(buf, "ffffffff 4000000000") == 0);
    done = 1;
    return 0;
}
