//! The built-in assembler (`--builtin-assembler`) against `pic-as`: the same assembly must give the same hex file, byte
//! for byte. Every part builds a program of its own family's inline `asm` forms and a program of general C; a few parts
//! also build every program of tests/c that they can. The `.sym` and `.elf` files must agree on what a debugger reads:
//! the line of each instruction, the address of each symbol, the loaded bytes and the part the file is marked for.

mod common;

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

/// General code: constant tables, division, long shifts, a switch, an interrupt routine, and enough of each.
const GENERAL: &str = r#"
#include <xc.h>
#include <stdint.h>
const uint8_t tab[] = {1,2,3,4,5,6,7};
const char *const names[] = {"one", "two", "three"};
volatile uint16_t a, b; volatile uint32_t w; volatile uint8_t i, c; volatile int16_t s;
void __interrupt() isr(void) { a++; w += b; }
static uint32_t f(uint32_t x, uint16_t y) { return x / y + x % 7u; }
int main(void)
{
    for (;;) {
        switch (i) {
        case 0: a = b * 3; break;
        case 1: a = b / 5; break;
        case 2: s = -s; break;
        case 3: w <<= 3; break;
        case 4: c = tab[i]; break;
        case 5: c = names[i % 3][0]; break;
        default: w = f(w, a);
        }
        i++;
    }
}
"#;

const INLINE18: &[&str] = &[
    "movlw 0x5A",
    "movwf BANKMASK(LATC), a",
    "movlw low(0x1234)",
    "movlw high 0x1234",
    "bsf TRISC, TRISC_TRISC3_POSN, a",
    "movlw TRISC_TRISC3_MASK | STATUS_C_POSN",
    "movf LATC, w, c",
    "addwf LATC, f",
    "incf STATUS, 0, 0",
    "clrf LATC, 1",
    "movlw (1 shl 4) and 0xF0",
    "bz $+4",
    "nop",
    "goto $+4",
    "tblrd *+",
    "tblwt+*",
    "movlw 0FFh",
    "movlw 'A'",
    "lfsr 2, 0x123",
    "movlw LATC",
    "movlw 300",
    "movf LATC, W, A",
    "movf 0x20, F, b",
    "return f",
    "nop // c",
    "nop /* c */",
    "movlw 6 ^ 3 & 1",
    "movlw 1 shl 2 + 1",
    "movlw 2+3*4",
    "movlw 17q",
    "movlb 5",
    "retlw 5",
    "tstfsz LATC",
    "btg LATC, 7",
    "daw",
    "sleep",
    "here_: bra here_",
    "banksel LATC",
    "banksel(TRISC)",
    "banksel 0x320",
    "pagesel $",
    "pagesel(there_)",
    "fcall there_",
    "ljmp there_",
    "there_: nop",
    "dw 0x1234, there_",
    "db 'a', 2",
    "bsf LATC3",
    "bcf RC3",
    "btfss GIE",
    "btg LATC0",
    "K_ equ 0x30",
    "movwf K_",
    "movwf there_",
    "movwf later_",
    "later_ equ 0x20",
    "movwf 0x20",
    "movwf PORTA+1",
    "movwf low $",
];

const INLINE16: &[&str] = &[
    "movlw 0x5A",
    "movwf BANKMASK(LATC)",
    "movf BANKMASK(LATC), w",
    "movf BANKMASK(LATC)",
    "addwf LATC, f",
    "clrf LATC",
    "bsf TRISC, TRISC_TRISC3_POSN",
    "moviw ++FSR0",
    "moviw --FSR1",
    "movwi FSR0++",
    "movwi FSR1--",
    "moviw -32[FSR0]",
    "movwi 31[FSR1]",
    "addfsr FSR0, -32",
    "addfsr FSR1, 31",
    "movlb 1",
    "movlp 0x7F",
    "movlw low 0x1234",
    "movlw -1",
    "movlw 300",
    "movf LATC, W",
    "addwf 0x20, F",
    "db -1",
    "db 0x123",
    "nop // c",
    "nop /* c */",
    "movlw 6 ^ 3 & 1",
    "movlw 1 shl 2 + 1",
    "movlw 2+3*4",
    "movlw 17q",
    "lslf LATC, f",
    "asrf LATC, w",
    "brw",
    "callw",
    "sleep",
    "clrwdt",
    "clrw",
    "bra $+1",
    "goto $+1",
    "here_: bra here_",
    "banksel LATC",
    "banksel(TRISC)",
    "banksel 0x320",
    "pagesel $",
    "pagesel(there_)",
    "fcall there_",
    "ljmp there_",
    "there_: nop",
    "dw 0x1234, there_",
    "db 'a', 2",
    "bsf LATC3",
    "bcf RC3",
    "btfsc GIE",
];

/// Macros, repeats and conditionals in `asm()`. Compared by their hex: the line `pic-as` gives an instruction of an
/// expansion is that of the call or of an `ENDM` (the built-in assembler's is that of the body's line), and on the PIC16
/// it gives directives that make no code lines of their own.
const INLINE_MACROS: &[&str] = &[
    "n_ SET 3",
    "REPT n_",
    "incf WREG, f",
    "ENDM",
    "twice_ MACRO val",
    "LOCAL over_",
    "movlw val",
    "over_: nop",
    "goto over_",
    "ENDM",
    "twice_ 1",
    "twice_ <2+3>",
    "IRP v_, 4, 5",
    "movlw v_",
    "ENDM",
    "IRPC ch_, 67",
    "movlw ch_",
    "ENDM",
    "REPT 2",
    "REPT 2",
    "nop",
    "ENDM",
    "ENDM",
    "v_ SET 2",
    "movlw v_",
    "v_ SET v_ + 3",
    "movlw v_",
    "IF v_ eq 5",
    "movlw 1",
    "ELSIF v_ > 9",
    "movlw 2",
    "ELSE",
    "movlw 3",
    "ENDIF",
    "ENDIF",
    "IF 0",
    "movlw 4",
    "IF 1",
    "movlw 5",
    "ENDIF",
    "ENDIF",
    "IF v_ <> 5",
    "movlw 6",
    "ENDIF",
    "movlw 1+1 >= 2+1",
    "movlw v_ lt 6 and 3",
    "IF 1",
    "l1_: ENDIF",
    "goto l1_",
    "IF 0",
    " IF 1",
    "l2_: ENDIF",
    "ENDIF",
    "goto l2_",
    "l3_: IF 0",
    "l4_: ELSE",
    "ENDIF",
    "goto l3_",
    "goto l4_",
    "h_ set $",
    "nop",
    "goto h_",
    "x_ set l1_",
    "goto x_",
];

