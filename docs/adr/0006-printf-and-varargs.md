# ADR 0006 — Compile-time-specialised printf; no varargs in v1 (D6)

Status: accepted 2026-12-01; amended 2026-12-04 (varargs, below)

## Decision
`printf` family functions are specialised at compile time from constant format strings.
A non-constant format is an error with a fix-it. User-defined variadic functions are not supported in v1.

## Plain conversions, 2026-12-10
A conversion with no flags and no width (for `u x X`, also one padded with zeros alone) is expanded to a small routine for
that conversion in place of the general formatter. When the whole program has no `sprintf` and uses no count of a `printf`,
`__pf_out` is lowered to a plain call of `putch`. The small routines keep their state in locals, because a `putch` that
formats with `sprintf` may call them while they run. The dsPIC33 has no small numeric routines, because its code
generator keeps routines that nothing calls.

## Why
The static-frame ABI has no place for a variable argument list. Specialisation gives smaller code than a run-time
format parser and moves failures to compile time.

A call is expanded into a call for each piece of the output, so the arguments are first evaluated into temporaries, which
the calls of one function share: otherwise one could be computed between two pieces, after the output, `putch` or another
`sprintf` had changed what it depends on.

## Revisit when
A project needs run-time formats. Then add an opt-in software-stack varargs implementation (`#option FullPrintf`).

## Varargs, built 2026-12-04
User-defined variadic functions and `<stdarg.h>` are supported now, without a run-time `printf`; `printf` and `sprintf` stay
specialised.

* A variadic function has a hidden parameter, `<function>__VA`, an area of bytes in its own frame like its other parameters. A
  call stores its variable arguments there, after the default argument promotions (C99 6.5.2.2p6-7: `char`, `short` and
  `_Bool` become `int`; `float` is already `double`; arrays and functions become pointers), one after the other with no
  padding, as part of the call, so they are evaluated with the other arguments. The whole program is compiled at once (ADR
  0002), so the area is as large as the most any call passes.
* A pointer to an object among the variable arguments is stored as a generic pointer (ADR 0003, 3 bytes): a data pointer is
  converted as it would be by assignment. `va_arg` of a pointer to `const` reads it as it is; `va_arg` of a data pointer
  reads the generic pointer and converts it to a data pointer (in a hidden variable, whose address `__builtin_va_arg`
  gives). So the two sides need not agree on `const`, which C programs commonly do not (a string literal is `char *` in C,
  and read so; before 2026-12-06 such a program read 2 bytes of a 3-byte argument, silently). A program-memory address has
  no data form: a string literal passed to a function that has, or reaches a function that may be handed its list and has, a
  `va_arg` of a data pointer is passed as the address of its copy in RAM (ADR 0003). That is only known once the whole
  program is lowered, so the program is then lowered a second time, and the call is made with the copy. A call that passes
  another address known to be in program memory (a `const` object, written as the argument) to a function whose every
  pointer `va_arg` takes a data pointer is refused (`E-TYPE`), and any other pointer to `const` passed to a function with
  such a `va_arg`, or to one whose list may be handed to a function with one (one without `...`, or with a `va_list`
  parameter), is warned about (`W-PTR-QUAL`), as the same conversion by assignment is. Which `va_arg` takes which argument
  is not followed, so the check is per function: a function that takes some pointers as data and some as `const` warns at
  every call passing a pointer to `const`. A pointer taken with `va_arg` of an integer type (undefined in C) worked while
  data pointers were 2 bytes; it no longer does.
* On the dsPIC33, which reads a word only at an even address, each variable argument takes a whole number of words (a
  generic pointer 4 bytes, the last unused) and the area is on an even address, so that every argument starts on one; on
  the PIC18 and PIC16 they are packed. (Before 2026-12-06 a word after an argument of odd size, such as `f(n, "abc", 5)`,
  was read at an odd address and trapped.)
* `va_list` is `unsigned char *`. `va_start(ap, last)` points it at the area; `va_arg(ap, T)` reads a `T` there and moves past
  it; `va_copy` is an assignment and `va_end` does nothing. They are macros over two built-ins, `__builtin_va_start` and
  `__builtin_va_arg`, which check that `va_start` is in a variadic function (`E-VA`), name its last parameter (`W-VA`), and that
  `T` is a promoted type (`E-TYPE`).
* The area's address is taken, so it is volatile (ADR 0009). A recursive variadic function works: the back end saves the frame
  of the caller, the area included, around a call that can come back to it (ADR 0004, 0008).
* A call through a pointer to a variadic function is refused (`E-UNSUPPORTED`): the dispatcher of a signature (DIALECT.md) does
  not know which function's area to fill.

## Run-time formats, 2026-12-12
`snprintf` with a literal format is expanded like `sprintf`. In a program that has it or `vsnprintf`, `__pf_out` is lowered
to a call of `__pf_out_n`, which counts the room left, so other programs carry no check. `vprintf`, `vsprintf` and
`vsnprintf` cannot be specialised, as their format is not known: `<stdio.h>` has an interpreter for them over the same
routines. Its floating conversions are emptied unless the program passes a `float` to a variadic function, and the header
names no floating type, which would bring the float library into every dsPIC33 program. This replaces the opt-in proposed
under "Revisit when": a program pays for the interpreter only by calling one of the three functions.
