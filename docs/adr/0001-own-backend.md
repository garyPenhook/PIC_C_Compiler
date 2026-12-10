# ADR 0001: the compiler owns its back end

Status: accepted 2026-12-03

## Context
The compiler has to build, test and run on its own, with no knowledge of any other compiler.

## Decision
The back end (`crates/backend`) and the device description loader (`crates/devdesc`) are crates of this repository, and
`devices/*.toml` is built into the program. Nothing refers to a source tree outside this folder. The only outside programs
are the assembler (`pic-as`) and the device pack, and, for the tests, a simulator.
Since the built-in assembler (`crates/backend/src/hexasm.rs`), a PIC18 or PIC16 hex file needs neither of the first two.

## Consequences
* A back-end fix made elsewhere does not arrive by itself.
* The back end can be changed to suit C without regard to any other user.
* The PIC16 and dsPIC33 generators were written first and unit-tested; the front end now accepts the PIC18 and the enhanced mid-range PIC16, and not yet the dsPIC33.
