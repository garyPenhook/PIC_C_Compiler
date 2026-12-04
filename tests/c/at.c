// results: res:40/4
// expect: res[0]=7 res[1]=300 res[2]=1 res[3]=0 res[4]=1 res[5]=1 res[6]=65537 res[7]=70000 res[8]=2 res[9]=1
// XC8 extensions that Microchip's device headers use: `__at(address)` on extern declarations, `__bit` objects placed by
// bit address, and `__uint24`. Two names for the same address are the same memory.
#ifdef __XC8
#include <cpic.h>
#endif
typedef union {
    struct { unsigned int LO : 4; unsigned int HI : 4; };
    struct { unsigned int B0 : 1; unsigned int B1 : 1; };
} regbits_t;
extern volatile unsigned char    R0       __at(0xC00);
extern volatile regbits_t        R0bits   __at(0xC00);
extern volatile unsigned short   R16      __at(0xC02);
extern volatile __uint24         R24      __at(0xC04);
extern volatile __bit            FLAG0    __at(0x6000);   /* 0xC00 * 8 + 0 */
extern volatile __bit            FLAG1    __at(0x6001);
extern volatile __bit            FLAG9    __at(0x6009);   /* byte 0xC01, bit 1 */
volatile unsigned char           R1       __at(0xC01);
volatile long res[10];

int main(void)
{
    __uint24 t;
    R0 = 0x00;
    R1 = 0x00;
    R0bits.HI = 7;           /* a bit-field through the structure placed at the same address */
    res[0] = R0bits.HI;
    R16 = 300;
    res[1] = R16;
    FLAG0 = 1;               /* bsf */
    res[2] = R0 & 1;
    FLAG0 = 0;               /* bcf */
    res[3] = R0 & 1;
    FLAG1 = 5;               /* any nonzero value is 1, as with _Bool */
    res[4] = (R0 >> 1) & 1;
    res[5] = FLAG1;
    R24 = 65537;
    res[6] = R24;
    t = R24;
    t += 4463;               /* a 24-bit sum: 65537 + 4463 = 70000 */
    R24 = t;
    res[7] = R24;
    FLAG9 = 1;
    res[8] = R1;
    res[9] = FLAG9 && !FLAG0;
    return 0;
}
