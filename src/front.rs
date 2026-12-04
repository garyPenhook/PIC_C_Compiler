//! The front end as one call: C source in, the back end's `Program` out, diagnostics rendered.

use crate::lower::{Lower, Options};
use crate::parse::parse;
use crate::pp::{Pp, Std};
use backend::diag::Render;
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
    on_big_stack(|| compile_file_inner(path, dev, fo))
}

fn compile_file_inner(path: &Path, dev: &devdesc::Device, fo: &FrontOptions) -> Output {
    let mut defines = fo.defines.clone();
    let name = dev.device.name.trim_start_matches("PIC").to_string();
    for m in [
        format!("_{name}"),
        format!("__{name}"),
        "__PIC18__".to_string(),
    ] {
        defines.push((m, "1".into()));
    }
    if fo.unsigned_char {
        defines.push(("__CHAR_UNSIGNED__".into(), "1".into()));
    }
    let (toks, sm, diags, pragmas) = preprocess(fo, &defines, |pp| pp.run_file(path));
    finish(toks, dev, fo, sm, diags, pragmas)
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
    let (toks, sm, diags, pragmas) =
        preprocess(fo, &defines, |pp| pp.run_text(name, text, PathBuf::new()));
    finish(toks, dev, fo, sm, diags, pragmas)
}

type Pre = (
    Vec<crate::lex::Token>,
    backend::diag::SourceMap,
    backend::diag::Diagnostics,
    Vec<(backend::diag::Span, String)>,
);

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

/// Preprocesses the program. A program that names `float` or `double` or has a floating constant gets the floating-point
/// library in front of it (the source is preprocessed again behind the library's own tokens); other programs do not see it.
fn preprocess(
    fo: &FrontOptions,
    defines: &[(String, String)],
    run: impl Fn(&mut Pp) -> Vec<crate::lex::Token>,
) -> Pre {
    use crate::lex::{Number, Tk, parse_number};
    let mut pp = Pp::new(fo.std, fo.include_dirs.clone(), defines);
    let mut toks = run(&mut pp);
    let floats = toks.iter().any(|t| match t.k {
        Tk::Ident => t.text == "float" || t.text == "double",
        Tk::Num => matches!(parse_number(&t.text), Ok(Number::Float(..))),
        _ => false,
    });
    let longs = names_long_long(&toks);
    if (floats || longs) && !pp.diags.has_errors() {
        let mut pp2 = Pp::new(fo.std, fo.include_dirs.clone(), defines);
        let mut lib = Vec::new();
        if floats || longs {
            // the 64-bit library converts to and from float, so it needs the float library when a program has both
            if floats {
                let mut f = pp2.run_text("<__float.h>", crate::pp::FLOAT_LIB, PathBuf::new());
                f.pop();
                lib.extend(f);
            }
            if longs {
                let mut l = pp2.run_text("<__ll.h>", crate::pp::LL_LIB, PathBuf::new());
                l.pop();
                lib.extend(l);
            }
        }
        lib.extend(run(&mut pp2));
        toks = lib;
        pp = pp2;
    }
    let sm = std::mem::take(&mut pp.sm);
    let diags = std::mem::take(&mut pp.diags);
    let pragmas = std::mem::take(&mut pp.pragmas);
    (toks, sm, diags, pragmas)
}

fn finish(
    toks: Vec<crate::lex::Token>,
    dev: &devdesc::Device,
    fo: &FrontOptions,
    sm: backend::diag::SourceMap,
    mut diags: backend::diag::Diagnostics,
    pragmas: Vec<(backend::diag::Span, String)>,
) -> Output {
    let mut program = None;
    if !diags.has_errors()
        && let Some(items) = parse(toks, &mut diags)
    {
        let opts = Options {
            std: fo.std,
            unsigned_char: fo.unsigned_char,
            sfr_fallback: fo.sfr_fallback,
            vla_size: fo.vla_size,
        };
        let mut lower = Lower::new(dev, &opts, &mut diags);
        lower.pragmas = pragmas;
        lower.run(&items);
        program = lower.finish(&dev.device.name);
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
