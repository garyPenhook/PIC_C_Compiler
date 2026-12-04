// results: r1:1 r2:1 r3:1 r4:1 r5:1 done:1
// expect: r1=0 r2=4 r3=4 r4=0 r5=4 done=1
// A `__bit` takes the lowest bit of an integer assigned to it (XC8 DS-50002737L 5.3.2.1), unlike `_Bool`, which takes
// whether the value is zero: 0x54 clears the bit and 0x55 sets it.
volatile unsigned char reg __at(0x60);
extern volatile __bit bv __at(0x60 * 8 + 2);
volatile int data = 0x54;
volatile long big = 0x10001L;
volatile unsigned char r1, r2, r3, r4, r5, done;

int main(void)
{
    reg = 0xFF;
    bv = data;
    r1 = reg & 4;
    bv = 0x55;
    r2 = reg & 4;
    bv = big;
    r3 = reg & 4;
    bv = (unsigned char)2;
    r4 = reg & 4;
    bv = (_Bool)2;
    r5 = reg & 4;
    done = 1;
    return 0;
}
