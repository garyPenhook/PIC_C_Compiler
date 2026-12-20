# Plan: C++ (not started)

This is a study of what C++ support would take. Nothing in it is decided or scheduled. C stays the only language, and C11
stays the default.

## Where the work is

Nearly all of it is a new front end. The back end takes a resolved, structured IR (`crates/backend/src/ir.rs`): storage
places instead of names, a width on every expression, structured control flow. A class lowers to a structure, `this` to a
parameter, a reference to a `by_ref` parameter or a pointer. The optimiser, the three code generators, the assembler,
the linker and the device descriptions stay as they are.

| Part | Lines now | What C++ needs |
|---|---|---|
| `crates/backend` | ~46k | little: see the next section |
| `src/lex.rs`, `src/pp.rs` | ~3k | new tokens (`::`, `.*`, `->*`), keywords, raw strings, user-defined literals, `__cplusplus`, `>>` closing two template argument lists |
| `src/parse.rs` | ~2.4k | mostly new. C++ cannot be parsed without name lookup (declaration or expression, `T(x)`, `a < b > c`), so the parser needs scopes and tentative parsing |
| `src/expr.rs`, `src/lower.rs`, `src/ctype.rs` | ~13k | mostly new. `lower.rs` checks and lowers in one pass; C++ needs a checking layer before it for scopes and namespaces, overload resolution with ranked conversions, implicit member access, constructor and destructor calls, and template instantiation |

## What the back end still needs

* **Destructors on every exit of a scope**, including `return`, `break`, `continue` and `goto` out of a block. The front end
  can write the cleanup calls on each exit, since the IR's control flow is structured.
* **Constructors of static objects**: a list of calls that start-up makes before `main`. Destructors of static objects can be
  left out, because `main` does not return.
* **Mangled names** for overloads and namespaces in the assembly symbols, and classes, member functions and namespaces in
  the debug information (`dwarf.rs`), so that a debugger shows C++ names.
* **Virtual functions.** A pointer to function is one byte holding the function's number, and a call goes through a
  dispatcher per signature, which keeps the call graph exact (`DIALECT.md`, PLAN G4). A virtual table is then a table of
  bytes in program memory. The whole program is compiled at once, so every class is known: most virtual calls can be
  made direct, and each dispatcher holds only the overriders that exist. The sharing of RAM between frames keeps working.
  The limit of 255 address-taken functions counts virtual functions too.

## Left out

* **Exceptions**: unwind tables and a run-time library are too costly for an 8-bit part.
* **RTTI** and `dynamic_cast`.
* **The hosted library.** Only freestanding headers: `<type_traits>`, `<utility>`, `<array>`, `<span>`, `<limits>`,
  `<bit>`.

This is the usual embedded subset, as with `-fno-exceptions -fno-rtti`.

## Stages

Each stage is usable on its own. The language would be selected with `-x c++` or a `.cpp` source, and C programs must
compile to the same code as before.

1. **A better C**: references, `bool`, `true`, `false` and `nullptr` as keywords, namespaces, overloading and mangled names,
   default arguments, `enum class`, `constexpr` (built on the C23 constant evaluator), `extern "C"`. The C headers need
   `#ifdef __cplusplus` guards, and the device headers must pass C++'s stricter rules (no implicit conversion from
   `void *`, designated initialisers in member order).
2. **Classes**: member functions, access control, constructors and destructors, single inheritance, overloaded operators,
   placement `new`, and `new` and `delete` on the library's `malloc`.
3. **Virtual functions** and multiple inheritance (virtual tables, adjusting `this`).
4. **Templates**: argument deduction, specialisation, SFINAE or concepts, two-phase name lookup. This stage alone is likely
   as large as the first three together, and most existing C++ code (and the freestanding headers) needs it.

## Size (estimates)

* Stages 1 to 3: about 1 to 1.5 times the present C front end, so 20k to 30k new lines.
* With templates: 3 to 5 times the present front end.
* Compiling existing C++ libraries (Arduino style, `etl`) needs nearly all of C++17's templates, which is a very large
  project.

## Other ways considered

* **Translating C++ to C** (as Cfront did) and compiling the result with the present pipeline. It saves nothing that is
  hard: overload resolution and templates must still be written.
* **Clang as the front end**, with LLVM IR lowered to cpic's IR. That gives the whole language, but cpic would no longer be
  self-contained, LLVM's unstructured control flow would have to be made structured again, and the PIC extensions
  (`__at`, `__interrupt`, pointers to program memory, `__int24`) would be lost.

## Recommendation

Stages 1 to 3, in the compiler's own front end. Decide on templates later, by what users ask for.