fn inline_program(lines: &[&str]) -> String {
    let body: String = lines.iter().map(|l| format!("    asm(\"{l}\");\n")).collect();
    format!("#include <xc.h>\nvolatile unsigned char x;\nvoid main(void)\n{{\n{body}    for (;;) x++;\n}}\n")
}

fn devices() -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir(common::root().join("devices"))
        .unwrap()
        .filter_map(|e| e.ok()?.file_name().into_string().ok())
        .filter(|n| n.ends_with(".toml") && !n.ends_with(".expect.toml") && (n.starts_with("16") || n.starts_with("18")))
        .map(|n| n.trim_end_matches(".toml").to_string())
        .collect();
    v.sort();
    v
}

/// The hex of `source` for `device`, or `None` when cpic does not build it for that part with `pic-as` either.
/// `Err` when the two assemblers disagree.
fn compare(source: &Path, device: &str, dir: &Path) -> Result<bool, String> {
    let build = |name: &str, extra: &[&str]| {
        let hex = dir.join(name).join("p.hex");
        let out = Command::new(env!("CARGO_BIN_EXE_cpic"))
            .arg(source)
            .args(["--device", device, "--save-temps", "-o"])
            .arg(&hex)
            .args(extra)
            .output()
            .unwrap();
        (out.status.success(), hex, String::from_utf8_lossy(&out.stderr).into_owned())
    };
    let (ok, reference, _) = build("pic-as", &["--pic-as", &pic_as()]);
    if !ok {
        return Ok(false);
    }
    let (ok, own, said) = build("builtin", &["--builtin-assembler"]);
    if !ok {
        return Err(said);
    }
    // the compiler chooses every access bit: none may be out of reach
    if said.contains("not in the access bank") {
        return Err(said);
    }
    // `__TIME__` differs between two builds: compare only builds of the same assembly
    let text = |hex: &Path| std::fs::read_to_string(hex.with_extension("S")).unwrap();
    if text(&reference) != text(&own) {
        return Ok(false);
    }
    let read = |hex: &Path| std::fs::read_to_string(hex).unwrap();
    if read(&reference) != read(&own) {
        return Err(format!("{} and {} differ", reference.display(), own.display()));
    }
    let (theirs, ours) = (symbol_file(&reference), symbol_file(&own));
    // a table placed with `__at` has the assembly file named ahead of it: each build's own, and `pic-as` repeats it
    let normal = |lines: &[String]| {
        let mut file = String::new();
        let names =
            |l: &String| if l.starts_with(|c: char| c.is_ascii_digit()) { l.clone() } else { l.rsplit('/').next().unwrap().to_string() };
        lines
            .iter()
            .map(names)
            .filter(|l| l.starts_with(|c: char| c.is_ascii_digit()) || std::mem::replace(&mut file, l.clone()) != *l)
            .collect::<Vec<_>>()
    };
    if normal(&theirs.1) != normal(&ours.1) {
        return Err(format!("the line addresses of {} and {} differ", reference.display(), own.display()));
    }
    if let Some(s) = theirs.0.iter().find(|s| !ours.0.contains(s)) {
        return Err(format!("{}: the symbol {} at {} is missing or elsewhere", own.display(), s.0, s.1));
    }
    // what a debugger reads in our ELF file: the same symbols and lines as in the `.sym` file just checked
    let (named, placed) = elf_tables(&own);
    if named != ours.0.iter().cloned().collect() {
        return Err(format!("the symbol table of the ELF file beside {} differs from its .sym file", own.display()));
    }
    if placed != ours.1 {
        return Err(format!("the line table of the ELF file beside {} differs from its .sym file", own.display()));
    }
    if elf_image(&reference) != elf_image(&own) {
        return Err(format!("the ELF files beside {} and {} differ in what they load", reference.display(), own.display()));
    }
    Ok(true)
}

/// Whether a symbol is compared: not the linker's own, nor a temporary label.
fn compared(name: &str) -> bool {
    !["__H", "__L", "__S", "isa$", "_L"].iter().any(|p| name.starts_with(p))
}

/// The program's symbols and the `line address` list of a build's `.sym` file. The linker's own symbols (the ends of
/// its sections, `isa$std`) are left out.
fn symbol_file(hex: &Path) -> (Vec<(String, String)>, Vec<String>) {
    let text = std::fs::read_to_string(hex.with_extension("sym")).unwrap();
    let (symbols, rest) = text.split_once("%segments").unwrap();
    let symbols = symbols
        .lines()
        .filter_map(|l| l.split_once(' '))
        .filter(|(n, _)| compared(n))
        .map(|(n, r)| (n.to_string(), r.split(' ').next().unwrap().to_string()))
        .collect();
    // after the heading come the object file's name and the source's
    let lines = rest.split_once("%locals\n").map_or("", |(_, l)| l).lines().skip(2).map(String::from).collect();
    (symbols, lines)
}

