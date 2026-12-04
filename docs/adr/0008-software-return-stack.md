# ADR 0008 — Return addresses of recursive routines on the software stack

Status: accepted 2026-12-01. Amends ADR 0004 and the "Recursion depth" row of docs/DIALECT.md.

## Context
ADR 0004 put the frames of recursive routines on the software stack, but their return addresses stayed on the
hardware stack: 31 levels on the PIC18F27Q10, 16 on the enhanced mid-range parts. A deeper recursion reset the part.
The compiler cannot prove how deep a recursion goes. Its static check (`stack_depth`) counted a cycle of calls only
once, so it said nothing about recursion.

## Decision
The back end handles recursion this way:

* A routine that can call itself (`reach[f]` contains `f`) moves its return address to the software stack on entry and
  puts it back before `RETURN`. PIC18: MOVFF from TOSL/TOSH/TOSU, then POP; on exit, PUSH, then MOVWF to TOSU/TOSH/TOSL
  (MOVFF cannot write them) [DS40002043F 11.1.2.1, 11.1.2.4, p.110-112, p.657]. Enhanced mid-range: TOSL/TOSH and a DECF
  of STKPTR; on exit, an INCF and the writes [DS40002343F 9.5.1, p.52-53]. GIE is clear meanwhile, as both data sheets
  require. Its old value is kept in C, and the Q10's clear-and-retry loop is used. The mask is left out only when
  nothing can have enabled interrupts: no handler and no raw assembly.
* On the enhanced mid-range core a recursive call now moves the software-stack pointer past the frame before it writes
  the frame, so that an interrupt handler entering a recursive routine in between pushes above it.
* Raw assembly that returns by itself (`return`, `retlw`, `retfie`) inside a recursive routine is a build error: it
  would skip the routine's exit.
* Each routine then holds at most one hardware level, so `stack_depth` (and E-STACK) is sound again.
* On entry the routine checks that the software stack has room for one more level: the return address plus the most
  frame bytes it pushes before its next call (nested recursive calls in arguments add up). If not, it sets the part's
  stack-overflow flag and executes RESET. That is what a hardware overflow does with STVREN set. The flag survives
  RESET (PCON0 STKOVF, `R/W/HS`, "All Other Resets = q", DS40002043F p.93, DS40002343F p.79), so the program can tell
  what happened. The flag is set only where the pack marks it settable. The K22's STKFUL can only be cleared
  (DS40001412H p.67), so there the routine only resets.
* The software stack takes the largest block of RAM the layout leaves free, so recursion depth is bounded by free RAM.
  `cpic --stack-size N` (`Target::soft_stack`) fixes its size instead. A size too small for one level of some routine is a
  build error.
* Recursive routines are never inlined into their single caller, because their entry and exit work on their own
  return address.

## Cost
Counted from the PIC18 code: a recursive routine gains 21 words for entry, exit and trap (36 when the program has an
interrupt handler), and each call into it costs about 20 more cycles (about 35 with a handler). The report counts the
stack as used RAM (3232 bytes on the 27Q10 for `tests/c/recursion.c`).

## Revisit when
* A program needs RAM beside a recursion that the default stack would take: `--stack-size` is the answer for now.
* An interrupt handler calls a recursive routine: that case is not tested yet.

## Tests
`tests/c/recursion.c` (depth 200 and mutual recursion 150 deep), `tests/c/stack_overflow.c` (the trap and the flag),
`tests/cli.rs::stack_size_sets_the_software_stack`.
