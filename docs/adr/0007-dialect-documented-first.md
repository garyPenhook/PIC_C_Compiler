# ADR 0007 — Dialect is written down before code depends on it (D7)

Status: accepted 2026-12-01

## Decision
`docs/DIALECT.md` records: `int` width, plain `char` signedness, shift past the type width, signed overflow,
division by zero. Each entry cites its source (a C standard clause, or the XC8 user's guide, TO VERIFY there)
and has a test.

## Why
Undocumented behaviour becomes accidental API.

## Consequences
Changing any entry needs a new ADR. Back-end division by zero returns all-ones (ABI §3); the C standard calls it
undefined, so this is legal and is recorded as such.
