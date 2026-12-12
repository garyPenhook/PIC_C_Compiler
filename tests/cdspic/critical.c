// results: r:4/1
// expect: r[0]=0 r[1]=10 r[2]=0 r[3]=1
// no-oracle
// di_save() and ei_restore() on the dsPIC33: the enable comes back as it was, and sections nest.
#include <cpic.h>

volatile unsigned char r[4];

int main(void)
{
    unsigned char outer, inner;
    di();
    di_save(outer);
    ei_restore(outer);
    r[0] = INTCON2bits.GIE;
    ei();
    di_save(outer);
    r[1] = outer * 10 + INTCON2bits.GIE;
    di_save(inner);
    ei_restore(inner);
    r[2] = INTCON2bits.GIE;
    ei_restore(outer);
    r[3] = INTCON2bits.GIE;
    return 0;
}
