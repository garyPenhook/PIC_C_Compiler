// results: res:64/8
// no-oracle
// expect: res[0]=3628800 res[1]=377 res[2]=2432902008176640000 res[3]=55 res[4]=100
// Recursive functions that take and return 64-bit values (the result is copied out of a global when a call is in a cycle).
volatile long long res[8];

static long long fact(long long n) { return n <= 1 ? 1 : n * fact(n - 1); }
static long long fib(long long n) { return n < 2 ? n : fib(n - 1) + fib(n - 2); }
static long long sum(long long n, long long acc) { return n == 0 ? acc : sum(n - 1, acc + n); }
static long long even_odd(long long n);
static long long odd(long long n) { return n == 0 ? 0 : even_odd(n - 1); }
static long long even_odd(long long n) { return n == 0 ? 1 : odd(n - 1); }

int main(void)
{
    res[0] = fact(10);
    res[1] = fib(14);
    res[2] = fact(20);
    res[3] = sum(10, 0);
    res[4] = even_odd(6) * 100 + even_odd(5);
    return 0;
}
