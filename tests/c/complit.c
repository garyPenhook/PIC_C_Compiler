// results: res:60/2
// expect: res[0]=5 res[1]=2 res[2]=6 res[3]=6 res[4]=7 res[5]=4 res[6]=33 res[7]=9 res[8]=51 res[9]=8 res[10]=60 res[11]=22 res[12]=3 res[13]=17 res[14]=3 res[15]=6 res[16]=14 res[17]=13 res[18]=4 res[19]=30
struct P { int x; int y; };

static int sum(const int *p, int n)
{
    int s = 0;
    while (n--) s += *p++;
    return s;
}

static int dot(struct P a, struct P b) { return a.x * b.x + a.y * b.y; }
static int getx(const struct P *p) { return p->x; }
static void bump(struct P *p) { p->x += 10; p->y += 10; }

static int *gp = (int[]){7, 8, 9};
static struct P *gq = &(struct P){ 5, 6 };

volatile int res[30];

int main(void)
{
    volatile int in = 3;
    int n;
    struct P s;
    int *ip;
    res[0] = (int){5};
    res[1] = ((int[]){1, 2, 3})[1];
    res[2] = sum((int[]){1, 2, 3}, 3);
    res[3] = sum((const int[]){1, 2, 3}, 3);          // constants: program memory
    res[4] = (int[]){in, 7, 8}[1];                    // run-time element, indexed directly
    res[5] = sizeof((int[]){1, 2, 3, 4}) / sizeof(int);
    res[6] = (struct P){ 11, in * 11 }.y;
    res[7] = ((struct P){ .y = 9 }).y + ((struct P){ .y = 9 }).x;
    s = (struct P){ in, in + 1 };
    res[8] = s.x * 17;                                // 51
    ip = &(int){8};
    res[9] = *ip;
    bump(&(struct P){ 20, 30 });
    res[10] = dot((struct P){ 2, 3 }, (struct P){ 6, 16 });   // 12 + 48 = 60
    res[11] = getx(&(struct P){ 22, 0 });
    // a new object each time the expression is reached, initialised each time
    n = 0;
    while (n < 3) {
        int *q = (int[]){ 0, n };
        q[0] += 5;
        res[12] += q[0] + q[1] - 4 - n;  // 1 each time, as the literal starts again from { 0, n }
        n++;
    }
    res[13] = gp[0] + gp[2] + 1;                     // 7 + 9 + 1
    res[14] = gq->x - 2;
    res[15] = gq->y;
    // a compound literal is an lvalue
    ip = (int[]){ 1, 2, 3 };
    ip[2] = 14;
    res[16] = ip[2];
    res[17] = (struct P){ 1, 2 }.x + 12;
    res[18] = ((int[2][2]){ { 1, 2 }, { 3, 4 } })[1][1];
    res[19] = (const struct P){ 10, 20 }.y + 10;
    return 0;
}