/// The symbol table of an ELF file the built-in assembler wrote, and its line program as `.sym` spells lines. The
/// program uses only the opcodes `cpic` writes: set the address or the file, advance the line or the address, copy, end.
fn elf_tables(hex: &Path) -> (std::collections::BTreeSet<(String, String)>, Vec<String>) {
    let b = std::fs::read(hex.with_extension("elf")).unwrap();
    let word = |at: usize| u32::from_le_bytes(b[at..at + 4].try_into().unwrap()) as usize;
    let half = |at: usize| usize::from(u16::from_le_bytes([b[at], b[at + 1]]));
    let header = |i: usize| word(32) + 40 * i;
    let text = |at: usize| String::from_utf8(b[at..].iter().take_while(|&&c| c != 0).copied().collect()).unwrap();
    let names = word(header(half(50)) + 16);
    let section = |want: &str| {
        let i = (0..half(48)).find(|&i| text(names + word(header(i))) == want).unwrap();
        (word(header(i) + 16), word(header(i) + 20))
    };
    let (table, size) = section(".symtab");
    let (strings, _) = section(".strtab");
    let symbols = (table + 16..table + size)
        .step_by(16)
        .map(|s| (text(strings + word(s)), format!("{:X}", word(s + 4))))
        .filter(|(n, _)| compared(n))
        .collect();

    let (start, size) = section(".debug_line");
    let mut at = start + 10 + word(start + 6);
    // the header's file names: after the standard opcode lengths and the (empty) list of folders
    let mut files = Vec::new();
    let mut name = start + 10 + 15;
    while b[name] != 0 {
        files.push(text(name));
        name += files.last().unwrap().len() + 4;
    }
    let (mut file, mut shown) = (1, 0);
    let (mut address, mut line, mut lines) = (0, 1i64, Vec::new());
    let leb = |at: &mut usize, signed: bool| {
        let (mut v, mut shift) = (0i64, 0);
        loop {
            let byte = b[*at];
            *at += 1;
            v |= i64::from(byte & 0x7F) << shift;
            shift += 7;
            if byte & 0x80 == 0 {
                return if signed && byte & 0x40 != 0 { v - (1 << shift) } else { v };
            }
        }
    };
    while at < start + size {
        let opcode = b[at];
        at += 1;
        match opcode {
            0 => {
                let length = usize::from(b[at]);
                if b[at + 1] == 2 {
                    address = word(at + 2);
                } else {
                    (file, line) = (1, 1);
                }
                at += 1 + length;
            }
            1 => {
                if file != shown {
                    shown = file;
                    lines.push(files[file - 1].clone());
                }
                lines.push(format!("{line} {address:X} 0 CODE 0"));
            }
            2 => address += leb(&mut at, false) as usize,
            3 => line += leb(&mut at, true),
            4 => file = leb(&mut at, false) as usize,
            other => panic!("line program opcode {other}"),
        }
    }
    // `symbol_file` skips the name ahead of the first entry
    if !lines.is_empty() {
        lines.remove(0);
    }
    (symbols, lines)
}

/// The ELF identification, machine and flags, and every loaded byte with its address.
fn elf_image(hex: &Path) -> (Vec<u8>, std::collections::BTreeMap<(u32, usize), u8>) {
    let b = std::fs::read(hex.with_extension("elf")).unwrap();
    let word = |at: usize| u32::from_le_bytes(b[at..at + 4].try_into().unwrap());
    let header = [&b[..20], &b[36..40]].concat();
    let mut loaded = std::collections::BTreeMap::new();
    for i in 0..usize::from(b[44]) {
        let ph = word(28) as usize + 32 * i;
        // a loadable segment
        if word(ph) == 1 {
            let (offset, address, size) = (word(ph + 4) as usize, word(ph + 12), word(ph + 16) as usize);
            loaded.extend((0..size).map(|k| ((address, k), b[offset + k])));
        }
    }
    (header, loaded)
}

/// The hex of `program` linked with `modules` for `device`, from both assemblers: `Err` when they differ or either fails.
fn compare_modules(device: &str, program: Option<&Path>, modules: &[PathBuf], extra: &[String], dir: &Path) -> Result<(), String> {
    let build = |name: &str, own: &[&str]| {
        let hex = dir.join(name).join("p.hex");
        let out = Command::new(env!("CARGO_BIN_EXE_cpic"))
            .args(program)
            .args(modules)
            .args(["--device", device, "-o"])
            .arg(&hex)
            .args(extra)
            .args(own)
            .output()
            .unwrap();
        match out.status.success() {
            true => Ok(std::fs::read_to_string(&hex).unwrap()),
            false => Err(format!("{name}: {}", String::from_utf8_lossy(&out.stderr))),
        }
    };
    let (theirs, ours) = (build("pic-as", &["--pic-as", &pic_as()])?, build("builtin", &["--builtin-assembler"])?);
    if theirs == ours { Ok(()) } else { Err(format!("the hex files under {} differ", dir.display())) }
}

