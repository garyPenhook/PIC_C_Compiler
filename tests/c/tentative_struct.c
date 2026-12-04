// results: r:14/2
// expect: r[0]=0 r[1]=7 r[2]=100 r[3]=513 r[4]=2 r[5]=12 r[6]=100
// A structure or union object may be declared before its type is defined: a tentative definition at file scope needs the
// complete type only by the end of the file (C99 6.9.2). It is zeroed, and has RAM of its own.
volatile int r[7];
struct s x;
struct s *px = &x;
union u w;
extern struct s later;
struct s again;
int guard = 100;
struct s { int v; int t[2]; };
union u { unsigned int n; unsigned char b[2]; };
static void fill(void) { x.v = 7; later.t[1] = 5; }
struct s later = { 7 };
struct s again;
int other = 100;
int main(void)
{
    r[0] = x.v + again.t[1];
    fill();
    r[1] = px->v;
    r[2] = guard;
    w.n = 0x0101;
    w.b[1] = 2;
    r[3] = w.n;
    r[4] = w.b[1];
    r[5] = later.v + later.t[1];
    r[6] = other;
    return 0;
}
