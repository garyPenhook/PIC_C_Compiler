# Appendix C. Glossary

Part of the [cpic C Compiler User's Guide](../MANUAL.md).

The terms of this guide, in alphabetical order. A term that is particular to `cpic` gives the section that describes it;
where XC8's guide uses another name for the same thing, that name is given too.

| Term | Definition |
|---|---|
| **Access Bank** | On the PIC18, the 256 bytes of data memory that an instruction can reach without the bank select register: the low part of bank 0 (on the PIC18-Q41, of bank 5) and the SFRs at the top of the data space. The compiler puts the objects used most there (sections 2.1.3, 5.4.2.3). |
| **ADR** | Architecture decision record: a short document in `docs/adr` that says why the compiler does something one way (Appendix B). |
| **assembly module** | An assembly source file (`.s`, `.S`, `.asm`, `.as`) named on the command line and linked with the program (section 5.12.4). |
| **back end** | The part of the compiler that optimises the checked program, places it in memory and writes the assembly (section 4.2). |
| **bank** | A block of data memory that a direct-addressing instruction reaches once the bank select register (`BSR`) names it: 256 bytes on the PIC18, 128 on the enhanced mid-range PIC16, of which up to 80 are general-purpose RAM (DS40001795K 4.2). |
| **common RAM** | On the enhanced mid-range PIC16, the 16 bytes at 70h–7Fh of every bank, which are the same bytes whichever bank is selected. The compiler keeps its scratch bytes there (section 5.6.2). |
| **compiled stack** | XC8's name for what this guide calls *frames*. |
| **configuration word** | A word of non-volatile memory, outside the program, that sets how the device starts: oscillator, watchdog, code protection. Set with `#pragma config` (section 5.2.4). |
| **context saving** | Saving, on entry to an interrupt routine, the registers that the routine and the code it calls change, and restoring them before the return (section 5.9.5). |
| **device**, **part** | The microcontroller the program is compiled for, named with `--device` (section 4.6.1). |
| **device description** | The compiler's own file for a part (memory, registers, configuration settings), made from Microchip's device pack and built into the compiler ([`DEVICE-FORMAT.md`](../DEVICE-FORMAT.md)). |
| **device pack**, **DFP** | A Microchip device family pack (`PIC18F-Q_DFP`, `PIC16F1xxxx_DFP`, `dsPIC33CK-MC_DFP`, ...): the assembler's data for each part, its linker script and Microchip's own C headers (section 4.7.2). |
| **diagnostic** | A message about the source: an error (`E-...`) or a warning (`W-...`) (chapter 10). |
| **data EEPROM** | Non-volatile data memory of some parts, outside the program and RAM, read and written a byte at a time (section 5.4.6). |
| **enhanced mid-range** | The PIC16F1xxxx core: 14-bit instructions, banks of 128 bytes, linear data memory, a 16-level hardware stack and automatic context saving (section 2.1.7). |
| **frame** | The RAM at fixed addresses that holds a function's parameters, locals, temporaries and result (sections 5.4.2.2, 5.7.2). |
| **freestanding** | A C implementation for a program that runs with no operating system, which starts at `main` and has a reduced standard library (C99 4p6; section 2.2). |
| **front end** | The part of the compiler that reads the source, checks it against the C standard and gives every error about the source (section 4.2). |
| **generic pointer** | A three-byte pointer to `const` data, which can point to data memory or to program memory (section 5.3.8.2). |
| **hardware stack**, **return stack** | The stack inside the processor that holds return addresses only (section 5.7.1). |
| **hex file** | The program image in Intel HEX format, which a programmer writes into the part (section 7.3). |
| **ID locations** | Words of non-volatile memory, outside the program, that hold a value of the user's choice, such as a serial number (section 5.2.4.3). |
| **inline assembly** | Assembly instructions written in C source with `asm("...")` (section 5.12.1). |
| **instruction cycle** | The time one single-cycle instruction takes: four oscillator cycles on the PIC18 and PIC16, two on the dsPIC33 (DS70005399D 9.2). |
| **interrupt routine**, **ISR** | A function declared with `__interrupt`, which the device calls when an enabled interrupt occurs (section 5.9). |
| **linear data memory** | On the enhanced mid-range PIC16, a view of the general-purpose RAM of every bank as one run of bytes, from 2000h, reached through an FSR (section 2.1.7). |
| **main line** | The code that runs from `main`, as opposed to interrupt routines. |
| **map file** | The file in which the linker lists where each section and symbol was placed (section 7.4). |
| **overlay** | Giving the frames of two functions the same RAM because they are never active at once (section 5.4.2.2). |
| **pic-as** | The assembler and linker of MPLAB XC8, which `cpic` runs, only when told to, to make the hex file of a PIC18 or PIC16 program (chapter 7). |
| **powerup routine** | An assembly routine that reset runs before the start-up code (section 5.10.3). |
| **program memory** | The non-volatile memory that holds the instructions and the constant data (section 2.1.2). |
| **psect** | A program section of `pic-as`: a block of code or data that the linker places as a unit (section 7.2). |
| **scratch bytes** | The bytes `__A` to `__D` that the compiler's code uses for the operands and results of wide operations: in the Access Bank on the PIC18, in common RAM on the PIC16 (section 5.6). |
| **SFR** | Special function register: a register in data memory that controls the core or a peripheral (section 5.2.6). |
| **shadow registers** | Registers into which the core copies part of the context when it takes an interrupt, and from which `retfie` restores it (section 5.9.5). |
| **software stack** | The stack in RAM that recursive functions use for their variables and, where needed, their return addresses (section 5.7.3). |
| **start-up code** | The code that runs from reset before `main`: it clears RAM and gives objects their initial values (section 5.10.2). |
| **table read** | Reading program memory on the PIC18 or dsPIC33 through the table pointer, with `TBLRD` (PIC18) or `TBLRDL` (dsPIC33) (section 5.4.3). |
| **translation unit** | A source file together with everything it includes: what the preprocessor and parser handle at a time (section 4.2). |
| **variable length array**, **VLA** | An array whose length is computed when the program runs (section 5.3.9). |
| **whole-program compilation** | Compiling every source file of the program together, each time, so that the compiler sees every call and every use of every object (ADR 0002). |
| **word** | On the PIC18, 16 bits: one instruction is one or two words. On the PIC16, a 14-bit program memory location: one instruction. On the dsPIC33, a 24-bit instruction word. The build summary counts the program in words (section 8.1). |
| **XC8** | MPLAB XC8 C Compiler v4.00 for PIC, Microchip's compiler for the PIC18 and PIC16 parts (section 1.1.2). |
| **XC-DSC** | MPLAB XC-DSC, Microchip's compiler for the dsPIC33, whose assembler and linker `cpic` runs for a dsPIC33 program (section 7.8). |