#[test]
fn assembly_modules_match_pic_as() {
    if !have_pic_as() {
        return;
    }
    let dir = common::scratch("hexasm-modules");
    let program = dir.join("main.c");
    std::fs::write(
        &program,
        "#include <xc.h>\n#define _XTAL_FREQ 32000000\nvolatile char n; volatile unsigned char shared[4];\nvoid go(void); void other(void);\n\
         void __interrupt() isr(void){ n++; }\nint main(void){ go(); other(); __delay_us(1); return n; }\n",
    )
    .unwrap();
    let macros = dir.join("macros.c");
    std::fs::write(&macros, inline_program(INLINE_MACROS)).unwrap();
    let entries = dir.join("entries.S");
    std::fs::write(
        &entries,
        "#include <xc.inc>\nGLOBAL _go, _other\nPSECT text,class=CODE,reloc=2,delta=DELTA\n_go:\n_other:\n return\n END\n",
    )
    .unwrap();
    let root = common::root();
    let tests = |p: &str| root.join("tests").join(p);
    let include = |p: &str| format!("-I{}", tests(p).display());
    let mut failures = Vec::new();
    for (k, device) in ["18F27Q10", "18F46K22", "18F16Q41", "16F18345", "16F18056", "16F13145"].into_iter().enumerate() {
        let pic16 = device.starts_with("16");
        let family = if pic16 { "c16" } else { "c" };
        let delta = vec![format!("-DDELTA={}", if pic16 { 2 } else { 1 })];
        let mut check = |what: &str, program: &Path, modules: &[PathBuf], extra: &[String]| {
            if let Err(e) = compare_modules(device, Some(program), modules, extra, &dir.join(format!("{what}{k}"))) {
                failures.push(format!("{what} on {device}: {e}"));
            }
        };
        check("macros", &macros, &[], &[]);
        check("directives", &program, &[tests("hexasm/directives.S")], &delta);
        check("powerup", &program, &[entries.clone(), tests(&format!("{family}/xc8_powerup_boot.S"))], &delta);
        // the PIC18 module of this test uses bank 0, which the Q41 does not have
        if device != "18F16Q41" {
            check("swap", &tests("c/asm_module.c"), &[tests(&format!("{family}/asm_module_swap.S"))], &[include(family)]);
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// Every one-bit name the device pack's include file gives a part is taken, and gives the same word.
#[test]
fn one_bit_names_match_pic_as() {
    if !have_pic_as() {
        return;
    }
    let dir = common::scratch("hexasm-bits");
    let mut failures = Vec::new();
    for device in ["18F27Q10", "18F46K22", "18F16Q41", "16F18345", "16F18056"] {
        let dev = devdesc::Device::load(&common::root().join(format!("devices/{device}.toml"))).unwrap();
        let mut names: Vec<&str> = dev
            .sfr
            .iter()
            .flat_map(|s| s.fields.iter().chain(s.legacy.iter()).chain(s.views.iter().flat_map(|v| v.fields.iter())))
            .filter(|f| f.width == 1)
            .map(|f| f.name.as_str())
            .collect();
        names.sort_unstable();
        names.dedup();
        // a module with a line for each name the built-in assembler takes: `pic-as` rejects one it does not give
        let taken: Vec<&str> = names
            .into_iter()
            .filter(|n| backend::hexasm::assemble(&format!("PSECT c,class=CODE,abs,delta=2\n bsf {n}\n"), &dev).is_ok())
            .collect();
        assert!(taken.len() > 500, "{device}: {} names", taken.len());
        let lines: String = taken.iter().map(|n| format!(" bsf {n}\n")).collect();
        let delta = if device.starts_with("16") { 2 } else { 1 };
        let module = dir.join(format!("m{device}.S"));
        std::fs::write(&module, format!("#include <xc.inc>\nPSECT bits,class=CODE,reloc=2,delta={delta}\n{lines} return\n END\n")).unwrap();
        let program = dir.join("main.c");
        std::fs::write(&program, "int main(void) { return 0; }\n").unwrap();
        if let Err(e) = compare_modules(device, Some(&program), &[module], &[], &dir.join(device)) {
            failures.push(format!("{device}: {e}"));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// `CONFIG setting = value` in a module, with a setting of every field, gives the words `pic-as` writes.
#[test]
fn config_settings_match_pic_as() {
    if !have_pic_as() {
        return;
    }
    let dir = common::scratch("hexasm-config");
    let mut failures = Vec::new();
    for (k, device) in ["18F27Q10", "18F46K22", "18F16Q41", "16F18345", "16F18056", "16F13145"].into_iter().enumerate() {
        let dev = devdesc::Device::load(&common::root().join(format!("devices/{device}.toml"))).unwrap();
        let bits = backend::hexasm::one_bit_names(&dev);
        for round in 0..3 {
            let lines: String = dev
                .config
                .iter()
                .flat_map(|c| &c.fields)
                // `pic-as` keeps this one for itself
                .filter(|f| f.name != "DEBUG")
                .enumerate()
                .filter_map(|(n, f)| {
                    // a different setting of each field in each round
                    // not the placeholders, nor a value that is also a bit's name (`SWDTEN`), which the preprocessor
                    // `pic-as` runs replaces
                    let named: Vec<&str> = f
                        .settings
                        .iter()
                        .map(|s| s.name.as_str())
                        .filter(|s| !s.to_ascii_uppercase().starts_with("RESERVED") && *s != "Unimplemented" && !bits.contains_key(*s))
                        .collect();
                    let value = named.get((n + round * 7 + k) % named.len().max(1))?;
                    Some(format!(" CONFIG {} = {value}\n", f.name))
                })
                .collect();
            let module = dir.join(format!("m{device}-{round}.S"));
            std::fs::write(&module, format!("#include <xc.inc>\n{lines} END\n")).unwrap();
            let program = dir.join("main.c");
            std::fs::write(&program, "int main(void) { return 0; }\n").unwrap();
            if let Err(e) = compare_modules(device, Some(&program), &[module], &[], &dir.join(format!("{device}-{round}"))) {
                failures.push(format!("{device} round {round}: {e}"));
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// The worked example of the manual's appendix on the assembler builds, and as `pic-as` builds it.
#[test]
fn the_manual_example_matches_pic_as() {
    let text = std::fs::read_to_string(common::root().join("docs/manual/assembler.md")).unwrap();
    let example = &text[text.find("## E.3").unwrap()..];
    let block = |mark: &str| {
        let from = example.find(mark).unwrap() + mark.len();
        example[from..from + example[from..].find("\n```").unwrap() + 1].to_string()
    };
    if !have_pic_as() {
        return;
    }
    let dir = common::scratch("hexasm-manual");
    let (program, module) = (dir.join("main.c"), dir.join("sum.S"));
    std::fs::write(&program, block("```c\n")).unwrap();
    std::fs::write(&module, block("```asm\n")).unwrap();
    compare_modules("18F27Q10", Some(&program), &[module], &[], &dir.join("out")).unwrap();
}

/// The program of the manual's section on assembly alone builds, and as `pic-as` builds it.
#[test]
fn the_manual_program_in_assembly_matches_pic_as() {
    let text = std::fs::read_to_string(common::root().join("docs/manual/assembler.md")).unwrap();
    let example = &text[text.find("## E.4").unwrap()..];
    let from = example.find("```asm\n").unwrap() + "```asm\n".len();
    let source = &example[from..from + example[from..].find("\n```").unwrap() + 1];
    if !have_pic_as() {
        return;
    }
    let dir = common::scratch("hexasm-manual-alone");
    let module = dir.join("blink.S");
    std::fs::write(&module, source).unwrap();
    let pins = ["-Wl,-presetVec=0h".to_string(), "-Wl,-pisrVec=8h".to_string()];
    compare_modules("18F27Q10", None, &[module], &pins, &dir.join("out")).unwrap();
}

/// Programs of assembly alone, with sections placed by `-Wl,-p`: vectors, a section two files share, a RAM section.
#[test]
fn programs_of_assembly_alone_match_pic_as() {
    if !have_pic_as() {
        return;
    }
    let dir = common::scratch("hexasm-alone");
    let mut failures = Vec::new();
    for (device, delta, vector) in
        [("18F27Q10", 1, "8h"), ("18F46K22", 1, "18h"), ("18F16Q41", 1, "8h"), ("16F18345", 2, "4h"), ("16F18056", 2, "4h")]
    {
        let section =
            |name: &str, reloc: u32, nops: u32| format!("PSECT {name},class=CODE,reloc={reloc},delta={delta}\n REPT {nops}\n nop\n ENDM\n");
        let first = dir.join(format!("a{device}.S"));
        let second = dir.join(format!("b{device}.S"));
        std::fs::write(
            &first,
            format!(
                "#include <xc.inc>\n config {watchdog} = OFF\nPSECT udata_shr_,class={ram},space=1\nv: DS 2\n\
                 PSECT resetVec,class=CODE,reloc=2,delta={delta}\nstart:\n goto main\n\
                 PSECT isrVec,class=CODE,reloc=2,delta={delta}\n retfie\n\
                 PSECT code\nmain:\n movlw low v\n goto main\n{}{} END start\n",
                section("shared", 2, 3),
                section("big", 2, 30),
                ram = if delta == 2 { "COMMON" } else { "COMRAM" },
                watchdog = if device == "18F46K22" { "WDTEN" } else { "WDTE" },
            ),
        )
        .unwrap();
        std::fs::write(&second, format!("#include <xc.inc>\n{}{} END\n", section("shared", 4, 2), section("other", 2, 7))).unwrap();
        for (k, pins) in [
            vec![],
            vec!["shared=100h"],
            vec!["shared=0x20", "big=200h"],
            vec![if device == "18F16Q41" { "udata_shr_=510h" } else { "udata_shr_=7Ah" }],
        ]
        .into_iter()
        .enumerate()
        {
            let options: Vec<String> = ["resetVec=0h".to_string(), format!("isrVec={vector}")]
                .into_iter()
                .chain(pins.iter().map(|p| p.to_string()))
                .map(|p| format!("-Wl,-p{p}"))
                .collect();
            if let Err(e) = compare_modules(device, None, &[first.clone(), second.clone()], &options, &dir.join(format!("{device}-{k}"))) {
                failures.push(format!("{device} {pins:?}: {e}"));
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// Where `pic-as` puts each file's part of a section named by `-p`, and EEPROM placed by it.
#[test]
fn placed_parts_and_eeprom_match_pic_as() {
    if !have_pic_as() {
        return;
    }
    let dir = common::scratch("hexasm-placed");
    let write = |name: &str, body: String| {
        let path = dir.join(name);
        std::fs::write(&path, format!("#include <xc.inc>\n{body} END\n")).unwrap();
        path
    };
    for (k, (first, one, second, two)) in [
        (2, "db 1", 1, "db 2"),
        (2, "nop", 4, "db 2"),
        (2, "db 1,2,3", 4, "nop"),
        (1, "db 1", 2, "db 2"),
        (2, "db 1", 2, "nop\n return"),
        (4, "db 1", 1, "db 2"),
    ]
    .into_iter()
    .enumerate()
    {
        let a = write(&format!("a{k}.S"), format!("PSECT shared,class=CODE,reloc={first}\n {one}\n"));
        let b = write(&format!("b{k}.S"), format!("PSECT shared,class=CODE,reloc={second}\n {two}\n"));
        compare_modules("18F27Q10", None, &[a, b], &["-Wl,-pshared=100h".into()], &dir.join(k.to_string())).unwrap();
    }
    for (device, delta, value, address) in [("18F27Q10", 1, "db", "310010h"), ("16F18345", 2, "dw", "0F010h")] {
        let module = write(&format!("e{device}.S"), format!("PSECT eeprom_data,class=EEDATA,space=3,delta={delta}\n {value} 11h,22h\n"));
        compare_modules(device, None, &[module], &[format!("-Wl,-peeprom_data={address}")], &dir.join(device)).unwrap();
    }
}

/// Directives of assembly: each as `pic-as` has it.
#[test]
fn directives_match_pic_as() {
    if !have_pic_as() {
        return;
    }
    let dir = common::scratch("hexasm-directives");
    std::fs::write(dir.join("inc.inc"), " nop\n").unwrap();
    let cases = [
        " ddw 12345678h, 1\n ddw \"AB\"",
        "DABS 1,100h,2,held\nPSECT code\n movlw low held\n movlw high held",
        "DABS 0,1FFF0h,4,kept\nPSECT code\n goto kept",
        // RAM above what is placed by name is filled first; program memory too
        "DABS 1,120h,16\nDABS 1,180h,16\nPSECT u0,class=BANK1,space=1\nv0: DS 100\nPSECT u1,class=BANK1,space=1\nv1: DS 4\nPSECT code\n movlw low v0\n movlw low v1",
        "DABS 1,10h,4\nPSECT udata_acs\nv0: DS 4\nPSECT code\n movlw low v0",
        " RADIX hex\n movlw 10\n movlw 1010B\n movlw 12D\n movlw 0x1F\n IF 10 eq 16\n nop\n ENDIF\n RADIX oct\n movlw 77\n movlw 12h\n db 17, \"10\"\n align 2\n RADIX dec\n movlw 10",
        " LINE 5\n FILE \"x.asm\"\n WARN \"said\"\n MESSG \"said\"\n nop",
        " INCLUDE \"inc.inc\"",
        // a number passed into a macro or a repeat under another radix is read once
        "m MACRO x\n movlw x\n ENDM\n RADIX hex\n movlw 10\n m 10\n IRP y,10,1F\n movlw y\n ENDM\n REPT 2\n movlw 10\n ENDM\n RADIX dec\n m 10",
        "PSECT ovu,class=BANK1,space=1,ovrld\nv0: DS 4\nPSECT other,class=BANK1,space=1\nv1: DS 1\nPSECT code\n movlw low v0\n movlw low v1",
    ];
    // a second file's part of the overlaid section
    let second = dir.join("second.S");
    std::fs::write(&second, "#include <xc.inc>\nPSECT ovu,class=BANK1,space=1,ovrld\nv2: DS 2\nPSECT code\n movlw low v2\n END\n").unwrap();
    for (k, body) in cases.iter().enumerate() {
        let module = dir.join(format!("m{k}.S"));
        std::fs::write(&module, format!("#include <xc.inc>\nPSECT code\nstart:\n{body}\n goto start\n END\n")).unwrap();
        // `pic-as` finds an included file only in the folder it runs in
        if body.contains("INCLUDE") {
            continue;
        }
        let modules = if body.contains("ovrld") { vec![module, second.clone()] } else { vec![module] };
        compare_modules("18F27Q10", None, &modules, &[], &dir.join(k.to_string())).unwrap_or_else(|e| panic!("{body}: {e}"));
    }
    let k = cases.iter().position(|c| c.contains("INCLUDE")).unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_cpic"))
        .arg(dir.join(format!("m{k}.S")))
        .args(["--device", "18F27Q10", "-o"])
        .arg(dir.join("inc.hex"))
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    // an include inside an included file, and one in a branch that is not taken
    std::fs::write(dir.join("outer.inc"), " INCLUDE \"inc.inc\"\n").unwrap();
    let module = dir.join("nest.S");
    std::fs::write(
        &module,
        "#include <xc.inc>\nPSECT code\nstart:\n INCLUDE \"outer.inc\"\n IF 0\n INCLUDE \"nothere.inc\"\n ENDIF\n goto start\n END\n",
    )
    .unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_cpic"))
        .arg(&module)
        .args(["--device", "18F27Q10", "-o"])
        .arg(dir.join("nest.hex"))
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
}

/// An access-bank operand that does not reach its address is told of, and the listing and the memory summary of a program
/// all in assembly.
#[test]
fn unreachable_operands_are_warned_of() {
    let dir = common::scratch("hexasm-warnings");
    let module = dir.join("a.S");
    std::fs::write(
        &module,
        "#include <xc.inc>\nPSECT udata_bank2,class=BANK2,space=1\nfar: DS 1\nPSECT udata_acs\nnear: DS 1\nPSECT code\nstart:\n\
         movwf far,c\n movwf far,b\n movwf far\n movwf near,c\n clrf 80h,c\n movwf LATB,c\n movwf PIR0,c\n setf 250h,a\n goto start\n END\n",
    )
    .unwrap();
    let out =
        Command::new(env!("CARGO_BIN_EXE_cpic")).arg(&module).args(["--device", "18F27Q10", "-o"]).arg(dir.join("a.hex")).output().unwrap();
    let said = String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success(), "{said}");
    let warned: Vec<&str> = said.lines().filter(|l| l.contains("not in the access bank")).collect();
    assert_eq!(warned.len(), 3, "{said}");
    for (w, line) in warned.iter().zip(["line 8: 'far'", "line 14: 'PIR0'", "line 15: '250h'"]) {
        assert!(w.contains(line), "{w}");
    }
    assert!(said.contains("Flash") && said.contains("RAM"), "{said}");
    let listing = std::fs::read_to_string(dir.join("a.lst")).unwrap();
    assert!(listing.contains("6E00") && listing.contains("movwf far,c") && listing.contains("far: DS 1"), "{listing}");
    // a variable or register below 100h that the access bank does not have, on a part whose access bank is at 500h
    std::fs::write(&module, "#include <xc.inc>\nPSECT code\nptr equ 0BAh\nstart:\n movwf ptr,c\n movwf CLKRCON,c\n movwf 250h,c\n movwf BANKMASK(CLKRCON),c\n goto start\n END\n").unwrap();
    let out =
        Command::new(env!("CARGO_BIN_EXE_cpic")).arg(&module).args(["--device", "18F14Q41", "-o"]).arg(dir.join("q.hex")).output().unwrap();
    let said = String::from_utf8_lossy(&out.stderr);
    let warned: Vec<&str> = said.lines().filter(|l| l.contains("not in the access bank")).collect();
    assert_eq!(warned.len(), 3, "{said}");
    assert!(warned[2].contains("'250h' is at 0x250") && warned[2].contains("uses 0x550"), "{said}");
}

#[test]
fn assembly_alone_refuses_what_it_cannot_do() {
    let dir = common::scratch("hexasm-alone-errors");
    let module = dir.join("a.S");
    std::fs::write(&module, "#include <xc.inc>\nPSECT v,class=CODE,reloc=2\n nop\n END\n").unwrap();
    for (options, message) in [
        (vec!["-Wl,-pv=0h", "-Wl,-pv=8h"], "gives the section 'v' an address twice"),
        (vec!["-Wl,-pw=0h"], "no file has a section of that name"),
        (vec!["-Wl,-pv=1h"], "off its 'reloc' boundary"),
        (vec!["-Wl,-Map=x"], "only -Wl,-pNAME=ADDRESS is taken"),
        (vec!["-S"], "made from C"),
        (vec!["-Wl,-pv=0h", "--report"], "made from C"),
        (vec!["--stack-size", "10"], "is for C"),
    ] {
        let out = Command::new(env!("CARGO_BIN_EXE_cpic"))
            .arg(&module)
            .args(["--device", "18F27Q10", "--builtin-assembler", "-o"])
            .arg(dir.join("a.hex"))
            .args(&options)
            .output()
            .unwrap();
        let text = String::from_utf8_lossy(&out.stderr);
        assert!(!out.status.success() && text.contains(message), "{options:?}: {text}");
    }
    // memory the part does not have, which `pic-as` would take
    let data = dir.join("d.S");
    std::fs::write(&data, "#include <xc.inc>\nPSECT udata_acs\nv: DS 1\nPSECT eeprom_data,class=EEDATA,space=3\n db 1\n END\n").unwrap();
    for option in ["-Wl,-pudata_acs=3000h", "-Wl,-peeprom_data=0h"] {
        let out = Command::new(env!("CARGO_BIN_EXE_cpic"))
            .arg(&data)
            .args(["--device", "18F27Q10", "--builtin-assembler", "-o"])
            .arg(dir.join("d.hex"))
            .arg(option)
            .output()
            .unwrap();
        let text = String::from_utf8_lossy(&out.stderr);
        assert!(!out.status.success() && text.contains("does not fit in the part's memory"), "{option}: {text}");
    }
}

/// Sections of random sizes in several modules: the linker's choice of addresses.
#[test]
fn random_sections_are_placed_as_by_pic_as() {
    if !have_pic_as() {
        return;
    }
    let dir = common::scratch("hexasm-sections");
    let program = dir.join("main.c");
    std::fs::write(
        &program,
        "#include <xc.h>\nvoid s0(void);\nvolatile unsigned char big[20], small;\nint main(void){ s0(); big[small] = 1; return 0; }\n",
    )
    .unwrap();
    let mut failures = Vec::new();
    for seed in 0..48u64 {
        let device = ["18F27Q10", "18F46K22", "16F18345", "16F18056"][seed as usize % 4];
        let pic16 = device.starts_with("16");
        let mut r = Random(seed + 100);
        // not ABS1 on the PIC16: `-mreserve` does not take the program's RAM out of it, so `pic-as` puts such a section
        // over the program's objects, which the built-in assembler does not
        let classes: &[&str] = if pic16 {
            &["COMMON", "BANK0", "BANK1", "BANK2", "RAM"]
        } else {
            &["COMRAM", "BANK0", "BANK1", "BANK2", "RAM", "ABS1", "BIGRAM"]
        };
        let modules: Vec<PathBuf> = (0..1 + r.below(3))
            .map(|m| {
                let mut text = String::from("#include <xc.inc>\n");
                if m == 0 {
                    text.push_str("GLOBAL _s0\nPSECT first,class=CODE,reloc=2,delta=DELTA\n_s0:\n return\n");
                }
                // every section's address is in an instruction or a byte of the hex file
                let mut refer = String::from("PSECT refs,class=CODE,reloc=2,delta=DELTA\n");
                for k in 0..1 + r.below(6) {
                    let name = format!("s{m}x{k}");
                    let code = r.below(2) == 0;
                    if code {
                        let most = if r.below(4) == 0 { 600 } else { 12 };
                        let words = 1 + r.below(most);
                        let reloc = [1, 2, 2, 8, 16][r.below(5) as usize];
                        let reloc = if pic16 { reloc } else { reloc.max(2) };
                        text.push_str(&format!(
                            "PSECT {name},class=CODE,reloc={reloc},delta=DELTA\n{name}l:\n REPT {words}\n nop\n ENDM\n"
                        ));
                        refer.push_str(&format!(" movlw low {name}l\n movlw high {name}l\n"));
                    } else {
                        let class = classes[{
                            let n = classes.len() as u64;
                            r.below(n) as usize
                        }];
                        let most = if class == "COMRAM" || class == "COMMON" { 3 } else { 30 };
                        text.push_str(&format!("PSECT {name},class={class},space=1\n{name}l: DS {}\n", 1 + r.below(most)));
                        refer.push_str(&format!(" movlw low {name}l\n movlw high {name}l\n"));
                    }
                }
                let path = dir.join(format!("m{seed}x{m}.S"));
                std::fs::write(&path, format!("{text}{refer} END\n")).unwrap();
                path
            })
            .collect();
        let extra = vec![format!("-DDELTA={}", if pic16 { 2 } else { 1 })];
        if let Err(e) = compare_modules(device, Some(&program), &modules, &extra, &dir.join(seed.to_string())) {
            failures.push(format!("seed {seed} on {device}: {e}"));
        }
    }
    assert!(failures.is_empty(), "{} of 48 failed:\n{}", failures.len(), failures.join("\n"));
}

/// Compares every `(source, device)` pair on several threads; returns how many builds were compared.
fn compare_all(jobs: &[(PathBuf, String)], dir: &Path) -> usize {
    let (next, compared, failures) = (AtomicUsize::new(0), AtomicUsize::new(0), Mutex::new(Vec::new()));
    std::thread::scope(|s| {
        for _ in 0..std::thread::available_parallelism().map_or(2, |n| n.get()).min(8) {
            s.spawn(|| {
                loop {
                    let i = next.fetch_add(1, Ordering::Relaxed);
                    let Some((source, device)) = jobs.get(i) else { break };
                    match compare(source, device, &dir.join(i.to_string())) {
                        Ok(true) => {
                            compared.fetch_add(1, Ordering::Relaxed);
                        }
                        Ok(false) => {}
                        Err(e) => failures.lock().unwrap().push(format!("{} on {device}: {e}", source.display())),
                    }
                }
            });
        }
    });
    let failures = failures.into_inner().unwrap();
    assert!(failures.is_empty(), "{} of {} runs failed:\n{}", failures.len(), jobs.len(), failures.join("\n"));
    compared.into_inner()
}

/// A repeatable stream of random numbers.
struct Random(u64);

impl Random {
    fn below(&mut self, n: u64) -> u64 {
        self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        (self.0 >> 33) % n
    }
}

/// A random constant expression in the forms `pic-as` takes.
fn expression(r: &mut Random, depth: u32) -> String {
    let atom = |r: &mut Random| match r.below(if depth < 2 { 10 } else { 5 }) {
        0 => r.below(10).to_string(),
        1 => format!("0x{:x}", r.below(100_000)),
        2 => format!("{:o}q", r.below(100_000)),
        3 => format!("0{:X}h", r.below(100_000)),
        4 => r.below(256).to_string(),
        5 | 6 => format!("({})", expression(r, depth + 1)),
        7 => format!("(-{})", r.below(300)),
        _ => {
            let unary = ["~", "not ", "low ", "high ", "highword "][r.below(5) as usize];
            format!("{unary}{}", expression(r, 2))
        }
    };
    let mut text = atom(r);
    for _ in 0..r.below(5) {
        let op = [
            "+", "-", "*", "/", "mod", "shl", "<<", "shr", ">>", "and", "&", "|", "^", "eq", "=", "ne", "<>", "lt", "<", "le", "<=", "gt",
            ">", "ge", ">=",
        ][r.below(25) as usize];
        let right = match op {
            "/" | "mod" => (1 + r.below(9)).to_string(),
            "shl" | "<<" | "shr" | ">>" => r.below(8).to_string(),
            _ => atom(r),
        };
        text = format!("{text} {op} {right}");
    }
    text
}

/// The `pic-as` to compare with: `cpic` runs one only when told to.
fn pic_as() -> String {
    backend::driver::find_pic_as().expect("a pic-as").display().to_string()
}

fn have_pic_as() -> bool {
    let found = backend::driver::find_pic_as().is_some();
    if !found {
        eprintln!("skipped: no pic-as to compare with");
    }
    found
}

#[test]
fn every_part_matches_pic_as() {
    if !have_pic_as() {
        return;
    }
    let dir = common::scratch("hexasm-parts");
    let write = |name: &str, text: &str| {
        let p = dir.join(name);
        std::fs::write(&p, text).unwrap();
        p
    };
    let general = write("general.c", GENERAL);
    let inline18 = write("inline18.c", &inline_program(INLINE18));
    let inline16 = write("inline16.c", &inline_program(INLINE16));
    let devices = devices();
    let jobs: Vec<(PathBuf, String)> = devices
        .iter()
        .flat_map(|d| {
            let inline = if d.starts_with("16") { &inline16 } else { &inline18 };
            [(general.clone(), d.clone()), (inline.clone(), d.clone())]
        })
        .collect();
    let compared = compare_all(&jobs, &dir);
    // every part builds the general program; the 8-pin parts have no port C for the inline one
    assert!(compared >= devices.len() + devices.len() / 2, "only {compared} builds were compared");
}

/// `pic-as` does not rank operators as C does, and ranks them differently for the two families.
#[test]
fn random_expressions_match_pic_as() {
    if !have_pic_as() {
        return;
    }
    let dir = common::scratch("hexasm-expressions");
    let jobs: Vec<(PathBuf, String)> = (0..16)
        .map(|n| {
            let mut r = Random(n);
            let lines: Vec<String> = (0..200).map(|_| format!("movlw {}", expression(&mut r, 0))).collect();
            let lines: Vec<&str> = lines.iter().map(String::as_str).collect();
            let source = dir.join(format!("e{n}.c"));
            std::fs::write(&source, inline_program(&lines)).unwrap();
            (source, ["18F27Q10", "16F18345"][n as usize % 2].to_string())
        })
        .collect();
    let compared = compare_all(&jobs, &dir);
    assert_eq!(compared, jobs.len(), "pic-as rejected one of the generated programs");
}

#[test]
fn the_c_tests_match_pic_as() {
    if !have_pic_as() {
        return;
    }
    let dir = common::scratch("hexasm-programs");
    let programs: Vec<PathBuf> = std::fs::read_dir(common::root().join("tests/c"))
        .unwrap()
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().is_some_and(|e| e == "c"))
        .collect();
    let jobs: Vec<(PathBuf, String)> = ["18F27Q10", "18F46K22", "18F16Q41", "16F18345", "16F18056"]
        .iter()
        .flat_map(|d| programs.iter().map(|p| (p.clone(), d.to_string())))
        .collect();
    let compared = compare_all(&jobs, &dir);
    assert!(compared > 300, "only {compared} builds were compared");
}
