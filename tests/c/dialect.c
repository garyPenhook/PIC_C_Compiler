// results: sizes:5/1 sign:4/1 lits:6/1 done:1
// expect: sizes[0]=1 sizes[1]=2 sizes[2]=2 sizes[3]=4 sizes[4]=2 done=1
// expect: sign[0]=1 sign[1]=0 sign[2]=1 sign[3]=1
// expect: lits[0]=2 lits[1]=4 lits[2]=2 lits[3]=4 lits[4]=1 lits[5]=1
// Facts of docs/DIALECT.md that show at run time too: object sizes, plain char, literal types, the unsigned-int wrap.
#include <limits.h>
#include <stdint.h>
volatile unsigned char sizes[5];
volatile unsigned char sign[4];
volatile unsigned char lits[6];
volatile unsigned char done;

_Static_assert(CHAR_BIT == 8 && SCHAR_MIN == -128 && UCHAR_MAX == 255, "char");
_Static_assert(INT_MAX == 32767 && UINT_MAX == 65535u && LONG_MAX == 2147483647L, "int and long");
_Static_assert(sizeof(uint8_t) == 1 && sizeof(int16_t) == 2 && sizeof(int32_t) == 4, "stdint");

volatile char plain = -1;           /* wraps to 255: plain char is unsigned (a signed-char build would give -1) */
volatile signed char sc = -1;
volatile unsigned int u = 0;

int main(void)
{
    sizes[0] = sizeof(char);
    sizes[1] = sizeof(short);
    sizes[2] = sizeof(int);
    sizes[3] = sizeof(long);
    sizes[4] = sizeof(1);
    sign[0] = plain > 0;            /* 1 */
    sign[1] = sc > 0;               /* 0 */
    sign[2] = (u - 1) == 65535u;    /* 1: unsigned int wraps at 16 bits */
    sign[3] = (unsigned char)(plain + 1) == 0;  /* 1 */
    lits[0] = sizeof(32767);
    lits[1] = sizeof(32768);
    lits[2] = sizeof(0x8000);
    lits[3] = sizeof(1L);
    lits[4] = 0x8000 > 0;           /* 1: hex constant that does not fit int is unsigned int */
    lits[5] = -32768 < 0;           /* 1 */
    done = 1;
    return 0;
}
