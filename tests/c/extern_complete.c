// results: r:12/2
// expect: r[0]=4 r[1]=1 r[2]=100 r[3]=8 r[4]=25 r[5]=9
// A definition completes what an earlier `extern` declaration left open: the object gets its storage (a table declared
// `extern int a[]` and defined without an initialiser), and a `const` one its place in program memory.
volatile int r[6];
extern int a[];
extern const int c[];
extern struct s later;
int a[4];
int other[4];
struct s { int v[2]; };
struct s later;
const int c[] = { 16, 25 };
static int fill(void) { int i; for (i = 0; i < 4; i++) { a[i] = i + 1; other[i] = 100; } return sizeof a; }
int main(void)
{
    int n = fill();
    later.v[1] = 9;
    r[0] = a[3];
    r[1] = a[0];
    r[2] = other[0];
    r[3] = n;
    r[4] = c[1];
    r[5] = later.v[1];
    return 0;
}
