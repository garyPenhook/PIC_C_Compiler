// no-oracle: the oracle is built with -std=c99, which has no u and U literals
// results: res:64/2
// expect: res[0]=97 res[1]=233 res[2]=1 res[3]=4 res[4]=2 res[5]=4 res[6]=8 res[7]=12 res[8]=3 res[9]=98 res[10]=233 res[11]=8364 res[12]=1 res[13]=3 res[14]=225 res[15]=0 res[16]=3 res[17]=233 res[18]=1 res[19]=7 res[20]=65 res[21]=55357 res[22]=56832 res[23]=1 res[24]=0 res[25]=4
#include <stddef.h>

static const long wl[] = L"ab\x20AC";           // wchar_t is long
static const unsigned int u16[] = u"aé\U0001F600";
static const unsigned long u32[] = U"aé\U0001F600";
static unsigned long ram32[6] = U"hey";
static unsigned int ram16[] = u"xy";
static wchar_t wa[] = L"abc";
static const wchar_t *wp = L"\x41\x42";

static int wlen(const wchar_t *s)
{
    int n = 0;
    while (s[n]) n++;
    return n;
}

volatile int res[32];

int main(void)
{
    volatile int in = 1;
    const unsigned int *q = u"\xFFFF";
    res[0] = L'a';
    res[1] = L'\u00e9';
    res[2] = u'\xFFFF' == 65535;
    res[3] = sizeof(L'a');
    res[4] = sizeof(u'a');
    res[5] = sizeof(U'a');
    res[6] = sizeof(u"abc");                                // 4 units of 2 bytes
    res[7] = sizeof(L"ab");                                 // 3 units of 4 bytes
    res[8] = wlen(L"abc");
    res[9] = wl[1];
    res[10] = u16[1];
    res[11] = wl[2];
    res[12] = u16[2] == 0xD83D && u16[3] == 0xDE00;         // U+1F600 is a surrogate pair in UTF-16
    res[13] = wlen(wa);
    res[14] = ram32[0] + ram32[2];                          // 'h' + 'y'
    res[15] = ram32[5];                                     // the rest of the array is zero
    res[16] = sizeof(ram16) / sizeof(ram16[0]);
    res[17] = u32[1];
    res[18] = u32[2] >> 16;
    res[19] = wlen(L"ab" "cd" L"efg");                      // a narrow literal next to a wide one joins it
    res[20] = wp[0] + in - 1;
    res[21] = u16[2];
    res[22] = u16[3];
    res[23] = u32[2] == 0x1F600UL;
    res[24] = q[1];
    res[25] = sizeof(u32) / sizeof(u32[0]);
    return 0;
}
