//! The directives of `pic-as` that say which lines are assembled: `IF`, `MACRO`, `REPT`, `IRP`, `IRPC` and `SET`.
//! The result is the flat list of lines the rest of the assembler reads.

use std::collections::HashMap;

/// One line to assemble, the file and line it is from, and the line of the text it was read at. `file` indexes the
/// names the caller keeps.
#[derive(Clone, Copy)]
pub(super) struct Origin {
    pub file: u32,
    pub line: u32,
    pub at: u32,
}

pub(super) struct Source {
    pub origin: Origin,
    pub text: String,
}

struct Macro {
    params: Vec<String>,
    body: Vec<Source>,
}

/// An open `IF`: whether its lines are assembled, and whether one of its branches has been.
struct Cond {
    on: bool,
    done: bool,
}

/// How deep macros may expand, and how many lines a unit may come to.
const DEPTH: u32 = 64;
const LINES: usize = 1 << 20;

pub(super) struct Expander<'e> {
    /// The value of a constant expression over numbers and the device's symbols.
    eval: &'e dyn Fn(&str) -> Result<i64, String>,
    macros: HashMap<String, Macro>,
    /// Names given a value by `set`: their value here is put where they are written.
    sets: HashMap<String, i64>,
    /// Names given a constant value by `equ`, for `IF` and `REPT`.
    equs: HashMap<String, i64>,
    /// The number of the last `LOCAL` label made.
    locals: u32,
    pub out: Vec<Source>,
    pub errors: Vec<(Origin, String)>,
    /// The lines read so far, expansions included.
    read: usize,
    /// Set once expansion has gone too far to go on.
    halted: bool,
    /// What `radix` says a number with no base of its own is in.
    radix: u32,
    /// The lines of the file an `INCLUDE` names.
    include: &'e dyn Fn(&str) -> Option<Vec<Source>>,
}

pub(super) fn is_name(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_' || c == '?' || c == '$'
}

/// `text` with every name `new` knows replaced, outside quotes. A `&` that joins a replaced name to what is beside it
/// is taken out.
fn substitute(text: &str, new: &dyn Fn(&str) -> Option<String>) -> String {
    let mut out = String::new();
    let mut rest = text;
    let mut quote = None;
    while let Some(c) = rest.chars().next() {
        if quote.is_none() && is_name(c) {
            let end = rest.find(|c: char| !is_name(c)).unwrap_or(rest.len());
            let (word, tail) = rest.split_at(end);
            rest = tail;
            match new(word) {
                Some(v) if !c.is_ascii_digit() => {
                    if out.ends_with('&') {
                        out.pop();
                    }
                    out.push_str(&v);
                    rest = rest.strip_prefix('&').unwrap_or(rest);
                }
                _ => out.push_str(word),
            }
            continue;
        }
        match quote {
            None if c == '"' || c == '\'' => quote = Some(c),
            Some(q) if c == q => quote = None,
            _ => {}
        }
        out.push(c);
        rest = &rest[c.len_utf8()..];
    }
    out
}

/// The first word of `line` and the rest.
fn words(line: &str) -> (&str, &str) {
    line.split_once(char::is_whitespace).map_or((line, ""), |(w, r)| (w, r.trim()))
}

/// The labels in front of what `line` holds, as written, and the rest.
pub(super) fn split_labels(mut line: &str) -> (Vec<&str>, &str) {
    let mut labels = Vec::new();
    while let Some((name, rest)) = line.split_once(':') {
        if name.is_empty() || !name.chars().all(is_name) {
            break;
        }
        labels.push(name);
        line = rest.trim();
    }
    (labels, line)
}

