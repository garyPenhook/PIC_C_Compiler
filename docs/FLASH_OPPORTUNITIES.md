# Flash: where the generated code can still get smaller

Review of the code generators, the optimiser and their output, 2026-12-18, cpic 0.21.0 (commit 587a090). Items 1, 3, 4, 5, 6, 7, 8, 9, 10 and 11 were built on
2026-12-18 (see the changelog); item 2 is built in part (the double `return` and the branch over a branch; the reload after a store is left, as the flags `mov` sets could not be checked against a dsPIC document here, and locals in `W10..W13` are in, for byte and word locals but not parameters, 2 to 3% smaller). Item 11 is done for joined bytes, masks shifted in a byte, masked indexes and temporaries read as a byte. `benchmarks/size/GAPS.md` holds the gaps found and fixed before this; none of them is repeated here.

Units: **bytes** on the PIC18, **words** on the PIC16 and the dsPIC33. All builds use the default options (optimise for
size).

How sure each figure is:

* **Measured**: the change was tried in a throw-away copy of the compiler and the programs were built with it.
* **Rewritten source**: the C was rewritten so that the compiler has nothing left to reduce; the difference is what a
  fix could reach on that statement.
* **Counted**: counted in the generated assembly. An estimate, not a build.

## Summary

| # | Opportunity | Parts | Saving | How sure | Work |
|---|---|---|---|---|---|
| 1 | Shared code blocks (the outliner) on the PIC16 | PIC16 | 510 of 6106 words (`large.c`), 345 of 4159 (`bench.c`), 28 to 58 on three smaller programs | measured | medium |
| 2 | Optimise the dsPIC33 output at all | dsPIC33 | cpic is 1.7 to 2.8 times XC-DSC's program code | measured gap | large |
| 3 | Bank selections around common RAM | PIC16 | at least 78 words (`bench.c`), 47 (`large.c`) | counted | small |
| 4 | Two-byte flash pointers on parts over 64 KB | PIC18 | 52 bytes (`large.c`), 44 (`textproto.c`, 6.6%) | measured | medium |
| 5 | Place shared blocks and routines near their callers | PIC18 | at most 362 bytes (`large.c`), 102 (`bench.c`) | counted | medium |
| 6 | Let the PIC18 outliner count a call as one word | PIC18 | 44 bytes (`logger`), 24 (`thermostat.c`), 16 (`fixmath.c`) | measured | small |
| 7 | `switch`: keep a byte subject in a byte, and treat case labels as local | PIC18, PIC16 | 48 bytes / 42 words on one 8-case `switch` | measured | small |
| 8 | Multiply by a constant: skip the bytes known to be zero | PIC18 | 26 bytes a statement, 48 in `large.c` | measured | small |
| 9 | Start-up clearing of more than 255 bytes | PIC16 | at least 28 words (`bench.c`), 12 (`large.c`) | counted | small |
| 10 | Test a 16- or 32-bit value for zero with `iorwf` | PIC16 | about 50 words (`large.c`), 32 (`bench.c`) | counted | small |
| 11 | Byte-wide work done in 16 or 32 bits | PIC18, PIC16 | 18 to 68 bytes, 13 to 17 words a statement | rewritten source | medium |

Suggested order: 7, 8, 6, 3 (small and local), then 1 (the largest gain on the PIC16), then 4, 9, 10, 5, 11. Item 2 is a
project of its own.

Items 1, 6, 7 and 8 were tried together and one at a time. The savings do not add up exactly: a shorter sequence also
leaves the outliner less to share.

## 1. Shared code blocks on the PIC16

`outline.rs` moves repeated instruction runs into shared blocks (`__PLn`). `codegen.rs` calls it for the PIC18;
`codegen16.rs` never does, although its size report already has a line for `__PL0`.

It pays more on the PIC16 than on the PIC18, because `call` and `return` are one word each: a run of three words used
three times already saves.

