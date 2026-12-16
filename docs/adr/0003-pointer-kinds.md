# ADR 0003 — Pointer kinds; compatibility rule gated (D3)

Status: accepted (IR shape); rule fixed 2026-12-01, gate T3 closed (source: XC8 v4.00 User Guide DS-50002737L, section 5.3.6.3 and 5.3.6.3.2, pp. 99-101)

## Context
Data memory and flash are different address spaces on PIC18 (FSR vs TBLPTR). C code passes `const char *` to both.

## Decision
1. The IR type carries a pointer kind from the start: `Ty::Ptr(Box<Ty>, PtrKind)` with `Data`, `Flash`, `Generic`.
   This is the expensive part to change later, so it is fixed now.
2. The mixing and conversion rule is NOT decided here. Gate T3, before M3:
   read the XC8 user's guide sections on pointers and `const`, write the rule into this ADR, and add a test per kind mix.
   Default when the gate passes: follow the documented XC8 behaviour.

## Rule (gate T3, closed)
XC8 infers a pointer's class from the whole program unless local optimisation is selected, in which case the class
comes from the declaration alone (guide 5.3.6.3.2). cpic always uses the declaration-only model: the size of a
pointer never depends on what is assigned to it, which keeps separate reasoning about the code possible (D2 allows
this because the whole program is known, but predictability is worth more than the last byte).

| Declared | Kind | Size (PIC18) | May hold |
|---|---|---|---|
| `T *`, `__ram T *` | Data | 2 bytes | addresses of data-memory objects only; a program-memory address is an error |
| `__rom T *` | Flash | 2 bytes, 3 if the part has more than 64 KB of program memory | program-memory objects only; a data address is an error |
| `const T *` | Generic | always 3 bytes | either space; the address carries its space (below) |
| function pointer | n/a | 2 or 3 bytes by program size | functions only; never interchangeable with data pointers (5.3.6.4) |

* Conversions: Data to Generic and Flash to Generic are implicit. Generic to Data or Flash needs a cast, which is
  an unchecked reinterpretation. `const T *` to `T *` drops a qualifier and warns, as in C.
* Integers: assigning a non-zero integer to a pointer is a warning (5.3.6.5); a null pointer constant is accepted.
  `ptr == integer` other than null is a warning. Relational comparison and subtraction of pointers into different
  objects is undefined in C and is not diagnosed.
* Generic encoding is an implementation choice, visible only through casts to integers and to `_PTR3_ADDR_MASK`
  (not provided). **Verified 2026-12-01** against `/opt/microchip/xc8/v4.00/docs/MPLAB_XC8_C_Compiler_User_Guide_for_PIC.pdf`
  (DS-50002737L), 5.3.6.3.1, PDF p.100. XC8's own encodings, for reference:
  * PIC18 16-bit mixed pointer: any address above the highest data-space address is a program-memory object; otherwise
    it is a data-memory object. (The guide does not say how a program address is mapped into that range.)
  * PIC18 24-bit mixed pointer: bit 23 **set** = data memory, bit 23 **clear** = program memory; the remaining bits are
    the full address in that space. `_PTR3_ADDR_MASK` strips the space bit. The sense is the opposite of Baseline/Mid-range
    (where bit 15 set = program), chosen by XC8 "for efficiency reasons".
  * **Decision (2026-12-01): cpic's generic pointer is always 3 bytes and uses XC8's 24-bit encoding**: bit 23 set =
    data space, clear = program space, low bits = the address in that space. Data to Generic ORs in bit 23; Flash to
    Generic zero-extends. A generic pointer is therefore never 2 bytes, whatever the part's flash size. The 16-bit
    mixed encoding is not used.
* Not covered here: `__far`, `__eeprom` pointers (M5).

## Implemented (M3b)
Generic pointers exist as `const T *` (3 bytes). `__rom`/`__ram` pointers and the 2-byte Flash kind are not implemented yet;
the front end has Data (`T *`) and Generic (`const T *`) only. Conversions: Data to Generic ORs in bit 23 (null stays 0);
Generic to Data truncates, and is an error when the source is a known program-memory address, other than a string literal:
C types a literal `char[]`, so one converted to a data pointer gets a copy in RAM, filled at start-up. Reads through a generic pointer
test bit 23; an integer cast to a generic pointer is taken as a data address (a program-memory address can only come from
an object); stores through one do not exist (the pointee is const). Back end: `St::FlashSeekAt` (PIC18 only).

## Consequences
* M3 may start.
* Each row of the table gets a front-end test (accepted and rejected assignments) before code generation exists.

## Amendment (2026-12-09): a flash-only pointer is two bytes on a small part

