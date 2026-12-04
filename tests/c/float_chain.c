// results: r:4
// expect: r=60
// A function's float result is handed straight to the next float operation, in a loop. The result and that operation's
// operand share RAM under two names; an optimiser that judges a store dead by name loses the value. Keep this program
// small: more code in it changes the RAM layout and the two no longer share.
volatile unsigned long r;
static float fm(float a) { return a * 1.5f; }
int main(void)
{
    float f = 0;
    int k;
    for (k = 0; k < 20; k++)
        f = fm(2.0f) + f;
    r = (unsigned long)f;
    return 0;
}
