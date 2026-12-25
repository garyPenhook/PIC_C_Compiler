//! The built-in assembler for the PIC18 and the enhanced mid-range PIC16: turns the assembly text the code generator
//! writes into Intel hex, without `pic-as`.
//!
//! It reads the text rather than the item list so that inline `asm` lines take the same path. The program already
//! chooses every address, so there is nothing to link: one pass lays the lines out and one encodes them. What it
//! does not read (macros, conditional assembly, relocatable sections, external modules) is reported as an error
//! naming the line, never skipped.
//!
//! Encodings: DS40002043F chapter 38 (PIC18F27/47Q10), DS40002214G chapter 45 (PIC18-Q41, which widens `movlb` and
//! `lfsr` and adds `movffl`) and DS40001795K table 34-3 (PIC16F18325/45). The 64-bank PIC16 parts take a 6-bit `movlb`
//! (DS40002325C chapter 36), encoded as `pic-as` writes it. Where the data sheets leave a choice (the layout of the
//! hex records, the default access bit and destination, an operand too wide for its field) it does as `pic-as` does;
//! `tests/hexasm.rs` compares the two byte for byte.

mod place;
mod source;

use devdesc::Device;
use place::{Piece, Space, Taken};
use source::{Expander, Origin, Source};
use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, HashMap, HashSet};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Core {
    /// Byte-addressed program memory. `wide`: the vectored-interrupt parts, with a 6-bit `movlb`, a 14-bit `lfsr`,
    /// `movffl` and `addfsr`.
    Pic18 { wide: bool },
    /// Enhanced mid-range, addressed in 14-bit words. `banks64`: the 64-bank parts, with a 6-bit `movlb`.
    Pic16 { banks64: bool },
}

/// What the part's instruction set and address map change in the encoding.
struct Part {
    core: Core,
    /// Data addresses an instruction reaches through the access bank.
    access: [(u32, u32); 2],
    /// Value of each configuration register left out by the program.
    config: Vec<(u32, u32)>,
    /// A PIC16 with more than one page of program memory.
    paged: bool,
    /// The one-bit names of `<xc.inc>` (`bsf LATA0`), with the register's address and the bit.
    bits: HashMap<String, (u32, u8)>,
}

impl Part {
    fn of(dev: &Device) -> Part {
        let d = &dev.memory.data;
        let core = if dev.device.family == "pic16e" {
            Core::Pic16 { banks64: dev.sfr.iter().any(|s| s.addr >= 0x1000) }
        } else {
            Core::Pic18 { wide: dev.sfr.iter().any(|s| s.name == "IVTBASEL") }
        };
        Part {
            core,
            access: [(d.access_ram.start, d.access_ram.end), (d.access_sfr.start, d.access_sfr.end)],
            config: dev.config.iter().map(|c| (c.addr, c.default)).collect(),
            paged: dev.memory.program.size > 0x800,
            bits: one_bit_names(dev),
        }
    }
    fn pic16(&self) -> bool {
        matches!(self.core, Core::Pic16 { .. })
    }
    fn wide(&self) -> bool {
        self.core == (Core::Pic18 { wide: true })
    }
    fn in_access(&self, addr: u32) -> bool {
        self.access.iter().any(|&(s, e)| addr >= s && addr < e)
    }
}

/// One line that produces bytes.
struct Line<'a> {
    origin: Origin,
    unit: usize,
    section: usize,
    /// Location counter: a byte address on the PIC18, a word address on the PIC16. Counted from the start of the section
    /// until the section is placed.
    addr: u32,
    /// Its place among the statements of its file.
    statement: usize,
    mnemonic: String,
    operands: Vec<&'a str>,
}

/// The names of one file.
#[derive(Default)]
struct Unit<'a> {
    /// `equ` names and their expressions, evaluated when used.
    equs: HashMap<&'a str, &'a str>,
    /// Location of each label, in the units of the location counter.
    labels: HashMap<&'a str, u32>,
    /// Names `GLOBAL` or `EXTRN` shares with other files.
    globals: HashSet<&'a str>,
    /// The labels that are in data memory.
    data: HashSet<&'a str>,
    /// The statement that gives each `equ` its value.
    defined_at: HashMap<&'a str, usize>,
}

struct Asm<'a> {
    part: Part,
    units: Vec<Unit<'a>>,
    /// The file that defines each shared name.
    exports: HashMap<&'a str, usize>,
    /// The file whose line is being read.
    unit: Cell<usize>,
    /// The statement being encoded.
    statement: Cell<usize>,
    /// Where the line being encoded is from.
    origin: Cell<Origin>,
    /// What is said about a program without refusing it, with the place as for an error.
    warnings: RefCell<Vec<(usize, Origin, String)>>,
    /// Whether an expression read since this was last cleared names an address `pic-as` does not know as it assembles
    /// the line: a label, `$`, another file's name or one defined further on.
    floating: Cell<bool>,
    /// Register names of the device and the names made from their bit fields.
    device: HashMap<String, u32>,
}

/// A bit has a name of its own when one register alone has a bit of that name, apart from the names `<xc.inc>` leaves
/// out: single letters, operators and a few others. (The same on every part here as in the device packs' includes.)
pub fn one_bit_names(dev: &Device) -> HashMap<String, (u32, u8)> {
    let mut found: HashMap<&str, Option<(u32, u8)>> = HashMap::new();
    for s in &dev.sfr {
        for f in s.fields.iter().chain(s.legacy.iter()).chain(s.views.iter().flat_map(|v| v.fields.iter())) {
            if f.width == 1 {
                let here = (s.addr, f.pos);
                let at = found.entry(f.name.as_str()).or_insert(Some(here));
                if *at != Some(here) {
                    *at = None;
                }
            }
        }
    }
    let left_out = |n: &str| n.len() < 2 || matches!(n, "GE" | "BIT" | "Reserved" | "CTMUFRZ") || dev.sfr.iter().any(|s| s.name == n);
    found.into_iter().filter(|(n, _)| !left_out(n)).filter_map(|(n, at)| Some((n.to_string(), at?))).collect()
}

fn device_symbols(dev: &Device) -> HashMap<String, u32> {
    let mut m = HashMap::new();
    for s in &dev.sfr {
        m.insert(s.name.clone(), s.addr);
    }
    for s in &dev.sfr {
        let fields = s.fields.iter().chain(s.legacy.iter()).chain(s.views.iter().flat_map(|v| v.fields.iter()));
        for f in fields {
            let mask = ((1u32 << f.width) - 1) << f.pos;
            for (suffix, value) in [
                ("POSN", u32::from(f.pos)),
                ("POSITION", u32::from(f.pos)),
                ("SIZE", u32::from(f.width)),
                ("LENGTH", u32::from(f.width)),
                ("MASK", mask),
            ] {
                m.entry(format!("{}_{}_{suffix}", s.name, f.name)).or_insert(value);
            }
        }
    }
    m
}

/// The line without its comments: `;`, and `//` and `/* */`, which the preprocessor `pic-as` runs takes out first.
/// `block` carries an open `/*` to the next line.
fn uncomment(line: &str, block: &mut bool) -> String {
    let mut out = String::new();
    let (mut quote, mut rest_is_comment) = (None, false);
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        if *block {
            if c == '*' && chars.next_if_eq(&'/').is_some() {
                *block = false;
                out.push(' ');
            }
            continue;
        }
        if quote.is_none() && c == '/' {
            if chars.next_if_eq(&'*').is_some() {
                *block = true;
                continue;
            }
            if chars.peek() == Some(&'/') {
                break;
            }
        }
        match quote {
            _ if rest_is_comment => continue,
            None if c == ';' => {
                rest_is_comment = true;
                continue;
            }
            None if c == '"' || c == '\'' => quote = Some(c),
            Some(q) if c == q => quote = None,
            _ => {}
        }
        out.push(c);
    }
    out
}

/// `text` without its comments, line for line.
pub fn strip_comments(text: &str) -> String {
    let mut block = false;
    text.lines().map(|l| uncomment(l, &mut block) + "\n").collect()
}

/// Splits at the commas that are not inside parentheses or quotes.
fn split_operands(s: &str) -> Vec<&str> {
    let (mut out, mut depth, mut quote, mut from) = (Vec::new(), 0i32, None, 0);
    for (i, c) in s.char_indices() {
        match (quote, c) {
            (None, '(') => depth += 1,
            (None, ')') => depth -= 1,
            (None, '"' | '\'') => quote = Some(c),
            (None, ',') if depth == 0 => {
                out.push(s[from..i].trim());
                from = i + 1;
            }
            (Some(q), c) if c == q => quote = None,
            _ => {}
        }
    }
    let last = s[from..].trim();
    if !last.is_empty() || !out.is_empty() {
        out.push(last);
    }
    out
}

/// A number as `pic-as` writes them. A lower case `b` after digits is not binary there but a temporary label.
fn number(t: &str) -> Option<u32> {
    let radix = |digits: &str, radix| u32::from_str_radix(digits, radix).ok();
    if let Some(h) = t.strip_prefix("0x").or_else(|| t.strip_prefix("0X")) {
        return radix(h, 16);
    }
    if let Some(h) = t.strip_suffix(['h', 'H']) {
        return radix(h, 16);
    }
    if let Some(o) = t.strip_suffix(['q', 'Q', 'o', 'O']) {
        return radix(o, 8);
    }
    if let Some(b) = t.strip_prefix("0b").or_else(|| t.strip_prefix("0B")).filter(|b| !b.is_empty()) {
        return radix(b, 2);
    }
    if let Some(b) = t.strip_suffix('B') {
        return radix(b, 2);
    }
    t.parse().ok()
}

/// A constant expression over numbers, symbols and the operators `pic-as` takes, ranked as it ranks them: not as C
/// does. For the PIC18 every binary operator has the same rank and associates to the left. For the PIC16 that is so
/// too, except that after `+` or `-` the right operand takes its `*`, `/` and `mod` with it. The unary operators bind
/// tightest. (Measured on `pic-as` 4.00; `tests/hexasm.rs` compares random expressions.)
struct Expr<'a, 'b> {
    asm: &'b Asm<'a>,
    rest: &'b str,
    /// Location of the instruction, for `$`.
    here: u32,
    depth: u32,
}

