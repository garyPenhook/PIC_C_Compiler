# Appendix B. Architecture Decision Records

Part of the [cpic C Compiler User's Guide](../MANUAL.md).

An *architecture decision record* (ADR) states one decision that shaped the compiler, why it was taken, and what would make
it worth reconsidering. They are in [`docs/adr`](../adr/) and are short. This appendix says, for each, what it means for
someone who *uses* the compiler, and whether the compiler does what the record says today. Where the record is older than the
code, the code and the manual are right and the record has a note saying what was built.

| ADR | Decision | Status | In this manual |
|---|---|---|---|
| [0001](../adr/0001-own-backend.md) | The compiler owns its back end, a crate in this repository | accepted, in use | 4.2, 7.2 |
| [0002](../adr/0002-whole-program-compilation.md) | Whole-program build, no object files | accepted, in use | 4.1, 4.2, 5.15 |
| [0003](../adr/0003-pointer-kinds.md) | Pointer kinds: data (16 bits), generic `const` (24 bits) | accepted; part built | 5.3.8, 11.7 |
| [0004](../adr/0004-frame-model.md) | Static overlaid frames; software stack for recursion | accepted, in use | 5.4.2, 5.7 |
| [0005](../adr/0005-64-bit-integers.md) | `long long` is an eight-byte object whose arithmetic is a library; the back end is unchanged | accepted, in use | 5.3.3 |
| [0006](../adr/0006-printf-and-varargs.md) | `printf` expanded at compile time; variable arguments in an area of the callee | accepted, in use | 5.8.5, 9.6.3 |
| [0007](../adr/0007-dialect-documented-first.md) | Implementation-defined behaviour is written down and tested | accepted, in use | 11, DIALECT.md |
| [0008](../adr/0008-software-return-stack.md) | Recursive routines keep return addresses on the software stack | accepted, in use | 5.7.3 |
| [0009](../adr/0009-address-taken-is-volatile.md) | An object whose address is taken is volatile | accepted, interim | 5.13 |
| [0010](../adr/0010-variable-length-arrays.md) | Variable length arrays come from a RAM pool used as a stack; the back end is unchanged | accepted, in use | 5.3.9, 5.7.4 |
| [0011](../adr/0011-linkage-in-the-front-end.md) | Several source files are linked in the front end | accepted, in use | 5.15 |
| [0012](../adr/0012-wide-and-signed-bit-fields.md) | Bit-fields up to the width of their type, and signed ones | accepted, in use | 5.3.7 |
| [0013](../adr/0013-bit-precise-integers.md) | `_BitInt(N)` is a front-end tag over an ordinary integer, up to 32 bits | accepted, in use | Appendix F |

---

## ADR 0001: its own back end

**Decision.** The optimiser, code generators, assembler driver and listing code are a crate (`crates/backend`) in this
repository, and the device description loader is another (`crates/devdesc`). The device descriptions are built into the
program.

**What it means for you.** The compiler builds and runs from this folder alone; no other source tree is needed.

**Status.** In use. The diagnostics of the back end have no `E-` codes and read `cpic: error: ...` (diagnostics reference).

## ADR 0002: whole-program compilation

**Decision.** Everything is compiled together as one program. There are no `.o` files, no archives and no link step beyond the
assembler's. The C library is C source that is compiled with the program.

**What it means for you.** The compiler knows every call, so it can overlay the variables of functions that are never active
at the same time, prove how deep the hardware return stack gets, remove functions nothing calls, and inline a function called
once. In return you cannot link a precompiled library: every source file of the program is named on the command line and compiled
each time.

**Status.** In use.

## ADR 0003: pointer kinds

**Decision.** Data memory and program memory are separate address spaces on the PIC18. A pointer therefore has a *kind*:

| Declared | Kind | Size | Holds |
|---|---|---|---|
| `T *` | data | 2 bytes | addresses in data memory |
| `const T *` | generic | 3 bytes | an address in either space; bit 23 set = data, clear = program (the encoding XC8 uses for its 24-bit pointers) |
| pointer to function | (see below) | 1 byte | the number of a function |

A pointer's size depends only on its declared type, never on what is assigned to it. Conversions: a data pointer converts to a
generic pointer implicitly; a generic pointer converts to a data pointer by a cast, and the compiler refuses it when the
source is a known program-memory address; dropping `const` warns. A string literal is the exception: used as a `char *` it
gets a copy in RAM (section 5.3.8.5).

**What it means for you.** A function that reads text through a `const char *` works on a string literal in program memory and on a
buffer in RAM, with the same code. A `const` table, structure or `float` made of constants lives in program memory and costs no RAM (section 5.3.13.1). A function that
*writes* through a pointer takes a plain `T *`, which can only point into RAM. See section 5.3.8.

**Status.** Part built. The record also describes `__rom` and `__ram` qualifiers and 2-byte "flash" pointers; the qualifiers
are checked but do not change a pointer's size, and there are no 2-byte flash pointers. The record says function pointers are 2 or 3 bytes; the compiler uses one byte
holding the function's number (see `DIALECT.md`), so that every call stays a direct call and the whole-program properties hold.

## ADR 0004: frame model

**Decision.** A function's parameters, locals and result are at fixed addresses, and the compiler overlays the frames of
functions that are never active together. Recursive functions use the software stack instead.

**What it means for you.** No stack pointer arithmetic on ordinary calls, so calls are fast and small and the RAM use is known at
build time. A local variable does not keep its value between calls (use `static` if you need that), and the address of a
local is valid only while its function is active and no other function that shares its RAM has run.

**Status.** In use. The record mentions a `__reentrant` qualifier; none is needed or provided, since the compiler finds
recursion itself.

## ADR 0005: 64-bit integers

**Decision.** C requires `long long` of at least 64 bits. The back end has widths of 8 to 32 bits, and is left alone: `long long` is an eight-byte object (low word first) that is copied like a structure, and its
arithmetic is done by C routines in `include/__ll.h`, added to a program that has `long long` in it, the way the floating-point
library is. Each operator calls a routine with the addresses of its operands and of a hidden temporary for the result.

**What it means for you.** `long long`, `unsigned long long`, the `ll` suffix, `int64_t` and `uint64_t`, `%lld` in `printf` all
work. A 64-bit operation costs a call and some copying, so it is slow and large next to `long`: keep `long` where 32 bits are
enough. A 64-bit access is not atomic, and the routines are shared like any function, so a program may not use `long long`
arithmetic in an interrupt routine and in the main line. (Since then the compiler copies the routines for an interrupt routine
that shares them, section 5.9.4.)

**Status.** In use. The record planned a 64-bit width in the IR; the library approach does the same job without touching the
back end.

## ADR 0006: printf and varargs

**Decision.** A call of `printf`, `sprintf` or `snprintf` with a string-literal format is expanded at compile time into calls of one routine
per conversion. A format that is not a literal is an error with a suggested remedy. A function you write yourself may be
variadic (amended 2026-12-04): each call stores its variable arguments, promoted, in an area of the called function, and
`<stdarg.h>` reads them from there.

**What it means for you.** Smaller code than a run-time format interpreter, and format mistakes are found when you compile.
The price is that the format of these three cannot be chosen at run time;
`vprintf`, `vsprintf` and `vsnprintf` read theirs then (section 9.6.5). Your own variadic functions work as in C, except that one cannot be
called through a function pointer; each takes RAM for the most variable arguments any call passes. See sections 5.8.5 and
9.6.3, and Appendix A.4.

**Status.** In use for integers, characters, strings and `%f`, and for variadic functions.

## ADR 0007: the dialect is written down first

**Decision.** Every choice the C standard leaves open (the width of `int`, whether plain `char` is signed, what a shift by too
large a count does, ...) is recorded in `docs/DIALECT.md` with its source and a test, before code depends on it. Changing a row
needs a new ADR.

**What it means for you.** The behaviour in chapter 11 will not change silently. When it does change, the changelog
says which row and why.

**Status.** In use.

## ADR 0008: return addresses of recursive routines on the software stack

**Decision.** A function that can call itself keeps its return address on the software stack as well as its variables, so recursion
depth is bounded by RAM and not by the 31-level hardware stack (on the PIC18F27Q10; see the record for the page of the data
sheet). The function checks on entry that there is room for one more level and, if not, sets the stack-overflow flag and resets the
processor, as a hardware stack overflow does with the stack-overflow reset enabled. Interrupts are masked for the few
instructions that move the return address.

**What it means for you.** Recursion works to a depth you choose with `--stack-size`, and a runaway recursion resets the part rather
than corrupting memory. You can tell afterwards that it happened by reading the stack-overflow flag in `PCON0`. The compiler
cannot calculate the depth for you. Raw assembly that returns by itself inside a recursive function is an error.

**Status.** In use.

## ADR 0009: an object whose address is taken is volatile

**Decision.** Until the back end's passes are audited for aliasing, every object whose address is taken (`&x`, an array used as a
value, `&a[i]`) is treated as `volatile` by every optimisation.

