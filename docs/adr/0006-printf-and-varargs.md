# ADR 0006 — Compile-time-specialised printf; no varargs in v1 (D6)

Status: accepted 2026-12-01; amended 2026-12-04 (varargs, below)

## Decision
`printf` family functions are specialised at compile time from constant format strings.
A non-constant format is an error with a fix-it. User-defined variadic functions are not supported in v1.

## Why
The static-frame ABI has no place for a variable argument list. Specialisation gives smaller code than a run-time
format parser and moves failures to compile time.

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
* `va_list` is `unsigned char *`. `va_start(ap, last)` points it at the area; `va_arg(ap, T)` reads a `T` there and moves past
  it; `va_copy` is an assignment and `va_end` does nothing. They are macros over two built-ins, `__builtin_va_start` and
  `__builtin_va_arg`, which check that `va_start` is in a variadic function (`E-VA`), name its last parameter (`W-VA`), and that
  `T` is a promoted type (`E-TYPE`).
* The area's address is taken, so it is volatile (ADR 0009). A recursive variadic function works: the back end saves the frame
  of the caller, the area included, around a call that can come back to it (ADR 0004, 0008).
* A call through a pointer to a variadic function is refused (`E-UNSUPPORTED`): the dispatcher of a signature (DIALECT.md) does
  not know which function's area to fill.
