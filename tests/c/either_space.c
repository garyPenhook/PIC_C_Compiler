// results: sum1:2 sum2:2 null1:1 same:1 len:1 word:2 isr_sum:2 done:1
// expect: sum1=275 sum2=538 null1=21 same=3 len=7 word=13330 isr_sum=345 done=1
// Pointers to const that take addresses of both memories in one program: read, stepped, tested for null and compared; and tables
// indexed at each place, with the table of 200 bytes as likely as any to lie across a 256-byte page.
#include <stdint.h>
#include <string.h>

volatile uint16_t sum1, sum2, word, isr_sum;
volatile uint8_t null1, same, len, done;
volatile uint8_t zero;

static const uint8_t rom[5] = {1, 2, 3, 4, 5};
static const uint8_t more[4] = {0x10, 0x20, 0x30, 0x40};
static const uint8_t big[200] = {[0] = 1, [1] = 2, [99] = 50, [198] = 3, [199] = 0xFA};
static const uint16_t words[3] = {0x1111, 0x3412, 0x2222};
static uint8_t ram[5] = {10, 20, 30, 40, 50};
static const uint8_t *kept;

static uint16_t add(const uint8_t *p, uint8_t n)
{
    uint16_t s = 0;
    if (!p)
        return 0x100;
    while (n--)
        s += *p++;
    return s;
}
static uint8_t count(const char *s)
{
    uint8_t n = 0;
    while (*s++)
        n++;
    return n;
}
static uint8_t eq(const uint8_t *a, const uint8_t *b) { return a == b; }
static uint8_t none(const uint8_t *p) { return p == 0; }
static uint16_t pick(const uint16_t *p, uint8_t i) { return p[i]; }

int main(void)
{
    char text[4] = "abc";
    uint16_t two[2] = {7, 8};
    uint8_t i;

    sum1 = add(rom, 5) + add(ram + zero, 1) - 6 + add(0, 3);        /* 15 + 10 - 6 + 256 */
    kept = zero ? rom : ram;
    sum2 = add(kept, 5) + add(more, 4) + add(zero ? ram : rom, 5) * 15;     /* 150 + 160 + 225 = 535 */
    sum2 += kept[0] - 7;                                            /* 538 */
    null1 = none(0) | none(rom) << 1 | (!none(ram)) << 2 | (kept ? 1 : 0) << 4;
    same = eq(rom, rom) | (eq(ram, kept) << 1) | (eq(rom, ram) << 2);
    len = count("four") + count(text);
    word = pick(words, 1) + pick(two, 0) - 7;
    for (i = 0; i < 200; i++)
        isr_sum += big[(uint8_t)(i + zero)];                        /* 1 + 2 + 50 + 3 + 250 = 306 */
    isr_sum += big[(uint8_t)(99 + zero)] - 11;                 /* + 39 = 345 */
    done = 1;
    return 0;
}
