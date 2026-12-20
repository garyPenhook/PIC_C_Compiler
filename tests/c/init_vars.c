// results: fail:2 count:2 done:2
// expect: fail=0 count=8 done=1
// Single variables with initial values, copied from one table in program memory at start-up (PIC18): of 8, 16 and 32 bits,
// beside arrays, with zeros and 0xFF among them, uninitialised ones between them, and objects that are not to be written
// (`__at`, `__persistent`).
// no-oracle
#include <stdint.h>
#include "conf.h"

volatile uint16_t a = 1234, b = 2345, c = 3456, d = 4567, e = 5678, f = 6789;
volatile uint8_t g = 0x5A, h = 0xFF, i = 1, z1, z2;
volatile uint32_t j = 0x12345678, k = 0x00FF00AA, l = 0xFFFFFFFF;
volatile int16_t m = -2, n = 0x0100, o;
uint8_t arr[21] = { 0, 0, 3, 1, 4, 1, 5, 9, 2, 6, 5, 3, 5, 8, 9, 7 };
const uint8_t arr_c[21] = { 0, 0, 3, 1, 4, 1, 5, 9, 2, 6, 5, 3, 5, 8, 9, 7 };
uint8_t clear[40];
__persistent volatile uint8_t kept;
volatile uint8_t fixed[4] __at(0x180);
volatile uint16_t far_one = 0xBEEF;

int main(void)
{
    uint8_t x, bad = 0;
    CHECK(a == 1234 && b == 2345 && c == 3456 && d == 4567 && e == 5678 && f == 6789);
    CHECK(g == 0x5A && h == 0xFF && i == 1 && z1 == 0 && z2 == 0);
    CHECK(j == 0x12345678 && k == 0x00FF00AA && l == 0xFFFFFFFF);
    CHECK(m == -2 && n == 0x0100 && o == 0 && far_one == 0xBEEF);
    for (x = 0; x < sizeof arr; x++)
        bad |= arr[x] ^ arr_c[x];
    CHECK(bad == 0);
    for (x = 0; x < sizeof clear; x++)
        bad |= clear[x];
    CHECK(bad == 0);
    // RAM like any other afterwards
    a += b;
    l++;
    arr[2] += arr[20];
    CHECK(a == 3579 && l == 0 && arr[2] == 3);
    kept = 3;
    for (x = 0; x < 4; x++)
        fixed[x] = kept + x;
    CHECK(fixed[3] == 6 && b == 2345);
    done = 1;
    return 0;
}
