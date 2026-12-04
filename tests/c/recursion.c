// results: r0:4 r1:4 r2:4 r3:4 r4:4 r5:4 r6:4 r7:4 done:1
// expect: r0=5040 r1=144 r2=210 r3=9 r4=11 r5=175 r6=200 r7=1 done=1
// no-oracle
// Recursive routines keep their frames (ADR 0004) and their return addresses (ADR 0008) on the software stack, so a recursion may
// go deeper than the 31 levels of the hardware stack (r6, r7). The vendor compiler refuses recursion.
volatile long r0, r1, r2, r3, r4, r5, r6, r7;
volatile unsigned char done;

unsigned int fact(unsigned int n) { return n <= 1 ? 1 : n * fact(n - 1); }
int fib(int n) { if (n < 2) return n; return fib(n - 1) + fib(n - 2); }
unsigned int sumto(unsigned char n) { unsigned int r = n; if (n) r += sumto(n - 1); return r; }
int ack(int m, int n)
{
    if (m == 0) return n + 1;
    if (n == 0) return ack(m - 1, 1);
    return ack(m - 1, ack(m, n - 1));
}
int even(int n);
int odd(int n) { return n == 0 ? 0 : even(n - 1); }
int even(int n) { return n == 0 ? 1 : odd(n - 1); }
unsigned int depth(unsigned int n) { return n ? 1 + depth(n - 1) : 0; }

int main(void)
{
    r0 = fact(7);
    r1 = fib(12);
    r2 = sumto(20);
    r3 = ack(2, 3);
    r4 = even(10) * 10 + odd(7);
    r5 = fib(10) + fact(5);
    r6 = depth(200);
    r7 = even(150);
    done = 1;
    return 0;
}
