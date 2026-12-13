# Appendix D. Tools for AI Coding Assistants

Part of the [cpic C Compiler User's Guide](../MANUAL.md).

[`cpic-agentic`](https://github.com/garyPenhook/cpic-agentic) is a separate project that lets an AI coding assistant work with this compiler: build a program and read
its diagnostics, see its size, run it in the PicSim simulator, and program a board with a PICkit 4. The compiler does not
need it, and nothing in this appendix changes what `cpic` does.

Get it with

```sh
git clone https://github.com/garyPenhook/cpic-agentic.git ~/apps/cpic-agentic
```

The instructions below assume it is there. The outputs shown were captured from `cpic` 0.3.0,
`basil-sim` 0.2.17 and MPLAB X v6.35; paths, versions and sizes differ from one installation to another.

## D.1 What it contains

| Part | What it is |
|---|---|
| MCP server `cpic` | a program that offers the compiler, the simulator and the programmer to the assistant as eight *tools*, over the Model Context Protocol (MCP) |
| Skills | six short instruction files, one for each kind of work, that tell the assistant which tool to use and what to check |
| Routing rule | two sentences that make the assistant start any PIC request with the routing skill |
| Examples | three tested programs for the PIC18F27Q10 |
| `install.sh` | puts the above into a firmware project |

Two other servers are used by the skills when they are installed: one that searches the Microchip data sheets and errata
on your computer, and one that downloads them. They are not part of `cpic-agentic`. Without them the assistant has no
source for what a register bit does, and the skills tell it to say so.

## D.2 What you need

| Needed for | Requirement |
|---|---|
| everything | Python 3.11 or later with the `mcp` package |
| building | `cpic` on the `PATH`, or `CPIC_BIN` |
| diagnostics text and register information | a checkout of the compiler: `~/apps/PIC_C_Compiler`, or `CPIC_REPO` |
| simulating | PicSim's `basil-sim` on the `PATH`, or `CPIC_SIM` |
| programming | MPLAB X IPE (its `ipecmd.sh` is found under `/opt/microchip/mplabx`, or set `CPIC_IPECMD`) and a PICkit 4 |

| Variable | Meaning | When not set |
|---|---|---|
| `CPIC_BIN` | the compiler to run | `cpic` on the `PATH` |
| `CPIC_REPO` | the compiler's checkout | `~/apps/PIC_C_Compiler` |
| `CPIC_SIM` | the simulator | `basil-sim` on the `PATH` |
| `CPIC_SIM_DEVICES` | PicSim's folder of device files | PicSim finds its own |
| `CPIC_IPECMD` | MPLAB's programmer command | `ipecmd.sh` on the `PATH`, else the newest MPLAB X installation |

## D.3 Installing it into a project

```sh
~/apps/cpic-agentic/install.sh ~/projects/my-board
```

The installer writes the skills, the routing rule and an entry for the server into the project, and prints one line for
each thing it writes. The server entry, in the project's `.mcp.json`, is

```json
{
  "mcpServers": {
    "cpic": {
      "type": "stdio",
      "command": "/home/you/apps/cpic-agentic/run-mcp.sh"
    }
  }
}
```

Running the installer again brings the files up to date and prints `already up to date` when there is nothing to do:

* other servers in `.mcp.json`, and other text in the project's instruction file, are kept;
* a skill you have edited is kept, and the installer says so; `--force` replaces it;
* if `.mcp.json` is not valid JSON, nothing at all is changed.

Restart the assistant in the project afterwards, so that it loads the server. Another MCP client can use the server
alone: register `run-mcp.sh` as a server that talks over standard input and output.

## D.4 Using it

You ask in ordinary words, and the assistant chooses the tools. For example:

| You ask | What happens |
|---|---|
| "Is the PIC setup working?" | `doctor` |
| "Blink an LED on RC0 every 500 ms on a 18F27Q10." | the assistant starts from the Timer2 example, checks the registers in the data sheet, calls `build`, then `simulate` |
| "Why is this program so big?" | `size_report`, then changes that are measured by building again |
| "What does `E-DECL` mean?" | `explain_diagnostic` |
| "Does it print the right voltage when RA0 is at half of VDD?" | `simulate` with an ADC value given in a stimulus |
| "Program the board." | `program_device`, which first only shows the command (section D.7) |

## D.5 The tools

All paths are best given as absolute paths. A part may be written `18F27Q10` or `PIC18F27Q10`; a dsPIC is written in full,
`dsPIC33CK64MC105`. When a request cannot be
carried out, the result is `{"ok": false, "error": "..."}` and the text says why.

| Tool | Arguments (those in brackets are optional) | Result |
|---|---|---|
| `doctor` | none | what is installed, where, and which version |
| `list_devices` | [`contains`] | the parts `cpic` can compile for |
| `build` | `sources`, `device`, [`output_dir`], [`defines`], [`include_dirs`], [`optimise`] | diagnostics, memory use, change in size, `.hex` and `.elf` |
| `size_report` | as `build`, without `optimise` | the same, and the compiler's report |
| `explain_diagnostic` | `code` | the entry of chapter 10 |
| `register_info` | `device`, `name` | address, reset value and bit fields |
| `simulate` | `program`, `device`, [`max_cycles`], [`until`], [`dump`], [`stimulus`], [`stimulus_file`] | why it stopped, UART text, values |
| `program_device` | `hex_file`, `device`, [`confirm`], [`power_volts`] | the command, or the programmer's answer |

### D.5.1 `doctor`

Looks for the compiler, the simulator, `ipecmd` and the compiler's checkout. It does not look for a connected
programmer. If the checkout holds a newer build of `cpic` than the one that would be run, the `cpic` entry has a `warning`
with the command that installs it. A `basil-sim` older than 0.2.19 has a warning too.

### D.5.2 `build`

All the sources of one program go in one call, because `cpic` compiles a whole program at once. The files are written to
`build` beside the first source, or to `output_dir`, and are named after the first source. `defines` are `-D` options
without the `-D`; `optimise: false` adds `-O0`. A build is stopped after 600 seconds.

```json
{
  "ok": true,
  "device": "18F27Q10",
  "diagnostics": [],
  "hex": "/home/you/board/build/adc_uart.hex",
  "elf": "/home/you/board/build/adc_uart.elf",
  "memory": {"flash": {"used": 508, "of": 131072, "unit": "bytes"}, "ram": {"used": 29, "of": 3359, "unit": "bytes"}},
  "change": {"flash": 0, "ram": 0}
}
```

`memory` is in the `unit` it names, which is how the compiler counts: flash in bytes on a PIC18 and in words on a PIC16 or
dsPIC33, data memory in bytes. `change` is the difference, in the same units, from the previous build of the same program: the same sources,
part, `defines` and `optimise`. It is `null` the first time. The previous sizes are kept in `.cpic-sizes.json` in the
output folder.

A build that fails gives each diagnostic with its place, and the compiler's output as `output`. The `.hex` and `.elf` of
an earlier build are removed before the compiler runs, so an old file cannot pass for the result.

```json
{
  "ok": false,
  "device": "18F27Q10",
  "diagnostics": [
    {"file": "/home/you/board/bad.c", "line": 1, "column": 25, "severity": "error",
     "code": "E-DECL", "message": "'x' is not declared"}
  ],
  "output": "..."
}
```

### D.5.3 `size_report`

Builds, and returns as `report` what `cpic --report` prints (section 8.2): the words and cycles of each routine that was
not merged into another, and the address of every object in data memory. Use it to find where the bytes are before
changing anything. A report longer than 20 000 characters is cut, and the whole of it is written to a file named in
`report_file`.

### D.5.4 `explain_diagnostic` and `register_info`

`explain_diagnostic("E-UNDEF")` returns that entry of chapter 10, with its example and what to do. An unknown code gives
the list of codes.

`register_info("18F27Q10", "T2CON")` returns

```json
{
  "name": "T2CON",
  "address": "0x0FBC",
  "width": 8,
  "reset_por": "00000000",
  "fields": [{"name": "ON", "bits": "7"}, {"name": "CKPS", "bits": "6:4"}, {"name": "OUTPS", "bits": "3:0"}]
}
```

This comes from the compiler's own device description. It gives names and places, not behaviour: what a bit does is in the
data sheet.

## D.6 Simulating

Give `simulate` the `.elf` of a build. The program runs from reset until it halts or until `max_cycles` instruction cycles
(5 000 000 when not given, at most 500 000 000; the instruction clock of a PIC18 or PIC16 is FOSC/4). A program whose
`main` loops for ever runs to the limit, which is normal. The tool gives up after 300 seconds of real time.

```json
{
  "stopped": "Halt  cycles: 99902  instructions: 66697",
  "uart": {"tx1": "line 1\\r\\nline 2\\r\\nline 3\\r\\n"},
  "notes": [],
  "output": "..."
}
```

| Argument | Use |
|---|---|
| `dump` | variables or registers to print at the end, each `NAME` or `NAME:BYTES`: `["count:2", "LATC"]`. The values are in `output`. A local variable is `function__name`; a variable the optimiser removed does not exist |
| `until` | stop when this function is entered (needs `basil-sim` 0.2.19 or later: 0.2.17 runs past it); a function the compiler merged into its caller has no symbol |
| `stimulus` | the outside world, as the text of a PicSim stimulus file |
| `stimulus_file` | the same, from a file; give one of the two |

To hold the analog input of channel 0 at 512:

```toml
[[adc]]
channel = 0
value = 512
```

Serial input, pin levels and other tables are described in section 7 of PicSim's manual.

Points to keep in mind when reading a result:

* **Read `notes`.** They name what the simulator did not model. It does not model the ADC's FRC clock, for instance, so a
  program that waits for a conversion clocked that way never ends. A register with no model behaves as plain storage.
* **The pin log shows only pins that a peripheral drives**, such as a UART's TX or a PWM output. To check a pin that the
  program sets itself, dump `LATx` and compare runs of different lengths.
* When `main` never returns, `cpic` 0.3.0 can leave the symbol `__halt` on the routine that follows the program body, and
  `basil-sim` run by hand then stops at a jump into that routine. The tool recognises this and ignores the symbol.
* A simulation is not a test on silicon.

## D.7 Programming a board with a PICkit 4

> **Warning:** programming erases and rewrites the part that is connected.

`program_device` has two steps. Called without `confirm`, it runs nothing and returns the command it would run:

```json
{
  "ran": false,
  "command": [
    "/opt/microchip/mplabx/v6.35/mplab_platform/mplab_ipe/ipecmd.sh",
    "-TPPK4", "-P18F27Q10", "-F/home/you/board/build/uart_printf.hex", "-M", "-OL"
  ],
  "note": "Nothing was written. ..."
}
```

`-TPPK4` selects the PICkit 4, `-P` the part, `-F` the hex file, `-M` programs, and `-OL` releases the part from reset
afterwards. For a dsPIC33 the part is given to `-P` without its `dsPIC`. When the command is run, the hex file is first
copied to a temporary file, because `ipecmd.sh` splits a path that has spaces. The assistant shows you this command and asks. Only when you agree does it call again with `confirm: true`;
the result then has `ok`, `exit_code` and the programmer's own messages. Programming is stopped after 300 seconds, and the
state of the part is then unknown.

* The board supplies its own power unless you say otherwise. `power_volts` adds `-W` and the voltage, which makes the
  PICkit 4 power the board; a wrong voltage can damage it. The tool refuses values above 5.5 V, which does not make a lower
  value right for your board.
* For the connections between the PICkit 4 and the part, use the PICkit 4 user's guide and the part's programming
  specification.
* The on-board debugger of a Curiosity Nano is not a PICkit 4, and this tool does not drive it.

> **Note:** this tool has been tested only against a stand-in for `ipecmd`, not against a PICkit 4 and a board.

## D.8 The skills

| Skill | Used for | What it holds the assistant to |
|---|---|---|
| `pic-routing` | any PIC request, first | a table of which skill and server serve each phase; a hardware fact comes from a named document; say whether a change was simulated or run on hardware |
| `cpic-build` | building and size | read `E-` codes instead of guessing; measure before and after |
| `cpic-simulate` | running without hardware | read the notes; do not call a simulation a hardware test |
| `cpic-flash` | programming | show the command and ask first; power the board only when told to |
| `cpic-peripherals` | writing peripheral code | start from an example; check each register in the data sheet and the errata |
| `cpic-doctor` | setup problems | report what is missing and the variable that sets it |

The skills are text files in the project. Edit them to suit your board; the installer keeps your edits.

## D.9 The examples

| File | What it does | Connections |
|---|---|---|
| `uart_printf.c` | prints three numbered lines at 9600 baud | TX on RC6 |
| `timer2_blink.c` | toggles a pin every 500 ms, timed by Timer2 | LED on RC0 |
| `adc_uart.c` | reads an analog input every 100 ms and prints volts, taking VDD as 3.3 V | input on RA0, TX on RC6 |

All three are for the PIC18F27Q10 at 16 MHz from its internal oscillator, and all three build and run in the simulator.
They have not been run on a board. This is the first of them:

<!-- check: -->
```c
// Prints lines over EUSART1.
// Part: PIC18F27Q10. Register facts: DS40002043F 5.6.5, 18.2, 29.6.
#include <cpic.h>
#include <stdio.h>
#pragma config FEXTOSC = OFF
#pragma config RSTOSC = HFINTOSC_64MHZ
#pragma config WDTE = OFF
#pragma config LVP = ON

#include <stdint.h>

static void osc_16mhz(void)
{
    OSCFRQ = 0x05;                  // 16 MHz
    while (!OSCSTATbits.HFOR)
        ;
}

// EUSART1 transmitter on RC6, 9600 baud at 16 MHz: BRG16 = 0, BRGH = 1, so 16e6 / (16 * (103 + 1)).
static void uart_init(void)
{
    LATCbits.LATC6 = 1;
    TRISCbits.TRISC6 = 0;
    RC6PPS = 0x09;                  // TX1
    SP1BRGL = 103;
    SP1BRGH = 0;
    BAUD1CON = 0;
    TX1STA = 0x24;                  // TXEN, BRGH
    RC1STA = 0x80;                  // SPEN
}

void putch(char c)
{
    while (!PIR3bits.TX1IF)         // TX1REG empty
        ;
    TX1REG = c;
}

int main(void)
{
    uint8_t line;

    osc_16mhz();
    uart_init();
    for (line = 1; line <= 3; line++)
        printf("line %u\r\n", line);
    while (!TX1STAbits.TRMT)         // the last character has left
        ;
    return 0;
}
```

*Register facts: PIC18F27/47Q10 data sheet DS40002043F: `OSCFRQ` section 5.6.5; PPS output codes section 18.2, Table 18-2;
`TXxSTA` and `RCxSTA` sections 29.6.4 and 29.6.5.*

## D.10 When something does not work

| Symptom | Cause and remedy |
|---|---|
| The assistant does not offer the `cpic` tools | restart it in the project; check that `.mcp.json` names the right path to `run-mcp.sh` |
| `cpic was not found` | put it on the `PATH` or set `CPIC_BIN` in the environment the assistant starts in |
| `doctor` warns that a newer build exists | run the `cargo install` command it names |
| `the simulator refused the request ... unknown symbol` | the variable was optimised away, or is a local: use `function__name` |
| A simulation shows no output and ran to the limit | the program may be waiting on something not modelled: read `notes`, and try a larger `max_cycles` |
| Programming fails | read the programmer's `output`; check the part name, the connections and the board's power |

The tests of the project run with `python3 -m unittest discover -s tests` in its folder. They use the real compiler and
simulator, and a stand-in for the programmer.
