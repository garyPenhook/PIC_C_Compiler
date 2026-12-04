# ADR 0012 — Bit-fields wider than a byte, and signed bit-fields

Status: accepted 2026-12-04

## Context
The bit-fields of `cpic` were XC8's (DS-50002737L 5.3.5.2): at most 8 bits, inside one byte, always unsigned. XC8 v4.00 refuses
a wider field ("bit-field too large") and treats a `signed` one as unsigned with a warning ("signed bitfields are not
supported"); `cpic` did the second without the warning. C99 6.7.2.1 allows a field as wide as its type, and a field declared
`signed int` is signed. Only the plain `int` specifier leaves the signedness to the implementation (6.7.2p5).

## Decision
* A field of up to 8 bits is laid out as before: from the low bit of a byte upwards, never across a byte; one that does not fit
  in what is left of the byte starts the next one. Programs that XC8 compiles keep XC8's layout.
* A wider field, up to the width of its type (16 for `int`, 24 for `__int24`, 32 for `long`), starts a new byte and takes the
  bytes it needs, least significant first. What it leaves of its last byte is open to the following fields. In a union it is at
  offset 0 like any member.
* A field of plain `int` is unsigned, as in XC8. Every other field has the signedness of its type: `signed int`, `signed char`,
  `short`, `long`, a typedef name of a signed type, and an enumerated type with a negative constant make a signed field, whose
  value is extended from its top bit when read.
* A value read from a field has a type that holds all its values: `signed char` or `unsigned char` for a field of up to 8
  bits, `int` for one narrower than 16 bits, and from 16 bits up the field's own type (`unsigned int` for 16 unsigned bits).
  The integer promotions then work as C99 6.3.1.1p2 says.
* A field is read and written through the bytes that hold it, at their width: a store of a field that shares a byte with
  others is a read-modify-write of those bytes, as before.

## Why not
* Packing a wide field from where the last one ended, across byte boundaries, saves at most 7 bits a field and makes every
  access shift across several bytes. Starting a wide field on a byte keeps its reads and writes a mask at most.
* Making plain `int` fields signed, as GCC does, would change what a program written for XC8 computes without a word.

## Consequences
* Programs that use only what XC8 accepts compile as before; `tests/c/bitfields.c` is still compared with XC8.
* Wide and signed fields have no oracle: `tests/c/bitfields2.c` checks them against computed values and the static image
  byte by byte.