| Program | Now | With the outliner | Change |
|---|---|---|---|
| `large.c` (16F18076) | 6106 | 5596 | -510 (8.4%) |
| `bench.c` (16F18076) | 4159 | 3814 | -345 (8.3%) |
| `thermostat.c` | 932 | 874 | -58 (6.2%) |
| `fixmath.c` | 441 | 397 | -44 (10.0%) |
| `textproto.c` | 392 | 364 | -28 (7.1%) |
| `kernels.c` | 126 | 124 | -2 |

This matters most on `bench.c`, the one program here where XC8 `-Os` is smaller than cpic on the PIC16: 3663 words
against 4159.

To do:

* Run it after `opt::drop_redundant_movlb`, with the size functions of the PIC16 (`words_of16`, `assemble16`), a call
  counted as one word, and `brw`, `movlp`, `fcall` and `ljmp` added to the instructions a block cannot hold.
* On a program of more than one 2K page, a call may also need a `movlp`. The prototype compares whole images built with
  paging, so it never made a program larger, but it picks its blocks without counting the `movlp`.
* Cost: each shared run takes a call and a return longer, and a run that does not end in a call uses one more stack level.
  Keep the PIC18's rule of `stack_levels + 3 <= hw_stack`, and leave it out under `-O2`.

## 2. The dsPIC33 output is not optimised

`codegen33.rs` writes its assembly directly. No peephole pass, tail merge or outliner runs on it, and every local lives
in RAM, so most statements load W0, work, and store W0 again.

| Program | cpic, whole image | XC-DSC 4.00 `-Os`, without its start-up code | Ratio |
|---|---|---|---|
| `kernels.c` | 149 | 69 | 2.2 |
| `fixmath.c` | 262 | 113 | 2.3 |
| `textproto.c` | 477 | 170 | 2.8 |
| `thermostat.c` | 624 | 358 | 1.7 |

The XC-DSC column leaves out about 160 words of its C start-up, which cpic does not need; with them, cpic's image is
the smaller one for `kernels.c` and `fixmath.c`. The gap is in the program code, so it grows with the program.

Seen in the listings, cheapest first:

* Two `return`s in a row at the end of a routine: 50 in `large.c`, 16 in `thermostat.c`. One word each.
* A conditional `bra` over a `bra`: 9 in `large.c`.
* A value loaded again straight after it was stored: 25 in `large.c`.
* `push W0` / work / `pop W0` to keep one operand, where a free register would do (`c ^= *p++` in `crc16`).
* `mov f, W0` / `and #1, W0` / `cp W0, #0` for a bit test.
* Locals kept in W registers inside a leaf routine: the largest part of the gap, and the largest job.

The first three need only an item list and a small peephole pass, as the other two generators have.

## 3. Bank selections that select nothing (PIC16)

From `rnd` in `bench.c`:

```
movlb 16
movf __A0, w            ; __A0 is in common RAM: the same in every bank
movlb 1
xorwf C_rnd__x, f
```

Both `movlb` are useless: the first is for an access that needs no bank, and the second only undoes it. `rnd` repeats this
for each byte of three 32-bit operations.

`pass_empty_banks16` (`peephole.rs`) removes a `movlb` only when **no** instruction stands between it and the next one.
`drop_redundant_movlb` (`codegen16/opt.rs`) removes one that selects the bank already selected.

Fix: also remove a `movlb` when every file access before the next `movlb` is to common RAM or a core register, then run
`drop_redundant_movlb` again. Counted in straight-line code only, so these are minimums: 458 to 380 in `bench.c`, 426 to
379 in `large.c`. The four small programs fit in one or two banks and gain nothing.

Also, `drop_redundant_movlb` takes the bank as unknown after every call. The PIC18 pass works out what a called routine
leaves (`pass_redundant_movlb_flow`); the PIC16 could do the same. Not measured.

## 4. Three-byte flash pointers on parts over 64 KB (PIC18)

`main.rs` sets `flash_small`, which allows two-byte pointers into program memory, from the size of the **part**. On a
128 KB part every such pointer takes three bytes, even when all constants lie below 64 KB, as they do in every program
here.

