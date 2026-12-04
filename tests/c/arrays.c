// results: res:96/4 tab:8 w:6/2
// expect: res[0]=81 res[1]=25 res[2]=300 res[3]=80000 res[4]=2000000 res[5]=23 res[6]=12 res[7]=49 res[8]=16 res[9]=2414 res[10]=80000 res[11]=101 res[12]=6 res[13]=3 res[14]=55 res[15]=5 res[16]=12 res[17]=108 res[18]=24 res[19]=101
// expect: w[0]=100 w[1]=-900 w[2]=-699
// oracle-skip: w
// Arrays: run-time indices, two dimensions, element types of every width, const tables in flash, initialisers.
volatile long res[24];
volatile unsigned char tab[8];
volatile int w[3];
unsigned char bytes[10];
int words[5] = { 100, -200, 300, -400, 500 };
unsigned long longs[3] = { 1000000UL, 2000000UL, 3000000UL };
unsigned char grid[3][4];
const unsigned char sq[8] = { 0, 1, 4, 9, 16, 25, 36, 49 };
const int sines[5] = { 0, 707, 1000, 707, 0 };
const unsigned long big[3] = { 70000UL, 80000UL, 90000UL };
const char text[] = "Hello";
unsigned char part[6] = { 1, 2, 3 };
int desig[6] = { [4] = 44, [1] = 11 };

int main(void)
{
    unsigned char i, j;
    int s;

    for (i = 0; i < 10; i++)
        bytes[i] = i * i;
    res[0] = bytes[9];                      /* 81 */
    res[1] = bytes[3] + bytes[4];           /* 25 */
    s = 0;
    for (i = 0; i < 5; i++)
        s += words[i];
    res[2] = s;                             /* 300 */
    res[3] = (long)words[1] * words[3];     /* 80000 */
    res[4] = longs[2] - longs[0];           /* 2000000 */
    for (i = 0; i < 3; i++)
        for (j = 0; j < 4; j++)
            grid[i][j] = i * 10 + j;
    res[5] = grid[2][3];                    /* 23 */
    res[6] = grid[1][0] + grid[0][2];       /* 12 */
    res[7] = sq[7];                         /* 49 */
    res[8] = sq[i + 1 > 8 ? 0 : i + 1];     /* i is 3: sq[4] = 16 */
    s = 0;
    for (i = 0; i < 5; i++)
        s += sines[i];
    res[9] = s;                             /* 2414 */
    res[10] = big[1];                       /* 80000 */
    res[11] = text[1];                      /* 'e' = 101 */
    res[12] = sizeof text;                  /* 6 */
    res[13] = part[2] + part[3] + part[5];  /* 3 + 0 + 0 */
    res[14] = desig[4] + desig[1] + desig[0] + desig[5]; /* 55 */
    res[15] = sizeof words / sizeof words[0]; /* 5 */
    res[16] = sizeof grid;                  /* 12 */
    i = 2;
    words[i]++;
    words[i - 1] += 7;
    res[17] = words[2] + words[1];          /* 301 + -193 = 108 */
    i = 1;
    grid[i][i + 1] = grid[i][i + 1] * 2;
    res[18] = grid[1][2];                   /* 24 */
    bytes[i++] = 99;
    res[19] = bytes[1] + i;                 /* 99 + 2 */
    for (i = 0; i < 8; i++)
        tab[i] = sq[i] + 1;
    for (i = 0; i < 3; i++)
        w[i] = words[i] - sines[i];
    return 0;
}
