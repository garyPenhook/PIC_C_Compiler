// results: r_lo:2 r_hi:2
// expect: r_lo=0 r_hi=65534
// Negating a long just read from a table of more than 64 entries needs W = 0 for the carries. The step that turns the
// upper byte of the table pointer into a clear must not take that zero away.
volatile unsigned int r_lo, r_hi;
volatile unsigned int in = 201;
static const long tab[256] = { [200] = 0x00020000L };

int main(void)
{
    unsigned int k = in;
    long z = -tab[--k];
    r_lo = (unsigned int)z;
    r_hi = (unsigned int)(z >> 16);
    return 0;
}
