// results: r:16/2
// expect: r[0]=1 r[1]=1 r[2]=1 r[3]=1 r[4]=46 r[5]=255 r[6]=3 r[7]=5
// no-oracle
// <locale.h>, which has the "C" locale alone, and <tgmath.h>.
#include <locale.h>
#include <tgmath.h>

volatile unsigned int r[8];
volatile float nine = 9.0f;
volatile int twenty_five = 25;

int main(void)
{
    struct lconv *c = localeconv();
    r[0] = setlocale(LC_ALL, 0)[0] == 'C';
    r[1] = setlocale(LC_ALL, "") != 0 && setlocale(LC_NUMERIC, "C") != 0;
    r[2] = setlocale(LC_ALL, "de_DE") == 0;
    r[3] = c->thousands_sep[0] == 0;
    r[4] = c->decimal_point[0];
    r[5] = (unsigned char)c->n_sign_posn;
    r[6] = sqrt(nine);
    r[7] = sqrt(twenty_five);
    return 0;
}
