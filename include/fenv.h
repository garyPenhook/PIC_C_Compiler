/* <fenv.h> (C99 7.6). There is one floating-point environment and nothing in it: arithmetic rounds to nearest and raises
   no exception, so no exception macro is defined (7.6p5) and only `FE_TONEAREST` of the rounding directions. */
#ifndef _CPIC_FENV_H
#define _CPIC_FENV_H
#if __STDC_VERSION__ >= 202311L
#define __STDC_VERSION_FENV_H__ 202311L
#endif

typedef unsigned char fenv_t;
typedef unsigned char fexcept_t;

#define FE_TONEAREST 0
#define FE_ALL_EXCEPT 0
#define FE_DFL_ENV ((const fenv_t *)0)

static int feclearexcept(int excepts) { return excepts; }
static int fegetexceptflag(fexcept_t *flag, int excepts) { *flag = 0; return excepts; }
static int feraiseexcept(int excepts) { return excepts; }
static int fesetexceptflag(const fexcept_t *flag, int excepts) { (void)flag; return excepts; }
static int fetestexcept(int excepts) { (void)excepts; return 0; }
static int fegetround(void) { return FE_TONEAREST; }
static int fesetround(int round) { return round != FE_TONEAREST; }
static int fegetenv(fenv_t *env) { *env = 0; return 0; }
static int feholdexcept(fenv_t *env) { *env = 0; return 0; }
static int fesetenv(const fenv_t *env) { (void)env; return 0; }
static int feupdateenv(const fenv_t *env) { (void)env; return 0; }
#endif
