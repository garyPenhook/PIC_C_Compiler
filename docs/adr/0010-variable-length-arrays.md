# ADR 0010 — Variable length arrays: a RAM pool used as a stack, in the front end

Status: accepted 2026-12-02; extended 2026-12-14 to variably modified types

## Context
C99 has variable length arrays and C11 makes them optional. Every object of a program has its address fixed at build time (ADR 0004),
and the software stack of ADR 0008 holds only what recursive routines push around a call: neither can hold an object whose size
is known when its declaration is reached. The back end has no dynamic allocation.

## Decision
The front end carries them, as it carries `long long` (ADR 0005). The first variable length array of a program makes two
globals: `__vla_pool`, `--vla-size` bytes (256 by default), and `__vla_top`, the offset of its first free byte.

* A variably modified type is carried in the front end's types: an array level whose size is not a constant holds a hidden
  variable with the size of that level **in bytes**. It is worked out once, where the declaration (or cast, or `sizeof`) is
  reached, and for a parameter on entry to the function, from the parameters before it. `n` is converted to 16 bits (a wider
  size is compared whole first, and a negative one is a huge one), multiplied by the element's size, which may itself be such
  a variable, and a product past 65535 executes `RESET`. Indexing, pointer arithmetic and `sizeof` read the variable; the
  back end sees only integers and pointers.
* `T a[n];` then checks that size against what is left of the pool, points a hidden pointer variable at
  `__vla_pool + __vla_top` and adds the size to `__vla_top`. The name `a` is an array lvalue reached through that pointer (so
  `a[i]`, `a + i` and passing `a` are the paths pointers already take). The check executes `RESET` when it fails, as the
  software stack does.
* A scope that declares an array keeps `__vla_top` as it found it on entry (a hidden local, so a recursive function keeps one
  per activation) and puts it back when it ends. `break`, `continue` and `return` put back the value of the outermost scope
  they leave that has declared an array before that point in the text. A `goto` that leaves the scope of an array (out of its
  block, or back to before its declaration) sets `__vla_top` to where the first array it leaves starts; a forward `goto` is
  filled in once the label has been seen. A `for` is a scope of its own, for an array declared in its first clause.
* Any dimension may vary, in pointers, typedefs and parameters too (C23 requires these types even where it lets a compiler
  leave out the arrays). As C99 6.7.5.2 and 6.8.6.1 say, only a name without linkage has such a type, a variable length
  array is automatic, and no jump enters the scope of a name declared with one. It cannot be initialised (under C23 `= {}` zeroes it) or be a member.
  A parameter `int a[n]` is the pointer it always was, and that `n` is not evaluated.
* The pool and its offset are shared by the whole program, so a function an interrupt routine can reach may not declare an
  array (`E-VLA`).
* `__STDC_NO_VLA__` stays defined: an array larger than the pool resets the part, so a program should not take it that
  these arrays are there to the extent C99 had them.

## Why not
* *The software stack*: its pointer and frame layout belong to the back end, and a frame's size is fixed when the call is made.
* *`alloca`-style growth of the frame*: same reason, and the frames are overlaid statically.
* *Heap*: no allocator exists, and a stack discipline is what the lifetime of these arrays is.

## Cost
An array costs two compares (one for a byte element), a multiply when the element is wider than a byte, and four stores; a
pointer or typedef costs only the size. A size with a variably sized element is a 32-bit multiply. A scope that declares one costs
a store at its start and one at its end. A program with none pays nothing (no pool, no code).

## Revisit when
An array that grows past the pool for lack of RAM that the pool
could share with the software stack.

## Tests
`tests/c/vla.c` (sizes, structures, two dimensions, recursion, `return`, `break`, `continue`, a loop that takes more than the
pool in all), `vla_goto.c` (loops built with `goto`, and an array declared in a `for`), `vla_pool.c` (an array of exactly the pool, three times), `vla_trap.c` and `vla_trap_long.c` (the reset),
`vm_types.c` (the variably modified types), `tests/front.rs::variable_length_arrays_are_checked` and
`variably_modified_types_are_checked`.
