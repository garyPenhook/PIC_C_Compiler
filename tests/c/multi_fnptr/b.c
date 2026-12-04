struct s { char pad; int v; };
typedef void (*fn)(struct s *);
extern volatile int r[];
fn hook;
static struct s y = { 1, 207 };
static void theirs(struct s *p) { r[1] = p->v; }
void set_hook(void) { fn f = theirs; hook = theirs; f(&y); r[2] = r[1]; r[1] = 0; }
struct s *the_y(void) { return &y; }
