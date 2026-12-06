// results: r:32/2
// The dsPIC33 aligns a member of two bytes or more to an even address, as XC-DSC does, and a structure's size is a multiple
// of its alignment. The results are compared with XC-DSC's build.
#include <stddef.h>
struct a { char c; int i; };
struct b { char c; char d; };
struct c { char c; long l; char e; };
struct d { char c; struct a a; };
struct e { char c; long long l; };
struct f { char c; float f; void *p; };
volatile int r[16];
int main(void)
{
    r[0] = sizeof(struct a);
    r[1] = sizeof(struct b);
    r[2] = sizeof(struct c);
    r[3] = sizeof(struct d);
    r[4] = sizeof(struct e);
    r[5] = sizeof(struct f);
    r[6] = _Alignof(long long);
    r[7] = _Alignof(char);
    r[8] = _Alignof(struct a);
    r[9] = offsetof(struct c, e);
    r[10] = offsetof(struct e, l);
    r[11] = offsetof(struct f, p);
    r[12] = _Alignof(float);
    r[13] = _Alignof(char *);
    return 0;
}
