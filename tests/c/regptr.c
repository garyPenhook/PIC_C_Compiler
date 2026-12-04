// results: res:24/4
// expect: res[0]=1 res[1]=1 res[2]=3 res[3]=3 res[4]=170 res[5]=4
// The address of a device register or of an object placed with __at: a pointer to it reads and writes the register.
#include <cpic.h>
volatile long res[6];

static void set(volatile unsigned char *r, unsigned char v)
{
    *r = v;
}

static unsigned char get(const volatile unsigned char *r)
{
    return *r;
}

int main(void)
{
    volatile unsigned char *p = &LATB;
    volatile unsigned char *t = &TRISB;
    *p = 0x01;
    res[0] = LATB;
    set(t, 0x03);
    res[1] = (TRISB == 3);
    res[2] = get(&TRISB);
    res[3] = *t;
    set(&LATC, 0xAA);
    res[4] = LATC;
    res[5] = (&LATB - &LATA) + 3;      /* the registers are one byte apart: LATB follows LATA */
    return 0;
}
