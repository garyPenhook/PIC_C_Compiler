#include "shared.h"

int counter;
int table[3] = { 10, 20, 30 };
char name[8];
struct point origin;
int deep = 42;
const int squares[] = { 1, 1, 4, 9, 16, 0 };
const char greeting[] = "hello";
const long big = 123456789L;

static int count = 40;
struct own { long big; char c; };
static int helper(void) { static struct own o = { 5, 1 }; return count + (int)o.big + o.c; }

struct hidden { char pad; int v; };
static struct hidden h = { 1, 33 };

void bump(void) { counter++; }

int sum_table(void)
{
    int i, s = 0;
    for (i = 0; i < (int)(sizeof table / sizeof table[0]); i++)
        s += table[i];
    return s;
}

struct point add_points(struct point a, struct point b)
{
    a.x += b.x;
    a.y += b.y;
    return a;
}

static node_t nodes[2];

node_t *build_list(void)
{
    nodes[0].value = 70; nodes[0].next = &nodes[1];
    nodes[1].value = 7;  nodes[1].next = 0;
    return nodes;
}

int list_sum(const node_t *n)
{
    int s = 0;
    for (; n; n = n->next)
        s += n->value;
    return s;
}

struct hidden *get_hidden(void) { return &h; }
int hidden_value(struct hidden *p) { return p->v; }
int run_hook(void) { return hook(&origin); }
int apply(int (*f)(struct point *), struct point *p) { return f(p); }
int other_static(void) { return helper(); }
int other_random(void) { return rand(); }
unsigned int other_length(const char *s) { return strlen(s) + twice(0); }
