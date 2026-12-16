// results: fail:2 count:2 done:2
// expect: fail=0 count=6 done=1
// A pointer to an array element: the index scaled by the element size in a byte or not, the fields reached through it
// one after another, and the pointer changed in between, so that a pointer register kept from the last field would show.
#include "conf.h"

typedef struct { unsigned int tick; int temp; unsigned char mode; } rec;

static rec recs[16], big[60];
volatile unsigned char seven = 7;
volatile unsigned char nine = 9;

static void fill(unsigned char i)
{
    rec *r = &recs[(unsigned char)(i + 3) & 15];
    r->tick = 100u + i;
    r->temp = -5 - i;
    r->mode = i;
    r = &recs[i];
    r->mode = 200;
    r->tick = 300u + i;
}

int main(void)
{
    unsigned char i = seven, j;
    unsigned int sum = 0;
    rec *p, *q;
    fill(i);
    CHECK(recs[10].tick == 107u && recs[10].temp == -12 && recs[10].mode == 7);
    CHECK(recs[7].mode == 200 && recs[7].tick == 307u && recs[7].temp == 0);
    /* a product that does not fit a byte */
    p = &big[(unsigned char)(nine + 47)];
    p->tick = 1;
    p->temp = 2;
    p->mode = 3;
    CHECK(big[56].tick == 1 && big[56].temp == 2 && big[56].mode == 3);
    /* the pointer advances between two fields, and another pointer is used between them */
    p = &recs[1];
    q = &recs[2];
    p->tick = 11;
    p++;
    p->temp = 22;
    q->tick = 33;
    p->mode = 44;
    CHECK(recs[1].tick == 11 && recs[2].temp == 22 && recs[2].tick == 33 && recs[2].mode == 44);
    for (j = 0; j < 16; j++) {
        rec *r = &recs[j];
        r->tick = j;
        r->temp = j * 2;
        sum += r->tick + r->temp + recs[j].tick;
    }
    CHECK(sum == 480);
    CHECK(recs[15].tick == 15 && recs[15].temp == 30);
    done = 1;
    return 0;
}
