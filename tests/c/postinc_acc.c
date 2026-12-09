// results: r:12/2 rl:8/4
// expect: r[0]=43300 r[1]=16700 r[2]=28784 r[3]=40956 r[4]=39252 r[5]=43300
// expect: rl[0]=1000000 rl[1]=3000000
// A wide element read through FSR0 and combined at once with an accumulator: each byte comes straight from POSTINC0.
volatile unsigned int r[6];
volatile unsigned long rl[2];
unsigned int a[4] = { 1000, 2000, 300, 40000 };
unsigned int c[4] = { 0xFFF0, 0xF0FF, 0x7FFF, 0xFF7F };
unsigned long la[4] = { 100000UL, 200000UL, 300000UL, 400000UL };

int main(void)
{
    unsigned int s = 0, d = 60000, n = 0xFFFF, o = 0, x = 0, t = 0;
    unsigned long sl = 0, dl = 4000000UL;
    unsigned char i;
    for (i = 0; i < 4; i++) s += a[i];
    for (i = 0; i < 4; i++) d -= a[i];
    for (i = 0; i < 4; i++) n &= c[i];
    for (i = 0; i < 4; i++) o |= a[i];
    for (i = 0; i < 4; i++) x ^= a[i];
    for (i = 0; i < 4; i++) { t += a[i]; if (t > 50000) t = a[0]; }
    for (i = 0; i < 4; i++) sl += la[i];
    for (i = 0; i < 4; i++) dl -= la[i];
    r[0] = s; r[1] = d; r[2] = n; r[3] = o; r[4] = x; r[5] = t;
    rl[0] = sl; rl[1] = dl;
    return 0;
}