const PRODUCT: &[&str] = &["*", "/", "mod"];
const OPERATORS: &[&str] = &[
    "+", "-", "*", "/", "mod", "<<", ">>", "<=", ">=", "<>", "=", "<", ">", "eq", "ne", "le", "ge", "lt", "gt", "shl", "shr", "and", "&",
    "|", "^",
];

impl<'a, 'b> Expr<'a, 'b> {
    /// Takes `op` when it comes next; a word operator or keyword in either case.
    fn eat(&mut self, op: &str) -> bool {
        self.rest = self.rest.trim_start();
        let word = op.starts_with(|c: char| c.is_ascii_alphabetic());
        let Some((head, tail)) = self.rest.split_at_checked(op.len()) else { return false };
        if !head.eq_ignore_ascii_case(op) || word && tail.starts_with(|c: char| c.is_ascii_alphanumeric() || c == '_') {
            return false;
        }
        self.rest = tail;
        true
    }

    fn operator(&mut self, ops: &[&'static str]) -> Option<&'static str> {
        ops.iter().copied().find(|op| self.eat(op))
    }

    fn apply(op: &str, v: i64, r: i64) -> Result<i64, String> {
        Ok(match op {
            "|" => v | r,
            "^" => v ^ r,
            "&" | "and" => v & r,
            "<<" | "shl" => v.wrapping_shl(r as u32),
            ">>" | "shr" => v.wrapping_shr(r as u32),
            "=" | "eq" => i64::from(v == r),
            "<>" | "ne" => i64::from(v != r),
            "<" | "lt" => i64::from(v < r),
            "<=" | "le" => i64::from(v <= r),
            ">" | "gt" => i64::from(v > r),
            ">=" | "ge" => i64::from(v >= r),
            "+" => v.wrapping_add(r),
            "-" => v.wrapping_sub(r),
            "*" => v.wrapping_mul(r),
            "/" => v.checked_div(r).ok_or("division by zero")?,
            _ => v.checked_rem(r).ok_or("division by zero")?,
        })
    }

    fn value(&mut self) -> Result<i64, String> {
        let mut v = self.unary()?;
        while let Some(op) = self.operator(OPERATORS) {
            let mut r = self.unary()?;
            if self.asm.part.pic16() && (op == "+" || op == "-") {
                while let Some(product) = self.operator(PRODUCT) {
                    r = Self::apply(product, r, self.unary()?)?;
                }
            }
            v = Self::apply(op, v, r)?;
        }
        Ok(v)
    }

    fn unary(&mut self) -> Result<i64, String> {
        if self.eat("-") {
            return Ok(self.unary()?.wrapping_neg());
        }
        if self.eat("+") {
            return self.unary();
        }
        if self.eat("~") || self.eat("not") {
            return Ok(!self.unary()?);
        }
        if self.eat("(") {
            let v = self.value()?;
            return if self.eat(")") { Ok(v) } else { Err("missing ')'".into()) };
        }
        if self.eat("$") {
            self.asm.floating.set(true);
            return Ok(i64::from(self.here));
        }
        let mut chars = self.rest.chars();
        if let (Some('\''), Some(c), Some('\'')) = (chars.next(), chars.next(), chars.next()) {
            self.rest = chars.as_str();
            return Ok(i64::from(u32::from(c)));
        }
        let end = self.rest.find(|c: char| !(c.is_ascii_alphanumeric() || c == '_' || c == '?')).unwrap_or(self.rest.len());
        if end == 0 {
            return Err(format!("expected a value before '{}'", self.rest));
        }
        let (word, rest) = self.rest.split_at(end);
        self.rest = rest;
        if word.starts_with(|c: char| c.is_ascii_digit()) {
            return number(word).map(i64::from).ok_or_else(|| format!("bad number '{word}'"));
        }
        let part_of = [("low", 0, 0xFF), ("high", 8, 0xFF), ("highword", 16, 0xFFFF)];
        if let Some(&(_, shift, mask)) = part_of.iter().find(|(name, ..)| word.eq_ignore_ascii_case(name)) {
            return Ok((self.unary()? >> shift) & mask);
        }
        self.symbol(word)
    }

    /// The value of `name` as the file `unit` has it.
    fn defined(&self, unit: usize, name: &str) -> Option<Result<i64, String>> {
        let u = self.asm.units.get(unit)?;
        if let Some(&a) = u.labels.get(name) {
            self.asm.floating.set(true);
            return Some(Ok(i64::from(a)));
        }
        let text = u.equs.get(name)?;
        if unit != self.asm.unit.get() || u.defined_at.get(name).is_some_and(|&at| at > self.asm.statement.get()) {
            self.asm.floating.set(true);
        }
        let reading = self.asm.unit.replace(unit);
        let v = self.asm.eval_nested(text, self.here, self.depth + 1);
        self.asm.unit.set(reading);
        Some(v)
    }

    fn symbol(&mut self, name: &str) -> Result<i64, String> {
        let unit = self.asm.unit.get();
        if let Some(v) = self.defined(unit, name) {
            return v;
        }
        if self.asm.units.get(unit).is_some_and(|u| u.globals.contains(name))
            && let Some(v) = self.asm.exports.get(name).and_then(|&other| self.defined(other, name))
        {
            return v;
        }
        // the macros of `<xc.inc>`
        let mask = match (name, self.asm.part.pic16()) {
            ("BANKMASK", false) => Some(0xFF),
            ("BANKMASK", true) => Some(0x7F),
            ("PAGEMASK", false) => Some(0xF_FFFF),
            ("PAGEMASK", true) => Some(0x7FF),
            _ => None,
        };
        if let Some(mask) = mask {
            if !self.eat("(") {
                return Err(format!("'{name}' needs an argument"));
            }
            let arg = self.value()?;
            if !self.eat(")") {
                return Err("missing ')'".into());
            }
            return Ok(arg & mask);
        }
        if let Some(&v) = self.asm.device.get(name) {
            return Ok(i64::from(v));
        }
        Err(format!("unknown symbol '{name}'"))
    }
}

/// How an instruction's operands become bits.
#[derive(Clone, Copy)]
enum Kind {
    /// Fixed word.
    Inherent(u16),
    /// `f, d, a`.
    Fda(u16),
    /// `f, a`.
    Fa(u16),
    /// `f, b, a`.
    Fba(u16),
    Literal(u16),
    /// `n`, 8 or 11 bits.
    Branch(u16, u32),
    /// `retfie s`, `return s`.
    Fast(u16),
    Goto,
    Call,
    Movff,
    Movffl,
    Lfsr,
    Movlb,
    /// `addfsr`, `subfsr`.
    FsrLiteral(u16),
}

fn kind(m: &str) -> Option<Kind> {
    use Kind::*;
    Some(match m {
        "nop" => Inherent(0x0000),
        "sleep" => Inherent(0x0003),
        "clrwdt" => Inherent(0x0004),
        "push" => Inherent(0x0005),
        "pop" => Inherent(0x0006),
        "daw" => Inherent(0x0007),
        "tblrd*" => Inherent(0x0008),
        "tblrd*+" => Inherent(0x0009),
        "tblrd*-" => Inherent(0x000A),
        "tblrd+*" => Inherent(0x000B),
        "tblwt*" => Inherent(0x000C),
        "tblwt*+" => Inherent(0x000D),
        "tblwt*-" => Inherent(0x000E),
        "tblwt+*" => Inherent(0x000F),
        "callw" => Inherent(0x0014),
        "reset" => Inherent(0x00FF),
        "retfie" => Fast(0x0010),
        "return" => Fast(0x0012),
        "mulwf" => Fa(0x0200),
        "decf" => Fda(0x0400),
        "sublw" => Literal(0x0800),
        "iorlw" => Literal(0x0900),
        "xorlw" => Literal(0x0A00),
        "andlw" => Literal(0x0B00),
        "retlw" => Literal(0x0C00),
        "mullw" => Literal(0x0D00),
        "movlw" => Literal(0x0E00),
        "addlw" => Literal(0x0F00),
        "iorwf" => Fda(0x1000),
        "andwf" => Fda(0x1400),
        "xorwf" => Fda(0x1800),
        "comf" => Fda(0x1C00),
        "addwfc" => Fda(0x2000),
        "addwf" => Fda(0x2400),
        "incf" => Fda(0x2800),
        "decfsz" => Fda(0x2C00),
        "rrcf" => Fda(0x3000),
        "rlcf" => Fda(0x3400),
        "swapf" => Fda(0x3800),
        "incfsz" => Fda(0x3C00),
        "rrncf" => Fda(0x4000),
        "rlncf" => Fda(0x4400),
        "infsnz" => Fda(0x4800),
        "dcfsnz" => Fda(0x4C00),
        "movf" => Fda(0x5000),
        "subfwb" => Fda(0x5400),
        "subwfb" => Fda(0x5800),
        "subwf" => Fda(0x5C00),
        "cpfslt" => Fa(0x6000),
        "cpfseq" => Fa(0x6200),
        "cpfsgt" => Fa(0x6400),
        "tstfsz" => Fa(0x6600),
        "setf" => Fa(0x6800),
        "clrf" => Fa(0x6A00),
        "negf" => Fa(0x6C00),
        "movwf" => Fa(0x6E00),
        "btg" => Fba(0x7000),
        "bsf" => Fba(0x8000),
        "bcf" => Fba(0x9000),
        "btfss" => Fba(0xA000),
        "btfsc" => Fba(0xB000),
        "movff" => Movff,
        "movffl" => Movffl,
        "bra" => Branch(0xD000, 11),
        "rcall" => Branch(0xD800, 11),
        "bz" => Branch(0xE000, 8),
        "bnz" => Branch(0xE100, 8),
        "bc" => Branch(0xE200, 8),
        "bnc" => Branch(0xE300, 8),
        "bov" => Branch(0xE400, 8),
        "bnov" => Branch(0xE500, 8),
        "bn" => Branch(0xE600, 8),
        "bnn" => Branch(0xE700, 8),
        "addfsr" => FsrLiteral(0xE800),
        "subfsr" => FsrLiteral(0xE900),
        "call" => Call,
        "movlb" => Movlb,
        "lfsr" => Lfsr,
        "goto" => Goto,
        _ => return None,
    })
}

/// The words or bytes a pseudo instruction comes to, or `None` when `m` is not one.
/// `paged` is a PIC16 with more than one page of program memory.
fn pseudo(m: &str, pic16: bool, paged: bool) -> Option<u32> {
    Some(match (m, pic16) {
        ("banksel", false) => 2,
        ("banksel", true) => 1,
        // every bank's code is one address space on the PIC18
        ("pagesel", false) => 0,
        ("pagesel", true) => 1,
        ("fcall" | "ljmp", false) => 4,
        ("fcall", true) => 3,
        // with one page there is none to select
        ("ljmp", true) => 1 + 2 * u32::from(paged),
        _ => return None,
    })
}

fn size_of(k: Kind) -> u32 {
    match k {
        Kind::Goto | Kind::Call | Kind::Movff | Kind::Lfsr => 4,
        Kind::Movffl => 6,
        _ => 2,
    }
}

/// The enhanced mid-range instructions, by what their operands are.
#[derive(Clone, Copy)]
enum Mid {
    Inherent(u16),
    /// `f, d`.
    Fd(u16),
    /// `f`.
    F(u16),
    /// `f, b`.
    Fb(u16),
    Literal(u16),
    Movlb,
    Movlp,
    /// `call`, `goto`.
    Jump(u16),
    Bra,
    Tris,
    Addfsr,
    /// `moviw`, `movwi`: the opcode with a pre/post modifier and with an offset.
    Indirect(u16, u16),
}

fn mid(m: &str) -> Option<Mid> {
    use Mid::*;
    Some(match m {
        "nop" => Inherent(0x0000),
        "reset" => Inherent(0x0001),
        "return" => Inherent(0x0008),
        "retfie" => Inherent(0x0009),
        "callw" => Inherent(0x000A),
        "brw" => Inherent(0x000B),
        "sleep" => Inherent(0x0063),
        "clrwdt" => Inherent(0x0064),
        "clrw" => Inherent(0x0103),
        "movwf" => F(0x0080),
        "clrf" => F(0x0180),
        "subwf" => Fd(0x0200),
        "decf" => Fd(0x0300),
        "iorwf" => Fd(0x0400),
        "andwf" => Fd(0x0500),
        "xorwf" => Fd(0x0600),
        "addwf" => Fd(0x0700),
        "movf" => Fd(0x0800),
        "comf" => Fd(0x0900),
        "incf" => Fd(0x0A00),
        "decfsz" => Fd(0x0B00),
        "rrf" => Fd(0x0C00),
        "rlf" => Fd(0x0D00),
        "swapf" => Fd(0x0E00),
        "incfsz" => Fd(0x0F00),
        "lslf" => Fd(0x3500),
        "lsrf" => Fd(0x3600),
        "asrf" => Fd(0x3700),
        "subwfb" => Fd(0x3B00),
        "addwfc" => Fd(0x3D00),
        "bcf" => Fb(0x1000),
        "bsf" => Fb(0x1400),
        "btfsc" => Fb(0x1800),
        "btfss" => Fb(0x1C00),
        "movlw" => Literal(0x3000),
        "retlw" => Literal(0x3400),
        "iorlw" => Literal(0x3800),
        "andlw" => Literal(0x3900),
        "xorlw" => Literal(0x3A00),
        "sublw" => Literal(0x3C00),
        "addlw" => Literal(0x3E00),
        "movlb" => Movlb,
        "movlp" => Movlp,
        "call" => Jump(0x2000),
        "goto" => Jump(0x2800),
        "bra" => Bra,
        "tris" => Tris,
        "addfsr" => Addfsr,
        "moviw" => Indirect(0x0010, 0x3F00),
        "movwi" => Indirect(0x0018, 0x3F80),
        _ => return None,
    })
}

impl<'a> Asm<'a> {
    /// An FSR number: 0, 1, `FSR0` or `FSR1`.
    fn fsr(&self, text: &str, here: u32) -> Result<u16, String> {
        match text.trim() {
            "FSR0" => Ok(0),
            "FSR1" => Ok(1),
            t => Ok(self.within(t, here, 0, 1)? as u16),
        }
    }

    fn encode16(&self, l: &Line, k: Mid) -> Result<u16, String> {
        let (ops, here) = (&l.operands, l.addr);
        let count = |lo: usize, hi: usize| {
            if (lo..=hi).contains(&ops.len()) { Ok(()) } else { Err(format!("'{}' takes {lo} to {hi} operands", l.mnemonic)) }
        };
        // only the offset into the bank is encoded
        let file = |t: &str| Ok::<u16, String>(self.within(t, here, 0, 0xFFFF)? as u16 & 0x7F);
        Ok(match k {
            Mid::Inherent(w) => {
                count(0, 0)?;
                w
            }
            Mid::Fd(base) => {
                count(1, 2)?;
                let d = match ops.get(1) {
                    Some(t) => self.flag(t, here, DESTINATION)?,
                    None => 1,
                };
                base | (d << 7) | file(ops[0])?
            }
            Mid::F(base) => {
                count(1, 1)?;
                base | file(ops[0])?
            }
            Mid::Fb(base) => {
                count(2, 2)?;
                base | (self.within(ops[1], here, 0, 7)? as u16) << 7 | file(ops[0])?
            }
            Mid::Literal(base) => {
                count(1, 1)?;
                base | u16::from(self.byte(ops[0], here)?)
            }
            Mid::Movlb => {
                count(1, 1)?;
                let (base, max) = if self.part.core == (Core::Pic16 { banks64: true }) { (0x0140, 63) } else { (0x0020, 31) };
                base | self.within(ops[0], here, 0, max)? as u16
            }
            Mid::Movlp => {
                count(1, 1)?;
                0x3180 | self.within(ops[0], here, 0, 0x7F)? as u16
            }
            Mid::Jump(base) => {
                count(1, 1)?;
                // the page bits come from PCLATH, which the `movlp` before sets
                base | (self.within(ops[0], here, 0, 0x7FFF)? as u16 & 0x7FF)
            }
            Mid::Bra => {
                count(1, 1)?;
                let d = i64::from(self.within(ops[0], here, 0, 0x7FFF)?) - i64::from(here) - 1;
                if !(-256..256).contains(&d) {
                    return Err(format!("'bra' cannot reach '{}'", ops[0]));
                }
                0x3200 | (d as u16 & 0x1FF)
            }
            Mid::Tris => {
                count(1, 1)?;
                0x0060 | self.within(ops[0], here, 5, 7)? as u16
            }
            Mid::Addfsr => {
                count(2, 2)?;
                let k = self.within(ops[1], here, -32, 31)? as u16;
                0x3100 | self.fsr(ops[0], here)? << 6 | (k & 0x3F)
            }
            Mid::Indirect(modify, offset) => {
                count(1, 1)?;
                let t = ops[0];
                if let Some((k, fsr)) = t.strip_suffix(']').and_then(|t| t.rsplit_once('[')) {
                    let k = self.within(k, here, -32, 31)? as u16;
                    offset | self.fsr(fsr, here)? << 6 | (k & 0x3F)
                } else {
                    let (fsr, mm) = if let Some(r) = t.strip_prefix("++") {
                        (r, 0)
                    } else if let Some(r) = t.strip_prefix("--") {
                        (r, 1)
                    } else if let Some(r) = t.strip_suffix("++") {
                        (r, 2)
                    } else if let Some(r) = t.strip_suffix("--") {
                        (r, 3)
                    } else {
                        return Err(format!("'{}' takes ++FSRn, --FSRn, FSRn++, FSRn-- or k[FSRn]", l.mnemonic));
                    };
                    modify | self.fsr(fsr, here)? << 2 | mm
                }
            }
        })
    }

    fn eval(&self, text: &str, here: u32) -> Result<i64, String> {
        self.eval_nested(text, here, 0)
    }

    fn eval_nested(&self, text: &str, here: u32, depth: u32) -> Result<i64, String> {
        if depth > 32 {
            return Err(format!("'{text}' refers to itself"));
        }
        let mut e = Expr { asm: self, rest: text, here, depth };
        let v = e.value()?;
        match e.rest.trim() {
            "" => Ok(v),
            junk => Err(format!("unexpected '{junk}' in '{text}'")),
        }
    }

    /// `text` as a value from `lo` to `hi`.
    fn within(&self, text: &str, here: u32, lo: i64, hi: i64) -> Result<u32, String> {
        let v = self.eval(text, here)?;
        if v < lo || v > hi {
            return Err(format!("'{text}' is {v}, outside {lo} to {hi}"));
        }
        Ok(v as u32)
    }

    /// A literal or data byte: `pic-as` keeps the low eight bits of whatever the expression gives.
    fn byte(&self, text: &str, here: u32) -> Result<u8, String> {
        Ok(self.eval(text, here)? as u8)
    }

    /// A destination, access or fast bit: one of the `names` `pic-as` takes in that place, or 0 or 1.
    fn flag(&self, text: &str, here: u32, names: &[(&str, u16)]) -> Result<u16, String> {
        match names.iter().find(|(n, _)| text.eq_ignore_ascii_case(n)) {
            Some(&(_, v)) => Ok(v),
            None => Ok(self.within(text, here, 0, 1)? as u16),
        }
    }

    /// The access bit: as written, otherwise 0 when the address is a constant in the access bank (as `pic-as`
    /// chooses). Called after the address has been read; `file` is the address as written.
    fn access_bit(&self, op: Option<&str>, addr: u32, file: &str, here: u32) -> Result<u16, String> {
        match op {
            Some(t) => {
                let a = self.flag(t, here, &[("a", 0), ("c", 0), ("b", 1)])?;
                if a == 0 && !self.reaches(addr, file) {
                    let what = format!(
                        "'{file}' is at {addr:#05x}, which is not in the access bank: the instruction uses {:#05x}",
                        self.access_address(addr)
                    );
                    self.warnings.borrow_mut().push((self.unit.get(), self.origin.get(), what));
                }
                Ok(a)
            }
            None => Ok(u16::from(self.floating.get() || !self.part.in_access(addr))),
        }
    }

    /// Whether an instruction with the access bit clear reaches what `file`, at `addr`, names. A number below 100h is the
    /// field of the instruction itself and means what it says, as does one the program has cut to a field.
    fn reaches(&self, addr: u32, file: &str) -> bool {
        if self.part.in_access(addr) {
            return true;
        }
        let words = || file.split(|c: char| !source::is_name(c)).filter(|w| !w.is_empty());
        let numbers = words().all(|w| w.starts_with(|c: char| c.is_ascii_digit()));
        let cut = file.contains('&') || words().any(|w| ["bankmask", "and", "low"].iter().any(|k| w.eq_ignore_ascii_case(k)));
        addr < 0x100 && (numbers || cut)
    }

    /// The address an instruction with the access bit clear reaches when given `addr`'s low byte.
    fn access_address(&self, addr: u32) -> u32 {
        let low = addr & 0xFF;
        let [ram, sfr] = self.part.access;
        if low < ram.1 - ram.0 { ram.0 + low } else { (sfr.0 & !0xFF) | low }
    }

    /// The words of the instruction or pseudo instruction `m`. `base` is where its section starts.
    fn instruction(&self, l: &Line, m: &str, base: u32) -> Result<Vec<u16>, String> {
        let pic16 = self.part.pic16();
        // `bsf LATA0` is `bsf BANKMASK(LATA), 0, a`
        let bit = matches!(if pic16 { mid(m) } else { None }, Some(Mid::Fb(_)))
            || matches!(if pic16 { None } else { kind(m) }, Some(Kind::Fba(_)));
        if bit
            && l.operands.len() == 1
            && let Some(&(addr, pos)) = self.part.bits.get(l.operands[0])
        {
            let (file, pos) = (addr.to_string(), pos.to_string());
            let mut operands = vec![file.as_str(), pos.as_str()];
            if !pic16 {
                operands.push(if self.part.in_access(addr) { "a" } else { "b" });
            }
            let full = Line {
                origin: l.origin,
                unit: l.unit,
                section: l.section,
                addr: l.addr,
                statement: l.statement,
                mnemonic: m.to_string(),
                operands,
            };
            return self.instruction(&full, m, base);
        }
        if pseudo(m, pic16, self.part.paged).is_none() {
            // `lines` holds only mnemonics the tables know
            return if pic16 {
                self.encode16(l, mid(m).expect("known mnemonic")).map(|w| vec![w])
            } else {
                self.encode(l, kind(m).expect("known mnemonic"))
            };
        }
        if l.operands.len() != 1 {
            return Err(format!("'{m}' takes one operand"));
        }
        let v = self.within(l.operands[0], l.addr, 0, 0x1F_FFFF)?;
        // `movlp` with the high byte of a program address
        let page = |a: u32| 0x3180 | ((a >> 8) & 0x7F) as u16;
        Ok(match (m, pic16) {
            ("banksel", false) => vec![0x0100 | ((v >> 8) as u16 & if self.part.wide() { 0x3F } else { 0x0F })],
            ("banksel", true) => {
                let (movlb, mask) = if self.part.core == (Core::Pic16 { banks64: true }) { (0x0140, 63) } else { (0x0020, 31) };
                vec![movlb | ((v >> 7) as u16 & mask)]
            }
            ("pagesel", false) => vec![],
            ("pagesel", true) => vec![page(v)],
            // `call`, `goto`
            (_, false) => self.encode(l, if m == "fcall" { Kind::Call } else { Kind::Goto })?,
            ("ljmp", true) if !self.part.paged => vec![0x2800 | (v as u16 & 0x7FF)],
            // the page of the section is selected again after
            (_, true) => vec![page(v), if m == "fcall" { 0x2000 } else { 0x2800 } | (v as u16 & 0x7FF), page(base)],
        })
    }

    fn encode(&self, l: &Line, k: Kind) -> Result<Vec<u16>, String> {
        let (ops, here) = (&l.operands, l.addr);
        let count = |lo: usize, hi: usize| {
            if (lo..=hi).contains(&ops.len()) { Ok(()) } else { Err(format!("'{}' takes {lo} to {hi} operands", l.mnemonic)) }
        };
        let file = |t: &str| {
            self.floating.set(false);
            self.within(t, here, 0, 0x3FFF)
        };
        let branch_to = |t: &str| -> Result<u32, String> {
            let v = self.within(t, here, 0, 0x1F_FFFF)?;
            if v % 2 != 0 {
                return Err(format!("'{t}' is not on a word boundary"));
            }
            Ok(v / 2)
        };
        Ok(match k {
            Kind::Inherent(w) => {
                count(0, 0)?;
                vec![w]
            }
            Kind::Fda(base) => {
                count(1, 3)?;
                let f = file(ops[0])?;
                let d = match ops.get(1) {
                    Some(t) => self.flag(t, here, DESTINATION)?,
                    None => 1,
                };
                let a = self.access_bit(ops.get(2).copied(), f, ops[0], here)?;
                vec![base | (d << 9) | (a << 8) | (f as u16 & 0xFF)]
            }
            Kind::Fa(base) => {
                count(1, 2)?;
                let f = file(ops[0])?;
                let a = self.access_bit(ops.get(1).copied(), f, ops[0], here)?;
                vec![base | (a << 8) | (f as u16 & 0xFF)]
            }
            Kind::Fba(base) => {
                count(2, 3)?;
                let f = file(ops[0])?;
                let b = self.within(ops[1], here, 0, 7)? as u16;
                let a = self.access_bit(ops.get(2).copied(), f, ops[0], here)?;
                vec![base | (b << 9) | (a << 8) | (f as u16 & 0xFF)]
            }
            Kind::Literal(base) => {
                count(1, 1)?;
                vec![base | u16::from(self.byte(ops[0], here)?)]
            }
            Kind::Branch(base, bits) => {
                count(1, 1)?;
                let target = self.within(ops[0], here, 0, 0x1F_FFFF)?;
                let d = (i64::from(target) - i64::from(here) - 2) / 2;
                let half = 1i64 << (bits - 1);
                if target % 2 != 0 || !(-half..half).contains(&d) {
                    return Err(format!("'{}' cannot reach '{}'", l.mnemonic, ops[0]));
                }
                vec![base | (d as u16 & ((1u16 << bits) - 1))]
            }
            Kind::Fast(base) => {
                count(0, 1)?;
                let s = match ops.first() {
                    Some(t) => self.flag(t, here, FAST)?,
                    None => 0,
                };
                vec![base | s]
            }
            Kind::Goto => {
                count(1, 1)?;
                let n = branch_to(ops[0])?;
                vec![0xEF00 | (n as u16 & 0xFF), 0xF000 | (n >> 8) as u16]
            }
            Kind::Call => {
                count(1, 2)?;
                let n = branch_to(ops[0])?;
                let s = match ops.get(1) {
                    Some(t) => self.flag(t, here, FAST)?,
                    None => 0,
                };
                vec![0xEC00 | (s << 8) | (n as u16 & 0xFF), 0xF000 | (n >> 8) as u16]
            }
            Kind::Movff => {
                count(2, 2)?;
                let (s, d) = (self.within(ops[0], here, 0, 0xFFF)?, self.within(ops[1], here, 0, 0xFFF)?);
                vec![0xC000 | s as u16, 0xF000 | d as u16]
            }
            Kind::Movffl => {
                count(2, 2)?;
                if !self.part.wide() {
                    return Err("this part has no 'movffl'".into());
                }
                let (s, d) = (file(ops[0])?, file(ops[1])?);
                vec![0x0060 | (s >> 10) as u16, 0xF000 | ((s & 0x3FF) << 2 | d >> 12) as u16, 0xF000 | (d & 0xFFF) as u16]
            }
            Kind::Lfsr => {
                count(2, 2)?;
                let f = self.within(ops[0], here, 0, 2)? as u16;
                let (max, low) = if self.part.wide() { (0x3FFF, 10) } else { (0xFFF, 8) };
                let v = self.within(ops[1], here, 0, max)?;
                vec![0xEE00 | (f << 4) | (v >> low) as u16, 0xF000 | (v & ((1 << low) - 1)) as u16]
            }
            Kind::Movlb => {
                count(1, 1)?;
                let max = if self.part.wide() { 0x3F } else { 0x0F };
                vec![0x0100 | self.within(ops[0], here, 0, max)? as u16]
            }
            Kind::FsrLiteral(base) => {
                count(2, 2)?;
                if !self.part.wide() {
                    return Err(format!("'{}' needs the extended instruction set on this part", l.mnemonic));
                }
                let f = self.within(ops[0], here, 0, 2)? as u16;
                let v = self.within(ops[1], here, 0, 63)? as u16;
                vec![base | (f << 6) | v]
            }
        })
    }
}

/// The names `pic-as` takes for the destination bit, and for the shadow-register bit of `call` and `return`.
const DESTINATION: &[(&str, u16)] = &[("w", 0), ("f", 1)];
const FAST: &[(&str, u16)] = &[("f", 1)];

/// The bytes of the program by address.
#[derive(Default)]
struct Image(BTreeMap<u32, u8>);

/// A label the code generator numbers for its own branches.
fn temporary(name: &str) -> bool {
    name.starts_with("_L")
}

/// A label of the program, or a name it gives an address (`equ`).
pub struct Symbol {
    pub name: String,
    /// In the core's units: bytes on the PIC18, words on the PIC16 (an `equ`'s own value).
    pub value: u32,
    /// A label, as against an `equ`.
    pub code: bool,
}

/// An assembled program.
pub struct Assembled {
    image: Image,
    /// Sorted by value then name. The code generator's temporary labels (`_L1`) are left out.
    pub symbols: Vec<Symbol>,
    /// `(file, line, address, size)` of each run of instructions and `db` lines from one source line, in the order of the file. `file` indexes `files`.
    pub lines: Vec<(u32, u32, u32, u32)>,
    /// The files `#line` names; number 0 is the assembly file itself, with an empty name here.
    pub files: Vec<String>,
    /// What to tell the user, each with its place as an error has it.
    pub warnings: Vec<String>,
    /// The bytes of RAM the program's sections and reservations take.
    pub ram_used: u32,
}

impl Assembled {
    /// The Intel hex file.
    pub fn hex(&self) -> String {
        self.image.hex()
    }

    /// The runs of consecutive bytes: `(byte address in the hex file, bytes)`.
    pub fn runs(&self) -> Vec<(u32, Vec<u8>)> {
        let mut runs: Vec<(u32, Vec<u8>)> = Vec::new();
        for (&at, &b) in &self.image.0 {
            match runs.last_mut() {
                Some((start, bytes)) if *start + bytes.len() as u32 == at => bytes.push(b),
                _ => runs.push((at, vec![b])),
            }
        }
        runs
    }
}

impl Image {
    fn put(&mut self, at: u32, b: u8) -> Result<(), String> {
        match self.0.insert(at, b) {
            Some(_) => Err(format!("two values at address 0x{at:X}")),
            None => Ok(()),
        }
    }

    /// Intel hex as `pic-as` writes it: a run of consecutive bytes is cut into
    /// records of 16 from its start (not at 16-byte boundaries), and an extended linear address
    /// record precedes the first record of each other 64K page.
    fn hex(&self) -> String {
        fn record(out: &mut String, addr: u16, kind: u8, data: &[u8]) {
            let [hi, lo] = addr.to_be_bytes();
            out.push_str(&format!(":{:02X}{addr:04X}{kind:02X}", data.len()));
            let mut sum = (data.len() as u8).wrapping_add(hi).wrapping_add(lo).wrapping_add(kind);
            for &b in data {
                out.push_str(&format!("{b:02X}"));
                sum = sum.wrapping_add(b);
            }
            out.push_str(&format!("{:02X}\n", sum.wrapping_neg()));
        }
        let mut out = String::new();
        let mut upper = 0;
        let mut bytes = self.0.iter().peekable();
        while let Some((&start, &b)) = bytes.next() {
            let mut data = vec![b];
            while let Some(&(&a, &b)) = bytes.peek() {
                if a != start + data.len() as u32 || data.len() == 16 || a & 0xFFFF == 0 {
                    break;
                }
                data.push(b);
                bytes.next();
            }
            if start >> 16 != upper {
                upper = start >> 16;
                record(&mut out, 0, 4, &(upper as u16).to_be_bytes());
            }
            record(&mut out, start as u16, 0, &data);
        }
        record(&mut out, 0, 1, &[]);
        out
    }
}

/// An assembly module linked with the program: its name, and its text with the preprocessor's work done.
pub struct Module {
    pub name: String,
    pub text: String,
    /// What each `INCLUDE` of it, or of a file it includes, may name: `(the file found, its text)`.
    pub includes: HashMap<String, (String, String)>,
}

/// Assembles `text`, the code generator's output for the PIC18 or PIC16 `dev`, into Intel hex. Each error names its line.
pub fn assemble(text: &str, dev: &Device) -> Result<String, Vec<String>> {
    assemble_program(text, dev).map(|p| p.hex())
}

/// As [`assemble`], with what the debugger files need.
pub fn assemble_program(text: &str, dev: &Device) -> Result<Assembled, Vec<String>> {
    link(text, &[], &[], &[], dev)
}

/// The lines of one file, with where each is from: what `#line` says, else its place in the text. Comments are taken out.
fn read_lines(text: &str, own: u32, files: &mut Vec<String>) -> Vec<Source> {
    let mut block = false;
    let (mut file, mut number, mut at) = (own, 0u32, 0u32);
    let mut lines = Vec::new();
    for raw in text.lines() {
        number += 1;
        at += 1;
        let origin = Origin { file, line: number, at };
        // read here, not after `uncomment`: a path may hold `//` or `;`
        if let Some((n, name)) = raw.trim().strip_prefix("#line ").and_then(|r| r.split_once(' '))
            && let Ok(n) = n.parse::<u32>()
        {
            let name = name.trim().trim_matches('"');
            file = files.iter().position(|f| f == name).unwrap_or_else(|| {
                files.push(name.to_string());
                files.len() - 1
            }) as u32;
            number = n.saturating_sub(1);
        }
        let text = uncomment(raw, &mut block);
        if !text.trim().is_empty() {
            lines.push(Source { origin, text });
        }
    }
    lines
}

/// A section of one file.
struct Section<'a> {
    name: &'a str,
    unit: usize,
    /// The linker class that says where it may go; empty for an absolute one without.
    class: &'a str,
    absolute: bool,
    data: bool,
    reloc: u32,
    delta: u32,
    /// The location counter.
    here: u32,
    /// One past the highest location used.
    end: u32,
    /// The locations used, as `(from, to)`.
    used: Vec<(u32, u32)>,
    /// Where the linker puts it: 0 for an absolute one.
    base: u32,
    /// `(location, size)` of what `align` fills.
    pads: Vec<(u32, u32)>,
    /// `ovrld`: each file's part starts at the same address.
    overlaid: bool,
}

impl Section<'_> {
    /// How much an `align` at the address `at` filled.
    fn padding(&self, at: u32) -> u32 {
        let at = at - self.base;
        self.pads.iter().find(|p| p.0 == at).map_or(0, |p| p.1)
    }