The rule above keeps the *declared* size of a pointer at three bytes, and that stays: the size of an object, of a
structure holding a `const T *` and of a parameter as seen from outside the program does not change. What changes is the
storage of a compiler-visible scalar (a local, a parameter, a compiler temporary) that the whole-program analysis
`opt::pointer_spaces` proves holds only program-memory addresses. On a PIC18 with at most 64 KB of program memory every
such address fits 16 bits (bit 23 is clear and bits 16 to 22 are zero), so the variable is kept in two bytes: a load
reads the two bytes and zero-extends, an assignment, increment or call argument keeps the low 16 bits, and `FlashSeekAt`
of such a value clears TBLPTRU instead of loading it.

The analysis is the one that already removes the data-space arm of a dereference, so nothing new is assumed: the
variable's address is never taken, no inline assembly names it, it is not in a `Save`, every write is a whole assignment,
an increment or the argument of a call to a routine reached only from its call sites, and every value written is a
program-memory address (a string literal or another such variable plus an integer). The null pointer is not one (it joins
to either space), so a pointer that can be null is not narrowed. A variable read or written other than as the whole value
(a byte of it, a shifted part) is not narrowed. A routine's result is not narrowed. A part with more than 64 KB of
program memory, and the dsPIC33, keep three bytes (`Program::flash_small`).

The exception is a `const` object placed with `__at` above 0xFFFF (the ID locations, a configuration word): a program that
gives a pointer such an address narrows no program-memory pointer.

This is the narrowing XC8 does by whole-program inference (guide 5.3.6.3.2), done only where cpic can prove it, and only
in the two ways it helps: a smaller frame and no third byte to load, step or pass.

## Amendment (2026-12-09, second): one byte when the tables share a page

A two-byte pointer of the amendment above is kept in one byte (`opt::narrow_bytes`) when the constant tables and strings of
the program, all of them, are at most 254 bytes. The code generator then places them together, after the code, and pads
before them only when they would cross a 256-byte page; every seek of such a pointer loads TBLPTRL from it, TBLPTRH with
`high(first table)` and clears TBLPTRU (XC8 loads TBLPTRH once at start-up; cpic does not, because other code sets the
table pointer). A pointer qualifies when every value it is given is the address of a table or another such pointer moved
by an integer (not a constant address, not the result of a call), and it is used only as the address of a seek or to give a
value to another such pointer or parameter. A comparison, a difference or a store in a wide variable needs the whole
address, so the pointer keeps two bytes. The padding costs flash, so `cpic` builds the program both ways and keeps the
smaller image; `CPIC_FORCE_BYTE_PTR` keeps the one-byte form whatever the size, for the tests of the padding.

## Amendment (2026-12-09, third): tables of string addresses, and data-only pointers

A `static const` array of string literals (`static const char *const names[] = { "a", "b" }`, null entries allowed) on a
PIC18 or an enhanced mid-range PIC16 is a table in program memory. Its entries are the addresses of the strings, three bytes
each (a generic pointer to program memory), written by the code generator once the tables are placed (`FlashObj::relocs`);
in RAM the table would cost a start-up copy of every entry and its bytes. A load from it is known to be an address of
program memory, so a pointer that holds nothing else takes two bytes on these parts (the amendment above; on the enhanced
mid-range core the two bytes are the FSR value of the program word, with bit 15 set). An array with non-constant pointers, or
one that is not `const`, stays in RAM. A table of 3-byte pointers on a dsPIC33 is in RAM and is not covered (see below).

A pointer that only ever holds addresses of data keeps the two bytes of the address, on every part: the third byte is the tag
that told data from program memory, and it goes with the test that read it. It qualifies only where no use needs the tag, which
`opt::keep_pointers` checks (the pointer is used only as the base of an access, in an address computed from it, or to give a
value to another such pointer or parameter; a comparison, a difference, a store in a wide variable or any use the scan does
not account for keeps the three bytes).

On the dsPIC33 a table of 3-byte pointers is in RAM, and every other entry starts at an odd address, as do elements of
`__uint24` arrays. A word move there raises an address error trap (DS70005399D 4.2.2). Where a program has such an array
(`ir::Program::odd_elems`), the code generator moves words byte by byte through a pointer, and by an index that it cannot
show to be even. `tests/c/flash_ptr_table.c` and `tests/cdspic/odd_elements.c` run these.

## Amendment (2026-12-12): constant aggregates and floats in program memory

A `const` object with a constant initialiser is in program memory when it is made of integers and `float`s, in arrays,
structures and unions (`flash_ok`). This depends on the type alone, so that an `extern` declaration and the definition
agree. One that also holds pointers is placed there only when its definition is the first declaration seen and every pointer
is null, a function number, or the address of a table (`FlashObj::relocs`, PIC18 and enhanced mid-range). `long long` and
`volatile` members keep an object in RAM. An element of such a table may start at an odd address (`FlashObj::packed`), which
the dsPIC33 reads byte by byte.

## How to reverse
The rule is a front-end change only. The kind field is already in the IR.