**What it means for you.** Correct code for every program the compiler accepts, at some cost in size and speed for such objects:
every access is made, none is merged or removed. If you need a table to be fast, index it directly instead of decaying it to a
pointer in the hot path.

**Status.** Accepted as an interim rule; the audit is on the list of open work.

## ADR 0010: variable length arrays come from a RAM pool

**Decision.** An automatic array whose size is known only at run time takes its bytes from a pool of RAM that is used like a
stack; the back end is unchanged.

**What it means for you.** `int a[n];` works in a function. You choose the size of the pool with `--vla-size`, and an array
that does not fit resets the part. See section 5.3.9.

**Status.** In use.

## ADR 0011: several source files are linked in the front end

**Decision.** Each source file is preprocessed and parsed on its own and lowered into the one program; names with external
linkage are shared, and so is one copy of everything the built-in headers define.

**What it means for you.** Ordinary C projects of several files work: headers with `extern` declarations, `static` names that
are each file's own. See section 5.15.

**Status.** In use.

## ADR 0012: wide and signed bit-fields

**Decision.** A bit-field may be as wide as its type. One of up to 8 bits is laid out as XC8 does, inside one byte; a wider one
starts a byte and takes as many as it needs. A field of plain `int` is unsigned, as in XC8; any other field has the signedness
of its type, so `signed int x : 4` holds -8 to 7.

**What it means for you.** Source written for XC8 compiles to the same layout. Fields XC8 refuses, wider than 8 bits or
signed, work as the standard says. See section 5.3.7.

**Status.** In use.

## ADR 0013: bit-precise integers

**Decision.** `_BitInt(N)` (C23) is held in the smallest of 8, 16, 24 and 32 bits that has room, always as its value, and every
operation is done in that integer and wrapped to N bits. The back ends do not know the type. The widest is 32 bits, not the 64
C23 asks.

**What it means for you.** `unsigned _BitInt(3)` wraps at 3 bits, is not promoted, and takes one byte. `_BitInt(33)` and wider are
refused. See Appendix F.

**Status.** In use.