Measured by giving the 18F27Q10 description 64 KB and changing nothing else:

| Program | 128 KB | 64 KB | Change |
|---|---|---|---|
| `textproto.c` | 670 | 626 | -44 (6.6%) |
| `large.c` | 9098 | 9046 | -52 |
| `bench.c`, `thermostat.c`, `fixmath.c`, `kernels.c` | | | 0 |

It also saves a byte of RAM for each such pointer.

Fix: build with two-byte pointers first, and use that build when the image (or at least its constant data) ends below
0x10000. This is how `narrow_bytes` already tries one-byte pointers. The checks for addresses above 0xFFFF (`__at`,
configuration words, ID locations) and for pointers that are used in part must stay.

Related: a table of pointers to strings takes three bytes an entry on every PIC18 (`FlashObj::relocs`), though the third
byte is always 0 when the image is below 64 KB. Two bytes an entry would also make the index a shift instead of a
multiply by 3.

## 5. Calls out of `rcall` reach (PIC18)

`rcall` is one word and reaches 1K words; `call` is two. `large.c` has 228 `call` and 54 `rcall`; `bench.c` has 63 and 47.
The outliner puts all shared blocks at the end of the image, and the program body, which makes most of the calls, is
at the start.

If each routine and block stood where it is in reach of most of its callers, `large.c` would save at most 181 words
(362 bytes) and `bench.c` 51 (102 bytes). These are upper bounds: they ignore that the moved code pushes other things
apart.

Cheapest form: put a block after the first unconditional `bra` or `return` near the middle of its callers, assemble, and
keep the order only when the image is smaller. Programs under about 1K words have nothing to gain.

## 6. The PIC18 outliner overprices a call

`outline()` counts every call to a shared block as two words. In a program under about 1K words they all become `rcall`,
one word, so runs of two and three words that would pay are left alone.

| Program | Now | Call counted as one word |
|---|---|---|
| `logger` | 2242 | 2198 |
| `thermostat.c` | 1642 | 1618 |
| `fixmath.c` | 786 | 770 |
| `textproto.c` | 670 | 668 |
| `bench.c` | 5442 | 5444 |
| `large.c` | 9098 | **9148** |

On a large image the blocks are out of reach, so the one-word price is wrong there. Run `outline()` with both prices and
keep the smaller result. With item 5 done as well, the one-word price would be right more often.

## 7. `switch`

Two separate causes, both small fixes.

**A byte subject is widened.** When the subject is not a plain variable (a `volatile`, a register, `*p`, a call), the
front end copies it to a temporary after promoting it to `int` (`src/lower.rs`, `switch_stmt`). Each case then compares
two bytes, and the jump table (`dense_shape`), which needs a byte, is never used.

**Case labels stop the peephole passes.** Case labels are named `__CLn` (`src/lower.rs`), but `local_label()` in
`peephole.rs` accepts only `_L`. The passes take each case for the start of a new routine: equal endings of two cases are
not merged, and case labels nobody uses stay.

| `switch (a8)`, `a8` volatile | Part | Now | Byte subject | Local labels | Both |
|---|---|---|---|---|---|
| 8 cases, 0 to 7 | PIC18 | 136 | 104 | 120 | 88 |
| | PIC16 | 85 | 51 | 77 | 43 |
| 4 cases, spread out | PIC18 | 78 | 56 | 70 | 48 |
| | PIC16 | 47 | 34 | 43 | 30 |

In whole programs, both together: `large.c` -8 bytes / -24 words, `bench.c` -12 / -5, `textproto.c` -12 / -5,
`thermostat.c` -12 / -3. A `switch` on a received character or a register is common in firmware, so real programs may
gain more than these do.

## 8. Multiplying by bytes that are zero (PIC18)

`(uint32_t)u16 * 1000` multiplies all four bytes of the widened value, two of which are always zero:

