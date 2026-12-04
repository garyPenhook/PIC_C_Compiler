# ADR 0009 — Interim aliasing rule: an object whose address is taken is volatile

Status: accepted 2026-12-01, interim

## Context
The back end's passes reason about stores by variable. A store through a pointer (`Base::Ptr`) can reach any object
whose address was taken, and a pass that does not know that keeps a stale value: silent wrong code. Auditing every
pass in `crates/backend` (`touches`, `Effects`, store forwarding, counted-loop proofs, dead-store removal) is the
highest-risk work of M3 and is not finished.

## Decision
The front end sets `Var.volatile` on every object whose address is taken (`&x`, an array used as a value, `&a[i]`, a
pointer-to-array dereference). The back end already never keeps, merges or drops an access to a volatile object, which
is exactly what an unknown writer needs. No back-end change.

## Consequences
* Correct for every program the front end accepts; the cost is code size and speed for arrays that decay (every access
  to such an array is a real access).
* A pointer made from an integer (`(volatile unsigned char *)0x...`) points at no named object, so nothing is marked. Whether
  the back end may merge two accesses through such a pointer is not proved by this ADR: `tests/c` has no case for it yet,
  and a hand check of the assembly for a `volatile` pointee showed every read and write kept. Open item for the G3 audit.
* Device registers and flash tables are not data objects of this kind and their addresses are still refused.

## How to reverse
Replace the flag with the audited alias sets of G3: an address-taken set per program, and in each pass the rule
"a `Deref` store touches every member of that set". Each rule gets a test in `tests/c/alias.c` that fails when the rule is
removed. The tests written for this ADR stay and must still pass.
