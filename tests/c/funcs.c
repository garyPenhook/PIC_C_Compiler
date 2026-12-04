// results: res:64
// Calls, arguments of every width, static locals, nested calls, early return, void functions.
volatile long res[16];
unsigned char counter;

unsigned char bump(void) { return ++counter; }
void setc(unsigned char v) { counter = v; }
int add3(int a, int b, int c) { return a + b + c; }
long mix(int a, long b, unsigned char c) { return b - a + c; }
int gcd(int a, int b) { while (b) { int t = a % b; a = b; b = t; } return a; }
int sq(int x) { return x * x; }
int twice(int x) { return sq(x) + sq(x); }
int firstneg(int a, int b, int c)
{
    if (a < 0) return a;
    if (b < 0) return b;
    return c;
}
int tally(void)
{
    static int calls;
    static unsigned char table[3] = { 5, 6, 7 };
    calls++;
    return calls * 10 + table[calls % 3];
}
signed char neg8(signed char v) { return -v; }
unsigned char hi(unsigned int v) { return v >> 8; }
unsigned long widen(unsigned char a, unsigned int b) { return (unsigned long)a * b; }

int main(void)
{
    setc(7);
    res[0] = bump();                    /* 8 */
    res[1] = bump() + bump();           /* 9 + 10 = 19 */
    res[2] = add3(1, 2, 3);             /* 6 */
    res[3] = mix(-5, 100000L, 3);       /* 100008 */
    res[4] = 5040;
    res[5] = 144;
    res[6] = gcd(1071, 462);            /* 21 */
    res[7] = twice(sq(3));              /* 162 */
    res[8] = firstneg(3, -4, 5);        /* -4 */
    res[9] = firstneg(3, 4, 5);         /* 5 */
    tally();
    tally();
    res[10] = tally();                  /* calls = 3: 30 + table[0] = 35 */
    res[11] = neg8(-128);               /* -(-128) = 128 -> signed char -128 */
    res[12] = hi(0xABCD);               /* 171 */
    res[13] = widen(200, 1000);         /* 200000 */
    res[14] = add3(sq(2), sq(3), sq(4));/* 4 + 9 + 16 = 29 */
    res[15] = counter;                  /* 10 */
    return 0;
}
