/* Shared by main.c, other.c and third.c: everything here crosses a file boundary. */
#ifndef SHARED_H
#define SHARED_H
#include <stdint.h>
#include <stdlib.h>
#include <string.h>

struct point { int x; int y; };
typedef struct node { int value; struct node *next; } node_t;
struct hidden;                      /* only other.c knows its members */

extern int counter;
extern int table[];                 /* the size is where it is defined */
extern char name[8];
extern const int squares[];         /* in program memory, defined in a later file */
extern const char greeting[];
extern const long big;
extern struct point origin;
extern int (*hook)(struct point *);

void bump(void);
int sum_table(void);
struct point add_points(struct point a, struct point b);
int list_sum(const node_t *n);
node_t *build_list(void);
struct hidden *get_hidden(void);
int hidden_value(struct hidden *h);
int run_hook(void);
int apply(int (*f)(struct point *), struct point *p);
int other_static(void);
int other_random(void);
unsigned int other_length(const char *s);
int third(void);
long third_float(int n);
long long third_ll(long long v);

static inline int twice(int v) { return v + v; }

#endif
