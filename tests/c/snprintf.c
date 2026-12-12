// results: ok:32/1 n:16/2
// expect: ok[0]=1 ok[1]=1 ok[2]=1 ok[3]=1 ok[4]=1 ok[5]=1 ok[6]=1 ok[7]=1 ok[8]=1 ok[9]=1 ok[10]=1 ok[11]=1
// expect: ok[12]=1 ok[13]=1 ok[14]=1 ok[15]=1 ok[16]=1 ok[17]=1 ok[18]=1 ok[19]=1 ok[20]=1 ok[21]=1 ok[22]=1
// expect: n[0]=8 n[1]=8 n[2]=3 n[3]=5 n[4]=12 n[5]=20 n[6]=4 n[7]=4
// no-oracle
// snprintf, and vsnprintf, vsprintf and vprintf, which read their format as the program runs.
#include <stdio.h>
#include <stdarg.h>
#include <stddef.h>
#include <string.h>

volatile unsigned char ok[32];
volatile int n[8];
static char buf[48], out[16];
static unsigned char at;

void putch(char c)
{
    if (at < sizeof out - 1)
        out[at++] = c;
}

static int fmt(char *s, unsigned int size, const char *f, ...)
{
    va_list ap;
    int r;
    va_start(ap, f);
    r = vsnprintf(s, size, f, ap);
    va_end(ap);
    return r;
}

static int all(char *s, const char *f, ...)
{
    va_list ap;
    int r;
    va_start(ap, f);
    r = vsprintf(s, f, ap);
    va_end(ap);
    return r;
}

static int say(const char *f, ...)
{
    va_list ap;
    int r;
    va_start(ap, f);
    r = vprintf(f, ap);
    va_end(ap);
    return r;
}

static void is(unsigned char i, const char *want)
{
    ok[i] = strcmp(buf, want) == 0;
}

int main(void)
{
    volatile int v = -42;
    volatile unsigned int u = 40000u;
    volatile long big = 123456789L;
    volatile float x = 3.25f;
    size_t z = 7;

    memset(buf, '!', sizeof buf);
    n[0] = snprintf(buf, 6, "ab %d cd", v + 40 + 0);      // "ab -2 cd" cut to 5
    is(0, "ab -2");
    ok[1] = buf[6] == '!';
    n[1] = snprintf((char *)0, 0, "ab %d cd", v + 40);    // counted, nothing stored
    n[2] = snprintf(buf, 4, "xyz");                       // exactly fits
    is(2, "xyz");
    n[3] = snprintf(buf, 1, "hello");
    is(3, "");
    sprintf(buf, "%s", "a long string that no size limits");
    is(4, "a long string that no size limits");
    sprintf(buf, "%zu %td %jd", z, (ptrdiff_t)-3, -5LL);
    is(5, "7 -3 -5");

    n[4] = fmt(buf, sizeof buf, "%d|%5u|%x", v, u, 255u);
    ok[6] = strcmp(buf, "-42|40000|ff") == 0;
    fmt(buf, sizeof buf, "[%-6d][%06d][%+d][% d]", v, v, 5, 5);
    is(7, "[-42   ][-00042][+5][ 5]");
    fmt(buf, sizeof buf, "%ld %lu %lX", -big, 4000000000UL, 0xDEADBEEFUL);
    is(8, "-123456789 4000000000 DEADBEEF");
    fmt(buf, sizeof buf, "%#x %#X %#o %o %#x", 26u, 26u, 8u, 8u, 0u);
    is(9, "0x1a 0X1A 010 10 0");
    fmt(buf, sizeof buf, "[%.3d][%8.3d][%-8.3d][%.0d]", 7, -7, 7, 0);
    is(10, "[007][    -007][007     ][]");
    fmt(buf, sizeof buf, "[%s][%6s][%-6s][%.2s]", "abc", "abc", "abc", "abc");
    is(11, "[abc][   abc][abc   ][ab]");
    fmt(buf, sizeof buf, "[%*d][%-*d][%.*s]", 4, 9, 4, 9, 2, "xyz");
    is(12, "[   9][9   ][xy]");
    fmt(buf, sizeof buf, "%c%c%% %3c.", 'o', 'k', '!');
    is(13, "ok%   !.");
    fmt(buf, sizeof buf, "%hhd %hhu %hd %zu", 200, 300, -1, z);
    is(14, "-56 44 -1 7");
    fmt(buf, sizeof buf, "%.2f %.1e %g", x, x, -x);
    is(15, "3.25 3.2e+00 -3.25");
    n[5] = fmt(buf, 8, "%s and %s", "abcdefgh", "ijklmno");
    is(16, "abcdefg");
    fmt(buf, sizeof buf, "a %d %lld b %d", 1, 2LL, 3);     // ll is not read at run time
    is(17, "a 1 %lld b %d");
    all(buf, "%s=%d", "v", v);
    is(18, "v=-42");
    n[6] = say("v=%d", 17);
    out[at] = 0;
    ok[19] = strcmp(out, "v=17") == 0;
    at = 0;
    n[7] = printf("p=%u", 12u);
    out[at] = 0;
    ok[20] = strcmp(out, "p=12") == 0;
    fmt(buf, 0, "%d", 1);                                  // size 0 leaves the buffer alone
    is(21, "v=-42");
    snprintf(buf, sizeof buf, "%s %.3f", "f", x);
    is(22, "f 3.250");
    ok[23] = 1;
    return 0;
}
