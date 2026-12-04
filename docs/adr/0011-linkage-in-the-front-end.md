# ADR 0011 — Several source files are linked in the front end

Status: accepted 2026-12-03

## Context
ADR 0002 keeps the program whole. A project of more than one `.c` file therefore has to become one `Program` before the back
end sees it. Joining the text of the files would not do: two files include the same headers, and each may have `static` names,
tags, typedefs and macros that mean something else in the other.

## Decision
Each file is preprocessed and parsed on its own and lowered in turn into the one program (`src/link.rs`).

* A file has its own macros, file scope, tags, typedefs and structure types. Names with external linkage are entered in a
  table and brought into the scope of a later file when it declares them, with the type as that file spells it.
* Declarations in different files must be compatible (C99 6.2.7): structures are compared by tag, member names, offsets and
  types. A disagreement is `E-REDECL`; a second definition of a function or object is `E-REDECL`, tentative ones included.
* A name that is used and defined in no file is `E-UNDEF`.
* The `static` functions and objects of the headers built into the compiler, the floating-point and 64-bit libraries among
  them, are shared: the first file that defines one gives the program its copy. So `rand` and `srand` see one state, and a
  routine two files use is in program memory once. The same holds for a plain `inline` definition in a shared header.
* A declaration `extern const T x[]` of a table of integers puts `x` in program memory at once and the definition fills in
  the bytes, so where a table lives does not depend on the order of the files.

## Consequences
* The back end is unchanged but for not writing a table without bytes (one declared, never defined, never used).
* The user's own `static` functions in a header are, as C says, a copy per file.
* The order of the files can change the layout of the image, never what the program does.

## How to reverse
Not planned: it follows from ADR 0002.
