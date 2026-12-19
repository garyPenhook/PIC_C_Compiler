//! The preprocessor (translation phase 4, C99 6.10): directives, conditional inclusion, `#include`,
//! object-like and function-like macros with `#`, `##`, `__VA_ARGS__` and the GNU `, ## __VA_ARGS__` elision.
//! Expansion uses hide sets, so a macro is never re-expanded inside its own expansion.

use crate::lex::{Hide, Tk, Token, body_of, char_value, lex, unescape};
use backend::diag::{Diagnostics, SourceMap, Span};
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::rc::Rc;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Std {
    C99,
    C11,
    C23,
}

#[derive(Clone)]
struct Macro {
    /// `None` for an object-like macro.
    params: Option<Vec<String>>,
    variadic: bool,
    body: Vec<Token>,
    builtin: Option<Builtin>,
}

#[derive(Clone, Copy, PartialEq)]
enum Builtin {
    Line,
    File,
    Counter,
}

/// What an `#embed` or `__has_embed` asks for.
struct Embed {
    name: String,
    angle: bool,
    limit: Option<u64>,
    prefix: Option<Vec<Token>>,
    suffix: Option<Vec<Token>>,
    if_empty: Option<Vec<Token>>,
}

struct FileState {
    toks: Vec<Token>,
    pos: usize,
    /// `#if` nesting depth when the file was entered, to catch an unterminated conditional.
    cond_base: usize,
    dir: PathBuf,
}

struct Cond {
    /// The group being read now is included.
    active: bool,
    /// An earlier group of this `#if` chain was included.
    taken: bool,
    /// Everything outside this `#if` is included.
    parent: bool,
    seen_else: bool,
}

/// Headers that ship inside the compiler: name and text.
/// The floating-point library, put in front of a program that uses floating point.
pub const FLOAT_LIB: &str = include_str!("../include/__float.h");
/// The 64-bit integer library, put in front of a program that has `long long` in it.
pub const LL_LIB: &str = include_str!("../include/__ll.h");
/// The arithmetic of `_Complex`, put in front of a program that has it.
pub const COMPLEX_LIB: &str = include_str!("../include/__complex.h");

/// The text of a header the compiler carries, as a `#line` names it: `<stdio.h>`.
pub fn builtin_header(name: &str) -> Option<&'static str> {
    let name = name.strip_prefix('<')?.strip_suffix('>')?;
    BUILTIN_HEADERS.iter().find(|(n, _)| *n == name).map(|(_, text)| *text)
}

const BUILTIN_HEADERS: &[(&str, &str)] = &[
    ("stdint.h", include_str!("../include/stdint.h")),
    ("inttypes.h", include_str!("../include/inttypes.h")),
    ("locale.h", include_str!("../include/locale.h")),
    ("tgmath.h", include_str!("../include/tgmath.h")),
    ("complex.h", include_str!("../include/complex.h")),
    ("__strtoll.h", include_str!("../include/__strtoll.h")),
    ("__eeprom.h", include_str!("../include/__eeprom.h")),
    ("stdbool.h", include_str!("../include/stdbool.h")),
    ("stddef.h", include_str!("../include/stddef.h")),
    ("limits.h", include_str!("../include/limits.h")),
    ("float.h", include_str!("../include/float.h")),
    ("stdarg.h", include_str!("../include/stdarg.h")),
    ("stdalign.h", include_str!("../include/stdalign.h")),
    ("stdbit.h", include_str!("../include/stdbit.h")),
    ("stdckdint.h", include_str!("../include/stdckdint.h")),
    ("uchar.h", include_str!("../include/uchar.h")),
    ("stdnoreturn.h", include_str!("../include/stdnoreturn.h")),
    ("iso646.h", include_str!("../include/iso646.h")),
    ("cpic.h", include_str!("../include/cpic.h")),
    ("xc.h", include_str!("../include/xc.h")),
    ("cpic_eeprom.h", include_str!("../include/cpic_eeprom.h")),
    ("string.h", include_str!("../include/string.h")),
    ("ctype.h", include_str!("../include/ctype.h")),
    ("stdlib.h", include_str!("../include/stdlib.h")),
    ("stdio.h", include_str!("../include/stdio.h")),
    ("math.h", include_str!("../include/math.h")),
    ("errno.h", include_str!("../include/errno.h")),
    ("assert.h", include_str!("../include/assert.h")),
    ("fenv.h", include_str!("../include/fenv.h")),
    ("setjmp.h", include_str!("../include/setjmp.h")),
    ("signal.h", include_str!("../include/signal.h")),
    ("__wint.h", include_str!("../include/__wint.h")),
    ("wctype.h", include_str!("../include/wctype.h")),
    ("time.h", include_str!("../include/time.h")),
    ("wchar.h", include_str!("../include/wchar.h")),
];

/// The last second `__DATE__` can write in four digits: 9999-12-31 23:59:59 UTC.
const LAST_DATE: i64 = 253_402_300_799;

/// `__DATE__` and `__TIME__` (C99 6.10.8): the moment of translation as `"Mmm dd yyyy"` (a day below 10 padded with a
/// space) and `"hh:mm:ss"`, in UTC. `SOURCE_DATE_EPOCH` (seconds since 1970), when set, is that moment, so that a build can
/// be repeated byte for byte; a value that is not a number of seconds from 0 to the end of the year 9999 is an error, as the
/// variable's specification asks, rather than a build that silently is not repeatable.
fn translation_time(epoch: Option<String>) -> Result<(String, String), String> {
    let secs = match epoch {
        Some(v) => match v.trim().parse::<i64>() {
            Ok(s) if (0..=LAST_DATE).contains(&s) => s,
            _ => {
                return Err(format!(
                    "SOURCE_DATE_EPOCH is '{v}', which is not a number of seconds from 0 to {LAST_DATE}"
                ));
            }
        },
        None => std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_secs() as i64)
            .min(LAST_DATE),
    };
    Ok(date_time(secs))
}

/// The two strings for `secs` seconds after 1970-01-01 00:00:00 UTC (the civil calendar, proleptic Gregorian).
fn date_time(secs: i64) -> (String, String) {
    const MONTHS: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    let (days, s) = (secs.div_euclid(86400), secs.rem_euclid(86400));
    // days to year, month, day, counting years from March so that the leap day ends one
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    (
        format!("\"{} {d:2} {y}\"", MONTHS[(m - 1) as usize]),
        format!("\"{:02}:{:02}:{:02}\"", s / 3600, s / 60 % 60, s % 60),
    )
}

pub struct Pp {
    pub sm: SourceMap,
    pub diags: Diagnostics,
    /// `#pragma` lines (and `_Pragma` strings), in order, without the word `pragma`.
    pub pragmas: Vec<(Span, String)>,
    macros: HashMap<String, Macro>,
    /// What `#pragma push_macro` saved, per name; `None` where the name was not a macro.
    saved_macros: HashMap<String, Vec<Option<Macro>>>,
    files: Vec<FileState>,
    conds: Vec<Cond>,
    pending: VecDeque<Token>,
    /// Nonzero while a token list is being expanded on its own (a macro argument, a `#if` line).
    sub: u32,
    include_dirs: Vec<PathBuf>,
    /// The text of `<cpic_device.h>`, written for the part being compiled for.
    pub device_header: String,
    /// The files are assembly: `;` starts a comment.
    asm: bool,
    /// Headers given as text, found by name before any on disk.
    pub given_headers: Vec<(&'static str, String)>,
    once: HashSet<PathBuf>,
    /// For each file, its `#line` directives: from which line of the text they count, what is added to the line number, and
    /// the name given, if one was.
    presumed: HashMap<u32, Vec<(u32, i64, Option<String>)>>,
    counter: u32,
    depth: u32,
    /// `true` is 1 in `#if` (C23 6.10.2).
    c23: bool,
}

impl Pp {
    pub fn new(std: Std, include_dirs: Vec<PathBuf>, defines: &[(String, String)]) -> Pp {
        Pp::with_sources(SourceMap::default(), std, include_dirs, defines)
    }

    /// A preprocessor that adds its files to `sm`, so that places in several source files can be told apart.
    pub fn with_sources(
        sm: SourceMap,
        std: Std,
        include_dirs: Vec<PathBuf>,
        defines: &[(String, String)],
    ) -> Pp {
        let mut pp = Pp {
            sm,
            diags: Diagnostics::default(),
            pragmas: Vec::new(),
            macros: HashMap::new(),
            saved_macros: HashMap::new(),
            files: Vec::new(),
            conds: Vec::new(),
            pending: VecDeque::new(),
            sub: 0,
            include_dirs,
            device_header: String::new(),
            given_headers: Vec::new(),
            asm: false,
            once: HashSet::new(),
            presumed: HashMap::new(),
            counter: 0,
            depth: 0,
            c23: std == Std::C23,
        };
        pp.define_text("__STDC__", "1");
        pp.define_text(
            "__STDC_VERSION__",
            match std {
                Std::C99 => "199901L",
                Std::C11 => "201112L",
                Std::C23 => "202311L",
            },
        );
        pp.define_text("__STDC_HOSTED__", "0");
        let (date, time) = translation_time(std::env::var("SOURCE_DATE_EPOCH").ok()).unwrap_or_else(|msg| {
            // the source files of a program share the source map: the first one reports it
            if !pp.sm.names().any(|n| n == "<environment>") {
                let file = pp.sm.add("<environment>".into(), String::new());
                pp.diags.error("E-PP", Span { file, line: 1, col: 1 }, msg);
            }
            date_time(0)
        });
        pp.define_text("__DATE__", &date);
        pp.define_text("__TIME__", &time);
        pp.define_text("__CPIC__", "1");
        pp.define_text("__SIZEOF_INT__", "2");
        pp.define_text("__SIZEOF_LONG__", "4");
        pp.define_text("__SIZEOF_SHORT__", "2");
        if std != Std::C99 {
            for m in [
                "__STDC_NO_ATOMICS__",
                "__STDC_NO_THREADS__",
                "__STDC_NO_VLA__",
                "__STDC_UTF_16__",
                "__STDC_UTF_32__",
            ] {
                pp.define_text(m, "1");
            }
        }
        if std == Std::C23 {
            pp.define_text("__STDC_EMBED_NOT_FOUND__", "0");
            pp.define_text("__STDC_EMBED_FOUND__", "1");
            pp.define_text("__STDC_EMBED_EMPTY__", "2");
        }
        for (name, builtin) in [
            ("__LINE__", Builtin::Line),
            ("__FILE__", Builtin::File),
            ("__COUNTER__", Builtin::Counter),
        ] {
            pp.macros.insert(
                name.into(),
                Macro {
                    params: None,
                    variadic: false,
                    body: vec![],
                    builtin: Some(builtin),
                },
            );
        }
        for (n, v) in defines {
            pp.define_text(n, v);
        }
        pp
    }

