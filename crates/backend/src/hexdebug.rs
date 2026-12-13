//! The debugger files of a build by the built-in assembler: `NAME.elf`, `NAME.sym` and `NAME.map`.
//!
//! They hold what `pic-as` puts in them for the code generator's output: the program's bytes, its global symbols, and the
//! line of `NAME.S` each instruction came from. Addresses count what the core counts, bytes on the PIC18 and words on
//! the PIC16.

use std::fmt::Write;

use devdesc::Device;

use crate::hexasm::Assembled;

fn pic16(dev: &Device) -> bool {
    dev.device.family == "pic16e"
}

/// The device's name without the `PIC` prefix, as the files spell it.
fn cpu(dev: &Device) -> &str {
    dev.device.name.strip_prefix("PIC").unwrap_or(&dev.device.name)
}

/// The ABI byte of the ELF header `pic-as` writes for the part.
fn osabi(dev: &Device) -> u8 {
    let name = cpu(dev);
    if pic16(dev) {
        if name.starts_with("16F183") || name.starts_with("16LF183") { 0x43 } else { 0x47 }
    } else if name.ends_with("Q41") {
        0x8E
    } else {
        0x82
    }
}

/// `NAME.sym`, in the layout of the linker's symbol file: the symbols, then the address of each line of `source`.
pub fn sym(program: &Assembled, source: &str, object: &str) -> String {
    let mut out = String::new();
    for s in &program.symbols {
        let _ = writeln!(out, "{} {:X} 0 {} 0", s.name, s.value, if s.code { "CODE" } else { "ABS" });
    }
    let _ = writeln!(out, "%segments\n%locals\n{object}");
    // as `pic-as`, a file is named ahead of the first of its entries, the assembly file only when it has some
    if program.lines.is_empty() {
        let _ = writeln!(out, "{source}");
    }
    let mut at = u32::MAX;
    for &(file, line, addr, _) in &program.lines {
        if file != at {
            at = file;
            let _ = writeln!(out, "{}", file_name(program, source, file));
        }
        let _ = writeln!(out, "{line} {addr:X} 0 CODE 0");
    }
    out
}

/// The name of source file number `file` of the program's line table; number 0 is the assembly file, `source`.
fn file_name<'a>(program: &'a Assembled, source: &'a str, file: u32) -> &'a str {
    match file {
        0 => source,
        n => &program.files[n as usize],
    }
}

/// The listing of a program written all in assembly: each line of its files beside the address and the words it makes,
/// then the symbols. `read` gives a file's text.
pub fn listing(program: &Assembled, dev: &Device, read: &dyn Fn(&str) -> Option<String>) -> String {
    let unit = if pic16(dev) { 2 } else { 1 };
    let mut bytes = std::collections::BTreeMap::new();
    for (start, run) in program.runs() {
        for (k, b) in run.into_iter().enumerate() {
            bytes.insert(start + k as u32, b);
        }
    }
    // one file may be numbered twice, as given and as `#line` names it
    let mut files: Vec<&str> = Vec::new();
    for name in &program.files {
        if !name.is_empty() && !files.contains(&name.as_str()) {
            files.push(name);
        }
    }
    let mut out = format!("cpic built-in assembler: {}\n", cpu(dev));
    for name in files {
        let mut made: std::collections::BTreeMap<u32, Vec<(u32, u32)>> = Default::default();
        for &(file, line, at, size) in &program.lines {
            if program.files.get(file as usize).is_some_and(|f| f == name) {
                made.entry(line).or_default().push((at, size));
            }
        }
        let _ = writeln!(out, "\n{name}\n\n Address  Words                Line  Source");
        for (k, text) in read(name).unwrap_or_default().lines().enumerate() {
            let line = k as u32 + 1;
            // the words of the line, four to a row
            let mut rows: Vec<(u32, Vec<String>)> = Vec::new();
            for &(at, size) in made.get(&line).map(Vec::as_slice).unwrap_or_default() {
                let (start, end) = (at * unit, (at + size) * unit);
                let words: Vec<String> = (start..end)
                    .step_by(2)
                    .map(|b| match bytes.get(&(b + 1)).filter(|_| b + 1 < end) {
                        Some(high) => format!("{high:02X}{:02X}", bytes.get(&b).copied().unwrap_or(0)),
                        None => format!("{:02X}", bytes.get(&b).copied().unwrap_or(0)),
                    })
                    .collect();
                for (n, row) in words.chunks(4).enumerate() {
                    rows.push((at + n as u32 * 8 / unit, row.to_vec()));
                }
            }
            match rows.split_first() {
                None => {
                    let _ = writeln!(out, "{:28}  {line:>4}  {text}", "");
                }
                Some(((at, words), rest)) => {
                    let _ = writeln!(out, "  {at:06X}  {:19} {line:>4}  {text}", words.join(" "));
                    for (at, words) in rest {
                        let _ = writeln!(out, "  {at:06X}  {}", words.join(" "));
                    }
                }
            }
        }
    }
    let _ = writeln!(out, "\nSymbols\n");
    for s in &program.symbols {
        let _ = writeln!(out, "  {:06X}  {}", s.value, s.name);
    }
    out
}

