// results: r:4 h:4 done:1
// expect: r=2249594974 h=3895 done=1
// Constant tables that hold the addresses of variables: a variable reached only through a table, one written by name and read through
// it, one written through it and read by name, elements and members, tables of tables, tables of both memories.
#include <stdint.h>

volatile uint32_t r, h;
volatile uint8_t done;
volatile uint8_t vi, one = 1;

static void mix(uint16_t x) { r = (r << 5 | r >> 27) ^ x; }

struct item { const char *name; uint8_t *value; uint8_t min, max, step; };
struct cfg { uint8_t level; uint16_t rate; uint8_t tail[4]; };

static uint8_t hour = 7, minute, alarm = 200;
static uint8_t only_table = 9;          /* no code names it */
static uint8_t by_name;                 /* written by name, read through the table */
static uint8_t through;                 /* written through the table, read by name */
static struct cfg cfg = { 3, 1000, { 1, 2, 3, 4 } };
static uint16_t words[6];
static uint8_t bytes[8];
static char text[] = "ram";

static const struct item menu[] = {
    { "Hour", &hour, 0, 23, 1 },
    { "Minute", &minute, 0, 59, 5 },
    { "Alarm", &alarm, 10, 250, 10 },
    { "Level", &cfg.level, 0, 9, 1 },
    { "Tail", &cfg.tail[2], 0, 99, 7 },
    { "Hidden", &only_table, 0, 20, 2 },
};
#define N (sizeof menu / sizeof menu[0])

static uint8_t *const spots[] = { &by_name, &through, &bytes[5], bytes + 1, bytes };
static uint16_t *const wide[] = { &words[3], words, &cfg.rate, &words[5] };
static const char *const names[] = { "flash", text, "again", text + 1, 0 };

struct group { const struct item *first; uint8_t n; uint8_t *count; };
static uint8_t counts[2];
static const struct group groups[] = { { menu, 3, &counts[0] }, { &menu[3], 3, &counts[1] } };

/* used by nothing: neither it nor its variable takes any room */
static uint8_t lonely;
static uint8_t *const unused[] = { &lonely };

extern const struct item later[];
static uint8_t late_value(uint8_t i) { return *later[i].value; }
static uint8_t late = 77;
const struct item later[] = { { "Late", &late, 1, 2, 3 }, { 0, &hour, 4, 5, 6 } };

static uint8_t up(uint8_t i)
{
    const struct item *m = &menu[i];
    uint8_t v = *m->value;
    v = v >= m->max ? m->min : (uint8_t)(v + m->step);
    *m->value = v;
    return v;
}

static uint8_t length(const char *s) { uint8_t n = 0; while (*s++) n++; return n; }

static uint8_t find(const uint8_t *p)
{
    uint8_t i;
    for (i = 0; i < N; i++)
        if (menu[i].value == p)
            return i;
    return 99;
}

static uint8_t locals(uint8_t k)
{
    uint8_t x = k, y = (uint8_t)(k + 1);
#ifdef __CPIC__
    uint8_t *const here[] = { &x, &y };          /* automatic: worked out where it is */
#else
    uint8_t *here[2] = { &x, &y };
#endif
    static uint8_t kept = 4;
    static uint8_t *const own[] = { &kept, &minute };
    *here[k & 1] += 10;
    *own[k & 1] += 1;
    return (uint8_t)(x + 2 * y + kept);
}

int main(void)
{
    uint8_t i, j;

    for (j = 0; j < 4; j++)
        for (i = 0; i < N; i++)
            mix(up(i));
    mix(hour); mix(minute); mix(alarm); mix(cfg.level); mix(cfg.tail[2]);

    by_name = (uint8_t)(vi + 5);
    mix(*spots[vi]);
    by_name = 6;
    mix(*spots[0]);
    *spots[one] = 0x5A;
    mix(through);
    *spots[1] += 3;
    mix(through);
    for (i = 0; i < 5; i++)
        *spots[i] ^= (uint8_t)(i * 17 + 1);
    for (i = 0; i < 8; i++)
        mix(bytes[i]);

    for (i = 0; i < 4; i++)
        *wide[i] += (uint16_t)(i * 1000 + 300);
    for (i = 0; i < 6; i++)
        mix(words[i]);
    mix(cfg.rate);
    *wide[2] = 0x1234;
    mix(cfg.rate);

    text[2] = 'M';
    for (i = 0; names[i]; i++) {
        mix(length(names[i]));
        mix((uint8_t)names[i][one]);
    }
    mix((uint8_t)*names[3]);

    for (i = 0; i < 2; i++) {
        const struct group *g = &groups[i];
        const struct item *m = g->first;
        for (j = 0; j < g->n; j++, m++) {
            *g->count += *m->value;
            mix((uint8_t)m->name[0]);
        }
    }
    h = (uint32_t)counts[0] << 8 | counts[1];

    mix(find(&cfg.level)); mix(find(&minute)); mix(find(bytes));
    mix(late_value(vi)); mix(late_value(one));
    late = 8;
    mix(late_value(vi));
    mix(later[1].name == 0);
    mix(*menu[5].value);
    mix(locals(2)); mix(locals(3)); mix(minute);
    mix(sizeof unused / sizeof unused[0]);
    done = 1;
    return 0;
}