    /// Reads what follows as the preprocessor of an assembler does: comments are taken out of each included file before
    /// it is read, and `__CPIC__` is not defined.
    pub fn assembly(&mut self) {
        self.asm = true;
        self.macros.remove("__CPIC__");
    }

    /// `#define name text` as if written in the source.
    pub fn define_text(&mut self, name: &str, text: &str) {
        let file = self.sm.add("<command line>".into(), String::new());
        let toks = lex(text, file, &mut self.diags);
        let body = toks.into_iter().map(|mut t| {
            t.bol = false;
            t
        });
        let mut body: Vec<Token> = body.collect();
        if let Some(f) = body.first_mut() {
            f.ws = false;
        }
        self.macros.insert(
            name.into(),
            Macro {
                params: None,
                variadic: false,
                body,
                builtin: None,
            },
        );
    }

    /// Reads and preprocesses `path`; the returned tokens end with one `Eof`.
    pub fn run_file(&mut self, path: &Path) -> Vec<Token> {
        match std::fs::read_to_string(path) {
            Ok(text) => self.run_text(
                &path.display().to_string(),
                &text,
                path.parent().unwrap_or(Path::new("")).to_path_buf(),
            ),
            Err(e) => {
                self.diags.error(
                    "E-PP",
                    Span::default(),
                    format!("cannot read {}: {e}", path.display()),
                );
                vec![Token::new(Tk::Eof, "", Span::default())]
            }
        }
    }

    pub fn run_text(&mut self, name: &str, text: &str, dir: PathBuf) -> Vec<Token> {
        let file = self.sm.add(name.into(), text.to_string());
        let toks = lex(text, file, &mut self.diags);
        self.files.push(FileState {
            toks,
            pos: 0,
            cond_base: 0,
            dir,
        });
        let mut out = Vec::new();
        loop {
            let t = self.next_expanded();
            let end = t.k == Tk::Eof;
            out.push(t);
            if end {
                break;
            }
        }
        out
    }

    // ---- the raw token stream: directives and skipped groups are handled here ----------------

    /// A name that `#ifdef` and `defined` find: a macro, or under C23 one of the operators `__has_include` and
    /// `__has_c_attribute` (6.10.1).
    fn is_defined(&self, name: &str) -> bool {
        self.macros.contains_key(name) || (self.c23 && matches!(name, "__has_include" | "__has_c_attribute" | "__has_embed"))
    }

    fn skipping(&self) -> bool {
        self.conds.last().is_some_and(|c| !c.active)
    }

    fn eof(&self) -> Token {
        let span = self
            .files
            .last()
            .and_then(|f| f.toks.last())
            .map(|t| t.span)
            .unwrap_or_default();
        Token::new(Tk::Eof, "", span)
    }

    fn raw_next(&mut self) -> Token {
        if self.sub > 0 {
            return self.eof();
        }
        loop {
            let Some(f) = self.files.last_mut() else {
                return self.eof();
            };
            if f.pos >= f.toks.len() {
                let base = f.cond_base;
                let span = f.toks.last().map(|t| t.span).unwrap_or_default();
                self.files.pop();
                if self.conds.len() > base {
                    self.diags
                        .error("E-PP", span, "unterminated conditional directive");
                    self.conds.truncate(base);
                }
                if self.files.is_empty() {
                    return Token::new(Tk::Eof, "", span);
                }
                continue;
            }
            let t = f.toks[f.pos].clone();
            f.pos += 1;
            if t.bol && t.is("#") {
                let line = self.take_line();
                self.directive(t, line);
                continue;
            }
            if self.skipping() {
                continue;
            }
            if t.k == Tk::Num && !self.c23 && t.text.contains('\'') {
                self.diags.error("E-LEX", t.span, format!("'{}': digit separators are C23 (-std=c23)", t.text));
            }
            if t.k == Tk::Other && (t.text == "\"" || t.text == "'") {
                // an unmatched quote in text that is compiled (in a skipped group it is harmless)
                self.diags.error(
                    "E-LEX",
                    t.span,
                    if t.text == "\"" {
                        "missing terminating \" character"
                    } else {
                        "missing terminating ' character"
                    },
                );
            }
            return t;
        }
    }

    /// The rest of the directive line: tokens up to the next one that begins a line.
    fn take_line(&mut self) -> Vec<Token> {
        let f = self.files.last_mut().unwrap();
        let mut line = Vec::new();
        while f.pos < f.toks.len() && !f.toks[f.pos].bol {
            line.push(f.toks[f.pos].clone());
            f.pos += 1;
        }
        line
    }

    fn directive(&mut self, hash: Token, line: Vec<Token>) {
        let Some(name) = line.first() else { return };
        if name.k != Tk::Ident {
            if !self.skipping() {
                self.diags
                    .error("E-PP", name.span, "invalid preprocessing directive");
            }
            return;
        }
        let rest = &line[1..];
        let span = name.span;
        match name.text.as_str() {
            "if" => {
                let parent = !self.skipping();
                let v = parent && self.eval_if(rest, span);
                self.conds.push(Cond {
                    active: parent && v,
                    taken: parent && v,
                    parent,
                    seen_else: false,
                });
            }
            "ifdef" | "ifndef" => {
                let parent = !self.skipping();
                let mut v = false;
                if parent {
                    match rest.first() {
                        Some(t) if t.k == Tk::Ident => {
                            v = self.is_defined(&t.text) == (name.text == "ifdef")
                        }
                        _ => self.diags.error(
                            "E-PP",
                            span,
                            format!("#{} needs a macro name", name.text),
                        ),
                    }
                }
                self.conds.push(Cond {
                    active: parent && v,
                    taken: parent && v,
                    parent,
                    seen_else: false,
                });
            }
            // `#elifdef` and `#elifndef` are C23's, honoured under C99 and C11 too: ignored in a skipped group, one would
            // leave the wrong group compiled without a word
            d @ ("elif" | "elifdef" | "elifndef") => {
                let Some(c) = self.conds.last() else {
                    return self.diags.error("E-PP", span, format!("#{d} without #if"));
                };
                if c.seen_else {
                    return self.diags.error("E-PP", span, format!("#{d} after #else"));
                }
                let (parent, taken) = (c.parent, c.taken);
                let v = parent
                    && !taken
                    && match (d, rest.first()) {
                        ("elif", _) => self.eval_if(rest, span),
                        (_, Some(t)) if t.k == Tk::Ident => self.is_defined(&t.text) == (d == "elifdef"),
                        _ => {
                            self.diags.error("E-PP", span, format!("#{d} needs a macro name"));
                            false
                        }
                    };
                let c = self.conds.last_mut().unwrap();
                c.active = v;
                c.taken |= v;
            }
            "else" => {
                let Some(c) = self.conds.last_mut() else {
                    return self.diags.error("E-PP", span, "#else without #if");
                };
                if c.seen_else {
                    return self.diags.error("E-PP", span, "#else after #else");
                }
                c.seen_else = true;
                c.active = c.parent && !c.taken;
                c.taken = true;
            }
            "endif" => {
                let base = self.files.last().map_or(0, |f| f.cond_base);
                if self.conds.len() <= base {
                    return self.diags.error("E-PP", span, "#endif without #if");
                }
                self.conds.pop();
            }
            _ if self.skipping() => {}
            "define" => self.do_define(rest, span),
            "undef" => match rest.first() {
                Some(t) if t.k == Tk::Ident => {
                    self.macros.remove(&t.text);
                }
                _ => self.diags.error("E-PP", span, "#undef needs a macro name"),
            },
            "include" => self.do_include(rest, span),
            "embed" if self.c23 => self.do_embed(rest, span),
            "error" => {
                let text = join(rest);
                self.diags
                    .error("E-PP-ERROR", hash.span, format!("#error {text}"));
            }
            "warning" => {
                let text = join(rest);
                self.diags
                    .warn("W-PP-WARNING", hash.span, format!("#warning {text}"));
            }
            "pragma" => {
                self.pragma(hash.span, join(rest));
            }
            "line" => self.do_line(rest, span),
            "ident" | "sccs" => {}
            other => self.diags.error(
                "E-PP",
                span,
                format!("invalid preprocessing directive #{other}"),
            ),
        }
    }

    /// `#line N ["file"]` (C99 6.10.4): what `__LINE__` and `__FILE__` say from the next line on. Diagnostics keep the place
    /// in the file as it is.
    fn do_line(&mut self, rest: &[Token], span: Span) {
        let last = rest.last();
        let next = last.map_or(span.line, |t| t.eol.max(t.span.line)) + 1;
        let toks = self.expand_tokens(rest.to_vec());
        let number = toks.first().filter(|t| t.k == Tk::Num && t.text.bytes().all(|b| b.is_ascii_digit()));
        let n = number.and_then(|t| t.text.parse::<u32>().ok()).filter(|n| (1..=0x7FFF_FFFF).contains(n));
        let name = match toks.get(1) {
            None => Some(None),
            Some(t) if t.k == Tk::Str && t.text.starts_with('"') && toks.len() == 2 => Some(Some(body_of(&t.text).to_string())),
            _ => None,
        };
        let (Some(n), Some(name)) = (n, name) else {
            return self.diags.error("E-PP", span, "#line needs a line number from 1 to 2147483647 and, if wanted, a \"file\"");
        };
        let known = self.presumed.entry(span.file).or_default();
        // without a name the one given before stays
        let name = name.or_else(|| known.last().and_then(|l| l.2.clone()));
        known.push((next, i64::from(n) - i64::from(next), name));
    }

