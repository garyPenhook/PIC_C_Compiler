// results: r:14/1
// expect: r[0]=0 r[1]=1 r[2]=0 r[3]=1 r[4]=0 r[5]=1 r[6]=2 r[7]=1 r[8]=1 r[9]=0 r[10]=1 r[11]=7 r[12]=9 r[13]=5
// XC8's `__bit` variables (file scope, static local, returned by a function, volatile, more than eight of them), the
// `__rom` and `__ram` pointer-target qualifiers, and `_delay`.
#include <xc.h>

volatile unsigned char r[14];
volatile unsigned char sel = 0x54;

__bit a, b, c, d, e, f, g, h, i1;      // nine: more than one byte holds
static __bit mine;
volatile __bit flag;

static const char text[] = "xy79";
static char ram[] = "5";
const char __rom *pr;
const char __ram *pm;

static __bit odd(unsigned char v) { return v; }

static unsigned char count(void)
{
    static __bit on;
    static unsigned char n;
    on = !on;
    if (on)
        n++;
    return n;
}

int main(void)
{
    r[0] = a;               // cleared at start-up
    b = sel | 1;            // only the lowest bit is kept
    r[1] = b;
    c = sel;
    r[2] = c;
    d = 1; e = 1; e = !e; f = d & b; g = d ^ b; h = 1; i1 = 1;
    r[3] = f && h && i1;
    r[4] = e || g;
    r[5] = odd(7);
    r[6] = odd(2) + odd(1) + odd(3);
    mine = 1;
    flag = mine;
    r[7] = flag;
    flag ^= 1;
    r[8] = !flag;
    r[9] = a;               // its neighbours were written, not it
    if (b && !c)
        r[10] = 1;
    pr = text;
    pm = ram;
    _delay(10);
    r[11] = pr[2] - '0';
    r[12] = pr[3] - '0';
    r[13] = pm[0] - '0';
    count(); count(); count();
    return 0;
}
