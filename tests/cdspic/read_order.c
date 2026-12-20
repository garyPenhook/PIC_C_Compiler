// results: a:1 b:1
// expect: a=9 b=9
// The operands of an operator are read from left to right when both go through pointers to volatile data
// (`operands_through_pointers_are_read_left_first` in `tests/dspic.rs` looks at the order in the code of `mixed`).
// no-oracle
#include <stdint.h>
volatile uint8_t x = 6, y = 5;
volatile uint8_t a, b;
uint8_t mixed(volatile uint8_t *l, volatile uint8_t *r, uint8_t k) { return (uint8_t)(*l ^ (uint8_t)(*r * k)); }
int main(void)
{
    a = mixed(&x, &y, 3); // 6 ^ 15
    b = mixed(&y, &x, 2); // 5 ^ 12
    return 0;
}