    /// The line number and file name `__LINE__` and `__FILE__` give at `span`. The name is as written between quotes.
    fn presumed_place(&self, span: Span) -> (i64, String) {
        let set = self.presumed.get(&span.file).and_then(|l| l.iter().rev().find(|l| l.0 <= span.line));
        let line = i64::from(span.line) + set.map_or(0, |l| l.1);
        let name = set.and_then(|l| l.2.clone()).unwrap_or_else(|| {
            self.sm.name(span.file).replace('\\', "\\\\").replace('"', "\\\"")
        });
        (line, name)
    }

    fn current_path(&self) -> Option<PathBuf> {
        let f = self.files.last()?;
        let file = f.toks.first()?.span.file;
        std::fs::canonicalize(self.sm.name(file)).ok()
    }

    fn do_define(&mut self, rest: &[Token], span: Span) {
        let Some(name) = rest.first().filter(|t| t.k == Tk::Ident) else {
            return self.diags.error("E-PP", span, "#define needs a macro name");
        };
        if name.text == "defined"
            || name.text == "__VA_ARGS__"
            || (self.c23 && matches!(name.text.as_str(), "__VA_OPT__" | "__has_include" | "__has_c_attribute" | "__has_embed"))
        {
            return self.diags.error(
                "E-PP",
                name.span,
                format!("'{}' cannot be used as a macro name", name.text),
            );
        }
        let mut i = 1;
        let mut params = None;
        let mut variadic = false;
        if rest.get(1).is_some_and(|t| t.is("(") && !t.ws) {
            i = 2;
            let mut ps: Vec<String> = Vec::new();
            loop {
                let Some(t) = rest.get(i) else {
                    return self
                        .diags
                        .error("E-PP", span, "missing ) in the macro parameter list");
                };
                i += 1;
                if t.is(")") && ps.is_empty() {
                    break;
                }
                if t.is("...") {
                    variadic = true;
                    ps.push("__VA_ARGS__".into());
                    if !rest.get(i).is_some_and(|t| t.is(")")) {
                        return self
                            .diags
                            .error("E-PP", t.span, "... must end the parameter list");
                    }
                    i += 1;
                    break;
                }
                if t.k != Tk::Ident {
                    return self
                        .diags
                        .error("E-PP", t.span, "expected a parameter name");
                }
                if ps.contains(&t.text) {
                    return self.diags.error(
                        "E-PP",
                        t.span,
                        format!("duplicate macro parameter '{}'", t.text),
                    );
                }
                ps.push(t.text.clone());
                match rest.get(i) {
                    Some(t) if t.is(",") => i += 1,
                    Some(t) if t.is(")") => {
                        i += 1;
                        break;
                    }
                    // GNU named variadic: `args...`
                    Some(t) if t.is("...") => {
                        variadic = true;
                        i += 1;
                        if !rest.get(i).is_some_and(|t| t.is(")")) {
                            return self.diags.error(
                                "E-PP",
                                t.span,
                                "... must end the parameter list",
                            );
                        }
                        i += 1;
                        break;
                    }
                    _ => {
                        return self.diags.error(
                            "E-PP",
                            t.span,
                            "expected , or ) in the macro parameter list",
                        );
                    }
                }
            }
            params = Some(ps);
        }
        let mut body: Vec<Token> = rest[i..].to_vec();
        if let Some(f) = body.first_mut() {
            f.ws = false;
        }
        if self.c23
            && let Err(m) = check_va_opt(&body, variadic)
        {
            return self.diags.error("E-PP", span, m);
        }
        if body.first().is_some_and(|t| t.is("##")) || body.last().is_some_and(|t| t.is("##")) {
            return self.diags.error(
                "E-PP",
                span,
                "'##' cannot appear at either end of a macro expansion",
            );
        }
        if let Some(ps) = &params {
            for (k, t) in body.iter().enumerate() {
                if t.is("#")
                    && !body
                        .get(k + 1)
                        .is_some_and(|n| n.k == Tk::Ident && (ps.contains(&n.text) || (self.c23 && variadic && n.text == "__VA_OPT__")))
                {
                    return self.diags.error(
                        "E-PP",
                        t.span,
                        "'#' is not followed by a macro parameter",
                    );
                }
            }
        }
        let new = Macro {
            params,
            variadic,
            body,
            builtin: None,
        };
        if let Some(old) = self.macros.get(&name.text)
            && (old.builtin.is_some() || !same_macro(old, &new))
        {
            self.diags.warn(
                "W-PP-REDEF",
                name.span,
                format!("'{}' redefined", name.text),
            );
        }
        self.macros.insert(name.text.clone(), new);
    }

    /// The bytes of a resource for `#embed`: a file next to the including file or in the `-I` folders, cut to the `limit`.
    fn embed_bytes(&self, e: &Embed) -> Option<Vec<u8>> {
        let mut bytes = self
            .given_headers
            .iter()
            .find(|(n, _)| *n == e.name)
            .map(|(_, text)| text.clone().into_bytes())
            .or_else(|| self.include_candidates(&e.name, e.angle).iter().find_map(|c| std::fs::read(c).ok()))?;
        if let Some(n) = e.limit {
            bytes.truncate(usize::try_from(n).unwrap_or(usize::MAX));
        }
        Some(bytes)
    }

    /// The operand of `#embed` or `__has_embed`: the resource name and the parameters `limit`, `prefix`, `suffix` and
    /// `if_empty`, each at most once, also spelled `__limit__` and so on (6.10.3).
    fn parse_embed(&mut self, rest: &[Token], span: Span) -> Result<Embed, String> {
        let toks = if rest.first().is_some_and(|t| t.k == Tk::Str || t.is("<")) {
            rest.to_vec()
        } else {
            self.expand_tokens(rest.to_vec())
        };
        let (name, angle, mut i) = match toks.first() {
            Some(t) if t.k == Tk::Str => (body_of(&t.text).to_string(), false, 1),
            Some(t) if t.is("<") => {
                let end = toks.iter().position(|t| t.is(">")).ok_or("missing > in #embed")?;
                (toks[1..end].iter().map(|t| t.text.as_str()).collect::<String>(), true, end + 1)
            }
            _ => return Err("#embed expects \"file\" or <file>".into()),
        };
        let mut e = Embed { name, angle, limit: None, prefix: None, suffix: None, if_empty: None };
        while i < toks.len() {
            let t = &toks[i];
            if t.k != Tk::Ident {
                return Err(format!("unexpected '{}' in #embed", t.text));
            }
            if toks.get(i + 1).is_some_and(|n| n.is("::") || n.is(":")) {
                return Err(format!("unsupported embed parameter '{}::'", t.text));
            }
            if !toks.get(i + 1).is_some_and(|n| n.is("(")) {
                return Err(format!("embed parameter '{}' needs (...)", t.text));
            }
            let mut depth = 0;
            let mut close = None;
            for (j, u) in toks.iter().enumerate().skip(i + 1) {
                if u.is("(") {
                    depth += 1;
                } else if u.is(")") {
                    depth -= 1;
                    if depth == 0 {
                        close = Some(j);
                        break;
                    }
                }
            }
            let close = close.ok_or("missing ) in #embed")?;
            let inner = toks[i + 2..close].to_vec();
            let word = t.text.strip_prefix("__").and_then(|w| w.strip_suffix("__")).unwrap_or(&t.text);
            let again = || format!("embed parameter '{word}' given twice");
            match word {
                "limit" => {
                    if e.limit.is_some() {
                        return Err(again());
                    }
                    e.limit = Some(self.eval_limit(inner, span)?);
                }
                "prefix" | "suffix" | "if_empty" => {
                    let slot = match word {
                        "prefix" => &mut e.prefix,
                        "suffix" => &mut e.suffix,
                        _ => &mut e.if_empty,
                    };
                    if slot.is_some() {
                        return Err(again());
                    }
                    *slot = Some(inner);
                }
                _ => return Err(format!("unsupported embed parameter '{}'", t.text)),
            }
            i = close + 1;
        }
        Ok(e)
    }

    /// The value of the constant expression in `limit(...)`: not negative.
    fn eval_limit(&mut self, inner: Vec<Token>, span: Span) -> Result<u64, String> {
        let toks = self.expand_tokens(inner);
        if toks.is_empty() {
            return Err("limit needs a value".into());
        }
        let mut ev = IfEval { toks: &toks, pos: 0, errors: Vec::new(), span, live: true, depth: 0 };
        let v = ev.expr();
        if ev.pos < toks.len() && ev.errors.is_empty() {
            ev.errors.push(format!("unexpected '{}' in limit", toks[ev.pos].text));
        }
        if let Some(m) = ev.errors.into_iter().next() {
            return Err(m);
        }
        if v.0 < 0 && !v.1 {
            return Err("limit is negative".into());
        }
        Ok(v.0 as u64)
    }

    /// `#embed`: the bytes of the resource as a list of integer constants, put where the directive was (6.10.3).
    fn do_embed(&mut self, rest: &[Token], span: Span) {
        let e = match self.parse_embed(rest, span) {
            Ok(e) => e,
            Err(m) => return self.diags.error("E-PP", span, m),
        };
        let Some(bytes) = self.embed_bytes(&e) else {
            let d = self.diags.error_with("E-PP-INCLUDE", span, format!("cannot find the resource '{}'", e.name));
            d.help("add the folder that holds it with -I");
            return;
        };
        let mut out: Vec<Token> = Vec::new();
        if bytes.is_empty() {
            out.extend(e.if_empty.unwrap_or_default());
        } else {
            out.extend(e.prefix.unwrap_or_default());
            for (k, b) in bytes.iter().enumerate() {
                if k > 0 {
                    out.push(Token::new(Tk::Punct, ",", span));
                }
                out.push(Token::new(Tk::Num, b.to_string(), span));
            }
            out.extend(e.suffix.unwrap_or_default());
        }
        for t in &mut out {
            t.bol = false;
            t.span = span;
        }
        let f = self.files.last_mut().unwrap();
        f.toks.splice(f.pos..f.pos, out);
    }

