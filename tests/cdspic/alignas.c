// results: r:8/1
// expect: r[0]=0 r[1]=0 r[2]=0 r[3]=1 r[4]=1 r[5]=1
// `_Alignas(2)` puts an object of one byte on an even address on the dsPIC33, for a global, a static and a local; the
// bytes between them are not padded to it.
#include <stdalign.h>
volatile unsigned char r[8];
unsigned char a;
alignas(2) volatile unsigned char b;
unsigned char c;
alignas(unsigned) unsigned char d;
int main(void)
{
    static alignas(2) unsigned char s;
    unsigned char p;
    alignas(2) unsigned char q;
    r[0] = (unsigned)&b & 1;
    r[1] = (unsigned)&d & 1;
    r[2] = (unsigned)&s & 1;
    r[3] = (unsigned)&q != (unsigned)&p;
    r[4] = alignof(unsigned char) == 1;
    r[5] = alignof(long) == 2;
    a = c = p = 0;
    return 0;
}
