// results: res:80
// Initialisers of static objects, constant expressions, sizeof, _Static_assert, typedefs (C99 6.6, 6.7.8).
#include <stdint.h>
#include <stdbool.h>
#include <limits.h>
volatile long res[20];

typedef unsigned char byte;
typedef int16_t word;
#define KB 1024
#define AREA(w, h) ((w) * (h))
#define STR(x) #x
#define CAT(a, b) a##b

static int si = 5 * 8 + 2;
static const int ci = KB / 4 + 1;
long ll = -123456L;
uint8_t u8 = 255;
int8_t i8 = -128;
uint16_t u16 = 65535u;
uint32_t u32 = 4294967295ul;
byte b0 = 'A';
word wd = -300;
bool flag = 7;
char c = 'x';
int expr = (3 > 2) + (2 && 0) + (0 || 5) + !0 + ~0 + (1 << 4) + (-7 >> 1);
unsigned int lim = INT_MAX;
long llim = LONG_MIN;
_Static_assert(sizeof(int) == 2, "int is 16 bits");
_Static_assert(sizeof(long) == 4 && sizeof(char) == 1, "sizes");
_Static_assert(AREA(3, 4) == 12, "macro");
_Static_assert(CHAR_BIT == 8, "char");

int CAT(my, var) = 77;

int main(void)
{
    res[0] = si;                    /* 42 */
    res[1] = ci;                    /* 257 */
    res[2] = ll;
    res[3] = u8;
    res[4] = i8;
    res[5] = u16;
    res[6] = (long)u32 == -1L;      /* 1 */
    res[7] = b0;
    res[8] = wd;
    res[9] = flag;                  /* 1 */
    res[10] = c;
    res[11] = expr;                 /* 1+0+1+1-1+16-4 = 14 */
    res[12] = lim;
    res[13] = llim;                 /* -2147483648 */
    res[14] = myvar;                /* 77 */
    res[15] = sizeof(word) + sizeof(byte) * 10 + sizeof ll; /* 2+10+4 */
    res[16] = AREA(5, 6) + KB;      /* 1054 */
    res[17] = sizeof STR(abc);      /* 6 */
    res[18] = __LINE__;
    res[19] = __STDC_HOSTED__ + 100;
    return 0;
}
