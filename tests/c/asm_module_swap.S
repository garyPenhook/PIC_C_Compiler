/* the assembly module of asm_module.c; preprocessed, being a .S file */
#include <xc.inc>
#define ENTRIES 8

GLOBAL _swap, _sum, _count_up
GLOBAL C_left, C_right, C_table, C_total, C_calls

PSECT udata_acs
held:   DS 1
index:  DS 1
#if defined(_18F04Q41) || defined(_18F05Q41) || defined(_18F06Q41) || defined(_18F14Q41) || defined(_18F15Q41) || defined(_18F16Q41)
PSECT udata_bank5              ; data memory starts at 0500h, below it are the registers
#else
PSECT udata_bank0
#endif
scratch: DS 64

PSECT modtext,class=CODE,reloc=2,delta=1
_swap:
    movff C_left, held
    movff C_right, C_left
    movff held, C_right
    ; overwrite every byte this module owns
    lfsr 0, scratch
    movlw 64
    movwf index, c
fill:
    setf POSTINC0, c
    decfsz index, f, c
    bra fill
    return

_sum:
    lfsr 0, C_table
    movlw ENTRIES
    movwf index, c
    banksel C_total
    clrf BANKMASK(C_total), b
    clrf BANKMASK(C_total+1), b
next:
    movf POSTINC0, w, c
    addwf BANKMASK(C_total), f, b
    movlw 0
    addwfc BANKMASK(C_total+1), f, b
    decfsz index, f, c
    bra next
    return

_count_up:
    banksel C_calls
    incf BANKMASK(C_calls), f, b
    return
    END
