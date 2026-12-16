/* <setjmp.h> (C99 7.13). A `jmp_buf` holds where the hardware stack was (on the dsPIC33, the stack pointer and the return
   address on it) and the stack of recursive routines. The two lines of assembly are written by the code generator for the
   part. A routine that calls `setjmp` cannot be recursive, and neither function may be reached from an interrupt. */
#ifndef _CPIC_SETJMP_H
#define _CPIC_SETJMP_H

typedef struct { unsigned char __state[6]; } jmp_buf[1];

static volatile unsigned char __jmp_state[6];
static volatile int __jmp_value;

/* Returns to its caller as any function does; `longjmp` later returns from this same call a second time. */
static void __setjmp_save(jmp_buf env)
{
    unsigned char i;
    __asm("__cpic_jmp_save");
    for (i = 0; i < 6; i++)
        env[0].__state[i] = __jmp_state[i];
    __jmp_value = 0;
}
#define setjmp(env) (__setjmp_save(env), __jmp_value)

static void longjmp(jmp_buf env, int value)
{
    unsigned char i;
    for (i = 0; i < 6; i++)
        __jmp_state[i] = env[0].__state[i];
    __jmp_value = value ? value : 1;
    __asm("__cpic_jmp_restore");
}
#endif
