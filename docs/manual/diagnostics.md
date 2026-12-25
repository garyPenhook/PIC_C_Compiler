# 10. Error and Warning Messages

Part of the [cpic C Compiler User's Guide](../MANUAL.md).

This chapter lists every message the compiler gives: those without a code first (section 10.2), then each error and warning
by its code, with an example that causes it, what the compiler says, and what to do. Chapter 10 of the XC8 guide is the
same kind of list for XC8's numbered messages.

## 10.1 How a diagnostic reads

```
example.c:4:12: error[E-DECL]: 'conter' is not declared
        return conter;
               ^^^^^^
  = help: did you mean 'counter'?
```

* **Position** `file:line:column`. The file is the one the text came from, which may be a header.
* **Severity** `error` or `warning`. An error stops the build: nothing is written, and the last line says `cpic: N errors; nothing was written`. A warning is reported and the build goes on.
* **Code** in brackets. Errors start with `E-`, warnings with `W-`. The code is stable; the wording of the message may be improved. Use the code when you search this manual or report a problem.
* **Source line and caret** the line, with `^` under the token the message is about.
* **Notes and help** lines starting `=` or `note:` give a related position (for example the first declaration of a name) or say what to do.

Diagnostics come out in source order. The compiler goes on after most errors to report more of them, but after a syntax error it stops checking types (a damaged tree gives misleading follow-on errors), so fix errors from the top.

## 10.2 Messages that do not have a code

These are reported by the driver after the front end has accepted the program, or by the programs it runs.

| Message | Meaning |
|---|---|
| `cpic: N error(s); nothing was written` | the last line when the front end found errors |
| `cpic: error: the program needs N bytes of program memory but the device has M` | the image is larger than the device's program memory. Remove code, or use a device with more |
| ``cpic: error: the software stack (N bytes) has no room for one level of the recursive routine `f`, which needs M`` | `--stack-size` is too small for one level of a recursive routine; give it more, or leave the size to the compiler |
| ``cpic: error: out of data RAM placing `C_name` (N bytes)`` | the objects of the program do not fit in the RAM of the part; the one named is the first that found no room. Make objects smaller, make tables `const` so that they go to program memory, or use a part with more RAM (section 5.4.2) |
| `cpic: error: ...` (others) | the back end refused the program; the text says why. Messages that start `internal:` are faults of the compiler: please report them with the source |
| `cpic: the hardware return stack can need N levels but the device has M` | the deepest nesting of calls (with recursion held to one level, ADR 0008) is more than the return stack of the device. Call fewer levels deep, or let the compiler inline by calling a function from one place |
| `cpic: warning: device pack NAME VERSION is not installed; using ...` | the pack version the device description names is missing, and another installed version is used (section 4.7.2) |
| `cpic: error: the built-in assembler failed`, `pic-as: ...` | a message from the assembler or linker (section 4.5.3). With the assembly the compiler writes, one means a fault of the compiler: please report it |
| `cpic: no --device given`, `cpic: unknown option ...`, `cpic: no source file` | command-line mistakes (section 4.1) |
| `cpic: unknown device NAME; the PIC18, PIC16 and dsPIC33 parts described are ...` | the part named with `--device` has no description; the message lists the parts that have one (section 4.6.1) |
| `cpic: FILE is an assembly include file ...` | a `.inc` file was named on the command line (section 4.1) |
| `cpic: FILE has the same name as ...` | an assembly module has the name of the output's assembly file, or of another module (section 5.12.4) |

## 10.3 Index


**Errors:** [`E-SYNTAX`](#e-syntax), [`E-LEX`](#e-lex), [`E-PP`](#e-pp), [`E-PP-INCLUDE`](#e-pp-include), [`E-PP-ERROR`](#e-pp-error), [`E-DECL`](#e-decl), [`E-REDECL`](#e-redecl), [`E-UNDEF`](#e-undef), [`E-TYPE`](#e-type), [`E-LVALUE`](#e-lvalue), [`E-CONST`](#e-const), [`E-STATIC-ASSERT`](#e-static-assert), [`E-INIT`](#e-init), [`E-ARGS`](#e-args), [`E-INDEX`](#e-index), [`E-CASE`](#e-case), [`E-LABEL`](#e-label), [`E-STMT`](#e-stmt), [`E-MAIN`](#e-main), [`E-ISR`](#e-isr), [`E-CONFIG`](#e-config), [`E-DELAY`](#e-delay), [`E-PRINTF`](#e-printf), [`E-DEPTH`](#e-depth), [`E-GENERIC`](#e-generic), [`E-ALIGN`](#e-align), [`E-VLA`](#e-vla), [`E-VA`](#e-va), [`E-UNSUPPORTED`](#e-unsupported)

**Warnings:** [`W-OVERFLOW`](#w-overflow), [`W-INIT`](#w-init), [`W-C23`](#w-c23), [`W-PTR-TYPE`](#w-ptr-type), [`W-REDECL-TYPE`](#w-redecl-type), [`W-INLINE`](#w-inline), [`W-PTR-INT`](#w-ptr-int), [`W-PTR-SIGN`](#w-ptr-sign), [`W-PTR-QUAL`](#w-ptr-qual), [`W-PTR-CMP`](#w-ptr-cmp), [`W-RETURN`](#w-return), [`W-RETURN-LOCAL`](#w-return-local), [`W-SHIFT`](#w-shift), [`W-DIV0`](#w-div0), [`W-BOUNDS`](#w-bounds), [`W-UNUSED`](#w-unused), [`W-DECL`](#w-decl), [`W-MULTICHAR`](#w-multichar), [`W-TRIGRAPH`](#w-trigraph), [`W-AT`](#w-at), [`W-PERSISTENT`](#w-persistent), [`W-SECTION`](#w-section), [`W-PRINTF`](#w-printf), [`W-CONFIG`](#w-config), [`W-PP-WARNING`](#w-pp-warning), [`W-PP-REDEF`](#w-pp-redef), [`W-VA`](#w-va), [`W-DEPRECATED`](#w-deprecated), [`W-NODISCARD`](#w-nodiscard)


## 10.4 Errors

### E-SYNTAX

**Syntax error.** The text is not valid C at this point: a token is missing, extra or out of place. The message names what was expected and what was found. The error is usually reported at the first token after the mistake, so look at the end of the previous line too (a missing `;` shows up on the next statement).

Example:

<!-- check: error E-SYNTAX -->
```c
int main(void)
{
    int x = ;
    return x;
}
```

The compiler says:

<!-- check: output -->
```
example.c:3:13: error[E-SYNTAX]: expected an expression but found ';'
        int x = ;
                ^
cpic: 1 error; nothing was written
```

**What to do.** Fix the line the caret points to, or the one before it. After a syntax error the compiler does not go on to check types, so other errors may appear once this one is fixed.

### E-LEX

**Lexical error.** A character sequence cannot be a token: an unterminated string or character constant, or a stray character.

Example:

<!-- check: error E-LEX -->
```c
char *s = "abc;
int main(void) { return 0; }
```

The compiler says:

<!-- check: output -->
```
example.c:1:11: error[E-LEX]: missing terminating " character
    char *s = "abc;
              ^^^^^
cpic: 1 error; nothing was written
```

**What to do.** Close the quote. A string cannot continue onto the next line without a `\` at the end of the line.

### E-PP

**Preprocessor error.** A directive is malformed or unbalanced: `#if` with no `#endif`, `#else` after `#else`, a bad `#if` expression, a macro called with the wrong number of arguments, a floating-point constant in `#if`.

Example:

<!-- check: error E-PP -->
```c
#if 1
int main(void) { return 0; }
```

The compiler says:

<!-- check: output -->
```
example.c:2:28: error[E-PP]: unterminated conditional directive
    int main(void) { return 0; }
                               ^
cpic: 1 error; nothing was written
```

**What to do.** Check the directive structure. The message says which directive and what is wrong.

### E-PP-INCLUDE

**Include file not found.** `#include` names a file that is in none of the searched folders (section 4.7.3 gives the order).

Example:

<!-- check: error E-PP-INCLUDE -->
```c
#include "missing.h"
int main(void) { return 0; }
```

The compiler says:

<!-- check: output -->
```
example.c:1:2: error[E-PP-INCLUDE]: cannot find the include file 'missing.h'
    #include "missing.h"
     ^^^^^^^
  = help: add the folder that holds it with -I
cpic: 1 error; nothing was written
```

**What to do.** Check the spelling; add the folder with `-I`; a header of the device pack included by name needs the pack (or `--dfp`); `<cpic.h>` and `<xc.h>` are built in and need none.

### E-PP-ERROR

**`#error`.** A `#error` directive was reached. The text after it is the message.

Example:

<!-- check: error E-PP-ERROR -->
```c
#error this board is not supported
int main(void) { return 0; }
```

The compiler says:

<!-- check: output -->
```
example.c:1:1: error[E-PP-ERROR]: #error this board is not supported
    #error this board is not supported
    ^^^^^^
cpic: 1 error; nothing was written
```

**What to do.** This is the program's own check, for example for a configuration that is not supported. Define the macro it asks for, or change the condition it tests.

### E-DECL

**Declaration error.** A declaration is not valid, or a name is not declared. The first example is an invalid declaration; the second is the common case, an identifier that was never declared (a close match is suggested when there is one).

Example:

<!-- check: error E-DECL -->
```c
typedef int T = 3;
int main(void) { return 0; }
```

The compiler says:

<!-- check: output -->
```
example.c:1:13: error[E-DECL]: a typedef cannot be initialised
    typedef int T = 3;
                ^
cpic: 1 error; nothing was written
```

Example:

<!-- check: error E-DECL -->
```c
int counter;
int main(void)
{
    return conter;
}
```

The compiler says:

<!-- check: output -->
```
example.c:4:12: error[E-DECL]: 'conter' is not declared
        return conter;
               ^^^^^^
  = help: did you mean 'counter'?
cpic: 1 error; nothing was written
```

**What to do.** Declare the name before its first use (C99 has no implicit declarations), include the header that declares it, or correct the spelling.

### E-REDECL

**Conflicting redeclaration.** A name is declared twice with different types (in one file or in two), a function or object is defined twice (also once in each of two files), a name is declared in the same scope twice, a name is declared `static` after a declaration without it, or a name is redeclared as a different kind of symbol; also a name declared `__bit` or `__eeprom` and also without it, or `__persistent` in one declaration of a `__bit` and not in another, or two initialised objects of one name placed with `__at`. The message gives the position of the first declaration as a note.

Example:

<!-- check: error E-REDECL -->
```c
int a;
long a;
int main(void) { return 0; }
```

The compiler says:

<!-- check: output -->
```
example.c:2:6: error[E-REDECL]: conflicting types for 'a'
    long a;
         ^
example.c:1:5: note: previous declaration is here
    int a;
        ^
cpic: 1 error; nothing was written
```

**What to do.** Make the declarations agree, or remove one.

### E-UNDEF

**Used but not defined.** A function is declared and called, or an `extern` object is declared and used, but no source file of the program defines it. There is no library or later link step to find it elsewhere.

Example:

<!-- check: error E-UNDEF -->
```c
int helper(int);
int main(void) { return helper(1); }
```

The compiler says:

<!-- check: output -->
```
example.c:1:5: error[E-UNDEF]: function 'helper' is called but never defined (the whole program is compiled at once)
    int helper(int);
        ^^^^^^
  = help: define it, or add the source file that does to the command line
cpic: 1 error; nothing was written
```

**What to do.** Define it, add the source file that does to the command line, include the header that defines it (library functions of the built-in headers are defined in the headers), or remove the use.

### E-TYPE

**Type error.** The operand, argument, member access, conversion or assignment does not make sense for the types involved. It covers a great deal: arithmetic on a pointer, a `void` variable, an unknown structure member, `->` on a non-pointer, assigning a structure to a different structure type, `main` with the wrong form, a `return` with a value in a `void` function, and so on.

Example:

<!-- check: error E-TYPE -->
```c
int main(void)
{
    int *p = 0;
    return p * 2;
}
```

The compiler says:

<!-- check: output -->
```
example.c:4:14: error[E-TYPE]: invalid operands to '*': 'int *' and 'int'
        return p * 2;
                 ^
cpic: 1 error; nothing was written
```

**What to do.** Read the types in the message. Add a cast if the conversion is intended; otherwise fix the expression.

### E-LVALUE

**Not an lvalue.** The left side of an assignment, or the operand of `&`, `++` or `--`, is not an object that can be stored into.

Example:

<!-- check: error E-LVALUE -->
```c
int main(void)
{
    int x = 1;
    (x + 1) = 5;
    return x;
}
```

The compiler says:

<!-- check: output -->
```
example.c:4:8: error[E-LVALUE]: this expression is not an lvalue
        (x + 1) = 5;
           ^
cpic: 1 error; nothing was written
```

**What to do.** Assign to a variable, an element, a member or a dereferenced pointer. The address of a bit-field, of a register in program memory, or of a value cannot be taken.

### E-CONST

**Constant expression required.** A constant is required (an array size, a `case` label, a bit-field width, a static initialiser) and the expression is not constant, has side effects, or has a comma operator that is evaluated (C99 6.6p3: `(1, 2)` is not a constant; `sizeof (1, 2)` and the arm of `1 ? 2 : (3, 4)` that is not taken are fine). In a function, an array size with a comma operator makes a variable length array.

Example:

<!-- check: error E-CONST -->
```c
int main(void)
{
    int n = 3;
    static int s = n;
    return s;
}
```

The compiler says:

<!-- check: output -->
```
example.c:4:20: error[E-CONST]: this expression is not a constant
        static int s = n;
                       ^
  = help: a constant expression uses only literals, sizeof and operators
cpic: 1 error; nothing was written
```

**What to do.** Use a literal, an enumeration constant, `sizeof` or a `#define`. (An automatic array may have a size known only at run time: section 5.3.9.)

### E-STATIC-ASSERT

**`_Static_assert` failed.** The condition of a `_Static_assert` is false. The string is the message.

Example:

<!-- check: error E-STATIC-ASSERT -->
```c
_Static_assert(sizeof(int) == 4, "int must be 32 bits");
int main(void) { return 0; }
```

The compiler says:

<!-- check: output -->
```
example.c:1:1: error[E-STATIC-ASSERT]: static assertion failed: int must be 32 bits
    _Static_assert(sizeof(int) == 4, "int must be 32 bits");
    ^^^^^^^^^^^^^^
cpic: 1 error; nothing was written
```

**What to do.** Fix the program or the assertion; the assertion records an assumption (here, the size of `int`).

### E-INIT

**Initialiser error.** An initialiser does not fit the object: too many braces for a scalar, a designator that does not exist, a string too long for its array, a non-constant value for a static object, an array that needs braces.

Example:

<!-- check: error E-INIT -->
```c
int a[2] = { {1}, 2, };
struct s { int a; } v = { .nope = 1 };
int main(void) { return 0; }
```

The compiler says:

<!-- check: output -->
```
example.c:2:21: error[E-INIT]: 'nope' is not a member of 'struct s'
    struct s { int a; } v = { .nope = 1 };
                        ^
cpic: 1 error; nothing was written
```

**What to do.** Match the initialiser to the type. A static object takes constants or addresses of objects; an automatic object may take any expression.

### E-ARGS

**Wrong arguments.** A call has the wrong number of arguments. A call of a function declared with `()` (no prototype) with arguments is also refused, because the parameters are not known.

Example:

<!-- check: error E-ARGS -->
```c
int f(int a, int b) { return a + b; }
int main(void) { return f(1); }
```

The compiler says:

<!-- check: output -->
```
example.c:2:26: error[E-ARGS]: 'f' takes 2 arguments, but 1 was given
    int main(void) { return f(1); }
                             ^
example.c:1:5: note: 'f' is declared here
    int f(int a, int b) { return a + b; }
        ^
cpic: 1 error; nothing was written
```

**What to do.** Pass the arguments the prototype lists; give a `()` function a prototype.

### E-INDEX

**Index out of range.** A constant array index is negative, or so far outside the array that the address would not fit the 16-bit data space. (An index just past the end of an array is the warning `W-BOUNDS`.)

Example:

<!-- check: error E-INDEX -->
```c
int main(void)
{
    int a[4];
    return a[-1];
}
```

The compiler says:

<!-- check: output -->
```
example.c:4:14: error[E-INDEX]: the index -1 is negative
        return a[-1];
                 ^
cpic: 1 error; nothing was written
```

**What to do.** Use an index in range.

### E-CASE

**Case label error.** Two `case` labels of one `switch` have the same value, or there is more than one `default`.

Example:

<!-- check: error E-CASE -->
```c
int main(void)
{
    int x = 1;
    switch (x) {
    case 1: return 1;
    case 1: return 2;
    }
    return 0;
}
```

The compiler says:

<!-- check: output -->
```
example.c:6:5: error[E-CASE]: duplicate case value 1
        case 1: return 2;
        ^^^^
cpic: 1 error; nothing was written
```

**What to do.** Remove the duplicate.

### E-LABEL

**Label error.** A `goto` names a label that does not exist in the function, or a label is defined twice.

Example:

<!-- check: error E-LABEL -->
```c
int main(void)
{
    goto done;
    return 0;
}
```

The compiler says:

<!-- check: output -->
```
example.c:1:5: error[E-LABEL]: label 'done' is used but never defined
    int main(void)
        ^^^^
cpic: 1 error; nothing was written
```

**What to do.** Define the label in the same function, or correct the name.

### E-STMT

**Statement in the wrong place.** `break` or `continue` outside a loop or `switch`, or a `case` or `default` outside a `switch`.

Example:

<!-- check: error E-STMT -->
```c
int main(void)
{
    break;
    return 0;
}
```

The compiler says:

<!-- check: output -->
```
example.c:3:5: error[E-STMT]: 'break' outside a loop or switch
        break;
        ^^^^^
cpic: 1 error; nothing was written
```

**What to do.** Move the statement inside the construct it belongs to.

### E-MAIN

**Missing `main`.** The program has no `main` function. (`main` with parameters or another return type is `E-TYPE`: it must be `int main(void)` or `void main(void)`.)

Example:

<!-- check: error E-MAIN; nomain -->
```c
int counter;
void tick(void) { counter++; }
```

The compiler says:

<!-- check: output -->
```
<command line>:0:0: error[E-MAIN]: the program has no 'main' function
cpic: 1 error; nothing was written
```

**What to do.** Define `main`.

### E-ISR

**Interrupt routine error.** Two interrupt routines for the same vector (the note shows the first); with `irq()`, a vector number the device does not have, a table address that is odd, below 8 or too high, tables that overlap, or a routine without `irq()` in a program where others have it; or an interrupt routine that is called like a function (it returns with `retfie`, so a call would corrupt the return). A routine that is `static`, or that has a parameter or a result, is refused with `E-DECL` or `E-UNSUPPORTED`.

Example:

<!-- check: error E-ISR -->
```c
void __interrupt() a(void) { }
void __interrupt() b(void) { }
int main(void) { return 0; }
```

The compiler says:

<!-- check: output -->
```
example.c:2:20: error[E-ISR]: a second interrupt routine for the same vector ('a' and 'b')
    void __interrupt() b(void) { }
                       ^
example.c:1:20: note: the first is here
    void __interrupt() a(void) { }
                       ^
cpic: 1 error; nothing was written
```

**What to do.** One routine per vector; `void name(void)` only; never call it. See section 5.9.

### E-CONFIG

**Configuration pragma error.** `#pragma config` is malformed (not `setting = value`), names a setting the device does not have, gives a value that setting does not take, names a register that does not exist, or gives an ID location the part does not have or a value that is not a decimal or `0x` number. The closest names are suggested. It is also the error for `XINST = ON`, and for an `MVECEN` setting that contradicts the interrupt routines: `OFF` with `irq()`, `ON` without (section 5.2.4).

Example:

<!-- check: error E-CONFIG -->
```c
#pragma config WDTE = MAYBE
int main(void) { return 0; }
```

The compiler says:

<!-- check: output -->
```
example.c:1:1: error[E-CONFIG]: 'MAYBE' is not a value of WDTE (values: OFF, SWDTEN, NSLEEP, ON)
    #pragma config WDTE = MAYBE
    ^^^^^^^
cpic: 1 error; nothing was written
```

**What to do.** Check the name against the device header (the setting names are the device pack's; see the `#pragma config` examples in section 5.2.4).

### E-DELAY

**Delay error.** `__delay_ms` or `__delay_us` was used with no `_XTAL_FREQ` defined, with one that is not a whole number of hertz from 1 MHz to 100 MHz, or `_XTAL_FREQ` changes within the program, or the delay count is negative; or the count of `_delay` is not a constant from 0 to 50463240. (A delay with a count wider than 16 bits that is not constant is `E-UNSUPPORTED`; a wrong number of arguments is `E-ARGS`.)

Example:

<!-- check: error E-DELAY -->
```c
#include <cpic.h>
#define _XTAL_FREQ 500
int main(void) { __delay_ms(1); return 0; }
```

The compiler says:

<!-- check: output -->
```
example.c:3:18: error[E-DELAY]: _XTAL_FREQ is 500 Hz: it must be a whole number of Hz from 1 MHz to 100 MHz
    int main(void) { __delay_ms(1); return 0; }
                     ^^^^^^^^^^
cpic: 1 error; nothing was written
```

**What to do.** Define `_XTAL_FREQ` as a whole number of hertz before the first delay.

### E-PRINTF

**`printf` format error.** The format of `printf`, `sprintf` or `snprintf` is not a string literal, ends inside a conversion, has a different number of conversions and arguments, has a field width over 255, has a `%f`, `%e` or `%g` precision over 9, gives one of those an argument that is not floating, or gives `%p` one that is not a pointer to an object. A call with no format at all is `E-ARGS`.

Example:

<!-- check: error E-PRINTF -->
```c
#include <stdio.h>
void putch(char c) { }
int main(void) { printf("%d %d\n", 1); return 0; }
```

The compiler says:

<!-- check: output -->
```
example.c:3:24: error[E-PRINTF]: the format has 2 conversions but 1 argument was given
    int main(void) { printf("%d %d\n", 1); return 0; }
                           ^
cpic: 1 error; nothing was written
```

**What to do.** Use a literal format and one argument for each conversion. To print text built at run time, use `puts` or write the characters with `putch`.

### E-DEPTH

**Expression too deep.** An expression is nested more than 2000 levels (a chain of several thousand operators). The compiler refuses it rather than risk running out of its own stack. Nesting of parentheses or blocks beyond about 200 levels is refused with an `E-SYNTAX` message instead.

Example:

<!-- check: skip -->
```c
(an expression of 5000 terms: c + c + c + ...)
```

The compiler says:

```
example.c:1:12043: error[E-DEPTH]: this expression is nested more than 2000 levels deep
    ...+ c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c ...
                                                       ^
cpic: 1 error; nothing was written
```

**What to do.** Split the expression with temporary variables, or use a loop.

### E-GENERIC

**A `_Generic` that cannot choose.** No association matches the controlling expression and there is no `default`; or two associations name the same type; or there are two `default`s. `char`, `signed char` and `unsigned char` are three types, as are `short` and `int`, and `float`, `double` and `long double`, though each group shares a representation (section 5.3). The controlling expression is converted as for an operand (qualifiers dropped, an array or a function becomes a pointer) and is not evaluated.

Example:

<!-- check: error E-GENERIC -->
```c
int main(void) { return _Generic(1, short: 1, short int: 2, default: 3); }
```

The compiler says:

<!-- check: output -->
```
example.c:1:47: error[E-GENERIC]: two associations of _Generic name the same type 'short'
    int main(void) { return _Generic(1, short: 1, short int: 2, default: 3); }
                                                  ^^^^^
example.c:1:37: note: the first one is here
    int main(void) { return _Generic(1, short: 1, short int: 2, default: 3); }
                                        ^^^^^
cpic: 1 error; nothing was written
```

**What to do.** Name each type once, and add the type the message names, or a `default`, when none matches.

### E-ALIGN

**A bad `_Alignas`.** The alignment is not zero or a power of two, or `_Alignas` is on a typedef, a register object, a function or a parameter. An alignment of 0 or 1, and the alignment of any type (1 on the PIC18 and PIC16, at most 2 on the dsPIC33), are accepted and change nothing. A larger power of two is `E-UNSUPPORTED`: data is placed at the next free address and cannot be aligned.

**What to do.** Remove it, or use `_Alignas(1)`.

### E-VLA

**A variable length array or variably modified type that is not allowed.** An array whose size is found at run time (in any dimension) is an automatic object: it cannot be initialised, `static`, `extern` or a member, it cannot be declared in a function an interrupt routine can run, and one element must fit the pool (`--vla-size`, 256 bytes by default). A type with such a size in it (`int (*p)[n]`, `typedef int T[n]`) may only be that of a name without linkage, and not of a member. No `goto` or `switch` may jump into the scope of a name declared with one. A parameter `int a[n]` is a pointer and is never an error.

Example:

<!-- check: error E-VLA -->
```c
int main(void) { int n = 3; static int a[n]; return 0; }
```

The compiler says:

<!-- check: output -->
```
example.c:1:40: error[E-VLA]: the variable length array 'a' cannot be 'static'
    int main(void) { int n = 3; static int a[n]; return 0; }
                                           ^
cpic: 1 error; nothing was written
```

**What to do.** Use a fixed size, or declare the array in a block without `static`. At run time an array too large for what is left of the pool resets the part (section 5.3.9).

### E-VA

**`va_start` outside a variadic function.** `va_start` points a `va_list` at the variable arguments of the function it is in, so that function's parameters must end in `...`.

Example:

<!-- check: error E-VA -->
```c
#include <stdarg.h>
int first(int n)
{
    va_list ap;
    va_start(ap, n);
    return va_arg(ap, int);
}
int main(void) { return first(1); }
```

The compiler says:

<!-- check: output -->
```
example.c:5:5: error[E-VA]: va_start is used only in a function whose parameters end in '...'
        va_start(ap, n);
        ^^^^^^^^
cpic: 1 error; nothing was written
```

**What to do.** Declare the function `int first(int n, ...)`, or pass it a `va_list` that its caller started. Related mistakes have other codes: `va_arg` of a type an argument never has after the promotions (`char`, `_Bool`, an array) is `E-TYPE`; a call with fewer arguments than the named parameters is `E-ARGS`.

### E-UNSUPPORTED

**Not supported yet.** The program is valid C, but a feature is not built yet. The message names the feature. The compiler never compiles such code as something else.

Example:

<!-- check: error E-UNSUPPORTED -->
```c
_Alignas(4) int x;
int main(void) { return x; }
```

The compiler says:

<!-- check: output -->
```
example.c:1:1: error[E-UNSUPPORTED]: _Alignas(4) is not supported: this target aligns nothing, and data is placed at the next free address
    _Alignas(4) int x;
    ^^^^^^^^
  = help: an alignment of 0 or 1 is accepted; so is the alignment of a type, which is always 1
cpic: 1 error; nothing was written
```

**What to do.** Use the alternative the help line suggests. Chapter 12 lists what is missing.


## 10.5 Warnings

### W-OVERFLOW

**Constant does not fit.** A constant is converted to a type too small for it and the value changes. The new value is stated.

Example:

<!-- check: warn W-OVERFLOW -->
```c
unsigned char c = 300;
int main(void) { return c; }
```

The compiler says:

<!-- check: output -->
```
example.c:1:19: warning[W-OVERFLOW]: the constant 300 does not fit 'unsigned char' and becomes 44
    unsigned char c = 300;
                      ^^^
```

**What to do.** Use a wider type or a smaller constant; add a cast to say it is intended.

### W-INIT

**Excess initialiser elements.** An initialiser list has more elements than the array or structure holds. The extra elements are ignored.

Example:

<!-- check: warn W-INIT -->
```c
int a[2] = { 1, 2, 3 };
int main(void) { return a[0]; }
```

The compiler says:

<!-- check: output -->
```
example.c:1:5: warning[W-INIT]: excess elements in the array initialiser
    int a[2] = { 1, 2, 3 };
        ^
```

**What to do.** Remove them, or enlarge the array.

### W-PTR-INT

**Pointer and integer mixed.** A pointer is converted to an integer, or an integer to a pointer, without a cast.

Example:

<!-- check: warn W-PTR-INT -->
```c
int main(void)
{
    int x = 0;
    int *p = &x;
    int n = p;
    return n;
}
```

The compiler says:

<!-- check: output -->
```
example.c:5:13: warning[W-PTR-INT]: a pointer is converted to 'int' without a cast
        int n = p;
                ^
```

**What to do.** Add a cast (`(unsigned int)p`) to show the conversion is meant. A null pointer constant `0` needs none.

### W-C23

**A C23 form before C23.** An empty initialiser `{}` in a C99 or C11 program. It is taken as C23 means it, all zeros.

Example:

<!-- check: warn W-C23 -->
```c
int main(void)
{
    int a[4] = {};
    return a[0];
}
```

The compiler says:

<!-- check: output -->
```
example.c:3:16: warning[W-C23]: an empty initialiser '{}' is C23: write '{0}', or build with -std=c23
        int a[4] = {};
                   ^
```

**What to do.** Write `{0}`, or build with `-std=c23`.

### W-PTR-TYPE

**Pointers to different types.** A pointer is converted without a cast, or subtracted, or chosen by `?:`, with a pointer to a type that shares its representation and is still another type: `char` and `unsigned char`, `short` and `int`, `float` and `double`. The program is built as if they were one, but another compiler may refuse it.

Example:

<!-- check: warn W-PTR-TYPE -->
```c
short sample;

int main(void)
{
    int *p = &sample;
    return *p;
}
```

The compiler says:

<!-- check: output -->
```
example.c:5:14: warning[W-PTR-TYPE]: 'short *' and 'int *' point to different types
        int *p = &sample;
                 ^
```

**What to do.** Use the type of the object, or cast.

### W-PTR-SIGN

**Pointer signedness.** A pointer to a signed integer type is converted to a pointer to the unsigned type of the same size, or the reverse.

Example:

<!-- check: warn W-PTR-SIGN -->
```c
int main(void)
{
    unsigned char b[2] = {0};
    signed char *p = b;
    return p[0];
}
```

The compiler says:

<!-- check: output -->
```
example.c:4:22: warning[W-PTR-SIGN]: 'unsigned char *' and 'signed char *' differ in signedness
        signed char *p = b;
                         ^
```

**What to do.** Cast, or use the right type for the object.

### W-PTR-QUAL

**Pointer drops a qualifier.** A pointer to `const` or `volatile` data is converted to a pointer to the plain type, so the object could be changed through it. The built-in `strchr` and friends return `const` pointers for this reason (section 9.4.3).

Example:

<!-- check: warn W-PTR-QUAL -->
```c
const char *msg = "hi";
int main(void)
{
    char *p = msg;
    return p[0];
}
```

The compiler says:

<!-- check: output -->
```
example.c:4:15: warning[W-PTR-QUAL]: converting 'const char *' to 'char *' discards a qualifier
        char *p = msg;
                  ^^^
```

The same warning is given for a pointer to `const` passed among the variable arguments of a function with a `va_arg` of a
data pointer, or one that hands its `va_list` to such a function (section 5.8.5). It is decided for the function, not the
argument, so it is also given when this argument is taken as `const`. A `const` object passed to a function whose every
pointer `va_arg` takes a data pointer is an error (`E-TYPE`). A string literal passed to such a function is copied to RAM,
with no diagnostic.

A string literal given directly to a `char *` is not warned about: the pointer is to a copy of it in RAM (section
5.3.8.5). Held in a `const char *` first, as in the example, it stays in program memory.

**What to do.** Keep the `const` on the destination pointer, or cast if the object is in RAM. A cast does not move an
object out of program memory: a data pointer made from such an address reads the wrong memory.

### W-PTR-CMP

**Pointers of different types compared.** Two pointers to different types are compared.

Example:

<!-- check: warn W-PTR-CMP -->
```c
int main(void)
{
    int *p = 0;
    long *q = 0;
    return p == q;
}
```

The compiler says:

<!-- check: output -->
```
example.c:5:14: warning[W-PTR-CMP]: comparison of distinct pointer types 'int *' and 'long *'
        return p == q;
                 ^
```

**What to do.** Cast one of them to the other's type, or compare `void *` values.

### W-REDECL-TYPE

**Declared with another type.** Two declarations of one name, or two `typedef`s, use types that share a representation and are still different types. C requires them to be the same.

Example:

<!-- check: warn W-REDECL-TYPE -->
```c
short scale(void);

int scale(void)
{
    return 3;
}

int main(void)
{
    return scale();
}
```

The compiler says:

<!-- check: output -->
```
example.c:3:5: warning[W-REDECL-TYPE]: 'scale' was declared with 'short' and now with 'int'
    int scale(void)
        ^^^^^
example.c:1:7: note: previous declaration is here
    short scale(void);
          ^^^^^
```

**What to do.** Make the declarations agree.

### W-INLINE

**An inline function that uses a private name.** A function declared `inline` with neither `static` nor `extern`, and with no other declaration without `inline`, has external linkage, and C does not let it use a `static` name of its file or have a `static` object it may change.

Example:

<!-- check: warn W-INLINE -->
```c
static int gain = 2;

inline int scaled(int x)
{
    return x * gain;
}

int main(void)
{
    return scaled(3);
}
```

The compiler says:

<!-- check: output -->
```
example.c:3:12: warning[W-INLINE]: 'scaled' is inline with external linkage, so it may not use 'gain', which is private to this file or to it: add 'static' to the function
    inline int scaled(int x)
               ^^^^^^
```

**What to do.** Make the function `static inline`.

### W-RETURN

**`return` without a value.** A `return;` in a function that returns a value, so the caller gets an undefined result.

Example:

<!-- check: warn W-RETURN -->
```c
int f(void) { return; }
int main(void) { return f(); }
```

The compiler says:

<!-- check: output -->
```
example.c:1:15: warning[W-RETURN]: 'return' with no value in a function that returns a value
    int f(void) { return; }
                  ^^^^^^
```

**What to do.** Return a value.

### W-RETURN-LOCAL

**Address of a local returned.** A function returns the address of one of its own local variables. Locals have fixed addresses here and are shared with other functions, so the pointer will point at something else after the function returns.

Example:

<!-- check: warn W-RETURN-LOCAL -->
```c
int *f(void)
{
    int x = 5;
    return &x;
}
int main(void) { return *f(); }
```

The compiler says:

<!-- check: output -->
```
example.c:4:12: warning[W-RETURN-LOCAL]: returning the address of the local 'x', which no longer exists when the function returns
        return &x;
               ^
```

**What to do.** Return a value, or use a `static` object, or a buffer the caller owns.

### W-SHIFT

**Shift count out of range.** A constant shift count is negative or not less than the width of the left operand. The result is defined here (0, or all ones for `>>` of a negative value) and never traps, but it is probably a mistake.

Example:

<!-- check: warn W-SHIFT -->
```c
int main(void)
{
    int x = 1;
    return x << 20;
}
```

The compiler says:

<!-- check: output -->
```
example.c:4:14: warning[W-SHIFT]: the shift count 20 is outside 0..15 for 'int'
        return x << 20;
                 ^
```

**What to do.** Use a count from 0 to width-1; cast the left operand to a wider type first if you need more bits (`(unsigned long)x << 20`).

### W-DIV0

**Division by zero.** A division or remainder by a constant zero. The result is all ones (and the remainder equals the dividend), as the dialect defines.

Example:

<!-- check: warn W-DIV0 -->
```c
int main(void)
{
    return 4 / 0;
}
```

The compiler says:

<!-- check: output -->
```
example.c:3:14: warning[W-DIV0]: division by zero (the result is all ones, DIALECT.md)
        return 4 / 0;
                 ^
```

**What to do.** Remove the division. (The warning is given where the operands are constants; a divisor that is only zero at run time is not detected.)

### W-BOUNDS

**Index past the end.** A constant index is at or past the end of the array it indexes. The access is made anyway and reads or writes memory next to the array.

Example:

<!-- check: warn W-BOUNDS -->
```c
int a[4];
int main(void)
{
    return a[4];
}
```

The compiler says:

<!-- check: output -->
```
example.c:4:13: warning[W-BOUNDS]: the index 4 is outside the array 'a' of 4
        return a[4];
                ^
```

**What to do.** Use an index below the array size.

### W-UNUSED

**Value not used.** An expression statement computes a value and throws it away, for example `x + 1;`.

Example:

<!-- check: warn W-UNUSED -->
```c
int main(void)
{
    int x = 1;
    x + 1;
    return x;
}
```

The compiler says:

<!-- check: output -->
```
example.c:4:7: warning[W-UNUSED]: the value of this expression is not used
        x + 1;
          ^
```

**What to do.** Assign the value, or remove the statement. A call whose result is ignored is not reported.

### W-DECL

**Empty declaration.** A declaration declares no name (`int;`).

Example:

<!-- check: warn W-DECL -->
```c
int;
int main(void) { return 0; }
```

The compiler says:

<!-- check: output -->
```
example.c:1:1: warning[W-DECL]: this declaration declares nothing
    int;
    ^^^
```

**What to do.** Remove it, or give it a name.

### W-MULTICHAR

**Multi-character constant.** A character constant has several characters (`'ab'`). Its value is the characters packed into an integer, first character in the high byte.

Example:

<!-- check: warn W-MULTICHAR -->
```c
int c = 'ab';
int main(void) { return c; }
```

The compiler says:

<!-- check: output -->
```
example.c:1:9: warning[W-MULTICHAR]: multi-character character constant
    int c = 'ab';
            ^
```

**What to do.** Use a string, or one character.

### W-TRIGRAPH

**A trigraph changed the source.** The standard replaces `??=`, `??(`, `??/`, `??)`, `??'`, `??<`, `??!`, `??>` and `??-` before anything else is read. The warning is given where that is easily unintended: in a string or character literal, and where `??/` at the end of a line joins the next line to it, even inside a comment.

Example:

<!-- check: warn W-TRIGRAPH -->
```c
const char *s = "what??!";
int main(void) { return s[0]; }
```

The compiler says:

<!-- check: output -->
```
example.c:1:17: warning[W-TRIGRAPH]: a trigraph is replaced in this literal (write '?\?' to keep the two question marks)
    const char *s = "what??!";
                    ^^^^^^^^^
```

**What to do.** Write `"what?\?!"` to keep the characters.

### W-AT

**An object at address 0.** An object placed with `__at` starts at address 0 of RAM. Its address is then a null pointer, so a
pointer to it, passed to `memcpy` or compared with `NULL`, does not work (section 5.4.5). A `__bit` object at bit 0 is not
warned about: its address cannot be taken.

Example:

<!-- check: warn W-AT -->
```c
volatile unsigned char z[2] __at(0);
int main(void) { return z[0]; }
```

The compiler says:

<!-- check: output -->
```
example.c:1:24: warning[W-AT]: 'z' is placed at address 0, so its address is a null pointer
```

**What to do.** Place the object at another address. The compiler never places an object whose address is taken at 0 itself.

**An address the part does not have.** An object placed with `__at` where the part has neither RAM nor a register, a `const`
object past the end of program memory (and below the ID locations), or a constant data address that is dereferenced
(`*(volatile char *)0x500`) where there is no memory. The program is built as written: what it stores there is lost, and
what it reads is not the object. This is checked on PIC18 and, below 2000h of data memory, on the mid-range parts.

Example:

<!-- check: warn W-AT -->
```c
const unsigned char table __at(0x20000);     /* the PIC18F27Q10 ends at 1FFFFh */
int main(void) { return table; }
```

The compiler says:

<!-- check: output -->
```
example.c:1:21: warning[W-AT]: 'table' is placed at 0x20000, past the end of program memory, which is at 0x1FFFF on the PIC18F27Q10
```

**What to do.** Use an address the part has (its data sheet's memory maps), or build for the part the program was written for.

### W-PERSISTENT

**`__persistent` on an object with an initial value.** The object is initialised at every start, so it cannot keep a value over
a reset; the qualifier is ignored (section 5.3.14).

Example:

<!-- check: warn W-PERSISTENT -->
```c
__persistent int z = 3;
int main(void) { return z; }
```

The compiler says:

<!-- check: output -->
```
example.c:1:18: warning[W-PERSISTENT]: 'z' has an initial value, so '__persistent' is ignored
```

**What to do.** Remove the initialiser, and give the object its first value in the code, when a check shows the RAM is new.

### W-SECTION

**`__section` is ignored.** The compiler places every object and function itself.

Example:

<!-- check: warn W-SECTION -->
```c
int z __section("mine");
int main(void) { return z; }
```

The compiler says:

<!-- check: output -->
```
example.c:1:7: warning[W-SECTION]: '__section' is ignored: the compiler places everything itself; use '__at' for a fixed address
```

**What to do.** Remove it, or place an object at a fixed address with `__at`.

### W-PRINTF

**A `printf` argument wider than its conversion.** An integer argument of `printf`, `sprintf` or `snprintf` has more bits than its
conversion takes: `%d`, `%u`, `%x` and `%o` take 16 bits, with `l` 32 and with `ll` 64. The value is printed cut to the bits
the conversion takes. Also, a floating argument given to an integer conversion, which is printed converted to an integer.

Example:

<!-- check: warn W-PRINTF -->
```c
#include <stdio.h>
void putch(char c) { (void)c; }
int main(void)
{
    long total = 100000L;
    printf("%d\n", total);
    return 0;
}
```

The compiler says:

<!-- check: output -->
```
example.c:6:12: warning[W-PRINTF]: '%d' takes 16 bits, but the argument is 'long': it is printed cut to 16 bits; use '%ld'
```

**What to do.** Use the length the fix names (`%ld`), or cast the argument to the type you mean.

### W-CONFIG

**Configuration value cut.** A value for an ID location does not fit the 16-bit location and was truncated.

Example:

<!-- check: warn W-CONFIG -->
```c
#pragma config IDLOC0 = 0x12345
int main(void) { return 0; }
```

The compiler says:

<!-- check: output -->
```
example.c:1:1: warning[W-CONFIG]: 0x12345 does not fit an ID location and is truncated to 0x2345
    #pragma config IDLOC0 = 0x12345
    ^^^^^^^
```

**What to do.** Use a value that fits.

### W-PP-WARNING

**`#warning`.** A `#warning` directive was reached. The build continues.

Example:

<!-- check: warn W-PP-WARNING -->
```c
#warning check the clock before use
int main(void) { return 0; }
```

The compiler says:

<!-- check: output -->
```
example.c:1:1: warning[W-PP-WARNING]: #warning check the clock before use
    #warning check the clock before use
    ^^^^^^^^
```

**What to do.** The program's own message; act on it as it says.

### W-PP-REDEF

**Macro redefined.** A macro is defined again with a different body. The new definition is used from here on.

Example:

<!-- check: warn W-PP-REDEF -->
```c
#define N 1
#define N 2
int main(void) { return N; }
```

The compiler says:

<!-- check: output -->
```
example.c:2:9: warning[W-PP-REDEF]: 'N' redefined
    #define N 2
            ^
```

**What to do.** `#undef` it first, or make the definitions identical.

### W-VA

**`va_start` names another parameter.** The second argument of `va_start` should be the last parameter before the `...`. The variable arguments are found all the same, so the program works, but other compilers may not.

Example:

<!-- check: warn W-VA -->
```c
#include <stdarg.h>
int pick(int n, int m, ...)
{
    va_list ap;
    va_start(ap, n);
    return va_arg(ap, int);
}
int main(void) { return pick(1, 2, 3); }
```

The compiler says:

<!-- check: output -->
```
example.c:5:5: warning[W-VA]: the second argument of va_start is not the last named parameter, 'm'
        va_start(ap, n);
        ^^^^^^^^
```

**What to do.** Name the last parameter: `va_start(ap, m)`.

### W-DEPRECATED

**Use of something marked `[[deprecated]]`.** A function or object declared with the C23 attribute `[[deprecated]]` or `[[deprecated("message")]]` is named. The warning repeats the message. The program works as written; the attribute asks you to stop using the name. Needs `-std=c23`; under C11 the attribute is a syntax error. Only functions and objects are checked: the attribute on a type, a `typedef`, a member or an enumerator is read and ignored.

Example:

<!-- check: args -std=c23; warn W-DEPRECATED -->
```c
[[deprecated("use new_api")]] int old_api(void) { return 1; }

int main(void)
{
    return old_api() - 1;
}
```

The compiler says:

<!-- check: output -->
```
example.c:5:12: warning[W-DEPRECATED]: 'old_api' is deprecated: use new_api
        return old_api() - 1;
               ^^^^^^^
```

**What to do.** Use what the message names; or remove the attribute once nothing uses the old name.

### W-NODISCARD

**The result of a `[[nodiscard]]` function is thrown away.** A function declared with `[[nodiscard]]` or `[[nodiscard("message")]]` is called as a statement, so that its result is not used. A cast to `void`, `(void)f();`, says that this is meant and is not warned about. Needs `-std=c23`. Only functions are checked: the attribute on a type is read and ignored.

Example:

<!-- check: args -std=c23; warn W-NODISCARD -->
```c
[[nodiscard("a failure would go unseen")]] int send(int byte) { return byte < 0; }

int main(void)
{
    send(5);
    return 0;
}
```

The compiler says:

<!-- check: output -->
```
example.c:5:5: warning[W-NODISCARD]: the result of 'send' is not used, but it is declared 'nodiscard': a failure would go unseen
        send(5);
        ^^^^
```

**What to do.** Use the result, or write `(void)send(5);` if ignoring it is right.
