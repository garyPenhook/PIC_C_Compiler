// results: r:6/2
// expect: r[0]=11 r[1]=207 r[2]=207
// also: b.c c.c
// Two files give the tag `s` layouts of their own; a third knows only the name and calls through a pointer to a
// function of the second, after the first file has made a pointer call of its own.
struct s { int a; };
typedef void (*fn)(struct s *);
volatile int r[3];
static void mine(struct s *p) { r[0] = p->a; }
void set_hook(void);
void call_hook(void);
int main(void)
{
    static struct s x = { 11 };
    fn f = mine;
    f(&x);
    set_hook();
    call_hook();
    return 0;
}