/// `NAME.map`: the memory the program takes and where each symbol is.
pub fn map(program: &Assembled, dev: &Device) -> String {
    let unit = if pic16(dev) { 2 } else { 1 };
    let mut out = format!("cpic built-in assembler\n\nMachine type is {}\n\n", cpu(dev));
    let _ = writeln!(out, "Address ranges ({}, in hexadecimal)\n\n    Start     End  Length", if unit == 2 { "words" } else { "bytes" });
    for (start, bytes) in program.runs() {
        let (start, length) = (start / unit, bytes.len() as u32 / unit);
        let _ = writeln!(out, "    {start:05X}   {:05X}   {length:05X}", start + length.saturating_sub(1));
    }
    out.push_str("\nSymbol Table\n\n");
    let width = program.symbols.iter().map(|s| s.name.len()).max().unwrap_or(0);
    let mut symbols: Vec<_> = program.symbols.iter().collect();
    symbols.sort_by(|a, b| a.name.cmp(&b.name));
    for s in symbols {
        let _ = writeln!(out, "{:width$}  {}  {:05X}", s.name, if s.code { "code" } else { "(abs)" }, s.value);
    }
    out
}

fn u16le(out: &mut Vec<u8>, v: u16) {
    out.extend(v.to_le_bytes());
}

fn u32le(out: &mut Vec<u8>, v: u32) {
    out.extend(v.to_le_bytes());
}

fn uleb(out: &mut Vec<u8>, mut v: u32) {
    loop {
        let byte = (v & 0x7F) as u8;
        v >>= 7;
        out.push(if v == 0 { byte } else { byte | 0x80 });
        if v == 0 {
            break;
        }
    }
}

fn sleb(out: &mut Vec<u8>, mut v: i64) {
    loop {
        let byte = (v & 0x7F) as u8;
        v >>= 7;
        let done = (v == 0 && byte & 0x40 == 0) || (v == -1 && byte & 0x40 != 0);
        out.push(if done { byte } else { byte | 0x80 });
        if done {
            break;
        }
    }
}

