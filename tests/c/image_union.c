// results: r1:2 r2:2 r3:1 r4:1 done:1
// expect: r1=60932 r2=41480 r3=230 r4=121 done=1
// A later initialiser of a union replaces an earlier one of another member (C99 6.7.8p19), also when the first is the address of
// something in program memory and the rest is copied from a table at start-up.
#include <stdint.h>

union u { const char *p; uint8_t v[40]; };
struct s { uint8_t head[12]; union u w; const char *last; };
union u w = { .p = "abc", .v = { 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 21, 22, 23, 24, 25, 26, 27, 28, 29, 30, 31, 32, 33, 34, 35, 36, 37, 38, 39, 40 } };
struct s z = { { 9, 8, 7, 6, 5, 4, 3, 2, 1, 2, 3, 4 }, { .p = "de", .v = { 50, 51, 52, 53, 54, 55, 56, 57, 58, 59, 60, 61, 62, 63, 64, 65 } }, "xyz" };
volatile uint16_t r1, r2;
volatile uint8_t r3, r4, done;

int main(void)
{
    uint8_t i;
    for (i = 0; i < 40; i++) r1 = (uint16_t)(r1 * 3U + w.v[i]);
    for (i = 0; i < 40; i++) r2 = (uint16_t)(r2 * 3U + z.w.v[i]);
    for (i = 0; i < 12; i++) r3 = (uint8_t)(r3 * 3U + z.head[i]);
    r4 = (uint8_t)z.last[1];
    done = 1;
    return 0;
}