    fn take(&mut self, size: u32) -> u32 {
        let at = self.here;
        self.here += size;
        self.end = self.end.max(self.here);
        match self.used.last_mut() {
            Some(last) if last.1 == at => last.1 = self.here,
            _ if size > 0 => self.used.push((at, self.here)),
            _ => {}
        }
        at
    }
}

/// The sections `<xc.inc>` declares, in its order, as `(name, class, data, reloc, delta)`.
fn predefined<'a>(dev: &Device, names: &'a [String], pic16: bool) -> Vec<(&'a str, &'a str, bool, u32, u32)> {
    let delta = if pic16 { 2 } else { 1 };
    let mut out: Vec<(&str, &str, bool, u32, u32)> =
        vec![if pic16 { ("udata_shr", "COMMON", true, 1, 1) } else { ("udata_acs", "COMRAM", true, 1, 1) }];
    let banks: Vec<(&str, &str, bool, u32, u32)> = names
        .iter()
        .enumerate()
        .filter_map(|(k, n)| n.split_once(' ').map(|(psect, class)| (k, psect, class)))
        .map(|(_, psect, class)| (psect, class, true, 1, 1))
        .collect();
    let any = ("udata", "RAM", true, 1, 1);
    if pic16 {
        out.push(any);
        out.extend(banks);
    } else {
        out.extend(banks);
        out.push(any);
    }
    let eeprom = dev.memory.eeprom.size > 0;
    out.push(("code", "CODE", false, if pic16 { 1 } else { 2 }, delta));
    out.push(("data", if pic16 { "STRCODE" } else { "CONST" }, false, if pic16 { 1 } else { 2 }, delta));
    if eeprom {
        out.push(("edata", "EEDATA", false, 1, delta));
    }
    out
}

