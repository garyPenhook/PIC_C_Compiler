; Every directive of the built-in assembler in an assembly module; `tests/hexasm.rs` compares its hex with `pic-as`'s.
#include <xc.inc>
#ifndef LATC0
 error "no bit names"
#endif
#include "directives.inc"
GLOBAL _go, _other, C_shared, C_n

#ifdef _PIC18
#define ACC ,c
#else
#define ACC
#endif

count SET 2
limit EQU 4

#ifdef _18F16Q41
PSECT udata_bank6
buffer: DS limit*2
PSECT udata_bank5
one:    DS 1
#else
PSECT udata_bank1
buffer: DS limit*2
PSECT udata_bank0
one:    DS 1
#endif
PSECT udata
many:   DS 40
#if defined(_PIC14E)
PSECT udata_shr
#else
PSECT udata_acs
#endif
quick:  DS 2

PSECT text_one,class=CODE,reloc=2,delta=DELTA
_go:
    banksel buffer
    load 5, buffer
    load STEPS, buffer+1
count SET count+1
    movlw count
    REPT count
    nop
    ENDM
    IRP v, 1, 2, <3+4>
    movlw v
    ENDM
    IRPC ch, 123
    movlw ch
    ENDM
    IF limit eq 4
    movlw 0x11
    ELSIF limit gt 4
    movlw 0x22
    ELSE
    movlw 0x33
    ENDIF
    ENDIF
    IF 0
    movlw 0x44
     IF 1
     movlw 0x45
     ENDIF
    ENDIF
    banksel(C_shared)
    movwf BANKMASK(C_shared)
    pagesel _other
    pagesel $
    fcall _other
    fcall far
    ljmp done
    PSECT text_one
done:
    return

PSECT text_two,class=CODE,reloc=2,delta=DELTA
_other:
    banksel(many)
    movlw low highword table
    movlw high table
    movlw low table
    movwf BANKMASK(one)
    call near
    goto $+4
    nop
near:
    return
#ifdef _PIC18
    align 8
#endif
    nop
far:
    retlw 0

PSECT data
table:
    db 1,2,3,4,5
    db "hello", 0
    dw 0x1234, table
    dw "ab"
    END