/// A DWARF 2 line program: each run of consecutive instructions is a sequence.
fn debug_line(program: &Assembled, source: &str) -> Vec<u8> {
    const ADVANCE_PC: u8 = 2;
    const ADVANCE_LINE: u8 = 3;
    const COPY: u8 = 1;
    const SET_FILE: u8 = 4;
    // after the header's length: lengths of the standard opcodes 1 to 9, no directories, the one file
    let mut header = vec![1, 1, 0, 1, 10, 0, 1, 1, 1, 1, 0, 0, 0, 1, 0];
    for file in 0..program.files.len() as u32 {
        header.extend(file_name(program, source, file).as_bytes());
        // the name's end, then no directory, time or size
        header.extend([0, 0, 0, 0]);
    }
    header.push(0);
    let mut code = Vec::new();
    // the address, line and file the sequence is at, `None` between sequences
    let mut state: Option<(u32, i64, u32)> = None;
    let end = |code: &mut Vec<u8>, from: u32, to: u32| {
        code.push(ADVANCE_PC);
        uleb(code, to - from);
        code.extend([0, 1, 1]);
    };
    let mut after = 0;
    for &(file, line, addr, size) in &program.lines {
        if let Some((at, ..)) = state
            && addr != after
        {
            end(&mut code, at, after);
            state = None;
        }
        let (at, was, in_file) = state.unwrap_or_else(|| {
            code.extend([0, 5, 2]);
            u32le(&mut code, addr);
            (addr, 1, 0)
        });
        if file != in_file {
            code.push(SET_FILE);
            uleb(&mut code, file + 1);
        }
        code.push(ADVANCE_LINE);
        sleb(&mut code, i64::from(line) - was);
        if addr != at {
            code.push(ADVANCE_PC);
            uleb(&mut code, addr - at);
        }
        code.push(COPY);
        state = Some((addr, i64::from(line), file));
        after = addr + size;
    }
    if let Some((at, ..)) = state {
        end(&mut code, at, after);
    }
    let mut out = Vec::new();
    u32le(&mut out, (2 + 4 + header.len() + code.len()) as u32);
    u16le(&mut out, 2);
    u32le(&mut out, header.len() as u32);
    out.extend(header);
    out.extend(code);
    out
}

struct Section {
    name: String,
    kind: u32,
    flags: u32,
    addr: u32,
    data: Vec<u8>,
    link: u32,
    info: u32,
    entry: u32,
}

impl Section {
    fn new(name: &str, kind: u32, data: Vec<u8>) -> Section {
        Section { name: name.into(), kind, flags: 0, addr: 0, data, link: 0, info: 0, entry: 0 }
    }
}

