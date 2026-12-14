// results: r:56/4
// expect: r[0]=4310656 r[1]=301908 r[2]=1099015 r[3]=27 r[4]=100101006 r[5]=2560 r[6]=768 r[7]=17 r[8]=4294967295 r[9]=510 r[10]=81150 r[11]=2793 r[12]=34152 r[13]=636
// Sums of bytes that a condition keeps in a byte are worked in a byte: index and multiply operand. Where the condition
// does not, or the variable has changed since, the sum stays an int (256 is 256, 0 - 1 is -1).
#include <stdint.h>

volatile uint32_t r[14];
volatile uint8_t top = 255, seven = 7, zero = 0, two = 2;

static uint8_t b[260];
static uint16_t w[40];

int main(void)
{
    uint8_t i, j, n, k;
    uint32_t s;
    uint16_t t;

    for (t = 0; t < 260; t++)
        b[t] = (uint8_t)(t * 7 + 3);

    /* i < n: i + 1 is a byte, up to the largest n */
    n = top;
    s = 0;
    for (i = 0; i < n; i++)
        s += (uint32_t)b[i] * (uint32_t)(i + 1);
    r[0] = s;

    /* i <= n: i + 1 reaches 256 */
    s = 0;
    i = 250;
    while (i <= n) {
        s += (uint32_t)b[i + 1] * (uint32_t)(i + 1);
        if (i == n)
            break;
        i++;
    }
    r[1] = s;

    /* n - 1 - i with i < n */
    n = seven;
    for (i = 0; i < 40; i++)
        w[i] = (uint16_t)(1000 + i);
    s = 0;
    for (i = 0; i < n; i++)
        s = s * 3 + w[n - 1 - i];
    r[2] = s;

    /* j > 0 && w[j - 1], then written: j - 1 after the step is another element, and -1 at the end */
    j = seven;
    s = 0;
    while (j > 0 && w[j - 1] > 1000) {
        w[j] = w[j - 1];
        j--;
        s += (uint32_t)(j - 1 + 2);
    }
    r[3] = s;
    r[4] = w[7] + (uint32_t)w[j] * 100000u;

    /* the variable changes inside the guard: the old bound no longer holds */
    n = top;
    i = 10;
    s = 0;
    if (i < 100) {
        i = n;
        s = (uint32_t)b[i + 2] * (uint32_t)(i + 1);
    }
    r[5] = s;

    /* a bound from the other side of || and from a negation */
    k = top;
    if (k >= 200 || b[k + 1] == 0)
        r[6] = (uint32_t)(k + 1) * 3u;
    if (!(k < 255))
        r[7] = b[k + 3];

    /* nothing bounds a subtraction from below */
    k = zero;
    if (k < 10)
        r[8] = (uint32_t)(k - 1);
    if (k != 0)
        r[9] = 1;
    else
        r[9] = (uint32_t)(k + 255) * 2u;

    /* a counted loop with a constant limit and a wider step */
    s = 0;
    for (i = 0; i < 63; i += 3)
        s += (uint32_t)b[i + 1] * (uint32_t)(i + 2);
    r[10] = s;

    /* a 16-bit product of two such sums */
    s = 0;
    for (i = two; i < 20; i++)
        s += (uint16_t)((i - 1) * (i + 3));
    r[11] = s;

    /* a loop that writes its bound */
    n = seven;
    s = 0;
    for (i = 0; i < n; i++) {
        s += (uint32_t)b[i + 1] * (uint32_t)(n - i);
        if (i == 3)
            n = top;
        if (i == 6)
            break;
    }
    r[12] = s;

    /* a continue before the step */
    s = 0;
    for (i = 0; i < seven; i++) {
        if (i & 1)
            continue;
        s += (uint32_t)b[i + 1] * (uint32_t)(i + 1);
    }
    r[13] = s;
    return 0;
}