    /// The name in an `#include` (or `__has_include`) operand, and whether it was given as `<name>`.
    fn include_name(&mut self, rest: &[Token]) -> Result<(String, bool), &'static str> {
        let mut toks = rest.to_vec();
        if !(toks.first().is_some_and(|t| t.k == Tk::Str)
            || toks.first().is_some_and(|t| t.is("<")))
        {
            toks = self.expand_tokens(toks);
        }
        match toks.first() {
            Some(t) if t.k == Tk::Str => Ok((body_of(&t.text).to_string(), false)),
            Some(t) if t.is("<") => {
                let Some(end) = toks.iter().position(|t| t.is(">")) else {
                    return Err("missing > in #include");
                };
                Ok((toks[1..end].iter().map(|t| t.text.as_str()).collect::<String>(), true))
            }
            _ => Err("#include expects \"file\" or <file>"),
        }
    }

    /// Where an include file is, and its text: next to the including file, in the `-I` folders, then the headers the
    /// compiler carries.
    fn include_candidates(&self, name: &str, angle: bool) -> Vec<PathBuf> {
        let mut candidates: Vec<PathBuf> = Vec::new();
        if !angle && let Some(f) = self.files.last() {
            candidates.push(f.dir.join(name));
        }
        candidates.extend(self.include_dirs.iter().map(|d| d.join(name)));
        candidates
    }

    fn find_include(&self, name: &str, angle: bool) -> Option<(PathBuf, String)> {
        let mut candidates = self.include_candidates(name, angle);
        let mut found = self.given_headers.iter().find(|(n, _)| *n == name).map(|(_, text)| (PathBuf::from(format!("<{name}>")), text.clone()));
        if found.is_some() {
            candidates.clear();
        }
        for c in &candidates {
            if let Ok(text) = std::fs::read_to_string(c) {
                found = Some((c.clone(), text));
                break;
            }
        }
        if found.is_none()
            && let Some((_, text)) = BUILTIN_HEADERS.iter().find(|(n, _)| *n == name)
        {
            found = Some((PathBuf::from(format!("<{name}>")), text.to_string()));
        }
        if found.is_none() && name == crate::devheader::NAME && !self.device_header.is_empty() {
            found = Some((PathBuf::from(format!("<{name}>")), self.device_header.clone()));
        }
        found
    }

    fn do_include(&mut self, rest: &[Token], span: Span) {
        let (name, angle) = match self.include_name(rest) {
            Ok(v) => v,
            Err(m) => return self.diags.error("E-PP", span, m),
        };
        if self.depth > 100 || self.files.len() > 100 {
            return self.diags.error("E-PP", span, "#include nested too deeply");
        }
        let found = self.find_include(&name, angle);
        let Some((path, text)) = found else {
            let d = self.diags.error_with(
                "E-PP-INCLUDE",
                span,
                format!("cannot find the include file '{name}'"),
            );
            d.help("add the folder that holds it with -I");
            return;
        };
        if let Ok(canon) = std::fs::canonicalize(&path)
            && self.once.contains(&canon)
        {
            return;
        }
        let text = if self.asm { backend::hexasm::strip_comments(&text) } else { text };
        let file = self.sm.add(path.display().to_string(), text.clone());
        let toks = lex(&text, file, &mut self.diags);
        let dir = path.parent().unwrap_or(Path::new("")).to_path_buf();
        let cond_base = self.conds.len();
        self.files.push(FileState {
            toks,
            pos: 0,
            cond_base,
            dir,
        });
    }

    // ---- macro expansion --------------------------------------------------------------------

    fn pull(&mut self) -> Token {
        match self.pending.pop_front() {
            Some(t) => t,
            None => self.raw_next(),
        }
    }

    fn next_expanded(&mut self) -> Token {
        loop {
            let t = self.pull();
            if t.k != Tk::Ident || t.hide.contains(&t.text) {
                return t;
            }
            if t.text == "_Pragma" {
                self.do_pragma_op(&t);
                continue;
            }
            let Some(m) = self.macros.get(&t.text).cloned() else {
                return t;
            };
            match self.invoke(&t, &m) {
                Some(rep) => {
                    for r in rep.into_iter().rev() {
                        self.pending.push_front(r);
                    }
                }
                None => return t,
            }
        }
    }

    fn do_pragma_op(&mut self, at: &Token) {
        let (open, s, close) = (self.pull(), self.pull(), self.pull());
        if !open.is("(") || s.k != Tk::Str || !close.is(")") {
            return self.diags.error(
                "E-PP",
                at.span,
                "_Pragma needs a parenthesised string literal",
            );
        }
        let bytes = unescape(body_of(&s.text), s.span, &mut self.diags);
        self.pragma(at.span, String::from_utf8_lossy(&bytes).trim().to_string());
    }

    /// A pragma from either form: `once`, `push_macro` and `pop_macro` act here, the rest are kept for later.
    fn pragma(&mut self, span: Span, text: String) {
        if text == "once" {
            if let Some(p) = self.current_path() {
                self.once.insert(p);
            }
            return;
        }
        let word = text.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_')).next().unwrap_or("");
        if word != "push_macro" && word != "pop_macro" {
            return self.pragmas.push((span, text));
        }
        let name = text[word.len()..]
            .trim()
            .strip_prefix('(')
            .and_then(|t| t.strip_suffix(')'))
            .and_then(|t| t.trim().strip_prefix('"'))
            .and_then(|t| t.strip_suffix('"'))
            .filter(|n| {
                n.starts_with(crate::lex::is_id_start) && n.chars().all(crate::lex::is_id)
            });
        let Some(name) = name else {
            return self.diags.error("E-PP", span, format!("#pragma {word} needs (\"name\")"));
        };
        if word == "push_macro" {
            let now = self.macros.get(name).cloned();
            self.saved_macros.entry(name.to_string()).or_default().push(now);
            return;
        }
        // a pop without a push leaves the macro as it is
        match self.saved_macros.get_mut(name).and_then(Vec::pop) {
            Some(Some(m)) => {
                self.macros.insert(name.to_string(), m);
            }
            Some(None) => {
                self.macros.remove(name);
            }
            None => {}
        }
    }

    /// The expansion of the macro named by `name`, or `None` when a function-like macro is not followed by `(`.
    fn invoke(&mut self, name: &Token, m: &Macro) -> Option<Vec<Token>> {
        if let Some(b) = m.builtin {
            let text = match b {
                Builtin::Line => (Tk::Num, self.presumed_place(name.span).0.to_string()),
                Builtin::File => (Tk::Str, format!("\"{}\"", self.presumed_place(name.span).1)),
                Builtin::Counter => {
                    self.counter += 1;
                    (Tk::Num, (self.counter - 1).to_string())
                }
            };
            let mut t = Token::new(text.0, text.1, name.span);
            t.ws = name.ws;
            return Some(vec![t]);
        }
        let mut hs: HashSet<String> = (*name.hide).clone();
        hs.insert(name.text.clone());
        let Some(params) = &m.params else {
            return Some(self.finish(m.body.clone(), name, &Rc::new(hs)));
        };
        let next = self.pull();
        if !next.is("(") {
            self.pending.push_front(next);
            return None;
        }
        let (args, close) = self.collect_args(name, params.len(), m.variadic)?;
        // the hide set of the result: what the name and the closing parenthesis agree on, plus the macro itself
        let mut hs: HashSet<String> = name.hide.intersection(&close.hide).cloned().collect();
        hs.insert(name.text.clone());
        let hs = Rc::new(hs);
        let out = self.substitute(m, params, &args, name);
        Some(self.finish(out, name, &hs))
    }

    /// Gives each token the hide set and the position of the invocation.
    fn finish(&self, toks: Vec<Token>, name: &Token, hs: &Hide) -> Vec<Token> {
        let mut first = true;
        toks.into_iter()
            .filter(|t| !(t.k == Tk::Other && t.text.is_empty()))
            .map(|mut t| {
                let mut h: HashSet<String> = (*t.hide).clone();
                h.extend(hs.iter().cloned());
                t.hide = Rc::new(h);
                t.span = name.span;
                t.bol = false;
                if first {
                    t.ws = name.ws;
                    first = false;
                }
                t
            })
            .collect()
    }

    fn collect_args(
        &mut self,
        name: &Token,
        nparams: usize,
        variadic: bool,
    ) -> Option<(Vec<Vec<Token>>, Token)> {
        let mut args: Vec<Vec<Token>> = vec![Vec::new()];
        let mut depth = 0;
        let close;
        loop {
            let t = self.pull();
            if t.k == Tk::Eof {
                self.diags.error(
                    "E-PP",
                    name.span,
                    format!("unterminated argument list invoking macro '{}'", name.text),
                );
                self.pending.push_front(t);
                return None;
            }
            if t.is("(") {
                depth += 1;
            } else if t.is(")") {
                if depth == 0 {
                    close = t;
                    break;
                }
                depth -= 1;
            } else if t.is(",") && depth == 0 && !(variadic && args.len() == nparams) {
                args.push(Vec::new());
                continue;
            }
            args.last_mut().unwrap().push(t);
        }
        if nparams == 0 && args.len() == 1 && args[0].is_empty() {
            args.clear();
        }
        // a variadic macro called without its variable arguments: `f(a)` for `f(a, ...)`
        if variadic && args.len() == nparams - 1 {
            args.push(Vec::new());
        }
        if args.len() != nparams {
            let d = self.diags.error_with(
                "E-PP",
                name.span,
                format!(
                    "macro '{}' takes {} argument{}, but {} {} given",
                    name.text,
                    nparams,
                    if nparams == 1 { "" } else { "s" },
                    args.len(),
                    if args.len() == 1 { "was" } else { "were" }
                ),
            );
            d.help("check the parentheses and commas in the call");
            return None;
        }
        Some((args, close))
    }

