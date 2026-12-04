# Changelog

## 0.1.0
* First version of `cpic` as a self-contained compiler: C99/C11 front end, its own back end and device loader, device
  descriptions built into the program.
* Fixed: optimised code could give wrong results where two routines' variables share RAM under different names (a `float`
  result carried into the next operation, for example). Some programs are a few words larger for it.
* Fixed: `strtol` and `strtoul` saturate on overflow, leave `end` at the start of a string without digits, and take a
  `const char **` end for strings in program memory.
* Fixed: `%f` rounds from the exact value; 64-bit programs written `long int long` or with large unsuffixed constants link;
  `long long` works as a `switch` subject, array index and pointer offset; structures from `?:`, `=` and `,` are usable;
  unsized arrays of structures may leave braces out; `(void)x` no longer warns.
* Fixed: a designator after elements with braces left out (`struct p t[4] = { 1, 2, [3] = 5 };`) hung the compiler.
* Fixed: a structure argument could receive a value written by a later argument; an initialiser such as `*p` was not taken
  as a structure when braces were left out; a negative index in an unsized array's initialiser is now `E-INIT`.
