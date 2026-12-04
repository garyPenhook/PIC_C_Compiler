// results: r:12/4
// expect: r[0]=-932928928 r[1]=1056964608 r[2]=1095237632
// no-oracle
// A float result and a later callee's parameter share RAM. Carrying the result past a write of that parameter reads the
// wrong value. The expected bit patterns are what a host IEEE single-precision build of the same functions gives.
volatile unsigned long r[3];
static float f0(float a, float b) { return a + 7.0f * b; }
static float f1(float a, float b) { return f0(a - 1.5f, b) + b - b; }
static float f3(float a, float b) { return a * 7.0f * b; }
int main(void)
{
    float x = 2.0f, y = 0.5f, z = 3.0f;
    int k;
    for (k = 0; k < 7; k++) {
        if (k & 1)
            z = f1(y, 2.0f) - y;
        if (k & 1)
            x = 0.5f - f3(x, 7.0f);
    }
    r[0] = *(unsigned long *)&x;
    r[1] = *(unsigned long *)&y;
    r[2] = *(unsigned long *)&z;
    return 0;
}
