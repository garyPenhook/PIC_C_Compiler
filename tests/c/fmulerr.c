// results: bad:2 ran:2 first:8/4 over:2
// expect: bad=0 ran=3000 over=1
// no-oracle
// cycles: 100000000
// What rounding a product lost, which <math.h> gets from the PIC18's assembly, against the same worked in C: on ties,
// on a round up that carries, on exact and zero products, and on pseudo-random pairs.
#include <math.h>

volatile unsigned int bad, ran, over;
volatile unsigned long first[2];

static const unsigned long edge[][2] = {
    {0x3F800000UL, 0x3F800000UL}, {0x00000000UL, 0x3F800001UL}, {0x80000000UL, 0xC0490FDBUL},
    {0x3F800001UL, 0x3F800001UL}, {0x3FFFFFFFUL, 0x3FFFFFFFUL}, {0x3F800001UL, 0x3FC00000UL},
    {0x3F800003UL, 0x3FC00000UL}, {0xBF800001UL, 0x3FC00000UL}, {0x3F800001UL, 0xBF7FFFFFUL},
    {0x3FFFFFFEUL, 0x3F800001UL}, {0x3F801000UL, 0x3F801000UL}, {0x4B000001UL, 0x34000001UL},
    {0x3F317200UL, 0x3FB8AA3BUL}, {0x20000001UL, 0x20000001UL}, {0x5F7FFFFFUL, 0x3F000003UL},
};

static void one(unsigned long a, unsigned long b)
{
    float x = __m_f(a), y = __m_f(b), p, e, xh, xl, yh, yl, want;
    p = __m_twoprod(x, y, &e);
    xh = __m_f(a & 0xFFFFF000UL);
    xl = x - xh;
    yh = __m_f(b & 0xFFFFF000UL);
    yl = y - yh;
    want = ((xh * yh - p) + xh * yl + xl * yh) + xl * yl;
    ran++;
    /* either zero will do for an exact product */
    if (__m_u(e) != __m_u(want) && !(e == 0.0f && want == 0.0f)) {
        if (!bad) {
            first[0] = a;
            first[1] = b;
        }
        bad++;
    }
}

int main(void)
{
    unsigned long s = 1, a, b;
    unsigned int i;
    for (i = 0; i < sizeof edge / sizeof edge[0]; i++)
        one(edge[i][0], edge[i][1]);
    for (; i < 3000; i++) {
        s ^= s << 13;
        s ^= s >> 17;
        s ^= s << 5;
        /* exponents from -31 to 32: the C's partial products stay normal numbers */
        a = (s & 0x807FFFFFUL) | (unsigned long)(96 + (unsigned char)((s >> 8) & 63)) << 23;
        s ^= s << 13;
        s ^= s >> 17;
        s ^= s << 5;
        b = (s & 0x807FFFFFUL) | (unsigned long)(96 + (unsigned char)((s >> 8) & 63)) << 23;
        one(a, b);
    }
    {
        /* a product just below 2^128, which rounds up to the infinity: there is no error to give */
        volatile unsigned long big = 0x7F000001UL, two = 0x3FFFFFFEUL;
        float p, e;
        p = __m_twoprod(__m_f(big), __m_f(two), &e);
        over = __m_u(p) == 0x7F800000UL && __m_u(e) == 0;
    }
    return 0;
}
