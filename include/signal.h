/* <signal.h> (C99 7.14). The part sends no signals of its own (its events are interrupts, XC8's `__interrupt()`): a
   signal comes from `raise`, and from `abort` in a file that includes this header. A handler stays in place after it is
   called. The default action of every signal is to stop, as `abort` does. */
#ifndef _CPIC_SIGNAL_H
#define _CPIC_SIGNAL_H
#include <stdlib.h>

typedef signed char sig_atomic_t;
typedef void (*__sighandler_t)(int);

#define SIGABRT 1
#define SIGFPE 2
#define SIGILL 3
#define SIGINT 4
#define SIGSEGV 5
#define SIGTERM 6
#define __NSIG 7

/* three functions whose addresses no handler of the program can have */
static void __sig_dfl(int sig) { (void)sig; for (;;) ; }
static void __sig_ign(int sig) { (void)sig; }
static void __sig_err(int sig) { (void)sig; }
#define SIG_DFL __sig_dfl
#define SIG_IGN __sig_ign
#define SIG_ERR __sig_err

/* a null entry is the default */
static __sighandler_t __sig_table[__NSIG];

static __sighandler_t signal(int sig, __sighandler_t handler)
{
    __sighandler_t old;
    if (sig <= 0 || sig >= __NSIG || handler == SIG_ERR)
        return SIG_ERR;
    old = __sig_table[sig] ? __sig_table[sig] : SIG_DFL;
    __sig_table[sig] = handler;
    return old;
}

static int raise(int sig)
{
    __sighandler_t h;
    if (sig <= 0 || sig >= __NSIG)
        return 1;
    h = __sig_table[sig];
    if (!h)
        __sig_dfl(sig);
    else
        h(sig);
    return 0;
}

/* `abort` raises SIGABRT, and stops also when the handler returns (7.20.4.1) */
static void __abort_raising(void)
{
    raise(SIGABRT);
    for (;;)
        ;
}
#define abort() __abort_raising()
#endif