    fn substitute(
        &mut self,
        m: &Macro,
        params: &[String],
        args: &[Vec<Token>],
        at: &Token,
    ) -> Vec<Token> {
        let find = |t: &Token| {
            if t.k == Tk::Ident {
                params.iter().position(|p| *p == t.text)
            } else {
                None
            }
        };
        let placemarker = |at: &Token| Token::new(Tk::Other, "", at.span);
        let mut out: Vec<Token> = Vec::new();
        // each argument is expanded once, however often the body names it: a `_Pragma` or `__COUNTER__` in it acts once
        let mut expanded: Vec<Option<Vec<Token>>> = vec![None; args.len()];
        let body_owned;
        let body = if self.c23 && m.variadic && m.body.iter().any(|t| t.is_ident("__VA_OPT__")) {
            body_owned = Self::va_opt(&m.body, params, args, at);
            &body_owned
        } else {
            &m.body
        };
        let mut i = 0;
        while i < body.len() {
            let t = &body[i];
            if t.is("#")
                && let Some(p) = body.get(i + 1).and_then(&find)
            {
                let mut s = stringify(&args[p], at.span);
                s.ws = t.ws;
                out.push(s);
                i += 2;
                continue;
            }
            if t.is("##") {
                // paste the token before with the operand after
                let rhs: Vec<Token> = match find(&body[i + 1]) {
                    Some(p) => {
                        // `, ## __VA_ARGS__` with no variable arguments drops the comma (GNU)
                        if m.variadic
                            && p == params.len() - 1
                            && out.last().is_some_and(|l| l.is(","))
                        {
                            if args[p].is_empty() {
                                out.pop();
                                i += 2;
                                continue;
                            }
                            out.extend(args[p].iter().cloned());
                            i += 2;
                            continue;
                        }
                        args[p].clone()
                    }
                    None => vec![body[i + 1].clone()],
                };
                let mut rhs = rhs.into_iter();
                match rhs.next() {
                    None => {
                        if out.is_empty() {
                            out.push(placemarker(at));
                        }
                    }
                    Some(first) => {
                        let lhs = out.pop().unwrap_or_else(|| placemarker(at));
                        if lhs.k == Tk::Other && lhs.text.is_empty() {
                            out.push(first);
                        } else {
                            let pasted = self.paste(&lhs, &first);
                            out.push(pasted);
                        }
                        out.extend(rhs);
                    }
                }
                i += 2;
                continue;
            }
            if let Some(p) = find(t) {
                let operand_of_paste = body.get(i + 1).is_some_and(|n| n.is("##"));
                let mut toks = if operand_of_paste {
                    args[p].clone()
                } else {
                    expanded[p].get_or_insert_with(|| self.expand_tokens(args[p].clone())).clone()
                };
                if operand_of_paste && toks.is_empty() {
                    toks.push(placemarker(at));
                }
                if let Some(f) = toks.first_mut() {
                    f.ws = t.ws;
                }
                out.extend(toks);
            } else {
                out.push(t.clone());
            }
            i += 1;
        }
        out
    }

    /// Replaces each `__VA_OPT__ ( content )` in a body by its content, or by a placemarker when the variable arguments
    /// hold no tokens (6.10.5.4); `# __VA_OPT__ ( content )` becomes the string of the content, its parameters given as
    /// the arguments are. `do_define` has checked that the parentheses are balanced and that none is nested.
    fn va_opt(body: &[Token], params: &[String], args: &[Vec<Token>], at: &Token) -> Vec<Token> {
        let has_args = args.last().is_some_and(|a| !a.is_empty());
        let mut out: Vec<Token> = Vec::new();
        let mut i = 0;
        while i < body.len() {
            let stringified = body[i].is("#") && body.get(i + 1).is_some_and(|t| t.is_ident("__VA_OPT__"));
            let k = i + usize::from(stringified);
            if !body[k].is_ident("__VA_OPT__") {
                out.push(body[i].clone());
                i += 1;
                continue;
            }
            // body[k + 1] is `(`
            let mut depth = 0;
            let mut close = k + 1;
            for (j, t) in body.iter().enumerate().skip(k + 1) {
                if t.is("(") {
                    depth += 1;
                } else if t.is(")") {
                    depth -= 1;
                    if depth == 0 {
                        close = j;
                        break;
                    }
                }
            }
            let content = &body[k + 2..close];
            if stringified {
                let mut text: Vec<Token> = Vec::new();
                if has_args {
                    for t in content {
                        match params.iter().position(|p| t.k == Tk::Ident && *p == t.text) {
                            Some(p) => {
                                let mut a = args[p].clone();
                                if let Some(f) = a.first_mut() {
                                    f.ws = t.ws;
                                }
                                text.extend(a);
                            }
                            None => text.push(t.clone()),
                        }
                    }
                }
                let mut s = stringify(&text, at.span);
                s.ws = body[i].ws;
                out.push(s);
            } else if has_args && !content.is_empty() {
                let first = out.len();
                out.extend(content.iter().cloned());
                out[first].ws = body[k].ws;
            } else {
                let mut p = Token::new(Tk::Other, "", at.span);
                p.ws = body[k].ws;
                out.push(p);
            }
            i = close + 1;
        }
        out
    }

    fn paste(&mut self, a: &Token, b: &Token) -> Token {
        let text = format!("{}{}", a.text, b.text);
        let file = self.sm.add("<pasted>".into(), String::new());
        let mut scratch = Diagnostics::default();
        let toks = lex(&text, file, &mut scratch);
        if toks.len() != 1 || scratch.has_errors() {
            self.diags.error(
                "E-PP",
                a.span,
                format!(
                    "pasting \"{}\" and \"{}\" does not give a valid preprocessing token",
                    a.text, b.text
                ),
            );
            return a.clone();
        }
        let mut t = toks.into_iter().next().unwrap();
        t.span = a.span;
        t.ws = a.ws;
        t.bol = false;
        t.hide = a.hide.clone();
        t
    }

    /// Fully macro-expands a token list on its own.
    pub fn expand_tokens(&mut self, toks: Vec<Token>) -> Vec<Token> {
        let saved = std::mem::take(&mut self.pending);
        self.sub += 1;
        self.pending = toks.into();
        let mut out = Vec::new();
        loop {
            let t = self.next_expanded();
            if t.k == Tk::Eof {
                break;
            }
            out.push(t);
        }
        self.sub -= 1;
        self.pending = saved;
        out
    }

    // ---- #if --------------------------------------------------------------------------------

    /// Replaces `defined`, and under C23 `__has_include`, `__has_c_attribute` and `__has_embed`, with their values.
    fn resolve_ops(&mut self, line: &[Token], span: Span) -> Option<Vec<Token>> {
        // `defined X` and `defined(X)` before expansion
        let mut toks: Vec<Token> = Vec::new();
        let mut i = 0;
        while i < line.len() {
            let t = &line[i];
            if self.c23 && (t.is_ident("__has_include") || t.is_ident("__has_c_attribute") || t.is_ident("__has_embed")) {
                // the operand runs to the matching parenthesis
                let mut end = None;
                if line.get(i + 1).is_some_and(|p| p.is("(")) {
                    let mut depth = 0;
                    for (k, u) in line.iter().enumerate().skip(i + 1) {
                        if u.is("(") {
                            depth += 1;
                        } else if u.is(")") {
                            depth -= 1;
                            if depth == 0 {
                                end = Some(k);
                                break;
                            }
                        }
                    }
                }
                let Some(end) = end else {
                    self.diags.error("E-PP", t.span, format!("'{}' needs an operand in parentheses", t.text));
                    return None;
                };
                let operand = &line[i + 2..end];
                let v = if t.text == "__has_embed" {
                    // 0 for no such resource or a parameter it does not know, 2 for an empty one, 1 otherwise
                    let n = match self.parse_embed(operand, span) {
                        Ok(e) => match self.embed_bytes(&e) {
                            None => 0,
                            Some(b) if b.is_empty() => 2,
                            Some(_) => 1,
                        },
                        Err(_) => 0,
                    };
                    toks.push(Token::new(Tk::Num, n.to_string(), t.span));
                    i = end + 1;
                    continue;
                } else if t.text == "__has_include" {
                    match self.include_name(operand) {
                        Ok((name, angle)) => self.find_include(&name, angle).is_some(),
                        Err(m) => {
                            self.diags.error("E-PP", t.span, format!("__has_include: {m}"));
                            return None;
                        }
                    }
                } else {
                    // the value of each attribute the parser applies (6.10.2); 0 for the rest
                    let ok = match operand {
                        [a] => a.k == Tk::Ident,
                        [a, c, b] => a.k == Tk::Ident && c.is("::") && b.k == Tk::Ident,
                        [a, c, d, b] => a.k == Tk::Ident && c.is(":") && d.is(":") && b.k == Tk::Ident,
                        _ => false,
                    };
                    if !ok {
                        self.diags.error("E-PP", t.span, "__has_c_attribute needs an attribute name");
                        return None;
                    }
                    let n = match operand {
                        [a] => {
                            let bare = a.text.strip_prefix("__").and_then(|x| x.strip_suffix("__")).unwrap_or(&a.text);
                            // `noreturn` is applied; `maybe_unused` and `fallthrough` have nothing to do, as no diagnostic
                            // they would silence is given
                            match bare {
                                "noreturn" if self.c23 => "202202",
                                "maybe_unused" if self.c23 => "201904",
                                "fallthrough" if self.c23 => "201910",
                                "deprecated" if self.c23 => "201904",
                                "nodiscard" if self.c23 => "202003",
                                _ => "0",
                            }
                        }
                        _ => "0",
                    };
                    toks.push(Token::new(Tk::Num, if n == "0" { "0".to_string() } else { format!("{n}L") }, t.span));
                    i = end + 1;
                    continue;
                };
                toks.push(Token::new(Tk::Num, if v { "1" } else { "0" }, t.span));
                i = end + 1;
            } else if t.is_ident("defined") {
                let (name, used) = match (line.get(i + 1), line.get(i + 2), line.get(i + 3)) {
                    (Some(p), Some(n), Some(c)) if p.is("(") && n.k == Tk::Ident && c.is(")") => {
                        (Some(n), 4)
                    }
                    (Some(n), _, _) if n.k == Tk::Ident => (Some(n), 2),
                    _ => (None, 1),
                };
                let Some(n) = name else {
                    self.diags
                        .error("E-PP", t.span, "'defined' needs a macro name");
                    return None;
                };
                let v = self.is_defined(&n.text);
                toks.push(Token::new(Tk::Num, if v { "1" } else { "0" }, t.span));
                i += used;
            } else {
                toks.push(t.clone());
                i += 1;
            }
        }
        Some(toks)
    }

