// results: fail:2 count:2 done:2
// expect: fail=0 count=2 done=1
// A program that formats only into buffers, with sprintf, need not define putch: nothing it does writes through it.
#include <stdio.h>
#include <string.h>
#include "conf.h"

static char buf[16];
volatile int v = -12;

int main(void)
{
    CHECK(sprintf(buf, "v=%d", v) == 5);
    CHECK(strcmp(buf, "v=-12") == 0);
    done = 1;
    return 0;
}
