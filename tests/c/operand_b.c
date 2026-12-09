// results: r:16/4
// expect: r[0]=9000 r[1]=2997 r[2]=13333 r[3]=2
// The left operand of a 32-bit operation is an array element and the right one a sum: the right one is worked out
// first and goes to `__B` through `__A`, the left one then leaves `__B` alone.
volatile unsigned long r[4];
volatile unsigned char i = 2;
static unsigned int w[4] = {1000, 2000, 3000, 40000};

int main(void)
{
    r[0] = (unsigned long)w[i] * (unsigned long)(i + 1);
    r[1] = (unsigned long)w[i] - (unsigned long)(i + 1);
    r[2] = (unsigned long)w[i + 1] / (unsigned long)(i + 1);
    r[3] = (unsigned long)w[i + 1] % (unsigned long)(i + 5);
    return 0;
}
