# ADR 0002 — Whole-program compilation only (D2)

Status: accepted 2026-12-01

## Context
Overlaid static frames, the call-graph stack-depth proof and dead-routine removal are computed over the whole `Program`.
There is no object file or link step.

## Decision
`cpic` compiles all `.c` files of a project into one `Program` (a unity build with per-translation-unit name scoping).
No `.o` or `.a` output. The C library ships as source or pre-lowered IR.

## Consequences
* The overlay, stack-depth and dead-code properties stay sound.
* No separate compilation and no third-party binary libraries.

## How to reverse
Not planned for v1. It would remove the properties above.
