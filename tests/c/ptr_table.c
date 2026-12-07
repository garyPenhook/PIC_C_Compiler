// results: res:24/2
// expect: res[0]=1 res[1]=500 res[2]=2 res[3]=7 res[4]=1 res[5]=500 res[6]=2 res[7]=7 res[8]=1 res[9]=500 res[10]=2 res[11]=7
// Pointers to objects of two widths, kept in a const table, cast and written through in a switch, in either order of
// the cases and through locals declared in the switch body: each write has its own width and spares the neighbour.
#include <stdint.h>
volatile uint16_t res[12];
struct pair { uint8_t enable; uint8_t flag; } pair;
uint16_t value;
uint8_t range;
enum kind { BYTE, WORD };
struct option { enum kind kind; void *target; uint16_t initial; };
const struct option options[] = { { BYTE, &pair.enable, 2 }, { WORD, &value, 500 }, { BYTE, &range, 7 } };
#define COUNT (sizeof options / sizeof options[0])

static void byte_first(void)
{
    uint8_t i;
    for (i = 0; i < COUNT; i++)
        switch (options[i].kind) {
        case BYTE: *(uint8_t *)options[i].target = options[i].initial; break;
        case WORD: *(uint16_t *)options[i].target = options[i].initial; break;
        }
}

static void word_first(void)
{
    uint8_t i;
    for (i = 0; i < COUNT; i++)
        switch (options[i].kind) {
        case WORD: *(uint16_t *)options[i].target = options[i].initial; break;
        case BYTE: *(uint8_t *)options[i].target = options[i].initial; break;
        }
}

static void switch_locals(void)
{
    uint8_t i;
    for (i = 0; i < COUNT; i++)
        switch (options[i].kind) {
            uint8_t *byte;
            uint16_t *word;
        case BYTE: byte = options[i].target; *byte = options[i].initial; break;
        case WORD: word = options[i].target; *word = options[i].initial; break;
        }
}

static void run(void (*apply)(void), uint8_t at)
{
    pair.enable = 0; pair.flag = 1; value = 0; range = 0;
    apply();
    res[at] = pair.flag; res[at + 1] = value; res[at + 2] = pair.enable; res[at + 3] = range;
}

int main(void)
{
    run(byte_first, 0);
    run(word_first, 4);
    run(switch_locals, 8);
}
