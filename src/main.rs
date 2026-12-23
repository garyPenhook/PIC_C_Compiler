//! `cpic`: C compiler for PIC microcontrollers.
//!
//! usage: cpic file.c... [-o out.hex] --device 18F27Q10 [-std=c99|c11|c23] [-I DIR] [-D NAME[=VAL]] [-S] [--lst] [--save-temps] [--report] [-O0] [--stack-size BYTES] [--vla-size BYTES] [--devices DIR] [--builtin-assembler] [--pic-as PATH] [--dfp DIR]

use cpic::{front, pp};

use backend::codegen::generate;
use backend::codegen::ram_ranges;
use backend::driver::{Modules, report, run_pic_as_alone, run_pic_as_with, target_of, usage_of, usage_summary};
use backend::toolchain;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

const USAGE: &str = "usage: cpic <file>... --device NAME [-o FILE] [-std=c99|c11|c23] [-I DIR] [-D NAME[=VAL]] [-S] [--lst] [--save-temps] [--report] [-O0] [--stack-size BYTES] [--vla-size BYTES] [--devices DIR] [--builtin-assembler] [--pic-as PATH] [--dfp DIR]
  --device NAME   target device, for example 18F27Q10
  -std=c99, -std=c11, -std=c23
                  the language standard (default c11; c23 is partly done: see docs/C23_PLAN.md)
  -I DIR          add DIR to the folders searched by #include
  -D NAME[=VAL]   define a macro (VAL defaults to 1)
  -fsigned-char   plain char is signed (default: unsigned, as in the target's own compiler)
  -funsigned-char plain char is unsigned (the default)
  -o FILE         write the hex file to FILE (default: the first source name with .hex)
  -S              stop after writing the assembly
  --lst           fail if the listing cannot be made (every build writes it)
  --save-temps    also keep NAME.sym, .cmf and .hxl; without it a build leaves NAME.hex, .S (the assembly), .elf, .map and
                  .lst (NAME.lst: each C line above its instructions, with their addresses)
  --report        print words per routine and every RAM object
  --ir            print the intermediate representation handed to the back end
  -O0             no optimisation
  -O2             optimise for speed: faster code that takes more flash (PIC18 and PIC16)
  -O1, -Os        the same as giving no -O option: optimise for size
  --stack-size N  bytes of the software stack of recursive routines (default: the RAM the program leaves free)
  --vla-size N    bytes of RAM for variable length arrays (default 256; taken only by a program that has one)
  --devices DIR   folder of device descriptions to use instead of the built-in ones (or $CPIC_DEVICES)
  --builtin-assembler
                  use the built-in assembler (PIC18 and PIC16; the default, which this puts above
                  $CPIC_PICAS and the settings file)
  -Wl,-pNAME=ADDRESS
                  place the section NAME of the assembly files at ADDRESS (PIC18 and PIC16)
  --pic-as PATH   assemble and link with this pic-as instead (also: $CPIC_PICAS, or pic-as in the settings file)
  --dfp DIR       the device pack's xc8 folder (default: $CPIC_DFP, the settings file, then an installed pack, also looked
                  for in $CPIC_PACKS)
  Files ending in .c are C; in .s, .S, .asm or .as assembly. With no C file the program is the
  assembly alone: nothing is added to it.
  -h, --help      print this text
  -V, --version   print the version";

/// A number in assembly text: `0x1F00`, `1F00h` or decimal.
fn parse_addr(t: &str) -> Option<u32> {
    let t = t.split(';').next()?.trim();
    if let Some(h) = t.strip_prefix("0x").or_else(|| t.strip_prefix("0X")) {
        u32::from_str_radix(h, 16).ok()
    } else if let Some(h) = t.strip_suffix(['h', 'H']) {
        u32::from_str_radix(h, 16).ok()
    } else {
        t.parse().ok()
    }
}

fn fail(msg: impl std::fmt::Display) -> ExitCode {
    eprintln!("cpic: {msg}");
    ExitCode::from(1)
}

/// Appends to `text`, the source of the assembly module `module`, every file it includes (`#include`, `include`) that is
/// found beside the module or in `dirs`, and what those include; the device's own headers are in neither.
fn add_includes(text: &mut String, module: &Path, dirs: &[PathBuf]) {
    let beside = module.parent().map(Path::to_path_buf).unwrap_or_default();
    let mut seen = Vec::new();
    let mut at = 0;
    while at < text.len() {
        let end = text[at..].find('\n').map_or(text.len(), |k| at + k + 1);
        let line = text[at..end].trim().trim_start_matches('#').trim_start();
        at = end;
        let Some((word, rest)) = line.split_once(char::is_whitespace) else { continue };
        if !word.eq_ignore_ascii_case("include") {
            continue;
        }
        let name = rest.trim().trim_start_matches(['"', '<']).split(['"', '>']).next().unwrap_or("");
        let found = std::iter::once(&beside).chain(dirs).map(|d| d.join(name)).find(|p| p.is_file());
        let Some(path) = found.filter(|p| !seen.contains(p)) else { continue };
        if let Ok(more) = std::fs::read(&path) {
            seen.push(path);
            text.push('\n');
            text.push_str(&String::from_utf8_lossy(&more));
            text.push('\n');
        }
    }
}