```
movlw 0
mullw 0xE8
movf PRODL, w, c
addwf __C3, f, c        ; adds zero
```

`gen_mul` (`codegen.rs`) knows the true width of a variable read in place and of a widened byte, but not of a widened
16-bit value that goes through `__A`. Fix: when the operand is an unsigned widening, use the width it had before. The
statement goes from 114 to 88 bytes, `g32 += (uint32_t)u16 * 1000` from 118 to 92, and `large.c` is 48 bytes smaller.

The same would help an operand masked to a byte (`x & 15`), as in the index arithmetic of item 11.

## 9. Clearing RAM at start-up (PIC16)

The clear loop counts in one byte, so each run of 255 bytes gets a loop of its own: ten words, four of which load FSR0
again although it already points at the right byte.

`bench.c` has 10 such loops (100 words) and `large.c` 6 (60 words). In 7 and 3 of them the run starts exactly where the last
one ended: leaving out the reload saves 28 and 12 words. One loop with a two-byte count for a long stretch would save
more. XC8's whole start-up for `bench.c` is 33 words; cpic's is 109.

## 10. Testing a wide value for zero (PIC16)

`if (u32)` tests each byte and branches: `movf f, f` / `btfss STATUS, 2` / `bra`, three words a byte. `movf` of the first
byte into W and `iorwf` of the others needs one skip and one branch for them all, so each byte after the first costs one
word instead of three.

Places in the output where two such tests follow each other: 25 in `large.c`, 16 in `bench.c`, at two words each.

It changes W, so it applies where W is not needed afterwards. A 16-bit loop test (`while (n)`) gets it too.

## 11. Byte-wide work done in 16 or 32 bits

C promotes to `int`, and some shapes are not narrowed back.

| Statement | Rewritten so that nothing is left to reduce | PIC18 | PIC16 |
|---|---|---|---|
| `a<<24 \| b<<16 \| i<<8 \| c` into a `uint32_t` | the four bytes stored one by one | 114 to 46 | 44 to 27 |
| `if (g8 & (1 << (i8 & 7)))` | the same with the mask cast to `uint8_t` | 70 to 44 | 37 to 24 |
| `recs[i8 & 15] = recs[a8 & 15]` | the indexes in `uint8_t` variables first | 94 to 76 | 56 to 39 |
| `a8 & 1 ? b8 \| 0x10 : b8 & ~0x10` | clear the bit, then set it under an `if` | 38 to 26 | 18 to 13 |

* **Joining bytes**: an OR of values shifted by whole bytes, with no two in the same place, is a set of byte copies. This is
  how most drivers read a 16- or 32-bit value from a sensor or a message, so it is worth doing first.
* **Bit masks**: the result of `&` with a byte depends only on the low byte of the mask, so the shift can be done in a byte.
  `low_byte_suffices` in `opt/byte_range.rs` is the place to look.
* **Indexes**: `x & 15` fits a byte whatever `x` is, so the multiply by the element size can too.

## Second review, 2026-12-20 (cpic 0.26.0)

Items 12 to 17 were built on 2026-12-20.

| # | Opportunity | Parts | Saving | How sure |
|---|---|---|---|---|
| 12 | Page selections in programs with pointers, `brw` or a signed 32-bit division (built) | PIC16 over 2K words | 278 words (`bench.c`), 402 (`large.c`) | measured |
| 13 | An index masked to a byte worked in a byte (built) | PIC18 | 18 to 28 bytes a statement, 30 in `bench.c` | measured |
| 14 | Initial values of arrays copied from a table, as the PIC18 does (`data_images`) (built) | PIC16 | 357 of 1288 words (`tests/c/init_image.c`), 3 (`large.c`), none in the other benchmarks | measured |
| 15 | Initialised single variables in the same table (built) | PIC18 | 44 bytes for twelve 16-bit variables; none in the benchmarks | measured |
| 16 | `*p++ = x` of a byte without a temporary (built) | PIC18, PIC16 | 4 bytes a store, 2 to 3 words; 6 bytes and 2 words in all the benchmarks | measured |
| 17 | dsPIC33: `[Wn+Wb]` and `[Wn+lit]` addressing, zero-extending moves, second operands in their own register (built) | dsPIC33 | 350 of 3502 words (`large.c`), 254 of 2347 (`bench.c`), 6 to 42 on the four smaller programs | measured |

