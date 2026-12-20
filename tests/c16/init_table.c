// results: fail:2 count:2 done:2
// expect: fail=0 count=9 done=1
// Initial values copied from one table in program memory at start-up (PIC16): runs of more than 255 bytes, over the end of
// a bank and of exactly 256 bytes, single variables beside them, zeros at either end, elements of 16 and 32 bits, and
// objects that are not to be written (`__at`, `__persistent`). Each is compared with a constant that has the same values.
#include <stdint.h>
#include "conf.h"

#define R8(a) a, a + 37, a ^ 0x55, a + 101, a ^ 0xC3, a + 11, a ^ 0x1F, a + 200
#define R32(a) R8(a), R8(a + 1), R8(a + 2), R8(a + 3)
#define LONG_RUN { R32(1), R32(5), R32(9), R32(13), R32(17), R32(21), R32(25), R32(29), R32(33) }
#define ROUND_RUN { R32(2), R32(6), R32(10), R32(14), R32(18), R32(22), R32(26), R32(30) }
#define ZEROS { 0, 0, 0, R32(3), 0, 0, R8(40) }
#define WORDS { 513, -2, 1027, 1541, -770, 2055, 2569, 3083, 3597, 4111, -4626, 5139, 5653, 6167, 6681, 7195, 7709, 8223, 8737, 9251 }
#define LONGS { 305419896, -2, 19088743, 1985229328, 252645135, 65536, 16909060, 84281096, 151653132, 219025168 }

unsigned char long_run[288] = LONG_RUN;
const unsigned char long_c[288] = LONG_RUN;
unsigned char round_run[256] = ROUND_RUN;
const unsigned char round_c[256] = ROUND_RUN;
unsigned char zeros[60] = ZEROS;
const unsigned char zeros_c[60] = ZEROS;
int16_t words[20] = WORDS;
const int16_t words_c[20] = WORDS;
int32_t longs[10] = LONGS;
const int32_t longs_c[10] = LONGS;
volatile unsigned char one = 0x5A, two = 0;
volatile uint16_t pair = 0xBEEF;
volatile uint32_t quad = 0x00C0FFEE;
unsigned char clear[50];
__persistent volatile unsigned char kept;
volatile unsigned char fixed[4] __at(0x0A0);
volatile unsigned int seen;

static unsigned char differ(const unsigned char *a, const unsigned char *b, unsigned int n)
{
    while (n--)
        if (*a++ != *b++)
            return 1;
    return 0;
}

int main(void)
{
    unsigned char i, any = 0;
    CHECK(!differ(long_run, long_c, sizeof long_run));
    CHECK(!differ(round_run, round_c, sizeof round_run));
    CHECK(!differ(zeros, zeros_c, sizeof zeros));
    CHECK(!differ((const unsigned char *)words, (const unsigned char *)words_c, sizeof words));
    CHECK(!differ((const unsigned char *)longs, (const unsigned char *)longs_c, sizeof longs));
    CHECK(one == 0x5A && two == 0 && pair == 0xBEEF && quad == 0x00C0FFEE);
    for (i = 0; i < sizeof clear; i++)
        any |= clear[i];
    CHECK(any == 0);
    // RAM like any other afterwards
    for (i = 0; i < 20; i++)
        words[i] += i;
    for (i = 0; i < 20; i++)
        seen += words[i] - words_c[i];
    CHECK(seen == 190);
    kept = 3;
    for (i = 0; i < 4; i++)
        fixed[i] = kept + i;
    CHECK(!differ(round_run, round_c, sizeof round_run) && fixed[3] == 6);
    done = 1;
    return 0;
}
