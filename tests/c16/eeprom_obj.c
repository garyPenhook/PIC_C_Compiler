// results: r:18/1
// expect: r[0]=65 r[1]=57 r[2]=0 r[3]=210 r[4]=4 r[5]=208 r[6]=7 r[7]=160 r[8]=134 r[9]=1 r[10]=25 r[11]=9 r[12]=31 r[13]=6 r[14]=5 r[15]=1 r[16]=44 r[17]=1
// XC8's `__eeprom` objects: initial values, scalars of one, two and four bytes and `float`, arrays by constant and
// variable index, members, assignment, compound assignment, `++`, a static local.
#include <xc.h>

__eeprom char number[10] = "A93213";
__eeprom int last[3];
__eeprom long total = 100000L;
__eeprom float scale = 2.5f;
__eeprom struct { unsigned char a; unsigned int b; } cfg = { 9, 30 };
__eeprom unsigned char hits;

volatile unsigned char r[18];
volatile unsigned char i = 2;

static unsigned char visits(void)
{
    static __eeprom unsigned char n = 3;
    return ++n;
}

int main(void)
{
    unsigned int u;
    r[0] = number[0];
    r[1] = number[i - 1];               // '9'
    r[2] = number[9];
    last[i] = 1234;
    u = last[2];
    r[3] = u & 0xFF;
    r[4] = u >> 8;
    last[0] = last[i] + 766;            // 2000 = 0x07D0
    r[5] = last[0] & 0xFF;
    r[6] = last[0] >> 8;
    total += 0;
    r[7] = (unsigned char)total;
    r[8] = (unsigned char)(total >> 8);
    r[9] = (unsigned char)(total >> 16);
    r[10] = (unsigned char)(scale * 10.0f);
    r[11] = cfg.a;
    cfg.b++;
    r[12] = cfg.b;
    visits();
    visits();
    r[13] = visits();                   // 6
    hits = 4;
    r[14] = ++hits;
    r[15] = hits++ == 5;
    hits *= 7;                          // 6 * 7 = 42
    hits += i;
    r[16] = hits;
    number[i] = 'z';
    r[17] = number[2] == 'z';
    return 0;
}
