// results: res:24/4
// expect: res[0]=1 res[1]=1 res[2]=3 res[3]=3 res[4]=34 res[5]=5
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
    volatile unsigned char *p = &LATC;
    volatile unsigned char *t = &TRISC;
    *p = 0x01;
    res[0] = LATC;
    set(t, 0x03);
    res[1] = (TRISC == 3);
    res[2] = get(&TRISC);
    res[3] = *t;
    set(&LATA, 0x22);
    res[4] = LATA;
    res[5] = (&LATC - &LATA) + 3;      /* the registers are one byte apart: LATA, LATB, LATC */
    return 0;
}
