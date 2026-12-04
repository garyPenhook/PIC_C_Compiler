struct s;
typedef void (*fn)(struct s *);
extern fn hook;
struct s *the_y(void);
void call_hook(void) { hook(the_y()); }
