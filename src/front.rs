//! The front end as one call: C source in, the back end's `Program` out, diagnostics rendered.

use crate::lower::{Lower, Options};
use crate::parse::parse;
use crate::pp::{Pp, Std};
use backend::diag::{Diagnostics, Render, SourceMap, Span};
use backend::ir::Program;
use std::path::{Path, PathBuf};

pub struct FrontOptions {
    pub std: Std,
    pub include_dirs: Vec<PathBuf>,
    pub defines: Vec<(String, String)>,
    pub unsigned_char: bool,
    pub sfr_fallback: bool,
    /// Bytes of RAM set aside for variable length arrays (used only by a program that has one).
    pub vla_size: u32,
    /// The assembly modules linked with the program: the name and text of each.
    pub asm_modules: Vec<(String, String)>,
}

impl Default for FrontOptions {
    fn default() -> Self {
        FrontOptions {
            std: Std::C11,
            include_dirs: vec![],
            defines: vec![],
            unsigned_char: true,
            sfr_fallback: true,
            vla_size: 256,
            asm_modules: vec![],
        }
    }
}

pub struct Output {
    pub program: Option<Program>,
    /// Every diagnostic, rendered; warnings are here even when there is a program.
    pub report: String,
    pub errors: usize,
    /// The code of every diagnostic, in order (`E-TYPE`, `W-OVERFLOW`, ...).
    pub codes: Vec<&'static str>,
    /// Name and text of every source the C code was read from, in file-number order.
    pub files: Vec<(String, String)>,
}

/// Runs `f` on a thread with a large stack: the front end is recursive, and the caller's stack may be small.
fn on_big_stack<T: Send>(f: impl FnOnce() -> T + Send) -> T {
    std::thread::scope(|s| {
        match std::thread::Builder::new()
            .stack_size(256 << 20)
            .spawn_scoped(s, f)
        {
            Ok(h) => match h.join() {
                Ok(v) => v,
                Err(e) => std::panic::resume_unwind(e),
            },
            Err(e) => panic!("cannot start the compiler thread: {e}"),
        }
    })
}

pub fn compile_file(path: &Path, dev: &devdesc::Device, fo: &FrontOptions) -> Output {
    compile_files(&[path.to_path_buf()], dev, fo)
}

/// Compiles the source files of one program, in the order given.
pub fn compile_files(paths: &[PathBuf], dev: &devdesc::Device, fo: &FrontOptions) -> Output {
    on_big_stack(|| compile_files_inner(paths, dev, fo))
}

/// The macros that name the part's family: `cpic`'s own (`__PIC18__`, `__PIC16__`, `__dsPIC33__`) and, for the PIC18 and
/// PIC16, the architecture macro MPLAB XC8 v4.00 defines (`_PIC18`; `_PIC14E`, or `_PIC14EX` on an enhanced mid-range part
/// with 64 banks, whose SFRs reach 1000h and above: the split XC8 makes, checked part by part with `xc8-cc -E`).
pub fn family_macros(dev: &devdesc::Device) -> &'static [&'static str] {
    match dev.device.family.as_str() {
        "dspic33" => &["__dsPIC33__"],
        "pic16e" if dev.sfr.iter().any(|r| r.addr >= 0x1000) => &["__PIC16__", "_PIC14EX"],
        "pic16e" => &["__PIC16__", "_PIC14E"],
        _ => &["__PIC18__", "_PIC18"],
    }
}

fn compile_files_inner(paths: &[PathBuf], dev: &devdesc::Device, fo: &FrontOptions) -> Output {
    let mut defines = fo.defines.clone();
    let name = dev.device.name.trim_start_matches("PIC").to_string();
    for m in [format!("_{name}"), format!("__{name}")].into_iter().chain(family_macros(dev).iter().map(|m| m.to_string())) {
        defines.push((m, "1".into()));
    }
    // XC8's name for the bytes of data EEPROM
    if dev.device.family != "dspic33" {
        defines.push(("_EEPROMSIZE".into(), dev.memory.eeprom.size.to_string()));
    }
    if fo.unsigned_char {
        defines.push(("__CHAR_UNSIGNED__".into(), "1".into()));
    }
    let pre = preprocess(fo, dev, &defines, paths.len(), |pp, i| pp.run_file(&paths[i]));
    finish(pre, dev, fo)
}

