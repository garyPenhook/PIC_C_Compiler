// results: seen:2
// expect: seen=1
// no-oracle
// no-halt
// `abort` raises SIGABRT and, when the handler returns, stops (C99 7.20.4.1).
#include <stdlib.h>
#include <signal.h>

volatile int seen;
static void on_abort(int s) { if (s == SIGABRT) seen++; }

int main(void)
{
    signal(SIGABRT, on_abort);
    abort();
}
