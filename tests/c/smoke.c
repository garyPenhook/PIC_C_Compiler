// results: r8:1 r16:2 r32:4
// expect: r8=135 r16=45 r32=73000
volatile unsigned char r8;
volatile int r16;
volatile long r32;

int add(int a, int b) { return a + b; }

int main(void)
{
    unsigned char i;
    r16 = 0;
    for (i = 0; i < 10; i++)
        r16 += i;
    r8 = (unsigned char)(r16 * 3);
    r32 = add(1000, 2000) + 70000L;
    return 0;
}
