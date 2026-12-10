/* <errno.h> (C99 7.5): the error number that the functions of <math.h> set. One object for the whole program, so a
   routine and its interrupt handlers share it. */
#ifndef _CPIC_ERRNO_H
#define _CPIC_ERRNO_H

#define EDOM 1
#define ERANGE 2
#define EILSEQ 3

#ifndef _CPIC_ERRNO_OBJECT
#define _CPIC_ERRNO_OBJECT
static int __errno_value;
#endif
#define errno __errno_value

#endif