/// `NAME.elf`: a section for each run of bytes, the symbols, and DWARF that maps code to the lines of `source`.
pub fn elf(program: &Assembled, dev: &Device, source: &str) -> Vec<u8> {
    const PROGBITS: u32 = 1;
    const SYMTAB: u32 = 2;
    const STRTAB: u32 = 3;
    const NOTE: u32 = 7;
    let unit = if pic16(dev) { 2 } else { 1 };
    let mut sections = vec![Section::new("", 0, Vec::new())];
    for (i, (start, bytes)) in program.runs().into_iter().enumerate() {
        let mut s = Section::new(&format!("_stray_data_{i}_"), PROGBITS, bytes);
        s.flags = 3;
        s.addr = start / unit;
        sections.push(s);
    }
    let loaded = sections.len() - 1;

    let mut strings = vec![0u8];
    let mut symbols = vec![0u8; 16];
    for s in &program.symbols {
        u32le(&mut symbols, strings.len() as u32);
        u32le(&mut symbols, s.value);
        u32le(&mut symbols, 0);
        // global, no type, absolute
        symbols.extend([0x10, 0]);
        u16le(&mut symbols, 0xFFF1);
        strings.extend(s.name.as_bytes());
        strings.push(0);
    }
    let strtab = sections.len() as u32;
    sections.push(Section::new(".strtab", STRTAB, strings));
    let mut table = Section::new(".symtab", SYMTAB, symbols);
    (table.link, table.info, table.entry) = (strtab, 1, 16);
    sections.push(table);

    // one compilation unit: the assembly file, as an assembler's (DW_LANG_Mips_Assembler)
    let abbrev = vec![1, 0x11, 0, 0x10, 0x06, 0x25, 0x08, 0x13, 0x05, 0x03, 0x08, 0, 0, 0];
    let mut unit_info = Vec::new();
    u16le(&mut unit_info, 2);
    u32le(&mut unit_info, 0);
    unit_info.push(4);
    unit_info.push(1);
    u32le(&mut unit_info, 0);
    unit_info.extend(concat!("cpic ", env!("CARGO_PKG_VERSION")).as_bytes());
    unit_info.push(0);
    u16le(&mut unit_info, 0x8001);
    unit_info.extend(source.as_bytes());
    unit_info.push(0);
    let mut info = Vec::new();
    u32le(&mut info, unit_info.len() as u32);
    info.extend(unit_info);

    // the address ranges of the unit, from which a debugger finds it
    let mut ranges: Vec<(u32, u32)> = Vec::new();
    for &(_, _, addr, size) in &program.lines {
        match ranges.last_mut() {
            Some((start, length)) if *start + *length == addr => *length += size,
            _ => ranges.push((addr, size)),
        }
    }
    let mut aranges = Vec::new();
    u32le(&mut aranges, 2 + 4 + 2 + 4 + 8 * (ranges.len() as u32 + 1));
    u16le(&mut aranges, 2);
    u32le(&mut aranges, 0);
    aranges.extend([4, 0, 0, 0, 0, 0]);
    for (start, length) in ranges {
        u32le(&mut aranges, start);
        u32le(&mut aranges, length);
    }
    aranges.extend([0; 8]);

    let mut note = Vec::new();
    let name = format!("{}\0", cpu(dev));
    u32le(&mut note, 10);
    u32le(&mut note, name.len() as u32);
    u32le(&mut note, 0);
    note.extend(b"Microchip\0\0\0");
    note.extend(name.as_bytes());
    note.resize(note.len().next_multiple_of(4), 0);

    sections.push(Section::new(".debug_abbrev", PROGBITS, abbrev));
    sections.push(Section::new(".debug_info", PROGBITS, info));
    sections.push(Section::new(".debug_line", PROGBITS, debug_line(program, source)));
    sections.push(Section::new(".debug_aranges", PROGBITS, aranges));
    sections.push(Section::new(".note.microchip.deviceinfo", NOTE, note));
    let mut names = vec![0u8];
    let mut name_at = Vec::new();
    for name in sections.iter().map(|s| s.name.as_str()).chain([".shstrtab"]) {
        if name.is_empty() {
            name_at.push(0);
        } else {
            name_at.push(names.len() as u32);
            names.extend(name.as_bytes());
            names.push(0);
        }
    }
    sections.push(Section::new(".shstrtab", STRTAB, names));

    let mut body: Vec<u8> = Vec::new();
    let offsets: Vec<u32> = sections
        .iter()
        .map(|s| {
            let at = 52 + body.len() as u32;
            body.extend(&s.data);
            at
        })
        .collect();
    let section_headers = 52 + body.len() as u32;
    let program_headers = section_headers + 40 * sections.len() as u32;

    let mut out = vec![0x7F, b'E', b'L', b'F', 1, 1, 1, osabi(dev)];
    out.resize(16, 0);
    u16le(&mut out, 2); // an executable
    u16le(&mut out, 0xCC); // the 8-bit PIC
    u32le(&mut out, 1);
    u32le(&mut out, 0); // entry: the reset vector
    u32le(&mut out, program_headers);
    u32le(&mut out, section_headers);
    u32le(&mut out, 5);
    u16le(&mut out, 52);
    u16le(&mut out, 32);
    u16le(&mut out, loaded as u16);
    u16le(&mut out, 40);
    u16le(&mut out, sections.len() as u16);
    u16le(&mut out, sections.len() as u16 - 1);
    out.extend(body);
    for (i, s) in sections.iter().enumerate() {
        let (offset, size) = if i == 0 { (0, 0) } else { (offsets[i], s.data.len() as u32) };
        for v in [name_at[i], s.kind, s.flags, s.addr, offset, size, s.link, s.info, 0, s.entry] {
            u32le(&mut out, v);
        }
    }
    for i in 1..=loaded {
        let s = &sections[i];
        let size = s.data.len() as u32;
        for v in [1, offsets[i], s.addr, s.addr, size, size, 6, 0] {
            u32le(&mut out, v);
        }
    }
    out
}
