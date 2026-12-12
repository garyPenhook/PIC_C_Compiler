// results: r:20/2
// expect: r[0]=1234 r[1]=7 r[2]=4321 r[3]=9 r[4]=1234 r[5]=4321 r[6]=1241 r[7]=4330 r[8]=4321 r[9]=1234
// A whole structure read through a pointer to const, which may point to RAM or to program memory: assigned to an object,
// to an element and through a pointer, passed, returned, chosen by `?:` and used to initialise a member.
struct p { int x; char c; };
struct o { struct p in; int n; };

volatile unsigned int r[10];
volatile unsigned char sel = 1;

static const struct p rom = { 1234, 7 };
static struct p ram = { 4321, 9 };
static struct p out[2];

static int sum(struct p v) { return v.x + v.c; }
static struct p get(const struct p *s) { return *s; }
static void put(struct p *d, const struct p *s) { *d = *s; }

int main(void)
{
    const struct p *from = sel ? &rom : &ram;
    struct p a, b;
    a = *from;
    r[0] = a.x;
    r[1] = a.c;
    from = sel ? &ram : &rom;
    a = *from;
    r[2] = a.x;
    r[3] = a.c;
    put(&out[sel], &rom);
    put(&out[sel - 1], &ram);
    r[4] = out[1].x;
    r[5] = out[0].x;
    r[6] = sum(*(sel ? &rom : &ram));
    b = get(&ram);
    r[7] = sum(b);
    {
        struct o v = { *from, 1 };
        r[8] = v.in.x;
    }
    b = sel ? *(const struct p *)&rom : ram;
    r[9] = b.x;
    return 0;
}
