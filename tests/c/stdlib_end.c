// results: res:60/4
// expect: res[0]=1 res[1]=1 res[2]=1 res[3]=1 res[4]=1 res[5]=1 res[6]=1 res[7]=1 res[8]=1 res[9]=1 res[10]=1 res[11]=1 res[12]=1 res[13]=1 res[14]=1
// no-oracle
// strtol and strtoul: the end pointer for strings in RAM and in program memory, with and without digits, and saturation
// on overflow (C99 7.20.1.4).
#include <stdlib.h>
#include <stdio.h>
#include <string.h>
#include <limits.h>
volatile long res[15];
static char ram[16];
static const char rom[] = "  -42xy";
static char out[16];
void putch(char c) { (void)c; }

int main(void)
{
    char *e;
    const char *ce;
    unsigned char k = 0;

    strcpy(ram, "123abc");
    res[k++] = strtol(ram, &e, 10) == 123 && e == ram + 3 && *e == 'a';
    strcpy(ram, "  +zz");
    res[k++] = strtol(ram, &e, 10) == 0 && e == ram;
    res[k++] = strtoul(ram, &e, 10) == 0 && e == ram;
    res[k++] = strtol(rom, &ce, 10) == -42 && ce == rom + 5 && *ce == 'x';
    res[k++] = strtol(rom + 5, &ce, 10) == 0 && ce == rom + 5;
    res[k++] = strtol(rom, &e, 10) == -42 && e == 0; /* a data pointer cannot reach program memory */
    res[k++] = strtol("2147483647", 0, 10) == LONG_MAX && strtol("2147483648", 0, 10) == LONG_MAX;
    res[k++] = strtol("-2147483648", 0, 10) == LONG_MIN && strtol("-2147483649", 0, 10) == LONG_MIN;
    res[k++] = strtol("99999999999999", 0, 10) == LONG_MAX && strtol("-99999999999999", 0, 10) == LONG_MIN;
    res[k++] = strtoul("4294967295", 0, 10) == ULONG_MAX && strtoul("4294967296", &ce, 10) == ULONG_MAX && *ce == 0;
    res[k++] = strtoul("0x100000000", 0, 0) == ULONG_MAX && strtoul("-1", 0, 10) == ULONG_MAX;
    res[k++] = strtol("0x7fffffff", 0, 16) == LONG_MAX && strtol("zz", 0, 36) == 1295;
    res[k++] = atoi("-77") == -77 && atol("100000") == 100000L;
    sprintf(out, "%.3f", 0.0005f); /* just above the tie */
    res[k++] = strcmp(out, "0.001") == 0;
    sprintf(out, "%.9f", 0.000000123f); /* 1.2299999...e-7 */
    res[k++] = strcmp(out, "0.000000123") == 0;
    return 0;
}