/// Adds the variables and routines to the ELF file the assembler wrote. The program is built either way: a failure
/// only costs the debugger its names.
fn describe_variables(elf: &Path, mut info: backend::dwarf::DebugInfo, source: &str) {
    let done = std::fs::read(elf).map_err(|e| e.to_string()).and_then(|mut bytes| {
        if !info.labels.is_empty() {
            backend::dwarf::place(&bytes, &mut info)?;
        }
        backend::dwarf::augment(&mut bytes, &info, source)?;
        std::fs::write(elf, bytes).map_err(|e| e.to_string())
    });
    if let Err(e) = done {
        eprintln!("cpic: warning: the debugger will show no variables: {}: {e}", elf.display());
    }
}

/// Removes what a build keeps only with `--save-temps`. Those of an earlier build go too: a simulator takes the symbols of
/// `NAME.S` over those of the ELF file, and they would no longer be the program's.
fn discard_temps(hex: &Path) {
    for ext in ["sym", "cmf", "hxl"] {
        let _ = std::fs::remove_file(hex.with_extension(ext));
    }
}

/// A source file whose comments go in the assembly and the listing: the program's own, not the compiler's headers.
fn commented_source(file: &str) -> Option<String> {
    // a mark names a source file in full; what it names otherwise (`<xc.h>`, the runtime) is not one
    Path::new(file).is_absolute().then(|| std::fs::read_to_string(file).ok()).flatten()
}

/// The `--lst` listing of a PIC18 or PIC16 program: each source line above its instructions and their addresses.
fn listing_text(asm: &str, modules: &Modules, sources_c: &[String]) -> String {
    let sources = std::cell::RefCell::new(std::collections::HashMap::<String, Vec<String>>::new());
    let mut comments = backend::comments::Comments::new(&commented_source);
    let lookup = |file: &str, line: u32| {
        let mut sources = sources.borrow_mut();
        let lines = sources.entry(file.to_string()).or_insert_with(|| {
            let text = pp::builtin_header(file).map(str::to_string).or_else(|| std::fs::read_to_string(file).ok());
            text.unwrap_or_default().lines().map(str::to_string).collect()
        });
        lines.get((line as usize).checked_sub(1)?).cloned()
    };
    // the files' headings are taken first, so that they are at the top and not above the first instruction
    let top = backend::comments::head("\n", sources_c, &mut comments);
    let mut text = backend::listing::listing(asm, &lookup, &mut comments);
    text.insert_str(text.find('\n').map_or(text.len(), |n| n + 1), &top[1..]);
    if !modules.files.is_empty() {
        text.push_str("\n; The code of the assembly modules is not listed.\n");
    }
    text
}

/// `-Wl,-pNAME=ADDRESS`, the one linker option taken: the section `NAME` goes at `ADDRESS`. A number is decimal, or
/// hexadecimal written `0x8` or `8h`, as the linker reads it.
fn pin(option: &str) -> Result<backend::hexasm::Pin, String> {
    let wrong = || format!("of the linker's options only -Wl,-pNAME=ADDRESS is taken, not `{option}`");
    let (name, address) = option.strip_prefix("-Wl,-p").and_then(|o| o.split_once('=')).ok_or_else(wrong)?;
    let lower = address.to_ascii_lowercase();
    let value = match (lower.strip_prefix("0x"), lower.strip_suffix('h')) {
        (Some(hex), _) | (None, Some(hex)) => u32::from_str_radix(hex, 16),
        (None, None) => lower.parse(),
    };
    match value {
        Ok(address) if !name.is_empty() => Ok(backend::hexasm::Pin { name: name.to_string(), address }),
        _ => Err(wrong()),
    }
}

/// Prints the built-in assembler's warnings. One in the program's own assembly (`own`) gives only its line.
fn warn(warnings: &[String], own: Option<&Path>) {
    for w in warnings {
        match own.filter(|_| w.starts_with("line ")) {
            Some(path) => eprintln!("cpic: warning: {}: {w}", path.display()),
            None => eprintln!("cpic: warning: {w}"),
        }
    }
}

/// The assembler for a PIC18 or PIC16 build: `None` for the built-in one, or a `pic-as` when one is asked for, by
/// `--pic-as`, `CPIC_PICAS` or the settings file. One that is merely installed is not used.
fn choose_assembler(builtin: bool, named: Option<PathBuf>) -> Result<Option<PathBuf>, String> {
    if builtin {
        return match named {
            Some(_) => Err("--builtin-assembler and --pic-as name two assemblers: give one".into()),
            None => Ok(None),
        };
    }
    if named.is_none() && !toolchain::pic_as_configured() {
        return Ok(None);
    }
    toolchain::resolve_pic_as(named.as_deref()).map(Some)
}

/// What a build of assembly files alone is told.
struct AssemblyOnly {
    out: Option<PathBuf>,
    builtin: bool,
    pic_as: Option<PathBuf>,
    dfp: Option<PathBuf>,
    save_temps: bool,
    pins: Vec<backend::hexasm::Pin>,
    linker_options: Vec<String>,
}

