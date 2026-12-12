// results: r:20/2
// expect: r[0]=1 r[1]=1 r[2]=1 r[3]=1 r[4]=1 r[5]=1 r[6]=1 r[7]=1 r[8]=1 r[9]=1
// no-oracle
// <inttypes.h>: the format macros with `snprintf`, `imaxabs`, `imaxdiv`, `strtoimax` and `strtoumax`.
#include <inttypes.h>
#include <stdio.h>
#include <string.h>

volatile unsigned int r[10];
volatile int32_t wide = -100000L;
volatile uint16_t half = 0xBEEF;
volatile int64_t huge = -5000000000LL;

int main(void)
{
    char buf[40];
    imaxdiv_t q;
    const char *rest;
    snprintf(buf, sizeof buf, "%" PRId32 " %" PRIX16, (int32_t)wide, (uint16_t)half);
    r[0] = strcmp(buf, "-100000 BEEF") == 0;
    snprintf(buf, sizeof buf, "%" PRId64 " %" PRIuMAX, (int64_t)huge, (uintmax_t)7);
    r[1] = strcmp(buf, "-5000000000 7") == 0;
    r[2] = imaxabs(huge) == 5000000000LL;
    q = imaxdiv(huge, 7);
    r[3] = q.quot == -714285714LL;
    r[4] = q.rem == -2;
    r[5] = strtoimax("-9000000000 x", &rest, 10) == -9000000000LL;
    r[6] = *rest == ' ';
    r[7] = strtoumax("ffffffffff", 0, 16) == 0xFFFFFFFFFFULL;
    r[8] = sizeof(PRId8) == 2 && sizeof(PRIdPTR) == 2 && sizeof(PRIxLEAST32) == 3;
    r[9] = sizeof(imaxdiv_t) == 16;
    return 0;
}
