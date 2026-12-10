# cpic: a C compiler for PIC microcontrollers

`cpic` compiles C99 and C11 programs for PIC18, enhanced mid-range PIC16 (PIC16F/LF) and dsPIC33CK64MC105 microcontrollers. It is self-contained: front end, back end and device
descriptions are all in this repository. The PIC18 and PIC16 hex files are written by `pic-as` of MPLAB XC8 when it is installed, and by `cpic` itself when it is not (`--builtin-assembler`); the dsPIC33 needs XC-DSC.

```
cargo build --release
target/release/cpic examples/blink.c --device 18F27Q10 -o blink.hex
```

A program of several source files names them all on the command line: `cpic main.c uart.c --device 18F27Q10`.

Programs include `<cpic.h>` for the registers of the part. The compiler writes those declarations from `devices/*.toml`,
which `tools/devgen` generates from the device packs (`cargo run -p devgen -- gen <pack>/edc/<PART>.PIC devices/<part>.toml`).

* [User's guide](docs/MANUAL.md)
* [Implementation-defined behaviour](docs/DIALECT.md) and [conformance table](docs/CONFORMANCE.md)
* [Plan](PLAN.md)

`cargo test --workspace` runs the tests. The execution tests need a simulator, by default
`../picsim/target/release/basil-sim` (`CPIC_SIM` names another path); when XC8 is installed they also compare results
with it.

[The size benchmark](benchmarks/size/README.md), flash and RAM next to XC8 and SDCC 4.6.5, runs apart from
`cargo test`: `tools/size-bench/size_bench.py`.

Licence: GPL-3.0 (see `LICENSE`).
