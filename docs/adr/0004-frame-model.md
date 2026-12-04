# ADR 0004 — Static overlaid frames; software stack for recursion (D4)

Status: accepted 2026-12-01; amended by ADR 0008 (return addresses of recursive routines on the software stack)

## Decision
Functions use static overlaid frames. Recursive functions and functions marked `__reentrant`
use the software stack that the back ends already provide.

## Why
Every existing optimisation and the tested ABI apply unchanged. A second calling convention would have to be
maintained on three cores.

## Revisit when
Measured size loss on real projects from forced non-reentrancy.