* Item 14 is for the larger tables: the loop costs 14 words for the first run and at most 10 for each further one, as all
  the runs share one table. Of 400 random programs with initialised data, 153 got smaller, 2 one word larger (two clear
  loops that were alike, and so shared, no longer are), and the total went from 52424 to 49537 words.
* Item 15: of 200 random programs with initialised data, 155 got smaller and none larger (247010 to 236564 bytes in all). Of
  the 198 programs in `tests/c` and `tests/c16` that build for the 18F27Q10, 16 got smaller and `bitfields2.c` 2 bytes larger.
* Item 16: the copy of the old pointer was gone already (`sink_steps`); what was left was the value, kept in RAM while FSR0
  was loaded. `while ((*d++ = *s++))` read the stored byte again for its test, which also kept the copy of the old pointer.
  Now the value of an assignment through a stepped pointer comes from where it was made, and the loop is as long as with
  the byte in a variable: 8 bytes shorter on the PIC18, 5 words on the PIC16 and 4 on the dsPIC33; of 16-bit values 24
  bytes, 8 and 4 words. A chain `*d++ = *e++ = x` got 4 bytes larger on the PIC18 and 1 word on the dsPIC33.
* Item 17: the two addressing modes are in DS70005399D, Table 4-15 (pp. 55-56). Most
  of the gain came from the `push`/`pop` pairs around code that left the saved register alone. Still open: a pointer is
  loaded again for each access through it (about 28 places in `large.c`).

## Third review, 2026-12-22 (cpic 0.29.1)

Eleven more programs that use many peripheral modules, on six more parts (`benchmarks/periph`), read in the generated assembly.
All of these were built on 2026-12-22. Savings are over all the benchmarks: 32702 bytes on the PIC18, 16712 words on the PIC16.

| # | Opportunity | Parts | Saving | How sure |
|---|---|---|---|---|
| 18 | Constant tables that hold addresses of variables, in program memory (built) | PIC18, PIC16 | 264 bytes in `k22_menu.c`; none in programs without such a table | measured |
| 19 | Four ways to choose the shared blocks, the smallest kept; dear blocks put back; loops that end at one bit (built) | PIC18, PIC16 | 290 bytes, 131 words | measured |
| 20 | Array elements changed and compared where they are, sums without a first copy, shorter shifts and `switch` chains (built) | PIC16 | 554 words, 317 of them in `bench.c` | measured |
| 21 | Results built where they are wanted, table addresses added in `TBLPTR`, pointer steps past calls (built) | PIC18, PIC16 | about 200 bytes, 79 words | measured |

Still open, counted in the listings of the same programs:

* PIC16: 853 `movlb` in all. Placing small variables before large arrays, tried with four limits for "large", made the total (without
  `large.c`) 1 to 17 words larger out of 11059, so a simple change of the order of placement is not the way to fewer.
* PIC16: 32 copies of a result out of the variable the routine leaves it in, about 64 words.
* PIC18: 24 byte moves that go through `__A`, about 48 bytes.
* `q41_bus.c` is the one program of the twenty that XC8 `-Os` makes smaller (1454 bytes against 1480). (Closed by the fourth
  review: 1404 bytes.)

## Fourth review, 2026-12-23 (cpic 0.30.0)

The same programs. All of these were built on 2026-12-23. Savings are over all the benchmarks: 31940 bytes on the PIC18, 15948
words on the PIC16; together 868 bytes and 429 words.