    fn eval_if(&mut self, line: &[Token], span: Span) -> bool {
        if line.is_empty() {
            self.diags.error("E-PP", span, "#if with no expression");
            return false;
        }
        let toks = match self.resolve_ops(line, span) {
            Some(t) => t,
            None => return false,
        };
        let mut toks = self.expand_tokens(toks);
        if self.c23 && toks.iter().any(|t| t.is_ident("__has_include") || t.is_ident("__has_c_attribute") || t.is_ident("__has_embed")) {
            // an operator that a macro expanded to (6.10.1): its operand has been expanded already
            toks = match self.resolve_ops(&toks, span) {
                Some(t) => t,
                None => return false,
            };
        }
        if self.c23 {
            // (`false` is 0 as any name left here is)
            for t in toks.iter_mut().filter(|t| t.is_ident("true")) {
                *t = Token::new(Tk::Num, "1", t.span);
            }
        }
        let mut ev = IfEval {
            toks: &toks,
            pos: 0,
            errors: Vec::new(),
            span,
            live: true,
            depth: 0,
        };
        let v = ev.expr();
        if ev.pos < toks.len() && ev.errors.is_empty() {
            ev.errors
                .push(format!("unexpected '{}' in #if", toks[ev.pos].text));
        }
        let errors = ev.errors;
        let mut scratch = Diagnostics::default();
        let _ = &mut scratch;
        if !errors.is_empty() {
            for e in errors {
                self.diags.error("E-PP", span, e);
            }
            return false;
        }
        // char constants in the expression are decoded with the real diagnostics sink
        let _ = char_value;
        v.0 != 0
    }
}

/// A value of the preprocessor's arithmetic: 64 bits, signed or unsigned (C99 6.10.1p4).
type PV = (i64, bool);

struct IfEval<'a> {
    toks: &'a [Token],
    pos: usize,
    errors: Vec<String>,
    span: Span,
    /// False while a branch that is not taken is parsed (no division errors there).
    live: bool,
    depth: u32,
}

impl IfEval<'_> {
    fn peek(&self) -> Option<&Token> {
        self.toks.get(self.pos)
    }
    fn eat(&mut self, p: &str) -> bool {
        if self.peek().is_some_and(|t| t.is(p)) {
            self.pos += 1;
            true
        } else {
            false
        }
    }
    fn err(&mut self, m: impl Into<String>) {
        if self.errors.is_empty() {
            self.errors.push(m.into());
        }
    }
    fn expr(&mut self) -> PV {
        let mut v = self.cond();
        while self.eat(",") {
            v = self.cond();
        }
        v
    }
    fn cond(&mut self) -> PV {
        let c = self.bin(0);
        if self.eat("?") {
            let live = self.live;
            self.live = live && c.0 != 0;
            let a = self.expr();
            self.live = live;
            if !self.eat(":") {
                self.err("expected ':' in #if");
                return c;
            }
            self.live = live && c.0 == 0;
            let b = self.cond();
            self.live = live;
            let u = a.1 || b.1;
            return (if c.0 != 0 { a.0 } else { b.0 }, u);
        }
        c
    }
    fn prec(op: &str) -> Option<u8> {
        Some(match op {
            "||" => 1,
            "&&" => 2,
            "|" => 3,
            "^" => 4,
            "&" => 5,
            "==" | "!=" => 6,
            "<" | ">" | "<=" | ">=" => 7,
            "<<" | ">>" => 8,
            "+" | "-" => 9,
            "*" | "/" | "%" => 10,
            _ => return None,
        })
    }
    fn bin(&mut self, min: u8) -> PV {
        let mut l = self.unary();
        while let Some(t) = self.peek() {
            if t.k != crate::lex::Tk::Punct {
                break;
            }
            let op = t.text.clone();
            let Some(p) = Self::prec(&op) else { break };
            if p < min.max(1) {
                break;
            }
            self.pos += 1;
            let live = self.live;
            if op == "&&" && l.0 == 0 || op == "||" && l.0 != 0 {
                self.live = false;
            }
            let r = self.bin(p + 1);
            self.live = live;
            l = self.apply(&op, l, r);
        }
        l
    }
    fn apply(&mut self, op: &str, a: PV, b: PV) -> PV {
        let u = a.1 || b.1;
        let (x, y) = (a.0, b.0);
        let bool_ = |v: bool| (i64::from(v), false);
        match op {
            "||" => bool_(x != 0 || y != 0),
            "&&" => bool_(x != 0 && y != 0),
            "|" => (x | y, u),
            "^" => (x ^ y, u),
            "&" => (x & y, u),
            "==" => bool_(x == y),
            "!=" => bool_(x != y),
            "<" => bool_(if u { (x as u64) < (y as u64) } else { x < y }),
            ">" => bool_(if u { (x as u64) > (y as u64) } else { x > y }),
            "<=" => bool_(if u { (x as u64) <= (y as u64) } else { x <= y }),
            ">=" => bool_(if u { (x as u64) >= (y as u64) } else { x >= y }),
            "<<" => (
                if (0..64).contains(&y) {
                    x.wrapping_shl(y as u32)
                } else {
                    0
                },
                a.1,
            ),
            ">>" => (
                if (0..64).contains(&y) {
                    if a.1 {
                        ((x as u64) >> y) as i64
                    } else {
                        x >> y
                    }
                } else if x < 0 && !a.1 {
                    -1
                } else {
                    0
                },
                a.1,
            ),
            "+" => (x.wrapping_add(y), u),
            "-" => (x.wrapping_sub(y), u),
            "*" => (x.wrapping_mul(y), u),
            "/" | "%" => {
                if y == 0 {
                    if self.live {
                        self.err("division by zero in #if");
                    }
                    return (0, u);
                }
                if u {
                    let (p, q) = (x as u64, y as u64);
                    (
                        if op == "/" {
                            (p / q) as i64
                        } else {
                            (p % q) as i64
                        },
                        true,
                    )
                } else {
                    (
                        if op == "/" {
                            x.wrapping_div(y)
                        } else {
                            x.wrapping_rem(y)
                        },
                        false,
                    )
                }
            }
            _ => (0, false),
        }
    }
    fn unary(&mut self) -> PV {
        self.depth += 1;
        if self.depth > 200 {
            self.err("expression in #if is nested too deeply");
            self.pos = self.toks.len();
            self.depth -= 1;
            return (0, false);
        }
        let v = self.unary_inner();
        self.depth -= 1;
        v
    }
    fn unary_inner(&mut self) -> PV {
        let Some(t) = self.peek().cloned() else {
            self.err("expected a value in #if");
            return (0, false);
        };
        self.pos += 1;
        match t.k {
            Tk::Num => match crate::lex::parse_number(&t.text) {
                Ok(crate::lex::Number::Int(i)) => {
                    (i.value as i64, i.unsigned || i.value > i64::MAX as u64)
                }
                Ok(crate::lex::Number::Float(..)) => {
                    self.err("floating constant in #if");
                    (0, false)
                }
                Err(e) => {
                    self.err(e);
                    (0, false)
                }
            },
            Tk::Char => {
                let mut d = Diagnostics::default();
                let v = char_value(&t.text, self.span, &mut d);
                if d.has_errors() {
                    self.err(d.items[0].msg.clone());
                }
                (v, false)
            }
            // an identifier that is still here is not a macro: its value is 0 (C99 6.10.1p4)
            Tk::Ident => (0, false),
            Tk::Punct => match t.text.as_str() {
                "(" => {
                    let v = self.expr();
                    if !self.eat(")") {
                        self.err("expected ')' in #if");
                    }
                    v
                }
                "+" => self.unary(),
                "-" => {
                    let v = self.unary();
                    (v.0.wrapping_neg(), v.1)
                }
                "~" => {
                    let v = self.unary();
                    (!v.0, v.1)
                }
                "!" => {
                    let v = self.unary();
                    (i64::from(v.0 == 0), false)
                }
                other => {
                    self.err(format!("unexpected '{other}' in #if"));
                    (0, false)
                }
            },
            _ => {
                self.err(format!("unexpected '{}' in #if", t.text));
                (0, false)
            }
        }
    }
}

/// The rules for `__VA_OPT__` in a macro body (6.10.5.4): only in a variadic macro, followed by a parenthesised list that
/// has no `__VA_OPT__` in it and does not begin or end with `##`.
fn check_va_opt(body: &[Token], variadic: bool) -> Result<(), String> {
    let mut i = 0;
    while i < body.len() {
        if !body[i].is_ident("__VA_OPT__") {
            i += 1;
            continue;
        }
        if !variadic {
            return Err("__VA_OPT__ can only be used in a macro with ... in its parameters".into());
        }
        if !body.get(i + 1).is_some_and(|t| t.is("(")) {
            return Err("__VA_OPT__ must be followed by (".into());
        }
        let mut depth = 0;
        let mut close = None;
        for (j, t) in body.iter().enumerate().skip(i + 1) {
            if t.is("(") {
                depth += 1;
            } else if t.is(")") {
                depth -= 1;
                if depth == 0 {
                    close = Some(j);
                    break;
                }
            }
        }
        let Some(close) = close else {
            return Err("missing ) after __VA_OPT__(".into());
        };
        let content = &body[i + 2..close];
        if content.iter().any(|t| t.is_ident("__VA_OPT__")) {
            return Err("__VA_OPT__ cannot be used inside __VA_OPT__".into());
        }
        if content.first().is_some_and(|t| t.is("##")) || content.last().is_some_and(|t| t.is("##")) {
            return Err("'##' cannot appear at either end of __VA_OPT__".into());
        }
        i = close + 1;
    }
    Ok(())
}

fn join(toks: &[Token]) -> String {
    let mut s = String::new();
    for (i, t) in toks.iter().enumerate() {
        if i > 0 && t.ws {
            s.push(' ');
        }
        s.push_str(&t.text);
    }
    s
}

fn stringify(arg: &[Token], span: Span) -> Token {
    let mut s = String::from("\"");
    for (i, t) in arg.iter().enumerate() {
        if i > 0 && t.ws {
            s.push(' ');
        }
        if matches!(t.k, Tk::Str | Tk::Char) {
            for c in t.text.chars() {
                if c == '"' || c == '\\' {
                    s.push('\\');
                }
                s.push(c);
            }
        } else {
            s.push_str(t.spelling());
        }
    }
    s.push('"');
    Token::new(Tk::Str, s, span)
}

