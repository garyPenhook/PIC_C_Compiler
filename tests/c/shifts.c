// results: res:64
// Shifts by constant and variable counts inside the width (C99 6.5.7).
volatile long res[16];
volatile unsigned char u8 = 0x96;
volatile signed char s8 = -90;
volatile unsigned int u16 = 0xA5C3u;
volatile int i16 = -12345;
volatile unsigned long u32 = 0xDEADBEEFUL;
volatile long i32 = -1000000L;
volatile unsigned char n1 = 1, n3 = 3, n7 = 7, n9 = 9, n15 = 15, n20 = 20;

int main(void)
{
    res[0] = u8 << 1;          /* int: 300 */
    res[1] = (unsigned char)(u8 << 1);
    res[2] = u8 >> 4;
    res[3] = s8 >> 2;          /* arithmetic: -23 */
    res[4] = u16 >> 8;
    res[5] = u16 << 4;         /* unsigned int: 0x5C30 */
    res[6] = i16 >> 3;
    res[7] = u32 >> 16;
    res[8] = u32 << 8;
    res[9] = i32 >> 10;
    res[10] = u8 >> n3;
    res[11] = u16 << n3;
    res[12] = i16 >> n9;
    res[13] = u32 >> n20;
    res[14] = i32 >> n15;
    res[15] = (1 << n7) + (1L << n20) + (u8 << n1);
    return 0;
}
