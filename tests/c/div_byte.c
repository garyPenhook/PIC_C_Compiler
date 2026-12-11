// results: res:32/2
// expect: res[0]=538 res[1]=53884 res[2]=16691 res[3]=41874 res[4]=37964 res[5]=59009 res[6]=59264 res[7]=0 res[8]=1 res[9]=30464 res[10]=61254 res[11]=4696 res[12]=46972 res[13]=27100 res[14]=39560 res[15]=42870
// A byte divided by a constant: on `int` (the promotion), on `unsigned`, and on `long`, for every value of the byte. The
// quotient and the remainder are made on bytes; the sums over all 256 values show a wrong one.
#include <stdint.h>
volatile unsigned int res[16];
volatile unsigned char a;

#define SWEEP(slot, EXPR) do { unsigned int s_ = 0; unsigned int i_; \
    for (i_ = 0; i_ < 256; i_++) { a = (unsigned char)i_; s_ = s_ * 5 + (unsigned int)(EXPR); } res[slot] = s_; } while (0)

int main(void)
{
    SWEEP(0, a / 10);
    SWEEP(1, a % 10);
    SWEEP(2, a / 3);
    SWEEP(3, a % 7);
    SWEEP(4, a / 100);
    SWEEP(5, a % 255);
    SWEEP(6, a / 1);
    SWEEP(7, a % 1);
    SWEEP(8, a / 255);
    SWEEP(9, a % 128 + a / 128);
    SWEEP(10, (uint16_t)a / 6 + (uint16_t)a % 6);
    SWEEP(11, (uint32_t)a / 11 + (uint32_t)a % 11);
    SWEEP(12, (a % 10) - 5);            /* signed: the remainder is non-negative, the difference may not be */
    SWEEP(13, (int)a / 13 - (int)a % 13);
    SWEEP(14, a / 200 + a % 200);
    SWEEP(15, (long)a % 9);
    return 0;
}