/// The arguments of a macro: split at commas, except inside parentheses, quotes and `<...>`, which is taken off.
fn arguments(s: &str) -> Vec<String> {
    let (mut out, mut arg, mut depth, mut angle, mut quote) = (Vec::new(), String::new(), 0i32, 0i32, None);
    for c in s.chars() {
        match quote {
            Some(q) => {
                if c == q {
                    quote = None;
                }
            }
            None => match c {
                '"' | '\'' => quote = Some(c),
                '(' => depth += 1,
                ')' => depth -= 1,
                '<' if arg.trim().is_empty() && angle == 0 => {
                    angle = 1;
                    continue;
                }
                '<' if angle > 0 => angle += 1,
                '>' if angle > 0 => {
                    angle -= 1;
                    if angle == 0 {
                        continue;
                    }
                }
                ',' if depth == 0 && angle == 0 => {
                    out.push(std::mem::take(&mut arg).trim().to_string());
                    continue;
                }
                _ => {}
            },
        }
        arg.push(c);
    }
    if !arg.trim().is_empty() || !out.is_empty() {
        out.push(arg.trim().to_string());
    }
    out
}

/// `line` with each number that has no base of its own, read in `radix`, written in decimal. A `B` at the end is binary
/// still, as `pic-as` has it. Labels, names, and what is in quotes are left alone.
fn in_decimal(line: &str, radix: u32) -> String {
    let (labels, body) = split_labels(line.trim());
    let mut out: String = labels.iter().map(|l| format!("{l}: ")).collect();
    let mut quote = None;
    let mut rest = body;
    while let Some(c) = rest.chars().next() {
        if quote.is_none() && is_name(c) {
            let end = rest.find(|c: char| !is_name(c)).unwrap_or(rest.len());
            let (word, after) = rest.split_at(end);
            let own_base = word.starts_with("0x")
                || word.starts_with("0X")
                || word.starts_with("0b") && word.len() > 2 && radix != 16
                || word.ends_with(['h', 'H', 'q', 'Q', 'o', 'O', 'B']);
            match u32::from_str_radix(word, radix) {
                Ok(v) if c.is_ascii_digit() && !own_base => out.push_str(&v.to_string()),
                _ => out.push_str(word),
            }
            rest = after;
            continue;
        }
        match quote {
            None if c == '"' || c == '\'' => quote = Some(c),
            Some(q) if c == q => quote = None,
            _ => {}
        }
        out.push(c);
        rest = &rest[c.len_utf8()..];
    }
    out
}

/// Whether `line` opens a block that `ENDM` closes.
fn opens_block(line: &str) -> bool {
    let (_, line) = split_labels(line.trim());
    let (first, rest) = words(line);
    ["rept", "irp", "irpc"].iter().any(|d| first.eq_ignore_ascii_case(d)) || words(rest).0.eq_ignore_ascii_case("macro")
}

impl<'e> Expander<'e> {
    pub(super) fn new(eval: &'e dyn Fn(&str) -> Result<i64, String>, include: &'e dyn Fn(&str) -> Option<Vec<Source>>) -> Self {
        Expander {
            eval,
            macros: HashMap::new(),
            sets: HashMap::new(),
            equs: HashMap::new(),
            locals: 0,
            out: Vec::new(),
            errors: Vec::new(),
            read: 0,
            halted: false,
            radix: 10,
            include,
        }
    }

    fn error(&mut self, at: &Source, message: impl Into<String>) {
        self.errors.push((at.origin, message.into()));
    }

    /// Reports an error that ends the expansion: a runaway macro or repeat would otherwise go on for ever.
    fn halt(&mut self, at: &Source, message: &str) {
        if !self.halted {
            self.halted = true;
            self.error(at, message);
        }
    }

    /// The labels of a line that makes no line of its own.
    fn keep(&mut self, at: &Source, labels: &[&str]) {
        for l in labels {
            self.out.push(Source { origin: at.origin, text: format!("{l}:") });
        }
    }

    /// A value that has to be known where it is written: a label has none yet.
    fn constant(&self, text: &str) -> Result<i64, String> {
        let text = substitute(&self.decimal(text), &|w| self.sets.get(w).or_else(|| self.equs.get(w)).map(|v| format!("({v})")));
        (self.eval)(&text)
    }

    /// `text` with its numbers in the radix now in force written in decimal. Done to what leaves the expander and to what
    /// it evaluates, never to what a macro or repeat takes in: that would read a number twice.
    fn decimal(&self, text: &str) -> String {
        if self.radix == 10 { text.to_string() } else { in_decimal(text, self.radix) }
    }

