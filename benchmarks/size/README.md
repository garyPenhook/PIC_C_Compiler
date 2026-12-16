# Size benchmark

Flash and RAM of cpic on four portable programs, next to XC8 and SDCC on the same programs and parts, so that the
size gap is tracked from release to release and a change that makes code larger shows.

| Program | What it exercises |
|---|---|
| `kernels.c` | CRC-16 over a generic pointer, a struct-array walk, an indexed store loop, signed clamping |
| `fixmath.c` | 16/32-bit multiply and divide, integer square root, Q8.8 multiply, an IIR filter, BCD |
| `textproto.c` | A UART-style command parser: state machine, string tables, decimal formatting |
| `thermostat.c` | A controller with a data log: table interpolation, a state machine, a ring buffer of structures, function pointers, 16/32-bit division. `cc -DHOST` prints its expected results |

The programs use no device header, so the same source builds with every compiler.

## Running

```sh
cargo build --release
tools/size-bench/size_bench.py                                     # the table
tools/size-bench/size_bench.py --compare benchmarks/size/baseline.tsv  # and the change; exit 1 if a cpic row grew
tools/size-bench/size_bench.py --write benchmarks/size/baseline.tsv    # new reference (say why in the commit)
tools/size-bench/attribute.py thermostat                           # then: flash by source function, cpic and XC8
```

Parts: PIC18F45K22 and PIC16F18345, the parts SDCC 4.6.5 was measured on. Flash is in bytes on the PIC18 and words on
the PIC16; RAM is bytes. `x XC8` is the row's flash divided by XC8's `-Os` on the same program and part.

| Column | Built | Where the numbers come from |
|---|---|---|
| `cpic` | here | `target/release/cpic`, its Flash and RAM report |
| `xc8 -O2`, `xc8 -Os` | here, when XC8 is installed | `xc8-cc` (v4.00 when recorded), its memory summary |
| `sdcc-4.6.5` | no | `sdcc-4.6.5.tsv`: SDCC 4.6.5 r17356 with gputils 1.5.2, `default` flags and, on the PIC18, `opt` (`--optimize-cmp --optimize-df --obanksel=2`); measured once, kept as a fixed reference |

`baseline.tsv` holds the cpic and XC8 rows of the last recorded run.

## Where it stands (2026-12-12, cpic 0.5.0)

| Program | Part | cpic | XC8 -Os | SDCC 4.6.5 |
|---|---|---|---|---|
| kernels | 18F45K22 | 250 B (0.84×) | 298 B | 1042 B (3.50×) |
| fixmath | 18F45K22 | 786 B (0.78×) | 1006 B | 3334 B (3.31×) |
| textproto | 18F45K22 | 630 B (0.89×) | 706 B | 2324 B (3.29×) |
| kernels | 16F18345 | 142 words (0.81×) | 175 words | 440 words (2.51×) |
| fixmath | 16F18345 | 457 words (0.81×) | 562 words | 1571 words (2.80×) |
| textproto | 16F18345 | 401 words (0.91×) | 440 words | 1187 words (2.70×) |

RAM: cpic 42–82 bytes, XC8 42–76, SDCC 109–333.

`thermostat.c`, added later (2026-12-15, cpic 0.19.1; SDCC not measured). All builds left the host's results in the
simulator.

| Part | cpic | XC8 -Os | XC8 -O2 | RAM: cpic / XC8 -Os |
|---|---|---|---|---|
| 18F45K22 | 1758 B (1.00×) | 1764 B | 1904 B | 161 / 176 |
| 16F18345 | 1108 words (1.11×) | 1000 words | 1165 words | 165 / 175 |

Since 2026-12-16, with power-of-two `/` and `%` reduced, cpic is 1682 B (0.95×) and 991 words (0.99×); with the pointer-to-element fixes, 1680 B (0.95×) and 958 words (0.96×); with fewer copies, 1672 B (0.95×) and
932 words (0.93×).
With the old value of `x++` used in place, FSR0 stepped from field to field on the PIC18 and unused temporary areas
left out of RAM, it is 1642 B (0.93×) and 932 words, with 161 and 159 bytes of RAM; with unused temporaries and locals
left out as well, 159 and 157.

The causes of the gaps, and the fixes to make, are in [GAPS.md](GAPS.md).