/// Compiles source text (the name is only used in messages).
pub fn compile_text(name: &str, text: &str, dev: &devdesc::Device, fo: &FrontOptions) -> Output {
    on_big_stack(|| compile_text_inner(name, text, dev, fo))
}

fn compile_text_inner(name: &str, text: &str, dev: &devdesc::Device, fo: &FrontOptions) -> Output {
    let mut defines = fo.defines.clone();
    if fo.unsigned_char {
        defines.push(("__CHAR_UNSIGNED__".into(), "1".into()));
    }
    let pre = preprocess(fo, dev, &defines, 1, |pp, _| pp.run_text(name, text, PathBuf::new()));
    finish(pre, dev, fo)
}

/// The preprocessed program.
struct Pre {
    /// The tokens of each source file.
    units: Vec<Vec<crate::lex::Token>>,
    sm: SourceMap,
    diags: Diagnostics,
    pragmas: Vec<(Span, String)>,
    /// The number of pragmas up to the end of each file.
    pragma_ends: Vec<usize>,
}

/// Whether the program can have a 64-bit integer: two `long` among the keywords of one declaration (`long long`,
/// `long int long`), or a constant whose type is 64 bits (C99 6.4.4.1: a suffix `ll`, or a value no 32-bit type of its
/// list holds).
fn names_long_long(toks: &[crate::lex::Token]) -> bool {
    use crate::lex::{Number, Tk, parse_number};
    let mut longs = 0;
    toks.iter().any(|t| match t.k {
        Tk::Ident => {
            match t.text.as_str() {
                "long" => longs += 1,
                "int" | "signed" | "unsigned" | "const" | "volatile" | "restrict" | "static" | "extern" | "register"
                | "auto" | "inline" | "typedef" | "_Atomic" | "_Noreturn" | "_Thread_local" => {}
                _ => longs = 0,
            }
            longs >= 2
        }
        Tk::Num => {
            longs = 0;
            matches!(parse_number(&t.text), Ok(Number::Int(i)) if i.longs >= 2
                || i.value > u64::from(u32::MAX)
                || i.decimal && !i.unsigned && i.value > i32::MAX as u64)
        }
        _ => {
            longs = 0;
            false
        }
    })
}

