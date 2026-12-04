// results: res:64
// if / while / do / for / break / continue / goto / switch (C99 6.8).
volatile int res[32];

int collatz(unsigned int n)
{
    int steps = 0;
    while (n != 1) {
        if (n & 1)
            n = 3 * n + 1;
        else
            n >>= 1;
        steps++;
    }
    return steps;
}

int classify(int c)
{
    switch (c) {
    case 1:
        return 10;
    case 2:
    case 3:
        return 20;
    case 4:
        c += 100;           /* falls through */
    case 5:
        return c;
    default:
        return -1;
    }
}

int main(void)
{
    int i, j, s;

    s = 0;
    for (i = 0; i < 10; i++) {
        if (i == 3)
            continue;
        if (i == 8)
            break;
        s += i;
    }
    res[0] = s;                 /* 0+1+2+4+5+6+7 = 25 */
    res[1] = i;                 /* 8 */

    s = 0;
    i = 0;
    do {
        s += i;
        i += 2;
    } while (i < 11);
    res[2] = s;                 /* 0+2+4+6+8+10 = 30 */

    s = 0;
    for (i = 0; i < 5; i++)
        for (j = 0; j < i; j++)
            s += i * j;
    res[3] = s;                 /* sum over i of i * i(i-1)/2 = 0+0+2+9+24 = 35 */

    i = 0;
loop:
    i += 3;
    if (i < 20)
        goto loop;
    res[4] = i;                 /* 21 */

    res[5] = collatz(27);       /* 111 */
    res[6] = classify(1);
    res[7] = classify(3);
    res[8] = classify(4);       /* 104 */
    res[9] = classify(5);
    res[10] = classify(9);

    s = 0;
    for (i = 0; i < 6; i++) {
        switch (i) {
        case 1: s += 1; break;
        case 2: continue;       /* continue inside a switch continues the loop */
        case 4: s += 40;
        default: s += 100;
        }
        s += 1000;
    }
    res[11] = s;                /* i=0:100+1000, 1:1+1000, 2:skip, 3:100+1000, 4:40+100+1000, 5:100+1000 = 4441 */

    s = 0;
    for (i = 0; ; i++) {
        if (i > 4)
            break;
        s += i;
    }
    res[12] = s;                /* 10 */

    i = 5;
    while (i--)
        s += i;
    res[13] = s;                /* 10 + 4+3+2+1+0 = 20 */

    for (;;) {
        s++;
        if (s > 25)
            break;
    }
    res[14] = s;                /* 26 */

    if (s == 26)
        res[15] = 1;
    else if (s == 27)
        res[15] = 2;
    else
        res[15] = 3;
    return 0;
}