fn same_macro(a: &Macro, b: &Macro) -> bool {
    a.params == b.params
        && a.variadic == b.variadic
        && a.body.len() == b.body.len()
        && a.body
            .iter()
            .zip(&b.body)
            .all(|(x, y)| x.text == y.text && (x.ws == y.ws))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(src: &str) -> (String, Pp) {
        let mut pp = Pp::new(Std::C11, vec![], &[]);
        let toks = pp.run_text("t.c", src, PathBuf::new());
        let s = toks
            .iter()
            .filter(|t| t.k != Tk::Eof)
            .map(|t| t.text.clone())
            .collect::<Vec<_>>()
            .join(" ");
        (s, pp)
    }
    fn ok(src: &str) -> String {
        let (s, pp) = run(src);
        assert!(
            !pp.diags.has_errors(),
            "{:?}",
            pp.diags
                .items
                .iter()
                .map(|d| d.msg.clone())
                .collect::<Vec<_>>()
        );
        s
    }

    #[test]
    fn object_and_function_macros() {
        assert_eq!(
            ok("#define N 3\n#define ADD(a,b) ((a)+(b))\nint x = ADD(N, 4);"),
            "int x = ( ( 3 ) + ( 4 ) ) ;"
        );
    }

    #[test]
    fn stringify_and_paste() {
        assert_eq!(
            ok("#define S(x) #x\n#define C(a,b) a##b\nS(a  +  \"q\") C(foo, 12) C(,x) C(y,)"),
            "\"a + \\\"q\\\"\" foo12 x y"
        );
    }

    #[test]
    fn nested_expansion_and_self_reference() {
        assert_eq!(ok("#define A B\n#define B A\nA B"), "A B");
        assert_eq!(ok("#define f(x) x+f(x)\nf(1)"), "1 + f ( 1 )");
        assert_eq!(ok("#define foo foo+1\nfoo"), "foo + 1");
    }

    #[test]
    fn args_are_expanded_before_substitution_except_for_hash_and_paste() {
        assert_eq!(
            ok("#define X 7\n#define S(a) #a\n#define T(a) S(a)\nS(X) T(X)"),
            "\"X\" \"7\""
        );
        assert_eq!(
            ok("#define X 7\n#define C(a,b) a##b\n#define D(a,b) C(a,b)\nC(X,1) D(X,1)"),
            "X1 71"
        );
    }

    #[test]
    fn variadic_macros() {
        assert_eq!(
            ok("#define F(a, ...) g(a, __VA_ARGS__)\nF(1,2,3)"),
            "g ( 1 , 2 , 3 )"
        );
        assert_eq!(ok("#define F(...) g(__VA_ARGS__)\nF()"), "g ( )");
        assert_eq!(
            ok("#define F(a, ...) g(a, ## __VA_ARGS__)\nF(1) F(1,2)"),
            "g ( 1 ) g ( 1 , 2 )"
        );
        assert_eq!(
            ok("#define E(fmt, args...) p(fmt, args)\nE(1,2,3)"),
            "p ( 1 , 2 , 3 )"
        );
    }

    #[test]
    fn function_macro_name_without_parens_is_left_alone() {
        assert_eq!(ok("#define f(x) x\nf + f(2)"), "f + 2");
    }

    #[test]
    fn invocation_may_span_lines() {
        assert_eq!(ok("#define f(x,y) x-y\nf(1,\n 2)"), "1 - 2");
    }

    #[test]
    fn conditionals() {
        assert_eq!(
            ok("#define A 2\n#if A > 1 && defined(A) && !defined B\nyes\n#else\nno\n#endif"),
            "yes"
        );
        assert_eq!(ok("#if 0\na\n#elif 1\nb\n#else\nc\n#endif"), "b");
        let q = "#define Q 1\n";
        assert_eq!(ok(&format!("{q}#if 0\na\n#elifdef Q\nb\n#else\nc\n#endif")), "b");
        assert_eq!(ok(&format!("{q}#if 0\na\n#elifndef Q\nb\n#else\nc\n#endif")), "c");
        assert_eq!(ok("#if 0\na\n#elifndef Q\nb\n#else\nc\n#endif"), "b");
        assert_eq!(ok(&format!("{q}#ifdef Q\na\n#elifdef Q\nb\n#endif")), "a");
        assert_eq!(ok("#if 0\n#if 1\n#elifdef\n#endif\n#endif\nz"), "z");
        assert_eq!(
            ok("#ifdef Q\na\n#else\nb\n#endif\n#ifndef Q\nc\n#endif"),
            "b c"
        );
        assert_eq!(
            ok("#if 0\n#if garbage (\nx\n#endif\n#else\nok\n#endif"),
            "ok"
        );
        assert_eq!(ok("#if (2 || 1/0)\nok\n#endif"), "ok");
        assert_eq!(ok("#if -1 < 0u\nbad\n#else\nok\n#endif"), "ok");
        assert_eq!(
            ok("#if 'a' == 97 && 0x10 == 16 && (1 ? 2 : 3) == 2\nok\n#endif"),
            "ok"
        );
    }

    #[test]
    fn pp_arithmetic() {
        assert_eq!(ok("#if (1 << 40) == 1099511627776\nok\n#endif"), "ok");
        assert_eq!(ok("#if undefined_name == 0\nok\n#endif"), "ok");
    }

    #[test]
    fn a_stray_quote_matters_only_in_text_that_is_compiled() {
        assert_eq!(ok("#if 0\ndon't compile this\n#endif\nx"), "x");
        let (_, pp) = run("#error Don't do this\n");
        assert!(pp.diags.has_code("E-PP-ERROR") && !pp.diags.has_code("E-LEX"));
        assert!(run("char c = 'x;\n").1.diags.has_code("E-LEX"));
        assert!(run("char *s = \"abc;\n").1.diags.has_code("E-LEX"));
    }

    #[test]
    fn errors_are_reported() {
        assert!(run("#if 1\n").1.diags.has_errors());
        assert!(run("#endif\n").1.diags.has_errors());
        assert!(run("#error stop here\n").1.diags.has_code("E-PP-ERROR"));
        assert!(run("#define f(a) a\nf(1,2)").1.diags.has_errors());
        assert!(run("#if 1/0\n#endif").1.diags.has_errors());
        assert!(
            run("#include <nonexistent.h>\n")
                .1
                .diags
                .has_code("E-PP-INCLUDE")
        );
        assert!(run("#define C(a,b) a##b\nC(+,-)").1.diags.has_errors());
        assert!(run("#bogus\n").1.diags.has_errors());
        assert!(run("#if 1\n#else\n#else\n#endif").1.diags.has_errors());
    }

    #[test]
    fn line_and_file_and_counter() {
        assert_eq!(
            ok("__LINE__\n__LINE__ __FILE__ __COUNTER__ __COUNTER__"),
            "1 2 \"t.c\" 0 1"
        );
        assert_eq!(ok("#define L __LINE__\nL"), "2");
    }

    #[test]
    fn predefined() {
        assert_eq!(
            ok("__STDC_VERSION__ __STDC_HOSTED__ __STDC__"),
            "201112L 0 1"
        );
        let mut pp = Pp::new(Std::C99, vec![], &[]);
        let t = pp.run_text("t.c", "__STDC_VERSION__ __STDC_NO_VLA__", PathBuf::new());
        assert_eq!(t[0].text, "199901L");
        assert_eq!(t[1].text, "__STDC_NO_VLA__");
    }

    #[test]
    fn pragmas_are_collected() {
        let (s, pp) = run("#pragma config WDT = OFF\n_Pragma(\"intrinsic(x)\") a");
        assert_eq!(s, "a");
        assert_eq!(
            pp.pragmas.iter().map(|p| p.1.as_str()).collect::<Vec<_>>(),
            ["config WDT = OFF", "intrinsic(x)"]
        );
    }

    #[test]
    fn push_and_pop_macro() {
        // object-like, redefined and restored
        assert_eq!(ok("#define X 1\n#pragma push_macro(\"X\")\n#undef X\n#define X 2\nX\n#pragma pop_macro(\"X\")\nX"), "2 1");
        // function-like, and nested pushes come back in reverse order
        assert_eq!(
            ok("#define f(a) a+1\n#pragma push_macro(\"f\")\n#undef f\n#define f 2\n#pragma push_macro(\"f\")\n#undef f\nf\n#pragma pop_macro(\"f\")\nf\n#pragma pop_macro(\"f\")\nf(3)"),
            "f 2 3 + 1"
        );
        // a name that was no macro at the push is none after the pop
        assert_eq!(ok("#pragma push_macro(\"Y\")\n#define Y 1\n#pragma pop_macro ( \"Y\" )\nY"), "Y");
        // a pop without a push changes nothing
        assert_eq!(ok("#define Z 1\n#pragma pop_macro(\"Z\")\nZ"), "1");
        // the operator form; neither form is kept as a pragma, and skipped text does nothing
        let (s, pp) = run("#define X 1\n_Pragma(\"push_macro(\\\"X\\\")\")\n#undef X\n#if 0\n#pragma pop_macro(\"X\")\n#endif\nX\n_Pragma(\"pop_macro(\\\"X\\\")\") X");
        assert_eq!(s, "X 1");
        assert!(pp.pragmas.is_empty() && !pp.diags.has_errors());
        for bad in ["push_macro", "push_macro(X)", "pop_macro(\"\")", "push_macro(\"1x\")", "pop_macro(\"X\") y"] {
            assert!(run(&format!("#pragma {bad}\n")).1.diags.has_code("E-PP"), "{bad}");
        }
        // a name may hold `$`, as the lexer allows
        assert_eq!(ok("#define A$B 1\n#pragma push_macro(\"A$B\")\n#undef A$B\n#pragma pop_macro(\"A$B\")\nA$B"), "1");
        // in an argument used twice the operator acts once: one pop undoes one push
        assert_eq!(
            ok("#define TWICE(a) a a\n#define X 1\n#pragma push_macro(\"X\")\n#undef X\n#define X 2\nTWICE(_Pragma(\"push_macro(\\\"X\\\")\"))\n#undef X\n#pragma pop_macro(\"X\")\nX\n#pragma pop_macro(\"X\")\nX"),
            "2 1"
        );
        assert_eq!(ok("#define TWICE(a) a a\nTWICE(__COUNTER__) __COUNTER__"), "0 0 1");
        // another pragma that only begins alike is left alone
        assert!(!run("#pragma push_macros\n").1.diags.has_errors());
    }

    #[test]
    fn pragma_once_in_either_form() {
        let dir = std::env::temp_dir().join(format!("cpic-pp-once-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        for (name, line) in [("a.h", "#pragma once"), ("b.h", "_Pragma(\"once\")")] {
            std::fs::write(dir.join(name), format!("{line}\nonce_{}\n", &name[..1])).unwrap();
        }
        let mut pp = Pp::new(Std::C11, vec![dir.clone()], &[]);
        let toks = pp.run_text("t.c", "#include <a.h>\n#include <a.h>\n#include <b.h>\n#include <b.h>\n", PathBuf::new());
        std::fs::remove_dir_all(&dir).unwrap();
        let words: Vec<&str> = toks.iter().filter(|t| t.k != Tk::Eof).map(|t| t.text.as_str()).collect();
        assert_eq!(words, ["once_a", "once_b"]);
        assert!(!pp.diags.has_errors() && pp.pragmas.is_empty());
    }

    #[test]
    fn builtin_headers_include() {
        let s = ok("#include <stdint.h>\nuint8_t x;");
        assert!(s.ends_with("uint8_t x ;"), "{s}");
    }

    #[test]
    fn nested_function_macro_calls_in_arguments() {
        assert_eq!(ok("#define a(x) x\n#define b(x) a(x)+1\nb(a(2))"), "2 + 1");
    }

    #[test]
    fn line_directives_set_line_and_file() {
        assert_eq!(ok("__LINE__\n#line 100\n__LINE__\n\n__LINE__ __FILE__"), "1 100 102 \"t.c\"");
        assert_eq!(ok("#define N 7\n#line N \"x.h\"\n__LINE__ __FILE__\n#line 20\n__LINE__ __FILE__"), "7 \"x.h\" 20 \"x.h\"");
        assert_eq!(ok("#if 0\n#line 9\n#endif\n__LINE__"), "4");
        assert_eq!(ok("#line 10 /* a\n b */\n__LINE__"), "10");
        assert_eq!(ok("#line 10 \\\n\n__LINE__"), "10");
        assert_eq!(ok("#line 10 // c\n\n__LINE__"), "11");
        for bad in ["#line", "#line 0", "#line x", "#line 5 y", "#line 5 \"a\" 6", "#line 0x10"] {
            assert!(run(bad).1.diags.has_errors(), "{bad}");
        }
    }
    #[test]
    fn date_and_time_of_translation() {
        let q = |a: &str, b: &str| (format!("\"{a}\""), format!("\"{b}\""));
        assert_eq!(date_time(0), q("Jan  1 1970", "00:00:00"));
        assert_eq!(date_time(951_782_400 + 3_723), q("Feb 29 2000", "01:02:03"));
        assert_eq!(date_time(1_796_428_799), q("Dec  4 2026", "23:59:59"));
        assert_eq!(date_time(-1), q("Dec 31 1969", "23:59:59"));
        let at = |v: &str| translation_time(Some(v.into()));
        assert_eq!(at(" 1796428799\n"), Ok(q("Dec  4 2026", "23:59:59")));
        assert_eq!(at("253402300799"), Ok(q("Dec 31 9999", "23:59:59")));
        for bad in ["", "1e9", "-1", "253402300800", "soon"] {
            assert!(at(bad).is_err(), "{bad:?}");
        }
        let text = ok("__DATE__ __TIME__");
        assert!(text.len() == 24 && text.starts_with('"') && text.ends_with('"'), "{text}");
    }

    fn run23(src: &str) -> (String, bool) {
        let mut pp = Pp::new(Std::C23, vec![], &[]);
        let toks = pp.run_text("t.c", src, PathBuf::new());
        let s = toks.iter().filter(|t| t.k != Tk::Eof).map(|t| t.text.clone()).collect::<Vec<_>>().join(" ");
        (s, pp.diags.has_errors())
    }
    fn ok23(src: &str) -> String {
        let (s, err) = run23(src);
        assert!(!err, "{src}");
        s
    }

    #[test]
    fn va_opt() {
        let def = "#define F(a, ...) f(a __VA_OPT__(,) __VA_ARGS__)\n";
        assert_eq!(ok23(&format!("{def}F(1) F(1,2,3) F(1,)")), "f ( 1 ) f ( 1 , 2 , 3 ) f ( 1 )");
        assert_eq!(ok23("#define G(x, ...) x ## __VA_OPT__(_y)\nG(a) G(a,1)"), "a a_y");
        assert_eq!(ok23("#define S(...) #__VA_OPT__(a b)\nS() S(1)"), "\"\" \"a b\"");
        assert_eq!(ok23("#define H(...) __VA_OPT__(x ## __VA_ARGS__ y)\nH() H(1)"), "x1 y");
        for bad in [
            "#define N(a) __VA_OPT__(a)",
            "#define N(...) __VA_OPT__",
            "#define N(...) __VA_OPT__(a",
            "#define N(...) __VA_OPT__(__VA_OPT__(a))",
            "#define N(...) __VA_OPT__(## a)",
            "#define __VA_OPT__ 1",
        ] {
            assert!(run23(bad).1, "{bad}");
        }
        // under C11 it stays an ordinary name
        assert_eq!(ok("#define F(...) __VA_OPT__(1)\nF(2)"), "__VA_OPT__ ( 1 )");
    }

    #[test]
    fn has_include_and_has_c_attribute() {
        let mut pp = Pp::new(Std::C23, vec![], &[]);
        let toks = pp.run_text(
            "t.c",
            "#if __has_include(<stdint.h>) && !__has_include(\"nope.h\") && __has_include(<stdio.h>)\nA\n#endif\n\
             #ifdef __has_include\nB\n#endif\n\
             #if defined(__has_c_attribute) && !__has_c_attribute(unsequenced) && !__has_c_attribute(gnu::used)\nC\n#endif\n\
             #define H <stdint.h>\n#if __has_include(H)\nD\n#endif\n\
             #if 0 && __has_include(\"x\")\n#elif __has_include(\"nope.h\")\n#else\nE\n#endif\n\
             #define HAS(x) __has_include(x)\n#define ATTR(a) __has_c_attribute(a)\n\
             #if HAS(<stdint.h>) && !HAS(\"nope.h\") && ATTR(nodiscard) == 202003L && !ATTR(unsequenced)\nF\n#endif",
            PathBuf::new(),
        );
        assert!(!pp.diags.has_errors(), "{:?}", pp.diags.items.iter().map(|d| d.msg.clone()).collect::<Vec<_>>());
        let s: Vec<_> = toks.iter().filter(|t| t.k != Tk::Eof).map(|t| t.text.as_str()).collect();
        assert_eq!(s, ["A", "B", "C", "D", "E", "F"]);
        // C11: not there
        assert_eq!(ok("#ifdef __has_include\nyes\n#else\nno\n#endif"), "no");
        assert!(run23("#if __has_include\n#endif").1);
        assert!(run23("#if __has_c_attribute()\n#endif").1);
        assert!(run23("#define __has_include 1").1);
    }

    #[test]
    fn embed() {
        let dir = std::env::temp_dir().join(format!("cpic_embed_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("b.bin"), [1u8, 2, 255, 0]).unwrap();
        std::fs::write(dir.join("e.bin"), []).unwrap();
        let go = |src: &str| {
            let mut pp = Pp::new(Std::C23, vec![dir.clone()], &[]);
            let toks = pp.run_text("t.c", src, PathBuf::new());
            let s = toks.iter().filter(|t| t.k != Tk::Eof).map(|t| t.text.clone()).collect::<Vec<_>>().join(" ");
            (s, pp.diags.has_errors())
        };
        let ok = |src: &str| {
            let (s, err) = go(src);
            assert!(!err, "{src}");
            s
        };
        assert_eq!(ok("a[] = {\n#embed \"b.bin\"\n};"), "a [ ] = { 1 , 2 , 255 , 0 } ;");
        assert_eq!(ok("#embed <b.bin> limit(2)"), "1 , 2");
        assert_eq!(ok("#define N 1 + 1\n#embed \"b.bin\" __limit__(N + 1)"), "1 , 2 , 255");
        assert_eq!(ok("#embed \"b.bin\" prefix(9,) suffix(,7) if_empty(5)"), "9 , 1 , 2 , 255 , 0 , 7");
        assert_eq!(ok("#embed \"b.bin\" limit(0) prefix(9,) if_empty(5)"), "5");
        assert_eq!(ok("#embed \"e.bin\" prefix(9,) if_empty(5)"), "5");
        assert_eq!(ok("x\n#embed \"e.bin\"\ny"), "x y");
        assert_eq!(ok("#define R \"b.bin\" limit(1)\n#embed R"), "1");
        assert_eq!(ok("#define P 3 ,\n#embed \"b.bin\" limit(1) prefix(P)"), "3 , 1");
        assert_eq!(
            ok("__has_embed \n#if __has_embed(\"b.bin\") == __STDC_EMBED_FOUND__ && __has_embed(\"e.bin\") == __STDC_EMBED_EMPTY__ \
                && __has_embed(\"no.bin\") == __STDC_EMBED_NOT_FOUND__ && __has_embed(\"b.bin\" limit(0)) == 2 \
                && __has_embed(\"b.bin\" nosuch(1)) == 0 && defined(__has_embed)\nyes\n#endif"),
            "__has_embed yes"
        );
        for bad in [
            "#embed \"nope.bin\"",
            "#embed \"b.bin\" limit(-1)",
            "#embed \"b.bin\" limit(1) limit(1)",
            "#embed \"b.bin\" nosuch(1)",
            "#embed \"b.bin\" vendor::thing(1)",
            "#embed \"b.bin\" limit",
            "#embed b.bin",
        ] {
            assert!(go(bad).1, "{bad}");
        }
        // C11: not a directive
        let mut pp = Pp::new(Std::C11, vec![dir.clone()], &[]);
        pp.run_text("t.c", "#embed \"b.bin\"", PathBuf::new());
        assert!(pp.diags.has_errors());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
