# Diagnostics reference

Part of the [cpic C Compiler User's Guide](../MANUAL.md), chapter 10.

## How a diagnostic reads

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

## Messages that do not have a code

These are reported by the driver after the front end has accepted the program, or by the programs it runs.

| Message | Meaning |
|---|---|
| `cpic: N error(s); nothing was written` | the last line when the front end found errors |
| `cpic: error: the program needs N bytes of program memory but the device has M` | the image is larger than the device's program memory. Remove code, or use a device with more |
| `cpic: error: the software stack (N bytes) has no room for one level of the recursive routine 'f', which needs M` | `--stack-size` is too small for one level of a recursive routine; give it more, or leave the size to the compiler |
| `cpic: error: 'f' is called from an interrupt routine and the main line` (or `... from two interrupt routines`) | the function would use the same variables from both sides, so a call from an interrupt could corrupt a call in progress in the main line. Give each side its own function |
| `cpic: error: at Clock = N MHz one millisecond is X cycles; a variable delay needs a whole number (use a constant)` | a delay whose count is not a constant needs a whole number of instruction cycles per unit at the `_XTAL_FREQ` you gave. Use a constant count, or another clock. |
| `cpic: error: a variable delay takes a Byte or Word` | a variable delay count wider than 16 bits |
| `cpic: error: ...` (others) | the back end refused the program; the text says why. Messages that start `internal:` are faults of the compiler: please report them with the source |
| `the hardware return stack can need N levels but the device has M` | the deepest nesting of calls (with recursion held to one level, ADR 0008) is more than the return stack of the device. Call fewer levels deep, or let the compiler inline by calling a function from one place |
| `cpic: warning: device pack ... is not installed; using ...` | the pack version the device description names is missing, a newer or older one is used |
| `pic-as: ::: warning: (1311) missing configuration setting for config word 0x...; using default` | a configuration word has no `#pragma config` for it. The device default is used. Name every setting your hardware depends on (section 5.2.4) |
| `pic-as: ...` | any other message from the assembler or linker |
| `cpic: no --device given`, `cpic: unknown option ...` | command-line mistakes (chapter 4) |

## Index


**Errors:** [`E-SYNTAX`](#e-syntax), [`E-LEX`](#e-lex), [`E-PP`](#e-pp), [`E-PP-INCLUDE`](#e-pp-include), [`E-PP-ERROR`](#e-pp-error), [`E-DECL`](#e-decl), [`E-REDECL`](#e-redecl), [`E-UNDEF`](#e-undef), [`E-TYPE`](#e-type), [`E-LVALUE`](#e-lvalue), [`E-CONST`](#e-const), [`E-STATIC-ASSERT`](#e-static-assert), [`E-INIT`](#e-init), [`E-ARGS`](#e-args), [`E-INDEX`](#e-index), [`E-CASE`](#e-case), [`E-LABEL`](#e-label), [`E-STMT`](#e-stmt), [`E-MAIN`](#e-main), [`E-ISR`](#e-isr), [`E-CONFIG`](#e-config), [`E-DELAY`](#e-delay), [`E-PRINTF`](#e-printf), [`E-DEPTH`](#e-depth), [`E-GENERIC`](#e-generic), [`E-ALIGN`](#e-align), [`E-VLA`](#e-vla), [`E-UNSUPPORTED`](#e-unsupported)

**Warnings:** [`W-OVERFLOW`](#w-overflow), [`W-INIT`](#w-init), [`W-PTR-INT`](#w-ptr-int), [`W-PTR-SIGN`](#w-ptr-sign), [`W-PTR-QUAL`](#w-ptr-qual), [`W-PTR-CMP`](#w-ptr-cmp), [`W-RETURN`](#w-return), [`W-RETURN-LOCAL`](#w-return-local), [`W-SHIFT`](#w-shift), [`W-DIV0`](#w-div0), [`W-BOUNDS`](#w-bounds), [`W-UNUSED`](#w-unused), [`W-DECL`](#w-decl), [`W-MULTICHAR`](#w-multichar), [`W-CONFIG`](#w-config), [`W-PP-WARNING`](#w-pp-warning), [`W-PP-REDEF`](#w-pp-redef)


## Errors

### E-SYNTAX

**Syntax error.** The text is not valid C at this point: a token is missing, extra or out of place. The message names what was expected and what was found. The error is usually reported at the first token after the mistake, so look at the end of the previous line too (a missing `;` shows up on the next statement).

Example:

```c
int main(void)
{
    int x = ;
    return x;
}
```

The compiler says:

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

```c
char *s = "abc;
int main(void) { return 0; }
```

The compiler says:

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

```c
#if 1
int main(void) { return 0; }
```

The compiler says:

```
example.c:2:28: error[E-PP]: unterminated conditional directive
    int main(void) { return 0; }
                               ^
cpic: 1 error; nothing was written
```

**What to do.** Check the directive structure. The message says which directive and what is wrong.

### E-PP-INCLUDE

**Include file not found.** `#include` names a file that is in none of the searched folders (section 4.3 of the manual gives the order).

Example:

```c
#include "missing.h"
int main(void) { return 0; }
```

The compiler says:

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

```c
#error this board is not supported
int main(void) { return 0; }
```

The compiler says:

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

```c
typedef int T = 3;
int main(void) { return 0; }
```

The compiler says:

```
example.c:1:13: error[E-DECL]: a typedef cannot be initialised
    typedef int T = 3;
                ^
cpic: 1 error; nothing was written
```

Example:

```c
int counter;
int main(void)
{
    return conter;
}
```

The compiler says:

```
example.c:4:12: error[E-DECL]: 'conter' is not declared
        return conter;
               ^^^^^^
  = help: did you mean 'counter'?
cpic: 1 error; nothing was written
```

**What to do.** Declare the name before its first use (C99 has no implicit declarations), include the header that declares it, or correct the spelling.

### E-REDECL

**Conflicting redeclaration.** A name is declared twice with different types (in one file or in two), a function or object is defined twice (also once in each of two files), a name is declared in the same scope twice, a name is declared `static` after a declaration without it, or a name is redeclared as a different kind of symbol. The message gives the position of the first declaration as a note.

Example:

```c
int a;
long a;
int main(void) { return 0; }
```

The compiler says:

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

```c
int helper(int);
int main(void) { return helper(1); }
```

The compiler says:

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

```c
int main(void)
{
    int *p = 0;
    return p * 2;
}
```

The compiler says:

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

```c
int main(void)
{
    int x = 1;
    (x + 1) = 5;
    return x;
}
```

The compiler says:

```
example.c:4:8: error[E-LVALUE]: this expression is not an lvalue
        (x + 1) = 5;
           ^
cpic: 1 error; nothing was written
```

**What to do.** Assign to a variable, an element, a member or a dereferenced pointer. The address of a bit-field, of a register in program memory, or of a value cannot be taken.

### E-CONST

**Constant expression required.** A constant is required (an array size, a `case` label, a bit-field width, a static initialiser) and the expression is not constant, or has side effects.

Example:

```c
int main(void)
{
    int n = 3;
    static int s = n;
    return s;
}
```

The compiler says:

```
example.c:4:20: error[E-CONST]: this expression is not a constant
        static int s = n;
                       ^
  = help: a constant expression uses only literals, sizeof and operators
cpic: 1 error; nothing was written
```

**What to do.** Use a literal, an enumeration constant, `sizeof` or a `#define`. (An automatic array may have a size known only at run time: manual 5.3.7.)

### E-STATIC-ASSERT

**`_Static_assert` failed.** The condition of a `_Static_assert` is false. The string is the message.

Example:

```c
_Static_assert(sizeof(int) == 4, "int must be 32 bits");
int main(void) { return 0; }
```

The compiler says:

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

```c
int a[2] = { {1}, 2, };
struct s { int a; } v = { .nope = 1 };
int main(void) { return 0; }
```

The compiler says:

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

```c
int f(int a, int b) { return a + b; }
int main(void) { return f(1); }
```

The compiler says:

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

```c
int main(void)
{
    int a[4];
    return a[-1];
}
```

The compiler says:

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

```c
int main(void)
{
    goto done;
    return 0;
}
```

The compiler says:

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

```c
int main(void)
{
    break;
    return 0;
}
```

The compiler says:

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

```c
int counter;
void tick(void) { counter++; }
```

The compiler says:

```
<command line>:0:0: error[E-MAIN]: the program has no 'main' function
cpic: 1 error; nothing was written
```

**What to do.** Define `main`.

### E-ISR

**Interrupt routine error.** Two interrupt routines for the same vector (the note shows the first), or an interrupt routine that is called like a function (it returns with `retfie`, so a call would corrupt the return). A routine that is `static`, or that has a parameter or a result, is refused with `E-DECL` or `E-UNSUPPORTED`; a function used by an interrupt routine and by the main line is refused by the back end (section 'Messages that do not have a code').

Example:

```c
void __interrupt() a(void) { }
void __interrupt() b(void) { }
int main(void) { return 0; }
```

The compiler says:

```
example.c:2:20: error[E-ISR]: a second interrupt routine for the same vector ('a' and 'b')
    void __interrupt() b(void) { }
                       ^
example.c:1:20: note: the first is here
    void __interrupt() a(void) { }
                       ^
cpic: 1 error; nothing was written
```

**What to do.** One routine per vector; `void name(void)` only; never call it. See chapter 7 of the manual.

### E-CONFIG

**Configuration pragma error.** `#pragma config` is malformed (not `setting = value`), names a setting the device does not have, gives a value that setting does not take, names a register that does not exist, or gives an ID location outside IDLOC0 to IDLOC127 or a value that is not a decimal or `0x` number. The closest names are suggested. It is also the error for `XINST = ON`, and for `MVECEN = ON` in a program with an interrupt routine (manual 5.2.4).

Example:

```c
#pragma config WDTE = MAYBE
int main(void) { return 0; }
```

The compiler says:

```
example.c:1:1: error[E-CONFIG]: 'MAYBE' is not a value of WDTE (values: OFF, SWDTEN, NSLEEP, ON)
    #pragma config WDTE = MAYBE
    ^^^^^^^
cpic: 1 error; nothing was written
```

**What to do.** Check the name against the device header (the setting names are the device pack's; see the `#pragma config` examples in chapter 5.2.4).

### E-DELAY

**Delay error.** `__delay_ms` or `__delay_us` was used with a `_XTAL_FREQ` that is not a whole number of hertz from 1 MHz to 100 MHz, or `_XTAL_FREQ` changes within the program, or the delay count is negative. (A delay with a count wider than 16 bits that is not constant is `E-UNSUPPORTED`; a wrong number of arguments is `E-ARGS`.)

Example:

```c
#include <cpic.h>
#define _XTAL_FREQ 500
int main(void) { __delay_ms(1); return 0; }
```

The compiler says:

```
example.c:3:18: error[E-DELAY]: _XTAL_FREQ is 500 Hz: it must be a whole number of Hz from 1 MHz to 100 MHz
    int main(void) { __delay_ms(1); return 0; }
                     ^^^^^^^^^^
cpic: 1 error; nothing was written
```

**What to do.** Define `_XTAL_FREQ` as a whole number of hertz before the first delay.

### E-PRINTF

**`printf` format error.** The format of `printf` or `sprintf` is not a string literal, ends inside a conversion, has a different number of conversions and arguments, has a field width over 255, has a `%f` precision over 9, or gives `%f` an argument that is not floating. A call with no format at all is `E-ARGS`.

Example:

```c
#include <stdio.h>
void putch(char c) { }
int main(void) { printf("%d %d\n", 1); return 0; }
```

The compiler says:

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

```c
(an expression of 5000 terms: c + c + c + ...)
```

The compiler says:

```
example.c:1:12047: error[E-DEPTH]: this expression is nested more than 2000 levels deep
    volatile int r; int main(void) { int c = r; r = c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c + c; return 0; }
                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                  ^
cpic: 1 error; nothing was written
```

**What to do.** Split the expression with temporary variables, or use a loop.

### E-GENERIC

**A `_Generic` that cannot choose.** No association matches the controlling expression and there is no `default`; or two associations name the same type; or there are two `default`s. This compiler has one type for `char` and `unsigned char` (plain `char` is unsigned), one for `short` and `int`, and one for `float`, `double` and `long double`, so an association list that names two of such a pair names one type twice. The controlling expression is converted as for an operand (qualifiers dropped, an array or a function becomes a pointer) and is not evaluated.

Example:

```c
int main(void) { return _Generic(1, float: 1, double: 2, default: 3); }
```

The compiler says:

```
example.c:1:47: error[E-GENERIC]: two associations of _Generic name the same type 'float'
    int main(void) { return _Generic(1, float: 1, double: 2, default: 3); }
                                                  ^^^^^^
  = help: this compiler has one type for char and unsigned char, for short and int, and for float, double and long double
example.c:1:37: note: the first one is here
    int main(void) { return _Generic(1, float: 1, double: 2, default: 3); }
                                        ^^^^^
cpic: 1 error; nothing was written
```

**What to do.** Name one type of each pair, or select on something else (a pointer type, a structure, `long`).

### E-ALIGN

**A bad `_Alignas`.** The alignment is not zero or a power of two, or `_Alignas` is on a typedef, a register object, a function or a parameter. An alignment of 0 or 1, and the alignment of any type (always 1 on this target), are accepted and change nothing. A larger power of two is `E-UNSUPPORTED`: data is placed at the next free address and cannot be aligned.

**What to do.** Remove it, or use `_Alignas(1)`.

### E-VLA

**A variable length array that cannot be built.** What is supported is an automatic object whose first dimension is a run-time value: `T a[n];` with `T` of a constant size (`int a[n][3]` is fine, `int a[3][n]` is not). It cannot be initialised, `static`, `extern`, a member, a typedef or a pointer target (`int (*p)[n]`), it cannot be declared in a function an interrupt routine can run, and one element must fit the pool (`--vla-size`, 256 bytes by default). A parameter `int a[n]` is a pointer and is never an error.

Example:

```c
int main(void) { int n = 3; static int a[n]; return 0; }
```

The compiler says:

```
example.c:1:42: error[E-VLA]: a variable length array is not allowed here
    int main(void) { int n = 3; static int a[n]; return 0; }
                                             ^
  = help: only an automatic object may have one, with a run-time size for its first (outermost) dimension; a parameter `int a[n]` is a pointer
cpic: 1 error; nothing was written
```

**What to do.** Use a fixed size, or declare the array in a block without `static`. At run time an array too large for what is left of the pool resets the part (see section 5.3.7 of the manual).

### E-UNSUPPORTED

**Not supported yet.** The program is valid C, but a feature is not built yet. The message names the feature and, where there is one, the milestone that adds it. The compiler never compiles such code as something else.

Example:

```c
_Alignas(4) int x;
int main(void) { return x; }
```

The compiler says:

```
example.c:1:1: error[E-UNSUPPORTED]: _Alignas(4) is not supported: this target aligns nothing, and data is placed at the next free address
    _Alignas(4) int x;
    ^^^^^^^^
  = help: an alignment of 0 or 1 is accepted; so is the alignment of a type, which is always 1
cpic: 1 error; nothing was written
```

**What to do.** Use the alternative the help line suggests. Chapter 13 of the manual lists what is missing.


## Warnings

### W-OVERFLOW

**Constant does not fit.** A constant is converted to a type too small for it and the value changes. The new value is stated.

Example:

```c
unsigned char c = 300;
int main(void) { return c; }
```

The compiler says:

```
example.c:1:19: warning[W-OVERFLOW]: the constant 300 does not fit 'unsigned char' and becomes 44
    unsigned char c = 300;
                      ^^^
```

**What to do.** Use a wider type or a smaller constant; add a cast to say it is intended.

### W-INIT

**Excess initialiser elements.** An initialiser list has more elements than the array or structure holds. The extra elements are ignored.

Example:

```c
int a[2] = { 1, 2, 3 };
int main(void) { return a[0]; }
```

The compiler says:

```
example.c:1:5: warning[W-INIT]: excess elements in the array initialiser
    int a[2] = { 1, 2, 3 };
        ^
```

**What to do.** Remove them, or enlarge the array.

### W-PTR-INT

**Pointer and integer mixed.** A pointer is converted to an integer, or an integer to a pointer, without a cast.

Example:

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

```
example.c:5:13: warning[W-PTR-INT]: a pointer is converted to 'int' without a cast
        int n = p;
                ^
```

**What to do.** Add a cast (`(unsigned int)p`) to show the conversion is meant. A null pointer constant `0` needs none.

### W-PTR-SIGN

**Pointer signedness.** A pointer to a signed integer type is converted to a pointer to the unsigned type of the same size, or the reverse.

Example:

```c
int main(void)
{
    unsigned char b[2] = {0};
    signed char *p = b;
    return p[0];
}
```

The compiler says:

```
example.c:4:22: warning[W-PTR-SIGN]: 'unsigned char *' and 'signed char *' differ in signedness
        signed char *p = b;
                         ^
```

**What to do.** Cast, or use the right type for the object.

### W-PTR-QUAL

**Pointer drops a qualifier.** A pointer to `const` or `volatile` data is converted to a pointer to the plain type, so the object could be changed through it. The built-in `strchr` and friends return `const` pointers for this reason (manual 6.3).

Example:

```c
const char *msg = "hi";
int main(void)
{
    char *p = msg;
    return p[0];
}
```

The compiler says:

```
example.c:4:15: warning[W-PTR-QUAL]: converting 'const unsigned char *' to 'unsigned char *' discards a qualifier
        char *p = msg;
                  ^^^
```

**What to do.** Keep the `const` on the destination pointer, or cast if you know the object is writable.

### W-PTR-CMP

**Pointers of different types compared.** Two pointers to different types are compared.

Example:

```c
int main(void)
{
    int *p = 0;
    long *q = 0;
    return p == q;
}
```

The compiler says:

```
example.c:5:14: warning[W-PTR-CMP]: comparison of distinct pointer types 'int *' and 'long *'
        return p == q;
                 ^
```

**What to do.** Cast one of them to the other's type, or compare `void *` values.

### W-RETURN

**`return` without a value.** A `return;` in a function that returns a value, so the caller gets an undefined result.

Example:

```c
int f(void) { return; }
int main(void) { return f(); }
```

The compiler says:

```
example.c:1:15: warning[W-RETURN]: 'return' with no value in a function that returns a value
    int f(void) { return; }
                  ^^^^^^
```

**What to do.** Return a value.

### W-RETURN-LOCAL

**Address of a local returned.** A function returns the address of one of its own local variables. Locals have fixed addresses here and are shared with other functions, so the pointer will point at something else after the function returns.

Example:

```c
int *f(void)
{
    int x = 5;
    return &x;
}
int main(void) { return *f(); }
```

The compiler says:

```
example.c:4:12: warning[W-RETURN-LOCAL]: returning the address of the local 'x', which no longer exists when the function returns
        return &x;
               ^
```

**What to do.** Return a value, or use a `static` object, or a buffer the caller owns.

### W-SHIFT

**Shift count out of range.** A constant shift count is negative or not less than the width of the left operand. The result is defined here (0, or all ones for `>>` of a negative value) and never traps, but it is probably a mistake.

Example:

```c
int main(void)
{
    int x = 1;
    return x << 20;
}
```

The compiler says:

```
example.c:4:14: warning[W-SHIFT]: the shift count 20 is outside 0..15 for 'int'
        return x << 20;
                 ^
```

**What to do.** Use a count from 0 to width-1; cast the left operand to a wider type first if you need more bits (`(unsigned long)x << 20`).

### W-DIV0

**Division by zero.** A division or remainder by a constant zero. The result is all ones (and the remainder equals the dividend), as the dialect defines.

Example:

```c
int main(void)
{
    return 4 / 0;
}
```

The compiler says:

```
example.c:3:14: warning[W-DIV0]: division by zero (the result is all ones, DIALECT.md)
        return 4 / 0;
                 ^
```

**What to do.** Remove the division. (The warning is given where the operands are constants; a divisor that is only zero at run time is not detected.)

### W-BOUNDS

**Index past the end.** A constant index is at or past the end of the array it indexes. The access is made anyway and reads or writes memory next to the array.

Example:

```c
int a[4];
int main(void)
{
    return a[4];
}
```

The compiler says:

```
example.c:4:13: warning[W-BOUNDS]: the index 4 is outside the array 'a' of 4
        return a[4];
                ^
```

**What to do.** Use an index below the array size.

### W-UNUSED

**Value not used.** An expression statement computes a value and throws it away, for example `x + 1;`.

Example:

```c
int main(void)
{
    int x = 1;
    x + 1;
    return x;
}
```

The compiler says:

```
example.c:4:7: warning[W-UNUSED]: the value of this expression is not used
        x + 1;
          ^
```

**What to do.** Assign the value, or remove the statement. A call whose result is ignored is not reported.

### W-DECL

**Empty declaration.** A declaration declares no name (`int;`).

Example:

```c
int;
int main(void) { return 0; }
```

The compiler says:

```
example.c:1:1: warning[W-DECL]: this declaration declares nothing
    int;
    ^^^
```

**What to do.** Remove it, or give it a name.

### W-MULTICHAR

**Multi-character constant.** A character constant has several characters (`'ab'`). Its value is the characters packed into an integer, first character in the high byte.

Example:

```c
int c = 'ab';
int main(void) { return c; }
```

The compiler says:

```
example.c:1:9: warning[W-MULTICHAR]: multi-character character constant
    int c = 'ab';
            ^
```

**What to do.** Use a string, or one character.

### W-CONFIG

**Configuration value cut.** A value for an ID location does not fit the 16-bit location and was truncated.

Example:

```c
#pragma config IDLOC0 = 0x12345
int main(void) { return 0; }
```

The compiler says:

```
example.c:1:1: warning[W-CONFIG]: 0x12345 does not fit an ID location and is truncated to 0x2345
    #pragma config IDLOC0 = 0x12345
    ^^^^^^^
```

**What to do.** Use a value that fits.

### W-PP-WARNING

**`#warning`.** A `#warning` directive was reached. The build continues.

Example:

```c
#warning check the clock before use
int main(void) { return 0; }
```

The compiler says:

```
example.c:1:1: warning[W-PP-WARNING]: #warning check the clock before use
    #warning check the clock before use
    ^^^^^^^^
```

**What to do.** The program's own message; act on it as it says.

### W-PP-REDEF

**Macro redefined.** A macro is defined again with a different body. The new definition is used from here on.

Example:

```c
#define N 1
#define N 2
int main(void) { return N; }
```

The compiler says:

```
example.c:2:9: warning[W-PP-REDEF]: 'N' redefined
    #define N 2
            ^
```

**What to do.** `#undef` it first, or make the definitions identical.
