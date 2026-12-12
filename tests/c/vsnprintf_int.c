// results: ok:2/1 n:4/2
// expect: ok[0]=1 ok[1]=1 n[0]=9 n[1]=2
// no-oracle
// A program with no `float`: the run-time formatter without its floating conversions, and no other output routine.
#include <stdio.h>
#include <stdarg.h>
#include <string.h>

volatile unsigned char ok[2];
volatile int n[2];
static char buf[16];

static int fmt(const char *f, ...)
{
    va_list ap;
    int r;
    va_start(ap, f);
    r = vsprintf(buf, f, ap);
    va_end(ap);
    return r;
}

int main(void)
{
    volatile int v = -42;
    n[0] = fmt("%d and %s", v, "no");
    ok[0] = strcmp(buf, "-42 and no") == 0;
    n[0] = strlen(buf) - 1;
    n[1] = fmt("%x", 255u);
    ok[1] = strcmp(buf, "ff") == 0;
    return 0;
}
