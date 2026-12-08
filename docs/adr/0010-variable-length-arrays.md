# ADR 0010 — Variable length arrays: a RAM pool used as a stack, in the front end

Status: accepted 2026-12-02

## Context
C99 has variable length arrays and C11 makes them optional. Every object of a program has its address fixed at build time (ADR 0004),
and the software stack of ADR 0008 holds only what recursive routines push around a call: neither can hold an object whose size
is known when its declaration is reached. The back end has no dynamic allocation.

## Decision
The front end carries them, as it carries `long long` (ADR 0005). The first variable length array of a program makes two
globals: `__vla_pool`, `--vla-size` bytes (256 by default), and `__vla_top`, the offset of its first free byte.

* `T a[n];` becomes: `n` converted to 16 bits (a wider size is compared whole first, and a negative one is a huge one), a check
  against `size / sizeof(T)`, `bytes = n * sizeof(T)`, a check against what is left, then a hidden pointer variable that points at
  `__vla_pool + __vla_top` and `__vla_top += bytes`. The name `a` is an array lvalue reached through that pointer (so `a[i]`,
  `a + i` and passing `a` are the paths pointers already take); `sizeof a` reads the hidden size variable. The two checks execute
  `RESET` when they fail, as the software stack does.
* A scope that declares an array keeps `__vla_top` as it found it on entry (a hidden local, so a recursive function keeps one
  per activation) and puts it back when it ends. `break`, `continue` and `return` put back the value of the outermost scope
  they leave that has declared an array before that point in the text. A `goto` that leaves the scope of an array (out of its
  block, or back to before its declaration) sets `__vla_top` to where the first array it leaves starts; a forward `goto` is
  filled in once the label has been seen. A `for` is a scope of its own, for an array declared in its first clause.
* Only the first dimension may vary, the element type has a constant size, and the object is automatic. Everything else the
  standard allows (a pointer to a variable length array, a variable inner dimension, a typedef, a parameter whose inner
  dimension varies) is refused with `E-VLA` or `E-UNSUPPORTED`. A parameter `int a[n]` is the pointer it always was.
* The pool and its offset are shared by the whole program, so a function an interrupt routine can reach may not declare an
  array (`E-VLA`).
* `__STDC_NO_VLA__` stays defined, because the subset is not the whole feature.

## Why not
* *The software stack*: its pointer and frame layout belong to the back end, and a frame's size is fixed when the call is made.
* *`alloca`-style growth of the frame*: same reason, and the frames are overlaid statically.
* *Heap*: no allocator exists, and a stack discipline is what the lifetime of these arrays is.

## Cost
An array costs two compares, a multiply when the element is wider than a byte, and three stores. A scope that declares one costs
a store at its start and one at its end. A program with none pays nothing (no pool, no code).

## Revisit when
A program needs a pointer to a variable length array, or an array that grows past the pool for lack of RAM that the pool
could share with the software stack.

## Tests
`tests/c/vla.c` (sizes, structures, two dimensions, recursion, `return`, `break`, `continue`, a loop that takes more than the
pool in all), `vla_goto.c` (loops built with `goto`, and an array declared in a `for`), `vla_pool.c` (an array of exactly the pool, three times), `vla_trap.c` and `vla_trap_long.c` (the reset),
`tests/front.rs::variable_length_arrays_are_checked`.
