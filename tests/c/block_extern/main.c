// results: r:12/2
// expect: r[0]=5 r[1]=77 r[2]=79 r[3]=5 r[4]=79 r[5]=2
// also: b.c
// A block's `extern` names the program's object or function, whatever this file has under the name at file scope (C99
// 6.2.2p4): an enumeration constant or a typedef, which the rest of the file still sees.
enum { n = 5, f = 9 };
typedef int w;
volatile int r[6];
static void read(void)
{
    extern int n;
    r[1] = n;
    n += 2;
}
int main(void)
{
    r[0] = n;
    read();
    {
        extern int n;
        extern int n;
        void f(void);
        extern char w;
        r[2] = n;
        f();
        r[4] = n;
        r[5] = w;
        {
            extern int n;
            r[4] = n;
        }
    }
    r[3] = n + (int)sizeof(w) - 2;
    return 0;
}
