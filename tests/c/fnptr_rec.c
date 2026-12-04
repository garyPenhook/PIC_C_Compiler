// results: res:12/4
// expect: res[0]=120 res[1]=8 res[2]=6
// no-oracle
// Recursion through a function pointer: the dispatcher and the functions it reaches keep their frames on the software stack.
volatile long res[3];

static int (*self)(int);

static int fact(int n)
{
    if (n <= 1) return 1;
    return n * self(n - 1);
}

static int fib(int n)
{
    return n < 2 ? n : fib(n - 1) + fib(n - 2);
}

static int (*g)(int) = fib;

int main(void)
{
    self = fact;
    res[0] = self(5);
    res[1] = g(6);
    res[2] = fact(3);
    return 0;
}