    pub(super) fn expand(&mut self, lines: &[Source], depth: u32) {
        let mut conds: Vec<Cond> = Vec::new();
        let mut i = 0;
        while i < lines.len() {
            let at = &lines[i];
            i += 1;
            self.read += 1;
            if self.out.len() > LINES || self.read > 4 * LINES {
                self.halt(at, "too many lines after macros and repeats are expanded");
            }
            if self.halted {
                return;
            }
            let (labels, body) = split_labels(at.text.trim());
            let (first, rest) = words(body);
            let lower = first.to_ascii_lowercase();
            // `if(x)` is written without a space too
            let (lower, rest) = match lower.split_once('(') {
                Some((head, _)) if head == "if" || head == "elsif" => (head.to_string(), body[head.len()..].trim()),
                _ => (lower, rest),
            };
            let on = conds.iter().all(|c| c.on);
            // as `pic-as`, which has the labels of these lines even in lines it skips
            if matches!(lower.as_str(), "if" | "elsif" | "else" | "endif") {
                self.keep(at, &labels);
            }
            match lower.as_str() {
                "radix" if on => {
                    match rest.to_ascii_lowercase().as_str() {
                        "dec" => self.radix = 10,
                        "hex" => self.radix = 16,
                        "oct" => self.radix = 8,
                        _ => self.error(at, "RADIX takes 'dec', 'hex' or 'oct'"),
                    }
                    self.keep(at, &labels);
                    continue;
                }
                "if" => {
                    let holds = on
                        && self.constant(rest).map(|v| v != 0).unwrap_or_else(|e| {
                            self.error(at, e);
                            false
                        });
                    conds.push(Cond { on: holds, done: holds || !on });
                    continue;
                }
                // `ELSIF` is an `ELSE` and an `IF` after it, with its own `ENDIF`
                "elsif" | "else" => {
                    let Some(outer) = conds.len().checked_sub(1) else {
                        self.error(at, format!("'{first}' without 'IF'"));
                        continue;
                    };
                    let outer_on = conds[..outer].iter().all(|c| c.on);
                    let other = !conds[outer].done;
                    conds[outer] = Cond { on: other, done: true };
                    if lower == "elsif" {
                        let holds = outer_on
                            && other
                            && self.constant(rest).map(|v| v != 0).unwrap_or_else(|e| {
                                self.error(at, e);
                                false
                            });
                        conds.push(Cond { on: holds, done: holds || !(outer_on && other) });
                    }
                    continue;
                }
                "endif" => {
                    if conds.pop().is_none() {
                        self.error(at, "'ENDIF' without 'IF'");
                    }
                    continue;
                }
                "include" if on => {
                    self.keep(at, &labels);
                    let name = rest.trim_matches('"');
                    match (self.include)(name) {
                        _ if depth >= DEPTH => self.halt(at, "includes nest too deeply"),
                        Some(lines) => self.expand(&lines, depth + 1),
                        None => self.error(at, format!("cannot find the include file '{name}'")),
                    }
                    continue;
                }
                _ => {}
            }
            // a block is taken whole, assembled or not
            if opens_block(&at.text) {
                let from = i;
                let mut open = 1;
                while i < lines.len() && open > 0 {
                    let (_, l) = split_labels(lines[i].text.trim());
                    if words(l).0.eq_ignore_ascii_case("endm") {
                        open -= 1;
                    } else if opens_block(&lines[i].text) {
                        open += 1;
                    }
                    i += 1;
                }
                if open > 0 {
                    self.error(at, "no 'ENDM' for this");
                    return;
                }
                if on {
                    self.keep(at, &labels);
                    self.block(at, &lower, rest, &lines[from..i - 1], depth);
                }
                continue;
            }
            if !on {
                continue;
            }
            let (second, value) = words(rest);
            if second.eq_ignore_ascii_case("set") {
                self.keep(at, &labels);
                match self.constant(value) {
                    Ok(v) => {
                        self.sets.insert(first.to_string(), v);
                    }
                    // a label or `$`: worked out where the name is used, as `equ` is (and as `pic-as` does)
                    Err(_) if !self.sets.contains_key(first) => {
                        let sets = &self.sets;
                        let value = substitute(&self.decimal(value), &|w| sets.get(w).map(|v| format!("({v})")));
                        self.out.push(Source { origin: at.origin, text: format!("{first} equ {value}") });
                    }
                    Err(e) => self.error(at, e),
                }
                continue;
            }
            if self.macros.contains_key(first) {
                self.keep(at, &labels);
                self.call(at, first, rest, depth);
                continue;
            }
            let sets = &self.sets;
            let text = substitute(&self.decimal(&at.text), &|w| sets.get(w).map(|v| if *v < 0 { format!("({v})") } else { v.to_string() }));
            if second.eq_ignore_ascii_case("equ")
                && let Ok(v) = self.constant(value)
            {
                self.equs.insert(first.to_string(), v);
            }
            self.out.push(Source { origin: at.origin, text });
        }
        if !conds.is_empty()
            && let Some(last) = lines.last()
        {
            self.error(last, "no 'ENDIF' for an 'IF'");
        }
    }

