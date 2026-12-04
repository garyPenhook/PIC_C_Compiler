// results: res:48/4
// no-oracle
// expect: res[0]=5 res[1]=7 res[2]=3 res[3]=9 res[4]=0 res[5]=1 res[6]=2 res[7]=40 res[8]=6 res[9]=200 res[10]=2 res[11]=4
// Floats through functions, compound assignment, arrays, structures, ++, ?: and conversions from unsigned types.
struct P { float x; int n; };
volatile float arr[3] = { 1.0f, 2.0f, 3.0f };
volatile long res[12];
volatile int i;
volatile unsigned char u8 = 200;
volatile unsigned long ul = 4000000000UL;
volatile float nan;

static float half(float v) { return v / 2.0f; }
static float add3(float a, float b, float c) { return a + b + c; }

int main(void)
{
    struct P p;
    float f = 1.5f;
    float z = 0.0f;
    p.x = 2.5f;
    p.n = 4;
    i = 3;
    i += 1.9f;                         /* 4.9 cut to 4 ... then +1.9 gives 4 */
    res[0] = i + 1;                    /* 5 */
    res[1] = (long)add3(arr[0], arr[1], arr[2] + 1.0f); /* 7 */
    res[2] = (long)(half(6.0f));       /* 3 */
    f += 1.0f; f *= 2.0f; f++;         /* 6, 6, 6 */
    res[3] = (long)(f + p.x + 0.5f);   /* 9 */
    nan = z / z;
    res[4] = nan == nan;               /* 0 */
    res[5] = nan != nan;               /* 1 */
    res[6] = (long)(i > 3 ? 2.0f : 1.0f); /* 2 */
    res[7] = (long)(p.x * 16.0f);      /* 40 */
    res[8] = (long)(ul > 0 ? (float)p.n + 2.0f : 0);  /* 6 */
    res[9] = (long)(float)u8;          /* 200 */
    res[10] = (long)(-z + 2);          /* 2 */
    res[11] = (unsigned char)(float)ul == 0 ? 4 : 5; /* 4000000000 as float is exact multiple of 256: low byte 0 -> 4 */
    return 0;
}
