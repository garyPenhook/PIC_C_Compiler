// results: res:40/8
// expect: res[0]=7 res[1]=5000000001 res[2]=3000000000 res[3]=12 res[4]=4294967296
// 64-bit values through pointers to const (generic pointers read data memory and program memory alike).
volatile long long res[5];
long long ram = 5000000001LL;
const long long K = 7;
const long long table[3] = { 11, 3000000000LL, 12 };

static long long get(const long long *p) { return *p; }
static long long sum2(const long long *p, int n) { long long s = 0; while (n--) s += *p++; return s; }

int main(void)
{
    res[0] = get(&K);
    res[1] = get(&ram);
    res[2] = table[1];
    res[3] = get(&table[2]);
    res[4] = sum2(table, 3) - 3000000000LL - 11 - 12 + (1ULL << 32);
    return 0;
}
