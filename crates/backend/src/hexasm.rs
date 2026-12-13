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

use devdesc::Device;
use std::collections::{BTreeMap, HashMap};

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
    no: usize,
    /// Location counter: a byte address on the PIC18, a word address on the PIC16.
    addr: u32,
    mnemonic: String,
    operands: Vec<&'a str>,
}

struct Asm<'a> {
    part: Part,
    /// `equ` names and their expressions, evaluated when used.
    equs: HashMap<&'a str, &'a str>,
    /// Location of each label, in the units of the location counter.
    labels: HashMap<&'a str, u32>,
    /// Register names of the device and the names made from their bit fields.
    device: HashMap<String, u32>,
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
            for (suffix, value) in [("POSN", u32::from(f.pos)), ("POSITION", u32::from(f.pos)), ("SIZE", u32::from(f.width)), ("LENGTH", u32::from(f.width)), ("MASK", mask)] {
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
const OPERATORS: &[&str] = &["+", "-", "*", "/", "mod", "<<", ">>", "shl", "shr", "and", "&", "|", "^"];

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

    fn symbol(&mut self, name: &str) -> Result<i64, String> {
        if let Some(&a) = self.asm.labels.get(name) {
            return Ok(i64::from(a));
        }
        if let Some(text) = self.asm.equs.get(name) {
            return self.asm.eval_nested(text, self.here, self.depth + 1);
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

    /// The access bit: as written, otherwise 0 when the address is in the access bank (as `pic-as` chooses).
    fn access_bit(&self, op: Option<&str>, addr: u32, here: u32) -> Result<u16, String> {
        match op {
            Some(t) => self.flag(t, here, &[("a", 0), ("c", 0), ("b", 1)]),
            None => Ok(u16::from(!self.part.in_access(addr))),
        }
    }

    fn encode(&self, l: &Line, k: Kind) -> Result<Vec<u16>, String> {
        let (ops, here) = (&l.operands, l.addr);
        let count = |lo: usize, hi: usize| {
            if (lo..=hi).contains(&ops.len()) { Ok(()) } else { Err(format!("'{}' takes {lo} to {hi} operands", l.mnemonic)) }
        };
        let file = |t: &str| self.within(t, here, 0, 0x3FFF);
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
                let a = self.access_bit(ops.get(2).copied(), f, here)?;
                vec![base | (d << 9) | (a << 8) | (f as u16 & 0xFF)]
            }
            Kind::Fa(base) => {
                count(1, 2)?;
                let f = file(ops[0])?;
                let a = self.access_bit(ops.get(1).copied(), f, here)?;
                vec![base | (a << 8) | (f as u16 & 0xFF)]
            }
            Kind::Fba(base) => {
                count(2, 3)?;
                let f = file(ops[0])?;
                let b = self.within(ops[1], here, 0, 7)? as u16;
                let a = self.access_bit(ops.get(2).copied(), f, here)?;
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

/// Assembles `text`, the code generator's output for the PIC18 or PIC16 `dev`, into Intel hex. Each error names its line.
pub fn assemble(text: &str, dev: &Device) -> Result<String, Vec<String>> {
    assemble_program(text, dev).map(|p| p.hex())
}

/// As [`assemble`], with what the debugger files need.
pub fn assemble_program(text: &str, dev: &Device) -> Result<Assembled, Vec<String>> {
    let mut asm = Asm { part: Part::of(dev), equs: HashMap::new(), labels: HashMap::new(), device: device_symbols(dev) };
    let mut errors = Vec::new();
    let mut lines = Vec::new();
    // the files `#line` names (number 0 is the assembly file) and, for each physical line, the file and line it counts as
    let mut files: Vec<String> = vec![String::new()];
    let mut origin: Vec<(u32, u32)> = Vec::new();
    let (mut file, mut number) = (0u32, 0u32);
    for raw in text.lines() {
        number += 1;
        origin.push((file, number));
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
    }
    // `CONFIG name = value`: the register's address and value, once symbols are known
    let mut config = Vec::new();
    // the location counter of each section
    let mut sections: HashMap<&str, u32> = HashMap::new();
    let mut section = "";
    let mut here = 0u32;
    let pic16 = asm.part.pic16();
    let mut block = false;
    let source: Vec<String> = text.lines().map(|l| uncomment(l, &mut block)).collect();

    for (i, raw) in source.iter().enumerate() {
        let no = i + 1;
        let mut line = raw.trim();
        // labels in front of what the line holds
        while let Some((name, rest)) = line.split_once(':') {
            if name.is_empty() || !name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '?') {
                break;
            }
            if name.starts_with(|c: char| c.is_ascii_digit()) {
                errors.push(format!("line {no}: the built-in assembler has no temporary labels ('{name}:')"));
            }
            if asm.labels.insert(name, here).is_some() || asm.equs.contains_key(name) {
                errors.push(format!("line {no}: '{name}' is defined twice"));
            }
            line = rest.trim();
        }
        if line.is_empty() {
            continue;
        }
        let (word, rest) = line.split_once(char::is_whitespace).map_or((line, ""), |(w, r)| (w, r.trim()));
        let lower = word.to_ascii_lowercase();
        if let Some((second, value)) = rest.split_once(char::is_whitespace)
            && (second.eq_ignore_ascii_case("equ") || second.eq_ignore_ascii_case("set"))
        {
            // one value for the whole file: a `set` that changes it part way through is not read
            if asm.equs.insert(word, value.trim()).is_some() || asm.labels.contains_key(word) {
                errors.push(format!("line {no}: '{word}' is defined twice"));
            }
            continue;
        }
        match lower.as_str() {
            "#include" | "#line" | "global" | "signat" | "end" => {}
            "config" => match rest.split_once('=') {
                Some((name, value)) => config.push((no, name.trim(), value.trim())),
                None => errors.push(format!("line {no}: CONFIG needs 'name = value'")),
            },
            "psect" => {
                sections.insert(section, here);
                section = rest.split(',').next().unwrap_or("").trim();
                // the sections the code generator writes, both absolute: others would need a linker to place them
                if section != "code" && !section.starts_with("eedata") && !section.starts_with("fixed") {
                    errors.push(format!("line {no}: the built-in assembler cannot place the section '{section}'"));
                }
                here = sections.get(section).copied().unwrap_or(0);
            }
            "org" => match asm.eval(rest, here) {
                Ok(v) => here = v as u32,
                Err(e) => errors.push(format!("line {no}: {e}")),
            },
            "db" => {
                let operands = split_operands(rest);
                let n = operands.len() as u32;
                let mnemonic = if section.starts_with("fixed") { "dbx".to_string() } else { lower };
                lines.push(Line { no, addr: here, mnemonic, operands });
                // one word per value on the PIC16; on the PIC18 one byte, and in the code section instructions follow
                // on a word boundary, as the code generator counts
                here += if !pic16 && section == "code" { n.div_ceil(2) * 2 } else { n };
            }
            _ => {
                // `tblrd *+` is one mnemonic
                let (mnemonic, rest) = if lower == "tblrd" || lower == "tblwt" { (lower + &rest.replace(' ', ""), "") } else { (lower, rest) };
                let size = if pic16 { mid(&mnemonic).map(|_| 1) } else { kind(&mnemonic).map(size_of) };
                match size {
                    Some(size) => {
                        lines.push(Line { no, addr: here, mnemonic, operands: split_operands(rest) });
                        here += size;
                    }
                    None => errors.push(format!("line {no}: the built-in assembler does not know '{line}'")),
                }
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
        let words = |w: Vec<u16>| w.iter().flat_map(|w| w.to_le_bytes()).collect::<Vec<u8>>();
        let data = || l.operands.iter().map(|t| asm.byte(t, l.addr)).collect::<Result<Vec<u8>, _>>();
        let bytes = match (pic16, l.mnemonic.as_str()) {
            (true, "db" | "dbx") => data().map(|d| words(d.into_iter().map(u16::from).collect())),
            (false, "dbx") => data(),
            (false, "db") => data().map(|mut d| {
                // a lone byte in the code section is padded to its word
                if d.len() % 2 == 1 && l.addr < dev.memory.program.size {
                    d.push(0);
                }
                d
            }),
            // `lines` holds only mnemonics the tables know
            (true, m) => asm.encode16(l, mid(m).expect("known mnemonic")).map(|w| words(vec![w])),
            (false, m) => asm.encode(l, kind(m).expect("known mnemonic")).map(words),
        };
        let stored = bytes.and_then(|bytes| {
            let (file, line) = origin.get(l.no - 1).copied().unwrap_or((0, l.no as u32));
            // as `pic-as`, one entry for the instructions of one source line that follow one another
            let size = bytes.len() as u32 / unit;
            let lines = if l.mnemonic == "dbx" { &mut tables } else { &mut placed };
            match lines.last_mut() {
                Some((f, n, at, length)) if *f == file && *n == line && *at + *length == l.addr => *length += size,
                _ => lines.push((file, line, l.addr, size)),
            }
            bytes.iter().enumerate().try_for_each(|(k, &b)| image.put(l.addr * unit + k as u32, b))
        });
        if let Err(e) = stored {
            errors.push(format!("line {}: {e}", l.no));
        }
    }

    // As `pic-as`: when any configuration register is set, the others are written with their unprogrammed values.
    let (field, id_step) = if pic16 { (0x3FFF, 1) } else { (0xFF, 2) };
    let ids = &dev.memory.user_id;
    // a configuration register or ID location is one byte on the PIC18 (an ID location two) and one word on the PIC16
    let word = |image: &mut Image, at: u32, v: u32, bytes: u32| {
        v.to_le_bytes().iter().take(bytes as usize).enumerate().try_for_each(|(k, &b)| image.put(at * unit + k as u32, b))
    };
    let mut words: BTreeMap<u32, u32> = BTreeMap::new();
    let mut any = false;
    for (no, name, value) in config {
        let result = if let Some(c) = dev.config.iter().find(|c| c.name == name) {
            any = true;
            asm.within(value, 0, 0, field).map(|v| {
                words.insert(c.addr, v);
            })
        } else if let Some(n) = name.strip_prefix("IDLOC").and_then(|n| n.parse::<u32>().ok()).filter(|n| n * id_step < ids.size) {
            // `pic-as` keeps the bits an ID word has
            let mask = if pic16 { 0x3FFF } else { 0xFFFF };
            asm.within(value, 0, 0, 0xFFFF).and_then(|v| word(&mut image, ids.start + n * id_step, v & mask, 2))
        } else {
            Err(format!("the device has no configuration register '{name}'"))
        };
        if let Err(e) = result {
            errors.push(format!("line {no}: {e}"));
        }
    }
    if any {
        for &(addr, default) in &asm.part.config {
            let v = words.get(&addr).copied().unwrap_or(default);
            if let Err(e) = word(&mut image, addr, v, unit) {
                errors.push(e);
            }
        }
    }

    if !errors.is_empty() {
        return Err(errors);
    }
    let mut symbols: Vec<Symbol> = asm.labels.iter().filter(|(n, _)| !temporary(n)).map(|(&n, &value)| Symbol { name: n.into(), value, code: true }).collect();
    // the program's objects (`C_name equ address`), and their source names under `-g`
    // (a `$` in one is the place it is used, so such a name has no one value)
    symbols.extend(asm.equs.iter().filter(|(_, e)| !e.contains('$')).filter_map(|(&n, e)| {
        Some(Symbol { name: n.into(), value: asm.eval(e, 0).ok()? as u32, code: false })
    }));
    symbols.sort_by(|a, b| (a.value, &a.name).cmp(&(b.value, &b.name)));
    placed.append(&mut tables);
    Ok(Assembled { image, symbols, lines: placed, files })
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
            ("6^3&1", 1), ("6|1^3", 4), ("1|6&3", 3), ("1 shl 2 + 1", 5), ("12>>1+1", 7), ("1+2<<1", 6), ("6 and 3 + 1", 3),
            ("2+3*4", 20), ("1 shl 2*2", 8), ("1|1 shl 2", 4), ("high 0x12FF*2", 0x24), ("not 5+1", 0xFB), ("300", 44),
            ("17q", 15), ("17O", 15), ("1111B", 15), ("LOW 0x1234", 0x34), ("5 MOD 3", 2), ("-1 shr 4", 0xFF),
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
        for body in ["banksel PORTB", "movlw nowhere", "PSECT udata\n nop", "bz 0x400", "movlw f", "nop\n ORG 0\n nop", "movlw 1010b",
            "1:\n bra 1b", "v set 1\n v set 2\n movlw v", "movlw 1 or 2"] {
            assert!(run("18F27Q10", body).is_err(), "{body}");
        }
    }
}
