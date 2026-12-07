// results: r_direct:2 r_chain:2
// expect: r_direct=22 r_chain=42
// `identity` hands its parameter back, so the optimiser makes the parameter the result. `outer` ends in a call, which
// makes the dead-store pass run again afterwards: it must not take the parameter for unread and drop the argument.
volatile int r_direct, r_chain;
volatile int in = 21;

int identity(int p) { return p; }
int twice(int x) { int y; y = x + x; return y; }
int outer(int x) { return twice(x); }

int main(void)
{
    r_chain = outer(in);
    r_direct = identity(in + 1);
    return 0;
}
