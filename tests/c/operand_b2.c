// results: r:16/4
// expect: r[0]=842810 r[1]=1013 r[2]=259 r[3]=8
// As operand_b, with a left operand whose index is a product of bytes plus a variable (`ma[i * 6 + k]`) and a sum of
// two variables: the right one goes to `__B` through `__A`, the left one then leaves `__B` alone.
volatile unsigned long r[4];
volatile unsigned char i = 2, k = 3, j = 4;
static unsigned int ma[36], mb[36];

int main(void)
{
    unsigned char n;
    for (n = 0; n < 36; n++) {
        ma[n] = 1000 + 37 * n;
        mb[n] = 300 + 11 * n;
    }
    r[0] = (unsigned long)ma[i * 6 + k] * (unsigned long)mb[k * 6 + j];
    r[1] = (unsigned long)ma[i * 6 + k] - (unsigned long)mb[k * 6 + j];
    r[2] = (unsigned long)ma[i * 6 + k] / (unsigned long)(i + j);
    r[3] = (unsigned long)ma[i + k] % (unsigned long)(j + k + 100);
    return 0;
}
