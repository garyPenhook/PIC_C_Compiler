// results: res:32/4
// expect: res[0]=6 res[1]=1 res[2]=2 res[3]=1 res[4]=5 res[5]=-1 res[6]=50 res[7]=1
// Enumerations: constants, implicit values, constants built from earlier ones, the size of the type (XC8: char when the values fit).
enum color { RED, GREEN = 5, BLUE };
typedef enum { LOW = -1, MID, HIGH = 100 } level_t;
enum big { BIG = 1000, BIGGER };
enum { BASE = 10, DOUBLE = BASE * 2, TABLE = DOUBLE + 1 };
volatile long res[8];
static unsigned char table[TABLE];

static int pick(enum color c)
{
    switch (c) {
    case RED:
        return 10;
    case GREEN:
        return 50;
    default:
        return 90;
    }
}

int main(void)
{
    enum color x = GREEN;
    level_t l = LOW;
    res[0] = BLUE;
    res[1] = sizeof(enum color);
    res[2] = sizeof(enum big);
    res[3] = sizeof(level_t);
    res[4] = x;
    res[5] = l;
    res[6] = pick(x);
    res[7] = BIGGER == 1001 && sizeof(table) == 21;
    return 0;
}
