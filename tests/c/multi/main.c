// results: res:80/4
// expect: res[0]=3 res[1]=100 res[2]=11 res[3]=22 res[4]=60 res[5]=77 res[6]=33 res[7]=9 res[8]=1 res[9]=5 res[10]=1 res[11]=111 res[12]=222 res[13]=1 res[14]=4 res[15]=70004 res[16]=14 res[17]=16 res[18]=14 res[19]=42
// also: other.c third.c
// Several source files in one program: shared objects and functions, structures across files, `static` names that
// are each file's own, `const` tables used before the file that defines them, and one copy of the library.
#include "shared.h"
volatile long res[20];
int (*hook)(struct point *);

static int count = 100;             /* other.c has a `count` of its own */
static int helper(void) { return count; }
struct own { char a; int b; };      /* and a `struct own` laid out differently */

static int manhattan(struct point *p) { return p->x + p->y; }

int main(void)
{
    struct point a = { 1, 2 }, b = { 10, 20 }, s;
    struct own o = { 5, 4 };
    const int *p = squares;
    int i, r;

    bump(); bump(); bump();
    res[0] = counter;
    res[1] = helper();
    s = add_points(a, b);
    res[2] = s.x;
    res[3] = s.y;
    res[4] = sum_table();
    res[5] = list_sum(build_list());
    res[6] = hidden_value(get_hidden());
    res[7] = squares[3];
    res[8] = strlen(greeting) == 5 && greeting[4] == 'o';
    for (i = 0, r = 0; p[i]; i++)
        r++;
    res[9] = r;
    srand(7);
    r = rand();
    srand(7);
    res[10] = other_random() == r;  /* one random state for the whole program */
    hook = manhattan;
    origin.x = 100; origin.y = 11;
    res[11] = run_hook();
    origin.y = 122;
    res[12] = apply(manhattan, &origin);
    res[13] = big == 123456789L;
    res[14] = other_length("four");
    res[15] = third_ll(70000LL) + o.b;
    res[16] = third_float(7);
    res[17] = third() + o.a + o.b - 5;
    res[18] = twice(2) + other_static() - 36;
    strcpy(name, "hi");
    {
        extern int deep;            /* declared in a block, defined in other.c */
        res[19] = deep;
    }
    return 0;
}
