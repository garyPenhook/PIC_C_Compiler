// results: ok:40/2 cnt:2/2
// no-oracle
// expect: ok[0]=1 ok[1]=1 ok[2]=1 ok[3]=1 ok[4]=1 ok[5]=1 ok[6]=1 ok[7]=1 ok[8]=1 ok[9]=1 ok[10]=1 ok[11]=1 ok[12]=1 cnt=20
// printf and sprintf with the length ll.
#include <limits.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>
volatile int ok[20];
volatile int cnt;
static char buf[64];
void putch(char c) { (void)c; }
static unsigned char k;
#define CHECK(want) (ok[k++] = strcmp(buf, want) == 0)

int main(void)
{
    long long a = 5000000000LL, neg = -123456789012LL, big = LLONG_MAX, small = LLONG_MIN;
    unsigned long long u = ULLONG_MAX;
    int64_t i = INT64_MIN;
    sprintf(buf, "%lld", a);              CHECK("5000000000");
    sprintf(buf, "%lld", neg);            CHECK("-123456789012");
    sprintf(buf, "%lld", big);            CHECK("9223372036854775807");
    sprintf(buf, "%lld", small);          CHECK("-9223372036854775808");
    sprintf(buf, "%llu", u);              CHECK("18446744073709551615");
    sprintf(buf, "%llx", u);              CHECK("ffffffffffffffff");
    sprintf(buf, "%llX", 0x123456789ABCDEFULL); CHECK("123456789ABCDEF");
    sprintf(buf, "%llo", 8ULL);           CHECK("10");
    sprintf(buf, "%20lld|", 42LL);        CHECK("                  42|");
    sprintf(buf, "%-6lld|%+lld", 7LL, 7LL); CHECK("7     |+7");
    sprintf(buf, "%lld %d %ld", 1LL, 2, 3L); CHECK("1 2 3");
    sprintf(buf, "%lld", (long long)7);   CHECK("7");
    sprintf(buf, "%lld", i);              CHECK("-9223372036854775808");
    cnt = sprintf(buf, "%lld", neg) + printf("%llu", 1234567ULL);  /* 13 + 7 */
    return 0;
}
