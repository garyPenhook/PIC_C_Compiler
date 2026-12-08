// results: r:12/2 done:1
// expect: r[0]=5 r[1]=9 r[2]=21 r[3]=4 r[4]=13 r[5]=3 done=1
// A label in a branch that a constant condition skips: the code is reached by `goto` all the same.
volatile int r[6];
volatile unsigned char done;

static int into_false(void) { int n = 0; if (0) { lab:; } n++; if (n < 5) goto lab; return n; }
static int forward(void) { int n = 0; goto in; if (0) { in: n = 9; } return n; }
static int into_else(void) { int n; if (1) { n = 1; } else { e: n += 10; } if (n < 20) goto e; return n; }
static int after_return(void) { int n = 0; goto end; return 1; if (0) { end: n = 4; } return n; }
static int nested(void) { int n = 0; goto deep; if (0) { n = 100; if (0) { deep: n += 13; } } return n; }
static int chain(void) { int n = 0; goto third; if (0) n = 1; else if (1) n = 2; else { third: n = 3; } return n; }

int main(void)
{
    r[0] = into_false();
    r[1] = forward();
    r[2] = into_else();
    r[3] = after_return();
    r[4] = nested();
    r[5] = chain();
    done = 1;
    return 0;
}