/// `udata_bankN BANKN` for each bank with general purpose RAM of its own.
fn bank_sections(dev: &Device) -> Vec<String> {
    let mut banks: Vec<u8> = dev.memory.data.gpr.iter().map(|r| r.bank).collect();
    banks.sort_unstable();
    banks.dedup();
    banks.into_iter().filter(|b| place::class(dev, &format!("BANK{b}")).is_some()).map(|b| format!("udata_bank{b} BANK{b}")).collect()
}

/// The names in a list such as `GLOBAL a, b`.
fn name_list(rest: &str) -> impl Iterator<Item = &str> {
    rest.split(',').map(str::trim).filter(|n| !n.is_empty())
}

/// The items of a `db` or `dw`: a string in double quotes is one item for each of its characters.
fn items(operand: &str) -> Option<&str> {
    operand.strip_prefix('"')?.strip_suffix('"')
}

/// Each error with its place: the line of the program's own text, or the module and its line.
fn report(errors: Vec<(usize, Origin, String)>, modules: &[Module], files: &[String]) -> Vec<String> {
    errors
        .into_iter()
        .map(|(unit, o, e)| match unit {
            0 if o.at == 0 => e,
            0 => format!("line {}: {e}", o.at),
            _ if o.line == 0 => format!("{}: {e}", modules[unit - 1].name),
            _ => format!("{}: line {}: {e}", files[o.file as usize], o.line),
        })
        .collect()
}

