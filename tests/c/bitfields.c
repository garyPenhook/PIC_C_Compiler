// results: res:96/4
// expect: res[0]=1 res[1]=5 res[2]=3 res[3]=1 res[4]=1 res[5]=5 res[6]=2 res[7]=3 res[8]=45 res[9]=1 res[10]=6 res[11]=4 res[12]=3 res[13]=2 res[14]=5 res[15]=11 res[16]=3 res[17]=6 res[18]=1 res[19]=85 res[20]=1 res[21]=2 res[22]=41 res[23]=2
// Bit-fields (XC8): taken from the low bit of a byte upwards, never across a byte, unsigned only; read, assign, compound
// assign, ++ and --, through pointers and array elements, inside unions with a byte, neighbours left alone.
struct flags {
    unsigned on : 1;
    unsigned mode : 3;
    unsigned : 2;
    unsigned hi : 2;
    unsigned wide : 6;
    unsigned lo : 5;
    unsigned : 0;
    unsigned char whole;
    unsigned full : 8;
    _Bool b : 1;
};
union reg {
    unsigned char byte;
    struct { unsigned b0 : 1; unsigned b1 : 1; unsigned mid : 4; unsigned top : 2; };
};
volatile long res[24];
struct flags g;
union reg r;
struct flags arr[2];

static void setmode(struct flags *p, unsigned char v)
{
    p->mode = v;
}

static unsigned char getwide(const struct flags *p)
{
    return p->wide;
}

int main(void)
{
    struct flags f;
    struct flags *p = &arr[1];
    unsigned char i;
    int x;

    g.on = 1;
    g.mode = 5;
    g.hi = 3;
    g.wide = 0x2D;
    res[0] = g.on;
    res[1] = g.mode;
    res[2] = g.hi;
    g.mode = 2;
    res[3] = g.on;
    res[4] = g.hi == 3;
    res[5] = sizeof(struct flags) - 1;
    r.byte = 0;
    r.b1 = 1;
    r.top = 2;
    res[6] = r.byte >> 6;
    res[7] = r.byte & 3 ? 3 : 0;
    res[8] = g.wide;
    r.byte = 0xFF;
    r.mid = 0;
    res[9] = r.b0 & r.b1 & (r.byte == 0xC3);
    f.mode = 0;
    f.mode += 3;
    f.mode |= 4;
    f.mode &= 6;
    res[10] = f.mode;
    f.lo = 30;
    f.lo++;
    x = f.lo++;                                       // 31 wraps to 0 in 5 bits
    res[11] = f.lo + 4;
    f.hi = 0;
    f.hi--;
    res[12] = f.hi;
    x = (f.hi = 2);
    res[13] = x;
    setmode(&f, 5);
    res[14] = f.mode;
    p->wide = 11;
    p->on = 1;
    arr[1].hi = 1;
    res[15] = getwide(&arr[1]);
    for (i = 0; i < 4; i++)
        arr[0].mode = i;
    res[16] = arr[0].mode;
    f.b = 1;
    f.b = f.b + 1;                                    // _Bool: 2 becomes 1
    res[17] = 6 * f.b;
    f.full = 0x80;
    f.full >>= 7;
    res[18] = f.full;
    f.on = 1;
    f.on = 0;
    f.hi = 1;
    f.on = f.hi;
    f.mode = 2;
    res[19] = (f.on << 0) | (f.mode << 1) | (f.hi << 6) | 0x10 | 0;
    if (f.b)
        res[20] = 1;
    if (!g.on)
        res[20] = 9;
    res[21] = g.on ? g.mode : 7;
    for (i = 0; i < 2; i++) {
        arr[i].lo = i + 20;
        arr[i].on = 1;
    }
    res[22] = arr[0].lo + arr[1].lo;
    res[23] = arr[0].on + arr[1].on;
    return 0;
}
