// results: res:96
// Side effects inside expressions: ++ -- op= , ?: && || and assignment as a value (C99 6.5, sequence points 6.5p2).
volatile long res[24];
int g;
unsigned char hits;
int touch(int v) { hits++; return v; }
int setg(int v) { g = v; return v; }

int main(void)
{
    int a, b, c;
    unsigned char u;

    a = 5;
    res[0] = a++;                    /* 5 */
    res[1] = a;                      /* 6 */
    res[2] = ++a;                    /* 7 */
    res[3] = a--;                    /* 7 */
    res[4] = --a;                    /* 5 */
    a = b = c = 9;
    res[5] = a + b + c;              /* 27 */
    res[6] = (a = 4) + 1;            /* 5 */
    res[7] = a;                      /* 4 */
    a = 10;
    a += 5;
    a -= 3;
    a *= 2;
    a /= 4;
    a %= 4;
    res[8] = a;                      /* ((10+5-3)*2/4)%4 = 6 % 4 = 2 */
    a = 0x0F;
    a &= 0x3C;
    a |= 0x81;
    a ^= 0xFF;
    a <<= 2;
    a >>= 1;
    res[9] = a;                      /* 0x0C|0x81=0x8D ^0xFF=0x72 <<2=0x1C8 >>1=0xE4 = 228 */
    u = 250;
    u += 10;
    res[10] = u;                     /* 4 */
    u = 3;
    res[11] = u++;                   /* 3 */
    hits = 0;
    res[12] = touch(0) && touch(1);  /* 0, short-circuits: 1 hit */
    res[13] = hits;                  /* 1 */
    res[14] = touch(1) || touch(2);  /* 1, 1 more hit */
    res[15] = hits;                  /* 2 */
    res[16] = touch(1) && setg(3);   /* 1 */
    res[17] = g;                     /* 3 */
    g = 0;
    res[18] = touch(0) && setg(3);   /* 0: setg is not called */
    res[19] = g;                     /* 0 */
    a = 7;
    res[20] = a > 5 ? a * 2 : a / 2; /* 14 */
    res[21] = (a++, a * 10);         /* comma: a is 8 -> 80 */
    b = 3;
    res[22] = (b > 2 ? touch(100) : touch(200)) + (b < 2 ? 1000 : 1);  /* 101 */
    res[23] = hits;                  /* 4: only the chosen arm ran */
    return 0;
}
