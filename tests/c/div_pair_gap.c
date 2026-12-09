// results: d:6/1 r:6/1 q:8/2
// expect: d[0]=51 d[1]=53 d[2]=54 d[3]=0 d[4]=0 d[5]=0 r[0]=6 r[1]=7 r[2]=4 r[3]=5 r[4]=3 r[5]=9
// expect: q[0]=3 q[1]=1234 q[2]=17 q[3]=6
// A remainder and a quotient of the same operands share one division, also with a step of another variable between
// the two statements (`d[n++] = '0' + v % 10; v /= 10;`) and the constant on the left of the sum. A step of a variable
// the second statement reads, or of an operand, keeps them apart. The expected values are those of the same code
// compiled on a host.
#include <stdint.h>

volatile uint8_t d[6];
volatile uint8_t r[6];
volatile uint16_t q[4];
volatile uint16_t in16;
volatile uint8_t in8;

static uint8_t digits(uint16_t v)
{
    uint8_t n = 0;
    do {
        d[n++] = (uint8_t)('0' + v % 10);
        v /= 10;
    } while (v);
    return n;
}

int main(void)
{
    uint16_t v, w;
    uint8_t n, k;
    in16 = 6535;
    in8 = 59;
    q[0] = digits(in16 / 10);          /* 653: '3' '5' '6', three digits */
    v = in16;
    n = 0;
    r[n] = (uint8_t)(v % 7);           /* 6535 % 7 = 4 */
    n++;
    v = v / 7;                         /* 933 */
    r[0] = (uint8_t)(r[0] + 2);        /* 6 */
    r[1] = (uint8_t)(v % 13);          /* 933 % 13 = 10 */
    k = 0;
    k++;
    w = v / 13;                        /* 71 */
    r[1] = (uint8_t)(r[1] - 3 + k - 1);/* 7 */
    v = in16;
    n = 3;
    r[2] = (uint8_t)(v % 9 + n);       /* 6535 % 9 = 1, + 3 = 4 */
    n++;
    v = (uint16_t)(v / 9 + n);         /* the step changes n, which this reads: 726 + 4 = 730 */
    r[3] = (uint8_t)(v % 25);          /* 730 % 25 = 5 */
    q[1] = (uint16_t)(in16 / 5 - 73);  /* 1307 - 73 = 1234 */
    r[4] = (uint8_t)(in8 % 8);         /* 3 */
    k = in8;
    r[5] = (uint8_t)(1 + k % 10);      /* 59 % 10 + 1 = 10 */
    k++;                               /* a step of the operand itself: k / 10 below is 60 / 10 */
    q[3] = (uint16_t)(k / 10);         /* 6 */
    r[5] = (uint8_t)(r[5] - 1);        /* 9 */
    q[2] = (uint16_t)(w / 4);          /* 17 */
    return 0;
}
