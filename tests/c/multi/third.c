/* The only file with `float` and `long long`: the libraries are the program's, not a file's. */
#include "shared.h"

int third(void) { return twice(6) + 0; }
long third_float(int n) { float f = (float)n; return (long)(f * 2.0f); }
long long third_ll(long long v) { return v; }
