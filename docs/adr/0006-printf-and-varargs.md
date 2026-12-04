# ADR 0006 — Compile-time-specialised printf; no varargs in v1 (D6)

Status: accepted 2026-12-01

## Decision
`printf` family functions are specialised at compile time from constant format strings.
A non-constant format is an error with a fix-it. User-defined variadic functions are not supported in v1.

## Why
The static-frame ABI has no place for a variable argument list. Specialisation gives smaller code than a run-time
format parser and moves failures to compile time.

## Revisit when
A project needs run-time formats. Then add an opt-in software-stack varargs implementation (`#option FullPrintf`).