/// Assembles and links a program that is all assembly: nothing is added to it, no start-up code and no vectors. Files
/// named like the output are sources here (`prog.S` beside `prog.hex`), so none of them is written or removed.
fn assembly_only(dev: &devdesc::Device, mut modules: Modules, fo: &front::FrontOptions, o: AssemblyOnly) -> ExitCode {
    if dev.device.family == "dspic33" {
        return fail("a program that is all assembly is for the PIC18 and PIC16: build a dsPIC33 one with XC-DSC");
    }
    let mut stems = Vec::new();
    for m in &modules.files {
        let stem = m.file_stem().map(|s| s.to_os_string());
        if stems.contains(&stem) {
            return fail(format!("{} has the same name as another assembly module: rename it", m.display()));
        }
        stems.push(stem);
    }
    // as `pic-as`, which writes `NAME.hex` for an output name with another extension or none
    let hex = o.out.unwrap_or_else(|| modules.files[0].with_extension("hex"));
    let hex = if hex.extension().is_some_and(|e| e.eq_ignore_ascii_case("hex")) { hex } else { hex.with_extension("hex") };
    if let Some(parent) = hex.parent().filter(|p| !p.as_os_str().is_empty())
        && let Err(e) = std::fs::create_dir_all(parent)
    {
        return fail(format!("cannot make {}: {e}", parent.display()));
    }
    let map_path = hex.with_extension("map");
    // of the built-in assembler's build: program memory and RAM used
    let mut summary = None;
    // a listing left by an earlier build of the same name would not be this program's
    let _ = std::fs::remove_file(hex.with_extension("lst"));
    let pic_as = match choose_assembler(o.builtin, o.pic_as) {
        Ok(found) => found,
        Err(e) => return fail(e),
    };
    if let Some(pic_as) = pic_as {
        let pack = match toolchain::resolve_dfp(o.dfp.as_deref(), &[], &dev.device.pack, &dev.device.pack_version) {
            Ok(d) => d,
            Err(e) => return fail(e),
        };
        if !pack.exact {
            eprintln!("cpic: warning: device pack {} {} is not installed; using {} ({})", dev.device.pack, dev.device.pack_version, pack.version, pack.dir.display());
        }
        modules.options.extend(fo.include_dirs.iter().map(|d| format!("-I{}", d.display())));
        modules.options.extend(fo.defines.iter().map(|(n, v)| format!("-D{n}={v}")));
        modules.options.extend(o.linker_options);
        match run_pic_as_alone(&pic_as, dev, &modules, &pack.dir, &hex, &map_path) {
            Ok(run) => {
                for line in run.output.lines().filter(|l| !run.ok || l.contains("error") || l.contains("warning")) {
                    eprintln!("pic-as: {line}");
                }
                if !run.ok {
                    return fail("the assembler or linker failed");
                }
            }
            Err(e) => return fail(e),
        }
    } else {
        let linked: Result<Vec<_>, _> = modules.files.iter().map(|m| cpic::asmpp::module(m, &fo.include_dirs, &fo.defines, dev)).collect();
        let mut program = match linked.and_then(|linked| backend::hexasm::link("", &linked, &[], &o.pins, dev).map_err(|e| e.join("\ncpic: error: "))) {
            Ok(p) => p,
            Err(e) => {
                eprintln!("cpic: error: {e}");
                return fail("the built-in assembler failed; --pic-as PATH assembles with MPLAB XC8's pic-as instead");
            }
        };
        // the debugger files name their sources in full
        let full = |name: &str| std::path::absolute(name).map_or_else(|_| name.to_string(), |p| p.display().to_string());
        program.files.iter_mut().skip(1).for_each(|f| *f = full(f));
        let source = full(&modules.files[0].display().to_string());
        let stem = modules.files[0].file_stem().unwrap_or_default().to_string_lossy().into_owned();
        warn(&program.warnings, None);
        let lst = backend::hexdebug::listing(&program, dev, &|name| std::fs::read_to_string(name).ok());
        // program memory: what the hex file has below the end of it, in the part's units
        let end = dev.memory.program.size * if dev.device.family == "pic16e" { 2 } else { 1 };
        let flash: usize = program.runs().iter().filter(|r| r.0 < end).map(|r| r.1.len()).sum();
        summary = Some((flash as u32 / if dev.device.family == "pic16e" { 2 } else { 1 }, program.ram_used));
        let mut outputs = vec![
            (hex.with_extension("lst"), lst.into_bytes()),
            (hex.clone(), program.hex().into_bytes()),
            (hex.with_extension("elf"), backend::hexdebug::elf(&program, dev, &source)),
            (map_path, backend::hexdebug::map(&program, dev).into_bytes()),
        ];
        if o.save_temps {
            outputs.push((hex.with_extension("sym"), backend::hexdebug::sym(&program, &source, &format!("{stem}.o")).into_bytes()));
        }
        for (path, bytes) in outputs {
            if let Err(e) = std::fs::write(&path, bytes) {
                return fail(format!("cannot write {}: {e}", path.display()));
            }
        }
    }
    if !o.save_temps {
        discard_temps(&hex);
    }
    let names: Vec<String> = modules.files.iter().map(|f| f.display().to_string()).collect();
    eprintln!("cpic: {} -> {}", names.join(" "), hex.display());
    if let Some((flash, ram)) = summary {
        let color = std::io::IsTerminal::is_terminal(&std::io::stderr()) && std::env::var_os("NO_COLOR").is_none();
        eprint!("{}", usage_of(dev, flash, ram, color));
    }
    ExitCode::SUCCESS
}

