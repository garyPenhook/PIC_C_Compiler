// results: r0:4 r1:4 done:1
// expect: r0=120 r1=20 done=1
// no-oracle
// Float arithmetic inside a recursion: on the PIC16 the scratch bytes of the float routines and the software stack's
// pointer share the 16 bytes of common RAM. The vendor compiler refuses recursion.
volatile float x = 3.0f;
volatile long r0, r1;
volatile unsigned char done;

float f(unsigned char k) { if (!k) return x; return f(k - 1) * x + x; }
float sum(unsigned char k) { if (!k) return x - 1.0f; return sum(k - 1) + x + x; }

int main(void)
{
    r0 = (long)f(3);
    r1 = (long)sum(3);
    done = 1;
    return 0;
}
