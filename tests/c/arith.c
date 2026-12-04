// results: res:120
// Integer promotions, the usual arithmetic conversions, wrapping, division, bit operations (C99 6.3.1, 6.5).
volatile long res[30];
volatile unsigned char u8a = 200, u8b = 100;
volatile signed char s8a = -100, s8b = 50;
volatile unsigned int u16a = 60000u, u16b = 10000u;
volatile int i16a = -20000, i16b = 7;
volatile long l32a = 100000L, l32b = 3L;
volatile unsigned long ul32 = 4000000000UL;

int main(void)
{
    res[0] = u8a + u8b;                    /* 300: promoted to int */
    res[1] = (unsigned char)(u8a + u8b);   /* 44 */
    res[2] = s8a * s8b;                    /* -5000 */
    res[3] = u16a + u16b;                  /* unsigned int wraps: 4464 */
    res[4] = u8a - u8b * 3;                /* -100 */
    res[5] = -1 < 1u;                      /* 0: -1 becomes 65535u */
    res[6] = (char)-1 > 0;                 /* 1: plain char is unsigned */
    res[7] = l32a / l32b;                  /* 33333 */
    res[8] = l32a % l32b;                  /* 1 */
    res[9] = i16a / i16b;                  /* -2857 */
    res[10] = i16a % i16b;                 /* -1 */
    res[11] = -i16a;                       /* 20000 */
    res[12] = ~u8a;                        /* -201: ~ on the promoted int */
    res[13] = (unsigned char)~u8a;         /* 55 */
    res[14] = u8a & 0x0F | 0x30 ^ 0x11;    /* precedence: (200&15) | (0x30^0x11) = 8|0x21 = 41 */
    res[15] = !u8a;                        /* 0 */
    res[16] = !(u8a - 200);                /* 1 */
    res[17] = u8a && u8b;                  /* 1 */
    res[18] = 0 || u8b - 100;              /* 0 */
    res[19] = ul32 / 7;                    /* 571428571 */
    res[20] = ul32 > 3000000000UL;         /* 1 */
    res[21] = (long)ul32;                  /* -294967296 */
    res[22] = s8a < u8a;                   /* 1: both promote to int */
    res[23] = (unsigned char)s8a;          /* 156 */
    res[24] = (signed char)u8a;            /* -56 */
    res[25] = (int)l32a;                   /* 100000 mod 65536 = 34464 -> -31072 */
    res[26] = u16a > i16a;                 /* 1: i16a converts to unsigned: 45536 */
    res[27] = 7 / 2 * 2 + 7 % 2;           /* 7 */
    res[28] = -7 / 2;                      /* -3 */
    res[29] = -7 % 3;                      /* -1 */
    return 0;
}