/// Preprocesses the `n` source files, each with macros of its own; `run` reads file `i`. A program that names `float` or
/// `double` or has a floating constant gets the floating-point library in front of its files (they are preprocessed again
/// behind the library's own tokens), and likewise the 64-bit library; other programs do not see them.
fn preprocess(
    fo: &FrontOptions,
    dev: &devdesc::Device,
    defines: &[(String, String)],
    n: usize,
    run: impl Fn(&mut Pp, usize) -> Vec<crate::lex::Token>,
) -> Pre {
    use crate::lex::{Number, Tk, parse_number};
    let device_header = crate::devheader::header(dev);
    let pass = |floats: bool, longs: bool, complexes: bool| {
        let mut all = Pre {
            units: vec![],
            sm: SourceMap::default(),
            diags: Diagnostics::default(),
            pragmas: vec![],
            pragma_ends: vec![],
        };
        for i in 0..n {
            let sm = std::mem::take(&mut all.sm);
            let mut pp = Pp::with_sources(sm, fo.std, fo.include_dirs.clone(), defines);
            pp.device_header.clone_from(&device_header);
            let mut toks = Vec::new();
            // the 64-bit library converts to and from float, so it needs the float library when a program has both
            for (wanted, name, text) in [
                (floats, "<__float.h>", crate::pp::FLOAT_LIB),
                (longs, "<__ll.h>", crate::pp::LL_LIB),
                (complexes, "<__complex.h>", crate::pp::COMPLEX_LIB),
            ] {
                if wanted {
                    let mut lib = pp.run_text(name, text, PathBuf::new());
                    lib.pop();
                    toks.extend(lib);
                }
            }
            toks.extend(run(&mut pp, i));
            all.units.push(toks);
            all.sm = std::mem::take(&mut pp.sm);
            all.diags.items.append(&mut pp.diags.items);
            all.pragmas.append(&mut pp.pragmas);
            all.pragma_ends.push(all.pragmas.len());
        }
        all
    };
    let plain = pass(false, false, false);
    let floats = plain.units.iter().flatten().any(|t| match t.k {
        Tk::Ident => t.text == "float" || t.text == "double",
        Tk::Num => matches!(parse_number(&t.text), Ok(Number::Float(..))),
        _ => false,
    });
    let longs = plain.units.iter().any(|u| names_long_long(u));
    let complexes = plain
        .units
        .iter()
        .flatten()
        .any(|t| t.k == Tk::Ident && matches!(t.text.as_str(), "_Complex" | "__builtin_complex"));
    // the complex library is written with `float`
    let floats = floats || complexes;
    if (floats || longs) && !plain.diags.has_errors() {
        pass(floats, longs, complexes)
    } else {
        plain
    }
}

fn finish(pre: Pre, dev: &devdesc::Device, fo: &FrontOptions) -> Output {
    let Pre {
        units,
        sm,
        mut diags,
        pragmas,
        pragma_ends,
    } = pre;
    let mut program = None;
    if !diags.has_errors() {
        // every file is parsed, so that a syntax error in one does not hide those of the others
        let parsed: Vec<_> = units.into_iter().map(|u| parse(u, fo.std, &mut diags)).collect();
        if let Some(files) = parsed.into_iter().collect::<Option<Vec<_>>>() {
            let opts = Options {
                std: fo.std,
                unsigned_char: fo.unsigned_char,
                sfr_fallback: fo.sfr_fallback,
                vla_size: fo.vla_size,
            };
            // lowered a second time when the first finds string literals that need a copy in RAM (`va_copy`) or tables of
            // addresses that have to stay there (`ram_tables`)
            let mut va_copy = std::collections::HashSet::new();
            let mut ram_tables = false;
            let said = diags.items.len();
            loop {
                let mut lower = Lower::new(dev, &opts, &mut diags);
                lower.pragmas = pragmas.clone();
                lower.asm_modules = fo.asm_modules.clone();
                lower.pragma_ends = pragma_ends.clone();
                lower.va_copy = va_copy.clone();
                lower.ram_tables = ram_tables;
                // the headers built into the compiler are named `<...>`
                lower.builtin_files = sm
                    .names()
                    .enumerate()
                    .filter(|(_, n)| n.starts_with('<'))
                    .map(|(i, _)| i as u32)
                    .collect();
                for items in &files {
                    lower.begin_unit();
                    lower.run(items);
                    lower.end_unit();
                }
                let mut wanted = std::collections::HashSet::new();
                let to_ram = lower.tables_wanted_in_ram();
                program = lower.finish(&dev.device.name, &mut wanted);
                if wanted.is_subset(&va_copy) && !to_ram {
                    break;
                }
                ram_tables |= to_ram;
                va_copy.extend(wanted);
                diags.items.truncate(said);
            }
        }
    }
    let mut report = String::new();
    for d in &diags.items {
        report.push_str(&Render(d, &sm).to_string());
        report.push('\n');
    }
    let errors = diags.error_count();
    if errors > 0 {
        program = None;
    }
    let codes = diags.codes();
    let files = sm.names().zip(sm.texts()).map(|(n, t)| (n.to_string(), t.to_string())).collect();
    Output {
        files,
        program,
        report,
        errors,
        codes,
    }
}
