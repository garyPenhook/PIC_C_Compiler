#include "types.h"
#define FRAME_MAX 24
extern u8 frame_bytes[FRAME_MAX];
extern u8 frame_length;
void frame_build(u16 *values, u8 mask);
