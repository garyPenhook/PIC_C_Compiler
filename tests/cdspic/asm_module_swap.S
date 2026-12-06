/* the assembly module of asm_module.c; preprocessed, being a .S file. It may change W0-W7 and must keep W8-W15. */
        .section .bss,bss
held:   .space 2
scratch: .space 8

        .text
        .global _swap, _sum, _count_up
        .global C_left, C_right, C_table, C_total, C_calls

_swap:
        mov.b   C_left, WREG
        mov     W0, held
        mov.b   C_right, WREG
        mov.b   WREG, C_left
        mov     held, W0
        mov.b   WREG, C_right
        mov     #scratch, W1                    ; the module overwrites every byte it owns
        mov     #0xFFFF, W0
        repeat  #3
        mov     W0, [W1++]
        return

_sum:
        clr     W0
        mov     #C_table, W1
        mov     #8, W2
1:      mov.b   [W1++], W3
        ze      W3, W3
        add     W0, W3, W0
        dec     W2, W2
        bra     nz, 1b
        mov     W0, C_total
        return

_count_up:
        mov.b   C_calls, WREG
        inc.b   W0, W0
        mov.b   WREG, C_calls
        return