    /// `body`, as part of a macro or repeat that puts `args` for `params`, with its `LOCAL` names made unique.
    fn instance(&mut self, body: &[Source], params: &[String], args: &[String]) -> Vec<Source> {
        let mut locals: HashMap<String, String> = HashMap::new();
        let mut out = Vec::new();
        for l in body {
            let (first, rest) = words(l.text.trim());
            if first.eq_ignore_ascii_case("local") {
                for name in rest.split(',').map(str::trim).filter(|n| !n.is_empty()) {
                    self.locals += 1;
                    locals.insert(name.to_string(), format!("??{:04}", self.locals));
                }
                continue;
            }
            let text = substitute(&l.text, &|w| {
                params.iter().position(|p| p == w).map(|k| args.get(k).cloned().unwrap_or_default()).or_else(|| locals.get(w).cloned())
            });
            out.push(Source { origin: l.origin, text });
        }
        out
    }

    fn block(&mut self, at: &Source, directive: &str, rest: &str, body: &[Source], depth: u32) {
        if depth >= DEPTH {
            return self.halt(at, "macros nest too deeply");
        }
        match directive {
            "rept" => match self.constant(rest) {
                Ok(n) if n <= LINES as i64 => {
                    for _ in 0..n.max(0) {
                        let lines = self.instance(body, &[], &[]);
                        self.expand(&lines, depth + 1);
                        if self.halted || !self.errors.is_empty() {
                            break;
                        }
                    }
                }
                Ok(n) => self.error(at, format!("'REPT {n}' is too many")),
                Err(e) => self.error(at, e),
            },
            "irp" | "irpc" => {
                let mut args = arguments(rest);
                if args.is_empty() {
                    return self.error(at, "a name and a list are needed");
                }
                let param = vec![args.remove(0)];
                if directive == "irpc" {
                    args = args.join(",").chars().filter(|c| !c.is_whitespace()).map(String::from).collect();
                }
                for a in args {
                    let lines = self.instance(body, &param, &[a]);
                    self.expand(&lines, depth + 1);
                }
            }
            // `name MACRO params`
            _ => {
                let (name, rest) = words(split_labels(at.text.trim()).1);
                let params = arguments(words(rest).1);
                let body = body.iter().map(|l| Source { origin: l.origin, text: l.text.clone() }).collect();
                if self.macros.insert(name.to_string(), Macro { params, body }).is_some() {
                    self.error(at, format!("the macro '{name}' is defined twice"));
                }
            }
        }
    }

    fn call(&mut self, at: &Source, name: &str, rest: &str, depth: u32) {
        if depth >= DEPTH {
            return self.halt(at, "macros nest too deeply");
        }
        let args = arguments(rest);
        let Some(m) = self.macros.remove(name) else { return };
        if args.len() > m.params.len() {
            self.error(at, format!("'{name}' takes {} arguments", m.params.len()));
        }
        let lines = self.instance(&m.body, &m.params, &args);
        self.macros.insert(name.to_string(), m);
        // the lines of an expansion are those of the call
        let lines: Vec<Source> = lines.into_iter().map(|l| Source { origin: at.origin, text: l.text }).collect();
        self.expand(&lines, depth + 1);
    }
}
