// results: r:6/1
// expect: r[0]=3 r[1]=3 r[2]=1 r[3]=7 r[4]=2 r[5]=10
// `__eeprom` objects read in loop conditions, after `&&`, in `?:` and by an interrupt-free recursion of statements: each
// read happens when the expression is evaluated, not once before it.
#include <xc.h>

__eeprom unsigned char n, sel = 1, total;
__eeprom unsigned char tab[3] = { 2, 3, 5 };

volatile unsigned char r[6];

int main(void)
{
    unsigned char i, k = 0;
    while (n < 3)
        n++;
    r[0] = n;
    do
        k++;
    while (--n);
    r[1] = k;
    r[2] = sel && n == 0;
    r[3] = sel ? 7 : tab[0];
    r[4] = sel && !n ? tab[0] : tab[1];
    for (i = 0; i < sizeof tab && tab[i] < 100; i++)
        total += tab[i];
    r[5] = total;
    return 0;
}