| # | Opportunity | Parts | Saving | How sure |
|---|---|---|---|---|
| 22 | Rows of the same instruction on neighbouring bytes as calls of one routine, the addresses in `FSR0` and `FSR1` (`outline/rows.rs`) | PIC18, PIC16 | about 780 bytes, 180 words | measured |
| 23 | Bank selections followed through calls and returns (`flow.rs`, `codegen16/banks.rs`) | PIC16 | 140 words | measured |
| 24 | Equal endings anywhere in the program merged into one (`outline/endings.rs`) | PIC18, PIC16 | about 84 bytes, 59 words | measured |
| 25 | Placement that counts the bank of the registers a variable is used with (`codegen16/layout.rs`) | PIC16 | 35 words | measured |

* Item 22 costs speed, so `-O2` leaves it out: with `-Os` `bench.c` takes 2584490 cycles where it took 2179512 (18F27Q10), and
  2743169 where it took 2501476 (16F18076). Leaving rows inside loops alone gives back 4 to 15% of the cycles and loses 18 to 418
  bytes and 10 to 135 words, so they are not left alone.
* A row is only made a call where nothing reads the pointers, or `WREG`, before they are next loaded. That is worked out over the
  whole program, through calls and returns, and an interrupt handler is taken to want them. `MOVIW` changes only the Z flag and
  its step of the pointer none (DS40001799F, p. 385); `LFSR` and `MOVFF` change no flags (DS40002214G, pp. 838-839).
* Compile time (quick build): `large.c` 9.2 to 11.6 seconds on the 18F27Q10 and 8.2 to 12.1 on the 16F18076.

## Looked at and not recommended

* **PIC16 constant tables after all the code**, to leave the lower pages to the code: `large.c` got about 175 words larger,
  because the shared blocks then straddle two pages.
* **Signed compares by the N and OV flags** on the PIC18: the MDB simulator gives OV = 0 for `SUBWFB` of 0x80 - 0x7F with
  borrow (see `codegen.rs`).

* **Sharing the ends of string literals** (`"error"` inside `"io error"`): the tested pair was 4 bytes larger on the PIC18
  and 1 word smaller on the PIC16.
* **Padding strings to an even length** costs at most a byte each, and the programs here have almost no strings.
* **The 16 x 16 to 32 bit multiply helper**: already tried and dropped (`PLAN.md`).
* **Setting up registers from a table** of addresses and values: about 48 bytes over all PIC18 programs, nothing on the PIC16.
* **A second search for shared blocks inside the shared blocks**: 2 bytes and 16 words, for one more level of the return stack.
* **Choosing banks by counting the selections each choice needs** (PIC16): 218 words worse than placing together what is used
  together.
* **Rows of `clrf`, and rows between two places in memory, on the PIC16**: about 16 words.

## How this was measured

* Programs: `benchmarks/size/*.c`, `benchmarks/bench.c`, `benchmarks/large/large.c` and `benchmarks/logger/c`. PIC18 figures are
  for the 18F27Q10 (`logger`: 18F14Q41), PIC16 figures for the 16F18076 (single statements: 16F18345), dsPIC33 figures for
  the 33CK64MC105.
* Single statements were built as the body of a function that `main` calls for ever, with the declarations given in
  `benchmarks/size/GAPS.md`. The sizes include start-up code, so compare the two figures of a pair.
* XC8 4.00 and XC-DSC 4.00, both with `-Os`. XC8 does not build `large.c` for the PIC16 (error 1466), so there is no figure
  for it. XC8 also did not finish building statements that branch when they stood in `main` itself.
* The prototypes (items 1, 6, 7 and 8) are not in this repository. With all of them on, the 250 tests of `tests/exec.rs`
  and the 6 of `tests/pic16.rs` passed in the simulator. Items 3, 5, 9, 10 and 11 were not prototyped.
* Hardware facts used: `rcall` is one word and reaches 1K words (DS40002043F, 38.1, p. 663); 16 bytes of common RAM are
  accessible from all banks (DS40002343F, 9.2.6, PDF p. 44); `call` and `return` on the PIC16 are one
  14-bit opcode each, two cycles (DS40002343F, Table 41-3, p. 594).
