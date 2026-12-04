// results: res:16/4
// expect: res[0]=1 res[1]=2 res[2]=3 res[3]=1
// no-oracle
// XC8's non-standard itoa, utoa, ltoa and ultoa (buffer first), which its C99 headers hide.
#include <stdlib.h>
#include <string.h>
volatile long res[4];
static char buf[34];

int main(void)
{
    itoa(buf, -123, 10);
    res[0] = strcmp(buf, "-123") == 0;
    utoa(buf, 255, 16);
    res[1] = strcmp(buf, "ff") == 0 ? 2 : 0;
    ultoa(buf, 4000000000UL, 10);
    res[2] = strcmp(buf, "4000000000") == 0 ? 3 : 0;
    ltoa(buf, -2000000000L, 10);
    res[3] = strcmp(buf, "-2000000000") == 0;
    return 0;
}
