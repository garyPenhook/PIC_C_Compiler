# Logger: cpic against Basil on a program of several modules

A sensor data logger for the PIC18F14Q41 (16 KB flash, 1024 bytes SRAM: DS40002242F, Table 1): three channels are
sampled (simulated), filtered, linearised, checked for alarms and logged, and every eighth tick a framed packet and a
line of text are built. `c/` and `basil/` hold the same program, seven modules and `main`, written statement for
statement alike with the same integer widths. Both leave the same twelve results in `res` and set `done`.

```sh
cpic c/*.c --device 18F14Q41 -o c.hex
basil basil/main.bas -o b.hex
basil-sim c.hex --device 18F14Q41 --dump C_res:24,C_done:1
basil-sim b.hex --device 18F14Q41 --dump LOGGER_RES:24,LOGGER_DONE:1
```

## Measured 2026-12-07 (basil 0.1.317, basil-sim)

| | flash bytes | RAM bytes | cycles to `__halt` |
|---|---:|---:|---:|
| cpic at 1ec0c7b | 2300 | 386 | 1,212,408 |
| cpic after the changes this comparison led to | 2234 | 386 | 1,150,175 |
| Basil | 2250 | 384 | 1,132,840 |
| cpic (after) / Basil | 0.993 | 1.005 | 1.015 |

## Writing the C idiomatically costs more

Measured with cpic at 1ec0c7b.

The first version of the C passed the frame's values as `const u16 *` and used `?:` where the Basil has `If`/`Else`:
2440 bytes, 392 bytes of RAM, 1,246,455 cycles. A pointer to `const` is a 3-byte generic pointer in cpic (ADR 0003),
and Basil's `ByRef` is a data pointer, so `const` alone was 114 bytes and 4 bytes of RAM of that difference.