fn main() -> ExitCode {
    // the front end and the back end walk expression trees recursively: a large stack keeps deep (but legal) input from overflowing it
    match std::thread::Builder::new()
        .stack_size(256 << 20)
        .spawn(real_main)
    {
        Ok(h) => h.join().unwrap_or(ExitCode::from(101)),
        Err(_) => real_main(),
    }
}

fn real_main() -> ExitCode {
    let mut args = std::env::args().skip(1);
    let (mut files, mut out, mut device, mut devices, mut pic_as, mut dfp) = (
        Vec::<PathBuf>::new(),
        None::<PathBuf>,
        None::<String>,
        None::<PathBuf>,
        None::<PathBuf>,
        None::<PathBuf>,
    );
    let mut builtin = false;
    let mut listing = false;
    let mut save_temps = false;
    let (mut asm_only, mut want_report, mut optimise, mut dump_ir) = (false, false, true, false);
    let mut speed = false;
    let mut stack_size: Option<u32> = None;
    let mut modules = Modules::default();
    let (mut pins, mut linker_options) = (Vec::new(), Vec::new());
    let mut fo = front::FrontOptions::default();
    while let Some(a) = args.next() {
        let mut value = |what: &str| args.next().ok_or_else(|| format!("{a} needs {what}"));
        let r: Result<(), String> = match a.as_str() {
            "-h" | "--help" => {
                println!("{USAGE}");
                return ExitCode::SUCCESS;
            }
            "-V" | "--version" => {
                println!("cpic {}", env!("CARGO_PKG_VERSION"));
                return ExitCode::SUCCESS;
            }
            "-o" => value("a file").map(|v| out = Some(v.into())),
            "--device" => value("a device name").map(|v| device = Some(v)),
            "--devices" => value("a folder").map(|v| devices = Some(v.into())),
            "--pic-as" => value("a path").map(|v| pic_as = Some(v.into())),
            "--builtin-assembler" => {
                builtin = true;
                Ok(())
            }
            "--dfp" => value("a folder").map(|v| dfp = Some(v.into())),
            s if s.starts_with("-Wl,") => pin(s).and_then(|p| {
                // `pic-as` refuses a second address for a section too
                if pins.iter().any(|q: &backend::hexasm::Pin| q.name == p.name) {
                    return Err(format!("-Wl,-p gives the section '{}' an address twice", p.name));
                }
                pins.push(p);
                linker_options.push(s.to_string());
                Ok(())
            }),
            "--save-temps" | "-save-temps" => {
                save_temps = true;
                Ok(())
            }
            "--lst" => {
                listing = true;
                Ok(())
            }
            "-S" => {
                asm_only = true;
                Ok(())
            }
            "-std=c99" => {
                fo.std = pp::Std::C99;
                Ok(())
            }
            "-std=c11" => {
                fo.std = pp::Std::C11;
                Ok(())
            }
            "-std=c23" => {
                fo.std = pp::Std::C23;
                Ok(())
            }
            "-fsigned-char" => {
                fo.unsigned_char = false;
                Ok(())
            }
            "-funsigned-char" => {
                fo.unsigned_char = true;
                Ok(())
            }
            "-I" => value("a folder").map(|v| fo.include_dirs.push(v.into())),
            "-D" => value("NAME[=VAL]").map(|v| {
                let (n, val) = v
                    .split_once('=')
                    .map_or((v.as_str(), "1"), |(n, val)| (n, val));
                fo.defines.push((n.to_string(), val.to_string()));
            }),
            s if s.starts_with("-I") && s.len() > 2 => {
                fo.include_dirs.push(s[2..].into());
                Ok(())
            }
            s if s.starts_with("-D") && s.len() > 2 => {
                let v = &s[2..];
                let (n, val) = v.split_once('=').map_or((v, "1"), |(n, val)| (n, val));
                fo.defines.push((n.to_string(), val.to_string()));
                Ok(())
            }
            "--report" => {
                want_report = true;
                Ok(())
            }
            "--ir" => {
                dump_ir = true;
                Ok(())
            }
            // of several -O options the last one counts
            "-O0" => {
                (optimise, speed) = (false, false);
                Ok(())
            }
            "-O1" | "-Os" => {
                (optimise, speed) = (true, false);
                Ok(())
            }
            "-O2" => {
                (optimise, speed) = (true, true);
                Ok(())
            }
            "--stack-size" => value("a number of bytes").and_then(|v| match v.parse::<u32>() {
                Ok(n) if n > 0 => {
                    stack_size = Some(n);
                    Ok(())
                }
                _ => Err(format!(
                    "--stack-size needs a positive number of bytes, not `{v}`"
                )),
            }),
            "--vla-size" => value("a number of bytes").and_then(|v| match v.parse::<u32>() {
                Ok(n) if (1..=0xFFFF).contains(&n) => {
                    fo.vla_size = n;
                    Ok(())
                }
                _ => Err(format!(
                    "--vla-size needs a number of bytes from 1 to 65535, not `{v}`"
                )),
            }),
            s if s.starts_with('-') => Err(format!("unknown option {s}\n{USAGE}")),
            _ if matches!(Path::new(&a).extension().and_then(|e| e.to_str()), Some("s" | "S" | "asm" | "as")) => {
                modules.files.push(a.into());
                Ok(())
            }
            _ if Path::new(&a).extension().is_some_and(|e| e == "inc") => Err(format!(
                "{a} is an assembly include file: name the modules that include it"
            )),
            _ => {
                files.push(a.into());
                Ok(())
            }
        };
        if let Err(e) = r {
            return fail(e);
        }
    }
    if files.is_empty() && modules.files.is_empty() {
        return fail(format!("no source file\n{USAGE}"));
    }
    let Some(device) = device else {
        return fail("no --device given");
    };
    let devices = devices.or_else(|| std::env::var_os("CPIC_DEVICES").map(PathBuf::from));
    let dev = match cpic::devices::load(&device, devices.as_deref()) {
        Ok(d) => d,
        Err(e) => return fail(e),
    };
    if !matches!(dev.device.family.as_str(), "pic18" | "pic16e" | "dspic33") {
        return fail(format!(
            "{} is a {} part: only the PIC18, the enhanced mid-range PIC16 and the dsPIC33 are supported",
            dev.device.name, dev.device.family
        ));
    }

    if !linker_options.is_empty() && modules.files.is_empty() {
        return fail("-Wl,-p places the sections of assembly files: none is named");
    }
    let Some(file) = files.first().cloned() else {
        if asm_only || want_report {
            return fail("-S and --report are made from C: a program that is all assembly has neither");
        }
        if listing && (pic_as.is_some() || toolchain::pic_as_configured() && !builtin) {
            return fail("the listing of a program all in assembly is the built-in assembler's");
        }
        if let Some(option) = std::env::args().find(|a| matches!(a.as_str(), "--ir" | "--stack-size" | "--vla-size")) {
            return fail(format!("{option} is for C: a program that is all assembly does not take it"));
        }
        let options = AssemblyOnly { out, builtin, pic_as, dfp, save_temps, pins, linker_options };
        return assembly_only(&dev, modules, &fo, options);
    };

    let user_includes = fo.include_dirs.len();
    // the device pack's headers, for a program that includes one by name, searched after the user's -I folders; a missing
    // pack is only an error when the program then includes one of them
    if let Ok(d) = toolchain::resolve_dfp(
        dfp.as_deref(),
        &[],
        &dev.device.pack,
        &dev.device.pack_version,
    ) {
        for sub in ["pic/include", "pic/include/proc"] {
            let p = d.dir.join(sub);
            if p.is_dir() {
                fo.include_dirs.push(p);
            }
        }
    }
    for m in &modules.files {
        match std::fs::read(m) {
            Ok(t) => {
                // with the files it includes from its own folder or a `-I` one, which may hold its labels and names
                let mut text = String::from_utf8_lossy(&t).into_owned();
                add_includes(&mut text, m, &fo.include_dirs[..user_includes]);
                fo.asm_modules.push((m.display().to_string(), text));
            }
            Err(e) => return fail(format!("cannot read {}: {e}", m.display())),
        }
    }
    let modules_named: Vec<String> = fo
        .asm_modules
        .iter()
        .flat_map(|(_, text)| text.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_')))
        .filter(|w| w.starts_with("C_"))
        .map(str::to_string)
        .collect();
    let compiled = front::compile_files(&files, &dev, &fo);
    eprint!("{}", compiled.report);
    let Some(mut program) = compiled.program else {
        return fail(format!(
            "{} error{}; nothing was written",
            compiled.errors,
            if compiled.errors == 1 { "" } else { "s" }
        ));
    };
    // an enhanced mid-range part reads program memory through a 16-bit FSR value (the word address and bit 15)
    let pic18 = dev.device.family == "pic18";
    program.seek_sum = dev.device.family == "pic16e";
    program.flash_small = pic18 && dev.memory.program.size <= 0x1_0000 || dev.device.family == "pic16e";
    program.speed = speed;
    // A part of more than 64 KB takes three-byte pointers into program memory; they are tried in two bytes below
    let unoptimised = (optimise && pic18 && !program.flash_small && modules.files.is_empty()).then(|| program.clone());
    let prepare = |program: &mut backend::ir::Program| {
        if optimise {
            backend::opt::optimize(program, true);
            // what the modules name stays, though no C code may read it
            let named = modules_named.iter().cloned().collect();
            backend::opt::drop_unused_data(program, &named);
            if dev.device.family != "dspic33" {
                backend::opt::split_narrow_shifts(program);
                backend::opt::narrow_loop_counters(program);
                backend::opt::narrow_bounded_sums(program);
                backend::opt::index_constants(program);
                backend::opt::narrow_scaled_indexes(program);
            }
            backend::opt::direct_bits(program);
        }
    };
    prepare(&mut program);
    if dump_ir {
        for f in program.funcs.iter().chain(std::iter::once(&program.main)) {
            println!("fn {} params={:?} result={:?}", f.name, f.params, f.result);
            for s in &f.body {
                println!("    {:?}", s.st);
            }
        }
    }
    let mut target = target_of(&dev);
    target.opt = optimise;
    target.soft_stack = stack_size;
    target.linked_modules = !modules.files.is_empty();
    let main_source = std::path::absolute(&file).unwrap_or_else(|_| file.clone()).display().to_string();
    // What the other passes would not see through, last: on the PIC18 a table seek takes the sum of a pointer and an offset
    // itself, once each pointer has its width, and on both 8-bit cores a routine builds its result where it is wanted
    let finish = |program: &mut backend::ir::Program| {
        if optimise && pic18 && program.flash_small {
            backend::opt::fold_seek_sums(program);
        }
        // (a module of assembly may read a variable while a routine is still at work on what goes there)
        if optimise && dev.device.family != "dspic33" && modules.files.is_empty() {
            backend::opt::results_in_place(program);
        }
    };
    // (the program with pointers of one byte starts from the one before that)
    let mut unfinished = program.clone();
    finish(&mut program);
    let mut generated = generate(&program, &target);
    // Two-byte pointers into program memory, when the whole image lies below 64 KB (no address above 0xFFFF is used: the
    // optimiser leaves a program that names one alone). Kept when the image is smaller.
    if let Some(mut alt) = unoptimised
        && generated.errors.is_empty()
        && generated.out.words * 2 <= 0x1_0000
        && !generated.out.text.lines().any(|l| l.trim().to_ascii_uppercase().strip_prefix("ORG ").is_some_and(|a| parse_addr(a).is_none_or(|a| a >= 0x1_0000)))
    {
        alt.flash_small = true;
        prepare(&mut alt);
        let whole = alt.clone();
        finish(&mut alt);
        let g = generate(&alt, &target);
        if g.errors.is_empty() && g.out.words < generated.out.words && g.out.words * 2 <= 0x1_0000 {
            unfinished = whole;
            program = alt;
            generated = g;
        }
    }
    // Pointers of one byte cost the padding that keeps the tables in one page: kept when the image is smaller
    if optimise && pic18 && program.flash_small && generated.errors.is_empty() {
        let mut alt = unfinished;
        if backend::opt::narrow_bytes(&mut alt) {
            finish(&mut alt);
            let g = generate(&alt, &target);
            // CPIC_FORCE_BYTE_PTR (the tests of the page padding): keep them whatever the size
            if g.errors.is_empty() && (g.out.words < generated.out.words || std::env::var_os("CPIC_FORCE_BYTE_PTR").is_some()) {
                program = alt;
                generated = g;
            }
        }
    }
    if !generated.errors.is_empty() {
        for (_, msg) in &generated.errors {
            eprintln!("cpic: error: {msg}");
        }
        return ExitCode::from(1);
    }
    if generated.stack_levels > target.hw_stack {
        return fail(format!(
            "the hardware return stack can need {} levels but the device has {}",
            generated.stack_levels, target.hw_stack
        ));
    }

    // Debug information is always written. The code is the one built above; a second run with line marks says which C
    // line each of its instructions is from. Files are named in full, so that a debugger finds them from any folder;
    // the compiler's own headers (`<...>`) are not files.
    target.debug_files = compiled
        .files
        .iter()
        .map(|(name, _)| if name.starts_with('<') { name.clone() } else { std::path::absolute(name).map_or_else(|_| name.clone(), |p| p.display().to_string()) })
        .collect();
    let marked = generate(&program, &target).out.text;
    if marked.is_empty() {
        eprintln!("cpic: warning: the debugger will show no source lines");
    }
    generated.out.text = backend::lines::transfer(&generated.out.text, &marked);

    let hex = out.unwrap_or_else(|| file.with_extension("hex"));
    if let Some(parent) = hex.parent().filter(|p| !p.as_os_str().is_empty())
        && let Err(e) = std::fs::create_dir_all(parent)
    {
        return fail(format!("cannot make {}: {e}", parent.display()));
    }
    let asm_path = hex.with_extension("S");
    let map_path = hex.with_extension("map");
    // the generated assembly and its object file are named after the output: a module of that name would be overwritten,
    // or its object would take the other's place
    let mut stems: Vec<_> = vec![asm_path.file_stem().map(|s| s.to_os_string())];
    for m in &modules.files {
        let same = std::fs::canonicalize(m).ok().is_some_and(|m| std::fs::canonicalize(&asm_path).ok() == Some(m));
        let stem = m.file_stem().map(|s| s.to_os_string());
        if same || stems.contains(&stem) {
            return fail(format!(
                "{} has the same name as {} or another assembly module: rename it, or choose another output with -o",
                m.display(),
                asm_path.display()
            ));
        }
        stems.push(stem);
    }
    // the assembler is given the marks of the source lines, which it puts in the debug information; the file that is kept
    // is without them. On the PIC18 and PIC16 both have the source's comments; the listing, made from the text without
    // them, places its own
    let uncommented = generated.out.text.clone();
    let sources_c: Vec<String> = target.debug_files.iter().filter(|f| f.ends_with(".c")).cloned().collect();
    if dev.device.family != "dspic33" {
        let mut comments = backend::comments::Comments::new(&commented_source);
        let headed = backend::comments::head(&uncommented, &sources_c, &mut comments);
        generated.out.text = backend::comments::annotate(&headed, &mut comments);
    }
    let clean = backend::lines::strip(&generated.out.text);
    let write_asm = |text: &str| std::fs::write(&asm_path, text).map_err(|e| format!("cannot write {}: {e}", asm_path.display()));
    if let Err(e) = write_asm(&clean) {
        return fail(e);
    }
    if want_report {
        print!("{}", report(&dev, &program, &generated));
    }
    let lst_path = hex.with_extension("lst");
    let dspic = dev.device.family == "dspic33";
    // on the PIC18 and PIC16 the listing is made from the assembly; on the dsPIC33, after the link, from the ELF file
    if !dspic {
        let text = listing_text(&uncommented, &modules, &sources_c);
        if let Err(e) = std::fs::write(&lst_path, text) {
            return fail(format!("cannot write {}: {e}", lst_path.display()));
        }
    }
    if asm_only {
        if listing && dspic {
            return fail("--lst on the dsPIC33 is made from the linked program: it cannot be given with -S");
        }
        eprintln!(
            "cpic: wrote {} ({} words)",
            asm_path.display(),
            generated.out.words
        );
        return ExitCode::SUCCESS;
    }
    if dev.device.family == "dspic33" {
        if !linker_options.is_empty() {
            return fail("-Wl,-p is for the PIC18 and PIC16");
        }
        if builtin {
            return fail("--builtin-assembler is for the PIC18 and PIC16: the dsPIC33 needs XC-DSC");
        }
        for d in &fo.include_dirs[..user_includes] {
            modules.options.push(format!("-I{}", d.display()));
        }
        for (n, v) in &fo.defines {
            modules.options.push(format!("-D{n}={v}"));
        }
        let gcc = match toolchain::resolve_xc_dsc(None) {
            Ok(p) => p,
            Err(e) => return fail(e),
        };
        let pack = match toolchain::resolve_dspic_dfp(dfp.as_deref(), &[], &dev.device.pack, &dev.device.pack_version) {
            Ok(d) => {
                if !d.exact {
                    eprintln!(
                        "cpic: warning: device pack {} {} is not installed; using {} ({})",
                        dev.device.pack,
                        dev.device.pack_version,
                        d.version,
                        d.dir.display()
                    );
                }
                d.dir
            }
            Err(e) => return fail(e),
        };
        if let Err(e) = write_asm(&generated.out.text) {
            return fail(e);
        }
        match backend::driver::run_xc_dsc(&gcc, &dev, &asm_path, &modules, &pack, &hex, &map_path) {
            Ok(run) => {
                for line in run.output.lines().filter(|l| !run.ok || l.contains("error") || l.contains("warning")) {
                    eprintln!("xc-dsc: {line}");
                }
                if !run.ok {
                    return fail(format!("the assembler or linker failed; see {}", asm_path.display()));
                }
            }
            Err(e) => return fail(e),
        }
        describe_variables(&hex.with_extension("elf"), generated.debug.clone(), &main_source);
        if let Err(e) = write_asm(&clean) {
            return fail(e);
        }
        if let Err(e) = backend::driver::run_objdump(&gcc, &pack, &hex.with_extension("elf"), &lst_path) {
            // the program is built: without `--lst`, a listing that cannot be made is not worth failing for
            if listing {
                return fail(e);
            }
            let _ = std::fs::remove_file(&lst_path);
            eprintln!("cpic: warning: no listing: {e}");
        }
        if !save_temps {
            discard_temps(&hex);
        }
        eprintln!(
            "cpic: {} -> {} ({} words)",
            files.iter().map(|f| f.display().to_string()).collect::<Vec<_>>().join(" "),
            hex.display(),
            generated.out.words
        );
        let color = std::io::IsTerminal::is_terminal(&std::io::stderr()) && std::env::var_os("NO_COLOR").is_none();
        eprint!("{}", usage_summary(&dev, &generated, color));
        return ExitCode::SUCCESS;
    }
    if builtin && pic_as.is_some() {
        return fail("--builtin-assembler and --pic-as name two assemblers: give one");
    }
    modules.reserved = if dev.device.family == "pic16e" {
        backend::codegen16::ram_ranges16(&generated.objs, &generated.layout)
    } else {
        ram_ranges(&generated.objs, &generated.layout)
    };
    modules.reserved.extend(program.reserved.iter().copied());
    let pic_as = match choose_assembler(builtin, pic_as) {
        Ok(found) => found,
        Err(e) => return fail(e),
    };
    let Some(pic_as) = pic_as else {
        // as `pic-as`, which writes `NAME.hex` for an output name with another extension or none
        let hex = if hex.extension().is_some_and(|e| e.eq_ignore_ascii_case("hex")) { hex } else { hex.with_extension("hex") };
        let linked = modules
            .files
            .iter()
            .map(|m| cpic::asmpp::module(m, &fo.include_dirs[..user_includes], &fo.defines, &dev))
            .collect::<Result<Vec<_>, _>>();
        let linked = match linked {
            Ok(m) => m,
            Err(e) => return fail(e),
        };
        let warned;
        match backend::hexasm::link(&generated.out.text, &linked, &modules.reserved, &pins, &dev) {
            Ok(program) => {
                warn(&program.warnings, Some(&asm_path));
                // a warning gives a line of the text the assembler was given, which is then kept
                warned = program.warnings.iter().any(|w| w.starts_with("line "));
                if warned
                    && let Err(e) = write_asm(&generated.out.text)
                {
                    return fail(e);
                }
                // the debugger files name the assembly file by its full path, as `pic-as`'s do
                let source = std::path::absolute(&asm_path).unwrap_or_else(|_| asm_path.clone()).display().to_string();
                let stem = asm_path.file_stem().unwrap_or_default().to_string_lossy();
                let mut elf = backend::hexdebug::elf(&program, &dev, &source);
                if let Err(e) = backend::dwarf::augment(&mut elf, &generated.debug, &main_source) {
                    eprintln!("cpic: warning: the debugger will show no variables: {e}");
                }
                let outputs = [
                    (hex.clone(), program.hex().into_bytes()),
                    (hex.with_extension("elf"), elf),
                    (hex.with_extension("sym"), backend::hexdebug::sym(&program, &source, &format!("{stem}.o")).into_bytes()),
                    (map_path.clone(), backend::hexdebug::map(&program, &dev).into_bytes()),
                ];
                for (path, bytes) in outputs {
                    if let Err(e) = std::fs::write(&path, bytes) {
                        return fail(format!("cannot write {}: {e}", path.display()));
                    }
                }
            }
            Err(errors) => {
                for e in &errors {
                    // an error in the program's own text gives only its line; one in a module names the module
                    if e.starts_with("line ") {
                        eprintln!("cpic: error: {}: {e}", asm_path.display());
                    } else {
                        eprintln!("cpic: error: {e}");
                    }
                }
                // the line numbers are those of the text the assembler was given
                if let Err(e) = write_asm(&generated.out.text) {
                    return fail(e);
                }
                return fail("the built-in assembler failed; --pic-as PATH assembles with MPLAB XC8's pic-as instead");
            }
        }
        if !save_temps {
            discard_temps(&hex);
        }
        eprintln!(
            "cpic: {} -> {} ({} words)",
            files.iter().map(|f| f.display().to_string()).collect::<Vec<_>>().join(" "),
            hex.display(),
            generated.out.words
        );
        let color = std::io::IsTerminal::is_terminal(&std::io::stderr()) && std::env::var_os("NO_COLOR").is_none();
        eprint!("{}", usage_summary(&dev, &generated, color));
        return ExitCode::SUCCESS;
    };
    let pack = match toolchain::resolve_dfp(
        dfp.as_deref(),
        &[],
        &dev.device.pack,
        &dev.device.pack_version,
    ) {
        Ok(d) => {
            if !d.exact {
                eprintln!(
                    "cpic: warning: device pack {} {} is not installed; using {} ({})",
                    dev.device.pack,
                    dev.device.pack_version,
                    d.version,
                    d.dir.display()
                );
            }
            d.dir
        }
        Err(e) => return fail(e),
    };
    for d in &fo.include_dirs[..user_includes] {
        modules.options.push(format!("-I{}", d.display()));
    }
    for (n, v) in &fo.defines {
        modules.options.push(format!("-D{n}={v}"));
    }
    modules.options.append(&mut linker_options);
    if let Err(e) = write_asm(&generated.out.text) {
        return fail(e);
    }
    match run_pic_as_with(&pic_as, &dev, &asm_path, &modules, &pack, &hex, &map_path) {
        Ok(run) => {
            for line in run
                .output
                .lines()
                .filter(|l| !run.ok || l.contains("error") || l.contains("warning"))
            {
                eprintln!("pic-as: {line}");
            }
            if !run.ok {
                return fail(format!(
                    "the assembler or linker failed; see {}",
                    asm_path.display()
                ));
            }
        }
        Err(e) => return fail(e),
    }
    describe_variables(&hex.with_extension("elf"), generated.debug.clone(), &main_source);
    if let Err(e) = write_asm(&clean) {
        return fail(e);
    }
    if !save_temps {
        discard_temps(&hex);
    }
    eprintln!(
        "cpic: {} -> {} ({} words)",
        files
            .iter()
            .map(|f| f.display().to_string())
            .collect::<Vec<_>>()
            .join(" "),
        hex.display(),
        generated.out.words
    );
    let color = std::io::IsTerminal::is_terminal(&std::io::stderr())
        && std::env::var_os("NO_COLOR").is_none();
    eprint!("{}", usage_summary(&dev, &generated, color));
    ExitCode::SUCCESS
}
