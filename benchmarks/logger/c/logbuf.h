#include "types.h"
void log_init(void);
void log_put(u16 tick, u8 ch, u16 value);
u16 log_min(u8 ch);
u16 log_max(u8 ch);
u32 log_total(void);
u16 log_digest(void);
