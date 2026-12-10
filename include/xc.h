/* <xc.h>, for source written for MPLAB XC8: <cpic.h> and the macros by which such source knows its compiler. */
#ifndef _XC_H_
#define _XC_H_

#ifndef __dsPIC33__
#define __XC8 1
#define _XC8_VERSION 4000
#ifdef __PIC16__
/* XC8 v4.00 defines these for the PIC10/12/14/16 parts (DS-50002737L table 5-16; checked with xc8-cc -E) */
#define __PICC__ 1
#define __PICCPRO__ 1
#else
#define __PICC18__ 1
#endif
#endif

#include <cpic.h>

#endif
