# cpic C Compiler User's Guide

`cpic` compiles C99 and C11 programs, and part of C23, for PIC18, enhanced mid-range PIC16 and dsPIC33 microcontrollers. This guide describes it completely: how to install and run it,
every option, every language feature and extension, the code and files it produces, its library, every message, and every
choice the C standard leaves to it.

The guide is organised after the *MPLAB XC8 C Compiler User's Guide for PIC MCU* (DS-50002737L), chapter for chapter, so that
someone who knows that compiler finds each topic where they expect it. Where `cpic` behaves differently from XC8 the text says
so, and chapter 12 collects the differences. Chapter 1 explains the conventions, and chapter 3 answers the common questions
with an example each. Appendix C defines the terms, Appendix F lists what it supports of C11 and C23, and chapter 13 lists the revisions of the guide.

*Document CPIC-UG, revision AM, December 2026; for `cpic` after 0.21.0. See the [Notice to Readers](manual/notice.md)
for the licence, warranty and trademarks.*

Every C example in the guide is compiled, and most are run in a simulator, by the test suite, so the guide describes the
compiler as it is (section 1.1.3).

## Contents

* **[Notice to Readers](manual/notice.md)**
  [Document identification](manual/notice.md#document-identification) · [Licence](manual/notice.md#licence) · [Disclaimer of warranty](manual/notice.md#disclaimer-of-warranty) · [Trademarks](manual/notice.md#trademarks)
* **[1. Preface](manual/preface.md)**
  [1.1 Conventions used in this guide](manual/preface.md#11-conventions-used-in-this-guide) · [1.2 Recommended reading](manual/preface.md#12-recommended-reading) · [1.3 How this guide relates to the XC8 user's guide](manual/preface.md#13-how-this-guide-relates-to-the-xc8-users-guide) · [1.4 Keeping this guide true](manual/preface.md#14-keeping-this-guide-true) · [1.5 Reporting problems](manual/preface.md#15-reporting-problems)
* **[2. Compiler Overview](manual/overview.md)**
  [2.1 Device description](manual/overview.md#21-device-description) · [2.2 C standards](manual/overview.md#22-c-standards) · [2.3 Host machines](manual/overview.md#23-host-machines) · [2.4 Terms](manual/overview.md#24-terms) · [2.5 Compatible development tools](manual/overview.md#25-compatible-development-tools)
* **[3. How Tos](manual/howto.md)**
  [3.1 Installing and Running the Compiler](manual/howto.md#31-installing-and-running-the-compiler) · [3.2 Invoking the Compiler](manual/howto.md#32-invoking-the-compiler) · [3.3 Writing Source Code](manual/howto.md#33-writing-source-code) · [3.4 Getting My Application to Do What I Want](manual/howto.md#34-getting-my-application-to-do-what-i-want) · [3.5 Understanding the Compilation Process](manual/howto.md#35-understanding-the-compilation-process) · [3.6 Fixing Code That Does Not Work](manual/howto.md#36-fixing-code-that-does-not-work)
* **[4. Command-line Driver](manual/driver.md)**
  [4.1 Invoking the compiler](manual/driver.md#41-invoking-the-compiler) · [4.2 The compilation sequence](manual/driver.md#42-the-compilation-sequence) · [4.3 Runtime files](manual/driver.md#43-runtime-files) · [4.4 Compiler output](manual/driver.md#44-compiler-output) · [4.5 Compiler messages](manual/driver.md#45-compiler-messages) · [4.6 Option descriptions](manual/driver.md#46-option-descriptions) · [4.7 Settings, the environment, and the search for tools](manual/driver.md#47-settings-the-environment-and-the-search-for-tools) · [4.8 Using `cpic` from an IDE or a build tool](manual/driver.md#48-using-cpic-from-an-ide-or-a-build-tool)
* **[5. C Language Features](manual/language.md)**
  [5.1 C Standard Compliance](manual/language.md#51-c-standard-compliance) · [5.2 Device-Related Features](manual/language.md#52-device-related-features) · [5.3 Supported Data Types and Variables](manual/language.md#53-supported-data-types-and-variables) · [5.4 Memory Allocation and Access](manual/language.md#54-memory-allocation-and-access) · [5.5 Operators and Statements](manual/language.md#55-operators-and-statements) · [5.6 Register Usage](manual/language.md#56-register-usage) · [5.7 Stacks](manual/language.md#57-stacks) · [5.8 Functions](manual/language.md#58-functions) · [5.9 Interrupts](manual/language.md#59-interrupts) · [5.10 Main, Runtime Startup and Reset](manual/language.md#510-main-runtime-startup-and-reset) · [5.11 Libraries](manual/language.md#511-libraries) · [5.12 Mixing C and Assembly Code](manual/language.md#512-mixing-c-and-assembly-code) · [5.13 Optimizations](manual/language.md#513-optimizations) · [5.14 Preprocessing](manual/language.md#514-preprocessing) · [5.15 Linking Programs](manual/language.md#515-linking-programs)
* **[6. The Generated Assembly](manual/assembly.md)**
  [6.1 Where it is](manual/assembly.md#61-where-it-is) · [6.2 The layout of the file](manual/assembly.md#62-the-layout-of-the-file) · [6.3 Names](manual/assembly.md#63-names) · [6.4 Reading the code](manual/assembly.md#64-reading-the-code) · [6.5 Assembly-level optimisations](manual/assembly.md#65-assembly-level-optimisations) · [6.6 Listing files and comments](manual/assembly.md#66-listing-files-and-comments) · [6.7 The PIC16 file](manual/assembly.md#67-the-pic16-file) · [6.8 The dsPIC33 file](manual/assembly.md#68-the-dspic33-file)
* **[7. Assembling and Linking](manual/linking.md)**
  [7.1 How `pic-as` is run](manual/linking.md#71-how-pic-as-is-run) · [7.2 Sections and placement](manual/linking.md#72-sections-and-placement) · [7.3 The hex file](manual/linking.md#73-the-hex-file) · [7.4 The map file](manual/linking.md#74-the-map-file) · [7.5 Debugging files](manual/linking.md#75-debugging-files) · [7.6 Libraries and object files](manual/linking.md#76-libraries-and-object-files) · [7.7 The PIC16](manual/linking.md#77-the-pic16) · [7.8 The dsPIC33](manual/linking.md#78-the-dspic33)
* **[8. Reading the Build Output](manual/report.md)**
  [8.1 The summary](manual/report.md#81-the-summary) · [8.2 The report (`--report`)](manual/report.md#82-the-report---report) · [8.3 The files](manual/report.md#83-the-files)
* **[9. Library Functions](manual/library.md)**
  [9.1 Using the Library](manual/library.md#91-using-the-library) · [9.2 Headers](manual/library.md#92-headers) · [9.3 `<ctype.h>`](manual/library.md#93-ctypeh) · [9.4 `<string.h>`](manual/library.md#94-stringh) · [9.5 `<stdlib.h>`](manual/library.md#95-stdlibh) · [9.6 `<stdio.h>`](manual/library.md#96-stdioh) · [9.7 `<cpic.h>` and `<xc.h>`](manual/library.md#97-cpich-and-xch) · [9.8 Types and Limits](manual/library.md#98-types-and-limits) · [9.9 `<math.h>` and `<errno.h>`](manual/library.md#99-mathh-and-errnoh) · [9.10 Time, Signals, the Environment, Wide Characters, Jumps and Complex Numbers](manual/library.md#910-time-signals-the-environment-wide-characters-jumps-and-complex-numbers) · [9.11 Index](manual/library.md#911-index)
* **[10. Error and Warning Messages](manual/diagnostics.md)**
  [10.1 How a diagnostic reads](manual/diagnostics.md#101-how-a-diagnostic-reads) · [10.2 Messages that do not have a code](manual/diagnostics.md#102-messages-that-do-not-have-a-code) · [10.3 Index](manual/diagnostics.md#103-index) · [10.4 Errors](manual/diagnostics.md#104-errors) · [10.5 Warnings](manual/diagnostics.md#105-warnings)
* **[11. Implementation-Defined Behavior](manual/implementation.md)**
  [11.1 Translation (J.3.1)](manual/implementation.md#111-translation-j31) · [11.2 Environment (J.3.2)](manual/implementation.md#112-environment-j32) · [11.3 Identifiers (J.3.3)](manual/implementation.md#113-identifiers-j33) · [11.4 Characters (J.3.4)](manual/implementation.md#114-characters-j34) · [11.5 Integers (J.3.5)](manual/implementation.md#115-integers-j35) · [11.6 Floating Point (J.3.6)](manual/implementation.md#116-floating-point-j36) · [11.7 Arrays and Pointers (J.3.7)](manual/implementation.md#117-arrays-and-pointers-j37) · [11.8 Hints (J.3.8)](manual/implementation.md#118-hints-j38) · [11.9 Structures, Unions, Enumerations, and Bit-Fields (J.3.9)](manual/implementation.md#119-structures-unions-enumerations-and-bit-fields-j39) · [11.10 Qualifiers (J.3.10)](manual/implementation.md#1110-qualifiers-j310) · [11.11 Preprocessing Directives (J.3.11)](manual/implementation.md#1111-preprocessing-directives-j311) · [11.12 Library Functions (J.3.12)](manual/implementation.md#1112-library-functions-j312) · [11.13 Architecture (J.3.13)](manual/implementation.md#1113-architecture-j313)
* **[12. Differences from MPLAB XC8](manual/differences.md)**
  [12.1 The Same in Both](manual/differences.md#121-the-same-in-both) · [12.2 Language](manual/differences.md#122-language) · [12.3 Functions, Stacks and Interrupts](manual/differences.md#123-functions-stacks-and-interrupts) · [12.4 The Library](manual/differences.md#124-the-library) · [12.5 The Tools](manual/differences.md#125-the-tools) · [12.6 Limits](manual/differences.md#126-limits) · [12.7 Moving Code from XC8](manual/differences.md#127-moving-code-from-xc8)
* **[13. Document Revision History](manual/history.md)**
* **[Appendix A. Tutorial](manual/tutorial.md)**
  [A.1 Lesson 1: blink an LED](manual/tutorial.md#a1-lesson-1-blink-an-led) · [A.2 Lesson 2: a button controls the LED](manual/tutorial.md#a2-lesson-2-a-button-controls-the-led) · [A.3 Lesson 3: a timer interrupt](manual/tutorial.md#a3-lesson-3-a-timer-interrupt) · [A.4 Lesson 4: `printf`](manual/tutorial.md#a4-lesson-4-printf) · [A.5 Lesson 5: structures, tables, function pointers and recursion](manual/tutorial.md#a5-lesson-5-structures-tables-function-pointers-and-recursion) · [A.6 Where to go from here](manual/tutorial.md#a6-where-to-go-from-here)
* **[Appendix B. Architecture Decision Records](manual/adr-index.md)**
* **[Appendix C. Glossary](manual/glossary.md)**
* **[Appendix D. Tools for AI Coding Assistants](manual/agent-tools.md)**
  [D.1 What it contains](manual/agent-tools.md#d1-what-it-contains) · [D.2 What you need](manual/agent-tools.md#d2-what-you-need) · [D.3 Installing it into a project](manual/agent-tools.md#d3-installing-it-into-a-project) · [D.4 Using it](manual/agent-tools.md#d4-using-it) · [D.5 The tools](manual/agent-tools.md#d5-the-tools) · [D.6 Simulating](manual/agent-tools.md#d6-simulating) · [D.7 Programming a board with a PICkit 4](manual/agent-tools.md#d7-programming-a-board-with-a-pickit-4) · [D.8 The skills](manual/agent-tools.md#d8-the-skills) · [D.9 The examples](manual/agent-tools.md#d9-the-examples) · [D.10 When something does not work](manual/agent-tools.md#d10-when-something-does-not-work)
* **[Appendix E. The Built-in Assembler](manual/assembler.md)**
  [E.1 When it is used](manual/assembler.md#e1-when-it-is-used) · [E.2 What it writes](manual/assembler.md#e2-what-it-writes) · [E.3 A worked example](manual/assembler.md#e3-a-worked-example) · [E.4 A program all in assembly](manual/assembler.md#e4-a-program-all-in-assembly) · [E.5 Source lines](manual/assembler.md#e5-source-lines) · [E.6 Numbers and expressions](manual/assembler.md#e6-numbers-and-expressions) · [E.7 Symbols](manual/assembler.md#e7-symbols) · [E.8 PIC18 instructions](manual/assembler.md#e8-pic18-instructions) · [E.9 PIC16 (enhanced mid-range) instructions](manual/assembler.md#e9-pic16-enhanced-mid-range-instructions) · [E.10 Banks, pages and far calls](manual/assembler.md#e10-banks-pages-and-far-calls) · [E.11 Sections](manual/assembler.md#e11-sections) · [E.12 Data and position](manual/assembler.md#e12-data-and-position) · [E.13 Conditions, macros and repeats](manual/assembler.md#e13-conditions-macros-and-repeats) · [E.14 The preprocessor and the other directives](manual/assembler.md#e14-the-preprocessor-and-the-other-directives) · [E.15 Linking](manual/assembler.md#e15-linking) · [E.16 Differences from `pic-as`](manual/assembler.md#e16-differences-from-pic-as) · [E.17 Messages](manual/assembler.md#e17-messages) · [E.18 How it is checked](manual/assembler.md#e18-how-it-is-checked)
* **[Appendix F. C11 and C23 Support](manual/standards.md)**
  [F.1 Choosing a standard](manual/standards.md#f1-choosing-a-standard) · [F.2 C11](manual/standards.md#f2-c11) · [F.3 C23: the language](manual/standards.md#f3-c23-the-language) · [F.4 C23: the preprocessor and the library](manual/standards.md#f4-c23-the-preprocessor-and-the-library) · [F.5 What is not claimed](manual/standards.md#f5-what-is-not-claimed) · [F.6 Examples](manual/standards.md#f6-examples)

## Other documents

* [`DIALECT.md`](DIALECT.md): every choice the C standard leaves open, with its source and its test, in one table.
* [`CONFORMANCE.md`](CONFORMANCE.md): the C99 and C11 standard clause by clause, with the tests of each.
* [`docs/adr`](adr/): the architecture decision records (Appendix B).
* [`CHANGELOG.md`](../CHANGELOG.md): what changed, and when.

The guide is also built as one PDF, `docs/cpic-users-guide.pdf`, by `python3 tools/manual/build.py` (pandoc and WeasyPrint).
When the compiler changes, the guide, `CHANGELOG.md` and `DIALECT.md` change in the same commit.
