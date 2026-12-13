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
    "movlw 0x5A", "movwf BANKMASK(LATC), a", "movlw low(0x1234)", "movlw high 0x1234", "bsf TRISC, TRISC_TRISC3_POSN, a",
    "movlw TRISC_TRISC3_MASK | STATUS_C_POSN", "movf LATC, w, c", "addwf LATC, f", "incf STATUS, 0, 0", "clrf LATC, 1",
    "movlw (1 shl 4) and 0xF0", "bz $+4", "nop", "goto $+4", "tblrd *+", "tblwt+*", "movlw 0FFh", "movlw 'A'",
    "lfsr 2, 0x123", "movlw LATC", "movlw 300", "movf LATC, W, A", "movf 0x20, F, b", "return f", "nop // c", "nop /* c */",
    "movlw 6 ^ 3 & 1", "movlw 1 shl 2 + 1", "movlw 2+3*4", "movlw 17q", "movlb 5", "retlw 5", "tstfsz LATC", "btg LATC, 7", "daw", "sleep", "here_: bra here_",
];

const INLINE16: &[&str] = &[
    "movlw 0x5A", "movwf BANKMASK(LATC)", "movf BANKMASK(LATC), w", "movf BANKMASK(LATC)", "addwf LATC, f", "clrf LATC",
    "bsf TRISC, TRISC_TRISC3_POSN", "moviw ++FSR0", "moviw --FSR1", "movwi FSR0++", "movwi FSR1--", "moviw -32[FSR0]",
    "movwi 31[FSR1]", "addfsr FSR0, -32", "addfsr FSR1, 31", "movlb 1", "movlp 0x7F", "movlw low 0x1234", "movlw -1", "movlw 300", "movf LATC, W", "addwf 0x20, F", "db -1", "db 0x123", "nop // c", "nop /* c */",
    "movlw 6 ^ 3 & 1", "movlw 1 shl 2 + 1", "movlw 2+3*4", "movlw 17q",
    "lslf LATC, f", "asrf LATC, w", "brw", "callw", "sleep", "clrwdt", "clrw", "bra $+1", "goto $+1", "here_: bra here_",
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
        let out = Command::new(env!("CARGO_BIN_EXE_cpic")).arg(source).args(["--device", device, "--save-temps", "-o"]).arg(&hex).args(extra).output().unwrap();
        (out.status.success(), hex, String::from_utf8_lossy(&out.stderr).into_owned())
    };
    let (ok, reference, _) = build("pic-as", &[]);
    if !ok {
        return Ok(false);
    }
    let (ok, own, said) = build("builtin", &["--builtin-assembler"]);
    if !ok {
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
        let names = |l: &String| if l.starts_with(|c: char| c.is_ascii_digit()) { l.clone() } else { l.rsplit('/').next().unwrap().to_string() };
        lines.iter().map(names).filter(|l| l.starts_with(|c: char| c.is_ascii_digit()) || std::mem::replace(&mut file, l.clone()) != *l).collect::<Vec<_>>()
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
    let symbols = (table + 16..table + size).step_by(16).map(|s| (text(strings + word(s)), format!("{:X}", word(s + 4)))).filter(|(n, _)| compared(n)).collect();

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
        let op = ["+", "-", "*", "/", "mod", "shl", "<<", "shr", ">>", "and", "&", "|", "^"][r.below(13) as usize];
        let right = match op {
            "/" | "mod" => (1 + r.below(9)).to_string(),
            "shl" | "<<" | "shr" | ">>" => r.below(8).to_string(),
            _ => atom(r),
        };
        text = format!("{text} {op} {right}");
    }
    text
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
