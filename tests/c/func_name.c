// no-oracle: the installed xc8-cc stops with "error in backend: unknown expression type" on any _Generic
// results: res:16/2
// expect: res[0]=1 res[1]=1 res[2]=5 res[3]=97 res[4]=98 res[5]=121 res[6]=113 res[7]=110
// `__func__` is a `const char` array, not a string literal (C99 6.4.2.2).
#include <stdio.h>
#include <string.h>

volatile int res[8];
volatile unsigned char pick = 1;
static char out[16];

static const char *kept;

static void put(char *s) { res[6] = s[0]; }

static void name(void)
{
    static const char *s = __func__;
    kept = s;
    res[7] = kept[0];
}

static void beta(void)
{
    // given to a `char *` it is warned about, and gets a copy in RAM
    char *p = __func__;
    res[4] = p[0];
    p = pick ? "xy" : __func__;
    res[5] = p[1];
    p = pick ? __func__ : "xy";
    res[3] = p[3];
}

int main(void)
{
    res[0] = _Generic(__func__, const char *: 1, char *: 2, default: 3);
    res[1] = _Generic("main", const char *: 2, char *: 1, default: 3);
    res[2] = sizeof __func__;
    put(__func__);
    beta();
    sprintf(out, "%s", __func__);
    res[6] += strlen(out);
    name();
    return 0;
}