/// A section put at an address by name, as the linker option `-Wl,-pNAME=ADDRESS` does: the address is in the units of
/// the section's location counter.
pub struct Pin {
    pub name: String,
    pub address: u32,
}

/// Assembles the program `text` with `modules` and links them for `dev`. `pins` place sections by name; `text` is empty
/// for a program that is all assembly. `reserved` are the data addresses
/// `(first, one past the last)` that the program's objects occupy and the modules' must stay clear of. An error in the
/// program's own text names its line there; one in a module names the module and its line.
pub fn link(text: &str, modules: &[Module], reserved: &[(u32, u32)], pins: &[Pin], dev: &Device) -> Result<Assembled, Vec<String>> {
    let part = Part::of(dev);
    let pic16 = part.pic16();
    let device = device_symbols(dev);
    let mut errors: Vec<(usize, Origin, String)> = Vec::new();

    // the files `#line` names (number 0 is the program's assembly file) and the modules
    let mut files: Vec<String> = vec![String::new()];
    let mut expanded: Vec<Vec<Source>> = Vec::new();
    {
        let constants = Asm {
            part: Part::of(dev),
            units: vec![],
            exports: HashMap::new(),
            unit: Cell::new(0),
            statement: Cell::new(0),
            floating: Cell::new(false),
            device: device.clone(),
            origin: Cell::new(Origin { file: 0, line: 0, at: 0 }),
            warnings: RefCell::default(),
        };
        let eval = |text: &str| {
            constants.floating.set(false);
            let v = constants.eval(text, 0)?;
            // nothing here but `$` has a place
            if constants.floating.get() { Err("'$' has no value here".to_string()) } else { Ok(v) }
        };
        for unit in 0..=modules.len() {
            let (own, text) = match unit.checked_sub(1) {
                None => (0, text),
                Some(m) => {
                    files.push(modules[m].name.clone());
                    (files.len() as u32 - 1, modules[m].text.as_str())
                }
            };
            let lines = read_lines(text, own, &mut files);
            let named = RefCell::new(&mut files);
            let include = |name: &str| {
                let (path, text) = modules.get(unit.checked_sub(1)?)?.includes.get(name)?;
                let mut files = named.borrow_mut();
                let number = files.iter().position(|f| f == path).unwrap_or_else(|| {
                    files.push(path.clone());
                    files.len() - 1
                }) as u32;
                Some(read_lines(text, number, &mut files))
            };
            let mut x = Expander::new(&eval, &include);
            x.expand(&lines, 0);
            errors.extend(x.errors.into_iter().map(|(o, e)| (unit, o, e)));
            expanded.push(x.out);
        }
    }

    let mut asm = Asm {
        part,
        units: expanded.iter().map(|_| Unit::default()).collect(),
        exports: HashMap::new(),
        unit: Cell::new(0),
        statement: Cell::new(0),
        floating: Cell::new(false),
        device,
        origin: Cell::new(Origin { file: 0, line: 0, at: 0 }),
        warnings: RefCell::default(),
    };
    let banks = bank_sections(dev);
    let predefined = predefined(dev, &banks, pic16);
    let mut sections: Vec<Section> = Vec::new();
    let mut lines: Vec<Line> = Vec::new();
    // labels in sections the linker places: `(unit, section, location, name)`
    let mut moving: Vec<(usize, usize, u32, &str)> = Vec::new();
    // what `DABS` reserves
    let mut dabs: Vec<(Space, u32, u32)> = Vec::new();
    // `CONFIG name = value`: the register's address and value, once symbols are known
    let mut config = Vec::new();

    for (unit, statements) in expanded.iter().enumerate() {
        asm.unit.set(unit);
        let first = sections.len();
        sections.extend(predefined.iter().map(|&(name, class, data, reloc, delta)| Section {
            name,
            unit,
            class,
            absolute: false,
            data,
            reloc,
            delta,
            here: 0,
            end: 0,
            used: vec![],
            base: 0,
            pads: vec![],
            overlaid: false,
        }));
        let mut current: Option<usize> = None;
        let mut defined: HashSet<&str> = HashSet::new();
        for (statement, source) in statements.iter().enumerate() {
            let origin = source.origin;
            macro_rules! error {
                ($($m:tt)*) => {
                    errors.push((unit, origin, format!($($m)*)))
                };
            }
            let (labels, line) = source::split_labels(source.text.trim());
            for name in labels {
                if name.starts_with(|c: char| c.is_ascii_digit()) {
                    error!("the built-in assembler has no temporary labels ('{name}:')");
                }
                if !defined.insert(name) || asm.units[unit].equs.contains_key(name) {
                    error!("'{name}' is defined twice");
                }
                if current.is_some_and(|s| sections[s].data) {
                    asm.units[unit].data.insert(name);
                }
                match current {
                    Some(s) if sections[s].absolute => {
                        let here = sections[s].here;
                        asm.units[unit].labels.insert(name, here);
                    }
                    Some(s) => moving.push((unit, s, sections[s].here, name)),
                    None => error!("'{name}:' is before the first PSECT"),
                }
            }
            if line.is_empty() {
                continue;
            }
            let (word, rest) = line.split_once(char::is_whitespace).map_or((line, ""), |(w, r)| (w, r.trim()));
            let mut lower = word.to_ascii_lowercase();
            let mut rest = rest;
            // `banksel(x)`
            if let Some((head, _)) = lower.split_once('(')
                && (head == "banksel" || head == "pagesel")
            {
                rest = line[head.len()..].trim();
                lower = head.to_string();
            }
            if let Some((second, value)) = rest.split_once(char::is_whitespace)
                && second.eq_ignore_ascii_case("equ")
            {
                asm.units[unit].defined_at.insert(word, statement);
                if asm.units[unit].equs.insert(word, value.trim()).is_some() || defined.contains(word) {
                    error!("'{word}' is defined twice");
                }
                continue;
            }
            match lower.as_str() {
                // the text a module is given has been preprocessed; the program's has only these
                "#include" if rest.contains("xc.inc") => {}
                "#line" => {}
                "warn" | "messg" => asm.warnings.borrow_mut().push((unit, origin, rest.trim_matches('"').to_string())),
                // memory the program uses without a section: `DABS space, address, bytes [, name]`
                "dabs" => {
                    let operands = split_operands(rest);
                    let number = |k: usize| operands.get(k).and_then(|t| asm.eval(t, 0).ok()).and_then(|v| u32::try_from(v).ok());
                    match (number(0), number(1), number(2), operands.len()) {
                        (Some(space @ (0 | 1)), Some(at), Some(size), 3 | 4) if space == 1 || !pic16 => {
                            dabs.push((if space == 1 { Space::Data } else { Space::Program }, at, at.saturating_add(size)));
                            if let Some(&name) = operands.get(3) {
                                if asm.units[unit].equs.insert(name, operands[1]).is_some() || defined.contains(name) {
                                    error!("'{name}' is defined twice");
                                }
                                asm.units[unit].defined_at.insert(name, statement);
                                if space == 1 {
                                    asm.units[unit].data.insert(name);
                                }
                            }
                        }
                        _ => error!(
                            "the built-in assembler takes 'DABS space, address, bytes [, name]' for data memory (space 1){}",
                            if pic16 { "" } else { " and program memory (space 0)" }
                        ),
                    }
                }
                // `line` and `file` change only what `pic-as` says in its debug information
                "line" | "file" | "end" | "signat" | "callstack" | "list" | "nolist" | "title" | "subtitle" | "page" | "pagelen"
                | "pagewidth" | "asmopt" | "opt" | "expand" | "noexpand" | "cond" | "nocond" | "processor" | "errorlevel" => {}
                "error" => error!("{rest}"),
                "global" | "extrn" | "public" => asm.units[unit].globals.extend(name_list(rest)),
                "config" => match rest.split_once('=') {
                    Some((name, value)) => config.push((unit, origin, name.trim(), value.trim())),
                    None => error!("CONFIG needs 'name = value'"),
                },
                "psect" => {
                    let mut flags = rest.split(',').map(str::trim);
                    let name = flags.next().unwrap_or("");
                    let s = sections[first..].iter().position(|s| s.name == name).map_or_else(
                        || {
                            sections.push(Section {
                                name,
                                unit,
                                class: "",
                                absolute: false,
                                data: false,
                                reloc: 1,
                                delta: 1,
                                here: 0,
                                end: 0,
                                used: vec![],
                                base: 0,
                                pads: vec![],
                                overlaid: false,
                            });
                            sections.len() - 1
                        },
                        |k| first + k,
                    );
                    current = Some(s);
                    for flag in flags {
                        let (key, value) = flag.split_once('=').map_or((flag, ""), |(k, v)| (k.trim(), v.trim()));
                        let number = || asm.eval(value, 0).ok().and_then(|v| u32::try_from(v).ok());
                        match key.to_ascii_lowercase().as_str() {
                            "class" => sections[s].class = value,
                            "abs" => sections[s].absolute = true,
                            "space" => sections[s].data = value == "1" || value.eq_ignore_ascii_case("SPACE_DATA"),
                            "reloc" => sections[s].reloc = number().unwrap_or(1),
                            "delta" => sections[s].delta = number().unwrap_or(1),
                            // the order `pic-as` then places in is not one rule that has been worked out, and on the PIC16
                            // it decides the page
                            "with" => error!(
                                "the built-in assembler does not have the PSECT flag 'with': --pic-as PATH assembles with pic-as, which does"
                            ),
                            "ovrld" => sections[s].overlaid = true,
                            "global" | "local" | "noexec" | "merge" | "keep" | "pure" | "note" | "optim" | "inline" | "split"
                            | "lowdata" | "size" => {}
                            _ => error!("the built-in assembler does not have the PSECT flag '{flag}'"),
                        }
                    }
                }
                _ => {
                    let Some(s) = current else {
                        error!("'{line}' is before the first PSECT");
                        continue;
                    };
                    let data = sections[s].data;
                    let mut push = |sections: &mut Vec<Section>, mnemonic: String, operands: Vec<_>, size: u32| {
                        let addr = sections[s].take(size);
                        lines.push(Line { origin, unit, section: s, addr, statement, mnemonic, operands });
                    };
                    match lower.as_str() {
                        "org" => match asm.eval(rest, sections[s].here) {
                            Ok(v) if (0..0x40_0000).contains(&v) => sections[s].here = v as u32,
                            Ok(v) => error!("'ORG {v}' is not an address"),
                            Err(e) => error!("{e}"),
                        },
                        "ds" => match asm.eval(rest, sections[s].here) {
                            Ok(v) if (0..0x40_0000).contains(&v) => {
                                sections[s].take(v as u32);
                            }
                            Ok(v) => error!("'DS {v}' is not a size"),
                            Err(e) => error!("{e}"),
                        },
                        "align" => match asm.eval(rest, sections[s].here) {
                            Ok(v) if v > 0 && v < 0x1_0000 => {
                                let pad = sections[s].here.next_multiple_of(v as u32) - sections[s].here;
                                // program memory is filled with `nop`
                                if data {
                                    sections[s].take(pad);
                                } else {
                                    let here = sections[s].here;
                                    sections[s].pads.push((here, pad));
                                    push(&mut sections, "zero".into(), vec![], pad);
                                }
                            }
                            Ok(v) => error!("'ALIGN {v}' is not a boundary"),
                            Err(e) => error!("{e}"),
                        },
                        _ if data => error!("'{line}' puts bytes in data memory: the built-in assembler reserves it with DS"),
                        "db" | "dw" | "ddw" => {
                            let operands = split_operands(rest);
                            let count: usize = operands.iter().map(|t| items(t).map_or(1, |text| text.chars().count())).sum();
                            // a word is two bytes on the PIC18, one address on the PIC16; a double word is four bytes
                            let size = count as u32
                                * match lower.as_str() {
                                    "ddw" => {
                                        if pic16 {
                                            2
                                        } else {
                                            4
                                        }
                                    }
                                    "dw" if !pic16 => 2,
                                    _ => 1,
                                };
                            let mnemonic = if lower == "db" && sections[s].name.starts_with("fixed") { "dbx".to_string() } else { lower };
                            push(&mut sections, mnemonic, operands, size);
                        }
                        _ => {
                            // `tblrd *+` is one mnemonic
                            let (mnemonic, rest) =
                                if lower == "tblrd" || lower == "tblwt" { (lower + &rest.replace(' ', ""), "") } else { (lower, rest) };
                            let size = pseudo(&mnemonic, pic16, asm.part.paged)
                                .or_else(|| if pic16 { mid(&mnemonic).map(|_| 1) } else { kind(&mnemonic).map(size_of) });
                            match size {
                                Some(size) => push(&mut sections, mnemonic, split_operands(rest), size),
                                None => error!("the built-in assembler does not know '{line}'"),
                            }
                        }
                    }
                }
            }
        }
    }

    // the sections the linker places, clear of the absolute ones and of what is reserved
    let mut taken: [Taken; 3] = Default::default();
    taken[Space::Data as usize].keep(reserved);
    for s in sections.iter().filter(|s| s.absolute) {
        let space = place::class(dev, s.class).map_or(if s.data { Space::Data } else { Space::Program }, |c| c.space);
        taken[space as usize].keep(&s.used);
    }
    for &(space, from, to) in &dabs {
        // memory is filled around it as around a section placed by `-p`
        if !taken[space as usize].pin(from, to) {
            taken[space as usize].keep(&[(from, to)]);
        }
    }
    // then those named on the command line: each file's part of one follows the last, from the address given
    let mut pinned = vec![false; sections.len()];
    let none = Origin { file: 0, line: 0, at: 0 };
    for pin in pins {
        let mut at = pin.address;
        let parts: Vec<usize> = (0..sections.len()).filter(|&k| sections[k].name == pin.name).collect();
        if parts.is_empty() {
            errors.push((0, none, format!("-Wl,-p{}: no file has a section of that name", pin.name)));
        }
        for k in parts {
            let used = sections[k].end > 0 || moving.iter().any(|m| m.1 == k);
            let s = &mut sections[k];
            pinned[k] = true;
            if !used {
                continue;
            }
            let space = place::class(dev, s.class).map_or(if s.data { Space::Data } else { Space::Program }, |c| c.space);
            // the address is that of the hex file (for the PIC16's EEPROM, words from its start there), and the part has to
            // have that memory: `pic-as` takes any address, and the bytes end up in the wrong memory or in none
            let to = u64::from(at) + u64::from(s.end);
            let within = |from: u32, end: u32| at >= from && to <= u64::from(end);
            let fits = match space {
                Space::Program => within(0, dev.memory.program.size),
                Space::Data => place::ram(dev).iter().any(|&(from, end)| within(from, end)),
                Space::Eeprom => within(dev.memory.eeprom.start, dev.memory.eeprom.start + dev.memory.eeprom.size),
            };
            // the PIC16 counts what is taken of its EEPROM from the start of it
            let offset = if fits && space == Space::Eeprom && pic16 { at - dev.memory.eeprom.start } else { at };
            let why = if s.overlaid {
                Some("is overlaid ('ovrld'): the built-in assembler does not place it with -Wl,-p")
            } else if s.absolute {
                Some("is absolute: -Wl,-p cannot move it")
            } else if space == Space::Program && pic16 && s.delta != 2 {
                Some("is in program memory: it needs 'delta=2'")
            } else if at == pin.address && at % s.reloc.max(1) != 0 {
                Some("has an address off its 'reloc' boundary")
            } else if !fits {
                Some("does not fit in the part's memory at that address")
            } else if !taken[space as usize].pin(offset, offset + s.end) {
                Some("would overlap what is already there")
            } else {
                None
            };
            if let Some(why) = why {
                errors.push((s.unit, none, format!("the section '{}' {why}", s.name)));
                continue;
            }
            s.base = at;
            // as `pic-as` does (measured): on the PIC18 a part with `reloc=2` is padded to a word, so that the next does
            // not start in the middle of one; with any other `reloc`, and on the PIC16, the next follows at once
            at += if !pic16 && s.reloc == 2 { s.end.next_multiple_of(2) } else { s.end };
        }
    }
    let mut pieces: Vec<Piece> = Vec::new();
    let mut placed_sections = Vec::new();
    // the files' parts of an overlaid section after the first, which go where the first goes
    let mut laid_over: Vec<(usize, usize)> = Vec::new();
    for (k, s) in sections.iter().enumerate() {
        let class = place::class(dev, s.class);
        if !s.absolute && !pinned[k] && (s.end > 0 || moving.iter().any(|m| m.1 == k)) {
            let at = lines.iter().find(|l| l.section == k).map_or(Origin { file: 0, line: 0, at: 0 }, |l| l.origin);
            match class {
                None if s.class.is_empty() => errors.push((
                    s.unit,
                    at,
                    format!("the section '{}' has no class to place it by: it is not one `<xc.inc>` declares for this part", s.name),
                )),
                None => errors.push((s.unit, at, format!("the built-in assembler does not have the class '{}' of '{}'", s.class, s.name))),
                Some(class) if class.space == Space::Program && pic16 && s.delta != 2 => {
                    errors.push((s.unit, at, format!("the section '{}' is in program memory: it needs 'delta=2'", s.name)));
                }
                Some(class) => {
                    let first = if s.overlaid {
                        placed_sections.iter().position(|&j: &usize| sections[j].overlaid && sections[j].name == s.name)
                    } else {
                        None
                    };
                    match first {
                        Some(p) => {
                            if sections[placed_sections[p]].class != s.class {
                                errors.push((
                                    s.unit,
                                    at,
                                    format!(
                                        "the overlaid section '{}' has two classes, '{}' and '{}'",
                                        s.name, sections[placed_sections[p]].class, s.class
                                    ),
                                ));
                            }
                            // data only: two files cannot both put bytes in one place
                            if class.space != Space::Data && s.end > 0 && pieces[p].size > 0 {
                                errors.push((s.unit, at, format!("two files put bytes in the overlaid section '{}'", s.name)));
                            }
                            let p: &mut Piece = &mut pieces[p];
                            p.size = p.size.max(s.end);
                            p.align = p.align.max(s.reloc);
                            laid_over.push((
                                k,
                                placed_sections.iter().position(|&j| sections[j].overlaid && sections[j].name == s.name).unwrap_or(0),
                            ));
                        }
                        None => {
                            placed_sections.push(k);
                            pieces.push(Piece { class, size: s.end, align: s.reloc, unit: s.unit, declared: k });
                        }
                    }
                }
            }
        }
    }
    match place::place(&pieces, &mut taken) {
        Ok(bases) => {
            for ((&k, base), piece) in placed_sections.iter().zip(bases).zip(&pieces) {
                // EEPROM sections of the PIC16 are placed by their offsets
                let eeprom = if piece.class.space == Space::Eeprom && pic16 { dev.memory.eeprom.start } else { 0 };
                sections[k].base = base + eeprom;
            }
            for &(k, p) in &laid_over {
                sections[k].base = sections[placed_sections[p]].base;
            }
        }
        Err(k) => {
            let s = &sections[placed_sections[k]];
            errors.push((
                s.unit,
                Origin { file: 0, line: 0, at: 0 },
                format!("no room for the section '{}' ({} of class {})", s.name, s.end, s.class),
            ));
        }
    }
    // without addresses for the sections, nothing further would mean anything
    if !errors.is_empty() {
        return Err(report(errors, modules, &files));
    }
    for &(unit, s, at, name) in &moving {
        asm.units[unit].labels.insert(name, sections[s].base + at);
    }
    for l in &mut lines {
        l.addr += sections[l.section].base;
    }
    // the names each file shares
    for unit in 0..asm.units.len() {
        let u = &asm.units[unit];
        let shared: Vec<&str> = u.globals.iter().copied().filter(|n| u.labels.contains_key(n) || u.equs.contains_key(n)).collect();
        for name in shared {
            if asm.exports.insert(name, unit).is_some() {
                errors.push((unit, Origin { file: unit as u32, line: 0, at: 0 }, format!("'{name}' is defined in two files")));
            }
        }
    }

    // a PIC16 word is two bytes of the hex file, low byte first
    let unit = if pic16 { 2 } else { 1 };
    let mut image = Image::default();
    let mut placed = Vec::new();
    // the lines of the data of objects placed with `__at`, which `pic-as` lists after the code's
    let mut tables = Vec::new();
    for l in &lines {
        asm.unit.set(l.unit);
        asm.statement.set(l.statement);
        asm.origin.set(l.origin);
        let words = |w: Vec<u16>| w.iter().flat_map(|w| w.to_le_bytes()).collect::<Vec<u8>>();
        // the values of a `db` or `dw`
        let values = || {
            let mut out = Vec::new();
            for t in &l.operands {
                match items(t) {
                    Some(text) => out.extend(text.chars().map(|c| u32::from(c) as i64)),
                    None => out.push(asm.eval(t, l.addr)?),
                }
            }
            Ok::<Vec<i64>, String>(out)
        };
        let bytes = match (pic16, l.mnemonic.as_str()) {
            (true, "db" | "dbx") => values().map(|v| words(v.into_iter().map(|x| u16::from(x as u8)).collect())),
            (true, "dw") => values().map(|v| words(v.into_iter().map(|x| x as u16 & 0x3FFF).collect())),
            (false, "db" | "dbx") => values().map(|v| v.into_iter().map(|x| x as u8).collect()),
            (false, "dw") => values().map(|v| words(v.into_iter().map(|x| x as u16).collect())),
            (true, "ddw") => values().map(|v| v.into_iter().flat_map(|x| (x as u32).to_le_bytes()).collect()),
            (false, "ddw") => values().map(|v| v.into_iter().flat_map(|x| (x as u32).to_le_bytes()).collect()),
            (_, "zero") => Ok(vec![0; (sections[l.section].padding(l.addr) * unit) as usize]),
            (_, m) => asm.instruction(l, m, sections[l.section].base).map(words),
        };
        let stored = bytes.and_then(|bytes| {
            let Origin { file, line, .. } = l.origin;
            // as `pic-as`, one entry for the instructions of one source line that follow one another
            let size = bytes.len() as u32 / unit;
            let lines = if l.mnemonic == "dbx" { &mut tables } else { &mut placed };
            match lines.last_mut() {
                _ if size == 0 => {}
                Some((f, n, at, length)) if *f == file && *n == line && *at + *length == l.addr => *length += size,
                _ => lines.push((file, line, l.addr, size)),
            }
            bytes.iter().enumerate().try_for_each(|(k, &b)| image.put(l.addr * unit + k as u32, b))
        });
        if let Err(e) = stored {
            errors.push((l.unit, l.origin, e));
        }
    }

    // As `pic-as`: when any configuration register is set, the others are written with their unprogrammed values.
    let (field, id_step) = if pic16 { (0x3FFF, 1) } else { (0xFF, dev.id_location_bytes()) };
    let ids = &dev.memory.user_id;
    // a configuration register is one byte on the PIC18 (an ID location one or two) and one word on the PIC16
    let word = |image: &mut Image, at: u32, v: u32, bytes: u32| {
        v.to_le_bytes().iter().take(bytes as usize).enumerate().try_for_each(|(k, &b)| image.put(at * unit + k as u32, b))
    };
    // each register named, with its value and which of its bits a line has given
    let mut words: BTreeMap<u32, (u32, u32)> = BTreeMap::new();
    // the file whose `CONFIG` lines these are
    let mut configured = None;
    for (from, origin, name, value) in config {
        asm.unit.set(from);
        // `register = number` or `setting = name or number`; names are as `pic-as` takes them, in their own case
        let register = dev.config.iter().find(|c| c.name == name);
        let setting = || dev.config.iter().find_map(|c| c.fields.iter().find(|f| f.name == name).map(|f| (c, f)));
        // of two settings with one name `pic-as` takes the later (the PIC18F46K22 has two `FOSC = RC`)
        let found = match register {
            Some(c) => Some((c, asm.within(value, 0, 0, field).map(|v| (v, field as u32)))),
            None => setting().map(|(c, f)| {
                let mask = (1u32 << f.width) - 1;
                let given = match f.settings.iter().rfind(|s| s.name == value) {
                    Some(s) => Ok(s.value),
                    None => asm.within(value, 0, 0, i64::from(mask)).map_err(|_| {
                        let names: Vec<&str> = f.settings.iter().map(|s| s.name.as_str()).collect();
                        format!("'{value}' is not a value of {name} (values: {})", names.join(", "))
                    }),
                };
                (c, given.map(|v| (v << f.pos, mask << f.pos)))
            }),
        };
        let result = if let Some((c, given)) = found {
            // `pic-as` writes one set of configuration words and cannot merge two
            if configured.replace(from).is_some_and(|other| other != from) {
                Err("CONFIG lines in two files: give them in one (the program's #pragma config is one)".to_string())
            } else {
                given.and_then(|(v, bits)| {
                    let (word, set) = words.entry(c.addr).or_insert((c.default, 0));
                    if (*word ^ v) & *set & bits != 0 {
                        return Err(format!("'{name} = {value}' changes what an earlier CONFIG line set"));
                    }
                    *word = (*word & !bits) | v;
                    *set |= bits;
                    Ok(())
                })
            }
        } else if let Some(n) = name.strip_prefix("IDLOC").and_then(|n| n.parse::<u32>().ok()).filter(|n| n * id_step < ids.size) {
            // `pic-as` keeps the bits an ID word has
            let (mask, bytes) = match (pic16, id_step) {
                (true, _) => (0x3FFF, 2),
                (false, 1) => (0xFF, 1),
                _ => (0xFFFF, 2),
            };
            asm.within(value, 0, 0, 0xFFFF).and_then(|v| word(&mut image, ids.start + n * id_step, v & mask, bytes))
        } else {
            Err(format!("the device has no configuration register or setting '{name}'"))
        };
        if let Err(e) = result {
            errors.push((from, origin, e));
        }
    }
    if configured.is_some() {
        for &(addr, default) in &asm.part.config {
            let v = words.get(&addr).map_or(default, |w| w.0);
            if let Err(e) = word(&mut image, addr, v, unit) {
                errors.push((0, Origin { file: 0, line: 0, at: 0 }, e));
            }
        }
    }

    if !errors.is_empty() {
        return Err(report(errors, modules, &files));
    }
    // the program's labels and objects (`C_name equ address`, and their source names under `-g`), and what modules share
    let mut symbols: Vec<Symbol> = Vec::new();
    for (k, u) in asm.units.iter().enumerate() {
        asm.unit.set(k);
        // a program that is all assembly has every label of its files
        // (but not the names a macro's `LOCAL` makes)
        let shown = |n: &str| if k == 0 { !temporary(n) } else { (text.is_empty() && !n.starts_with("??")) || u.globals.contains(n) };
        symbols.extend(u.labels.iter().filter(|(n, _)| shown(n)).map(|(&n, &value)| Symbol {
            name: n.into(),
            value,
            code: !u.data.contains(n),
        }));
        // (a `$` in an `equ` is the place it is used, so such a name has no one value)
        symbols.extend(
            u.equs
                .iter()
                .filter(|(n, e)| (k == 0 || u.globals.contains(*n)) && !e.contains('$'))
                .filter_map(|(&n, e)| Some(Symbol { name: n.into(), value: asm.eval(e, 0).ok()? as u32, code: false })),
        );
    }
    symbols.sort_by(|a, b| (a.value, &a.name).cmp(&(b.value, &b.name)));
    placed.append(&mut tables);
    let mut said = report(asm.warnings.take(), modules, &files);
    let mut seen = HashSet::new();
    said.retain(|w| seen.insert(w.clone()));
    let ram_used = taken[Space::Data as usize].within(&place::ram(dev));
    Ok(Assembled { image, symbols, lines: placed, files, warnings: said, ram_used })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(device: &str, body: &str) -> Result<String, Vec<String>> {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("../../devices/{device}.toml"));
        let dev = Device::load(&path).unwrap();
        let delta = if dev.device.family == "pic16e" { 2 } else { 1 };
        assemble(&format!("#include <xc.inc>\nPSECT code,class=CODE,abs,delta={delta}\n    ORG 0x0000\n{body}\n    END\n"), &dev)
    }

    /// The data bytes of the first record.
    fn first(hex: &str) -> &str {
        let line = hex.lines().next().unwrap();
        &line[9..line.len() - 2]
    }

    // the expected bytes are what pic-as writes for the same lines
    #[test]
    fn pic18_words() {
        let hex = run("18F27Q10", "movwf 0x20\n movwf 0x600\n addwf 0x20\n bsf 0x25, 3\n retfie\n here: bra here").unwrap();
        assert_eq!(first(&hex), "206E006F20262586 1000FFD7".replace(' ', ""));
    }

    #[test]
    fn q41_wide_operands() {
        let hex = run("18F16Q41", "lfsr 1, 0x123F\n movlb 0x25\n movffl 0x1234, 0x2345").unwrap();
        assert_eq!(first(&hex), "14EE3FF225016400D2F845F3");
        assert!(run("18F27Q10", "movlb 0x25").is_err());
    }

    #[test]
    fn pic16_words() {
        let hex = run("16F18345", "movwf 0x120\n moviw ++FSR1\n movwi FSR0--\n moviw -3[FSR1]\n addfsr FSR1, -3\n movlb 1").unwrap();
        assert_eq!(first(&hex), "A000 1400 1B00 7D3F 7D31 2100".replace(' ', ""));
        assert_eq!(first(&run("16F18056", "movlb 1").unwrap()), "4101");
    }

    #[test]
    fn only_the_pic16_gives_products_rank_after_a_sum() {
        let literal = |device: &str, e: &str| {
            let hex = run(device, &format!(" movlw {e}")).unwrap();
            u8::from_str_radix(&first(&hex)[0..2], 16).unwrap()
        };
        assert_eq!((literal("18F27Q10", "10-2*3"), literal("16F18345", "10-2*3")), (24, 4));
        assert_eq!((literal("18F27Q10", "2+3*4+1"), literal("16F18345", "2+3*4+1")), (21, 15));
    }

    #[test]
    fn expressions_rank_as_in_pic_as() {
        // each line's literal, as pic-as gives it: C would rank several of them differently
        let cases = [
            ("6^3&1", 1),
            ("6|1^3", 4),
            ("1|6&3", 3),
            ("1 shl 2 + 1", 5),
            ("12>>1+1", 7),
            ("1+2<<1", 6),
            ("6 and 3 + 1", 3),
            ("2+3*4", 20),
            ("1 shl 2*2", 8),
            ("1|1 shl 2", 4),
            ("high 0x12FF*2", 0x24),
            ("not 5+1", 0xFB),
            ("300", 44),
            ("17q", 15),
            ("17O", 15),
            ("1111B", 15),
            ("LOW 0x1234", 0x34),
            ("5 MOD 3", 2),
            ("-1 shr 4", 0xFF),
        ];
        let body: String = cases.iter().map(|(e, _)| format!(" movlw {e} // c\n /* d\n */\n")).collect();
        let hex = run("18F27Q10", &body).unwrap();
        let bytes: Vec<u8> = hex
            .lines()
            .filter(|l| &l[7..9] == "00")
            .flat_map(|l| (9..l.len() - 2).step_by(2).map(move |i| u8::from_str_radix(&l[i..i + 2], 16).unwrap()))
            .collect();
        let literals: Vec<(&str, u8)> = cases.iter().zip(bytes.iter().step_by(2)).map(|((e, _), &b)| (*e, b)).collect();
        assert_eq!(literals, cases);
    }

    #[test]
    fn what_it_cannot_assemble_is_an_error() {
        for body in [
            "banksel",
            "movlw nowhere",
            "PSECT udata\n nop",
            "bz 0x400",
            "movlw f",
            "nop\n ORG 0\n nop",
            "movlw 1010b",
            "1:\n bra 1b",
            "movlw 1 or 2",
            "PSECT s\n nop",
            "PSECT s,class=NOWHERE\n nop",
            "IF 1\n nop",
            "ENDIF",
            "REPT 2\n nop",
            "m MACRO\n m\n ENDM\n m",
            "IF here\n ENDIF\n here: nop",
            "global x\n call x",
            "CONFIG nothing = OFF",
            "CONFIG WDTE = NOPE",
            "CONFIG wdte = OFF",
            "CONFIG WDTE = 9",
            "CONFIG WDTE = OFF\n CONFIG WDTE = ON",
            "CONFIG CONFIG3L = 0xFF\n CONFIG WDTE = OFF",
            "IF $ > 0\n ENDIF",
            "REPT 8-($ and 7)\n ENDM",
            "ORG -2\n nop",
            "m MACRO\n m\n m\n ENDM\n m",
        ] {
            assert!(run("18F27Q10", body).is_err(), "{body}");
        }
    }
}
