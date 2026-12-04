// results: fail:2 count:2 done:2
// expect: fail=0 done=1
#include "conf.h"
// a comment continued by a backslash \
   fail = 999;
%:define TWO 2
#def\
ine THREE 3
#define STR(x) #x
#define LONG_ONE(a, b) \
    ((a) + \
     (b))
/\
* a comment whose marks are spliced */
volatile int dig<:TWO:> = <% 10, 20 %>;
??=define NINE 9
volatile int tri??(2??) = ??< NINE, 1 ??>;
int main(void)
??<
    int abz = 0;
    CHECK(tri[0] == 9 && (tri??(1??) ??! 4) == 5);
    int ab\
c = 5;
    const char *s = "li\
ne" "\x4" "1";
    CHECK(abc == 5);
    CHECK(dig<:1:> == 20);
    CHECK(s[0] == 'l' && s[2] == 'n' && s[3] == 'e');
    CHECK(s[4] == 4 && s[5] == '1' && s[6] == 0);
    CHECK(LONG_ONE(1, THREE) == 4);
    CHECK(sizeof STR(a  /* c */  b) == 4);
    CHECK(sizeof STR(<:) == 3);
    CHECK(1/**/+/*x*/1 == 2);
    CHECK(abc+++dig[0] == 15 && abc == 6);
    CHECK(sizeof "??=??(??/??/??)??'??<??!??>??-" == 10);
    CHECK("??=" [0] == '#' && sizeof "?\?=" == 4 && sizeof "??a" == 4);
    CHECK(sizeof STR(??=) == 2 && sizeof STR(%:) == 3);
    done = 1;
    return 0;
}
