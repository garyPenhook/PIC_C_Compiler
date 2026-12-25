//! Peephole pass over the generated item list.
//!
//! The code generator is deliberately simple-minded: every expression travels through `WREG` or
//! the accumulator `__A`, and every statement starts from scratch. This pass cleans up what that
//! leaves behind, using only facts it can read off the instruction stream:
//!
//! * **Branch to the next instruction** is deleted.
//! * **Bit test into a Boolean, then compared** becomes the bit-skip branch (`btfsc R,b` / `bra L`).
//! * **`xorlw 0`** (the generator's "is it zero" test) after an instruction that already set Z
//!   and N from `WREG` is deleted.
//! * **Redundant `WREG` loads**: `movlw k` when `WREG` already holds `k`, and `movf m, w` when
//!   `WREG` already holds `m` (right after `movwf m`, say).
//! * **Copy forwarding**: a read of a scratch register that was just loaded by `movff s, __X`
//!   reads `s` instead.
//! * **Dead stores** to `WREG` and the scratch registers `__A`..`__D`. They are dead when
//!   overwritten before being read in the same straight line, or when the statement ends
//!   ([`Item::Fence`]): no value is carried across statements.
//!
//! Everything is local to a straight run of instructions. A label, a branch, a call, a skip
//! instruction, raw `Asm` text or an instruction it does not know ends the run and makes every
//! fact unknown, which is always safe. The status flags are tracked separately: an instruction
//! that sets flags is only deleted when nothing can read them before they are overwritten.
//!
//! Registers whose reads may have side effects (device registers) are never reasoned about: only
//! symbols in [`Env::plain`] (compiler-placed RAM) are. A variable an interrupt handler writes may
//! change between two instructions of a run, so a value kept in `WREG` can be one load stale; that
//! is a legal ordering of the handler and the main program (nothing here is `volatile`), and every
//! loop that polls such a variable starts with a label, which ends the run. The scratch registers
//! the pass deletes stores to are saved by every handler that uses them.

mod forms;
mod pointers;
mod runs;

use crate::asm::{Cc, Ins, Item};
use crate::fxhash::{HashMap, HashSet};

/// What the pass may assume about symbols.
pub struct Env {
    /// Compiler-placed RAM objects: name to `(address, bytes)`.
    pub plain: HashMap<String, (u32, u32)>,
    /// Access Bank RAM `[start, end)` and the Access Bank's SFR half `[start, end)`.
    pub access: (u32, u32),
    pub access_sfr: (u32, u32),
    /// Do not delete stores to variables nothing reads.
    pub keep_writes: bool,
    /// Labels of the register-call routines, which read `__A` and `__B` (`ir::Func::reg`).
    pub reg_calls: Vec<String>,
    /// Routines with a one-byte `Result`: (label, the result's symbol).
    pub byte_results: Vec<(String, String)>,
    /// Variables an interrupt handler (or a routine C calls) can see: no pass may park a half-computed value in one.
    pub shared: HashSet<String>,
    /// The program has no interrupt handler and no linked C code, so nothing can observe a variable between its start-up
    /// clear and its first store: `pass_overwritten_store` may then delete a start-up `clrf 0xNNN` that the first store overwrites.
    pub zero_abs: bool,
    /// `Optimize = Speed`: no rewrite that saves words at the cost of cycles (`pass_tail_merge`).
    pub speed: bool,
    /// The program is the whole image: the labels entered from outside the item list (reset, interrupt entries).
    /// `None` when other code (a C link) may call any routine. Lets `pass_entry_bank` follow the bank into routines.
    pub closed_entries: Option<Vec<String>>,
    /// `volatile` compiler-placed RAM objects: name to `(address, bytes)`. Not in `plain`: a pass may not add, drop or
    /// reorder an access to them, but may store a finished value straight into one (`pass_retarget_build`).
    pub volatile: HashMap<String, (u32, u32)>,
    /// Variables whose address a table in program memory holds: like `addr_taken`, though no instruction shows it.
    pub held: HashSet<String>,
    /// The variables that hold the results of routines, which their callers read after the `return`.
    pub results: HashSet<String>,
}

impl Env {
    fn addr(&self, sym: &str) -> Option<u32> {
        if let Some(i) = scratch(sym) {
            // Scratch registers are placed by the caller under their own names.
            let (reg, byte) = (i / 4, i % 4);
            let base = format!("__{}0", ['A', 'B', 'C', 'D'][reg as usize]);
            return self.plain.get(&base).map(|b| b.0 + byte as u32);
        }
        // `C_res+4+1`: a base and any number of offsets.
        let mut parts = sym.split('+').map(str::trim);
        let name = parts.next()?;
        let mut off = 0u32;
        for o in parts {
            off += o.parse::<u32>().ok()?;
        }
        let &(a, n) = self.plain.get(name)?;
        (off < n).then_some(a + off)
    }
    /// The address of a byte of a `volatile` object (`C_res+4+1`).
    fn volatile_addr(&self, sym: &str) -> Option<u32> {
        let mut parts = sym.split('+').map(str::trim);
        let &(a, n) = self.volatile.get(parts.next()?)?;
        let mut off = 0u32;
        for o in parts {
            off += o.parse::<u32>().ok()?;
        }
        (off < n).then_some(a + off)
    }
    /// A compiler-placed RAM byte: reading it has no side effect.
    fn is_plain(&self, sym: &str) -> bool {
        self.addr(sym).is_some()
    }
    /// A plain byte reachable with the access bit set.
    fn is_access(&self, sym: &str) -> bool {
        self.addr(sym).is_some_and(|a| crate::codegen::in_access(self.access, self.access_sfr, a))
    }
}

/// The user variable byte (`name` or `name+off`) at the absolute operand `0xNNN` a start-up clear names, when there is one.
/// Scratch registers, temporaries (`__`) and special registers are not named: only variables the program declared.
fn abs_var(env: &Env, op: &str) -> Option<String> {
    let a = u32::from_str_radix(op.trim().strip_prefix("0x")?, 16).ok()?;
    env.plain
        .iter()
        .find(|(n, v)| {
            !n.starts_with("__") && !n.contains("__TMP") && n.as_str() != "PRODL" && n.as_str() != "PRODH" && a >= v.0 && a < v.0 + v.1
        })
        .map(|(n, v)| if a == v.0 { n.clone() } else { format!("{n}+{}", a - v.0) })
}

fn split_off(sym: &str) -> Option<(&str, u32)> {
    match sym.split_once('+') {
        None => Some((sym, 0)),
        Some((n, o)) => Some((n.trim(), o.trim().parse().ok()?)),
    }
}

/// A scratch register byte `__A0`..`__D3` (also spelled `__A0+1`), as an index 0..16.
fn scratch(sym: &str) -> Option<u8> {
    let rest = sym.trim().strip_prefix("__")?;
    let mut ch = rest.chars();
    let reg = match ch.next()? {
        'A' => 0,
        'B' => 1,
        'C' => 2,
        'D' => 3,
        _ => return None,
    };
    let (d, off) = split_off(ch.as_str())?;
    let byte = d.parse::<u32>().ok()? + off;
    (byte < 4 && d.chars().all(|c| c.is_ascii_digit()) && !d.is_empty()).then_some(reg * 4 + byte as u8)
}

/// Spelled like a scratch register (`__A` to `__D` and a digit).
fn looks_scratch(o: &str) -> bool {
    let b = o.as_bytes();
    b.len() >= 4 && b.starts_with(b"__") && matches!(b[2], b'A'..=b'D') && b[3].is_ascii_digit()
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Loc {
    W,
    S(u8),
}

const Z: u8 = 1;
const N: u8 = 2;
const C: u8 = 4;
const OV: u8 = 8;
const ALL: u8 = Z | N | C | OV;

/// What one instruction does, as far as this pass cares.
#[derive(Default, Debug)]
struct Eff {
    /// Tracked locations read.
    reads: Vec<Loc>,
    /// Tracked locations written without being read first.
    writes: Vec<Loc>,
    /// Written without a read of itself, but into memory the pass does not track.
    wmem: Vec<Mem>,
    /// Untracked memory read.
    rmem: Vec<String>,
    flags_r: u8,
    flags_w: u8,
    /// `WREG` is set to this literal / copy of this byte.
    w_imm: Option<u8>,
    w_mem: Option<String>,
    /// `WREG` and this scratch register hold the same byte after the instruction (`movwf __A0`, `movf __A0, w`).
    w_scr: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Mem {
    Sym(String),
    /// Indirect or absolute: could be anywhere.
    Unknown,
}

fn is_indirect(op: &str) -> bool {
    let o = op.to_ascii_uppercase();
    ["INDF", "POSTINC", "POSTDEC", "PREINC", "PLUSW"].iter().any(|p| o.starts_with(p))
}

/// The location a file-register operand names, if tracked.
fn loc(op: &str) -> Option<Loc> {
    if op.eq_ignore_ascii_case("WREG") {
        return Some(Loc::W);
    }
    scratch(op).map(Loc::S)
}

fn mem_of(op: &str) -> Mem {
    if is_indirect(op) || op.chars().next().is_some_and(|c| c.is_ascii_digit()) { Mem::Unknown } else { Mem::Sym(op.trim().to_string()) }
}

enum Dest {
    W,
    F,
}

fn dest(d: &str) -> Option<Dest> {
    let d = d.trim();
    if d.eq_ignore_ascii_case("w") || d == "0" {
        Some(Dest::W)
    } else if d.eq_ignore_ascii_case("f") || d == "1" {
        Some(Dest::F)
    } else {
        None
    }
}

/// The operands [`parse`] splits off. The passes run it on every instruction many times over, so up to
/// [`Ops::INLINE`] operands (every instruction; only data directives have more) are kept without an allocation.
/// Reads as a slice.
enum Ops<'a> {
    Inline([&'a str; Ops::INLINE], usize),
    Heap(Vec<&'a str>),
}

impl Ops<'_> {
    const INLINE: usize = 4;
}

impl<'a> std::ops::Deref for Ops<'a> {
    type Target = [&'a str];
    fn deref(&self) -> &[&'a str] {
        match self {
            Ops::Inline(a, n) => &a[..*n],
            Ops::Heap(v) => v,
        }
    }
}

impl<'a> Ops<'a> {
    fn split(rest: &'a str) -> Self {
        if rest.is_empty() {
            return Ops::Inline([""; Ops::INLINE], 0);
        }
        let mut a = [""; Ops::INLINE];
        let mut n = 0;
        for op in rest.split(',').map(trim_ws) {
            if n == Ops::INLINE {
                return Ops::Heap(rest.split(',').map(trim_ws).collect());
            }
            a[n] = op;
            n += 1;
        }
        Ops::Inline(a, n)
    }

    fn to_vec(&self) -> Vec<&'a str> {
        (**self).to_vec()
    }
}

impl Default for Ops<'_> {
    fn default() -> Self {
        Ops::Inline([""; Ops::INLINE], 0)
    }
}

impl Clone for Ops<'_> {
    fn clone(&self) -> Self {
        match self {
            Ops::Inline(a, n) => Ops::Inline(*a, *n),
            Ops::Heap(v) => Ops::Heap(v.clone()),
        }
    }
}

impl<'s, 'a> IntoIterator for &'s Ops<'a> {
    type Item = &'s &'a str;
    type IntoIter = std::slice::Iter<'s, &'a str>;
    fn into_iter(self) -> Self::IntoIter {
        self.iter()
    }
}

/// The lower-case mnemonic [`parse`] returns: borrowed from the line when it already is lower case (code generation
/// writes it so), a copy only for an `Asm` line written in capitals.
#[derive(Clone, Default, PartialEq, Eq, Debug)]
struct Mn<'a>(std::borrow::Cow<'a, str>);

impl Mn<'_> {
    fn as_str(&self) -> &str {
        &self.0
    }
}

impl std::ops::Deref for Mn<'_> {
    type Target = str;
    fn deref(&self) -> &str {
        &self.0
    }
}

impl PartialEq<&str> for Mn<'_> {
    fn eq(&self, o: &&str) -> bool {
        *self.0 == **o
    }
}

impl PartialEq<str> for Mn<'_> {
    fn eq(&self, o: &str) -> bool {
        *self.0 == *o
    }
}

impl std::fmt::Display for Mn<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

/// The ASCII bytes `char::is_whitespace` accepts.
fn ascii_ws(b: u8) -> bool {
    matches!(b, b'\t' | b'\n' | 0x0B | 0x0C | b'\r' | b' ')
}

/// `str::trim`, done on bytes while both ends are ASCII (instruction text always is). The passes parse every
/// instruction many times over, and the `char` decoding of `str::trim` was much of what that cost.
fn trim_ws(s: &str) -> &str {
    let b = s.as_bytes();
    let (mut i, mut j) = (0, b.len());
    while i < j && ascii_ws(b[i]) {
        i += 1;
    }
    while j > i && ascii_ws(b[j - 1]) {
        j -= 1;
    }
    if i < j && (b[i] >= 0x80 || b[j - 1] >= 0x80) {
        return s.trim();
    }
    &s[i..j]
}

/// Whether `t` contains `needle` (lower case ASCII) in any case: `t.to_ascii_lowercase().contains(needle)`
/// without the copy.
fn contains_ci(t: &str, needle: &str) -> bool {
    let (t, n) = (t.as_bytes(), needle.as_bytes());
    let Some((&first, rest)) = n.split_first() else { return true };
    if t.len() < n.len() {
        return false;
    }
    // Only where the first byte matches is the rest compared (`fsr_flow` asks this of every instruction, eight times).
    let first = first.to_ascii_lowercase();
    (0..=t.len() - n.len()).any(|i| t[i].to_ascii_lowercase() == first && t[i + 1..i + n.len()].eq_ignore_ascii_case(rest))
}

/// The mnemonic as written and the text after it (not trimmed), or `None` for no instruction.
fn split_mn_text(t: &str) -> Option<(&str, &str)> {
    let t = trim_ws(t);
    if t.is_empty() || t.starts_with(';') || t.ends_with(':') {
        return None;
    }
    for (k, &c) in t.as_bytes().iter().enumerate() {
        if ascii_ws(c) {
            return Some((&t[..k], &t[k + 1..]));
        }
        if c >= 0x80 {
            return Some(t.split_once(char::is_whitespace).unwrap_or((t, "")));
        }
    }
    Some((t, ""))
}

/// Splits `mnemonic op, op, ...`.
fn parse_text(t: &str) -> Option<(Mn<'_>, Ops<'_>)> {
    let (mn, rest) = split_mn_text(t)?;
    let mn = if mn.bytes().any(|b| b.is_ascii_uppercase()) {
        std::borrow::Cow::Owned(mn.to_ascii_lowercase())
    } else {
        std::borrow::Cow::Borrowed(mn)
    };
    Some((Mn(mn), Ops::split(trim_ws(rest))))
}

/// What [`split_mn_text`] and [`parse_text`] give for the text of an [`Ins`], as byte ranges of the text: worked out
/// once when the `Ins` is made ([`Split::of`]), so that [`split_mn`] and [`parse`] need not split it again. Kept only
/// when [`parse_text`] answers with parts of the text itself: a lower-case mnemonic (a copy is made otherwise), no more
/// than [`Ops::INLINE`] operands (a list is made otherwise) and no more than 255 bytes; any other text is split each
/// time, by the same functions.
#[derive(Clone, Copy, Debug)]
pub struct Split {
    state: SplitState,
    mn: (u8, u8),
    rest: (u8, u8),
    n: u8,
    ops: [(u8, u8); Ops::INLINE],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SplitState {
    /// No instruction: `split_mn_text` gives `None`.
    None,
    /// The ranges hold.
    Kept,
    /// Not kept: split each time.
    Each,
}

impl Split {
    pub(crate) fn of(text: &str) -> Split {
        let each = Split { state: SplitState::Each, mn: (0, 0), rest: (0, 0), n: 0, ops: [(0, 0); Ops::INLINE] };
        if text.len() > 255 {
            return each;
        }
        let Some((mn, rest)) = split_mn_text(text) else { return Split { state: SplitState::None, ..each } };
        if mn.bytes().any(|b| b.is_ascii_uppercase()) {
            return each;
        }
        let Ops::Inline(a, n) = Ops::split(trim_ws(rest)) else { return each };
        // Every non-empty part is a slice of `text`; an empty one may be a literal `""`, and any empty range reads the same.
        let base = text.as_ptr() as usize;
        let at = |s: &str| -> (u8, u8) {
            if s.is_empty() {
                return (0, 0);
            }
            let a = s.as_ptr() as usize - base;
            (a as u8, (a + s.len()) as u8)
        };
        let mut ops = [(0, 0); Ops::INLINE];
        for k in 0..n {
            ops[k] = at(a[k]);
        }
        let s = Split { state: SplitState::Kept, mn: at(mn), rest: at(rest), n: n as u8, ops };
        debug_assert!(s.kept_split_mn(text) == Some((mn, rest)) && s.kept_ops(text).as_slice() == &a[..n]);
        s
    }
    fn range(r: (u8, u8)) -> std::ops::Range<usize> {
        r.0 as usize..r.1 as usize
    }
    fn kept_split_mn<'a>(&self, text: &'a str) -> Option<(&'a str, &'a str)> {
        Some((&text[Split::range(self.mn)], &text[Split::range(self.rest)]))
    }
    fn kept_ops<'a>(&self, text: &'a str) -> Vec<&'a str> {
        self.ops[..self.n as usize].iter().map(|&r| &text[Split::range(r)]).collect()
    }
}

/// Instruction text for [`split_mn`], [`parse`] and the helpers built on them: an [`Ins`] answers from its [`Split`],
/// any other text is split.
trait Text {
    fn text(&self) -> &str;
    fn kept(&self) -> Option<&Split> {
        None
    }
}

impl Text for str {
    fn text(&self) -> &str {
        self
    }
}

impl Text for String {
    fn text(&self) -> &str {
        self
    }
}

impl Text for Ins {
    fn text(&self) -> &str {
        self.as_str()
    }
    fn kept(&self) -> Option<&Split> {
        Some(self.split_info())
    }
}

impl<T: Text + ?Sized> Text for &T {
    fn text(&self) -> &str {
        (**self).text()
    }
    fn kept(&self) -> Option<&Split> {
        (**self).kept()
    }
}

/// The mnemonic as written and the text after it (not trimmed), or `None` for no instruction.
fn split_mn<T: Text + ?Sized>(t: &T) -> Option<(&str, &str)> {
    let text = t.text();
    if let Some(s) = t.kept() {
        match s.state {
            SplitState::None => return None,
            SplitState::Kept => return s.kept_split_mn(text),
            SplitState::Each => {}
        }
    }
    split_mn_text(text)
}

/// Splits `mnemonic op, op, ...`.
fn parse<T: Text + ?Sized>(t: &T) -> Option<(Mn<'_>, Ops<'_>)> {
    let text = t.text();
    if let Some(s) = t.kept() {
        match s.state {
            SplitState::None => return None,
            SplitState::Kept => {
                let mut a = [""; Ops::INLINE];
                for (k, &r) in s.ops[..s.n as usize].iter().enumerate() {
                    a[k] = &text[Split::range(r)];
                }
                return Some((Mn(std::borrow::Cow::Borrowed(&text[Split::range(s.mn)])), Ops::Inline(a, s.n as usize)));
            }
            SplitState::Each => {}
        }
    }
    parse_text(text)
}

thread_local! {
    /// Set while [`optimise16`] runs: the instruction set is the enhanced mid-range one.
    static CORE16: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

fn core16() -> bool {
    CORE16.with(|c| c.get())
}

/// The flags an instruction that sets Z from its result sets (N too on the PIC18).
fn zflags() -> u8 {
    if core16() { Z } else { Z | N }
}

/// The effect of an instruction, or `None` when it is control flow or unknown: the caller then
/// forgets everything it knew.
fn effect<T: Text + ?Sized>(t: &T) -> Option<Eff> {
    if core16() {
        return effect16(t);
    }
    let (mn, ops) = parse(t)?;
    // An operand that looks like a scratch register but does not parse is not understood.
    if ops.iter().any(|o| looks_scratch(o) && scratch(o).is_none()) {
        return None;
    }
    let mut e = Eff::default();
    // `f` as a source read.
    let read = |e: &mut Eff, op: &str| match loc(op) {
        Some(l) => e.reads.push(l),
        None => e.rmem.push(op.to_string()),
    };
    // `f` as a pure destination.
    let write = |e: &mut Eff, op: &str| match loc(op) {
        Some(l) => e.writes.push(l),
        None => e.wmem.push(mem_of(op)),
    };
    // `f` read and written.
    let modify = |e: &mut Eff, op: &str| match loc(op) {
        Some(l) => {
            e.reads.push(l);
            e.writes.push(l);
        }
        None => {
            e.rmem.push(op.to_string());
            e.wmem.push(mem_of(op));
        }
    };
    match mn.as_str() {
        "movlw" if ops.len() == 1 => {
            e.writes.push(Loc::W);
            e.w_imm = parse_lit(ops[0]);
        }
        "addlw" | "sublw" if ops.len() == 1 => {
            e.reads.push(Loc::W);
            e.writes.push(Loc::W);
            e.flags_w = ALL;
        }
        "andlw" | "iorlw" | "xorlw" if ops.len() == 1 => {
            e.reads.push(Loc::W);
            e.writes.push(Loc::W);
            e.flags_w = Z | N;
        }
        "mullw" if ops.len() == 1 => {
            e.reads.push(Loc::W);
            e.wmem.push(Mem::Sym("PRODL".into()));
            e.wmem.push(Mem::Sym("PRODH".into()));
        }
        "mulwf" if (1..=2).contains(&ops.len()) => {
            e.reads.push(Loc::W);
            read(&mut e, ops[0]);
            e.wmem.push(Mem::Sym("PRODL".into()));
            e.wmem.push(Mem::Sym("PRODH".into()));
        }
        "movwf" if (1..=2).contains(&ops.len()) => {
            e.reads.push(Loc::W);
            write(&mut e, ops[0]);
            if loc(ops[0]).is_none() && !is_indirect(ops[0]) {
                e.w_mem = Some(ops[0].to_string());
            } else if scratch(ops[0]).is_some() {
                e.w_scr = Some(ops[0].trim().to_string());
            }
        }
        "clrf" | "setf" if (1..=2).contains(&ops.len()) => {
            write(&mut e, ops[0]);
            if mn == "clrf" {
                e.flags_w = Z;
            }
        }
        "movff" if ops.len() == 2 => {
            read(&mut e, ops[0]);
            write(&mut e, ops[1]);
        }
        "movf" if (2..=3).contains(&ops.len()) => {
            let d = dest(ops[1])?;
            read(&mut e, ops[0]);
            e.flags_w = Z | N;
            match d {
                Dest::W => {
                    e.writes.push(Loc::W);
                    if loc(ops[0]).is_none() && !is_indirect(ops[0]) {
                        e.w_mem = Some(ops[0].to_string());
                    } else if scratch(ops[0]).is_some() {
                        e.w_scr = Some(ops[0].trim().to_string());
                    }
                }
                Dest::F => write(&mut e, ops[0]),
            }
        }
        "addwf" | "addwfc" | "subwf" | "subwfb" | "subfwb" | "andwf" | "iorwf" | "xorwf" if (2..=3).contains(&ops.len()) => {
            let d = dest(ops[1])?;
            e.reads.push(Loc::W);
            read(&mut e, ops[0]);
            e.flags_w = if matches!(mn.as_str(), "andwf" | "iorwf" | "xorwf") { Z | N } else { ALL };
            if matches!(mn.as_str(), "addwfc" | "subwfb" | "subfwb") {
                e.flags_r = C;
            }
            match d {
                Dest::W => e.writes.push(Loc::W),
                Dest::F => write(&mut e, ops[0]),
            }
        }
        "incf" | "decf" | "comf" | "swapf" | "rlcf" | "rrcf" | "rlncf" | "rrncf" if (2..=3).contains(&ops.len()) => {
            let d = dest(ops[1])?;
            read(&mut e, ops[0]);
            e.flags_w = match mn.as_str() {
                "incf" | "decf" => ALL,
                "comf" | "rlncf" | "rrncf" => Z | N,
                "swapf" => 0,
                _ => C | Z | N,
            };
            if matches!(mn.as_str(), "rlcf" | "rrcf") {
                e.flags_r = C;
            }
            match d {
                Dest::W => e.writes.push(Loc::W),
                Dest::F => write(&mut e, ops[0]),
            }
        }
        "negf" if (1..=2).contains(&ops.len()) => {
            modify(&mut e, ops[0]);
            e.flags_w = ALL;
        }
        "bsf" | "bcf" | "btg" if (2..=3).contains(&ops.len()) => {
            // A bit of STATUS is a flag. Bit 0 is C (DS40002214G 7.7.7): `bcf STATUS, 0` before a rotate sets the
            // carry and nothing else (`btg` reads it too). Any other STATUS bit stays unknown.
            if ops[0].eq_ignore_ascii_case("STATUS") {
                if ops[1].trim() == "0" && ops.get(2).is_none_or(|a| matches!(a.trim(), "c" | "0" | "a")) {
                    e.flags_w = C;
                    if mn == "btg" {
                        e.flags_r = C;
                    }
                    return Some(e);
                }
                return None;
            }
            modify(&mut e, ops[0]);
        }
        "nop" | "lfsr" | "movlb" | "tblrd*" | "tblrd*+" | "tblrd*-" | "tblrd+*" => {}
        _ => return None,
    }
    // Any mention of the status register or a flag consumer was rejected above; indirect
    // operands that are read can read anything.
    for o in &ops {
        if o.eq_ignore_ascii_case("STATUS") {
            return None;
        }
    }
    // `PLUSWn` adds WREG to the pointer, so any access through it reads W.
    if ops.iter().any(|o| o.to_ascii_uppercase().starts_with("PLUSW")) && !e.reads.contains(&Loc::W) {
        e.reads.push(Loc::W);
    }
    Some(e)
}

/// [`effect`] for the enhanced mid-range core: no access bit, no N or OV, and the flags each instruction really
/// sets (a flag claimed written that is not would let a pass delete the instruction that does set it).
fn effect16<T: Text + ?Sized>(t: &T) -> Option<Eff> {
    let (mn, ops) = parse(t)?;
    if ops.iter().any(|o| looks_scratch(o) && scratch(o).is_none()) {
        return None;
    }
    let mut e = Eff::default();
    let read = |e: &mut Eff, op: &str| match loc(op) {
        Some(l) => e.reads.push(l),
        None => e.rmem.push(op.to_string()),
    };
    let write = |e: &mut Eff, op: &str| match loc(op) {
        Some(l) => e.writes.push(l),
        None => e.wmem.push(mem_of(op)),
    };
    match mn.as_str() {
        "movlw" if ops.len() == 1 => {
            e.writes.push(Loc::W);
            e.w_imm = parse_lit(ops[0]);
        }
        "addlw" | "sublw" if ops.len() == 1 => {
            e.reads.push(Loc::W);
            e.writes.push(Loc::W);
            e.flags_w = Z | C;
        }
        "andlw" | "iorlw" | "xorlw" if ops.len() == 1 => {
            e.reads.push(Loc::W);
            e.writes.push(Loc::W);
            e.flags_w = Z;
        }
        "clrw" if ops.is_empty() => {
            e.writes.push(Loc::W);
            e.flags_w = Z;
        }
        "movwf" if ops.len() == 1 => {
            e.reads.push(Loc::W);
            write(&mut e, ops[0]);
            if loc(ops[0]).is_none() && !is_indirect(ops[0]) {
                e.w_mem = Some(ops[0].to_string());
            } else if scratch(ops[0]).is_some() {
                e.w_scr = Some(ops[0].trim().to_string());
            }
        }
        "clrf" if ops.len() == 1 => {
            write(&mut e, ops[0]);
            e.flags_w = Z;
        }
        "movf" if ops.len() == 2 => {
            let d = dest(ops[1])?;
            read(&mut e, ops[0]);
            e.flags_w = Z;
            match d {
                Dest::W => {
                    e.writes.push(Loc::W);
                    if loc(ops[0]).is_none() && !is_indirect(ops[0]) {
                        e.w_mem = Some(ops[0].to_string());
                    } else if scratch(ops[0]).is_some() {
                        e.w_scr = Some(ops[0].trim().to_string());
                    }
                }
                Dest::F => write(&mut e, ops[0]),
            }
        }
        "addwf" | "addwfc" | "subwf" | "subwfb" | "andwf" | "iorwf" | "xorwf" | "incf" | "decf" | "comf" | "swapf" | "rlf" | "rrf"
        | "lslf" | "lsrf" | "asrf"
            if ops.len() == 2 =>
        {
            let d = dest(ops[1])?;
            let two = matches!(mn.as_str(), "addwf" | "addwfc" | "subwf" | "subwfb" | "andwf" | "iorwf" | "xorwf");
            if two {
                e.reads.push(Loc::W);
            }
            read(&mut e, ops[0]);
            e.flags_w = match mn.as_str() {
                "addwf" | "addwfc" | "subwf" | "subwfb" | "lslf" | "lsrf" | "asrf" => Z | C,
                "andwf" | "iorwf" | "xorwf" | "incf" | "decf" | "comf" => Z,
                "rlf" | "rrf" => C,
                _ => 0,
            };
            if matches!(mn.as_str(), "addwfc" | "subwfb" | "rlf" | "rrf") {
                e.flags_r = C;
            }
            match d {
                Dest::W => e.writes.push(Loc::W),
                Dest::F => write(&mut e, ops[0]),
            }
        }
        // Reads through an FSR with a fixed offset; the `++` and `--` forms change the FSR and are left alone.
        "moviw" if ops.len() == 1 && ops[0].contains('[') => {
            e.writes.push(Loc::W);
            e.rmem.push("INDF".into());
            e.flags_w = Z;
        }
        "movwi" if ops.len() == 1 && ops[0].contains('[') => {
            e.reads.push(Loc::W);
            e.wmem.push(Mem::Unknown);
        }
        "bsf" | "bcf" if ops.len() == 2 => {
            if ops[0].eq_ignore_ascii_case("STATUS") {
                return None;
            }
            e.rmem.push(ops[0].to_string());
            e.wmem.push(mem_of(ops[0]));
            if let Some(l) = loc(ops[0]) {
                e.reads.push(l);
                e.writes.push(l);
            }
        }
        // `addfsr FSRn, k` changes only the pointer (no flag, no `WREG`).
        "addfsr" if ops.len() == 2 => {
            e.rmem.push(ops[0].to_string());
            e.wmem.push(mem_of(ops[0]));
        }
        "nop" | "movlb" | "movlp" => {}
        _ => return None,
    }
    if ops.iter().any(|o| o.eq_ignore_ascii_case("STATUS")) {
        return None;
    }
    Some(e)
}

fn parse_lit(s: &str) -> Option<u8> {
    let s = s.trim();
    let v = if let Some(h) = s.strip_prefix("0x").or_else(|| s.strip_prefix("0X")) {
        u32::from_str_radix(h, 16).ok()?
    } else {
        s.parse::<u32>().ok()?
    };
    (v <= 0xFF).then_some(v as u8)
}

/// Like [`flags_live`], for code inside a user routine: its `return` hands no flags back.
fn flags_live_in_routine(items: &[Item], i: usize, mut needed: u8) -> bool {
    for it in &items[i + 1..] {
        match it {
            Item::Comment(_) => {}
            Item::Fence => return false,
            Item::Ins(t) if t.trim() == "return" => return false,
            Item::Ins(t) => match effect(t) {
                None => return true,
                Some(e) => {
                    if e.flags_r & needed != 0 {
                        return true;
                    }
                    needed &= !e.flags_w;
                    if needed == 0 {
                        return false;
                    }
                }
            },
            _ => return true,
        }
    }
    true
}

/// The flags a conditional branch reads.
fn cc_flags(cc: Cc) -> u8 {
    match cc {
        Cc::Z | Cc::Nz => Z,
        Cc::C | Cc::Nc => C,
        Cc::N | Cc::Nn => N,
        Cc::Ov | Cc::Nov => OV,
        Cc::Always => 0,
    }
}

/// Whether neither `WREG` (when `w`) nor any of the `need` flags can be read from item `from` on, following both
/// sides of every branch and skip (a statement end ends the search; a call may take its argument in `WREG`, so a
/// live `WREG` is read there; a return hands on no flags). Anything it cannot follow, or a search longer than a small
/// budget, counts as a read.
fn dead_paths(items: &[Item], from: usize, w: bool, need: u8) -> bool {
    let label_at = |target: &str| items.iter().position(|x| matches!(x, Item::Label(l) if l == target));
    let mut work = vec![(from, w, need)];
    let mut seen = HashSet::default();
    let mut budget = 200usize;
    while let Some((mut k, mut w, mut need)) = work.pop() {
        if !seen.insert((k, w, need)) {
            continue;
        }
        loop {
            if !w && need == 0 {
                break;
            }
            if budget == 0 {
                return false;
            }
            budget -= 1;
            let Some(it) = items.get(k) else { return false };
            match it {
                Item::Comment(_) | Item::Label(_) => {}
                // See `loc_live`: `WREG` may be carried across a statement end.
                Item::Fence if w => {}
                Item::Fence => break,
                Item::Call(_) => {
                    if w {
                        return false;
                    }
                    break;
                }
                Item::Br(cc, target) => {
                    if cc_flags(*cc) & need != 0 {
                        return false;
                    }
                    let Some(p) = label_at(target) else { return false };
                    if *cc == Cc::Always {
                        k = p;
                        continue;
                    }
                    work.push((p, w, need));
                }
                Item::SkipBr(t, target) => {
                    // Enhanced mid-range: a skip and the branch taken when it does not skip. Only the plain forms are
                    // followed: a bit test (of a flag, or of a byte other than `WREG`) and a counted skip into `f`.
                    let Some((m, o)) = parse(t) else { return false };
                    let stat = o.first().is_some_and(|x| x.to_ascii_uppercase().contains("STATUS"));
                    let ok = match m.as_str() {
                        "btfsc" | "btfss" if stat => match o.get(1).map(|b| b.trim()) {
                            Some("0") => need & C == 0,
                            Some("2") => need & Z == 0,
                            _ => false,
                        },
                        "btfsc" | "btfss" => !o.first().is_some_and(|x| x.eq_ignore_ascii_case("WREG")),
                        "decfsz" | "incfsz" => o.get(1).is_some_and(|d| matches!(*d, "f" | "1")),
                        _ => false,
                    };
                    if !ok {
                        return false;
                    }
                    let Some(p) = label_at(target) else { return false };
                    work.push((p, w, need));
                }
                Item::Ins(t) => {
                    if matches!(parse(t), Some((m, _)) if m == "return" || m == "retlw") {
                        if w {
                            return false;
                        }
                        break;
                    }
                    if is_skip(t) {
                        // A skip passes over the next instruction. Anything but an instruction or a branch there
                        // (a label would be a way in) is not followed.
                        let mut n = k + 1;
                        while matches!(items.get(n), Some(Item::Comment(_) | Item::Fence)) {
                            n += 1;
                        }
                        if !matches!(items.get(n), Some(Item::Ins(_) | Item::Br(..))) {
                            return false;
                        }
                        work.push((n + 1, w, need));
                    }
                    // A bit test reads one byte and changes neither `WREG` nor a flag (unless it tests `WREG`).
                    if matches!(parse(t), Some((m, o)) if (m == "btfsc" || m == "btfss") && !o.is_empty() && !o[0].eq_ignore_ascii_case("WREG") && !o[0].to_ascii_uppercase().contains("STATUS"))
                    {
                        k += 1;
                        continue;
                    }
                    match effect(t) {
                        None => return false,
                        Some(e) => {
                            if (w && e.reads.contains(&Loc::W)) || e.flags_r & need != 0 {
                                return false;
                            }
                            if e.writes.contains(&Loc::W) {
                                w = false;
                            }
                            need &= !e.flags_w;
                        }
                    }
                }
                _ => return false,
            }
            k += 1;
        }
    }
    true
}

/// Whether any of the `needed` flags may be read after item `i` (before being overwritten).
fn flags_live(items: &[Item], i: usize, mut needed: u8) -> bool {
    for it in &items[i + 1..] {
        match it {
            Item::Comment(_) => {}
            Item::Fence => return false,
            // Both paths of a branch are not followed: assume the flags are read. A callee gets
            // none from its caller.
            Item::Br(..) | Item::SkipBr(..) => return true,
            Item::Call(_) => return false,
            Item::Ins(t) => match effect(t) {
                None => return true,
                Some(e) => {
                    if e.flags_r & needed != 0 {
                        return true;
                    }
                    needed &= !e.flags_w;
                    if needed == 0 {
                        return false;
                    }
                }
            },
            Item::Label(_) | Item::Raw(_) | Item::Data(_) | Item::Keep(_) | Item::Org(_) | Item::Fit(_) => return true,
        }
    }
    true
}

enum Live {
    Dead,
    Live,
}

/// Whether the value of `l` written by item `i` can be read later in the same straight run.
fn loc_live(items: &[Item], i: usize, l: Loc, env: &Env) -> Live {
    for it in &items[i + 1..] {
        match it {
            Item::Comment(_) => {}
            // The code generator carries nothing past a statement end, but `pass_wreg` reuses what `WREG` holds across
            // one (it emits nothing), so a read of `WREG` after a fence may belong to a value loaded before it.
            Item::Fence if matches!(l, Loc::W) => {}
            Item::Fence => return Live::Dead,
            // A routine takes its arguments from its own frame; only the `__` helpers and the
            // register-call routines read the scratch registers, and a routine is free to overwrite them.
            Item::Call(t) if matches!(l, Loc::S(_)) && !t.starts_with("__") && !env.reg_calls.contains(t) => return Live::Dead,
            Item::Ins(t) => match effect(t) {
                None => return Live::Live,
                Some(e) => {
                    if e.reads.contains(&l) {
                        return Live::Live;
                    }
                    if e.writes.contains(&l) {
                        return Live::Dead;
                    }
                }
            },
            _ => return Live::Live,
        }
    }
    Live::Live
}

/// An instruction that does nothing but move a value into tracked locations.
fn deletable(e: &Eff, env: &Env) -> bool {
    e.wmem.is_empty() && !e.writes.is_empty() && e.rmem.iter().all(|m| env.is_plain(m))
}

fn pass_dead_stores(items: &mut Vec<Item>, env: &Env) -> bool {
    let mut dead = vec![false; items.len()];
    let keep = protected(items);
    for i in 0..items.len() {
        if keep[i] {
            continue;
        }
        let Item::Ins(t) = &items[i] else { continue };
        let Some(e) = effect(t) else { continue };
        // Only moves: an instruction that also reads what it writes is part of a computation
        // whose flags and value the next instruction uses.
        let pure_move = e.writes.iter().all(|w| !e.reads.contains(w));
        if !pure_move || !deletable(&e, env) {
            continue;
        }
        if e.writes.iter().any(|&w| matches!(loc_live(items, i, w, env), Live::Live)) {
            continue;
        }
        if e.flags_w != 0 && flags_live(items, i, e.flags_w) {
            continue;
        }
        dead[i] = true;
    }
    let changed = dead.iter().any(|&d| d);
    if changed {
        let mut k = 0;
        items.retain(|_| {
            k += 1;
            !dead[k - 1]
        });
    }
    changed
}

/// `clrf __R` followed by `movf __R, w` (nothing between them touches `__R` or leaves the straight line) loads a
/// zero into `WREG`: `movlw 0` does that without reading the register, and the `clrf` goes when nothing else reads
/// it (`pass_dead_stores`). Only when the flags the `movf` would set are dead.
fn pass_zero_load(items: &mut [Item]) -> bool {
    let keep = protected(items);
    let mut changed = false;
    for i in 0..items.len() {
        if keep[i] {
            continue;
        }
        let Item::Ins(t) = &items[i] else { continue };
        let Some((m, ops)) = parse(t) else { continue };
        if m != "clrf" || ops.is_empty() {
            continue;
        }
        let Some(Loc::S(r)) = loc(ops[0]) else { continue };
        let mut j = i + 1;
        while j < items.len() && !keep[j] {
            match &items[j] {
                Item::Comment(_) => {}
                Item::Ins(u) => {
                    let Some(e) = effect(u) else { break };
                    if let Some((m2, o2)) = parse(u)
                        && m2 == "movf"
                        && o2.len() == 3
                        && matches!(dest(o2[1]), Some(Dest::W))
                        && loc(o2[0]) == Some(Loc::S(r))
                    {
                        if !flags_live(items, j, e.flags_w) {
                            items[j] = Item::Ins(Ins::new("movlw 0".to_string()));
                            changed = true;
                        }
                        break;
                    }
                    if e.reads.contains(&Loc::S(r)) || e.writes.contains(&Loc::S(r)) || e.wmem.iter().any(|m| matches!(m, Mem::Unknown)) {
                        break;
                    }
                }
                _ => break,
            }
            j += 1;
        }
    }
    changed
}

/// What `WREG` is known to hold.
#[derive(Clone, PartialEq, Debug)]
enum W {
    Unknown,
    Imm(u8),
    /// A copy of this compiler-placed byte.
    Mem(String),
    /// The constant, and also a copy of this compiler-placed byte (after `movlw k` / `movwf m`).
    Both(u8, String),
}

fn pass_wreg(items: &mut Vec<Item>, env: &Env) -> bool {
    let mut dead = vec![false; items.len()];
    let keep = protected(items);
    let mut w = W::Unknown;
    // Other compiler-placed bytes that hold what `WREG` holds (`movf r, w` / `movwf x` leaves both `r` and `x` equal to it).
    let mut also: Vec<String> = Vec::new();
    for i in 0..items.len() {
        if keep[i] {
            w = W::Unknown;
            also.clear();
            continue;
        }
        match &items[i] {
            Item::Comment(_) => continue,
            Item::Ins(t) => {
                let Some(e) = effect(t) else {
                    w = W::Unknown;
                    also.clear();
                    continue;
                };
                // `movf __A0, w` when W already holds __A0 (it was just stored there or loaded from there).
                if let (Some(m), W::Mem(h)) = (&e.w_scr, &w)
                    && e.writes == [Loc::W]
                    && m == h
                    && t.trim_start().starts_with("movf ")
                    && !flags_live(items, i, e.flags_w)
                {
                    dead[i] = true;
                    continue;
                }
                // Redundant load?
                if e.writes == [Loc::W] && e.reads.is_empty() {
                    if let (Some(k), W::Imm(h) | W::Both(h, _)) = (e.w_imm, &w)
                        && k == *h
                        && e.flags_w == 0
                    {
                        dead[i] = true;
                        continue;
                    }
                    if let (Some(m), W::Mem(h) | W::Both(_, h)) = (&e.w_mem, &w)
                        && (m == h || also.contains(m))
                        && env.is_plain(m)
                        && (e.flags_w == 0 || !flags_live(items, i, e.flags_w))
                    {
                        dead[i] = true;
                        continue;
                    }
                }
                // New state.
                let wrote_w = e.writes.contains(&Loc::W);
                let prev_mem = match &w {
                    W::Mem(h) | W::Both(_, h) => Some(h.clone()),
                    _ => None,
                };
                if wrote_w {
                    also.clear();
                } else {
                    also.retain(|a| {
                        !e.wmem.iter().any(|m| match m {
                            Mem::Unknown => true,
                            Mem::Sym(s) => may_alias(env, s, a),
                        })
                    });
                }
                let mut next = if wrote_w {
                    match (&e.w_imm, &e.w_mem) {
                        (Some(k), _) => W::Imm(*k),
                        (None, Some(m)) if env.is_plain(m) && e.reads.is_empty() => W::Mem(m.clone()),
                        _ => W::Unknown,
                    }
                } else {
                    w.clone()
                };
                if let W::Mem(h) | W::Both(_, h) = &next {
                    let clobbered = e.wmem.iter().any(|m| match m {
                        Mem::Unknown => true,
                        Mem::Sym(s) => may_alias(env, s, h),
                    });
                    if clobbered {
                        next = if let W::Both(k, _) = next { W::Imm(k) } else { W::Unknown };
                    }
                }
                // `movwf m` leaves a copy of W in m.
                if !wrote_w
                    && let Some(m) = &e.w_mem
                    && e.reads == [Loc::W]
                    && env.is_plain(m)
                    && e.wmem == [Mem::Sym(m.clone())]
                {
                    next = match &next {
                        W::Imm(k) | W::Both(k, _) => W::Both(*k, m.clone()),
                        _ => W::Mem(m.clone()),
                    };
                }
                // `movwf m` while `WREG` mirrors `h`: `h` and `m` both hold it now (only plain bytes; `m` is `next`'s byte).
                if !wrote_w
                    && let Some(m) = &e.w_mem
                    && e.reads == [Loc::W]
                    && env.is_plain(m)
                    && e.wmem == [Mem::Sym(m.clone())]
                {
                    also.retain(|a| a != m);
                    if let Some(h) = &prev_mem
                        && h != m
                        && env.is_plain(h)
                    {
                        also.push(h.clone());
                    }
                }
                // A scratch register written by this instruction no longer matches W.
                if let W::Mem(h) | W::Both(_, h) = &next
                    && let Some(n) = scratch(h)
                    && e.writes.contains(&Loc::S(n))
                {
                    next = if let W::Both(k, _) = next { W::Imm(k) } else { W::Unknown };
                }
                // `movwf __A0` and `movf __A0, w` leave W and the scratch byte equal.
                if let Some(m) = &e.w_scr {
                    next = match &next {
                        W::Imm(k) | W::Both(k, _) if !wrote_w => W::Both(*k, m.clone()),
                        _ if wrote_w => W::Mem(m.clone()),
                        _ => W::Mem(m.clone()),
                    };
                }
                w = next;
            }
            // A fence emits nothing, so what `WREG` holds is still true after it. A conditional
            // branch that is not taken leaves `WREG` alone; the target is a label, which forgets it.
            Item::Fence => {}
            Item::Br(cc, _) if *cc != Cc::Always => {}
            _ => {
                w = W::Unknown;
                also.clear();
            }
        }
    }
    let changed = dead.iter().any(|&d| d);
    if changed {
        let mut k = 0;
        items.retain(|_| {
            k += 1;
            !dead[k - 1]
        });
    }
    changed
}

/// Deletes `movwf v` when `v` is a compiler-placed byte (or a byte `v+k` of a compiler-placed variable) that nothing
/// in the program reads, takes the address of or names any other way (typically a copy of `WREG` that `pass_wreg` made
/// redundant to reload). `setf v` goes too, and `clrf v` when nothing reads the Z flag it sets: a store of a constant
/// (`opt::global_value_sets` folds `f = (b = 5)` to `f = 0`) must not keep a write-only variable alive.
fn pass_write_only(items: &mut Vec<Item>, env: &Env) -> bool {
    fn idents(t: &str) -> impl Iterator<Item = &str> {
        t.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_')).filter(|s| !s.is_empty())
    }
    let keep = protected(items);
    let mut stores: HashMap<&str, Vec<usize>> = HashMap::default();
    let mut used: HashSet<&str> = HashSet::default();
    for (i, it) in items.iter().enumerate() {
        match it {
            Item::Ins(t) => {
                if let Some((m, ops)) = parse(t)
                    && (m == "movwf" || m == "setf" || (m == "clrf" && !flags_live(items, i, Z)))
                    && !keep[i]
                    && let Some(&whole) = ops.first()
                    && env.is_plain(whole)
                    // A byte of a wider variable counts for the variable: nothing reads any of it.
                    && let Some((sym, _)) = split_off(whole)
                    && idents(sym).count() == 1
                    && !sym.starts_with("__")
                    && !sym.starts_with("PROD")
                {
                    stores.entry(sym).or_default().push(i);
                    for o in &ops[1..] {
                        used.extend(idents(o));
                    }
                    continue;
                }
                used.extend(idents(t));
            }
            Item::Raw(t) => {
                used.extend(idents(t));
            }
            Item::Label(t) | Item::Call(t) | Item::Br(_, t) | Item::Comment(t) => {
                used.extend(idents(t));
            }
            // The skip instruction reads or counts a variable.
            Item::SkipBr(ins, t) => {
                used.extend(idents(ins));
                used.extend(idents(t));
            }
            _ => {}
        }
    }
    // Variables of routines that never run at once may share bytes, so the `Result` of one can sit where a parameter of
    // another is (`g(f())`, and a shared result, `share_results`): the copy between them is then of a byte to itself and
    // goes, and the stores to the `Result` have no reader under their own name though the callee reads them. A store to a
    // `Result` is dead only if no byte it writes is in a variable that is used, whatever the name.
    let used_ranges: Vec<(u32, u32)> = used.iter().filter_map(|n| env.plain.get(*n)).map(|&(a, b)| (a, a + b)).collect();
    let read_by_alias = |sym: &str| {
        sym.ends_with("__RESULT") && env.plain.get(sym).is_some_and(|&(a, b)| used_ranges.iter().any(|&(lo, hi)| lo < a + b && a < hi))
    };
    let mut dead = vec![false; items.len()];
    for (sym, at) in &stores {
        if !used.contains(sym) && !read_by_alias(sym) {
            for &i in at {
                dead[i] = true;
            }
        }
    }
    let changed = dead.iter().any(|&d| d);
    if changed {
        let mut k = 0;
        items.retain(|_| {
            k += 1;
            !dead[k - 1]
        });
    }
    changed
}

fn pass_xorlw_zero(items: &mut Vec<Item>) -> bool {
    let mut changed = false;
    let mut i = 1;
    let mut keep = protected(items);
    while i < items.len() {
        if keep[i] {
            i += 1;
            continue;
        }
        let is_zero_test = matches!(&items[i], Item::Ins(t) if matches!(parse(t), Some((m, o)) if (m == "xorlw" || m == "iorlw") && o.len() == 1 && parse_lit(o[0]) == Some(0)));
        if is_zero_test {
            // The previous instruction must have set Z and N from the value now in WREG.
            let mut j = i - 1;
            while j > 0 && matches!(items[j], Item::Comment(_)) {
                j -= 1;
            }
            let ok = matches!(&items[j], Item::Ins(t) if matches!(effect(t), Some(e) if e.writes == [Loc::W] && e.flags_w & zflags() == zflags()));
            // `movf m, w` also qualifies (checked through its effect); `movlw` does not set flags.
            if ok {
                items.remove(i);
                keep = protected(items);
                changed = true;
                continue;
            }
        }
        i += 1;
    }
    changed
}

/// Enhanced mid-range: `movf X, f` right after `movwf X` tests a byte for zero that the instruction before the `movwf` has
/// already tested: one that sets Z from the value it leaves in WREG (`moviw` in every form, `andlw`, `movf m, w` ...).
/// `movwf` and `movlb` change no flag (DS40001799F 34.2), so Z is still that of the value and the `movf` goes. Only for
/// a plain byte (not a register or a volatile, whose read could matter), with nothing between but `movlb`, statement ends
/// and comments,
/// and none of the instructions passed over by a skip (Z could then come from elsewhere).
fn pass_movwf_retest16(items: &mut Vec<Item>, env: &Env) -> bool {
    let keep = protected(items);
    let sets_z_from_w = |t: &Ins| match parse(t) {
        Some((m, _)) if m == "moviw" => true,
        _ => matches!(effect(t), Some(e) if e.writes == [Loc::W] && e.flags_w & Z == Z),
    };
    let between = |it: &Item| {
        matches!(it, Item::Comment(_) | Item::Fence) || matches!(it, Item::Ins(t) if matches!(parse(t), Some((m, _)) if m == "movlb"))
    };
    let mut dead = vec![false; items.len()];
    for i in 0..items.len() {
        let Item::Ins(t) = &items[i] else { continue };
        let Some((m, o)) = parse(t) else { continue };
        if m != "movf" || o.len() != 2 || o[1].trim() != "f" || keep[i] {
            continue;
        }
        let x = o[0].trim();
        if !env.is_plain(x) {
            continue;
        }
        let mut j = i;
        while j > 0 && between(&items[j - 1]) && !keep[j - 1] {
            j -= 1;
        }
        let Some(j) = j.checked_sub(1) else { continue };
        let Item::Ins(w) = &items[j] else { continue };
        if keep[j] || !matches!(parse(w), Some((m, o)) if m == "movwf" && o.len() == 1 && o[0].trim() == x) {
            continue;
        }
        let mut k = j;
        while k > 0 && between(&items[k - 1]) && !keep[k - 1] {
            k -= 1;
        }
        let Some(k) = k.checked_sub(1) else { continue };
        if !keep[k] && matches!(&items[k], Item::Ins(p) if sets_z_from_w(p)) {
            dead[i] = true;
        }
    }
    let changed = dead.iter().any(|&d| d);
    if changed {
        let mut n = 0;
        items.retain(|_| {
            n += 1;
            !dead[n - 1]
        });
    }
    changed
}

/// Whether `WREG` and every flag are dead from item `from` on: each path overwrites them, or ends
/// the statement, before anything could read them. Anything it cannot follow counts as a read.
fn w_and_flags_dead(items: &[Item], from: usize, depth: u8) -> bool {
    dead_from(items, from, depth, true, ALL)
}

fn dead_from(items: &[Item], from: usize, depth: u8, mut w: bool, mut needed: u8) -> bool {
    let label_at = |target: &str| items.iter().position(|x| matches!(x, Item::Label(l) if l == target));
    for (k, it) in items.iter().enumerate().skip(from) {
        match it {
            Item::Comment(_) | Item::Label(_) => {}
            Item::Fence => return true,
            Item::Br(Cc::Always, target) if depth > 0 => {
                return label_at(target).is_some_and(|p| dead_from(items, p + 1, depth - 1, w, needed));
            }
            // A bit skip over a branch: the branch target and the code after it must both be dead.
            Item::Ins(t) if depth > 0 && matches!(parse(t), Some((m, _)) if m == "btfsc" || m == "btfss") => {
                let Some(Item::Br(Cc::Always, target)) = items.get(k + 1) else { return false };
                return label_at(target).is_some_and(|p| dead_from(items, p + 1, depth - 1, w, needed))
                    && dead_from(items, k + 2, depth - 1, w, needed);
            }
            // The flags are clobbered across a return (docs/ABI.md); `WREG` may carry the result.
            Item::Ins(t) if matches!(parse(t), Some((m, _)) if m == "return" || m == "retlw") => return !w,
            Item::Ins(t) => match effect(t) {
                None => return false,
                Some(e) => {
                    if (w && e.reads.contains(&Loc::W)) || e.flags_r & needed != 0 {
                        return false;
                    }
                    if e.writes.contains(&Loc::W) {
                        w = false;
                    }
                    needed &= !e.flags_w;
                    if !w && needed == 0 {
                        return true;
                    }
                }
            },
            _ => return false,
        }
    }
    false
}

/// The branch condition equal to `btfsc`/`btfss` of a STATUS flag bit followed by `bra` (one word instead of two):
/// `btfsc STATUS, 0` runs the branch when C is set, `btfss` when it is clear. DC (bit 1) has no conditional branch.
fn status_cc(bit_text: &str, branch_when_set: bool) -> Option<Cc> {
    let (_, rest) = bit_text.trim().split_once(char::is_whitespace)?;
    let mut parts = rest.split(',').map(str::trim);
    if parts.next()? != "STATUS" {
        return None;
    }
    let bit = parts.next()?;
    let cc = match (bit, branch_when_set) {
        ("0", true) => Cc::C,
        ("0", false) => Cc::Nc,
        ("2", true) => Cc::Z,
        ("2", false) => Cc::Nz,
        ("3", true) => Cc::Ov,
        ("3", false) => Cc::Nov,
        ("4", true) => Cc::N,
        ("4", false) => Cc::Nn,
        _ => return None,
    };
    Some(cc)
}

/// `movff X, Y ; movf Y, w` (3 words) is `movf X, w ; movwf Y` (2): `WREG` and `Y` get the same value, and Z and N come
/// from the same byte. Only for compiler-placed bytes in the Access Bank (no SFR is read back or read an extra time), and
/// not for a `movff` that a skip guards or that sits in a kept block.
fn pass_movff_reload(items: &mut [Item], env: &Env) -> bool {
    let keep = protected(items);
    let mut changed = false;
    for i in 0..items.len().saturating_sub(1) {
        if keep[i] || keep[i + 1] {
            continue;
        }
        let (Item::Ins(a), Item::Ins(b)) = (&items[i], &items[i + 1]) else { continue };
        let Some((m, o)) = parse(a) else { continue };
        if m != "movff" || o.len() != 2 {
            continue;
        }
        let (x, y) = (o[0].to_string(), o[1].to_string());
        if !matches!(parse(b), Some((m, o)) if m == "movf" && o.len() == 3 && o[0] == y && o[1] == "w" && o[2] == "c") {
            continue;
        }
        if x == y || !env.is_access(&x) || !env.is_access(&y) || is_indirect(&x) || is_indirect(&y) {
            continue;
        }
        items[i] = Item::Ins(Ins::new(format!("movf {x}, w, c")));
        items[i + 1] = Item::Ins(Ins::new(format!("movwf {y}, c")));
        changed = true;
    }
    changed
}

/// `<op into WREG> ; movlw 0 ; btfss STATUS, 2 ; movlw 1`, a non-zero test made a Boolean (`Result = (v And m) <> 0`):
/// when Z tells whether `WREG` is zero, the skip is taken only with `WREG` already 0, so the `movlw 0` is not needed.
/// `movlw` changes no flag, so `WREG` and the flags come out the same on both paths.
fn pass_bool_nonzero(items: &mut Vec<Item>) -> bool {
    let keep = protected(items);
    let mut gone = Vec::new();
    for i in 1..items.len().saturating_sub(2) {
        let (Item::Ins(a), Item::Ins(b), Item::Ins(c)) = (&items[i], &items[i + 1], &items[i + 2]) else { continue };
        if keep[i] || keep[i + 1] {
            continue;
        }
        let lit = |t: &str| parse(t).filter(|(m, o)| m == "movlw" && o.len() == 1).and_then(|(_, o)| parse_lit(o[0]));
        if lit(a) != Some(0) || !matches!(lit(c), Some(v) if v != 0) {
            continue;
        }
        if !matches!(parse(b), Some((m, o)) if m == "btfss" && o.len() >= 2 && o[0] == "STATUS" && o[1] == "2") {
            continue;
        }
        // A store tested at once is `pass_flag_branch`'s pattern, which needs the `movlw 0` and saves more.
        let tested = matches!(items.get(i + 3), Some(Item::Ins(t)) if parse(t).is_some_and(|(m, o)| m == "movwf" && !o.is_empty() && {
            let sym = o[0];
            let mut r = i + 4;
            while matches!(items.get(r), Some(Item::Fence | Item::Comment(_))) {
                r += 1;
            }
            matches!(items.get(r), Some(Item::Ins(u)) if parse(u).is_some_and(|(m, o)| m == "movf" && o.first() == Some(&sym)))
        }));
        if !tested && z_from_w(items, i) {
            gone.push(i);
        }
    }
    for &i in gone.iter().rev() {
        items.remove(i);
    }
    !gone.is_empty()
}

/// A bit test turned into a Boolean and compared (`movlw 0 ; btfsc R,b ; movlw 1 ; xorlw K ; bnz L`)
/// becomes the bit-skip branch itself (`btfsc R,b ; bra L`), when nothing reads `WREG` or the flags
/// on either path.
fn pass_bit_branch(items: &mut Vec<Item>) -> bool {
    let mut changed = false;
    let mut i = 0;
    // Computed once and again after each rewrite (it parses every item, so per item it made the pass quadratic).
    let mut keep = protected(items);
    while i < items.len() {
        if let Some((n, new)) = match_bit_branch(items, i, &keep) {
            // `n` items from `i`, minus an optional `movlb` between them that is kept.
            items.splice(i..i + n, new);
            keep = protected(items);
            changed = true;
        }
        i += 1;
    }
    changed
}

fn match_bit_branch(items: &[Item], i: usize, keep: &[bool]) -> Option<(usize, Vec<Item>)> {
    let ins = |k: usize| -> Option<(Mn<'_>, Ops<'_>)> {
        match items.get(k)? {
            Item::Ins(t) if !keep[k] => parse(t),
            _ => None,
        }
    };
    let (m, o) = ins(i)?;
    if m != "movlw" || o.len() != 1 || parse_lit(o[0]) != Some(0) {
        return None;
    }
    let mut k = i + 1;
    let mut bank = None;
    if let Some((m, _)) = ins(k)
        && m == "movlb"
    {
        bank = Some(items[k].clone());
        k += 1;
    }
    let (skip, bit) = ins(k)?;
    if skip != "btfsc" && skip != "btfss" {
        return None;
    }
    let bit_text = match &items[k] {
        Item::Ins(t) => t.clone(),
        _ => return None,
    };
    let _ = bit;
    // The instruction after a skip is flagged protected; look at it directly.
    let (m, o) = match items.get(k + 1)? {
        Item::Ins(t) => parse(t)?,
        _ => return None,
    };
    if m != "movlw" || o.len() != 1 || parse_lit(o[0]) != Some(1) {
        return None;
    }
    let (m, o) = match items.get(k + 2)? {
        Item::Ins(t) => parse(t)?,
        _ => return None,
    };
    if m != "xorlw" || o.len() != 1 {
        return None;
    }
    let kv = parse_lit(o[0])?;
    if kv > 1 || keep[i] || keep[k] || keep[k + 2] {
        return None;
    }
    let Item::Br(cc, target) = items.get(k + 3)? else { return None };
    let taken_when_equal = match cc {
        Cc::Z => true,
        Cc::Nz => false,
        _ => return None,
    };
    if keep[k + 3] {
        return None;
    }
    // W is the bit (btfsc) or its complement (btfss); the branch is taken when W == K is `taken_when_equal`.
    let w_is_bit = skip == "btfsc";
    // Bit value at which the branch is taken.
    let bit_when_taken = (kv == 1) == (w_is_bit == taken_when_equal);
    if !w_and_flags_dead(items, k + 4, 4) {
        return None;
    }
    let target_at = items.iter().position(|x| matches!(x, Item::Label(l) if l == target))?;
    if !w_and_flags_dead(items, target_at + 1, 4) {
        return None;
    }
    // `btfsc` runs the branch when the bit is set.
    let mn = if bit_when_taken { "btfsc" } else { "btfss" };
    let rest = bit_text.trim().split_once(char::is_whitespace)?.1.to_string();
    let mut new = Vec::new();
    if let Some(b) = bank {
        new.push(b);
    }
    if let Some(cc) = status_cc(&bit_text, bit_when_taken) {
        new.push(Item::Br(cc, target.clone()));
    } else {
        new.push(Item::Ins(Ins::new(format!("{mn} {rest}"))));
        new.push(Item::Br(Cc::Always, target.clone()));
    }
    Some((k + 4 - i, new))
}

/// Whether anything but the item at `skip` names the label `name`.
fn label_referenced(items: &[Item], name: &str, skip: usize) -> bool {
    items.iter().enumerate().any(|(k, it)| {
        k != skip
            && match it {
                Item::Br(_, t) | Item::Call(t) => t == name,
                Item::SkipBr(ins, t) => t == name || ins.contains(name),
                Item::Ins(t) | Item::Raw(t) => t.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_')).any(|w| w == name),
                _ => false,
            }
    })
}

/// A Boolean made on two paths and tested at once becomes a jump on each path:
///
/// ```text
///     movlw A ; bra J ; X: movlw B ; J: movwf R ; movf R, w ; bz T      (A, B = 0, 1 in either order)
/// ```
/// is `movlw A ; movwf R ; bra T-or-next ; X: movlw B ; movwf R ; ...`. Each path keeps its own store to `R` (the
/// write-only pass drops them when nothing reads `R`) and the value in `WREG`; only the flags `movf` set are lost,
/// so none may be read at either destination. `J` must be reached only by the first path.
fn pass_bool_thread(items: &mut Vec<Item>, env: &Env) -> bool {
    let mut changed = false;
    let mut i = 0;
    // Computed once and again after each rewrite (it parses every item, so per item it made the pass quadratic).
    let mut keep = protected(items);
    while i < items.len() {
        if let Some((n, new)) = match_bool_thread(items, i, &keep, env) {
            items.splice(i..i + n, new);
            keep = protected(items);
            changed = true;
        }
        i += 1;
    }
    changed
}

fn match_bool_thread(items: &[Item], i: usize, keep: &[bool], env: &Env) -> Option<(usize, Vec<Item>)> {
    let lit = |k: usize| -> Option<u8> {
        match items.get(k)? {
            Item::Ins(t) if !keep[k] => {
                let (m, o) = parse(t)?;
                if m == "movlw" && o.len() == 1 { parse_lit(o[0]).filter(|v| *v <= 1) } else { None }
            }
            _ => None,
        }
    };
    // The index of the next instruction-like item at or after `k`, passing statement ends and comments.
    let skip_marks = |mut k: usize| {
        while matches!(items.get(k), Some(Item::Fence | Item::Comment(_))) {
            k += 1;
        }
        k
    };
    let a = lit(i)?;
    let Item::Br(Cc::Always, join) = items.get(i + 1)? else { return None };
    if keep[i + 1] {
        return None;
    }
    let mut k = i + 2;
    let mut entry = Vec::new();
    while let Some(Item::Label(l)) = items.get(k) {
        entry.push(Item::Label(l.clone()));
        k += 1;
    }
    if entry.is_empty() {
        return None;
    }
    let b = lit(k)?;
    if b == a {
        return None;
    }
    k += 1;
    // Only the join label may sit here: any other entry would arrive with an unknown `WREG`.
    match items.get(k)? {
        Item::Label(l) if l == join => {}
        _ => return None,
    }
    if label_referenced(items, join, i + 1) {
        return None;
    }
    k += 1;
    let (m, o) = match items.get(k)? {
        Item::Ins(t) if !keep[k] => parse(t)?,
        _ => return None,
    };
    if m != "movwf" || o.is_empty() {
        return None;
    }
    let sym = o[0];
    let store = items[k].clone();
    k = skip_marks(k + 1);
    let (m, o) = match items.get(k)? {
        Item::Ins(t) if !keep[k] => parse(t)?,
        _ => return None,
    };
    if m != "movf" || o.len() < 2 || o[0] != sym || o[1] != "w" {
        return None;
    }
    k += 1;
    // The generator's zero test of `WREG`, when it is still there.
    if let Some(Item::Ins(t)) = items.get(k)
        && matches!(parse(t), Some((m, o)) if (m == "iorlw" || m == "xorlw") && o.len() == 1 && parse_lit(o[0]) == Some(0))
        && !keep[k]
    {
        k += 1;
    }
    let Item::Br(cc, target) = items.get(k)? else { return None };
    if keep[k] || !matches!(cc, Cc::Z | Cc::Nz) {
        return None;
    }
    let end = k + 1;
    // Taken when the Boolean is zero (`bz`) or non-zero (`bnz`).
    let taken = |v: u8| (*cc == Cc::Z) == (v == 0);
    // Both destinations must not read the flags `movf` set.
    let target_at = items.iter().position(|x| matches!(x, Item::Label(l) if l == target))?;
    if !dead_paths(items, end, false, Z | N) || !dead_paths(items, target_at + 1, false, Z | N) {
        return None;
    }
    let droppable = bool_store_droppable(items, sym, i..end, end, target_at, env);
    let first = |v: u8| -> Vec<Item> { if droppable { vec![] } else { vec![Item::Ins(Ins::new(format!("movlw {v}"))), store.clone()] } };
    let mut new = first(a);
    if taken(a) {
        new.push(Item::Br(Cc::Always, target.clone()));
        new.extend(entry);
        new.extend(first(b));
    } else {
        let rest = format!("{join}f");
        new.push(Item::Br(Cc::Always, rest.clone()));
        new.extend(entry);
        new.extend(first(b));
        new.push(Item::Br(Cc::Always, target.clone()));
        new.push(Item::Label(rest));
    }
    Some((end - i, new))
}

/// Whether the store of a Boolean to `sym`, made only to be tested at once, can go with the value in `WREG`: nothing
/// else reads `sym` (writes elsewhere do not count) and `WREG` is dead at both destinations (the fall-through at
/// `end` and the label after `target_at`). `own` is the item range of the sequence itself.
fn bool_store_droppable(items: &[Item], sym: &str, own: std::ops::Range<usize>, end: usize, target_at: usize, env: &Env) -> bool {
    let ident = |t: &str, name: &str| t.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_')).any(|w| w == name);
    let used = items.iter().enumerate().any(|(n, it)| {
        if own.contains(&n) {
            return false;
        }
        match it {
            Item::Ins(t) => {
                if matches!(parse(t), Some((m, o)) if m == "movwf" && o.first() == Some(&sym)) {
                    return false;
                }
                ident(t, sym)
            }
            Item::Raw(t) => ident(t, sym),
            Item::Label(t) | Item::Call(t) | Item::Br(_, t) | Item::Comment(t) => ident(t, sym),
            Item::SkipBr(ins, t) => ident(ins, sym) || ident(t, sym),
            _ => false,
        }
    });
    !env.keep_writes
        && sym.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_')).filter(|w| !w.is_empty()).count() == 1
        && env.is_plain(sym)
        && !sym.starts_with("__")
        && !used
        && dead_paths(items, end, true, 0)
        && dead_paths(items, target_at + 1, true, 0)
}

/// A flag or bit turned into a Boolean, stored, and tested at once
/// (`movlw 0 ; btfsc X ; movlw 1 ; movwf R ; movf R, w ; bnz L`) becomes the bit-skip branch itself
/// (`btfsc X ; bra L`), when nothing else reads `R` and neither `WREG` nor the flags are read on either path.
fn pass_flag_branch(items: &mut Vec<Item>, env: &Env) -> bool {
    let mut changed = false;
    let mut i = 0;
    let mut keep = protected(items);
    while i < items.len() {
        if let Some((n, new)) = match_flag_branch(items, i, &keep, env) {
            items.splice(i..i + n, new);
            keep = protected(items);
            changed = true;
        }
        i += 1;
    }
    changed
}

fn match_flag_branch(items: &[Item], i: usize, keep: &[bool], env: &Env) -> Option<(usize, Vec<Item>)> {
    let ins = |k: usize| -> Option<(Mn<'_>, Ops<'_>)> {
        match items.get(k)? {
            Item::Ins(t) if !keep[k] => parse(t),
            _ => None,
        }
    };
    let (m, o) = ins(i)?;
    if m != "movlw" || o.len() != 1 || parse_lit(o[0]) != Some(0) {
        return None;
    }
    let mut k = i + 1;
    let mut bank = None;
    if matches!(ins(k), Some((m, _)) if m == "movlb") {
        bank = Some(items[k].clone());
        k += 1;
    }
    let (skip, _) = ins(k)?;
    if skip != "btfsc" && skip != "btfss" {
        return None;
    }
    let Item::Ins(bit_text) = &items[k] else { return None };
    // The instruction after a skip is flagged protected; look at it directly.
    let (m, o) = match items.get(k + 1)? {
        Item::Ins(t) => parse(t)?,
        _ => return None,
    };
    if m != "movlw" || o.len() != 1 || parse_lit(o[0]) != Some(1) {
        return None;
    }
    let (m, o) = ins(k + 2)?;
    if m != "movwf" || o.is_empty() {
        return None;
    }
    let sym = o[0];
    // Statement ends and comments may sit between the store and the test.
    let mut r = k + 3;
    while matches!(items.get(r), Some(Item::Fence | Item::Comment(_))) {
        r += 1;
    }
    let (m, o) = ins(r)?;
    // `movf R, f` tests it too (`If good Then`), and leaves the same `WREG`.
    if m != "movf" || o.len() < 2 || o[0] != sym || (o[1] != "w" && o[1] != "f") {
        return None;
    }
    let mut e = r + 1;
    if o[1] == "w" && matches!(ins(e), Some((m, o)) if (m == "iorlw" || m == "xorlw") && o.len() == 1 && parse_lit(o[0]) == Some(0)) {
        e += 1;
    }
    let Item::Br(cc, target) = items.get(e)? else { return None };
    if keep[e] || keep[i] || keep[k] {
        return None;
    }
    let nonzero_taken = match cc {
        Cc::Nz => true,
        Cc::Z => false,
        _ => return None,
    };
    let end = e + 1;
    let target_at = items.iter().position(|x| matches!(x, Item::Label(l) if l == target))?;
    if !dead_paths(items, end, false, Z | N) || !dead_paths(items, target_at + 1, false, Z | N) {
        return None;
    }
    // W is the bit (btfsc) or its complement (btfss); the branch runs when the bit is `bit_when_taken`.
    let bit_when_taken = (skip == "btfsc") == nonzero_taken;
    if !bool_store_droppable(items, sym, i..end, end, target_at, env) {
        // The Boolean is read again later (`good = (x = k)` then `If good`, and `good = False` in a loop), so it is
        // still made and stored; but a STATUS bit is untouched by `movlw`, `movlb` and `movwf`, so the branch can test
        // it in place of the reload. `WREG` holds the Boolean on both paths as before; only the flags differ, and
        // both destinations ignore them. Only for compiler-placed RAM nothing else can change in between (not `Volatile`, not
        // an SFR, not seen by a handler): the reload would otherwise read what is there now, not what was stored.
        if !env.is_plain(sym) || split_off(sym).is_none_or(|(n, _)| env.shared.contains(n)) {
            return None;
        }
        let cc = status_cc(bit_text, bit_when_taken)?;
        let mut new: Vec<Item> = items[i..=k + 2].to_vec();
        new.push(Item::Br(cc, target.clone()));
        return Some((end - i, new));
    }
    let mn = if bit_when_taken { "btfsc" } else { "btfss" };
    let rest = bit_text.trim().split_once(char::is_whitespace)?.1.to_string();
    let mut new = Vec::new();
    if let Some(b) = bank {
        new.push(b);
    }
    if let Some(cc) = status_cc(bit_text, bit_when_taken) {
        new.push(Item::Br(cc, target.clone()));
    } else {
        new.push(Item::Ins(Ins::new(format!("{mn} {rest}"))));
        new.push(Item::Br(Cc::Always, target.clone()));
    }
    Some((end - i, new))
}

/// A branch to a label that is followed by an unconditional branch goes straight to that branch's target.
fn pass_jump_thread(items: &mut [Item]) -> bool {
    let mut inside = false;
    let in_keep: Vec<bool> = items
        .iter()
        .map(|it| {
            if let Item::Keep(on) = it {
                inside = *on;
            }
            inside
        })
        .collect();
    let mut label_at: HashMap<&str, usize> = HashMap::default();
    for (k, it) in items.iter().enumerate() {
        if let Item::Label(l) = it {
            label_at.insert(l.as_str(), k);
        }
    }
    let mut updates = Vec::new();
    for (i, it) in items.iter().enumerate() {
        // A skip-and-branch (enhanced mid-range) is threaded like a conditional branch.
        let t = match it {
            Item::Br(_, t) | Item::SkipBr(_, t) => t,
            _ => continue,
        };
        if in_keep[i] {
            continue;
        }
        let Some(&p) = label_at.get(t.as_str()) else { continue };
        let mut k = p + 1;
        while matches!(items.get(k), Some(Item::Label(_) | Item::Comment(_) | Item::Fence)) {
            k += 1;
        }
        if let Some(Item::Br(Cc::Always, m)) = items.get(k)
            && m != t
            && !in_keep[k]
        {
            updates.push((i, m.clone()));
        }
    }
    let changed = !updates.is_empty();
    for (i, m) in updates {
        match &mut items[i] {
            Item::Br(_, t) | Item::SkipBr(_, t) => *t = m,
            _ => unreachable!("collected above"),
        }
    }
    changed
}

/// `btfsc X ; bra L1 ; bra L2 ; L1:` is `btfss X ; bra L2 ; L1:` (and the other way round): the skip does the work of
/// the first branch. Every match is rewritten.
fn pass_skip_over_branch(items: &mut Vec<Item>) -> bool {
    let mut changed = false;
    while skip_over_branch_once(items) {
        changed = true;
    }
    changed
}

fn skip_over_branch_once(items: &mut Vec<Item>) -> bool {
    let mut inside = false;
    let in_keep: Vec<bool> = items
        .iter()
        .map(|it| {
            if let Item::Keep(on) = it {
                inside = *on;
            }
            inside
        })
        .collect();
    // The test must not be the instruction another skip passes over: then the rewrite would land elsewhere.
    let keep = protected(items);
    // The items that matter: a source-line comment or a statement fence between the branches is no code.
    let real: Vec<usize> = (0..items.len()).filter(|&i| !matches!(items[i], Item::Comment(_) | Item::Fence)).collect();
    for w in real.windows(4) {
        let (i, j, k, m) = (w[0], w[1], w[2], w[3]);
        if in_keep[i] || in_keep[m] || keep[i] {
            continue;
        }
        let (Item::Ins(t), Item::Br(Cc::Always, l1), Item::Br(Cc::Always, l2), Item::Label(l)) =
            (&items[i], &items[j], &items[k], &items[m])
        else {
            continue;
        };
        if l1 != l || l2 == l1 {
            continue;
        }
        let Some((mn, o)) = parse(t) else { continue };
        let inverted = match mn.as_str() {
            "btfsc" => "btfss",
            "btfss" => "btfsc",
            _ => continue,
        };
        items[i] = Item::Ins(Ins::new(format!("{inverted} {}", o.join(", "))));
        items.remove(j);
        return true;
    }
    false
}

/// Enhanced mid-range: a bit skip that branches over an unconditional branch (`btfss f,b` + `bra L1`, `bra L2`, `L1:`, the
/// empty `While bit` loop) becomes the opposite skip branching to `L2` (`btfsc f,b` + `bra L2`, `L1:`).
fn pass_skipbr_over_branch(items: &mut Vec<Item>) -> bool {
    let keep = protected(items);
    let mut out = Vec::with_capacity(items.len());
    let mut inside = false;
    let mut changed = false;
    let mut i = 0;
    while i < items.len() {
        if let Item::Keep(on) = &items[i] {
            inside = *on;
        }
        if i + 2 < items.len()
            && !keep[i]
            && !inside
            && let (Item::SkipBr(t, l1), Item::Br(Cc::Always, l2), Item::Label(l)) = (&items[i], &items[i + 1], &items[i + 2])
            && l1 == l
            && l2 != l1
            && let Some((m, o)) = parse(t)
            && let Some(inv) = match m.as_str() {
                "btfsc" => Some("btfss"),
                "btfss" => Some("btfsc"),
                _ => None,
            }
        {
            out.push(Item::SkipBr(format!("{inv} {}", o.join(", ")), l2.clone()));
            changed = true;
            i += 2; // the label stays
            continue;
        }
        out.push(items[i].clone());
        i += 1;
    }
    if changed {
        *items = out;
    }
    changed
}

fn pass_branch_to_next(items: &mut Vec<Item>) -> bool {
    let mut dead = vec![false; items.len()];
    let keep = protected(items);
    for i in 0..items.len() {
        if keep[i] {
            continue;
        }
        let Item::Br(_, target) = &items[i] else { continue };
        let mut j = i + 1;
        while j < items.len() {
            match &items[j] {
                Item::Comment(_) | Item::Fence => j += 1,
                Item::Label(l) if l == target => {
                    dead[i] = true;
                    // The branch carried `WREG` (a routine that takes its argument there) into the target; once it is
                    // gone the code falls into the label, so a statement end between the two must go as well: it would
                    // tell the dead-store passes that nothing in `WREG` is read after it.
                    if matches!(&items[i], Item::Br(Cc::Always, _)) {
                        for (k, it) in items.iter().enumerate().take(j).skip(i + 1) {
                            if matches!(it, Item::Fence) {
                                dead[k] = true;
                            }
                        }
                    }
                    break;
                }
                Item::Label(_) => j += 1,
                _ => break,
            }
        }
    }
    let changed = dead.iter().any(|&d| d);
    if changed {
        let mut k = 0;
        items.retain(|_| {
            k += 1;
            !dead[k - 1]
        });
    }
    changed
}

/// `rcall f` right before `return` is a jump: the callee's own `return` goes back to our caller.
fn pass_tail_call(items: &mut [Item]) -> bool {
    let keep = protected(items);
    let mut changed = false;
    for i in 0..items.len() {
        if keep[i] {
            continue;
        }
        let Item::Call(target) = &items[i] else { continue };
        let mut j = i + 1;
        while matches!(items.get(j), Some(Item::Comment(_) | Item::Fence)) {
            j += 1;
        }
        if matches!(items.get(j), Some(Item::Ins(t)) if t.trim() == "return") && !keep[j] {
            items[i] = Item::Br(Cc::Always, target.clone());
            changed = true;
        }
    }
    changed
}

/// Instructions that follow a `return`, `retfie` or unconditional branch and carry no label can
/// never run.
fn pass_unreachable(items: &mut Vec<Item>) -> bool {
    let keep = protected(items);
    let mut dead = vec![false; items.len()];
    let mut live = true;
    for (i, it) in items.iter().enumerate() {
        match it {
            Item::Label(_) | Item::Raw(_) | Item::Org(_) | Item::Data(_) | Item::Keep(_) => live = true,
            Item::Comment(_) | Item::Fence => {}
            Item::Ins(_) | Item::Br(..) | Item::Call(_) if !live && !keep[i] => dead[i] = true,
            Item::Ins(t) => {
                let m = t.split_whitespace().next().unwrap_or("").to_ascii_lowercase();
                live = !(matches!(m.as_str(), "return" | "retfie" | "goto" | "retlw") || m == "bra") || keep[i];
            }
            Item::Br(Cc::Always, _) => live = keep[i],
            _ => live = true,
        }
    }
    let changed = dead.iter().any(|&d| d);
    if changed {
        let mut k = 0;
        items.retain(|_| {
            k += 1;
            !dead[k - 1]
        });
    }
    changed
}

/// The `__halt: bra __halt` that ends the main program is dropped when the code before it never
/// falls through (an endless `Do … Loop`). The label stays: the stack-depth count reads it.
fn pass_halt_loop(items: &mut Vec<Item>) -> bool {
    let Some(h) = items.iter().position(|i| matches!(i, Item::Label(l) if l == "__halt")) else { return false };
    if !matches!(items.get(h + 1), Some(Item::Br(Cc::Always, t)) if t == "__halt") {
        return false;
    }
    let named = items.iter().enumerate().any(|(k, i)| k != h + 1 && matches!(i, Item::Br(_, t) | Item::Call(t) if t == "__halt"));
    let mut j = h;
    while j > 0 && matches!(items[j - 1], Item::Comment(_) | Item::Fence) {
        j -= 1;
    }
    let ends = j > 0
        && match &items[j - 1] {
            // A `bra` that follows a skip instruction (`decfsz` / `bra` loop) is passed over when the skip is taken.
            Item::Br(Cc::Always, _) => !matches!(j.checked_sub(2).map(|k| &items[k]), Some(Item::Ins(t)) if is_skip(t)),
            Item::Ins(t) => matches!(t.split_whitespace().next(), Some("return" | "retfie" | "goto" | "retlw")),
            _ => false,
        };
    if named || !ends {
        return false;
    }
    items.remove(h + 1);
    true
}

/// Drops the compiler's own `_L` labels that nothing names. They only split straight runs of
/// code, which stops the other passes at them.
fn pass_unused_labels(items: &mut Vec<Item>) -> bool {
    let mut used: HashSet<&str> = HashSet::default();
    for it in items.iter() {
        match it {
            Item::Br(_, t) | Item::SkipBr(_, t) | Item::Call(t) => {
                used.insert(t.as_str());
            }
            Item::Ins(t) | Item::Raw(t) => {
                for tok in t.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_')) {
                    if tok.starts_with("_L") {
                        used.insert(tok);
                    }
                }
            }
            _ => {}
        }
    }
    let before = items.len();
    let used: HashSet<String> = used.into_iter().map(String::from).collect();
    items.retain(|it| !matches!(it, Item::Label(l) if l.starts_with("_L") && !used.contains(l)));
    items.len() != before
}

/// A polling loop `L: movlb k / … / bra L` that never changes the bank selects it once, before
/// the loop.
fn pass_hoist_movlb(items: &mut Vec<Item>) -> bool {
    let keep = protected(items);
    for i in 0..items.len() {
        let Item::Label(l) = &items[i] else { continue };
        if !l.starts_with("_L") {
            continue;
        }
        let mut m = i + 1;
        while matches!(items.get(m), Some(Item::Comment(_) | Item::Fence)) {
            m += 1;
        }
        let Some(Item::Ins(first)) = items.get(m) else { continue };
        if !first.starts_with("movlb ") || keep[m] {
            continue;
        }
        // The only other mention of the label is the branch that closes the loop.
        let refs: Vec<usize> = (0..items.len())
            .filter(|&k| match &items[k] {
                Item::Br(_, t) | Item::Call(t) => t == l,
                Item::Ins(t) | Item::Raw(t) => t.contains(l.as_str()),
                _ => false,
            })
            .collect();
        let [back] = refs[..] else { continue };
        if back < m || !matches!(&items[back], Item::Br(Cc::Always, _)) {
            continue;
        }
        let clean = (m + 1..back).all(|k| match &items[k] {
            Item::Ins(t) => !t.trim_start().starts_with("movlb"),
            Item::Br(..) | Item::Comment(_) | Item::Fence => true,
            _ => false,
        });
        if !clean {
            continue;
        }
        let mv = items.remove(m);
        items.insert(i, mv);
        return true;
    }
    false
}

/// Drops the statement ends between items `from` and `to`: the flags set at `from` now reach a branch past them, and no other pass lets flags
/// live past a fence (`pass_wreg` drops a load of a byte `WREG` already holds when the flags are dead at the next fence, which would leave the branch
/// reading stale flags).
fn fences_dead(items: &[Item], from: usize, to: usize, dead: &mut [bool]) {
    for n in from + 1..to {
        if matches!(items[n], Item::Fence) {
            dead[n] = true;
        }
    }
}

/// `movf s,w` / `movwf x` / `movf x,f`: the flags the first load set still describe `x`, so the
/// test of `x` repeats them. Likewise `decf x,f` / `movf x,f` (`s = s - 1 : If s = 0`): an arithmetic or logic
/// instruction that writes `x` has set Z (and on the PIC18 N) from the value `movf` would test, and leaves C alone
/// no differently. Only for compiler-placed RAM, whose read has no side effect.
fn pass_repeat_test(items: &mut Vec<Item>, env: &Env) -> bool {
    let keep = protected(items);
    let real: Vec<usize> = (0..items.len()).filter(|&i| !matches!(items[i], Item::Fence | Item::Comment(_))).collect();
    let mut dead = vec![false; items.len()];
    for w in real.windows(2) {
        let (i, j) = (w[0], w[1]);
        let (Item::Ins(a), Item::Ins(b)) = (&items[i], &items[j]) else { continue };
        if keep[i] || keep[j] {
            continue;
        }
        let (Some((ma, oa)), Some((mb, ob))) = (parse(a), parse(b)) else { continue };
        let sets_zn = matches!(
            ma.as_str(),
            "incf" | "decf" | "addwf" | "addwfc" | "subwf" | "subwfb" | "subfwb" | "andwf" | "iorwf" | "xorwf" | "comf" | "movf"
        );
        if sets_zn
            && oa.len() >= 2
            && matches!(oa[1], "f" | "1")
            && mb == "movf"
            && ob.len() >= 2
            && matches!(ob[1], "f" | "1")
            && oa[0] == ob[0]
            && oa.get(2) == ob.get(2)
            && env.is_plain(ob[0])
        {
            dead[j] = true;
            fences_dead(items, i, j, &mut dead);
        }
    }
    for w in real.windows(3) {
        let (i, j, k) = (w[0], w[1], w[2]);
        let (Item::Ins(a), Item::Ins(b), Item::Ins(c)) = (&items[i], &items[j], &items[k]) else { continue };
        if keep[j] || keep[k] {
            continue;
        }
        let (Some((ma, oa)), Some((mb, ob)), Some((mc, oc))) = (parse(a), parse(b), parse(c)) else { continue };
        let is_w = |o: &str| matches!(o, "w" | "0");
        let is_f = |o: &str| matches!(o, "f" | "1");
        if ma == "movf"
            && oa.len() >= 2
            && is_w(oa[1])
            && mb == "movwf"
            && !ob.is_empty()
            && mc == "movf"
            && oc.len() >= 2
            && oc[0] == ob[0]
            && is_f(oc[1])
            && env.is_plain(ob[0])
        {
            dead[k] = true;
            fences_dead(items, i, k, &mut dead);
        }
    }
    let changed = dead.iter().any(|&d| d);
    if changed {
        let mut k = 0;
        items.retain(|_| {
            k += 1;
            !dead[k - 1]
        });
    }
    changed
}

/// `movf x, w` / `xorlw 1` (or `0xFF`) / `bz` or `bnz`: `decf x, w` (or `incf`) sets Z exactly when `x` is 1 (or 255),
/// one word fewer, when nothing reads `WREG` (now `x - 1` instead of `x ^ 1`), N (now from `x - 1`) or the carry and
/// overflow flags the `decf` also writes, on either side of the branch. Not in a chain of compares that goes on with `xorlw` on `WREG`.
fn pass_incdec_test(items: &mut Vec<Item>) -> bool {
    let keep = protected(items);
    let real: Vec<usize> = (0..items.len()).filter(|&i| !matches!(items[i], Item::Comment(_))).collect();
    let mut edits: Vec<(usize, usize, String)> = Vec::new();
    for w in real.windows(3) {
        let (i, j, k) = (w[0], w[1], w[2]);
        let (Item::Ins(a), Item::Ins(b), Item::Br(Cc::Z | Cc::Nz, _)) = (&items[i], &items[j], &items[k]) else { continue };
        if keep[i] || keep[j] || keep[k] {
            continue;
        }
        let (Some((ma, oa)), Some((mb, ob))) = (parse(a), parse(b)) else { continue };
        if ma != "movf" || oa.len() < 2 || !matches!(oa[1], "w" | "0") || mb != "xorlw" || ob.len() != 1 {
            continue;
        }
        let op = match parse_lit(ob[0]) {
            Some(1) => "decf",
            Some(0xFF) => "incf",
            _ => continue,
        };
        if oa[0].eq_ignore_ascii_case("WREG") || !dead_paths(items, k, true, C | OV | N) {
            continue;
        }
        edits.push((i, j, format!("{op} {}", oa.join(", "))));
    }
    let changed = !edits.is_empty();
    for (i, j, t) in edits.into_iter().rev() {
        items[i] = Item::Ins(Ins::new(t));
        items.remove(j);
    }
    changed
}

/// `movwf x` / `incf x, w` (or `decf`): W already holds `x`, so `addlw 1` (or `addlw 0xFF`) gives the same W and the
/// same Z, N, C and OV without reading `x` again, and the store may then go (`pass_write_only`, `pass_dead_stores`).
fn pass_incdec_w(items: &mut [Item], env: &Env) -> bool {
    let keep = protected(items);
    let real: Vec<usize> = (0..items.len()).filter(|&i| !matches!(items[i], Item::Comment(_))).collect();
    let mut changed = false;
    for w in real.windows(2) {
        let (i, j) = (w[0], w[1]);
        let (Item::Ins(a), Item::Ins(b)) = (&items[i], &items[j]) else { continue };
        if keep[i] || keep[j] {
            continue;
        }
        let (Some((ma, oa)), Some((mb, ob))) = (parse(a), parse(b)) else { continue };
        if ma != "movwf" || oa.is_empty() || !matches!(mb.as_str(), "incf" | "decf") || ob.len() < 2 || !matches!(ob[1], "w" | "0") {
            continue;
        }
        if oa[0] != ob[0] || oa.get(1) != ob.get(2) || !env.is_plain(oa[0]) {
            continue;
        }
        let k = if mb == "incf" { "0x01" } else { "0xFF" };
        items[j] = Item::Ins(Ins::new(format!("addlw {k}")));
        changed = true;
    }
    changed
}

/// Small rewrites of adjacent instructions, each one word shorter:
/// * `movf X, w` / `addlw 1` (or `0xFF`) is `incf X, w` (`decf X, w`). On the PIC18 both set the same five flags from
///   the same sum; on the enhanced mid-range core `incf` leaves C and DC alone, so they must be dead.
/// * `op X, w` / `movwf X` is `op X, f` when `WREG` is not read afterwards (the flags are those of `op` either way).
/// * `movf X, w` / `op WREG, w` / `movwf X`, with `op` one of the commutative `addwf`, `andwf`, `iorwf`, `xorwf`, is
///   `movf X, w` / `op X, f` under the same condition.
/// * `movf X, w` / `movwf X` stores what is already there: the store goes.
///
/// `X` is compiler-placed RAM, so reading or writing it once more or less has no side effect.
fn pass_small(items: &mut Vec<Item>, env: &Env) -> bool {
    let keep = protected(items);
    let real: Vec<usize> = (0..items.len()).filter(|&i| !matches!(items[i], Item::Comment(_))).collect();
    let is_w = |d: Option<&&str>| d.is_some_and(|d| matches!(*d, "w" | "0"));
    let mut edits: Vec<(usize, Option<String>)> = Vec::new();
    let mut busy = HashSet::default();
    for (n, &i) in real.iter().enumerate() {
        let Some(&j) = real.get(n + 1) else { break };
        let (Item::Ins(a), Item::Ins(b)) = (&items[i], &items[j]) else { continue };
        if keep[i] || keep[j] || busy.contains(&i) {
            continue;
        }
        let (Some((ma, oa)), Some((mb, ob))) = (parse(a), parse(b)) else { continue };
        if oa.is_empty() || oa[0].eq_ignore_ascii_case("WREG") || !env.is_plain(oa[0]) || !is_w(oa.get(1)) {
            continue;
        }
        let acc = |o: &[&str], at: usize| o.get(at).map(|x| x.to_string());
        if ma == "movf" && mb == "addlw" && ob.len() == 1 {
            let op = match parse_lit(ob[0]) {
                Some(1) => "incf",
                Some(0xFF) => "decf",
                _ => continue,
            };
            if core16() && !dead_paths(items, j + 1, false, C) {
                continue;
            }
            edits.push((i, Some(format!("{op} {}", oa.join(", ")))));
            edits.push((j, None));
            busy.insert(j);
            continue;
        }
        if ma == "movf" && mb == "movwf" && ob.first() == oa.first() && acc(&ob, 1) == acc(&oa, 2) {
            edits.push((j, None));
            busy.insert(j);
            continue;
        }
        let rmw = matches!(
            ma.as_str(),
            "addwf"
                | "addwfc"
                | "subwf"
                | "subwfb"
                | "andwf"
                | "iorwf"
                | "xorwf"
                | "incf"
                | "decf"
                | "comf"
                | "swapf"
                | "rlcf"
                | "rrcf"
                | "rlncf"
                | "rrncf"
                | "rlf"
                | "rrf"
                | "lslf"
                | "lsrf"
                | "asrf"
        );
        if rmw && mb == "movwf" && ob.first() == oa.first() && acc(&ob, 1) == acc(&oa, 2) && dead_paths(items, j + 1, true, 0) {
            let mut o: Vec<&str> = oa.to_vec();
            o[1] = "f";
            edits.push((i, Some(format!("{ma} {}", o.join(", ")))));
            edits.push((j, None));
            busy.insert(j);
            continue;
        }
        // movf X, w / op WREG, w / movwf X
        if ma == "movf"
            && matches!(mb.as_str(), "addwf" | "andwf" | "iorwf" | "xorwf")
            && ob.first().is_some_and(|x| x.eq_ignore_ascii_case("WREG"))
            && is_w(ob.get(1))
        {
            let Some(&k) = real.get(n + 2) else { continue };
            let Item::Ins(c) = &items[k] else { continue };
            let Some((mc, oc)) = parse(c) else { continue };
            if keep[k] || mc != "movwf" || oc.first() != oa.first() || acc(&oc, 1) != acc(&oa, 2) || !dead_paths(items, k + 1, true, 0) {
                continue;
            }
            let mut o: Vec<&str> = oa.to_vec();
            o[1] = "f";
            edits.push((j, Some(format!("{mb} {}", o.join(", ")))));
            edits.push((k, None));
            busy.insert(j);
            busy.insert(k);
        }
    }
    let changed = !edits.is_empty();
    edits.sort_by_key(|e| e.0);
    for (i, t) in edits.into_iter().rev() {
        match t {
            Some(t) => items[i] = Item::Ins(Ins::new(t)),
            None => {
                items.remove(i);
            }
        }
    }
    changed
}

/// A branch to a label that is followed by nothing but `return` is that `return`: the same size and two cycles less.
fn pass_branch_to_return(items: &mut [Item]) -> bool {
    let keep = protected(items);
    let mut changed = false;
    for i in 0..items.len() {
        let Item::Br(Cc::Always, target) = &items[i] else { continue };
        if keep[i] {
            continue;
        }
        let Some(p) = items.iter().position(|x| matches!(x, Item::Label(l) if l == target)) else { continue };
        let mut k = p + 1;
        while matches!(items.get(k), Some(Item::Comment(_) | Item::Fence | Item::Label(_))) {
            k += 1;
        }
        if matches!(items.get(k), Some(Item::Ins(t)) if t.trim() == "return") && !keep[k] {
            items[i] = Item::Ins(Ins::new("return".to_string()));
            changed = true;
        }
    }
    changed
}

/// A compiler-placed byte of a variable that no interrupt handler sees and that is not a scratch register.
fn own_byte(env: &Env, sym: &str) -> bool {
    scratch(sym).is_none() && !is_indirect(sym) && env.is_plain(sym) && split_off(sym).is_some_and(|(n, _)| !env.shared.contains(n))
}

/// `If a = b ... ElseIf a < b` on the same operands (a binary search) compares once (PIC18):
///
/// ```text
///     <load a>; xorwf K, w; bnz L; ...; L: <load a>; cpfsgt K; bra M
/// ```
/// becomes `<load a>; subwf K, w; bnz L; ...; L: bnc M` (`bc M` for `cpfslt`): the subtract gives the same Z, and at
/// `L`, where the two differ, its carry says which is larger. `L` must be reached by that branch alone, the load
/// must read only the program's own RAM (through FSR0 only after its own `lfsr`), and neither `WREG` nor a flag
/// may be read after the second test, nor C or OV on the equal path.
fn pass_shared_compare(items: &mut Vec<Item>, env: &Env) -> bool {
    if core16() {
        return false;
    }
    let keep = protected(items);
    let n = items.len();
    for x in 0..n.saturating_sub(1) {
        let Item::Ins(t) = &items[x] else { continue };
        if keep[x] || keep[x + 1] {
            continue;
        }
        let Some((m, o)) = parse(t) else { continue };
        if m != "xorwf" || o.len() != 3 || !matches!(o[1], "w" | "0") || !own_byte(env, o[0]) {
            continue;
        }
        let (k, acc) = (o[0].to_string(), o[2].to_string());
        let Item::Br(Cc::Nz, l) = &items[x + 1] else { continue };
        let l = l.clone();
        let Some(p) = items.iter().position(|it| matches!(it, Item::Label(q) if *q == l)) else { continue };
        if p <= x + 2 || label_referenced(items, &l, x + 1) {
            continue;
        }
        // Not fallen into: what stands before the label is a jump or a return that always runs.
        let mut b = p - 1;
        while b > x + 1 && matches!(items[b], Item::Comment(_) | Item::Fence) {
            b -= 1;
        }
        let closed = !keep[b]
            && match &items[b] {
                Item::Br(Cc::Always, _) => true,
                Item::Ins(u) => matches!(parse(u), Some((m, _)) if m == "return"),
                _ => false,
            };
        if !closed {
            continue;
        }
        // The second load, up to the compare.
        let mut q = p + 1;
        let mut s2: Vec<usize> = Vec::new();
        let found = loop {
            match items.get(q) {
                Some(Item::Comment(_)) => {}
                Some(Item::Ins(u)) if !keep[q] => {
                    if matches!(parse(u), Some((m, _)) if m == "cpfsgt" || m == "cpfslt") {
                        break true;
                    }
                    s2.push(q);
                }
                _ => break false,
            }
            q += 1;
        };
        if !found || s2.is_empty() {
            continue;
        }
        let Item::Ins(ct) = &items[q] else { continue };
        let Some((cm, co)) = parse(ct) else { continue };
        if co.len() != 2 || co[0] != k || co[1] != acc {
            continue;
        }
        let cc = if cm == "cpfsgt" { Cc::Nc } else { Cc::C };
        let Some(Item::Br(Cc::Always, mlab)) = items.get(q + 1) else { continue };
        let mlab = mlab.clone();
        let Some(m_at) = items.iter().position(|it| matches!(it, Item::Label(z) if *z == mlab)) else { continue };
        // The first load: the same instructions right before the `xorwf`.
        let mut s1: Vec<usize> = Vec::new();
        let mut j = x;
        let mut ok = true;
        while s1.len() < s2.len() {
            if j == 0 {
                ok = false;
                break;
            }
            j -= 1;
            match &items[j] {
                Item::Comment(_) => {}
                Item::Ins(_) if !keep[j] => s1.push(j),
                _ => {
                    ok = false;
                    break;
                }
            }
        }
        if !ok {
            continue;
        }
        s1.reverse();
        let text = |i: usize| match &items[i] {
            Item::Ins(u) => u.trim().to_string(),
            _ => String::new(),
        };
        if s1.iter().zip(&s2).any(|(&a, &b)| text(a) != text(b)) {
            continue;
        }
        // The load only reads, starts from memory (not from what `WREG` held) and leaves its value in `WREG`.
        let mut pointed = false;
        let mut started = false;
        let pure = s2.iter().all(|&i| {
            let u = text(i);
            let low = u.to_ascii_lowercase();
            if let Some(rest) = low.strip_prefix("lfsr ") {
                let sym = u[5..].split_once(',').map(|(_, v)| v.trim().to_string()).unwrap_or_default();
                pointed = rest.trim_start().starts_with('0') && own_byte(env, &sym);
                return pointed;
            }
            let Some(e) = effect(&u) else { return false };
            if !e.wmem.is_empty() || e.writes != [Loc::W] || e.flags_r != 0 {
                return false;
            }
            if !started && e.reads.contains(&Loc::W) {
                return false;
            }
            started = true;
            e.rmem.iter().all(|r| own_byte(env, r) || (pointed && matches!(r.to_ascii_uppercase().as_str(), "PLUSW0" | "INDF0")))
        });
        if !pure || !started {
            continue;
        }
        if !dead_paths(items, x + 2, false, C | OV) || !dead_paths(items, m_at, true, ALL) || !dead_paths(items, q + 2, true, ALL) {
            continue;
        }
        items[x] = Item::Ins(Ins::new(format!("subwf {k}, w, {acc}")));
        items[q] = Item::Br(cc, mlab);
        let mut gone = s2;
        gone.push(q + 1);
        let mut i = 0;
        items.retain(|_| {
            i += 1;
            !gone.contains(&(i - 1))
        });
        return true;
    }
    false
}

/// `movf A, w; subwf B, w; bc L` with `WREG` already holding `B` (it was just stored there) is `cpfsgt A; bra L`
/// (PIC18): one word less, when neither `WREG` nor a flag is read on either path.
fn pass_cpfs_held(items: &mut Vec<Item>, env: &Env) -> bool {
    if core16() {
        return false;
    }
    let keep = protected(items);
    for i in 0..items.len().saturating_sub(2) {
        if keep[i] || keep[i + 1] || keep[i + 2] {
            continue;
        }
        let (Item::Ins(t0), Item::Ins(t1), Item::Br(Cc::C, l)) = (&items[i], &items[i + 1], &items[i + 2]) else { continue };
        let (Some((m0, o0)), Some((m1, o1))) = (parse(t0), parse(t1)) else { continue };
        if m0 != "movf" || o0.len() != 3 || !matches!(o0[1], "w" | "0") || m1 != "subwf" || o1.len() != 3 || !matches!(o1[1], "w" | "0") {
            continue;
        }
        if !own_byte(env, o0[0]) || !own_byte(env, o1[0]) || may_alias(env, o0[0], o1[0]) || !w_holds(items, i, o1[0]) {
            continue;
        }
        let Some(at) = items.iter().position(|it| matches!(it, Item::Label(z) if z == l)) else { continue };
        if !dead_paths(items, at, true, ALL) || !dead_paths(items, i + 3, true, ALL) {
            continue;
        }
        let l = l.clone();
        items[i] = Item::Ins(Ins::new(format!("cpfsgt {}, {}", o0[0], o0[2])));
        items[i + 1] = Item::Br(Cc::Always, l);
        items.remove(i + 2);
        return true;
    }
    false
}

/// What an FSR is known to hold at a point of the code (`fsr_flow`).
#[derive(Clone, Copy, PartialEq)]
enum F {
    /// No path reaches the point yet.
    Top,
    /// The address an `lfsr` loaded: its operand, lower case, by its number in the table `fsr_flow` returns.
    Is(u32),
    Unknown,
}

/// What each of FSR0..2 holds before every item, by a forward data-flow analysis, with the addresses `F::Is`
/// numbers; `None` when the code has a branch it cannot place.
fn fsr_flow(items: &[Item]) -> Option<(Vec<[F; 3]>, Vec<String>)> {
    let n = items.len();
    let mut label_at: HashMap<&str, usize> = HashMap::default();
    for (i, it) in items.iter().enumerate() {
        if let Item::Label(l) = it {
            label_at.insert(l.as_str(), i);
        }
    }
    let is_branch = |m: &str| matches!(m, "bra" | "goto" | "bz" | "bnz" | "bc" | "bnc" | "bn" | "bnn" | "bov" | "bnov");
    // A label named by anything but a branch can be entered from anywhere.
    let mut named: HashSet<&str> = HashSet::default();
    for it in items.iter() {
        let t = match it {
            Item::Raw(t) => t,
            Item::Ins(t) if !matches!(parse(t), Some((m, _)) if is_branch(&m)) => t,
            _ => continue,
        };
        for tok in t.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_')) {
            if let Some((&l, _)) = label_at.get_key_value(tok) {
                named.insert(l);
            }
        }
    }
    let next_real = |mut i: usize| {
        while i < n && matches!(items[i], Item::Comment(_) | Item::Fence | Item::Keep(_)) {
            i += 1;
        }
        i
    };
    // A computed jump can land on any label after it (a jump table), where no edge shows it.
    let computed = items.iter().enumerate().any(|(i, it)| match it {
        Item::Raw(t) => contains_ci(t, "pcl"),
        // The jump of a dense `Select` is modelled below (its table entries are edges), and the read of PCL before it
        // only sets PCLATH and PCLATU.
        Item::Ins(t) => contains_ci(t, "pcl") && !is_pcl_latch(t) && jump_table(items, i).is_none(),
        _ => false,
    });
    // What each item does, worked out once: the sweeps below visit every item many times. The addresses an `lfsr`
    // loads are numbered, so a state is three small numbers.
    enum Out {
        Same,
        Unknown,
        Set(usize, u32),
    }
    struct Step {
        out: Out,
        falls: bool,
        edges: Vec<usize>,
        skip_to: Option<usize>,
        /// Reaching this item means giving up (a branch that cannot be placed).
        bail: bool,
    }
    let mut addrs: Vec<String> = Vec::new();
    let mut addr_ix: HashMap<String, u32> = HashMap::default();
    let steps: Vec<Step> = items
        .iter()
        .enumerate()
        .map(|(i, it)| {
            let mut st = Step { out: Out::Same, falls: true, edges: Vec::new(), skip_to: None, bail: false };
            match it {
                Item::Comment(_) | Item::Fence | Item::Keep(_) | Item::Label(_) | Item::Fit(_) => {}
                Item::Call(_) | Item::Raw(_) | Item::Org(_) => st.out = Out::Unknown,
                Item::SkipBr(..) => st.bail = true,
                Item::Data(_) => st.falls = false,
                Item::Br(cc, l) => {
                    // A branch out of the item list's labels leaves the code this pass looks at.
                    if let Some(&k) = label_at.get(l.as_str()) {
                        st.edges.push(k);
                    }
                    st.falls = *cc != Cc::Always;
                }
                Item::Ins(t) => match parse(t) {
                    None => st.out = Out::Unknown,
                    Some((mn, ops)) => match mn.as_str() {
                        "lfsr" => {
                            let v = ops.get(1).map(|v| v.to_ascii_lowercase()).unwrap_or_default();
                            match ops.first().and_then(|k| k.parse::<usize>().ok()) {
                                Some(k) if k < 3 && !v.is_empty() && ops.len() == 2 => {
                                    let id = *addr_ix.entry(v.clone()).or_insert_with(|| {
                                        addrs.push(v);
                                        addrs.len() as u32 - 1
                                    });
                                    st.out = Out::Set(k, id);
                                }
                                _ => st.out = Out::Unknown,
                            }
                        }
                        "return" | "retlw" | "retfie" | "reset" => st.falls = false,
                        "addwf" | "brw" if jump_table(items, i).is_some() => {
                            st.edges.extend(jump_table(items, i).unwrap_or_default());
                            st.falls = false;
                        }
                        "call" | "rcall" => st.out = Out::Unknown,
                        m if is_branch(m) => {
                            match ops.first().and_then(|o| label_at.get(*o)) {
                                Some(&k) => st.edges.push(k),
                                None => st.bail = true,
                            }
                            st.falls = !matches!(m, "bra" | "goto");
                        }
                        _ => {
                            if is_skip(t) {
                                let j = next_real(i + 1);
                                if !matches!(items.get(j), Some(Item::Ins(_) | Item::Br(..))) {
                                    st.bail = true;
                                }
                                st.skip_to = Some(next_real(j + 1));
                            }
                            // Anything else that names a pointer, an auto-increment register or the program counter.
                            if ["fsr", "pcl", "inc0", "dec0", "inc1", "dec1", "inc2", "dec2"].iter().any(|k| contains_ci(t, k)) {
                                st.out = Out::Unknown;
                            }
                        }
                    },
                },
            }
            st
        })
        .collect();
    fn meet(a: F, b: F) -> F {
        match (a, b) {
            (F::Top, x) | (x, F::Top) => x,
            (F::Is(p), F::Is(q)) if p == q => F::Is(p),
            _ => F::Unknown,
        }
    }
    let unknown = [F::Unknown; 3];
    let mut inb: Vec<[F; 3]> = vec![[F::Top; 3]; n + 1];
    for (i, it) in items.iter().enumerate() {
        if let Item::Label(l) = it
            && (computed || !local_label(l) || named.contains(l.as_str()))
        {
            inb[i] = unknown;
        }
    }
    if n > 0 {
        inb[0] = unknown;
    }
    for sweep in 0.. {
        if sweep > 200 {
            return None;
        }
        let mut changed = false;
        let mut join = |inb: &mut Vec<[F; 3]>, k: usize, v: &[F; 3]| {
            let m: [F; 3] = std::array::from_fn(|r| meet(inb[k][r], v[r]));
            if m != inb[k] {
                inb[k] = m;
                changed = true;
            }
        };
        for (i, st) in steps.iter().enumerate() {
            let s = inb[i];
            if s == [F::Top; 3] {
                continue;
            }
            if st.bail {
                return None;
            }
            let out = match st.out {
                Out::Same => s,
                Out::Unknown => unknown,
                Out::Set(k, id) => {
                    let mut o = s;
                    o[k] = F::Is(id);
                    o
                }
            };
            // A skip that itself moves a pointer passes on the state after it.
            if let Some(k) = st.skip_to {
                join(&mut inb, k, &out);
            }
            for &k in &st.edges {
                // What a branch passes on is the state before it (a branch writes no pointer).
                join(&mut inb, k, &s);
            }
            if st.falls {
                join(&mut inb, i + 1, &out);
            }
        }
        if !changed {
            break;
        }
    }
    Some((inb, addrs))
}

/// `lfsr n, X` when FSR n holds `X` on every path that reaches it (PIC18): a forward data-flow analysis over the
/// item list, so the pointer is known across a label, a loop and a skip, where `pass_redundant_lfsr` forgets it
/// (the `lfsr` inside a `While` whose every way in has already loaded it). The start of a routine, a label that
/// anything but a branch names, a call, raw text and any other mention of an FSR or of an auto-increment register
/// make the pointer unknown. Interrupt handlers save and restore the FSRs. Gives up when it cannot place a branch.
fn pass_lfsr_flow(items: &mut Vec<Item>) -> bool {
    if core16() {
        return false;
    }
    let Some((inb, addrs)) = fsr_flow(items) else { return false };
    let keep = protected(items);
    let n = items.len();
    let mut dead = vec![false; n];
    for i in 0..n {
        if let Item::Ins(t) = &items[i]
            && !keep[i]
            && let Some((mn, ops)) = parse(t)
            && mn == "lfsr"
            && ops.len() == 2
            && let Some(k) = ops[0].parse::<usize>().ok().filter(|k| *k < 3)
            && matches!(inb[i][k], F::Is(a) if ops[1].eq_ignore_ascii_case(&addrs[a as usize]))
        {
            dead[i] = true;
        }
    }
    let changed = dead.iter().any(|&d| d);
    if changed {
        let mut k = 0;
        items.retain(|_| {
            k += 1;
            !dead[k - 1]
        });
    }
    changed
}

/// A value loaded into `WREG` a second time by the same instructions (PIC18): `decf J, w; lfsr 0, A; movf PLUSW0, w`,
/// a test that leaves `WREG` alone, then the same three again (`If a(j - 1) >= k ... a(j) = a(j - 1)`). The second
/// load goes when nothing in between wrote `WREG`, a byte the load reads or anything through a pointer, FSR0 still
/// points where it did, and the flags the load sets are not read after it. Only straight runs: a label, a call or a
/// branch that is always taken forgets what `WREG` holds; a branch not taken, or one a skip passes over, does not.
fn pass_same_load(items: &mut Vec<Item>, env: &Env) -> bool {
    if core16() {
        return false;
    }
    let keep = protected(items);
    let n = items.len();
    // One step of a load: its text (an element read carries the array FSR0 points at) and the bytes it reads.
    let step = |i: usize, fsr0: &Option<String>, first: bool| -> Option<(String, Vec<String>)> {
        let Item::Ins(t) = &items[i] else { return None };
        if keep[i] {
            return None;
        }
        let e = effect(t)?;
        if !e.wmem.is_empty() || e.writes != [Loc::W] || e.flags_r != 0 || (first && e.reads.contains(&Loc::W)) {
            return None;
        }
        // A scratch register read is a dependency too (`#n`).
        let mut deps: Vec<String> = e
            .reads
            .iter()
            .filter_map(|r| match r {
                Loc::S(k) => Some(format!("#{k}")),
                Loc::W => None,
            })
            .collect();
        let mut text = t.trim().to_string();
        for r in &e.rmem {
            if own_byte(env, r) {
                deps.push(r.clone());
            } else if matches!(r.to_ascii_uppercase().as_str(), "PLUSW0" | "INDF0") {
                let a = fsr0.as_ref()?;
                text = format!("{text} @{a}");
                deps.push(format!("@{a}"));
            } else {
                return None;
            }
        }
        Some((text, deps))
    };
    let lfsr0 = |i: usize| -> Option<String> {
        let Item::Ins(t) = &items[i] else { return None };
        let (m, o) = parse(t)?;
        (m == "lfsr" && o.len() == 2 && o[0] == "0").then(|| o[1].to_string())
    };
    let Some((flow, addrs)) = fsr_flow(items) else { return false };
    // The address as the first `lfsr` that loads it writes it, by its lower-case form.
    let mut first_lfsr: HashMap<String, String> = HashMap::default();
    for it in items.iter() {
        if let Item::Ins(t) = it
            && let Some((m, o)) = parse(t)
            && m == "lfsr"
            && o.len() == 2
        {
            first_lfsr.entry(o[1].to_ascii_lowercase()).or_insert_with(|| o[1].to_string());
        }
    }
    let known0 = |i: usize| match flow[i][0] {
        F::Is(a) => first_lfsr.get(&addrs[a as usize]).filter(|a| own_byte(env, a)).cloned(),
        _ => None,
    };
    let mut held: Vec<String> = Vec::new();
    let mut deps: Vec<String> = Vec::new();
    let mut fsr0: Option<String> = None;
    let mut i = 0;
    while i < n {
        // What the analysis knows of FSR0 here (a label ends the run, but the pointer may be the same on every way in).
        if fsr0.is_none() {
            fsr0 = known0(i);
        }
        match &items[i] {
            Item::Comment(_) | Item::Fence => {}
            Item::Br(cc, _) if *cc != Cc::Always || keep[i] => {}
            Item::Ins(t) => {
                if let Some(a) = lfsr0(i) {
                    if keep[i] {
                        fsr0 = None;
                        held.clear();
                    } else if fsr0.as_deref() != Some(a.as_str()) {
                        fsr0 = own_byte(env, &a).then_some(a);
                        if deps.iter().any(|d| d.starts_with('@')) {
                            held.clear();
                        }
                    }
                    i += 1;
                    continue;
                }
                // A load starting here: follow it as far as it goes.
                if let Some((t0, d0)) = step(i, &fsr0, true) {
                    let mut texts = vec![t0];
                    let mut nd = d0;
                    let mut idx = vec![i];
                    let mut f = fsr0.clone();
                    let mut j = i + 1;
                    let mut matched = None;
                    loop {
                        if !held.is_empty() && texts == held {
                            matched = Some(j);
                        }
                        if j >= n {
                            break;
                        }
                        if matches!(items[j], Item::Comment(_)) {
                            j += 1;
                            continue;
                        }
                        if let Some(a) = lfsr0(j) {
                            if keep[j] || !own_byte(env, &a) {
                                break;
                            }
                            f = Some(a);
                            j += 1;
                            continue;
                        }
                        // Further steps work on what `WREG` holds.
                        let Item::Ins(u) = &items[j] else { break };
                        if !effect(u).is_some_and(|e| e.reads.contains(&Loc::W)) {
                            break;
                        }
                        let Some((tx, dx)) = step(j, &f, false) else { break };
                        texts.push(tx);
                        nd.extend(dx);
                        idx.push(j);
                        j += 1;
                    }
                    if let Some(end) = matched {
                        // `end` is just past the instructions that rebuilt the held value.
                        let cut: Vec<usize> = idx.iter().copied().filter(|&k| k < end).collect();
                        let last = *cut.last().unwrap();
                        if cut.len() == held.len() && dead_paths(items, last + 1, false, ALL) {
                            let mut k = 0;
                            items.retain(|_| {
                                k += 1;
                                !cut.contains(&(k - 1))
                            });
                            return true;
                        }
                    }
                    held = texts;
                    deps = nd;
                    fsr0 = f;
                    i = j;
                    continue;
                }
                match effect(t) {
                    None => {
                        held.clear();
                        fsr0 = None;
                    }
                    Some(e) => {
                        let low = t.to_ascii_lowercase();
                        if low.contains("fsr0") || low.contains("inc0") || low.contains("dec0") {
                            fsr0 = None;
                            held.clear();
                        }
                        let hit = e.writes.contains(&Loc::W)
                            || e.writes.iter().any(|w| matches!(w, Loc::S(k) if deps.contains(&format!("#{k}"))))
                            || e.wmem.iter().any(|m| match m {
                                Mem::Unknown => true,
                                Mem::Sym(s) => deps.iter().any(|d| match d.strip_prefix('@') {
                                    Some(a) => may_share_object(env, a, s),
                                    None => !d.starts_with('#') && may_alias(env, d, s),
                                }),
                            });
                        if hit || keep[i] && e.writes.contains(&Loc::W) {
                            held.clear();
                        }
                    }
                }
            }
            _ => {
                held.clear();
                fsr0 = None;
            }
        }
        i += 1;
    }
    false
}

/// A value made by one instruction from a byte, stored and read back once: `comf S, w; movwf T; ...; movf T, w`
/// makes it again at the read (`comf S, w`) when nothing in between writes `S` or `T` or leaves the straight run, so
/// a `T` nothing else reads loses its store (an inlined `Result = Not x` used in the next statement). The flags the
/// instruction sets beyond those of `movf` must be dead after the read.
fn pass_forward_unary(items: &mut [Item], env: &Env) -> bool {
    if core16() {
        return false;
    }
    let keep = protected(items);
    let mut changed = false;
    for i in 0..items.len().saturating_sub(1) {
        if keep[i] || keep[i + 1] {
            continue;
        }
        let (Item::Ins(t0), Item::Ins(t1)) = (&items[i], &items[i + 1]) else { continue };
        let (Some((m0, o0)), Some((m1, o1))) = (parse(t0), parse(t1)) else { continue };
        if !matches!(m0.as_str(), "comf" | "incf" | "decf" | "swapf" | "rlncf" | "rrncf")
            || o0.len() != 3
            || !matches!(o0[1], "w" | "0")
            || !own_byte(env, o0[0])
        {
            continue;
        }
        if m1 != "movwf" || o1.len() != 2 || !own_byte(env, o1[0]) || may_alias(env, o0[0], o1[0]) {
            continue;
        }
        let (s, t) = (o0[0].to_string(), o1[0].to_string());
        let Some(e0) = effect(t0) else { continue };
        let make = t0.trim().to_string();
        let mut j = i + 2;
        while j < items.len() {
            match &items[j] {
                Item::Comment(_) | Item::Fence => {}
                Item::Ins(u) if !keep[j] => {
                    let Some(e) = effect(u) else { break };
                    if let Some((m, o)) = parse(u)
                        && m == "movf"
                        && o.len() == 3
                        && matches!(o[1], "w" | "0")
                        && o[0] == t
                    {
                        if dead_paths(items, j + 1, false, e0.flags_w & !e.flags_w) {
                            items[j] = Item::Ins(Ins::new(make.clone()));
                            changed = true;
                            j += 1;
                            continue;
                        }
                        break;
                    }
                    if e.wmem.iter().any(|m| match m {
                        Mem::Unknown => true,
                        Mem::Sym(x) => may_alias(env, x, &s) || may_alias(env, x, &t),
                    }) || e.rmem.iter().any(|r| is_indirect(r))
                    {
                        break;
                    }
                }
                _ => break,
            }
            j += 1;
        }
    }
    changed
}

/// The variables whose address the program takes: named in raw assembly, in an `lfsr` or a literal instruction
/// (`movlw low(X)`), or inside an expression. Only these can be reached through an FSR; any other compiler-placed
/// variable is read and written by name alone.
fn addr_taken(items: &[Item], env: &Env) -> HashSet<String> {
    let mut out = env.held.clone();
    let mut add = |t: &str| {
        for id in t.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_')).filter(|x| !x.is_empty()) {
            if env.plain.contains_key(id) {
                out.insert(id.to_string());
            }
        }
    };
    for it in items {
        match it {
            Item::Raw(t) => add(t),
            Item::Ins(t) => match parse(t) {
                Some((m, o)) => {
                    let literal =
                        matches!(m.as_str(), "lfsr" | "movlw" | "addlw" | "sublw" | "andlw" | "iorlw" | "xorlw" | "retlw" | "mullw");
                    for x in &o {
                        if literal || x.contains('(') {
                            add(x);
                        }
                    }
                }
                None => add(t),
            },
            _ => {}
        }
    }
    out
}

/// The file operands instruction `t` writes, or `None` when the instruction is not one of the plain data forms
/// (control flow, an unknown mnemonic). `PRODL`/`PRODH` and `TABLAT` are listed for the instructions that load them.
fn written_files<T: Text + ?Sized>(t: &T) -> Option<Vec<String>> {
    let (mn, o) = parse(t)?;
    let first = || o.first().map(|x| vec![x.to_string()]);
    match mn.as_str() {
        "movlw" | "addlw" | "sublw" | "andlw" | "iorlw" | "xorlw" | "nop" | "lfsr" | "movlb" | "return" | "tstfsz" | "cpfseq"
        | "cpfsgt" | "cpfslt" | "btfsc" | "btfss" => Some(Vec::new()),
        "mullw" | "mulwf" => Some(vec!["PRODL".into(), "PRODH".into()]),
        "tblrd*" | "tblrd*+" | "tblrd*-" | "tblrd+*" => Some(vec!["TABLAT".into()]),
        "movff" => o.get(1).map(|x| vec![x.to_string()]),
        "movwf" | "clrf" | "setf" | "negf" | "bsf" | "bcf" | "btg" => first(),
        "addwf" | "addwfc" | "andwf" | "comf" | "decf" | "decfsz" | "dcfsnz" | "incf" | "incfsz" | "infsnz" | "iorwf" | "movf" | "rlcf"
        | "rlncf" | "rrcf" | "rrncf" | "subfwb" | "subwf" | "subwfb" | "swapf" | "xorwf" => {
            if o.len() >= 2 && matches!(o[1], "w" | "0") {
                Some(Vec::new())
            } else {
                first()
            }
        }
        _ => None,
    }
}

/// Prove a physical result byte is overwritten before being read on every path.
/// Every reachable instruction must avoid reading the byte until an overwrite.
/// A revisited loop needs no second scan: its exits are checked by the first
/// visit. Falling out of the list, returns and unknown code fail the proof.
fn result_overwritten(items: &[Item], from: usize, source: &str, env: &Env, taken: &HashSet<String>) -> bool {
    let Some(address) = env.addr(source) else { return false };
    // Taking the address of any overlapping object exposes this byte too.
    let indirect = taken.iter().any(|n| env.plain.get(n).is_some_and(|&(a, size)| address >= a && address - a < size));
    let labels: HashMap<&str, usize> =
        items.iter().enumerate().filter_map(|(i, it)| if let Item::Label(l) = it { Some((l.as_str(), i)) } else { None }).collect();
    #[allow(clippy::too_many_arguments)] // a recursion that carries its context
    fn visit(
        items: &[Item],
        i: usize,
        source: &str,
        env: &Env,
        indirect: bool,
        labels: &HashMap<&str, usize>,
        states: &mut [u8],
        budget: &mut usize,
    ) -> bool {
        if i >= items.len() || *budget == 0 {
            return false;
        }
        match states[i] {
            3 => return false,
            1 | 2 => return true,
            _ => {}
        }
        *budget -= 1;
        states[i] = 1;
        let mut next = vec![i + 1];
        let mut overwritten = false;
        let known = match &items[i] {
            Item::Comment(_) | Item::Fence | Item::Label(_) => true,
            Item::Br(cc, target) => {
                if *cc == Cc::Always {
                    next.clear();
                }
                if let Some(&p) = labels.get(target.as_str()) {
                    next.push(p);
                    true
                } else {
                    false
                }
            }
            Item::Call(c)
                if core16()
                    && !env.reg_calls.contains(c)
                    && ["__mul", "__smul", "__div", "__sdiv", "__shl", "__shr", "__sar"].iter().any(|h| c.starts_with(h)) =>
            {
                true
            }
            Item::SkipBr(t, target) if core16() => {
                if let Some((_, ops)) = parse(t) {
                    let read = ops.first().is_none_or(|r| {
                        r.starts_with(|c: char| c.is_ascii_digit()) || if is_indirect(r) { indirect } else { may_alias(env, r, source) }
                    });
                    if let Some(&p) = labels.get(target.as_str()) {
                        next.push(p);
                        !read
                    } else {
                        false
                    }
                } else {
                    false
                }
            }
            Item::Ins(t) => {
                if let Some((m, ops)) = parse(t) {
                    if matches!(m.as_str(), "bra" | "goto") && ops.len() == 1 {
                        next.clear();
                        if let Some(&p) = labels.get(ops[0]) {
                            next.push(p);
                            true
                        } else {
                            false
                        }
                    } else {
                        // All skips read their file operand; a modifying skip
                        // cannot establish a pure overwrite of the result.
                        let reads = if matches!(
                            m.as_str(),
                            "btfsc" | "btfss" | "tstfsz" | "cpfseq" | "cpfsgt" | "cpfslt" | "decfsz" | "dcfsnz" | "incfsz" | "infsnz"
                        ) {
                            ops.first().map(|o| vec![o.to_string()])
                        } else {
                            None
                        };
                        let e = effect(t);
                        if let Some(rmem) = reads.as_ref().or(e.as_ref().map(|e| &e.rmem)) {
                            let read = rmem.iter().any(|r| {
                                r.starts_with(|c: char| c.is_ascii_digit())
                                    || if is_indirect(r) { indirect } else { may_alias(env, r, source) }
                            });
                            overwritten =
                                e.as_ref().is_some_and(|e| e.wmem.iter().any(|w| matches!(w, Mem::Sym(w) if same_byte(env, w, source))));
                            if is_skip(t) {
                                if !matches!(items.get(i + 1), Some(Item::Ins(_) | Item::Br(_, _))) {
                                    states[i] = 3;
                                    return false;
                                }
                                next.push(i + 2);
                            }
                            !read
                        } else {
                            false
                        }
                    }
                } else {
                    false
                }
            }
            _ => false,
        };
        let ok = known && (overwritten || next.into_iter().all(|p| visit(items, p, source, env, indirect, labels, states, budget)));
        states[i] = if ok { 2 } else { 3 };
        ok
    }
    visit(items, from, source, env, indirect, &labels, &mut vec![0; items.len()], &mut 512)
}

/// PIC18 result retargeting, the counterpart of [`pass_retarget16`]: a value built in scratch or an inlined result and then
/// copied with `movff __Rk, D` into a compiler-placed Access Bank byte `D` is built in `D` instead. From the last pure
/// write of `__Rk` (`movwf`, `clrf`, `setf`, the destination of a `movff`) to the copy every operand `__Rk` becomes `D`
/// and the copy goes. Only in one straight line (and one statement for scratch), when nothing reads or writes `D`
/// or reaches memory through an FSR, `__Rk` is dead after the copy, and no interrupt handler can see `D`, which holds
/// half-computed values in between.
fn pass_retarget_build(items: &mut Vec<Item>, env: &Env) -> bool {
    let keep = protected(items);
    let taken = addr_taken(items, env);
    let mut dead = vec![false; items.len()];
    let mut banks: Option<Option<Vec<Bank>>> = None;
    for j in 1..items.len() {
        if keep[j] || dead[j] {
            continue;
        }
        let Item::Ins(t) = &items[j] else { continue };
        let Some((mn, ops)) = parse(t) else { continue };
        if mn != "movff" || ops.len() != 2 {
            continue;
        }
        let source = ops[0].to_string();
        let sk = scratch(&source);
        let is_source = |o: &str| sk.map_or(o == source, |k| scratch(o) == Some(k));
        // Inlined results can be built in the caller's saved temporary, even when
        // the next routine reuses the result's physical byte.
        let result = split_off(&source).is_some_and(|(n, _)| n.ends_with("__RESULT") && !env.shared.contains(n) && !taken.contains(n));
        if sk.is_none() && (!result || env.keep_writes || !env.is_access(&source)) {
            continue;
        }
        let d = ops[1].to_string();
        // A byte outside the Access Bank is taken too when BSR is known to select its bank all along the stretch
        // (PIC18), so `movwf D, b` replaces `movwf __Rk` and the two-word `movff` goes.
        let vol = env.addr(&d).is_none() && env.volatile_addr(&d).is_some();
        let d_addr = env.addr(&d).or_else(|| env.volatile_addr(&d));
        let banked = d_addr.is_some_and(|a| !crate::codegen::in_access(env.access, env.access_sfr, a));
        if scratch(&d).is_some()
            || is_indirect(&d)
            || d_addr.is_none()
            || (banked && core16())
            || env.shared.contains(d.split('+').next().unwrap_or("").trim())
        {
            continue;
        }
        if sk.is_none() && may_alias(env, &source, &d) {
            continue;
        }
        // A result byte not shown to be overwritten before anything reads it is still dead when this stretch holds
        // every mention of its object and of its byte under another name (an overlaid frame): nothing else names it,
        // so nothing reads it (checked once the stretch is known).
        let sole_use = sk.is_none() && !result_overwritten(items, j + 1, &source, env, &taken);
        let base = source.split('+').next().unwrap_or("").trim().to_string();
        // An FSR can reach `D` only when the program takes the address of its variable.
        let by_ptr = taken.contains(d.split('+').next().unwrap_or("").trim());
        let mut window: Vec<usize> = Vec::new();
        let mut def = None;
        let mut m = j;
        let mut ok = true;
        while m > 0 && window.len() < 40 && j - m < 120 {
            m -= 1;
            if dead[m] {
                continue;
            }
            match &items[m] {
                Item::Comment(_) => {}
                Item::Fence if sk.is_none() => {}
                Item::Ins(u) if !keep[m] => {
                    let Some(e) = effect(u) else {
                        ok = false;
                        break;
                    };
                    // A file operand given as a number could be any byte.
                    let absolute = parse(u).is_some_and(|(mm, o)| {
                        !mm.ends_with("lw") && mm != "lfsr" && mm != "movlb" && o.iter().take(2).any(|x| x.starts_with("0x"))
                    });
                    let touches_d = absolute
                        || e.rmem.iter().any(|r| may_alias(env, r, &d) || (by_ptr && is_indirect(r)))
                        || e.wmem.iter().any(|w| match w {
                            Mem::Unknown => by_ptr,
                            Mem::Sym(w) => may_alias(env, w, &d),
                        });
                    if touches_d {
                        ok = false;
                        break;
                    }
                    // Aliased spellings are deliberately left alone: every
                    // access being retargeted must name this exact operand.
                    if sk.is_none()
                        && (e.rmem.iter().any(|r| is_indirect(r) || (may_alias(env, r, &source) && r != &source))
                            || e.wmem.iter().any(|w| match w {
                                Mem::Unknown => true,
                                Mem::Sym(w) => may_alias(env, w, &source) && w != &source,
                            }))
                    {
                        ok = false;
                        break;
                    }
                    let reads_s = sk.map_or_else(|| e.rmem.contains(&source), |k| e.reads.contains(&Loc::S(k)));
                    let writes_s = sk
                        .map_or_else(|| e.wmem.iter().any(|w| matches!(w, Mem::Sym(w) if w == &source)), |k| e.writes.contains(&Loc::S(k)));
                    if writes_s && !reads_s {
                        let (wm, wo) = parse(u).unwrap_or_default();
                        let pure = match wm.as_str() {
                            "movwf" | "clrf" | "setf" => wo.first().is_some_and(|o| is_source(o)),
                            "movff" => wo.len() == 2 && is_source(wo[1]) && !is_source(wo[0]),
                            _ => false,
                        };
                        if pure {
                            def = Some(m);
                        } else {
                            ok = false;
                        }
                        break;
                    }
                    if reads_s || writes_s {
                        // Every use must name the byte with the access bit, which `D` can take as well.
                        let (_, wo) = parse(u).unwrap_or_default();
                        if !wo.last().is_some_and(|a| a.eq_ignore_ascii_case("c")) && !matches!(parse(u), Some((mm, _)) if mm == "movff") {
                            ok = false;
                            break;
                        }
                        window.push(m);
                    }
                }
                _ => {
                    ok = false;
                    break;
                }
            }
        }
        let (true, Some(def)) = (ok, def) else { continue };
        // A volatile byte gets its one store and nothing else: no read of the value, no second write.
        if vol && !window.is_empty() {
            continue;
        }
        window.push(def);
        if sk.is_some_and(|k| !matches!(loc_live(items, j, Loc::S(k), env), Live::Dead)) {
            continue;
        }
        if sole_use {
            let names = |t: &str| t.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_')).any(|x| x == base);
            let aliases = |t: &str| parse(t).is_some_and(|(_, ops)| ops.iter().any(|o| may_alias(env, o, &source)));
            let outside = items.iter().enumerate().any(|(x, it)| {
                !(def..=j).contains(&x)
                    && match it {
                        Item::Ins(t) | Item::Raw(t) => names(t) || aliases(t),
                        Item::Call(t) | Item::Br(_, t) => names(t),
                        Item::SkipBr(t, _) => names(t),
                        _ => false,
                    }
            });
            if outside {
                continue;
            }
        }
        if banked {
            let bank = (d_addr.unwrap_or(0) >> 8) as u8;
            let flow = banks.get_or_insert_with(|| bank_flow(items, None));
            if !flow.as_ref().is_some_and(|f| (def..=j).all(|x| f[x] == Bank::Is(bank))) {
                continue;
            }
        }
        // Renamed at once, so the next copy sees the stretch as it now is.
        for &w in &window {
            let Item::Ins(u) = &items[w] else { continue };
            let (wm, wo) = parse(u).unwrap();
            let mut new: Vec<String> = wo.iter().map(|o| if is_source(o) { d.clone() } else { o.to_string() }).collect();
            if banked
                && wm != "movff"
                && let Some(last) = new.last_mut()
            {
                *last = "b".into();
            }
            items[w] = Item::Ins(Ins::new(format!("{wm} {}", new.join(", "))));
        }
        dead[j] = true;
    }
    let changed = dead.iter().any(|&x| x);
    if changed {
        let mut k = 0;
        items.retain(|_| {
            k += 1;
            !dead[k - 1]
        });
    }
    changed
}

/// Copy propagation for a variable that is only ever a copy of another: every byte of `D` the program names is written
/// exactly once, by `movff S+i, D+i` (or `movf S+i, w` / `movwf D+i`), and everything else that names `D` only reads
/// it. Then each read takes the source byte and the copies go. This is what an inlined routine leaves behind: a `ByVal`
/// parameter the body never writes, or a result handed on to the variable it is assigned to.
///
/// The region from the first copy to the last read must keep the sources intact and be entered only at its top: no
/// instruction in it writes a source byte (by address) or stores through a pointer, it has no call but to the `__`
/// helpers (which write only scratch), no raw assembly, and no label that anything outside it branches to. `D` and the
/// sources are compiler-placed, not `Volatile` and not visible to an interrupt handler. A read that is not a `movff`
/// needs the access bit on both the old operand and the source on PIC18. PIC16
/// uses common/same-bank operands directly, or selects and restores the bank for
/// a non-skip read of a banked destination.
fn pass_copy_prop(items: &mut Vec<Item>, env: &Env) -> bool {
    let mut changed = false;
    for _ in 0..64 {
        if !copy_prop_one(items, env) {
            break;
        }
        changed = true;
    }
    changed
}

fn copy_prop_one(items: &mut Vec<Item>, env: &Env) -> bool {
    fn idents(t: &str) -> impl Iterator<Item = &str> {
        t.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_')).filter(|s| !s.is_empty())
    }
    let keep = protected(items);
    // Every item that names a symbol.
    let mut named: HashMap<String, Vec<usize>> = HashMap::default();
    for (i, it) in items.iter().enumerate() {
        let t = match it {
            Item::Ins(t) | Item::Raw(t) => t.as_str(),
            Item::Call(t) | Item::Br(_, t) => t.as_str(),
            Item::SkipBr(a, _) => a.as_str(),
            _ => continue,
        };
        for id in idents(t) {
            if env.plain.contains_key(id) {
                let v = named.entry(id.to_string()).or_default();
                if v.last() != Some(&i) {
                    v.push(i);
                }
            }
        }
    }
    let taken = addr_taken(items, env);
    let usable = |sym: &str| -> bool {
        scratch(sym).is_none()
            && !sym.starts_with("__")
            && !sym.starts_with("PROD")
            && !is_indirect(sym)
            && env.is_plain(sym)
            && split_off(sym).is_some_and(|(n, _)| !env.shared.contains(n) && env.plain.contains_key(n))
    };
    let mut bases: Vec<&String> = named.keys().collect();
    bases.sort();
    for base in bases {
        let at = &named[base];
        if base.starts_with("__") || env.shared.contains(base.as_str()) || at.len() < 2 {
            continue;
        }
        // Classify every mention: a copy into a byte of the variable, or a pure read of one.
        let mut defs: HashMap<String, (usize, String)> = HashMap::default(); // D byte -> (item, source byte)
        let mut reads: Vec<(usize, usize)> = Vec::new(); // (item, operand index)
        let mut ok = true;
        for &i in at {
            let Item::Ins(t) = &items[i] else {
                ok = false;
                break;
            };
            let Some((mn, ops)) = parse(t) else {
                ok = false;
                break;
            };
            if keep[i] {
                ok = false;
                break;
            }
            let mine = |o: &str| split_off(o).is_some_and(|(n, _)| n == base.as_str());
            let hits: Vec<usize> = (0..ops.len()).filter(|&x| idents(ops[x]).any(|id| id == base.as_str())).collect();
            if hits.len() != 1 || !mine(ops[hits[0]]) {
                ok = false;
                break;
            }
            let h = hits[0];
            let d = ops[h].to_string();
            match mn.as_str() {
                "movff" if ops.len() == 2 && h == 1 => {
                    if !usable(ops[0]) || defs.insert(d, (i, ops[0].to_string())).is_some() {
                        ok = false;
                    }
                }
                "movwf" if h == 0 => {
                    // The load right before it names the source.
                    let mut c = i;
                    let mut src = None;
                    while c > 0 {
                        c -= 1;
                        match &items[c] {
                            Item::Comment(_) => {}
                            Item::Ins(u) if core16() && parse(u).is_some_and(|(m, _)| m == "movlb") => {}
                            Item::Ins(u) if !keep[c] => {
                                src = parse(u).and_then(|(m, o)| {
                                    (m == "movf" && o.len() == (if core16() { 2 } else { 3 }) && matches!(dest(o[1]), Some(Dest::W)))
                                        .then(|| o[0].to_string())
                                });
                                break;
                            }
                            _ => break,
                        }
                    }
                    match src {
                        Some(sb) if usable(&sb) && defs.insert(d, (i, sb.clone())).is_none() => {}
                        _ => ok = false,
                    }
                }
                "movff" if ops.len() == 2 && h == 0 => reads.push((i, h)),
                "movf" | "addwf" | "addwfc" | "subwf" | "subwfb" | "subfwb" | "andwf" | "iorwf" | "xorwf" | "comf" | "incf" | "decf"
                | "rlcf" | "rrcf" | "rlncf" | "rrncf" | "swapf"
                    if h == 0 && ops.len() == (if core16() { 2 } else { 3 }) && matches!(dest(ops[1]), Some(Dest::W)) =>
                {
                    reads.push((i, h))
                }
                "btfsc" | "btfss" if h == 0 && ops.len() == (if core16() { 2 } else { 3 }) => reads.push((i, h)),
                "cpfseq" | "cpfsgt" | "cpfslt" | "tstfsz" | "mulwf" if h == 0 && ops.len() == 2 => reads.push((i, h)),
                _ => ok = false,
            }
            if !ok {
                break;
            }
        }
        if !ok || defs.is_empty() || reads.is_empty() {
            continue;
        }
        // Each read names a byte that has its copy, and can take the source in the same addressing.
        let mut plan: Vec<(usize, usize, String)> = Vec::new();
        for &(i, h) in &reads {
            let Item::Ins(t) = &items[i] else { unreachable!() };
            let (mn, ops) = parse(t).unwrap();
            let Some((_, sb)) = defs.get(ops[h]) else {
                ok = false;
                break;
            };
            if core16() {
                // A banked destination tells us the bank required by the old read.
                // Common destinations need no BSR assumption when the source is common.
                if !reach16(env, sb, ops[h]) && (is_skip(t) || env.addr(ops[h]).is_none_or(|a| a & 0x7f >= 0x70)) {
                    ok = false;
                    break;
                }
            } else if mn != "movff"
                && !(ops.last().is_some_and(|a| a.eq_ignore_ascii_case("c")) && env.is_access(sb) && env.is_access(ops[h]))
            {
                ok = false;
                break;
            }
            plan.push((i, h, sb.clone()));
        }
        if !ok {
            continue;
        }
        let first = defs.values().map(|d| d.0).min().unwrap();
        let last_def = defs.values().map(|d| d.0).max().unwrap();
        let last = reads.iter().map(|r| r.0).max().unwrap();
        if reads.iter().any(|r| r.0 < last_def) || last - first > 600 {
            continue;
        }
        // A source that is itself a byte of this variable, or is copied from two places, is not a plain copy.
        let srcs: Vec<String> = defs.values().map(|d| d.1.clone()).collect();
        if srcs.iter().any(|sb| split_off(sb).is_some_and(|(n, _)| n == base.as_str()) || defs.keys().any(|d| same_byte(env, d, sb))) {
            continue;
        }
        let def_items: HashSet<usize> = defs.values().map(|d| d.0).collect();
        // A store through an FSR can change a source only when the program takes the address of its variable.
        let exposed = |byte: &str, names: &HashSet<String>| {
            env.addr(byte)
                .is_none_or(|address| names.iter().any(|n| env.plain.get(n).is_some_and(|&(a, size)| address >= a && address - a < size)))
        };
        let src_by_ptr = srcs.iter().any(|sb| exposed(sb, &taken));
        if core16()
            && (defs.keys().any(|d| exposed(d, &taken) || exposed(d, &env.shared))
                || srcs.iter().any(|sb| exposed(sb, &env.shared))
                || items.iter().any(|it| match it {
                    Item::Raw(_) => true,
                    Item::Ins(t) => effect(t).is_some_and(|e| e.rmem.iter().any(|r| r.starts_with(|c: char| c.is_ascii_digit()))),
                    _ => false,
                }))
        {
            continue;
        }
        // Removing the copy must not expose an old value through another frame
        // name after the final explicit read. Prove that byte dead on all paths.
        if core16()
            && !env.keep_writes
            && defs.keys().any(|d| {
                let alias_used = named.keys().any(|n| {
                    n != base && env.plain.get(n.as_str()).is_some_and(|&(a, size)| env.addr(d).is_some_and(|p| p >= a && p - a < size))
                });
                alias_used && !result_overwritten(items, last + 1, d, env, &taken)
            })
        {
            continue;
        }
        let mut labels: Vec<&str> = Vec::new();
        for (idx, it) in items.iter().enumerate().take(last + 1).skip(first) {
            if core16() && idx < last_def && matches!(it, Item::Br(..) | Item::SkipBr(..) | Item::Label(_)) {
                ok = false;
                break;
            }
            match it {
                Item::Comment(_) | Item::Fence | Item::Br(..) | Item::Fit(_) | Item::Keep(_) => {}
                Item::Label(l) => {
                    if !local_label(l) {
                        ok = false;
                    }
                    labels.push(l);
                }
                Item::Call(c) => {
                    // The arithmetic helpers write only scratch; the string helpers store through an FSR, which
                    // reaches a source only when its address is taken.
                    let pure = ["__mul", "__smul", "__div", "__sdiv", "__shl", "__shr", "__sar"].iter().any(|h| c.starts_with(h));
                    if !c.starts_with("__") || env.reg_calls.contains(c) || (!pure && src_by_ptr) {
                        ok = false;
                    }
                }
                Item::Ins(t)
                    if core16()
                        && (effect(t).is_some_and(|e| e.rmem.iter().any(|r| r.starts_with(|c: char| c.is_ascii_digit())))
                            || parse(t)
                                .is_some_and(|(_, ops)| ops.iter().any(|o| defs.keys().any(|d| may_alias(env, o, d) && o != d)))) =>
                {
                    ok = false;
                }
                Item::Ins(t) => match written_files(t) {
                    None => ok = false,
                    Some(ws) => {
                        for w in &ws {
                            let hit = if is_indirect(w) {
                                src_by_ptr
                            } else if w.chars().next().is_some_and(|c| c.is_ascii_digit()) {
                                true
                            } else {
                                srcs.iter().any(|sb| may_alias(env, w, sb))
                            };
                            if hit {
                                ok = false;
                            }
                        }
                    }
                },
                _ => ok = false,
            }
            if !ok {
                break;
            }
        }
        if !ok {
            continue;
        }
        // No way into the region but through its top.
        let outside_ref = items.iter().enumerate().any(|(i, it)| {
            if (first..=last).contains(&i) {
                return false;
            }
            match it {
                Item::Br(_, t) | Item::Call(t) | Item::SkipBr(_, t) => labels.contains(&t.as_str()),
                Item::Raw(t) | Item::Ins(t) => idents(t).any(|id| labels.contains(&id)),
                _ => false,
            }
        });
        if outside_ref {
            continue;
        }
        // Work backward so inserted bank selections do not invalidate indices.
        plan.sort_by_key(|p| std::cmp::Reverse(p.0));
        for (i, h, sb) in plan {
            let Item::Ins(t) = &items[i] else { unreachable!() };
            let (mn, ops) = parse(t).unwrap();
            let mut new: Vec<String> = ops.iter().map(|o| o.to_string()).collect();
            let banks = if core16() && !reach16(env, &sb, ops[h]) {
                Some((env.addr(&sb).unwrap() >> 7, env.addr(ops[h]).unwrap() >> 7))
            } else {
                None
            };
            new[h] = sb;
            let replacement = Item::Ins(Ins::new(format!("{mn} {}", new.join(", "))));
            if let Some((source_bank, old_bank)) = banks {
                items.splice(
                    i..=i,
                    [Item::Ins(Ins::new(format!("movlb {source_bank}"))), replacement, Item::Ins(Ins::new(format!("movlb {old_bank}")))],
                );
            } else {
                items[i] = replacement;
            }
        }
        // With `--keep-vars` the copies stay (the variable keeps its value); nothing reads them any more.
        if !env.keep_writes {
            let mut gone: Vec<usize> = def_items.into_iter().collect();
            gone.sort_unstable();
            for i in gone.into_iter().rev() {
                items.remove(i);
            }
        }
        // One variable a call: the indices of everything after it have moved.
        return true;
    }
    false
}

/// Loads and clears that later code makes useless, on either core:
/// * `movf X, w` / `movlw k` whose `WREG` and flags nothing reads on any path (the straight-line dead-store pass stops
///   at a branch).
/// * `clrf X` right before `movwf X`, with Z dead: the store overwrites it.
/// * `clrf T` / `movf T, w` / `xorwf X, f` (or `iorwf`): the operand is zero, so `X` keeps its value; the load and the
///   operation go when `WREG` and the flags are dead.
/// * A copy of a byte known to be zero (`clrf S` earlier in the same straight run, `S` not written since) is a `clrf`
///   of the destination: `movff S, D` on the PIC18, `movf S, w` / `movwf D` on the mid-range core (with `WREG` dead).
///   Z must be dead, since `clrf` sets it.
/// * Enhanced mid-range: `movlw k` / `movwf FSRnH` when that register already holds `k` in the same straight run and
///   `WREG` is dead afterwards (one array access after another in the same 256 bytes). An interrupt cannot change
///   it in between: the FSRs are saved and restored with the automatic context (DS40002686B section 12.9).
fn pass_dead_loads(items: &mut Vec<Item>, env: &Env) -> bool {
    let keep = protected(items);
    let real: Vec<usize> = (0..items.len()).filter(|&i| !matches!(items[i], Item::Comment(_))).collect();
    let mut dead = vec![false; items.len()];
    let mut edits: Vec<(usize, String)> = Vec::new();
    let is_w = |d: Option<&&str>| d.is_some_and(|d| matches!(*d, "w" | "0"));
    let zf = zflags();
    // Bytes known to be zero, and what each FSR's high byte holds, along the straight run.
    let mut zero: Vec<String> = Vec::new();
    let mut fsrh: [Option<u8>; 2] = [None, None];
    let mut w_lit: Option<u8> = None;
    for (n, &i) in real.iter().enumerate() {
        let it = &items[i];
        let Item::Ins(t) = it else {
            match it {
                Item::Fence | Item::Br(..) => {}
                // A bit test changes nothing; a counted skip writes its operand.
                Item::SkipBr(t, _) if matches!(parse(t), Some((m, _)) if m == "btfsc" || m == "btfss") => {}
                _ => {
                    zero.clear();
                    fsrh = [None, None];
                }
            }
            if !matches!(it, Item::Fence) {
                w_lit = None;
            }
            continue;
        };
        let Some((mn, ops)) = parse(t) else {
            zero.clear();
            fsrh = [None, None];
            w_lit = None;
            continue;
        };
        if keep[i] {
            zero.clear();
            fsrh = [None, None];
            w_lit = None;
            continue;
        }
        let next = real.get(n + 1).copied();
        let next_ins = |k: Option<usize>| {
            k.and_then(|k| {
                if let Item::Ins(u) = &items[k] {
                    if keep[k] { None } else { parse(u).map(|(m, o)| (k, m, o.iter().map(|x| x.to_string()).collect::<Vec<_>>())) }
                } else {
                    None
                }
            })
        };
        // A copy of a known zero.
        if !core16()
            && mn == "movff"
            && ops.len() == 2
            && zero.iter().any(|z| z == ops[0])
            && !is_indirect(ops[1])
            && env.is_access(ops[1])
            && dead_paths(items, i + 1, false, Z)
        {
            edits.push((i, format!("clrf {}, c", ops[1])));
            zero.retain(|z| !may_alias(env, z, ops[1]));
            continue;
        }
        if core16()
            && mn == "movf"
            && is_w(ops.get(1))
            && zero.iter().any(|z| z == ops[0])
            && let Some((j, m2, o2)) = next_ins(next)
            && m2 == "movwf"
            && o2.len() == 1
            && !is_indirect(&o2[0])
            && !o2[0].to_ascii_uppercase().starts_with("FSR")
            && env.is_plain(&o2[0])
            && dead_paths(items, j + 1, true, Z)
        {
            dead[i] = true;
            edits.push((j, format!("clrf {}", o2[0])));
            // The run goes on from the store, handled as a clear on the next step.
            continue;
        }
        // movlw k / movwf FSRnH with the register already holding k.
        if core16()
            && mn == "movlw"
            && ops.len() == 1
            && let Some(k) = parse_lit(ops[0])
            && let Some((j, m2, o2)) = next_ins(next)
            && m2 == "movwf"
            && o2.len() == 1
        {
            let reg = match o2[0].to_ascii_uppercase().as_str() {
                "FSR0H" => Some(0),
                "FSR1H" => Some(1),
                _ => None,
            };
            if let Some(r) = reg
                && fsrh[r] == Some(k)
                && dead_paths(items, j + 1, true, 0)
            {
                dead[i] = true;
                dead[j] = true;
            }
        }
        // A load nothing reads.
        let loads_w = (mn == "movf" && is_w(ops.get(1)) && ops.first().is_some_and(|o| env.is_plain(o) || scratch(o).is_some()))
            || (mn == "movlw" && ops.len() == 1);
        if loads_w && !dead[i] && dead_paths(items, i + 1, true, if mn == "movf" { zf } else { 0 }) {
            dead[i] = true;
            continue;
        }
        // clrf X / movwf X.
        if mn == "clrf"
            && !ops.is_empty()
            && (env.is_plain(ops[0]) || scratch(ops[0]).is_some())
            && let Some((j, m2, o2)) = next_ins(next)
            && m2 == "movwf"
            && o2.first().map(String::as_str) == ops.first().copied()
            && o2.get(1).map(String::as_str) == ops.get(1).copied()
            && dead_paths(items, j + 1, false, Z)
        {
            dead[i] = true;
            continue;
        }
        // clrf T / movf T, w / xorwf X, f.
        if mn == "clrf"
            && !ops.is_empty()
            && (env.is_plain(ops[0]) || scratch(ops[0]).is_some())
            && let Some((j, m2, o2)) = next_ins(next)
            && m2 == "movf"
            && o2.first().map(String::as_str) == ops.first().copied()
            && o2.get(1).is_some_and(|d| d == "w" || d == "0")
            && let Some((k, m3, o3)) = next_ins(real.get(n + 2).copied())
            && matches!(m3.as_str(), "xorwf" | "iorwf")
            && o3.get(1).is_some_and(|d| d == "f" || d == "1")
            && o3.first() != o2.first()
            && dead_paths(items, k + 1, true, zf)
        {
            dead[j] = true;
            dead[k] = true;
        }
        // Keep the facts up to date.
        let fsr_touch = |r: usize| {
            let u = t.to_ascii_uppercase();
            u.contains(&format!("FSR{r}H"))
                || u.contains(&format!("FSR{r}++"))
                || u.contains(&format!("++FSR{r}"))
                || u.contains(&format!("FSR{r}--"))
                || u.contains(&format!("--FSR{r}"))
                || u.starts_with("ADDFSR")
        };
        let set_h = if mn == "movwf" && ops.len() == 1 {
            match ops[0].to_ascii_uppercase().as_str() {
                "FSR0H" => Some(0),
                "FSR1H" => Some(1),
                _ => None,
            }
        } else {
            None
        };
        for (r, high) in fsrh.iter_mut().enumerate() {
            if set_h == Some(r) {
                *high = w_lit;
            } else if fsr_touch(r) {
                *high = None;
            }
        }
        match effect(t) {
            None => {
                // A bit test or compare-and-skip changes nothing; anything else unknown forgets everything.
                if !matches!(mn.as_str(), "btfsc" | "btfss" | "cpfseq" | "cpfsgt" | "cpfslt" | "tstfsz") {
                    zero.clear();
                    fsrh = [None, None];
                    w_lit = None;
                }
            }
            Some(e) => {
                if e.wmem.contains(&Mem::Unknown) {
                    zero.retain(|z| scratch(z).is_some());
                }
                zero.retain(|z| {
                    !e.wmem.iter().any(|m| matches!(m, Mem::Sym(x) if may_alias(env, x, z)))
                        && !scratch(z).is_some_and(|k| e.writes.contains(&Loc::S(k)))
                });
                if e.writes.contains(&Loc::W) {
                    w_lit = e.w_imm;
                }
                if mn == "clrf" && !ops.is_empty() && !is_indirect(ops[0]) && (env.is_plain(ops[0]) || scratch(ops[0]).is_some()) {
                    zero.push(ops[0].to_string());
                }
            }
        }
    }
    let changed = dead.iter().any(|&d| d) || !edits.is_empty();
    for (i, t) in edits {
        if !dead[i] {
            items[i] = Item::Ins(Ins::new(t));
        }
    }
    if dead.iter().any(|&d| d) {
        let mut k = 0;
        items.retain(|_| {
            k += 1;
            !dead[k - 1]
        });
    }
    changed
}

/// A walking loop ends its pass with `movf POSTINC0, w`, a read made only to step FSR0 on. When the last instruction
/// before it that goes through FSR0 names `INDF0` once, as a plain read or a plain store, that instruction takes
/// `POSTINC0` and the extra read goes. Nothing between the two may name FSR0 or be a label, branch, call or skip, the
/// access must not itself sit behind a skip, and `WREG` and the flags of the dropped read must be dead.
fn pass_fold_postinc(items: &mut Vec<Item>) -> bool {
    let keep = protected(items);
    let fsr0 = |t: &str| {
        let u = t.to_ascii_uppercase();
        ["FSR0", "INDF0", "POSTINC0", "POSTDEC0", "PREINC0", "PLUSW0"].iter().any(|n| u.contains(n)) || u.starts_with("LFSR 0")
    };
    let mut changed = false;
    let mut j = 0;
    while j < items.len() {
        let is_bump = matches!(&items[j], Item::Ins(t) if !keep[j] && matches!(parse(t), Some((m, o)) if m == "movf" && o.len() == 3 && o[0].eq_ignore_ascii_case("POSTINC0") && matches!(o[1], "w" | "0")));
        if !is_bump || !dead_paths(items, j + 1, true, Z | N) {
            j += 1;
            continue;
        }
        let mut k = j;
        let mut hit = None;
        while k > 0 {
            k -= 1;
            match &items[k] {
                Item::Comment(_) | Item::Fence => {}
                Item::Ins(t) if !keep[k] && !is_skip(t) => {
                    if fsr0(t) {
                        hit = Some(k);
                        break;
                    }
                }
                _ => break,
            }
        }
        let Some(k) = hit else {
            j += 1;
            continue;
        };
        let Item::Ins(t) = &items[k] else { unreachable!() };
        let (mn, ops) = parse(t).unwrap_or_default();
        let at: Vec<usize> = (0..ops.len()).filter(|&x| ops[x].eq_ignore_ascii_case("INDF0")).collect();
        let others = ops.iter().enumerate().any(|(x, o)| !at.contains(&x) && fsr0(o));
        let plain = match mn.as_str() {
            "movwf" | "clrf" | "setf" => at == [0],
            "movff" => at.len() == 1,
            "movf" | "addwf" | "addwfc" | "subwf" | "subwfb" | "andwf" | "iorwf" | "xorwf" | "comf" => {
                at == [0] && ops.get(1).is_some_and(|d| matches!(*d, "w" | "0"))
            }
            "cpfseq" | "cpfsgt" | "cpfslt" | "tstfsz" => false,
            _ => false,
        };
        if !plain || others {
            j += 1;
            continue;
        }
        let mut new: Vec<String> = ops.iter().map(|o| o.to_string()).collect();
        new[at[0]] = "POSTINC0".into();
        items[k] = Item::Ins(Ins::new(format!("{mn} {}", new.join(", "))));
        items.remove(j);
        changed = true;
        // `keep` is indexed by the old positions.
        break;
    }
    changed
}

/// A wide value read through FSR0 and accumulated straight away. The code generator reads every byte of the element into
/// the scratch registers first, then loads each into `WREG` for the operation:
///
/// ```text
/// movff POSTINC0, __A0 / movff POSTINC0, __A1      movf __A0, w / addwf S, f      movf __A1, w / addwfc S+1, f
/// ```
///
/// Each `movf __Ak, w` reads `POSTINC0` itself and the copies go (4 words, 4 cycles per element). Only in one straight
/// run with the shape above and nothing else between: the reads come in the order the copies were made, every operation
/// writes one compiler-placed byte that is not FSR0's and not a scratch register, and the scratch registers are dead
/// afterwards. The bytes are then read one operation later than before, which only matters if an operation writes
/// a later byte of the element: a destination and a source that overlap at an offset, and no typed access makes that.
fn pass_postinc_operand(items: &mut Vec<Item>, env: &Env) -> bool {
    let keep = protected(items);
    let fsr0 = |t: &str| {
        let u = t.to_ascii_uppercase();
        ["FSR0", "INDF0", "POSTINC0", "POSTDEC0", "PREINC0", "PLUSW0"].iter().any(|n| u.contains(n))
    };
    let mut i = 0;
    while i < items.len() {
        // the copies
        let mut temps: Vec<u8> = Vec::new();
        let mut at = Vec::new();
        let mut k = i;
        while let Some(Item::Ins(t)) = items.get(k) {
            let Some((m, o)) = parse(t) else { break };
            if keep[k] || m != "movff" || o.len() != 2 || !o[0].eq_ignore_ascii_case("POSTINC0") {
                break;
            }
            let Some(r) = scratch(o[1]) else { break };
            if temps.contains(&r) {
                break;
            }
            temps.push(r);
            at.push(k);
            k += 1;
        }
        if temps.len() < 2 {
            i += 1;
            continue;
        }
        // one `movf Tk, w` and one operation for each byte, in order
        let mut edits: Vec<usize> = Vec::new();
        let mut ok = true;
        for &r in &temps {
            let (Some(Item::Ins(a)), Some(Item::Ins(b))) = (items.get(k), items.get(k + 1)) else {
                ok = false;
                break;
            };
            let (Some((ma, oa)), Some((mb, ob))) = (parse(a), parse(b)) else {
                ok = false;
                break;
            };
            let load = ma == "movf" && oa.len() >= 2 && scratch(oa[0]) == Some(r) && matches!(oa[1], "w" | "0");
            let op = matches!(mb.as_str(), "addwf" | "addwfc" | "subwf" | "subwfb" | "andwf" | "iorwf" | "xorwf")
                && ob.len() >= 2
                && matches!(ob[1], "f" | "1")
                && env.is_plain(ob[0])
                && scratch(ob[0]).is_none()
                && !looks_scratch(ob[0])
                && !ob.iter().any(|x| fsr0(x));
            if !load || !op || keep[k] || keep[k + 1] {
                ok = false;
                break;
            }
            edits.push(k);
            k += 2;
        }
        if !ok || temps.iter().any(|&r| !matches!(loc_live(items, k - 1, Loc::S(r), env), Live::Dead)) {
            i += 1;
            continue;
        }
        for &e in &edits {
            let Item::Ins(t) = &items[e] else { unreachable!() };
            let (_, o) = parse(t).unwrap_or_default();
            let tail: Vec<&str> = o[1..].to_vec();
            items[e] = Item::Ins(Ins::new(format!("movf POSTINC0, {}", tail.join(", "))));
        }
        for &c in at.iter().rev() {
            items.remove(c);
        }
        return true;
    }
    false
}

/// Two more rewrites of short runs in `WREG`:
/// * `andlw m1` / k × `rrncf WREG, w` (or `rlncf`) / `andlw m2`: the first mask goes and the last becomes the first
///   one rotated the same way, anded with the second (`(a And 63) >> 2` masks once, with 0x0F).
/// * `movf V, w` / `andlw 1` / `addwf X, f`: `btfsc V, 0` / `incf X, f`, when `WREG` and every flag are dead (a
///   wider sum goes on with the carry, and keeps the add).
fn pass_mask_fold(items: &mut Vec<Item>, env: &Env) -> bool {
    let keep = protected(items);
    let real: Vec<usize> = (0..items.len()).filter(|&i| !matches!(items[i], Item::Comment(_))).collect();
    let ins = |k: Option<&usize>| -> Option<(usize, String, Vec<String>)> {
        let &k = k?;
        if keep[k] {
            return None;
        }
        let Item::Ins(t) = &items[k] else { return None };
        parse(t).map(|(m, o)| (k, m.to_string(), o.iter().map(|x| x.to_string()).collect()))
    };
    let mut edits: Vec<(usize, Option<String>)> = Vec::new();
    let mut n = 0;
    while n < real.len() {
        let Some((i, mn, ops)) = ins(real.get(n)) else {
            n += 1;
            continue;
        };
        if mn == "andlw"
            && ops.len() == 1
            && !core16()
            && let Some(m1) = parse_lit(&ops[0])
        {
            let mut k = 0u32;
            let mut dir: Option<bool> = None; // true = right
            let mut x = n + 1;
            while let Some((_, m2, o2)) = ins(real.get(x)) {
                let right = match m2.as_str() {
                    "rrncf" => true,
                    "rlncf" => false,
                    _ => break,
                };
                if o2.len() != 3
                    || !o2[0].eq_ignore_ascii_case("WREG")
                    || !matches!(o2[1].as_str(), "w" | "0")
                    || dir.is_some_and(|d| d != right)
                {
                    break;
                }
                dir = Some(right);
                k += 1;
                x += 1;
            }
            if k > 0
                && let Some((j, m3, o3)) = ins(real.get(x))
                && m3 == "andlw"
                && o3.len() == 1
                && let Some(m2) = parse_lit(&o3[0])
            {
                let rot = if dir == Some(true) { m1.rotate_right(k) } else { m1.rotate_left(k) };
                edits.push((i, None));
                edits.push((j, Some(format!("andlw 0x{:02X}", rot & m2))));
                n = x + 1;
                continue;
            }
        }
        if mn == "movf"
            && ops.len() >= 2
            && matches!(ops[1].as_str(), "w" | "0")
            && env.is_plain(&ops[0])
            && let Some((j, m2, o2)) = ins(real.get(n + 1))
            && m2 == "andlw"
            && o2.len() == 1
            && parse_lit(&o2[0]) == Some(1)
            && let Some((k, m3, o3)) = ins(real.get(n + 2))
            && m3 == "addwf"
            && o3.len() >= 2
            && matches!(o3[1].as_str(), "f" | "1")
            && env.is_plain(&o3[0])
            && o3[0] != ops[0]
            && !core16()
            && dead_paths(items, k + 1, true, ALL)
        {
            let acc = |o: &[String]| o.get(2).map(|a| format!(", {a}")).unwrap_or_default();
            edits.push((i, Some(format!("btfsc {}, 0{}", ops[0], acc(&ops)))));
            edits.push((j, Some(format!("incf {}, f{}", o3[0], acc(&o3)))));
            edits.push((k, None));
            n += 3;
            continue;
        }
        n += 1;
    }
    let changed = !edits.is_empty();
    edits.sort_by_key(|e| e.0);
    for (i, t) in edits.into_iter().rev() {
        match t {
            Some(t) => items[i] = Item::Ins(Ins::new(t)),
            None => {
                items.remove(i);
            }
        }
    }
    changed
}

/// Tail merging: two runs of the same instructions that end the same way (the same `bra L`, a `return`, or, for the
/// second, falling into `L:` itself) keep one copy; the first becomes a branch into the second. A run of k words is
/// replaced by a one-word branch, at two cycles on that path, so not under `Optimize = Speed`. The runs are plain
/// instructions with no label inside the one that goes and nothing a skip passes over at its start; the same text
/// does the same thing wherever it runs, bank selection included, since both paths then reach the same place. Both
/// runs lie in the same routine.
fn pass_tail_merge(items: &mut Vec<Item>, env: &Env) -> bool {
    if env.speed {
        return false;
    }
    let mut changed = false;
    let mut serial = 0usize;
    for _ in 0..64 {
        // Timed code (`Keep` regions) is never touched.
        let mut timed = vec![false; items.len()];
        let mut inside = false;
        for (i, it) in items.iter().enumerate() {
            if let Item::Keep(on) = it {
                inside = *on;
            }
            timed[i] = inside || matches!(it, Item::Keep(_));
        }
        // Which routine each item belongs to: a tail is shared only inside one routine. A routine's exit is its own
        // (`pass_w_return` puts its result in `WREG` there, and the stack and bank passes work routine by routine).
        let mut region = vec![0usize; items.len()];
        let mut cur = 0usize;
        for (i, it) in items.iter().enumerate() {
            if matches!(it, Item::Label(l) if !local_label(l)) {
                cur += 1;
            }
            region[i] = cur;
        }
        let is_ret = |it: &Item| matches!(it, Item::Ins(t) if t.trim() == "return");
        // The item before `i` that is not a comment or a statement end.
        let prev = |mut i: usize| -> Option<usize> {
            while i > 0 {
                i -= 1;
                if !matches!(items[i], Item::Comment(_) | Item::Fence) {
                    return Some(i);
                }
            }
            None
        };
        let after_skip = |i: usize| matches!(prev(i).map(|p| &items[p]), Some(Item::Ins(t)) if is_skip(t));
        let words = |t: &str| -> usize {
            match parse(t) {
                Some((m, _)) if !core16() && matches!(m.as_str(), "movff" | "lfsr") => 2,
                _ => 1,
            }
        };
        let ends: Vec<usize> = (0..items.len())
            .filter(|&i| !timed[i] && !after_skip(i) && (matches!(&items[i], Item::Br(Cc::Always, _)) || is_ret(&items[i])))
            .collect();
        let mut best: Option<(usize, usize, usize, usize)> = None; // (words, first item of A's run, A's end, first item of B's run)
        for &ea in &ends {
            // Where the same ending is found again: the same branch or return, or the label the branch goes to.
            let mut others: Vec<usize> = ends
                .iter()
                .copied()
                .filter(|&eb| {
                    eb != ea
                        && match (&items[ea], &items[eb]) {
                            (Item::Br(_, a), Item::Br(_, b)) => a == b,
                            (a, b) => is_ret(a) && is_ret(b),
                        }
                })
                .collect();
            if let Item::Br(_, l) = &items[ea] {
                others.extend((0..items.len()).filter(|&i| matches!(&items[i], Item::Label(x) if x == l)));
            }
            for eb in others {
                // Matching instructions, nearest the end first.
                let mut run: Vec<(usize, usize)> = Vec::new();
                let (mut a, mut b) = (ea, eb);
                while let (Some(pa), Some(pb)) = (prev(a), prev(b)) {
                    let (Item::Ins(ta), Item::Ins(tb)) = (&items[pa], &items[pb]) else { break };
                    if ta != tb
                        || timed[pa]
                        || timed[pb]
                        || matches!(parse(ta), Some((m, _)) if m == "return" || m == "retfie" || m == "retlw")
                    {
                        break;
                    }
                    run.push((pa, pb));
                    a = pa;
                    b = pb;
                }
                // Neither run may start with what a skip passes over.
                while let Some(&(fa, fb)) = run.last() {
                    if after_skip(fa) || after_skip(fb) {
                        run.pop();
                    } else {
                        break;
                    }
                }
                let Some(&(fa, fb)) = run.last() else { continue };
                if region[fa] != region[fb] || region[ea] != region[eb] || region[fa] != region[ea] {
                    continue;
                }
                // The two runs must not share an instruction.
                let (lo_a, lo_b) = (fa, fb);
                if (lo_a..=ea).contains(&eb) || (lo_b..=eb).contains(&ea) || (lo_a <= lo_b && lo_b <= ea) || (lo_b <= lo_a && lo_a <= eb) {
                    continue;
                }
                let w: usize = run.iter().map(|&(pa, _)| if let Item::Ins(t) = &items[pa] { words(t) } else { 0 }).sum();
                if w > 0 && best.is_none_or(|x| w > x.0) {
                    best = Some((w, fa, ea, fb));
                }
            }
        }
        let Some((_, fa, ea, fb)) = best else { break };
        let label = loop {
            let l = format!("_Lm{serial}");
            serial += 1;
            if !items.iter().any(|it| matches!(it, Item::Label(x) if *x == l)) {
                break l;
            }
        };
        // B's label first when it lies after A's run (so A's indices stay), else after A's run has gone.
        if fb > ea {
            items.insert(fb, Item::Label(label.clone()));
            items.splice(fa..=ea, [Item::Br(Cc::Always, label)]);
        } else {
            items.splice(fa..=ea, [Item::Br(Cc::Always, label.clone())]);
            items.insert(fb, Item::Label(label));
        }
        changed = true;
    }
    changed
}

/// `bcc L1 / bra L2 / L1:` is `b!cc L2`.
fn pass_branch_over_branch(items: &mut Vec<Item>) -> bool {
    let keep = protected(items);
    let real: Vec<usize> = (0..items.len()).filter(|&i| !matches!(items[i], Item::Fence | Item::Comment(_))).collect();
    let mut changed = false;
    for w in real.windows(3) {
        let (i, j, k) = (w[0], w[1], w[2]);
        if keep[i] || keep[j] {
            continue;
        }
        if let (Item::Br(cc, l1), Item::Br(Cc::Always, l2), Item::Label(l)) = (&items[i], &items[j], &items[k])
            && *cc != Cc::Always
            && l1 == l
            && l2 != l1
        {
            let (cc, l2) = (cc.invert(), l2.clone());
            items[i] = Item::Br(cc, l2);
            // Emptied rather than removed so the indices stay valid until the next round.
            items[j] = Item::Comment(String::new());
            changed = true;
            break;
        }
    }
    if changed {
        items.retain(|it| !matches!(it, Item::Comment(t) if t.is_empty()));
    }
    changed
}

/// A port-configuration register whose value is only what the program last wrote to it: `ANSELx`,
/// `TRISx`, `LATx`, `WPUx`, `ODCONx`, `SLRCONx`, `INLVLx`. Setting a bit of one to the value it is known to
/// hold changes nothing.
fn quiet_sfr(sym: &str, env: &Env) -> bool {
    if env.is_plain(sym) {
        return false;
    }
    ["ANSEL", "TRIS", "LAT", "WPU", "ODCON", "SLRCON", "INLVL"]
        .iter()
        .any(|p| sym.strip_prefix(p).is_some_and(|r| r.len() == 1 && r.bytes().all(|b| b.is_ascii_uppercase())))
}

/// `clrf ANSELC / bcf ANSELC,5`: a bit set or cleared in a port-configuration register that a `clrf`, `setf`
/// or `movlw k / movwf` in the same straight run already gave that value is not touched again.
fn pass_known_sfr_bits(items: &mut Vec<Item>, env: &Env) -> bool {
    let keep = protected(items);
    let mut known: HashMap<String, u8> = HashMap::default();
    let mut w: Option<u8> = None;
    let mut dead = vec![false; items.len()];
    for (i, it) in items.iter().enumerate() {
        match it {
            Item::Comment(_) | Item::Fence => {}
            // A conditional branch falls through with everything as it was.
            Item::Br(cc, _) if *cc != Cc::Always => {}
            Item::Ins(t) => {
                let Some((mn, ops)) = parse(t) else {
                    known.clear();
                    w = None;
                    continue;
                };
                if keep[i] || matches!(mn.as_str(), "return" | "retfie" | "goto" | "bra" | "call" | "rcall" | "reset") {
                    known.clear();
                    w = None;
                    continue;
                }
                // A write through a pointer could land on any register.
                if ops.iter().any(|o| ["INDF", "POSTINC", "POSTDEC", "PREINC", "PLUSW"].iter().any(|p| o.starts_with(p))) {
                    known.clear();
                }
                let sym = ops.first().copied().unwrap_or("");
                let tracked = quiet_sfr(sym, env);
                match (mn.as_str(), tracked) {
                    ("clrf", true) => {
                        known.insert(sym.to_string(), 0);
                    }
                    ("setf", true) => {
                        known.insert(sym.to_string(), 0xFF);
                    }
                    ("movwf", true) => match w {
                        Some(v) => {
                            known.insert(sym.to_string(), v);
                        }
                        None => {
                            known.remove(sym);
                        }
                    },
                    ("bcf" | "bsf", true) => {
                        let set = mn == "bsf";
                        match (ops.get(1).and_then(|b| b.parse::<u8>().ok()).filter(|b| *b < 8), known.get_mut(sym)) {
                            (Some(b), Some(v)) => {
                                if (*v >> b) & 1 == set as u8 {
                                    dead[i] = true;
                                } else if set {
                                    *v |= 1 << b;
                                } else {
                                    *v &= !(1 << b);
                                }
                            }
                            _ => {
                                known.remove(sym);
                            }
                        }
                        continue;
                    }
                    _ => {
                        // Any other mention of a tracked register may change it.
                        known.retain(|k, _| !ops.iter().any(|o| o == k) && !(mn == "movff" && ops.get(1) == Some(&k.as_str())));
                    }
                }
                w = match (mn.as_str(), &ops[..]) {
                    ("movlw", [v]) => parse_lit(v),
                    _ if keeps_w(t) => w,
                    _ => None,
                };
            }
            _ => {
                known.clear();
                w = None;
            }
        }
    }
    let changed = dead.iter().any(|&d| d);
    if changed {
        let mut k = 0;
        items.retain(|_| {
            k += 1;
            !dead[k - 1]
        });
    }
    changed
}

/// What is known about BSR at a point of the code.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Bank {
    /// No path reaches the point yet.
    Top,
    Is(u8),
    Unknown,
}

impl Bank {
    fn meet(self, o: Bank) -> Bank {
        match (self, o) {
            (Bank::Top, x) | (x, Bank::Top) => x,
            (Bank::Is(a), Bank::Is(b)) if a == b => Bank::Is(a),
            _ => Bank::Unknown,
        }
    }
}

/// The `bra` entries a computed jump chooses among: the run of `bra` instructions right after `addwf PCL, f` (PIC18)
/// or `brw` (the 16F). The code generator writes a dense `Select` this way. Control reaches an entry by the jump, not
/// by falling through from the one before, so a flow analysis must send the state to every entry.
fn jump_table(items: &[Item], i: usize) -> Option<Vec<usize>> {
    let Item::Ins(t) = items.get(i)? else { return None };
    let (m, o) = parse(t)?;
    let jump = m == "brw"
        || (m == "addwf" && o.first().is_some_and(|x| x.eq_ignore_ascii_case("PCL")) && o.get(1).is_some_and(|d| matches!(*d, "f" | "1")));
    if !jump {
        return None;
    }
    let mut entries = Vec::new();
    for (k, it) in items.iter().enumerate().skip(i + 1) {
        match it {
            Item::Comment(_) | Item::Fence => {}
            Item::Ins(t) if matches!(parse(t), Some((m, _)) if m == "bra") => entries.push(k),
            _ => break,
        }
    }
    // The run must end where the code generator closes the table; anything else is not a table this knows.
    let end = items.iter().skip(entries.last().map_or(0, |k| k + 1)).find(|it| !matches!(it, Item::Comment(_) | Item::Fence));
    (!entries.is_empty() && matches!(end, Some(Item::Fit(false) | Item::Keep(false)))).then_some(entries)
}

/// `movf PCL, w`: reading PCL copies the upper program counter bytes to PCLATH and PCLATU (PIC18).
fn is_pcl_latch<T: Text + ?Sized>(t: &T) -> bool {
    matches!(parse(t), Some((m, o)) if m == "movf" && o.len() >= 2 && o[0].eq_ignore_ascii_case("PCL") && o[1].eq_ignore_ascii_case("w"))
}

/// A label the program wrote (`L_<number>_<name>`), as opposed to a routine's or a compiler-made one.
fn user_label(l: &str) -> bool {
    l.strip_prefix("L_").is_some_and(|r| r.starts_with(|c: char| c.is_ascii_digit()))
}

/// A label the code generator made for the inside of one routine (loops, `If`, the shared return).
fn local_label(l: &str) -> bool {
    l.starts_with("_L") || l.starts_with("__CL")
}

/// `movlb k` when BSR is already `k` on every path that reaches it.
///
/// A forward data-flow analysis over the whole item list, not just the straight run before the
/// instruction: it follows branches, loops (a polling loop that selects its bank once), skips and
/// joins, takes what a called routine leaves in BSR (the meet of the bank at its `return`s, computed
/// together with everything else) and treats a branch to another routine as a call. The start of a
/// routine, a label some raw assembly mentions and anything the analysis cannot follow have an
/// unknown bank. Gives up without a change when the code has a branch it cannot place.
fn pass_redundant_movlb_flow(items: &mut Vec<Item>) -> bool {
    movlb_flow(items, None)
}

/// [`pass_redundant_movlb_flow`] across routine entries, run once after every pass that can add or move a bank
/// selection (`pass_bank_prologue` puts one at the start of a routine, which would change what a callee is
/// entered with). With `outside` (the labels entered from outside the item list: the reset and interrupt entries)
/// a routine starts with the meet of the banks at the calls and jumps that reach it, so its own `movlb` goes
/// when every caller has already selected that bank. A routine named anywhere but as the target of a call or
/// jump (raw assembly, an address taken in an instruction), one placed straight after an `Org`, and one with no
/// visible entry at all keep an unknown bank at their start.
fn pass_entry_bank(items: &mut Vec<Item>, env: &Env) -> bool {
    let Some(outside) = &env.closed_entries else { return false };
    let mut changed = false;
    for _ in 0..4 {
        if !movlb_flow(items, Some(outside)) {
            break;
        }
        changed = true;
    }
    changed
}

fn movlb_flow(items: &mut Vec<Item>, outside: Option<&Vec<String>>) -> bool {
    let Some(inb) = bank_flow(items, outside) else { return false };
    let n = items.len();
    let keep = protected(items);
    let mut dead = vec![false; n];
    for i in 0..n {
        if let Item::Ins(t) = &items[i]
            && !keep[i]
            && let Some(("movlb", ops)) = parse(t).as_ref().map(|(m, o)| (m.as_str(), o))
            && let Some(k) = ops.first().and_then(|o| parse_lit(o))
            && inb[i] == Bank::Is(k)
        {
            dead[i] = true;
        }
    }
    let changed = dead.iter().any(|&d| d);
    if changed {
        let mut k = 0;
        items.retain(|_| {
            k += 1;
            !dead[k - 1]
        });
    }
    changed
}

/// The bank BSR is known to hold before each item (and one more entry for the end), by the flow analysis described
/// at [`pass_redundant_movlb_flow`]; `None` when it gives up.
fn bank_flow(items: &[Item], outside: Option<&Vec<String>>) -> Option<Vec<Bank>> {
    let n = items.len();
    let mut label_at: HashMap<&str, usize> = HashMap::default();
    for (i, it) in items.iter().enumerate() {
        if let Item::Label(l) = it {
            label_at.insert(l.as_str(), i);
        }
    }
    // Labels that raw assembly (or an instruction written as text) names can be entered from anywhere.
    let mut named: HashSet<&str> = HashSet::default();
    for it in items.iter() {
        if let Item::Raw(t) = it {
            for tok in t.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_')) {
                if let Some((&l, _)) = label_at.get_key_value(tok) {
                    named.insert(l);
                }
            }
        }
    }
    // The routine each instruction belongs to: the last label that is not local.
    let mut routine = vec![usize::MAX; n];
    let mut cur = usize::MAX;
    for (i, it) in items.iter().enumerate() {
        // A label the program wrote (a `GoSub` target) is inside a routine, not the start of one.
        if let Item::Label(l) = it
            && !local_label(l)
            && !user_label(l)
        {
            cur = i;
        }
        routine[i] = cur;
    }
    let next_real = |mut i: usize| {
        while i < n && matches!(items[i], Item::Comment(_) | Item::Fence | Item::Keep(_)) {
            i += 1;
        }
        i
    };
    let mut inb = vec![Bank::Top; n + 1];
    // Routine labels whose every entry is a call or jump in the item list (`outside` given): any other mention of
    // the label in an instruction (an address loaded, a computed jump) is a way in nothing here follows.
    let mut closed: HashSet<usize> = HashSet::default();
    if let Some(outside) = outside {
        let mut mentioned: HashSet<&str> = HashSet::default();
        let mut entered: HashSet<&str> = HashSet::default();
        for it in items.iter() {
            match it {
                Item::Call(l) | Item::Br(_, l) => {
                    entered.insert(l.as_str());
                }
                Item::Ins(t) => {
                    let jump = parse(t)
                        .filter(|(m, o)| matches!(m.as_str(), "call" | "rcall" | "bra" | "goto") && o.len() == 1)
                        .map(|(_, o)| o[0].to_string());
                    if let Some(j) = &jump
                        && let Some((&l, _)) = label_at.get_key_value(j.as_str())
                    {
                        entered.insert(l);
                    }
                    for tok in t.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_')) {
                        if jump.as_deref() != Some(tok)
                            && let Some((&l, _)) = label_at.get_key_value(tok)
                        {
                            mentioned.insert(l);
                        }
                    }
                }
                Item::SkipBr(_, l) => {
                    mentioned.insert(l.as_str());
                }
                _ => {}
            }
        }
        for (i, it) in items.iter().enumerate() {
            let Item::Label(l) = it else { continue };
            let after_org = (0..i)
                .rev()
                .find(|&k| !matches!(items[k], Item::Comment(_) | Item::Fence | Item::Keep(_)))
                .is_some_and(|k| matches!(items[k], Item::Org(_)));
            if i > 0
                && !local_label(l)
                && !user_label(l)
                && !named.contains(l.as_str())
                && !mentioned.contains(l.as_str())
                && entered.contains(l.as_str())
                && !outside.iter().any(|o| o == l)
                && !after_org
            {
                closed.insert(i);
            }
        }
    }
    for (i, it) in items.iter().enumerate() {
        if let Item::Label(l) = it
            && (!local_label(l) || named.contains(l.as_str()))
            && !closed.contains(&i)
        {
            inb[i] = Bank::Unknown;
        }
    }
    if n > 0 {
        inb[0] = Bank::Unknown;
    }
    // What each item does, worked out once (the sweeps below visit every item many times); only what a call or a
    // jump to another routine passes on is looked up as the sweeps go, in `exit`.
    #[derive(Clone, Copy)]
    enum Callee {
        Unknown,
        Label(usize),
    }
    #[derive(Clone, Copy)]
    enum Target {
        /// A label of this routine: an edge.
        Local(usize),
        /// Another routine, entered by a jump: this routine leaves by that one's exits.
        Tail(usize),
        Nothing,
        /// Out of the item list: this routine leaves with an unknown bank.
        Out,
    }
    enum M {
        /// No effect on the bank (and control falls through).
        Pass,
        /// An instruction that does not parse: nothing is passed on from it.
        Stop,
        Unknown,
        Data,
        Call {
            closed: Option<usize>,
            callee: Callee,
        },
        Jump {
            closed: Option<usize>,
            to: Target,
            falls: bool,
        },
        Movlb(Bank),
        Ret,
        Halt,
        Table(Vec<usize>),
        Cond(usize),
        Skip(usize),
        /// Reaching this item means giving up.
        Bail,
    }
    let closed_at = |l: &str| label_at.get(l).copied().filter(|k| closed.contains(k));
    let callee_of = |l: &str| match label_at.get(l) {
        // A `GoSub` target is a label inside a routine, not a routine: its `return`s are not found by the
        // label, so nothing is known about the bank when it comes back.
        _ if user_label(l) => Callee::Unknown,
        Some(&k) => Callee::Label(k),
        None => Callee::Unknown,
    };
    // (what the item does, whether it makes the bank unknown afterwards, the routine label control falls into)
    let steps: Vec<(M, bool, Option<usize>)> = items
        .iter()
        .enumerate()
        .map(|(i, it)| {
            let mut bsr = false;
            let m = match it {
                Item::Comment(_) | Item::Fence | Item::Keep(_) | Item::Label(_) | Item::Fit(_) => M::Pass,
                Item::Call(l) => M::Call { closed: closed_at(l), callee: callee_of(l) },
                Item::Br(cc, l) => {
                    let to = match label_at.get(l.as_str()) {
                        Some(&k) if local_label(l) => Target::Local(k),
                        Some(&k) if routine[i] != usize::MAX => Target::Tail(k),
                        Some(_) => Target::Nothing,
                        None => Target::Out,
                    };
                    M::Jump { closed: closed_at(l), to, falls: *cc != Cc::Always }
                }
                Item::Ins(t) => match parse(t) {
                    None => M::Stop,
                    Some((mn, ops)) => {
                        bsr = mn != "movlb" && ops.iter().any(|o| o.eq_ignore_ascii_case("BSR"));
                        match mn.as_str() {
                            "movlb" => M::Movlb(ops.first().and_then(|o| parse_lit(o)).filter(|k| *k < 16).map_or(Bank::Unknown, Bank::Is)),
                            "return" | "retlw" => M::Ret,
                            // (`sleep` passes control on, when the part wakes)
                            "retfie" | "reset" => M::Halt,
                            "addwf" | "brw" if jump_table(items, i).is_some() => M::Table(jump_table(items, i).unwrap_or_default()),
                            "bra" | "goto" => {
                                let to = match ops.first().and_then(|o| label_at.get(*o)) {
                                    Some(&k) if local_label(ops[0]) => Some(Target::Local(k)),
                                    Some(&k) if routine[i] != usize::MAX => Some(Target::Tail(k)),
                                    Some(_) => Some(Target::Nothing),
                                    // `bra $+4` and the like land somewhere in this routine.
                                    None if ops.first().is_none_or(|o| !o.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_')) => {
                                        None
                                    }
                                    None if routine[i] != usize::MAX => Some(Target::Out),
                                    None => Some(Target::Nothing),
                                };
                                match to {
                                    Some(to) => M::Jump { closed: ops.first().and_then(|o| closed_at(o)), to, falls: false },
                                    None => M::Bail,
                                }
                            }
                            "call" | "rcall" => M::Call {
                                closed: ops.first().and_then(|o| closed_at(o)),
                                callee: ops.first().map_or(Callee::Unknown, |o| callee_of(o)),
                            },
                            "bz" | "bnz" | "bc" | "bnc" | "bn" | "bnn" | "bov" | "bnov" => match ops.first().and_then(|o| label_at.get(*o))
                            {
                                Some(&k) => M::Cond(k),
                                None => M::Bail,
                            },
                            _ if is_skip(t) => {
                                let j = next_real(i + 1);
                                // A label between the skip and the skipped instruction is not something to model.
                                if matches!(items.get(j), Some(Item::Label(_)) | None) { M::Bail } else { M::Skip(next_real(j + 1)) }
                            }
                            _ => M::Pass,
                        }
                    }
                },
                Item::Raw(_) | Item::SkipBr(..) | Item::Org(_) => M::Unknown,
                Item::Data(_) => M::Data,
            };
            // Running on into the next routine (a tail call placed right before its target) leaves by that
            // routine's exits.
            let nx = next_real(i + 1);
            let into = (matches!(items.get(nx), Some(Item::Label(l)) if !local_label(l)) && routine[i] != usize::MAX && routine[i] != nx)
                .then_some(nx);
            (m, bsr, into)
        })
        .collect();
    // The bank each routine (by its label's index; `n` for code before any routine) leaves with.
    let mut exit = vec![Bank::Top; n + 1];
    let slot = |r: usize| if r == usize::MAX { n } else { r };
    for sweep in 0.. {
        if sweep > 200 {
            return None;
        }
        let mut changed = false;
        let push = |inb: &mut Vec<Bank>, to: usize, b: Bank, changed: &mut bool| {
            let m = inb[to].meet(b);
            if m != inb[to] {
                inb[to] = m;
                *changed = true;
            }
        };
        let exit_in = |routine: usize, b: Bank, exit: &mut Vec<Bank>, changed: &mut bool| {
            let e = &mut exit[slot(routine)];
            let m = e.meet(b);
            if m != *e {
                *e = m;
                *changed = true;
            }
        };
        for (i, (m, bsr, into)) in steps.iter().enumerate() {
            let s = inb[i];
            if s == Bank::Top {
                continue;
            }
            let mut out = s;
            let mut falls = true;
            let mut edge: Option<usize> = None;
            match m {
                M::Pass => {}
                M::Stop => continue,
                M::Unknown => out = Bank::Unknown,
                M::Data => falls = false,
                M::Call { closed, callee } => {
                    edge = *closed;
                    out = match callee {
                        Callee::Unknown => Bank::Unknown,
                        Callee::Label(k) => exit[*k],
                    };
                }
                M::Jump { closed, to, falls: f } => {
                    if let Some(k) = closed {
                        push(&mut inb, *k, s, &mut changed);
                    }
                    match to {
                        Target::Local(k) => edge = Some(*k),
                        Target::Tail(k) => {
                            let b = exit[*k];
                            exit_in(routine[i], b, &mut exit, &mut changed);
                        }
                        Target::Nothing => {}
                        Target::Out => exit_in(routine[i], Bank::Unknown, &mut exit, &mut changed),
                    }
                    falls = *f;
                }
                M::Movlb(b) => out = *b,
                M::Ret => {
                    if routine[i] != usize::MAX {
                        exit_in(routine[i], s, &mut exit, &mut changed);
                    }
                    falls = false;
                }
                M::Halt => falls = false,
                M::Table(ks) => {
                    for &k in ks {
                        push(&mut inb, k, s, &mut changed);
                    }
                    falls = false;
                }
                M::Cond(k) | M::Skip(k) => edge = Some(*k),
                M::Bail => return None,
            }
            if *bsr {
                out = Bank::Unknown;
            }
            if let Some(k) = edge {
                push(&mut inb, k, s, &mut changed);
            }
            // A branch to a local label can still land in another routine's code (`printf` shared between its
            // clones, a merged tail): the returns found from there are this routine's too.
            let into_other: &[usize] = match m {
                M::Table(ks) => ks,
                M::Jump { to: Target::Local(k), .. } | M::Cond(k) | M::Skip(k) => std::slice::from_ref(k),
                _ => &[],
            };
            for &k in into_other {
                if routine[i] != usize::MAX && k < n && routine[k] != routine[i] {
                    let b = exit[slot(routine[k])];
                    exit_in(routine[i], b, &mut exit, &mut changed);
                }
            }
            if falls && i < n {
                push(&mut inb, i + 1, out, &mut changed);
                if let Some(nx) = into {
                    let b = exit[*nx];
                    exit_in(routine[i], b, &mut exit, &mut changed);
                }
            }
        }
        if !changed {
            break;
        }
    }
    Some(inb)
}

fn count_movlb(items: &[Item]) -> usize {
    items.iter().filter(|it| matches!(it, Item::Ins(t) if t.trim_start().starts_with("movlb "))).count()
}

/// A routine that selects the same bank at several places gets one `movlb k` at its start when that
/// lets the flow analysis drop more than it adds (`I2C_WAIT` selects bank 2 in each arm of its polling
/// loop; with the bank selected once on entry the loop body has none). Each routine is tried on a copy.
fn pass_bank_prologue(items: &mut Vec<Item>) -> bool {
    let mut changed = false;
    let mut r = 0;
    while r < items.len() {
        let Item::Label(l) = &items[r] else {
            r += 1;
            continue;
        };
        if local_label(l) {
            r += 1;
            continue;
        }
        let end = (r + 1..items.len()).find(|&k| matches!(&items[k], Item::Label(l) if !local_label(l))).unwrap_or(items.len());
        let mut tally: HashMap<String, usize> = HashMap::default();
        for it in &items[r..end] {
            if let Item::Ins(t) = it
                && let Some(("movlb", ops)) = parse(t).as_ref().map(|(m, o)| (m.as_str(), o))
                && let Some(k) = ops.first()
            {
                *tally.entry(k.to_string()).or_default() += 1;
            }
        }
        let best = tally.into_iter().filter(|(_, c)| *c >= 2).max_by_key(|(k, c)| (*c, std::cmp::Reverse(k.clone())));
        let Some((k, _)) = best else {
            r = end;
            continue;
        };
        let mut trial = items.clone();
        trial.insert(r + 1, Item::Ins(Ins::new(format!("movlb {k}"))));
        let mut guard = 0;
        while pass_redundant_movlb_flow(&mut trial) && guard < 4 {
            guard += 1;
        }
        if count_movlb(&trial) < count_movlb(items) {
            *items = trial;
            changed = true;
            // The region shrank: look at the same label again from the top of the next routine.
            r = (r + 1..items.len()).find(|&k| matches!(&items[k], Item::Label(l) if !local_label(l))).unwrap_or(items.len());
        } else {
            r = end;
        }
    }
    changed
}

/// Whether an instruction sets Z and N before anything reads them, with no statement end, label, branch or call
/// in between. (A statement end is not enough: an earlier pass lets the next statement reuse the flags a load set.)
fn flags_overwritten_first(items: &[Item], from: usize) -> bool {
    let mut need = Z | N;
    for it in &items[from..] {
        match it {
            Item::Comment(_) | Item::Fence => {}
            Item::Ins(t) if t.trim() == "return" => return true,
            Item::Ins(t) => match effect(t) {
                None => return false,
                Some(e) => {
                    if e.flags_r & need != 0 {
                        return false;
                    }
                    need &= !e.flags_w;
                    if need == 0 {
                        return true;
                    }
                }
            },
            _ => return false,
        }
    }
    false
}

/// Whether Z at item `at` tells whether `WREG` is zero: walking back on the straight run before it, the last
/// instruction that writes `WREG` or Z writes both, from the value it puts in `WREG` (a load or an ALU operation
/// with `WREG` as the destination). With [`w_holds`] it means Z tells whether `sym` is zero.
fn z_from_w(items: &[Item], at: usize) -> bool {
    let mut j = at;
    while j > 0 {
        j -= 1;
        match &items[j] {
            Item::Comment(_) | Item::Fence => {}
            Item::Br(cc, _) if *cc != Cc::Always => {}
            Item::Ins(t) => {
                let Some((mn, ops)) = parse(t) else { return false };
                if j > 0 && matches!(&items[j - 1], Item::Ins(p) if is_skip(p)) {
                    return false;
                }
                let Some(e) = effect(t) else { return false };
                if !e.writes.contains(&Loc::W) && e.flags_w & Z == 0 {
                    continue;
                }
                let to_w = ops.get(1).is_some_and(|d| matches!(*d, "w" | "0"));
                return match mn.as_str() {
                    "andlw" | "iorlw" | "xorlw" | "addlw" | "sublw" => true,
                    "movf" | "addwf" | "addwfc" | "subwf" | "subwfb" | "subfwb" | "andwf" | "iorwf" | "xorwf" | "comf" | "incf"
                    | "decf" | "rlcf" | "rrcf" | "rlncf" | "rrncf" => to_w && !ops.first().is_some_and(|x| x.eq_ignore_ascii_case("WREG")),
                    _ => false,
                };
            }
            _ => return false,
        }
    }
    false
}

/// Whether `WREG` certainly holds `sym` at item `at`, from the instructions just before it (no label, no
/// call, nothing that writes `WREG` or `sym` in between).
fn w_holds(items: &[Item], at: usize, sym: &str) -> bool {
    let mut j = at;
    while j > 0 {
        j -= 1;
        match &items[j] {
            Item::Comment(_) | Item::Fence => {}
            // Not taken, a conditional branch changes nothing.
            Item::Br(cc, _) if *cc != Cc::Always => {}
            Item::Ins(t) => {
                let Some((mn, ops)) = parse(t) else { return false };
                // The instruction before is a skip: this one runs on one path only.
                if j > 0 && matches!(&items[j - 1], Item::Ins(p) if is_skip(p)) {
                    return false;
                }
                let first = ops.first().copied().unwrap_or("");
                if mn == "movwf" && first == sym {
                    return true;
                }
                if mn == "movf" && first == sym && ops.get(1).is_some_and(|d| matches!(*d, "w" | "0")) {
                    return true;
                }
                if !keeps_w(t) || ops.contains(&sym) || is_skip(t) {
                    return false;
                }
            }
            _ => return false,
        }
    }
    false
}

/// Whether a branch or call to a local label leads into `body` from outside it or the reverse: code of one routine
/// that another shares (`printf` between its clones, a merged tail), so a `return` there is not the routine's alone.
fn crosses(items: &[Item], body: std::ops::Range<usize>) -> bool {
    let at: std::collections::HashMap<&str, usize> = items
        .iter()
        .enumerate()
        .filter_map(|(k, it)| match it {
            Item::Label(l) if local_label(l) => Some((l.as_str(), k)),
            _ => None,
        })
        .collect();
    items.iter().enumerate().any(|(k, it)| {
        let to = match it {
            Item::Br(_, l) | Item::Call(l) | Item::SkipBr(_, l) => at.get(l.as_str()),
            _ => None,
        };
        to.is_some_and(|t| body.contains(t) != body.contains(&k))
    })
}

/// A routine with a one-byte `Result` hands it back in `WREG` as well as in its variable, and the code that
/// called it does not load it again: `rcall F / movf F__RESULT,w` loses the load. A `return` that does not
/// already have the value in `WREG` gets a `movf F__RESULT,w` first. A load whose Z (and N) the caller goes on to
/// test can go too when every `return` also leaves Z telling whether the value is zero: `return` changes no
/// flag (DS40002214G Table 45-1), so the routine's last `movf` (or an ALU operation into `WREG`) sets them as the
/// load did. A `return` without that gets the `movf` as well. Whichever choice saves the most is made, and only
/// when the calls save more than the returns cost. (The variable is still written, and goes when nothing reads
/// it any more.)
fn pass_w_return(items: &mut Vec<Item>, env: &Env) -> bool {
    let mut changed = false;
    for (rt, sym) in &env.byte_results {
        if !env.is_access(sym) {
            continue;
        }
        let keep = protected(items);
        let Some(r) = items.iter().position(|it| matches!(it, Item::Label(l) if l == rt)) else { continue };
        let end = (r + 1..items.len()).find(|&k| matches!(&items[k], Item::Label(l) if !local_label(l))).unwrap_or(items.len());
        // Only routines that leave by a plain `return`.
        let mut returns = Vec::new();
        let mut ok = true;
        for k in r + 1..end {
            match &items[k] {
                Item::Raw(_) | Item::Data(_) | Item::Org(_) | Item::SkipBr(..) => ok = false,
                Item::Br(_, l) if !local_label(l) => ok = false,
                Item::Ins(t) => {
                    if let Some((m, ops)) = parse(t) {
                        match m.as_str() {
                            "return" if ops.is_empty() => {
                                if keep[k] {
                                    ok = false;
                                }
                                returns.push(k);
                            }
                            "return" | "retfie" | "retlw" | "goto" | "reset" | "bra" => ok = false,
                            _ => {}
                        }
                    }
                }
                _ => {}
            }
        }
        // The routine must end in an exit of its own: one that runs on into the next routine (a tail call placed
        // right before its target) hands back that routine's `WREG`.
        let last = (r + 1..end).rev().find(|&k| !matches!(items[k], Item::Comment(_) | Item::Fence));
        let closed = match last.map(|k| &items[k]) {
            Some(Item::Br(Cc::Always, _)) => true,
            Some(Item::Ins(t)) => t.trim() == "return",
            _ => false,
        };
        // A skip before that exit leaves a path that runs on all the same.
        let skipped = (r + 1..end)
            .rev()
            .filter(|&k| {
                matches!(
                    items[k],
                    Item::Ins(_) | Item::Br(..) | Item::Call(_) | Item::SkipBr(..) | Item::Raw(_) | Item::Data(_) | Item::Org(_)
                )
            })
            .nth(1)
            .is_some_and(|k| matches!(&items[k], Item::Ins(t) if is_skip(t)));
        if !ok || !closed || skipped || returns.is_empty() || crosses(items, r + 1..end) {
            continue;
        }
        let missing: Vec<usize> = returns.iter().copied().filter(|&k| !w_holds(items, k, sym)).collect();
        // Returns where W holds the value but Z may not tell about it.
        let no_z: Vec<usize> = returns.iter().copied().filter(|&k| w_holds(items, k, sym) && !z_from_w(items, k)).collect();
        // The loads after calls that can go: `loads` whatever follows, `flag_loads` those whose flags are read.
        let mut loads = Vec::new();
        let mut flag_loads = Vec::new();
        for c in 0..items.len() {
            if !matches!(&items[c], Item::Call(l) if l == rt) || keep[c] {
                continue;
            }
            let mut d = c + 1;
            while matches!(items.get(d), Some(Item::Comment(_))) {
                d += 1;
            }
            let Some(Item::Ins(t)) = items.get(d) else { continue };
            let Some((m, ops)) = parse(t) else { continue };
            let is_load = m == "movf" && ops.len() == 3 && ops[0] == sym && matches!(ops[1], "w" | "0") && matches!(ops[2], "c" | "0");
            if is_load && !keep[d] {
                if flags_overwritten_first(items, d + 1) {
                    loads.push(d);
                } else {
                    flag_loads.push(d);
                }
            }
        }
        // Without the flags: drop `loads`, add `missing`. With them: drop both kinds, add `missing` and `no_z`.
        let plain_gain = loads.len() as i64 - missing.len() as i64;
        let flag_gain = (loads.len() + flag_loads.len()) as i64 - (missing.len() + no_z.len()) as i64;
        if plain_gain <= 0 && flag_gain <= 0 {
            continue;
        }
        let mut insert_at = missing.clone();
        if flag_gain > plain_gain {
            loads.extend(flag_loads);
            insert_at.extend(no_z);
        }
        let mut edits: Vec<(usize, bool)> = loads.iter().map(|&d| (d, false)).chain(insert_at.iter().map(|&k| (k, true))).collect();
        edits.sort_by_key(|e| std::cmp::Reverse(e.0));
        for (k, insert) in edits {
            if insert {
                items.insert(k, Item::Ins(Ins::new(format!("movf {sym}, w, c"))));
            } else {
                items.remove(k);
            }
        }
        changed = true;
    }
    changed
}

/// `movf V,w / xorlw A / bnz L … L: movf V,w / xorlw B`: an `If … ElseIf` chain on one variable. `WREG` holds
/// `V xor A` at `L` (which nothing else reaches), so `xorlw A xor B` there gives `V xor B` without loading `V`
/// again: one word and one cycle for each link of the chain.
fn pass_xor_chain(items: &mut Vec<Item>, env: &Env) -> bool {
    let keep = protected(items);
    let lit = |t: &str| -> Option<u8> {
        let (m, ops) = parse(t)?;
        (m == "xorlw" && ops.len() == 1).then(|| parse_lit(ops[0]))?
    };
    for b in 1..items.len().saturating_sub(1) {
        let (Item::Ins(load), Item::Ins(x1), Item::Br(Cc::Nz, l)) = (&items[b - 1], &items[b], &items[b + 1]) else { continue };
        let Some(first) = lit(x1) else { continue };
        let Some((m, ops)) = parse(load) else { continue };
        if m != "movf" || ops.len() != 3 || !matches!(ops[1], "w" | "0") || !env.is_plain(ops[0]) || keep[b - 1] || keep[b] || keep[b + 1] {
            continue;
        }
        // Follow the whole chain first: each link is `L: movf x, w / xorlw k / bnz next`, reached by the branch alone.
        // Along it W holds the variable xor the constant of the test just made.
        let mut links: Vec<(usize, u8)> = Vec::new(); // (position of the label, xorlw operand to use)
        let mut a = first;
        let mut l: &String = l;
        while let Some(lp) = items.iter().position(|it| matches!(it, Item::Label(x) if x == l)) {
            if lp + 2 >= items.len() || keep[lp + 1] || keep[lp + 2] || links.iter().any(|(p, _)| *p == lp) {
                break;
            }
            // Only the branch gets there: it is the single mention, and the code before it does not fall in.
            let mentions = items
                .iter()
                .filter(|it| match it {
                    Item::Br(_, t) | Item::Call(t) => t == l,
                    Item::Ins(t) | Item::Raw(t) => t.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_')).any(|tok| tok == l),
                    _ => false,
                })
                .count();
            let before = (0..lp).rev().find(|&k| !matches!(items[k], Item::Comment(_) | Item::Fence));
            let closed = match before.map(|k| &items[k]) {
                Some(Item::Br(Cc::Always, _)) => true,
                Some(Item::Ins(t)) => t.trim() == "return",
                _ => false,
            };
            if mentions != 1 || !closed {
                break;
            }
            let (Item::Ins(again), Item::Ins(x2)) = (&items[lp + 1], &items[lp + 2]) else { break };
            if again != load {
                break;
            }
            let Some(bv) = lit(x2) else { break };
            links.push((lp, a ^ bv));
            a = bv;
            match items.get(lp + 3) {
                Some(Item::Br(Cc::Nz, n)) if !keep[lp + 3] => l = n,
                _ => break,
            }
        }
        if links.is_empty() {
            continue;
        }
        links.sort_by_key(|x| std::cmp::Reverse(x.0));
        for (lp, k) in links {
            items[lp + 2] = Item::Ins(Ins::new(format!("xorlw 0x{k:02X}")));
            items.remove(lp + 1);
        }
        return true;
    }
    false
}

/// Mid-range: `movlw A / xorwf V, w / bz L1 / movlw B / xorwf V, w / bz L2`, a `switch`: `WREG` holds `V xor A` after the first
/// test, so the second is `xorlw A xor B`. Where `WREG` holds `V` itself to begin with, the first is `xorlw A`.
fn pass_xor_chain16(items: &mut Vec<Item>, env: &Env) -> bool {
    let keep = protected(items);
    let next = |items: &[Item], i: usize| (i + 1..items.len()).find(|&k| !matches!(items[k], Item::Comment(_) | Item::Fence));
    // `WREG` is this variable xor this constant
    let mut w: Option<(String, u8)> = None;
    let mut gone = vec![false; items.len()];
    let mut i = 0;
    while i < items.len() {
        let at = i;
        i += 1;
        let t = match &items[at] {
            Item::Comment(_) | Item::Fence => continue,
            // `WREG` is the same on both sides of a branch
            Item::Br(cc, _) if *cc != Cc::Always => continue,
            Item::Ins(t) if !keep[at] => t,
            _ => {
                w = None;
                continue;
            }
        };
        let Some((m, o)) = parse(t) else {
            w = None;
            continue;
        };
        match (m.as_str(), &o[..]) {
            ("movlb", _) => {}
            ("movwf", [v]) => {
                w = if env.is_plain(v) { Some((v.to_string(), 0)) } else { w.filter(|(x, _)| !is_indirect(v) && env.is_plain(x)) }
            }
            ("movf", [v, "w"]) => w = env.is_plain(v).then(|| (v.to_string(), 0)),
            ("xorlw", [k]) => w = w.zip(parse_lit(k)).map(|((v, a), k)| (v, a ^ k)),
            ("movlw", [k]) => {
                let k = parse_lit(k);
                // the `xorwf` it is for, and that a test of the result is all that follows
                let hit = next(items, at).filter(|&x| !keep[x]).and_then(|x| {
                    let Item::Ins(u) = &items[x] else { return None };
                    let (m, o) = parse(u)?;
                    let v = (m == "xorwf" && o.len() == 2 && o[1] == "w" && env.is_plain(o[0])).then(|| o[0].to_string())?;
                    matches!(items.get(next(items, x)?), Some(Item::Br(Cc::Z | Cc::Nz, _))).then_some((x, v))
                });
                match (hit, k) {
                    (Some((x, v)), Some(k)) => {
                        if let Some((_, a)) = w.as_ref().filter(|(o, _)| same_byte(env, o, &v)) {
                            items[x] = Item::Ins(Ins::new(format!("xorlw 0x{:02X}", a ^ k)));
                            gone[at] = true;
                        }
                        w = Some((v, k));
                        i = x + 1;
                    }
                    _ => w = None,
                }
            }
            // The test for 1 or 255 in one word: made part of the chain where `WREG` still tells what the variable is.
            ("decf" | "incf", [v, "w"]) if env.is_plain(v) => {
                let k = if m == "decf" { 1 } else { 0xFF };
                let v = v.to_string();
                let known = w.take().filter(|(o, _)| same_byte(env, o, &v));
                let test = next(items, at).filter(|&b| matches!(&items[b], Item::Br(Cc::Z | Cc::Nz, _)));
                if let (Some((_, a)), Some(b)) = (known, test)
                    && dead_paths(items, b, true, 0)
                {
                    items[at] = Item::Ins(Ins::new(format!("xorlw 0x{:02X}", a ^ k)));
                    w = Some((v, k));
                }
            }
            _ => {
                let kept = effect(t).is_some_and(|e| {
                    !e.writes.contains(&Loc::W)
                        && w.as_ref().is_some_and(|(v, _)| {
                            !e.writes.iter().any(|l| scratch(v).is_some_and(|s| *l == Loc::S(s)))
                                && e.wmem.iter().all(|x| matches!(x, Mem::Sym(x) if !same_byte(env, x, v)))
                        })
                });
                if !kept || is_skip(t) {
                    w = None;
                }
            }
        }
    }
    let changed = gone.iter().any(|&g| g);
    let mut k = 0;
    items.retain(|_| {
        k += 1;
        !gone[k - 1]
    });
    changed
}

/// `movlb k` when the bank is already `k` along the straight run before it.
fn pass_redundant_movlb(items: &mut Vec<Item>) -> bool {
    let keep = protected(items);
    let mut known: Option<String> = None;
    let mut dead = vec![false; items.len()];
    for (i, it) in items.iter().enumerate() {
        match it {
            Item::Comment(_) | Item::Fence => {}
            Item::Ins(t) if t.trim_start().starts_with("movlb ") => {
                let k = t.trim_start()[6..].trim().to_string();
                if keep[i] {
                    known = None;
                } else if known.as_deref() == Some(k.as_str()) {
                    dead[i] = true;
                } else {
                    known = Some(k);
                }
            }
            // A conditional branch falls through with the bank unchanged; the rest ends the run.
            Item::Br(cc, _) if *cc != Cc::Always => {}
            Item::Ins(t)
                if parse(t).is_some_and(|(m, _)| !matches!(m.as_str(), "return" | "retfie" | "goto" | "bra" | "call" | "rcall")) =>
            {
                if keep[i] {
                    known = None;
                }
            }
            _ => known = None,
        }
    }
    let changed = dead.iter().any(|&d| d);
    if changed {
        let mut k = 0;
        items.retain(|_| {
            k += 1;
            !dead[k - 1]
        });
    }
    changed
}

/// `lfsr n, X` when FSR n already holds X on every path to it: the pointer was loaded earlier in the same straight
/// run and nothing since has written it. `PLUSW`/`INDF` accesses leave the pointer alone, so a second access to the
/// same array (the swap in a bubble sort) reloads nothing. Any other mention of an FSR, the auto-increment forms, a
/// label, a branch taken, a call or raw text forgets what is known. Interrupt handlers save and restore FSR0..2.
///
/// The same holds for a pointer copied in from RAM, `movff S, FSRnL` / `movff S+1, FSRnH` (the pointer of a `ByRef`
/// parameter): the pair goes when FSR n already holds S, and is forgotten when anything may write S or S+1. S is
/// matched by name: a `ByRef` pointer slot has no other name in a straight run (an overlaid frame byte cannot be
/// written while S is still to be read), and routines are not reentrant, so an interrupt does not change it either.
fn pass_redundant_lfsr(items: &mut Vec<Item>) -> bool {
    let keep = protected(items);
    let mut known: [Option<String>; 3] = [None, None, None];
    let mut dead = vec![false; items.len()];
    let mut pair_second = usize::MAX;
    for (i, it) in items.iter().enumerate() {
        if i == pair_second {
            continue;
        }
        match it {
            Item::Comment(_) | Item::Fence => {}
            Item::Br(cc, _) if *cc != Cc::Always => {}
            Item::Ins(t) => {
                let low = t.trim().to_ascii_lowercase();
                if let Some((n, s)) = fsr_pair(items, i) {
                    let v = format!("@{s}");
                    pair_second = i + 1;
                    if keep[i] || keep[i + 1] {
                        known[n] = None;
                    } else if known[n].as_deref() == Some(v.as_str()) {
                        dead[i] = true;
                        dead[i + 1] = true;
                    } else {
                        known[n] = Some(v);
                    }
                    continue;
                }
                for k in known.iter_mut() {
                    if let Some(s) = k.as_deref().and_then(|v| v.strip_prefix('@'))
                        && may_write_sym(&low, s)
                    {
                        *k = None;
                    }
                }
                if let Some(rest) = low.strip_prefix("lfsr ") {
                    let (n, v) = rest.split_once(',').map(|(a, b)| (a.trim(), b.trim())).unwrap_or(("", ""));
                    match (n.parse::<usize>(), v.is_empty()) {
                        (Ok(n), false) if n < 3 => {
                            if keep[i] {
                                known[n] = None;
                            } else if known[n].as_deref() == Some(v) {
                                dead[i] = true;
                            } else {
                                known[n] = Some(v.to_string());
                            }
                        }
                        _ => known = [None, None, None],
                    }
                } else if parse(t).is_none()
                    || low.contains("fsr")
                    || low.contains("inc0")
                    || low.contains("dec0")
                    || low.contains("inc1")
                    || low.contains("dec1")
                    || low.contains("inc2")
                    || low.contains("dec2")
                    || matches!(parse(t), Some((m, _)) if matches!(m.as_str(), "return" | "retfie" | "goto" | "bra" | "call" | "rcall"))
                {
                    known = [None, None, None];
                }
            }
            _ => known = [None, None, None],
        }
    }
    let changed = dead.iter().any(|&d| d);
    if changed {
        let mut k = 0;
        items.retain(|_| {
            k += 1;
            !dead[k - 1]
        });
    }
    changed
}

/// FSR0 stepped from one field of a structure to the next. In a straight run, FSR0 loaded from the pointer `P`
/// (`movff P, FSR0L` / `movff P+1, FSR0H`, then perhaps the field's offset added) is at a known distance from `P`, which
/// the post-increments move on. A later load of the same `P` goes when FSR0 is at the wanted byte already, or one short
/// of it behind an `INDF0` that can be `POSTINC0`; otherwise, where it adds an offset, only the difference is added.
/// `P` is a compiler-placed object that is not `volatile` and no handler sees, so it still holds what it held.
fn pass_fsr_step(items: &mut Vec<Item>, env: &Env) {
    let keep = protected(items);
    let op = |k: usize| -> Option<(String, Vec<String>)> {
        let Some(Item::Ins(t)) = items.get(k) else { return None };
        let (mn, o) = parse(t)?;
        Some((mn.as_str().to_ascii_lowercase(), o.iter().map(|x| x.to_string()).collect()))
    };
    // `movlw K` then `mn FSR0x, f`: K.
    let add = |k: usize, mn: &str, reg: &str| -> Option<u32> {
        let (m0, o0) = op(k)?;
        let (m1, o1) = op(k + 1)?;
        let ok = m0 == "movlw"
            && o0.len() == 1
            && m1 == mn
            && o1.len() >= 2
            && o1[0].eq_ignore_ascii_case(reg)
            && o1[1].eq_ignore_ascii_case("f");
        ok.then(|| parse_lit(&o0[0])).flatten().map(u32::from)
    };
    // Nothing reads `WREG` or the flags from `k` on: they are written first, or the routine returns. (Results come back in
    // `WREG` only after `pass_w_return`, which runs after this.)
    let unused = |k: usize| {
        if w_and_flags_dead(items, k, 2) {
            return true;
        }
        for it in &items[k..] {
            match it {
                Item::Comment(_) => {}
                Item::Ins(t) if matches!(parse(t), Some((m, _)) if m == "return") => return true,
                Item::Ins(t)
                    if effect(t)
                        .is_some_and(|e| !e.reads.contains(&Loc::W) && e.flags_r == 0 && !e.writes.contains(&Loc::W) && e.flags_w == 0) => {
                }
                _ => return false,
            }
        }
        false
    };
    // The pointer FSR0 was loaded from and how far past it FSR0 is now.
    let mut known: Option<(String, u32)> = None;
    // The last instruction that went through FSR0, when it did so by `INDF0`.
    let mut last_indf: Option<usize> = None;
    let mut dead = vec![false; items.len()];
    let mut replace: Vec<(usize, String)> = Vec::new();
    let mut i = 0;
    while i < items.len() {
        match &items[i] {
            Item::Comment(_) | Item::Fence => {}
            // The path not taken may rely on FSR0 where it was: no `INDF0` before the branch can become `POSTINC0`.
            Item::Br(cc, _) if *cc != Cc::Always => last_indf = None,
            Item::Ins(t) if !keep[i] => {
                let low = t.trim().to_ascii_lowercase();
                if let Some((0, _)) = fsr_pair(items, i)
                    && !keep[i + 1]
                    && let Some((_, o)) = op(i)
                {
                    let ptr = o[0].clone();
                    let (mut want, mut len) = (0, 2);
                    if let (Some(lo), Some(hi)) = (add(i + 2, "addwf", "FSR0L"), add(i + 4, "addwfc", "FSR0H"))
                        && keep[i + 2..i + 6].iter().all(|&k| !k)
                    {
                        (want, len) = (lo | hi << 8, 6);
                    }
                    if !env.plain.contains_key(&ptr) || env.shared.contains(&ptr) {
                        (known, last_indf) = (None, None);
                        i += len;
                        continue;
                    }
                    if let Some((p, at)) = &known
                        && *p == ptr
                        && (len == 2 || unused(i + len))
                    {
                        let mut delta = want.wrapping_sub(*at) & 0xFFFF;
                        if delta == 1
                            && let Some(j) = last_indf
                            && let Item::Ins(prev) = &items[j]
                        {
                            replace.push((j, prev.replace("INDF0", "POSTINC0")));
                            delta = 0;
                        }
                        if delta == 0 {
                            dead[i..i + len].fill(true);
                        } else if len == 6 {
                            dead[i..i + 2].fill(true);
                            replace.push((i + 2, format!("movlw 0x{:02X}", delta & 0xFF)));
                            replace.push((i + 4, format!("movlw 0x{:02X}", delta >> 8)));
                        }
                    }
                    (known, last_indf) = (Some((ptr, want)), None);
                    i += len;
                    continue;
                }
                match parse(t) {
                    Some((m, o)) if !matches!(m.as_str(), "return" | "retfie" | "retlw" | "goto" | "bra" | "call" | "rcall" | "lfsr") => {
                        let mut step = 0i32;
                        let mut through = None;
                        for x in o.iter() {
                            match x.to_ascii_uppercase().as_str() {
                                "POSTINC0" | "PREINC0" => (step, through) = (step + 1, Some(false)),
                                "POSTDEC0" => (step, through) = (step - 1, Some(false)),
                                "PLUSW0" => through = Some(false),
                                "INDF0" => through = Some(matches!(m.as_str(), "movff" | "movwf" | "movf" | "clrf" | "setf")),
                                "FSR0L" | "FSR0H" | "FSR0" => known = None,
                                _ => {}
                            }
                        }
                        if let Some(indf) = through {
                            // `INDF0` alone, or after the step its own `POSTINC0` source made (`movff POSTINC0, INDF0`).
                            last_indf = indf.then_some(i);
                        }
                        known = known
                            .filter(|(p, _)| !may_write_sym(&low, &p.to_ascii_lowercase()))
                            .map(|(p, at)| (p, at.wrapping_add_signed(step) & 0xFFFF));
                    }
                    _ => (known, last_indf) = (None, None),
                }
            }
            _ => (known, last_indf) = (None, None),
        }
        i += 1;
    }
    for (k, text) in replace {
        items[k] = Item::Ins(Ins::new(text));
    }
    let mut k = 0;
    items.retain(|_| {
        k += 1;
        !dead[k - 1]
    });
}

/// `movff S, FSRnL` at `i` and `movff S+1, FSRnH` right after it: `(n, S)`, with S in lower case.
fn fsr_pair(items: &[Item], i: usize) -> Option<(usize, String)> {
    let ops = |k: usize| -> Option<(String, String)> {
        let Some(Item::Ins(t)) = items.get(k) else { return None };
        let (mn, o) = parse(t)?;
        (mn == "movff" && o.len() == 2).then(|| (o[0].to_ascii_lowercase(), o[1].to_ascii_lowercase()))
    };
    let (s, d) = ops(i)?;
    let (s1, d1) = ops(i + 1)?;
    let n = d.strip_prefix("fsr")?.strip_suffix('l')?.parse::<usize>().ok().filter(|&n| n < 3)?;
    let ok = d1 == format!("fsr{n}h")
        && s1 == format!("{s}+1")
        && !s.contains("fsr")
        && !s.contains('+')
        && !s.contains("ind")
        && !s.contains("inc")
        && !s.contains("dec")
        && !s.contains("plusw");
    ok.then_some((n, s))
}

/// Whether the instruction `low` (lower case) may write the byte `s` or `s+1`: it names `s` anywhere except as the
/// operand an instruction only reads (`movff s, x`, `movf s, w`, a test or compare). Unknown forms count as writes.
fn may_write_sym(low: &str, s: &str) -> bool {
    if !low.contains(s) {
        return false;
    }
    let Some((mn, o)) = parse(low) else { return true };
    match mn.as_str() {
        "movff" | "movffl" => o.get(1).is_none_or(|d| d.contains(s)),
        "tstfsz" | "cpfseq" | "cpfsgt" | "cpfslt" | "btfsc" | "btfss" => false,
        // A byte instruction with a destination writes its file operand unless the result goes to W. (Not the bit
        // instructions: their second operand is a bit number, so `bcf s, 0` is a write.)
        "addwf" | "addwfc" | "andwf" | "comf" | "decf" | "decfsz" | "dcfsnz" | "incf" | "incfsz" | "infsnz" | "iorwf" | "movf" | "rlcf"
        | "rlncf" | "rrcf" | "rrncf" | "subfwb" | "subwf" | "subwfb" | "swapf" | "xorwf" => !(o.len() >= 2 && matches!(o[1], "w" | "0")),
        _ => true,
    }
}

/// Whether operands `a` and `b` may name the same byte: they do ([`same_byte`]), or one of them is written in a form
/// whose address is not worked out here (`X+1+1`, a view of part of a variable) and both name the same variable.
fn may_alias(env: &Env, a: &str, b: &str) -> bool {
    if same_byte(env, a, b) {
        return true;
    }
    if env.addr(a).is_some() && env.addr(b).is_some() {
        return false;
    }
    let ids = |t: &str| -> Vec<String> {
        t.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
            .filter(|x| !x.is_empty() && !x.chars().all(|c| c.is_ascii_digit()))
            .map(str::to_string)
            .collect()
    };
    let (ia, ib) = (ids(a), ids(b));
    ia.iter().any(|x| ib.contains(x))
}

/// Whether the byte `written` may lie in the object `object` names (any byte of it), under whatever name.
fn may_share_object(env: &Env, object: &str, written: &str) -> bool {
    let (Some((o, _)), Some((w, _))) = (split_off(object), split_off(written)) else { return may_alias(env, object, written) };
    o == w || env.plain.get(o).is_some_and(|&(a, n)| env.addr(written).is_some_and(|x| x >= a && x - a < n))
}

/// Whether `a` and `b` spell the same operand (`X` and `X+0` do).
fn same_name(a: &str, b: &str) -> bool {
    a.strip_suffix("+0").unwrap_or(a) == b.strip_suffix("+0").unwrap_or(b)
}

fn same_byte(env: &Env, a: &str, b: &str) -> bool {
    a == b || env.addr(a).is_some_and(|x| env.addr(b) == Some(x))
}

/// `movff s, d` when `d` already holds the same byte as `s`: an earlier `movff s, d` or `movff d, s` in the same straight
/// run copied it and neither byte has been written since (a result stored to its variable and read straight back into
/// `__A` after an inlined function). Only compiler-placed RAM is reasoned about; anything the pass does not understand,
/// a label, a call or a taken branch forgets every pair, and an indirect write forgets them too.
///
/// Overlaid frames give one byte several names. Dropping a copy because the byte holds the value under *another* name
/// (a result copied through scratch into the next callee's parameter, which shares its address) is right for the
/// machine but leaves a read whose write no pass that follows names can see: it then deletes the "unread" store. So
/// while such passes run, `by_address` is false and only a copy between the very same names goes; the rest are taken
/// once, after every other pass.
fn pass_copy_back(items: &mut Vec<Item>, env: &Env, by_address: bool) -> bool {
    let keep = protected(items);
    let mut pairs: Vec<(String, String)> = Vec::new();
    // Scratch bytes whose value is a callee's result: no peephole pass can delete the write, so a copy of one may
    // be carried past a statement end (`c = a * b` then `c = c / b`: the product stored to `c` and read back).
    let mut from_call = [false; 16];
    let mut carry: Vec<(String, String)> = Vec::new();
    let mut dead = vec![false; items.len()];
    for (i, it) in items.iter().enumerate() {
        if keep[i] {
            pairs.clear();
            continue;
        }
        match it {
            Item::Comment(_) => {}
            // No scratch value is carried past a statement, so a pair that names one is not either.
            Item::Fence => pairs.retain(|p| carry.contains(p) || (scratch(&p.0).is_none() && scratch(&p.1).is_none())),
            Item::Call(t) if env.reg_calls.contains(t) => {
                pairs.clear();
                carry.clear();
                from_call = [true; 16];
            }
            Item::Br(cc, _) if *cc != Cc::Always => {}
            Item::Ins(t) => {
                let Some(e) = effect(t) else {
                    pairs.clear();
                    carry.clear();
                    from_call = [false; 16];
                    continue;
                };
                for l in &e.writes {
                    if let Loc::S(k) = l {
                        from_call[*k as usize] = false;
                    }
                }
                let movff =
                    parse(t).filter(|(m, o)| m == "movff" && o.len() == 2).map(|(_, o)| (o[0].trim().to_string(), o[1].trim().to_string()));
                let same = |a: &str, b: &str| if by_address { same_byte(env, a, b) } else { same_name(a, b) };
                if let Some((s, d)) = &movff
                    && pairs.iter().any(|(a, b)| (same(a, s) && same(b, d)) || (same(a, d) && same(b, s)))
                {
                    dead[i] = true;
                    continue;
                }
                if e.wmem.contains(&Mem::Unknown) {
                    pairs.clear();
                }
                pairs.retain(|(a, b)| {
                    // By address (`X` and `X+0` name the same byte), and by variable for a form with no worked-out address.
                    let hit = |n: &str| {
                        e.wmem.iter().any(|m| matches!(m, Mem::Sym(x) if may_alias(env, x, n)))
                            || scratch(n).is_some_and(|k| e.writes.contains(&Loc::S(k)))
                    };
                    !hit(a) && !hit(b)
                });
                carry.retain(|c| pairs.contains(c));
                if let Some((s, d)) = movff
                    && s != d
                    && (scratch(&s).is_some() || env.is_plain(&s))
                    && (scratch(&d).is_some() || env.is_plain(&d))
                {
                    if let Some(k) = scratch(&s)
                        && from_call[k as usize]
                        && scratch(&d).is_none()
                    {
                        carry.push((s.clone(), d.clone()));
                    }
                    pairs.push((s, d));
                }
            }
            _ => {
                pairs.clear();
                carry.clear();
                from_call = [false; 16];
            }
        }
    }
    let changed = dead.iter().any(|&d| d);
    if changed {
        let mut k = 0;
        items.retain(|_| {
            k += 1;
            !dead[k - 1]
        });
    }
    changed
}

/// [`pass_copy_back`] for the enhanced mid-range core, where a byte copy is `movf s, w` / `movwf d`: the `movwf d`
/// is deleted when `d` already holds the byte `s` (a result stored to its variable and read straight back into `__A`).
/// The `movf` is left for the `WREG` passes. A pair whose scratch byte was last written by a call with its result in
/// the scratch registers survives a statement end, and `by_address` has the same meaning, as in [`pass_copy_back`].
fn pass_copy_back16(items: &mut Vec<Item>, env: &Env, by_address: bool) -> bool {
    let keep = protected(items);
    let mut pairs: Vec<(String, String)> = Vec::new();
    let mut carry: Vec<(String, String)> = Vec::new();
    let mut from_call = [false; 16];
    // The byte `WREG` is known to copy (`movf s, w`).
    let mut wsrc: Option<String> = None;
    let mut dead = vec![false; items.len()];
    let tracked = |n: &str| scratch(n).is_some() || env.is_plain(n);
    for (i, it) in items.iter().enumerate() {
        if keep[i] {
            pairs.clear();
            carry.clear();
            wsrc = None;
            continue;
        }
        match it {
            Item::Comment(_) => {}
            Item::Fence => {
                pairs.retain(|p| carry.contains(p) || (scratch(&p.0).is_none() && scratch(&p.1).is_none()));
                if wsrc.as_deref().is_some_and(|w| scratch(w).is_some()) {
                    wsrc = None;
                }
            }
            Item::Call(t) if env.reg_calls.contains(t) => {
                pairs.clear();
                carry.clear();
                wsrc = None;
                from_call = [true; 16];
            }
            Item::Ins(t) => {
                let Some(e) = effect(t) else {
                    pairs.clear();
                    carry.clear();
                    wsrc = None;
                    from_call = [false; 16];
                    continue;
                };
                let (mn, ops) = parse(t).unwrap_or_default();
                let movwf = (mn == "movwf" && ops.len() == 1).then(|| ops[0].trim().to_string());
                let same = |a: &str, b: &str| if by_address { same_byte(env, a, b) } else { same_name(a, b) };
                if let (Some(d), Some(s)) = (&movwf, &wsrc)
                    && pairs.iter().any(|(a, b)| (same(a, s) && same(b, d)) || (same(a, d) && same(b, s)))
                {
                    dead[i] = true;
                    continue;
                }
                for l in &e.writes {
                    if let Loc::S(k) = l {
                        from_call[*k as usize] = false;
                    }
                }
                if e.wmem.contains(&Mem::Unknown) {
                    pairs.clear();
                    wsrc = None;
                }
                let hit_by = |n: &str| {
                    e.wmem.iter().any(|m| matches!(m, Mem::Sym(x) if may_alias(env, x, n)))
                        || scratch(n).is_some_and(|k| e.writes.contains(&Loc::S(k)))
                };
                pairs.retain(|(a, b)| !hit_by(a) && !hit_by(b));
                carry.retain(|c| pairs.contains(c));
                if wsrc.as_deref().is_some_and(hit_by) {
                    wsrc = None;
                }
                if let (Some(d), Some(s)) = (&movwf, &wsrc)
                    && !same_byte(env, s, d)
                    && tracked(s)
                    && tracked(d)
                {
                    if let Some(k) = scratch(s)
                        && from_call[k as usize]
                        && scratch(d).is_none()
                    {
                        carry.push((s.clone(), d.clone()));
                    }
                    pairs.push((s.clone(), d.clone()));
                }
                if e.writes.contains(&Loc::W) {
                    wsrc = (mn == "movf" && ops.len() == 2 && matches!(ops[1].trim(), "w" | "0") && tracked(ops[0].trim()))
                        .then(|| ops[0].trim().to_string());
                }
            }
            _ => {
                pairs.clear();
                carry.clear();
                wsrc = None;
                from_call = [false; 16];
            }
        }
    }
    let changed = dead.iter().any(|&d| d);
    if changed {
        let mut k = 0;
        items.retain(|_| {
            k += 1;
            !dead[k - 1]
        });
    }
    changed
}

/// Whether `sym` (`F__TMP` or `F__TMP+1`) is a compiler temporary: never address-taken, so only the named reads see it.
fn is_temp(sym: &str) -> bool {
    split_off(sym).is_some_and(|(n, _)| n.ends_with("__TMP"))
}

/// Enhanced mid-range copy forwarding: after `movf s, w` / `movwf d` (both bytes compiler-placed or scratch), a later
/// `movf d, w` reads `s` instead while neither byte has been written. Chains collapse a step per round
/// (`__A <- __C`, `TMP <- __A`, read `TMP` becomes a read of `__C`), and [`pass_dead_temp_stores`] then removes the
/// copies that nothing reads.
/// Enhanced mid-range: whether byte `s` can be named where `d` is, with the bank selected for `d`: `s` is in common RAM
/// (offsets 70h-7Fh of every bank) or in the same bank as `d`.
fn reach16(env: &Env, s: &str, d: &str) -> bool {
    let (Some(a), Some(b)) = (env.addr(s), env.addr(d)) else { return false };
    a & 0x7F >= 0x70 || (b & 0x7F < 0x70 && a >> 7 == b >> 7)
}

fn pass_forward16(items: &mut [Item], env: &Env) -> bool {
    let keep = protected(items);
    let mut pairs: Vec<(String, String)> = Vec::new(); // (d, s): d holds the byte s
    let mut wsrc: Option<String> = None;
    // Bytes known to hold a literal (`movlw K` / `movwf d`) and the literal WREG holds now.
    let mut consts: Vec<(String, String)> = Vec::new();
    let mut wk: Option<String> = None;
    let mut edits: Vec<(usize, String)> = Vec::new();
    let tracked = |n: &str| scratch(n).is_some() || env.is_plain(n);
    for (i, it) in items.iter().enumerate() {
        if keep[i] {
            pairs.clear();
            wsrc = None;
            consts.clear();
            wk = None;
            continue;
        }
        match it {
            Item::Comment(_) => {}
            Item::Fence => {
                pairs.retain(|(a, b)| scratch(a).is_none() && scratch(b).is_none());
                if wsrc.as_deref().is_some_and(|w| scratch(w).is_some()) {
                    wsrc = None;
                }
                consts.retain(|(a, _)| scratch(a).is_none());
            }
            Item::Ins(t) => {
                let Some(e) = effect(t) else {
                    pairs.clear();
                    wsrc = None;
                    consts.clear();
                    wk = None;
                    continue;
                };
                let (mn, ops) = parse(t).unwrap_or_default();
                let to_w = mn == "movf" && ops.len() == 2 && matches!(ops[1].trim(), "w" | "0");
                let mut read = to_w.then(|| ops[0].trim().to_string());
                // A byte that holds a literal is loaded as the literal when the flags `movf` sets are not read.
                if to_w
                    && let Some((_, k)) = consts.iter().find(|(a, _)| same_byte(env, a, ops[0].trim()))
                    && !flags_live(items, i, zflags())
                {
                    edits.push((i, format!("movlw {k}")));
                }
                if let Some(d) = &read
                    && let Some((_, src)) = pairs.iter().find(|(a, b)| same_byte(env, a, d) && reach16(env, b, d))
                {
                    edits.push((i, format!("movf {src}, w")));
                    read = Some(src.clone());
                }
                // An ALU operation that reads the copy and leaves its result in WREG (`addwf TMP, w`) reads the source instead.
                if matches!(mn.as_str(), "addwf" | "addwfc" | "subwf" | "subwfb" | "andwf" | "iorwf" | "xorwf")
                    && ops.len() == 2
                    && matches!(ops[1].trim(), "w" | "0")
                    && let Some((_, src)) = pairs.iter().find(|(a, b)| same_byte(env, a, ops[0].trim()) && reach16(env, b, ops[0].trim()))
                {
                    edits.push((i, format!("{mn} {src}, w")));
                }
                if e.wmem.contains(&Mem::Unknown) {
                    pairs.clear();
                    wsrc = None;
                    consts.clear();
                }
                let hit_by = |n: &str| {
                    e.wmem.iter().any(|m| matches!(m, Mem::Sym(x) if may_alias(env, x, n)))
                        || scratch(n).is_some_and(|k| e.writes.contains(&Loc::S(k)))
                };
                pairs.retain(|(a, b)| !hit_by(a) && !hit_by(b));
                consts.retain(|(a, _)| !hit_by(a));
                if wsrc.as_deref().is_some_and(hit_by) {
                    wsrc = None;
                }
                if mn == "movwf"
                    && ops.len() == 1
                    && let Some(s) = &wsrc
                {
                    let d = ops[0].trim().to_string();
                    if !same_byte(env, s, &d) && tracked(s) && tracked(&d) {
                        pairs.push((d, s.clone()));
                    }
                }
                if mn == "movwf"
                    && ops.len() == 1
                    && let Some(k) = &wk
                    && tracked(ops[0].trim())
                {
                    consts.push((ops[0].trim().to_string(), k.clone()));
                }
                if e.writes.contains(&Loc::W) {
                    wsrc = read.filter(|r| tracked(r));
                    wk = (mn == "movlw" && ops.len() == 1 && !ops[0].contains('$')).then(|| ops[0].trim().to_string());
                }
            }
            _ => {
                pairs.clear();
                wsrc = None;
                consts.clear();
                wk = None;
            }
        }
    }
    let changed = !edits.is_empty();
    for (i, t) in edits {
        items[i] = Item::Ins(Ins::new(t));
    }
    changed
}

/// Enhanced mid-range result retargeting: a value built in a scratch byte `__An` and then copied
/// (`movf __An, w` / `movwf D`) into a compiler-placed variable `D` is built in `D` instead. From the last pure write of
/// `__An` (`movwf`, `clrf`) to the copy, every operand `__An` becomes `D` and the copy goes, so `t = x + y` is
/// `movf x, w` / `addwf y, w` / `movwf t`-shaped work done in `t` with no staging (the 16F half of the PIC18 result
/// coalescing). Only when the stretch is straight-line, nothing in it reads or writes `D` or reaches memory through an
/// FSR, and `__An` is dead after the copy. The writes to `D` move up past the stretch, the same ordering the in-place
/// `t = t + 3` already has.
fn pass_retarget16(items: &mut Vec<Item>, env: &Env) -> bool {
    let keep = protected(items);
    let mut dead = vec![false; items.len()];
    let mut edits: Vec<(usize, String)> = Vec::new();
    let mut claimed = vec![false; items.len()];
    for j in 1..items.len() {
        if keep[j] || claimed[j] {
            continue;
        }
        let Item::Ins(t) = &items[j] else { continue };
        let Some((mn, ops)) = parse(t) else { continue };
        if mn != "movwf" || ops.len() != 1 {
            continue;
        }
        let d = ops[0].to_string();
        if scratch(&d).is_some() || is_indirect(&d) || !env.is_plain(&d) || split_off(&d).is_none_or(|(n, _)| env.shared.contains(n)) {
            continue;
        }
        // The load right before: `movf __An, w`.
        let mut c = j;
        let mut found_load = None;
        while c > 0 {
            c -= 1;
            match &items[c] {
                Item::Comment(_) => {}
                Item::Ins(u) if !keep[c] => {
                    found_load = parse(u)
                        .and_then(|(m, o)| (m == "movf" && o.len() == 2 && matches!(dest(o[1]), Some(Dest::W))).then(|| o[0].to_string()));
                    break;
                }
                _ => break,
            }
        }
        let Some(src) = found_load else { continue };
        let Some(k) = scratch(&src) else { continue };
        if claimed[c] {
            continue;
        }
        // Back from the load to the last pure write of `__An`.
        let mut window: Vec<usize> = vec![c];
        let mut def = None;
        let mut m = c;
        let mut ok = true;
        while m > 0 && window.len() < 40 && c - m < 120 {
            m -= 1;
            match &items[m] {
                Item::Comment(_) => {}
                Item::Ins(u) if !keep[m] && !claimed[m] => {
                    let Some(e) = effect(u) else {
                        ok = false;
                        break;
                    };
                    // A bank or page select in the stretch: `D` may need a bank the scratch byte (common RAM) does not.
                    if matches!(parse(u), Some((mm, _)) if mm == "movlb" || mm == "movlp") {
                        ok = false;
                        break;
                    }
                    let touches_d = e.rmem.iter().any(|r| may_alias(env, r, &d) || is_indirect(r))
                        || e.wmem.iter().any(|w| match w {
                            Mem::Unknown => true,
                            Mem::Sym(w) => may_alias(env, w, &d),
                        });
                    if touches_d {
                        ok = false;
                        break;
                    }
                    let reads_s = e.reads.contains(&Loc::S(k));
                    let writes_s = e.writes.contains(&Loc::S(k));
                    if writes_s && !reads_s {
                        // `movwf`/`clrf` only: another instruction form would need its own operand rewrite.
                        let (wm, _) = parse(u).unwrap_or_default();
                        if matches!(wm.as_str(), "movwf" | "clrf") {
                            def = Some(m);
                        } else {
                            ok = false;
                        }
                        break;
                    }
                    if reads_s || writes_s {
                        window.push(m);
                    }
                }
                _ => {
                    ok = false;
                    break;
                }
            }
        }
        let (true, Some(def)) = (ok, def) else { continue };
        window.push(def);
        if !matches!(loc_live(items, j, Loc::S(k), env), Live::Dead) {
            continue;
        }
        // `__An` must be read only inside the stretch between the def and the copy (anything else in it is `D`-free).
        for &w in &window {
            let Item::Ins(u) = &items[w] else { continue };
            let (wm, wo) = parse(u).unwrap();
            let new: Vec<String> = wo.iter().map(|o| if scratch(o) == Some(k) { d.clone() } else { o.to_string() }).collect();
            edits.push((w, format!("{wm} {}", new.join(", "))));
            claimed[w] = true;
        }
        claimed[j] = true;
        dead[j] = true;
    }
    let changed = dead.iter().any(|&x| x);
    for (i, t) in edits {
        items[i] = Item::Ins(Ins::new(t));
    }
    if changed {
        let mut k = 0;
        items.retain(|_| {
            k += 1;
            !dead[k - 1]
        });
    }
    changed
}

/// Retarget inlined PIC16 results, restoring the original bank after each
/// changed access. The normal bank cleanup coalesces adjacent selections.
fn pass_result_retarget16(items: &mut Vec<Item>, env: &Env) -> bool {
    if env.keep_writes {
        return false;
    }
    let keep = protected(items);
    let taken = addr_taken(items, env);
    for j in 1..items.len() {
        if keep[j] {
            continue;
        }
        let Item::Ins(t) = &items[j] else { continue };
        let Some((mn, ops)) = parse(t) else { continue };
        if mn != "movwf" || ops.len() != 1 {
            continue;
        }
        let d = ops[0].to_string();
        if !env.is_plain(&d) || scratch(&d).is_some() || split_off(&d).is_none_or(|(n, _)| env.shared.contains(n) || taken.contains(n)) {
            continue;
        }
        let mut c = j;
        let mut source = None;
        while c > 0 {
            c -= 1;
            match &items[c] {
                Item::Comment(_) => {}
                Item::Ins(u) if !keep[c] => {
                    let Some((m, o)) = parse(u) else { break };
                    if m == "movlb" {
                        continue;
                    }
                    if m == "movf" && o.len() == 2 && matches!(dest(o[1]), Some(Dest::W)) {
                        source = Some(o[0].to_string());
                    }
                    break;
                }
                _ => break,
            }
        }
        let Some(source) = source else { continue };
        if !env.is_plain(&source)
            || split_off(&source).is_none_or(|(n, _)| !n.ends_with("__RESULT") || env.shared.contains(n) || taken.contains(n))
            || may_alias(env, &source, &d)
            || !result_overwritten(items, j + 1, &source, env, &taken)
        {
            continue;
        }
        // Overlay names can expose the same physical byte to pointers or ISRs.
        if env.shared.iter().chain(taken.iter()).any(|n| {
            env.plain.get(n).is_some_and(|&(a, size)| [&source, &d].iter().any(|s| env.addr(s).is_some_and(|b| b >= a && b - a < size)))
        }) {
            continue;
        }
        let mut window = vec![c];
        let mut def = None;
        for m in (c.saturating_sub(120)..c).rev() {
            match &items[m] {
                Item::Comment(_) | Item::Fence => {}
                Item::Ins(u) if !keep[m] => {
                    let Some((mn, ops)) = parse(u) else { break };
                    if mn == "movlb" {
                        continue;
                    }
                    let Some(e) = effect(u) else { break };
                    // Numeric file operands and indirect accesses may alias either object.
                    if (!mn.ends_with("lw") && ops.first().is_some_and(|o| o.starts_with(|c: char| c.is_ascii_digit())))
                        || e.rmem.iter().any(|r| is_indirect(r) || may_alias(env, r, &d) || (may_alias(env, r, &source) && r != &source))
                        || e.wmem.iter().any(|w| match w {
                            Mem::Unknown => true,
                            Mem::Sym(w) => may_alias(env, w, &d) || (may_alias(env, w, &source) && w != &source),
                        })
                    {
                        break;
                    }
                    let read = e.rmem.contains(&source);
                    let write = e.wmem.iter().any(|w| matches!(w, Mem::Sym(w) if w == &source));
                    if read || write {
                        window.push(m);
                    }
                    if write && !read {
                        if matches!(mn.as_str(), "movwf" | "clrf") {
                            def = Some(m);
                        }
                        break;
                    }
                }
                _ => break,
            }
        }
        if def.is_none() {
            continue;
        }
        // Each original access selects source's bank. Common RAM has no such
        // guarantee; reject it when switching to a banked destination.
        let (Some(sa), Some(da)) = (env.addr(&source), env.addr(&d)) else { continue };
        let switch = !reach16(env, &d, &source);
        if switch && sa & 0x7f >= 0x70 {
            continue;
        }
        // The copy's movf stays: it preserves W and Z, which may be live.
        items.remove(j);
        window.sort_unstable();
        for m in window.into_iter().rev() {
            let Item::Ins(u) = &items[m] else { unreachable!() };
            let (mn, ops) = parse(u).unwrap();
            let new: Vec<_> = ops.iter().map(|o| if *o == source { d.as_str() } else { *o }).collect();
            let replacement = Item::Ins(Ins::new(format!("{mn} {}", new.join(", "))));
            if switch {
                items.splice(
                    m..=m,
                    [Item::Ins(Ins::new(format!("movlb {}", da >> 7))), replacement, Item::Ins(Ins::new(format!("movlb {}", sa >> 7)))],
                );
            } else {
                items[m] = replacement;
            }
        }
        return true;
    }
    false
}

/// Deletes `movwf T` to a compiler temporary that nothing reads before it is written again (or the routine returns).
fn pass_dead_temp_stores(items: &mut Vec<Item>, env: &Env) -> bool {
    let keep = protected(items);
    let mut dead = vec![false; items.len()];
    for (i, it) in items.iter().enumerate() {
        let Item::Ins(t) = it else { continue };
        if keep[i] {
            continue;
        }
        let Some((m, o)) = parse(t) else { continue };
        if m == "movwf"
            && o.len() == 1
            && is_temp(o[0].trim())
            && env.is_plain(o[0].trim())
            && byte_dead_paths(items, i + 1, o[0].trim(), env)
        {
            dead[i] = true;
        }
    }
    let changed = dead.iter().any(|&d| d);
    if changed {
        let mut k = 0;
        items.retain(|_| {
            k += 1;
            !dead[k - 1]
        });
    }
    changed
}

/// Whether the RAM byte `sym` cannot be read again from item `from` on before it is written (or the routine
/// returns): follows both sides of every branch and skip, through statement ends (a value held in a temporary may be
/// reused across one, see `pass_load_reuse`). A call, raw assembly, anything it cannot follow, or a long search counts
/// as a read.
fn byte_dead_paths(items: &[Item], from: usize, sym: &str, env: &Env) -> bool {
    let label_at = |target: &str| items.iter().position(|x| matches!(x, Item::Label(l) if l == target));
    let mut work = vec![from];
    let mut seen = HashSet::default();
    let mut budget = 3000usize;
    while let Some(mut k) = work.pop() {
        if !seen.insert(k) {
            continue;
        }
        let start = k;
        loop {
            if budget == 0 {
                return false;
            }
            budget -= 1;
            let Some(it) = items.get(k) else { return false };
            match it {
                // A protected region's markers: the instructions inside are inspected like any other.
                Item::Comment(_) | Item::Fence | Item::Keep(_) => {}
                // A label already reached: that path was (or is being) searched (an unconditional jump back to a loop top).
                Item::Label(_) => {
                    if k != start && !seen.insert(k) {
                        break;
                    }
                }
                Item::Br(cc, target) => {
                    let Some(p) = label_at(target) else { return false };
                    if *cc == Cc::Always {
                        k = p;
                        continue;
                    }
                    work.push(p);
                }
                Item::Ins(t) => {
                    if matches!(parse(t), Some((m, _)) if m == "return" || m == "retlw" || m == "retfie") {
                        // (a routine's result is read by its caller)
                        if split_off(sym).is_none_or(|(n, _)| env.results.contains(n)) {
                            return false;
                        }
                        break;
                    }
                    // An unconditional jump written as an instruction (inside a protected region) goes to its label like `Br`.
                    if let Some((m, o)) = parse(t)
                        && matches!(m.as_str(), "bra" | "goto")
                        && o.len() == 1
                    {
                        let Some(p) = label_at(o[0].trim()) else { return false };
                        k = p;
                        continue;
                    }
                    // A skip instruction names one register and does not write a RAM byte other than `decfsz` / `incfsz`' own: `effect` does not describe
                    // them on every core (nor the bit test of STATUS), so a skip is judged by its operand alone.
                    let skip_op = parse(t)
                        .filter(|(m, _)| matches!(m.as_str(), "btfsc" | "btfss" | "decfsz" | "incfsz" | "dcfsnz" | "infsnz"))
                        .map(|(_, o)| o);
                    if let Some(o) = &skip_op
                        && o.first().is_none_or(|o0| same_byte(env, o0.trim(), sym))
                    {
                        return false;
                    }
                    let Some(e) = (if skip_op.is_some() { Some(Eff::default()) } else { effect(t) }) else { return false };
                    if e.rmem.iter().any(|m| same_byte(env, m, sym)) {
                        return false;
                    }
                    let written = e.wmem.iter().any(|m| matches!(m, Mem::Sym(x) if same_byte(env, x, sym)));
                    if is_skip(t) {
                        let mut n = k + 1;
                        while matches!(items.get(n), Some(Item::Comment(_) | Item::Fence)) {
                            n += 1;
                        }
                        if !matches!(items.get(n), Some(Item::Ins(_) | Item::Br(..))) {
                            return false;
                        }
                        work.push(n + 1);
                    } else if written {
                        break;
                    }
                }
                // A call cannot read a temporary of the routine that makes it (temporaries are never address-taken, and a callee's own are written
                // before they are read): the search goes on past it.
                Item::Call(_) if is_temp(sym) => {}
                // A skip over a branch: both the branch target and the item after the branch are followed.
                Item::SkipBr(ins, target) => {
                    let Some((m, o)) = parse(ins) else { return false };
                    if matches!(m.as_str(), "btfsc" | "btfss") && o.len() == 2 {
                        if same_byte(env, o[0].trim(), sym) {
                            return false;
                        }
                    } else {
                        let Some(e) = effect(ins) else { return false };
                        if e.rmem.iter().any(|m| same_byte(env, m, sym))
                            || e.wmem.iter().any(|m| matches!(m, Mem::Sym(x) if same_byte(env, x, sym)))
                        {
                            return false;
                        }
                    }
                    let Some(p) = label_at(target) else { return false };
                    work.push(p);
                }
                _ => return false,
            }
            k += 1;
        }
    }
    true
}

/// The RAM byte a pure store writes: `clrf X`, `setf X`, `movwf X` or `movff s, X` (the instruction does not read `X`).
fn pure_store_target<T: Text + ?Sized>(t: &T, env: &Env) -> Option<String> {
    let (m, o) = parse(t)?;
    let d = match (m.as_str(), o.len()) {
        ("clrf" | "setf" | "movwf", 1..=2) => o[0].trim(),
        ("movff", 2) if !same_byte(env, o[0].trim(), o[1].trim()) => o[1].trim(),
        _ => return None,
    };
    (env.is_plain(d) && scratch(d).is_none()).then(|| d.to_string())
}

/// A store to compiler-placed RAM that the same straight run stores to again before anything can read the byte
/// (`clrf R+1` from widening `Result = ADRESL`, then `movff ADRESH, R+1`): the first store is deleted. The run ends at
/// a branch, a skip, a call, raw assembly or anything the pass does not understand, which keep the store; an
/// indirect read or write keeps it too (it could reach the byte). An interrupt handler that reads the variable in
/// between would have seen the first value: that ordering is not one the program relies on (see the module notes).
fn pass_overwritten_store(items: &mut Vec<Item>, env: &Env) -> bool {
    let keep = protected(items);
    let mut dead = vec![false; items.len()];
    for i in 0..items.len() {
        if keep[i] {
            continue;
        }
        let Item::Ins(t) = &items[i] else { continue };
        // A start-up clear spells its byte as an absolute address; with no handler to see it, it is the variable's own byte.
        let abs = |t: &str| -> Option<String> {
            let (m, o) = parse(t)?;
            (env.zero_abs && m == "clrf" && !o.is_empty()).then(|| abs_var(env, o[0])).flatten()
        };
        let Some(sym) = pure_store_target(t, env).or_else(|| abs(t)) else { continue };
        let Some(e0) = effect(t) else { continue };
        // The store's own read must have no side effect: `movff SSP1BUF, X` reads a FIFO and `movff POSTINC0, X` steps FSR0.
        if !e0.rmem.iter().all(|m| env.is_plain(m)) {
            continue;
        }
        if e0.flags_w != 0 && flags_live(items, i, e0.flags_w) {
            continue;
        }
        let mut over = false;
        for (k, it) in items.iter().enumerate().skip(i + 1) {
            match it {
                Item::Comment(_) | Item::Fence | Item::Label(_) => {}
                Item::Ins(u) => {
                    if keep[k] {
                        break;
                    }
                    // Another start-up clear is a write to its own byte: past it, or the same byte cleared twice.
                    if let Some(other) = abs(u) {
                        if same_byte(env, &other, &sym) {
                            over = true;
                            break;
                        }
                        continue;
                    }
                    let Some(e) = effect(u) else { break };
                    // A read the address lookup cannot place (`X+1+1`, an absolute address) may be the byte itself.
                    let may_read = |m: &String| {
                        is_indirect(m)
                            || same_byte(env, m, &sym)
                            || (env.addr(m).is_none() && (m.contains('+') || m.starts_with(|c: char| c.is_ascii_digit())))
                    };
                    if is_skip(u) || e.wmem.contains(&Mem::Unknown) || e.rmem.iter().any(may_read) {
                        break;
                    }
                    if pure_store_target(u, env).is_some_and(|d| same_byte(env, &d, &sym)) {
                        over = true;
                        break;
                    }
                    if e.wmem.iter().any(|m| matches!(m, Mem::Sym(x) if same_byte(env, x, &sym))) {
                        break;
                    }
                }
                _ => break,
            }
        }
        dead[i] = over;
    }
    let changed = dead.iter().any(|&d| d);
    if changed {
        let mut k = 0;
        items.retain(|_| {
            k += 1;
            !dead[k - 1]
        });
    }
    changed
}

/// `movf X, w` + `movwf T` (or `movff X, T`), a few instructions that set up an index in `WREG` / an FSR, then
/// `movff T, <indirect>`: the value is staged in `T` only because `WREG` is needed for the index. When nothing in
/// between writes `X` or touches `T`, the flags the `movf` sets are dead, the first instruction after it overwrites
/// `WREG`, and `T` is not read again before it is written, the store reads `X` itself (2 words, or 4 for `movff`).
fn pass_stage_store(items: &mut Vec<Item>, env: &Env) -> bool {
    let mut keep = protected(items);
    let mut changed = false;
    let mut i = 0;
    while i + 2 < items.len() {
        let ins = |k: usize| -> Option<(String, Vec<String>)> {
            match items.get(k) {
                Some(Item::Ins(t)) if !keep[k] => parse(t).map(|(m, o)| (m.to_string(), o.iter().map(|x| x.trim().to_string()).collect())),
                _ => None,
            }
        };
        // The staging: (source, temporary, items it takes).
        let stage = match (ins(i), ins(i + 1)) {
            (Some((m1, o1)), Some((m2, o2))) if m1 == "movf" && o1.len() >= 2 && o1[1] == "w" && m2 == "movwf" && !o2.is_empty() => {
                Some((o1[0].clone(), o2[0].clone(), 2))
            }
            (Some((m1, o1)), _) if m1 == "movff" && o1.len() == 2 => Some((o1[0].clone(), o1[1].clone(), 1)),
            _ => None,
        };
        let Some((x, t, used)) = stage else {
            i += 1;
            continue;
        };
        // `TABLAT` too: reading it has no side effect, and only a table read (which ends the window) changes it.
        let source_ok = env.is_plain(&x) || x.eq_ignore_ascii_case("TABLAT");
        if !source_ok || !env.is_plain(&t) || scratch(&t).is_some() || same_byte(env, &x, &t) {
            i += 1;
            continue;
        }
        // The window: straight-line instructions up to the store.
        let mut j = i + used;
        let mut found = None;
        let mut first = true;
        while j < items.len() && j < i + used + 8 {
            let Some((m, o)) = ins(j) else { break };
            let Item::Ins(text) = &items[j] else { break };
            if m == "movff" && o.len() == 2 && same_byte(env, &o[0], &t) && is_indirect(&o[1]) {
                found = Some((j, o[1].clone()));
                break;
            }
            let Some(e) = effect(text) else { break };
            // A scratch byte's writes are tracked locations (`writes`), not untracked memory (`wmem`).
            let x_scratch_written = scratch(&x).is_some_and(|k| e.writes.contains(&Loc::S(k)));
            if is_skip(text)
                || x_scratch_written
                || e.rmem.iter().any(|r| same_byte(env, r, &t))
                || e.wmem
                    .iter()
                    .any(|w| matches!(w, Mem::Unknown) || matches!(w, Mem::Sym(s) if same_byte(env, s, &t) || same_byte(env, s, &x)))
            {
                break;
            }
            if first && used == 2 && !(e.writes.contains(&Loc::W) && !e.reads.contains(&Loc::W)) {
                break;
            }
            first = false;
            j += 1;
        }
        let Some((j, dst)) = found else {
            i += 1;
            continue;
        };
        if j == i + used || (used == 2 && flags_live(items, i, Z | N)) || !byte_dead_paths(items, j + 1, &t, env) {
            i += 1;
            continue;
        }
        items[j] = Item::Ins(Ins::new(format!("movff {x}, {dst}")));
        items.drain(i..i + used);
        keep = protected(items);
        changed = true;
    }
    changed
}

/// Three-variable rotate, PIC18 (`t = a + b: a = b: b = t`, the Fibonacci step): the sum is built a byte at a time in
/// `t`, then `b` is copied to `a` and `t` to `b`. Each byte is done in one go instead, `movf a,w; addwfc b,w; movff b,a;
/// movwf b`: neither `movff` nor `movwf` touches the carry, `a` and `b` are not read again by a later byte, and `t` is
/// not needed (nothing else names it). A four-byte step is 20 words, not 28.
fn pass_rotate3(items: &mut Vec<Item>, env: &Env) -> bool {
    if core16() || env.keep_writes {
        return false;
    }
    let keep = protected(items);
    let sym = |n: &str, o: u32| if o == 0 { n.to_string() } else { format!("{n}+{o}") };
    // `op, c` operand lists of the instruction at `k`: (mnemonic, operands without the access bit).
    let get = |k: usize| -> Option<(String, Vec<String>)> {
        let Some(Item::Ins(t)) = items.get(k) else { return None };
        if keep[k] {
            return None;
        }
        let (m, o) = parse(t)?;
        if m != "movff" && o.last()? != &"c" {
            return None;
        }
        Some((m.to_string(), o[..o.len() - usize::from(m != "movff")].iter().map(|x| x.to_string()).collect()))
    };
    let byte = |s: &str| -> Option<(String, u32)> {
        let (n, o) = split_off(s)?;
        (env.is_plain(s) && scratch(s).is_none()).then(|| (n.to_string(), o))
    };
    let mut i = 0;
    while i < items.len() {
        // The n-th instruction from `i`, looking past statement fences.
        let at = |n: usize| -> usize {
            let mut left = n;
            let mut j = i;
            loop {
                if !matches!(items.get(j), Some(Item::Fence)) {
                    if left == 0 {
                        return j;
                    }
                    left -= 1;
                }
                j += 1;
            }
        };
        // Every rotation starts with `movf x, w`: nothing to build anywhere else.
        let j = at(0);
        if !matches!(items.get(j), Some(Item::Ins(t)) if !keep[j] && split_mn(t).is_some_and(|(m, _)| m.eq_ignore_ascii_case("movf"))) {
            i += 1;
            continue;
        }
        for w in [4u32, 3, 2] {
            let w_us = w as usize;
            type Byte = Option<(String, u32)>;
            let (mut x, mut y, mut t): (Byte, Byte, Byte) = (None, None, None);
            let mut ok = true;
            for k in 0..w_us {
                let (Some((m1, o1)), Some((m2, o2)), Some((m3, o3))) = (get(at(3 * k)), get(at(3 * k + 1)), get(at(3 * k + 2))) else {
                    ok = false;
                    break;
                };
                let add = if k == 0 { "addwf" } else { "addwfc" };
                if m1 != "movf"
                    || o1.len() != 2
                    || o1[1] != "w"
                    || m2 != add
                    || o2.len() != 2
                    || o2[1] != "w"
                    || m3 != "movwf"
                    || o3.len() != 1
                {
                    ok = false;
                    break;
                }
                let (Some(a), Some(b), Some(c)) = (byte(&o1[0]), byte(&o2[0]), byte(&o3[0])) else {
                    ok = false;
                    break;
                };
                for (slot, v) in [(&mut x, a), (&mut y, b), (&mut t, c)] {
                    match slot {
                        None => *slot = Some(v),
                        Some(f) if f.0 == v.0 && f.1 + k as u32 == v.1 => {}
                        _ => ok = false,
                    }
                }
                if !ok {
                    break;
                }
            }
            let (Some(x), Some(y), Some(t)) = (x, y, t) else { continue };
            if !ok || x.0 == y.0 || x.0 == t.0 || y.0 == t.0 {
                continue;
            }
            // `movff s+k, d+k` for all k, with `{s, d} = {x, y}`, then `movff t+k, s+k`.
            let first = match get(at(3 * w_us)) {
                Some((m, o)) if m == "movff" && o.len() == 2 => (byte(&o[0]), byte(&o[1])),
                _ => continue,
            };
            let (Some(s), Some(d)) = first else { continue };
            if !((s == x && d == y) || (s == y && d == x)) {
                continue;
            }
            let mut good = true;
            for k in 0..w_us {
                let want1 = format!("{}, {}", sym(&s.0, s.1 + k as u32), sym(&d.0, d.1 + k as u32));
                let want2 = format!("{}, {}", sym(&t.0, t.1 + k as u32), sym(&s.0, s.1 + k as u32));
                for (n, want) in [(3 * w_us + k, &want1), (4 * w_us + k, &want2)] {
                    match get(at(n)) {
                        Some((m, o)) if m == "movff" && o.join(", ") == *want => {}
                        _ => good = false,
                    }
                }
            }
            if !good || env.shared.contains(&x.0) || env.shared.contains(&y.0) || env.shared.contains(&t.0) {
                continue;
            }
            // `t` is named nowhere else: 2w mentions here, no address taken.
            let mentions = items
                .iter()
                .map(|it| match it {
                    Item::Ins(s) | Item::Raw(s) => s.as_str(),
                    Item::Label(s) | Item::Call(s) | Item::Br(_, s) | Item::Comment(s) => s.as_str(),
                    Item::SkipBr(a, _) => a.as_str(),
                    _ => "",
                })
                .map(|s| s.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_')).filter(|id| *id == t.0).count())
                .sum::<usize>();
            let skip_mentions: usize = items
                .iter()
                .map(|it| {
                    if let Item::SkipBr(_, b) = it {
                        b.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_')).filter(|id| *id == t.0).count()
                    } else {
                        0
                    }
                })
                .sum();
            if mentions + skip_mentions != 2 * w_us || addr_taken(items, env).contains(&t.0) {
                continue;
            }
            let mut out = Vec::new();
            for k in 0..w {
                let (xs, ss) = (sym(&d.0, d.1 + k), sym(&s.0, s.1 + k));
                out.push(Item::Ins(Ins::new(format!("movf {xs}, w, c"))));
                out.push(Item::Ins(Ins::new(format!("{} {ss}, w, c", if k == 0 { "addwf" } else { "addwfc" }))));
                out.push(Item::Ins(Ins::new(format!("movff {ss}, {xs}"))));
                out.push(Item::Ins(Ins::new(format!("movwf {ss}, c"))));
            }
            let end = at(5 * w_us - 1) + 1;
            let fence = matches!(items.get(end), Some(Item::Fence));
            items.splice(i..end + fence as usize, out.into_iter().chain(fence.then_some(Item::Fence)));
            return true;
        }
        i += 1;
    }
    false
}

/// Interleave the PIC16 Fibonacci copies byte by byte. Keep the sum in T and
/// reload it last, preserving the final WREG and flags as well as all three objects.
fn pass_rotate3_16(items: &mut Vec<Item>, env: &Env) -> bool {
    if env.keep_writes {
        return false;
    }
    let keep = protected(items);
    let taken = addr_taken(items, env);
    let sym = |s: &str, k: usize| if k == 0 { s.to_string() } else { format!("{s}+{k}") };
    for i in 0..items.len() {
        if items[..i]
            .iter()
            .rev()
            .find(|it| !matches!(it, Item::Fence | Item::Comment(_)))
            .is_some_and(|it| matches!(it, Item::Ins(s) if is_skip(s)))
        {
            continue;
        }
        for w in [4usize, 2] {
            let at: Vec<usize> = (i..items.len()).filter(|&j| !matches!(items[j], Item::Fence)).take(8 * w).collect();
            if at.len() != 8 * w || at.iter().any(|&j| keep[j]) {
                continue;
            }
            let get = |n: usize| match &items[at[n]] {
                Item::Ins(s) => Some(s.as_str()),
                _ => None,
            };
            let Some((m, o)) = get(0).and_then(parse) else { continue };
            if m != "movf" || o.len() != 2 || o[1] != "w" {
                continue;
            }
            let a = o[0];
            let Some((m, o)) = get(1).and_then(parse) else { continue };
            if m != "movwf" || o.len() != 1 {
                continue;
            }
            let t = o[0];
            let Some((m, o)) = get(2 * w).and_then(parse) else { continue };
            if m != "movf" || o.len() != 2 || o[1] != "w" {
                continue;
            }
            let b = o[0];
            // Require whole named objects, disjoint storage, and one bank. No bank
            // selections, labels, calls, skips or opaque instructions may intervene.
            let names = [a, b, t];
            if names.iter().any(|s| split_off(s).is_none_or(|(_, off)| off != 0) || !env.plain.contains_key(*s)) {
                continue;
            }
            let ranges: Vec<_> = names.iter().map(|s| env.plain[*s]).collect();
            if ranges.iter().any(|&(addr, size)| size < w as u32 || (addr >> 7 != (addr + w as u32 - 1) >> 7)) {
                continue;
            }
            if (0..3).any(|x| (x + 1..3).any(|y| ranges[x].0 < ranges[y].0 + w as u32 && ranges[y].0 < ranges[x].0 + w as u32)) {
                continue;
            }
            let bank = ranges.iter().find(|&&(addr, _)| addr & 0x7f < 0x70).map(|&(addr, _)| addr >> 7);
            if ranges.iter().any(|&(addr, _)| addr & 0x7f < 0x70 && Some(addr >> 7) != bank) {
                continue;
            }
            if env
                .shared
                .iter()
                .chain(taken.iter())
                .any(|s| env.plain.get(s).is_some_and(|&(addr, size)| ranges.iter().any(|&(r, _)| addr < r + w as u32 && r < addr + size)))
            {
                continue;
            }
            let mut expected = Vec::new();
            for k in 0..w {
                expected.extend([format!("movf {}, w", sym(a, k)), format!("movwf {}", sym(t, k))]);
            }
            for k in 0..w {
                expected
                    .extend([format!("movf {}, w", sym(b, k)), format!("{} {}, f", if k == 0 { "addwf" } else { "addwfc" }, sym(t, k))]);
            }
            for (s, d) in [(b, a), (t, b)] {
                for k in 0..w {
                    expected.extend([format!("movf {}, w", sym(s, k)), format!("movwf {}", sym(d, k))]);
                }
            }
            if expected.iter().enumerate().any(|(n, s)| get(n) != Some(s.as_str())) {
                continue;
            }
            let mut out = Vec::new();
            for k in 0..w {
                for s in [
                    format!("movf {}, w", sym(a, k)),
                    format!("{} {}, w", if k == 0 { "addwf" } else { "addwfc" }, sym(b, k)),
                    format!("movwf {}", sym(t, k)),
                    format!("movf {}, w", sym(b, k)),
                    format!("movwf {}", sym(a, k)),
                    format!("movf {}, w", sym(t, k)),
                    format!("movwf {}", sym(b, k)),
                ] {
                    out.push(Item::Ins(Ins::new(s)));
                }
            }
            items.splice(i..at[8 * w - 1] + 1, out);
            return true;
        }
    }
    false
}

/// One array element already copied into a byte of compiler RAM: `arr(idx + add)` is in `holder`.
struct Held {
    arr: String,
    idx: String,
    add: String,
    holder: String,
}

/// FSR0 is not used again before it is reloaded or the run ends (no pass keeps FSR0 across a label, call or jump).
fn fsr0_dead_after(items: &[Item], from: usize) -> bool {
    for it in &items[from + 1..] {
        match it {
            Item::Comment(_) | Item::Fence => {}
            Item::Br(cc, _) if *cc != Cc::Always => {}
            Item::Ins(t) => {
                let low = t.trim().to_ascii_lowercase();
                if low.starts_with("lfsr 0") {
                    return true;
                }
                if low.contains("plusw0")
                    || low.contains("indf0")
                    || low.contains("inc0")
                    || low.contains("dec0")
                    || low.contains("fsr0")
                    || low.starts_with("addfsr 0")
                    || low.starts_with("subfsr 0")
                    || parse(t).is_none()
                {
                    return false;
                }
            }
            _ => return true,
        }
    }
    true
}

/// `movf i, w; [addlw k]; lfsr 0, A; movf PLUSW0, w; movwf h` reads `A(i+k)` into `h`. When an earlier load of the same
/// element went into a byte `r` that has not been written since (nor `i`, nor `A` through any store), the four or five
/// instructions become `movf r, w` (the bubble-sort swap rereads `data(j)` and `data(j+1)` it compared a moment before).
/// The `lfsr` goes too when FSR0 is not used before its next load. Any indirect store, label, call or unknown
/// instruction forgets what is held.
fn pass_load_reuse(items: &mut Vec<Item>, env: &Env) -> bool {
    let keep = protected(items);
    let n = items.len();
    let mut held: Vec<Held> = Vec::new();
    let mut out: Vec<Item> = Vec::with_capacity(n);
    let mut changed = false;
    let same = |a: &str, b: &str| a == b || env.addr(a).is_some_and(|x| env.addr(b) == Some(x));
    let ins_at = |i: usize| -> Option<(String, Vec<String>)> {
        match items.get(i) {
            Some(Item::Ins(t)) if !keep[i] => parse(t).map(|(m, o)| (m.to_string(), o.iter().map(|x| x.trim().to_string()).collect())),
            _ => None,
        }
    };
    let mut i = 0;
    while i < n {
        if keep[i] {
            held.clear();
        }
        // Try to match a group starting here.
        let g = (|| {
            let (m0, o0) = ins_at(i)?;
            if m0 != "movf"
                || o0.len() != 3
                || !matches!(o0[1].as_str(), "w" | "0")
                || o0[2] != "c"
                || !env.is_plain(&o0[0])
                || scratch(&o0[0]).is_some()
            {
                return None;
            }
            let mut j = i + 1;
            let mut add = String::new();
            if let Some((m, o)) = ins_at(j)
                && m == "addlw"
                && o.len() == 1
            {
                add = o[0].clone();
                j += 1;
            }
            let (ml, ol) = ins_at(j)?;
            if ml != "lfsr" || ol.len() != 2 || ol[0] != "0" {
                return None;
            }
            let arr = ol[1].clone();
            let lf = j;
            let (mr, or) = ins_at(j + 1)?;
            if mr != "movf" || or.len() != 3 || !or[0].eq_ignore_ascii_case("PLUSW0") || !matches!(or[1].as_str(), "w" | "0") {
                return None;
            }
            let rd = j + 1;
            let h = match ins_at(j + 2) {
                Some((mw, ow)) if mw == "movwf" && ow.len() == 2 && ow[1] == "c" && env.is_plain(&ow[0]) && scratch(&ow[0]).is_none() => {
                    Some(ow[0].clone())
                }
                _ => None,
            };
            Some((o0[0].clone(), add, arr, lf, rd, h))
        })();
        if let Some((idx, add, arr, lf, rd, h)) = g {
            let hit = held.iter().find(|e| e.arr == arr && e.add == add && same(&e.idx, &idx)).map(|e| e.holder.clone());
            let flags_ok = add.is_empty() || !flags_live(items, rd, C | OV);
            if let (Some(r), true) = (hit, flags_ok) {
                // Replace the load; keep the `lfsr` unless FSR0 is dead after it.
                out.push(Item::Ins(Ins::new(format!("movf {r}, w, c"))));
                if !fsr0_dead_after(items, rd) {
                    out.push(items[lf].clone());
                }
                changed = true;
                i = rd + 1;
                // The `movwf h` that follows is processed as an ordinary instruction (it records h too).
                if let Some(h) = &h {
                    held.retain(|e| !same(&e.holder, h) && !same(&e.idx, h));
                    if !same(&r, h) {
                        held.push(Held { arr, idx, add, holder: h.clone() });
                    }
                    out.push(items[i].clone());
                    i += 1;
                }
                continue;
            }
            // No earlier copy: copy the group through and remember the new one.
            out.extend_from_slice(&items[i..rd + 1 + usize::from(h.is_some())]);
            if let Some(h) = h {
                held.retain(|e| !same(&e.holder, &h) && !same(&e.idx, &h));
                held.push(Held { arr, idx, add, holder: h });
                i = rd + 2;
            } else {
                i = rd + 1;
            }
            continue;
        }
        // An ordinary item.
        match &items[i] {
            Item::Comment(_) | Item::Fence => {}
            Item::Br(cc, _) if *cc != Cc::Always => {}
            Item::Ins(t) => match effect(t) {
                None => held.clear(),
                Some(e) => {
                    if e.wmem.contains(&Mem::Unknown) {
                        held.clear();
                    }
                    held.retain(|h| {
                        !e.wmem.iter().any(|m| matches!(m, Mem::Sym(x) if may_alias(env, x, &h.holder) || may_alias(env, x, &h.idx) || may_share_object(env, &h.arr, x)))
                    });
                }
            },
            _ => held.clear(),
        }
        out.push(items[i].clone());
        i += 1;
    }
    if changed {
        *items = out;
    }
    changed
}

/// A wide sum built in `__A`: `movff X0, __A0 ...` then `movf Y0, w ; addwf __A0, f ; movf Y1, w ; addwfc __A1, f ...`.
/// Returns the byte count and the symbols it reads, when `items[i..]` starts one.
fn sum_group(items: &[Item], i: usize, keep: &[bool]) -> Option<(usize, Vec<String>)> {
    let ins = |k: usize| -> Option<(String, Vec<String>)> {
        match items.get(k) {
            Some(Item::Ins(t)) if !keep[k] => parse(t).map(|(m, o)| (m.to_string(), o.iter().map(|x| x.trim().to_string()).collect())),
            _ => None,
        }
    };
    let mut n = 0;
    while n < 4 {
        match ins(i + n) {
            Some((m, o)) if m == "movff" && o.len() == 2 && scratch(&o[1]) == Some(n as u8) && scratch(&o[0]).is_none() => n += 1,
            _ => break,
        }
    }
    if n < 2 {
        return None;
    }
    let mut syms = Vec::new();
    for k in 0..n {
        syms.push(ins(i + k)?.1[0].clone());
    }
    for k in 0..n {
        let (m, o) = ins(i + n + 2 * k)?;
        if m != "movf" || o.len() != 3 || !matches!(o[1].as_str(), "w" | "0") || scratch(&o[0]).is_some() {
            return None;
        }
        syms.push(o[0].clone());
        let (m, o) = ins(i + n + 2 * k + 1)?;
        let want = if k == 0 { "addwf" } else { "addwfc" };
        if m != want || o.len() != 3 || scratch(&o[0]) != Some(k as u8) || o[1] != "f" {
            return None;
        }
    }
    Some((n, syms))
}

/// A wide sum built in `__A` again while `__A` still holds it: `if acc >= r + b then acc = acc - (r + b)`. Nothing
/// between the two copies may write `__A`'s bytes or either operand, and no label may let another path in. The later
/// copy goes when `WREG` and the flags are dead after it (it leaves the sum in `__A`, which is all the rest reads).
fn pass_sum_share(items: &mut Vec<Item>, env: &Env) -> bool {
    let keep = protected(items);
    let mut dead = vec![false; items.len()];
    let mut i = 0;
    while i < items.len() {
        let Some((n, syms)) = sum_group(items, i, &keep) else {
            i += 1;
            continue;
        };
        let len = 3 * n;
        let mut k = i;
        let mut found = false;
        while k > 0 && i - k < 80 {
            k -= 1;
            // An earlier copy ending at `k`, identical text.
            if k + 1 >= len
                && (0..len).all(|j| matches!((&items[k + 1 - len + j], &items[i + j]), (Item::Ins(a), Item::Ins(b)) if a == b))
                && !dead[k + 1 - len]
                && sum_group(items, k + 1 - len, &keep).is_some()
            {
                found = true;
                break;
            }
            if keep[k] {
                break;
            }
            match &items[k] {
                Item::Comment(_) => {}
                Item::Br(cc, _) if *cc != Cc::Always => {}
                Item::Ins(t) => {
                    let Some(e) = effect(t) else { break };
                    let hits = |name: &str| {
                        e.wmem.iter().any(|m| matches!(m, Mem::Unknown) || matches!(m, Mem::Sym(x) if same_byte(env, x, name)))
                            || scratch(name).is_some_and(|s| e.writes.contains(&Loc::S(s)))
                    };
                    if syms.iter().any(|s| hits(s))
                        || (0..n).any(|b| {
                            e.writes.contains(&Loc::S(b as u8))
                                || e.wmem.iter().any(|m| matches!(m, Mem::Sym(x) if same_byte(env, x, &format!("__A{b}"))))
                        })
                    {
                        break;
                    }
                }
                _ => break,
            }
        }
        if found && w_and_flags_dead(items, i + len, 2) {
            for d in dead.iter_mut().skip(i).take(len) {
                *d = true;
            }
            i += len;
        } else {
            i += 1;
        }
    }
    let changed = dead.iter().any(|&d| d);
    if changed {
        let mut k = 0;
        items.retain(|_| {
            k += 1;
            !dead[k - 1]
        });
    }
    changed
}

/// Instructions that leave `WREG` alone.
fn keeps_w<T: Text + ?Sized>(t: &T) -> bool {
    let Some((mn, ops)) = parse(t) else { return false };
    match mn.as_str() {
        "nop" | "movlb" | "movwf" | "movff" | "clrf" | "setf" | "bsf" | "bcf" | "btg" | "btfss" | "btfsc" | "tblrd*" | "tblrd*+"
        | "tblrd*-" | "tblrd+*" | "lfsr" | "bra" | "bz" | "bnz" | "bc" | "bnc" | "bn" | "bnn" | "bov" | "bnov" => true,
        // Byte instructions that put their result back in the file register.
        "incf" | "decf" | "comf" | "swapf" | "rlcf" | "rrcf" | "rlncf" | "rrncf" | "addwf" | "addwfc" | "subwf" | "subwfb" | "andwf"
        | "iorwf" | "xorwf" | "movf" | "decfsz" | "incfsz" | "infsnz" | "dcfsnz" => ops.get(1).is_some_and(|d| matches!(*d, "f" | "1")),
        _ => false,
    }
}

/// A routine that takes its argument in `WREG` starts with `movwf P` (marked by a `warg` comment).
/// When `P` is read once, by `movf P,w`, and `WREG` is certainly unchanged until then, both go:
/// the argument is used straight from `WREG`. When `P` is never read the store goes.
fn pass_warg(items: &mut Vec<Item>) -> bool {
    let keep = protected(items);
    for c in 0..items.len() {
        let Item::Comment(mark) = &items[c] else { continue };
        if !(mark == "warg" || mark.starts_with("warg ")) {
            continue;
        }
        // The marker names the parameter (`warg P`); a bare `warg` (unit tests) accepts the first store.
        let named = mark["warg".len()..].trim().to_string();
        let Some(m) = (c + 1..items.len().min(c + 4)).find(|&k| matches!(&items[k], Item::Ins(t) if t.trim_start().starts_with("movwf ")))
        else {
            continue;
        };
        if (c + 1..m).any(|k| !matches!(&items[k], Item::Ins(t) if t.trim_start().starts_with("movlb "))) || keep[m] {
            continue;
        }
        let Item::Ins(store) = &items[m] else { continue };
        let Some((_, ops)) = parse(store) else { continue };
        let sym = ops[0].to_string();
        if !named.is_empty() && sym != named {
            continue;
        }
        let mentions = |t: &str| t.split(|ch: char| !(ch.is_ascii_alphanumeric() || ch == '_')).any(|tok| tok == sym);
        let mut others = Vec::new();
        let mut opaque = false;
        for (k, it) in items.iter().enumerate() {
            match it {
                Item::Ins(t) if k != m && mentions(t) => others.push(k),
                Item::Raw(t) if mentions(t) => opaque = true,
                _ => {}
            }
        }
        if opaque {
            continue;
        }
        let mut gone = vec![m];
        if let [r] = others[..] {
            let Item::Ins(rd) = &items[r] else { continue };
            let reads_w = parse(rd).is_some_and(|(mn, o)| mn == "movf" && o.len() >= 2 && o[0] == sym && matches!(o[1], "w" | "0"));
            if !reads_w || r < m || keep[r] || flags_live_in_routine(items, r, Z | N) {
                continue;
            }
            // Every instruction between keeps W, and the only ways in are from inside.
            let mut labels: Vec<&str> = Vec::new();
            let mut ok = true;
            for it in &items[m + 1..r] {
                match it {
                    Item::Comment(_) | Item::Fence => {}
                    Item::Label(l) => labels.push(l),
                    Item::Ins(t) => ok &= keeps_w(t),
                    Item::Br(..) => {}
                    _ => ok = false,
                }
            }
            if !ok {
                continue;
            }
            for (k, it) in items.iter().enumerate() {
                match it {
                    Item::Br(_, t) | Item::Call(t) if labels.contains(&t.as_str()) && !(m < k && k < r) => ok = false,
                    Item::Ins(t) | Item::Raw(t)
                        if labels.iter().any(|l| t.split(|ch: char| !(ch.is_ascii_alphanumeric() || ch == '_')).any(|tok| tok == *l)) =>
                    {
                        ok = false
                    }
                    _ => {}
                }
            }
            // Branches inside the stretch may only go to labels inside it (or to `r` itself).
            for it in &items[m + 1..r] {
                if let Item::Br(_, t) = it
                    && !labels.contains(&t.as_str())
                {
                    ok = false;
                }
            }
            if !ok {
                continue;
            }
            gone.push(r);
        } else if !others.is_empty() {
            continue;
        }
        gone.push(c);
        let mut k = 0;
        items.retain(|_| {
            k += 1;
            !gone.contains(&(k - 1))
        });
        return true;
    }
    false
}

/// Replaces a read of a scratch register by a read of the byte it was just copied from.
fn pass_forward(items: &mut [Item], env: &Env) -> bool {
    let mut changed = false;
    let keep = protected(items);
    for j in 0..items.len() {
        if keep[j] {
            continue;
        }
        let Item::Ins(t) = &items[j] else { continue };
        let Some((mn, ops)) = parse(t) else { continue };
        // The forms that only read a file register: (operand to replace, needs the access bit).
        let (idx, needs_access) = match mn.as_str() {
            "movff" if ops.len() == 2 => (0, false),
            "movf" | "addwf" | "addwfc" | "subwf" | "subwfb" | "subfwb" | "andwf" | "iorwf" | "xorwf"
                if ops.len() == 3 && dest(ops[1]).is_some_and(|d| matches!(d, Dest::W)) && ops[2].eq_ignore_ascii_case("c") =>
            {
                (0, true)
            }
            _ => continue,
        };
        let Some(Loc::S(r)) = loc(ops[idx]) else { continue };
        // Find the `movff s, __R` that supplied it.
        let mut src: Option<String> = None;
        let mut k = j;
        'back: while k > 0 {
            k -= 1;
            match &items[k] {
                Item::Comment(_) => {}
                Item::Ins(u) => {
                    let Some(e) = effect(u) else { break };
                    if keep[k] {
                        break;
                    }
                    if e.writes.contains(&Loc::S(r)) {
                        if let Some((m, o)) = parse(u)
                            && m == "movff"
                            && o.len() == 2
                            && loc(o[1]) == Some(Loc::S(r))
                            && match loc(o[0]) {
                                // Another scratch register is in the Access Bank and tracked.
                                Some(Loc::S(q)) => q != r,
                                Some(Loc::W) => false,
                                None => env.is_plain(o[0]) && (!needs_access || env.is_access(o[0])),
                            }
                        {
                            // The source must not change between the copy and the read.
                            let s = o[0].to_string();
                            let sloc = loc(&s);
                            let clobbered = items[k + 1..j].iter().any(|it| match it {
                                Item::Ins(v) => effect(v).is_none_or(|ev| {
                                    sloc.is_some_and(|l| ev.writes.contains(&l))
                                        || ev.wmem.iter().any(|m| match m {
                                            Mem::Unknown => true,
                                            Mem::Sym(w) => may_alias(env, w, &s),
                                        })
                                }),
                                Item::Comment(_) => false,
                                _ => true,
                            });
                            if !clobbered {
                                src = Some(s);
                            }
                        }
                        break 'back;
                    }
                }
                _ => break,
            }
        }
        let Some(s) = src else { continue };
        let mut new_ops: Vec<String> = ops.iter().map(|o| o.to_string()).collect();
        new_ops[idx] = s;
        items[j] = Item::Ins(Ins::new(format!("{mn} {}", new_ops.join(", "))));
        changed = true;
    }
    changed
}

/// Result forwarding, the other direction: `movff P, __R` followed (with nothing else touching `__R`) by
/// `movff __R, v` writes `v` from `P` directly, when `__R` is not read again. The write of `v` moves up past the
/// instructions in between, which is only done when none of them reads or writes `v`; an indirect access cannot
/// reach a compiler-placed variable by another name, so it does not count as one.
fn pass_retarget(items: &mut Vec<Item>, env: &Env) -> bool {
    let keep = protected(items);
    let mut dead = vec![false; items.len()];
    for j in 0..items.len() {
        if keep[j] || dead[j] {
            continue;
        }
        let Item::Ins(t) = &items[j] else { continue };
        let Some((mn, ops)) = parse(t) else { continue };
        if mn != "movff" || ops.len() != 2 {
            continue;
        }
        let Some(Loc::S(r)) = loc(ops[0]) else { continue };
        if loc(ops[1]).is_some() || is_indirect(ops[1]) || !env.is_plain(ops[1]) {
            continue;
        }
        let dst = ops[1].to_string();
        let Some(da) = env.addr(&dst) else { continue };
        let same = |m: &str| env.addr(m).is_none_or(|a| a == da) && !is_indirect(m);
        let mut producer = None;
        let mut k = j;
        while k > 0 {
            k -= 1;
            if dead[k] {
                continue;
            }
            match &items[k] {
                Item::Comment(_) => {}
                Item::Ins(u) => {
                    let Some(e) = effect(u) else { break };
                    if keep[k] || e.reads.contains(&Loc::S(r)) {
                        break;
                    }
                    if e.writes.contains(&Loc::S(r)) {
                        if let Some((m, o)) = parse(u)
                            && m == "movff"
                            && o.len() == 2
                            && loc(o[1]) == Some(Loc::S(r))
                        {
                            producer = Some(k);
                        }
                        break;
                    }
                    let touches = e.rmem.iter().any(|m| same(m))
                        || e.wmem.iter().any(|m| match m {
                            Mem::Unknown => false,
                            Mem::Sym(m) => same(m),
                        });
                    if touches {
                        break;
                    }
                }
                _ => break,
            }
        }
        let Some(k) = producer else { continue };
        if matches!(loc_live(items, j, Loc::S(r), env), Live::Live) {
            continue;
        }
        let Item::Ins(u) = &items[k] else { continue };
        let (_, o) = parse(u).unwrap();
        items[k] = Item::Ins(Ins::new(format!("movff {}, {}", o[0], dst)));
        dead[j] = true;
    }
    let changed = dead.iter().any(|&d| d);
    if changed {
        let mut k = 0;
        items.retain(|_| {
            k += 1;
            !dead[k - 1]
        });
    }
    changed
}

fn is_skip<T: Text + ?Sized>(t: &T) -> bool {
    // Only the mnemonic is needed (`protected` asks this of every item, in nearly every pass).
    split_mn(t).is_some_and(|(m, _)| {
        ["btfsc", "btfss", "decfsz", "dcfsnz", "incfsz", "infsnz", "tstfsz", "cpfseq", "cpfsgt", "cpfslt"]
            .iter()
            .any(|k| m.eq_ignore_ascii_case(k))
    })
}

/// The items no pass may delete, rewrite or rely on: those inside `Keep` regions, and the item
/// right after a skip instruction (it runs only on one path).
fn protected(items: &[Item]) -> Vec<bool> {
    let mut inside = false;
    let mut after_skip = false;
    items
        .iter()
        .map(|it| match it {
            Item::Keep(on) => {
                inside = *on;
                after_skip = false;
                true
            }
            Item::Comment(_) => inside,
            _ => {
                let r = inside || after_skip;
                after_skip = matches!(it, Item::Ins(t) if is_skip(t));
                r
            }
        })
        .collect()
}

/// Runs the pass to a fixed point.
/// The width in bytes of a divide helper called as `__divN` / `__sdivN`.
fn div_helper_width(name: &str) -> Option<u8> {
    let r = name.strip_prefix("__")?;
    let d = r.strip_prefix("sdiv").or_else(|| r.strip_prefix("divk")).or_else(|| r.strip_prefix("div"))?;
    d.parse::<u8>().ok().filter(|n| (1..=4).contains(n))
}

/// The run of instructions right before the call at `c` that load the operands `__A`/`__B` (and nothing else), as
/// `(index of first item, the instructions)`. `None` when the run does not set every operand byte, reads a scratch
/// register or `WREG` before writing it, touches memory it does not own, or reads anything that is not a plain variable.
fn div_prep(items: &[Item], c: usize, n: u8, bn: u8, env: &Env) -> Option<(usize, Vec<String>, Vec<String>)> {
    let mut start = c;
    let mut j = c;
    while j > 0 {
        j -= 1;
        match &items[j] {
            Item::Comment(_) => {}
            Item::Ins(t) => {
                let e = effect(t)?;
                let ok = e.wmem.is_empty()
                    && e.writes.iter().all(|l| matches!(l, Loc::W) || matches!(l, Loc::S(i) if *i < 8))
                    && e.rmem.iter().all(|m| env.is_plain(m));
                if !ok {
                    break;
                }
                start = j;
            }
            _ => break,
        }
    }
    let mut text = Vec::new();
    let mut reads = Vec::new();
    let mut set = [false; 8];
    let mut w_set = false;
    for it in &items[start..c] {
        let Item::Ins(t) = it else { continue };
        let e = effect(t)?;
        if e.reads.iter().any(|l| matches!(l, Loc::S(_))) || (e.reads.contains(&Loc::W) && !w_set) {
            return None;
        }
        for l in &e.writes {
            match l {
                Loc::W => w_set = true,
                Loc::S(i) => set[*i as usize] = true,
            }
        }
        reads.extend(e.rmem);
        text.push(t.to_string());
    }
    let (n, bn) = (n as usize, bn as usize);
    ((0..n).all(|i| set[i]) && (0..bn).all(|i| set[4 + i])).then_some((start, text, reads))
}

/// `q = x / y` followed by `r = x Mod y` (or the other way round) on the same operands: the helper leaves the
/// quotient in `__A` and the remainder in `__C`, so the second call and its copies of the operands are dropped.
/// Only between two calls with the same helper, the same operand loading, and nothing in between but stores of the
/// result into variables the operands do not live in (none of them touching a scratch register, so the first
/// result is still in `__A` and `__C`). A `Mod` first copies `__C` over `__A` and so ends the chain.
fn pass_div_share(items: &mut Vec<Item>, env: &Env) -> bool {
    let keep = protected(items);
    let calls: Vec<usize> = (0..items.len()).filter(|&i| matches!(&items[i], Item::Call(n) if div_helper_width(n).is_some())).collect();
    if calls.len() < 2 {
        return false;
    }
    let taken = addr_taken(items, env);
    let mut dead = vec![false; items.len()];
    for w in calls.windows(2) {
        let (c1, c2) = (w[0], w[1]);
        let (Item::Call(n1), Item::Call(n2)) = (&items[c1], &items[c2]) else { continue };
        if n1 != n2 || keep[c1..=c2].iter().any(|&k| k) {
            continue;
        }
        let n = div_helper_width(n1).unwrap_or(0);
        // `__divk4` takes a one-byte divisor in `__B0`.
        let bn = if n1.starts_with("__divk") { 1 } else { n };
        let (Some((_, t1, _)), Some((s2, t2, r2))) = (div_prep(items, c1, n, bn, env), div_prep(items, c2, n, bn, env)) else { continue };
        if t1 != t2 || s2 <= c1 {
            continue;
        }
        let bases: Vec<&str> = r2.iter().filter_map(|m| split_off(m).map(|(b, _)| b)).collect();
        let clean = items[c1 + 1..s2].iter().all(|it| match it {
            Item::Comment(_) | Item::Fence => true,
            Item::Ins(t) => effect(t).is_some_and(|e| {
                // A store through an FSR reaches an operand only when the program takes that variable's address.
                let absolute = parse(t).is_some_and(|(mm, o)| {
                    !mm.ends_with("lw") && mm != "lfsr" && mm != "movlb" && o.iter().take(2).any(|x| x.starts_with("0x"))
                });
                !absolute
                    && !e.writes.iter().any(|l| matches!(l, Loc::S(_)))
                    && e.wmem.iter().all(|m| match m {
                        Mem::Sym(s) => split_off(s).is_some() && !bases.iter().any(|b| may_share_object(env, b, s)),
                        Mem::Unknown => !bases.iter().any(|b| taken.contains(*b)),
                    })
            }),
            _ => false,
        });
        if !clean {
            continue;
        }
        for d in dead.iter_mut().take(c2 + 1).skip(s2) {
            *d = true;
        }
    }
    if !dead.iter().any(|&d| d) {
        return false;
    }
    let mut i = 0;
    items.retain(|_| {
        i += 1;
        !dead[i - 1]
    });
    true
}

fn kind(t: &str) -> Option<&str> {
    t.split_whitespace().next()
}

/// For an image that ends below 64 KB every code or table address has a zero upper byte, so setting `TBLPTRU` (or a
/// pointer's third byte) from `highword(sym)` is a clear, and the carry into it after an indexed table address
/// cannot happen. `movlw highword(S); movwf X; movlw 0; addwfc X, f` becomes `clrf X` and `movlw highword(S);
/// movwf X` becomes `clrf X`. The clear stays, because a flash write elsewhere may have left `TBLPTRU` non-zero.
/// `clrf` sets Z and leaves W alone, so the rewrite needs the next instruction to be one that neither reads Z nor
/// W. The code replaced left zero in W, and the passes before this one may count on it further on (`pass_wreg` drops a
/// second `movlw 0`), so a `movlw 0` stays unless W is plainly overwritten before anything could read it.
pub fn narrow_highword(items: Vec<Item>) -> Vec<Item> {
    let neutral = |it: Option<&Item>| match it {
        Some(Item::Ins(t)) => {
            let t = t.trim_start().to_ascii_lowercase();
            let m = t.split_whitespace().next().unwrap_or("");
            m == "tblrd*+" || m == "clrf" || m == "movlw" || m == "movff" || (m == "movf" && t.contains(", w"))
        }
        _ => false,
    };
    let mut out: Vec<Item> = Vec::with_capacity(items.len());
    let mut i = 0;
    while i < items.len() {
        if let Item::Ins(a) = &items[i]
            && kind(a) == Some("movlw")
            && a.contains("highword(")
            && let Some(Item::Ins(b)) = items.get(i + 1)
            && kind(b) == Some("movwf")
        {
            let x = b.trim_start()["movwf".len()..].trim().to_string(); // "X, c"
            let name = x.split(',').next().unwrap_or("").trim().to_string();
            let carry = matches!((items.get(i + 2), items.get(i + 3)), (Some(Item::Ins(c)), Some(Item::Ins(d)))
                if c.trim() == "movlw 0" && d.trim().replace("  ", " ") == format!("addwfc {name}, f, c"));
            let n = if carry { 4 } else { 2 };
            if neutral(items.get(i + n)) {
                out.push(Item::Ins(Ins::new(format!("clrf {x}"))));
                if !w_overwritten(&items[i + n..]) {
                    out.push(Item::Ins(Ins::new("movlw 0".into())));
                }
                i += n;
                continue;
            }
        }
        out.push(items[i].clone());
        i += 1;
    }
    out
}

/// Whether the straight run `items` writes W before reading it, or ends the program. A statement end does not count:
/// `pass_wreg` carries what W holds across it. Nor can a label, branch or call be followed.
pub(crate) fn w_overwritten(items: &[Item]) -> bool {
    for it in items {
        match it {
            Item::Comment(_) | Item::Fence => {}
            Item::Ins(t) => match effect(t) {
                Some(e) if e.reads.contains(&Loc::W) => return false,
                Some(e) if e.writes.contains(&Loc::W) => return true,
                Some(_) => {}
                None => return false,
            },
            _ => return false,
        }
    }
    true
}

/// Runs one pass of a fixed-point loop, unless it already reported no change on exactly the items it would see now:
/// a pass is a function of the items (and the `Env`), so it would report no change again. `ver` counts the changes
/// made so far; `settled[k]` is the count at which the `k`-th pass of the round last found nothing to do.
macro_rules! run_pass {
    ($changed:ident, $ver:ident, $settled:ident, $slot:ident, $e:expr) => {{
        let k = $slot;
        $slot = k + 1;
        if $settled[k] != $ver {
            if $e {
                $ver += 1;
                $changed = true;
            } else {
                $settled[k] = $ver;
            }
        }
    }};
}

pub fn optimise(mut items: Vec<Item>, env: &Env) -> Vec<Item> {
    let mut prologues = true;
    let mut ver: u64 = 0;
    let mut settled = [u64::MAX; 64];
    for _ in 0..12 {
        let mut changed = false;
        let mut slot = 0;
        run_pass!(changed, ver, settled, slot, pass_div_share(&mut items, env));
        run_pass!(changed, ver, settled, slot, pass_unused_labels(&mut items));
        run_pass!(changed, ver, settled, slot, pass_tail_call(&mut items));
        run_pass!(changed, ver, settled, slot, pass_unreachable(&mut items));
        run_pass!(changed, ver, settled, slot, pass_halt_loop(&mut items));
        run_pass!(changed, ver, settled, slot, pass_hoist_movlb(&mut items));
        run_pass!(changed, ver, settled, slot, pass_redundant_movlb(&mut items));
        run_pass!(changed, ver, settled, slot, pass_redundant_movlb_flow(&mut items));
        run_pass!(changed, ver, settled, slot, pass_load_reuse(&mut items, env));
        run_pass!(changed, ver, settled, slot, pass_redundant_lfsr(&mut items));
        run_pass!(changed, ver, settled, slot, pass_lfsr_flow(&mut items));
        run_pass!(changed, ver, settled, slot, pass_copy_back(&mut items, env, false));
        run_pass!(changed, ver, settled, slot, pass_overwritten_store(&mut items, env));
        run_pass!(changed, ver, settled, slot, pass_stage_store(&mut items, env));
        run_pass!(changed, ver, settled, slot, pass_sum_share(&mut items, env));
        run_pass!(changed, ver, settled, slot, pass_known_sfr_bits(&mut items, env));
        run_pass!(changed, ver, settled, slot, pass_warg(&mut items));
        run_pass!(changed, ver, settled, slot, pass_bit_branch(&mut items));
        run_pass!(changed, ver, settled, slot, pass_bool_thread(&mut items, env));
        run_pass!(changed, ver, settled, slot, pass_flag_branch(&mut items, env));
        run_pass!(changed, ver, settled, slot, pass_bool_nonzero(&mut items));
        run_pass!(changed, ver, settled, slot, pass_movff_reload(&mut items, env));
        run_pass!(changed, ver, settled, slot, pass_jump_thread(&mut items));
        run_pass!(changed, ver, settled, slot, pass_skip_over_branch(&mut items));
        run_pass!(changed, ver, settled, slot, pass_branch_to_next(&mut items));
        run_pass!(changed, ver, settled, slot, pass_branch_over_branch(&mut items));
        run_pass!(changed, ver, settled, slot, pass_xorlw_zero(&mut items));
        run_pass!(changed, ver, settled, slot, pass_xor_chain(&mut items, env));
        run_pass!(changed, ver, settled, slot, pass_repeat_test(&mut items, env));
        run_pass!(changed, ver, settled, slot, pass_incdec_test(&mut items));
        run_pass!(changed, ver, settled, slot, pass_incdec_w(&mut items, env));
        run_pass!(changed, ver, settled, slot, pass_small(&mut items, env));
        run_pass!(changed, ver, settled, slot, forms::pass_forms(&mut items, env));
        run_pass!(changed, ver, settled, slot, runs::pass_runs(&mut items, env));
        run_pass!(changed, ver, settled, slot, pass_dead_loads(&mut items, env));
        run_pass!(changed, ver, settled, slot, pass_branch_to_return(&mut items));
        run_pass!(changed, ver, settled, slot, pass_shared_compare(&mut items, env));
        run_pass!(changed, ver, settled, slot, pass_cpfs_held(&mut items, env));
        run_pass!(changed, ver, settled, slot, pass_same_load(&mut items, env));
        run_pass!(changed, ver, settled, slot, pass_forward_unary(&mut items, env));
        run_pass!(changed, ver, settled, slot, pass_forward(&mut items, env));
        run_pass!(changed, ver, settled, slot, pass_zero_load(&mut items));
        run_pass!(changed, ver, settled, slot, pass_retarget(&mut items, env));
        run_pass!(changed, ver, settled, slot, pointers::pass_store_through(&mut items, env));
        run_pass!(changed, ver, settled, slot, pass_fold_postinc(&mut items));
        run_pass!(changed, ver, settled, slot, pass_postinc_operand(&mut items, env));
        run_pass!(changed, ver, settled, slot, pass_mask_fold(&mut items, env));
        run_pass!(changed, ver, settled, slot, pass_retarget_build(&mut items, env));
        run_pass!(changed, ver, settled, slot, pass_copy_prop(&mut items, env));
        run_pass!(changed, ver, settled, slot, pass_wreg(&mut items, env));
        run_pass!(changed, ver, settled, slot, pass_dead_stores(&mut items, env));
        run_pass!(changed, ver, settled, slot, pass_rotate3(&mut items, env));
        if !env.keep_writes {
            run_pass!(changed, ver, settled, slot, pass_write_only(&mut items, env));
        }
        // Every pass of the round has its own slot (read here: the last count is otherwise unused).
        let _ = slot;
        if !changed {
            if !prologues {
                break;
            }
            prologues = false;
            // Once everything else has settled: one bank selection per routine, and shared tails.
            let a = pass_bank_prologue(&mut items);
            let c = runs::pass_choice(&mut items) | runs::pass_one_label(&mut items);
            let b = pass_tail_merge(&mut items, env);
            if !a && !b && !c {
                break;
            }
            ver += 1;
        }
    }
    // Once the FSR0 accesses have their final form, so that their steps can be counted.
    pass_fsr_step(&mut items, env);
    // Bank selections at routine entries, once nothing else adds or moves one.
    pass_entry_bank(&mut items, env);
    // Last of all: the dead-store passes above take `WREG` to be dead at a `return`, so they must not run
    // after this one, which makes the result in `WREG` something callers depend on.
    pass_w_return(&mut items, env);
    // The copies that are redundant only by address, now that nothing follows values by name any more.
    while pass_copy_back(&mut items, env, true) {}
    items.retain(|it| !matches!(it, Item::Comment(t) if t == "warg" || t.starts_with("warg ")));
    items
}

/// Copy removal can leave a bank selection immediately superseded by another.
/// These selections have no file access between them and cannot affect flags or W.
fn pass_empty_banks16(items: &mut Vec<Item>) -> bool {
    let keep = protected(items);
    let mut pending = None;
    let mut gone = vec![false; items.len()];
    for (i, it) in items.iter().enumerate() {
        match it {
            Item::Comment(_) | Item::Fence => {}
            Item::Ins(t) if !keep[i] && parse(t).is_some_and(|(m, _)| m == "movlb") => {
                if let Some(p) = pending {
                    gone[p] = true;
                }
                pending = Some(i);
            }
            _ => pending = None,
        }
    }
    let changed = gone.iter().any(|&g| g);
    let mut i = 0;
    items.retain(|_| {
        let keep = !gone[i];
        i += 1;
        keep
    });
    changed
}

/// [`optimise`] for the enhanced mid-range core: the passes that do not depend on PIC18 instructions. The bank
/// clean-up has its own pass (`codegen16::banks`), and there is no `movff` to forward or argument in WREG.
pub fn optimise16(mut items: Vec<Item>, env: &Env) -> Vec<Item> {
    // Cleared on the way out even if a pass panics.
    struct Reset;
    impl Drop for Reset {
        fn drop(&mut self) {
            CORE16.with(|c| c.set(false));
        }
    }
    CORE16.with(|c| c.set(true));
    let _reset = Reset;
    let mut ver: u64 = 0;
    let mut settled = [u64::MAX; 64];
    for _ in 0..8 {
        let mut changed = false;
        let mut slot = 0;
        run_pass!(changed, ver, settled, slot, pass_unused_labels(&mut items));
        run_pass!(changed, ver, settled, slot, pass_tail_call(&mut items));
        run_pass!(changed, ver, settled, slot, pass_unreachable(&mut items));
        run_pass!(changed, ver, settled, slot, pass_halt_loop(&mut items));
        run_pass!(changed, ver, settled, slot, pass_jump_thread(&mut items));
        run_pass!(changed, ver, settled, slot, pass_branch_to_next(&mut items));
        run_pass!(changed, ver, settled, slot, pass_skipbr_over_branch(&mut items));
        run_pass!(changed, ver, settled, slot, pass_branch_over_branch(&mut items));
        run_pass!(changed, ver, settled, slot, pass_xorlw_zero(&mut items));
        run_pass!(changed, ver, settled, slot, pass_movwf_retest16(&mut items, env));
        run_pass!(changed, ver, settled, slot, pass_xor_chain16(&mut items, env));
        run_pass!(changed, ver, settled, slot, pass_repeat_test(&mut items, env));
        run_pass!(changed, ver, settled, slot, pass_small(&mut items, env));
        run_pass!(changed, ver, settled, slot, forms::pass_forms(&mut items, env));
        run_pass!(changed, ver, settled, slot, runs::pass_runs(&mut items, env));
        run_pass!(changed, ver, settled, slot, pass_dead_loads(&mut items, env));
        run_pass!(changed, ver, settled, slot, pass_branch_to_return(&mut items));
        run_pass!(changed, ver, settled, slot, pass_copy_back16(&mut items, env, false));
        run_pass!(changed, ver, settled, slot, pass_forward16(&mut items, env));
        run_pass!(changed, ver, settled, slot, pass_copy_prop(&mut items, env));
        run_pass!(changed, ver, settled, slot, pass_dead_temp_stores(&mut items, env));
        run_pass!(changed, ver, settled, slot, pass_result_retarget16(&mut items, env));
        run_pass!(changed, ver, settled, slot, pass_retarget16(&mut items, env));
        run_pass!(changed, ver, settled, slot, pass_rotate3_16(&mut items, env));
        run_pass!(changed, ver, settled, slot, pass_wreg(&mut items, env));
        run_pass!(changed, ver, settled, slot, pass_dead_stores(&mut items, env));
        run_pass!(changed, ver, settled, slot, pass_empty_banks16(&mut items));
        if !env.keep_writes {
            run_pass!(changed, ver, settled, slot, pass_write_only(&mut items, env));
        }
        // Every pass of the round has its own slot (read here: the last count is otherwise unused).
        let _ = slot;
        if !changed {
            break;
        }
    }
    let chosen = runs::pass_choice(&mut items) | runs::pass_one_label(&mut items);
    if pass_tail_merge(&mut items, env) || chosen {
        pass_branch_to_next(&mut items);
        pass_unused_labels(&mut items);
    }
    // Last, as it makes the result in `WREG` something callers depend on.
    runs::pass_w_return16(&mut items, env);
    // No pass that follows names comes after this one.
    while pass_copy_back16(&mut items, env, true) {
        pass_dead_loads(&mut items, env);
    }
    items
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::asm::Cc;

    #[test]
    fn contains_ci_is_a_lower_case_contains() {
        let texts = [
            "",
            "f",
            "movwf FSR0L, c",
            "MOVFF PCLATH, x",
            "lfsr 1, buf",
            "addwf PCL, f, c",
            "movf POSTINC0, w",
            "pc",
            "ffsr",
            "xFsR",
            "inc0inc1",
            "decf DEC2x",
        ];
        for t in texts {
            for n in ["fsr", "pcl", "inc0", "dec0", "inc1", "dec1", "inc2", "dec2", "f", "pc"] {
                assert_eq!(contains_ci(t, n), t.to_ascii_lowercase().contains(n), "{t:?} {n:?}");
            }
        }
    }

    #[test]
    fn kept_splits_answer_as_the_text_does() {
        let lines = [
            "movwf X, c",
            "  movf  A , w , c ",
            "nop",
            "return",
            "LABEL:",
            "; comment",
            "",
            "   ",
            "MOVWF X, c",
            "db 1, 2, 3, 4, 5",
            "movff a,b",
            "bsf\tPORTA, 1, c",
            "movlw 'é'",
            "addwf PCL, f",
            "movlw  ,",
            "lfsr 1, buf+3",
        ];
        for l in lines {
            let i = Ins::from(l);
            assert_eq!(split_mn(&i), split_mn_text(l), "{l:?}");
            let (a, b) = (parse(&i), parse_text(l));
            assert_eq!(a.as_ref().map(|(m, o)| (m.clone(), o.to_vec())), b.as_ref().map(|(m, o)| (m.clone(), o.to_vec())), "{l:?}");
            assert_eq!(is_skip(&i), is_skip(l), "{l:?}");
        }
    }

    fn env() -> Env {
        let mut plain = HashMap::default();
        plain.insert("__A0".to_string(), (0x00, 4));
        plain.insert("__B0".to_string(), (0x04, 4));
        plain.insert("__C0".to_string(), (0x08, 4));
        plain.insert("__D0".to_string(), (0x0C, 4));
        plain.insert("X".to_string(), (0x10, 2));
        plain.insert("Y".to_string(), (0x12, 2));
        plain.insert("Z".to_string(), (0x14, 2));
        Env {
            plain,
            access: (0x00, 0x60),
            access_sfr: (0x60, 0x100),
            keep_writes: false,
            reg_calls: vec!["REG".into()],
            byte_results: vec![],
            shared: Default::default(),
            zero_abs: false,
            speed: false,
            closed_entries: None,
            volatile: Default::default(),
            held: Default::default(),
            results: Default::default(),
        }
    }

    fn ins(t: &str) -> Item {
        Item::Ins(Ins::new(t.to_string()))
    }

    #[test]
    fn pic16_rotate_interleaves_copies_and_rejects_unsafe_storage() {
        let mut e = env();
        for (name, addr) in [("A", 0x20), ("B", 0x24), ("T", 0x28)] {
            e.plain.insert(name.into(), (addr, 4));
        }
        let sym = |s: &str, k| if k == 0 { s.to_string() } else { format!("{s}+{k}") };
        let mut v = Vec::new();
        for k in 0..4 {
            v.extend([ins(&format!("movf {}, w", sym("A", k))), ins(&format!("movwf {}", sym("T", k)))]);
        }
        for k in 0..4 {
            v.extend([
                ins(&format!("movf {}, w", sym("B", k))),
                ins(&format!("{} {}, f", if k == 0 { "addwf" } else { "addwfc" }, sym("T", k))),
            ]);
        }
        for (s, d) in [("B", "A"), ("T", "B")] {
            v.push(Item::Fence);
            for k in 0..4 {
                v.extend([ins(&format!("movf {}, w", sym(s, k))), ins(&format!("movwf {}", sym(d, k)))]);
            }
        }
        let mut out = v.clone();
        assert!(pass_rotate3_16(&mut out, &e));
        assert_eq!(out.len(), 28);
        assert!(matches!(out.last(), Some(Item::Ins(s)) if s == "movwf B+3"));
        for mode in ["bank", "overlap", "shared_alias", "taken_alias", "kept", "label", "skip", "protected"] {
            let mut guarded = env();
            guarded.plain = e.plain.clone();
            let mut e = guarded;
            let mut out = v.clone();
            match mode {
                "bank" => {
                    e.plain.insert("B".into(), (0xa4, 4));
                }
                "overlap" => {
                    e.plain.insert("T".into(), (0x22, 4));
                }
                "shared_alias" | "taken_alias" => {
                    e.plain.insert("ALIAS".into(), (0x25, 1));
                    if mode == "shared_alias" {
                        e.shared.insert("ALIAS".into());
                    } else {
                        out.push(ins("movlw low ALIAS"));
                    }
                }
                "kept" => e.keep_writes = true,
                "label" => out.insert(4, Item::Label("entry".into())),
                "skip" => {
                    out.insert(0, Item::Fence);
                    out.insert(0, ins("btfsc STATUS, 0"));
                }
                "protected" => out.insert(0, Item::Keep(true)),
                _ => unreachable!(),
            }
            let before = out.clone();
            assert!(!pass_rotate3_16(&mut out, &e), "{mode}");
            assert_eq!(format!("{out:?}"), format!("{before:?}"), "{mode}");
        }
    }

    /// Runs with some other code reading every test variable, so stores to them stay.
    fn run(src: &[Item]) -> Vec<String> {
        let mut all = vec![Item::Raw("lfsr 0, X+Y+R".into())];
        all.extend_from_slice(src);
        run_alone(&all).split_off(1)
    }

    fn run_alone(src: &[Item]) -> Vec<String> {
        optimise(src.to_vec(), &env())
            .iter()
            .map(|i| match i {
                Item::Ins(t) => t.to_string(),
                Item::Label(l) => format!("{l}:"),
                Item::Br(cc, l) => format!("br{cc:?} {l}"),
                Item::Fence => "--".into(),
                _ => "?".into(),
            })
            .collect()
    }

    #[test]
    fn sum_still_in_scratch_is_not_built_again() {
        let mut v = Vec::new();
        let sum = |v: &mut Vec<Item>| {
            for k in 0..4 {
                v.push(ins(&format!("movff X+{k}, __A{k}")));
            }
            for k in 0..4 {
                v.push(ins(&format!("movf Y+{k}, w, c")));
                v.push(ins(&format!("{} __A{k}, f, c", if k == 0 { "addwf" } else { "addwfc" })));
            }
        };
        sum(&mut v);
        v.push(ins("movf __A0, w, c"));
        v.push(ins("subwf __D0, f, c"));
        v.push(Item::Br(Cc::Nc, "L1".into()));
        sum(&mut v);
        v.push(ins("movf __A0, w, c"));
        v.push(ins("subwf X, f, c"));
        let out = run(&v);
        assert_eq!(out.iter().filter(|l| l.starts_with("movff X")).count(), 4);
        // A write to an operand in between keeps the second sum.
        let mut w = Vec::new();
        sum(&mut w);
        w.push(ins("incf X, f, c"));
        sum(&mut w);
        w.push(ins("movf __A0, w, c"));
        w.push(ins("subwf X, f, c"));
        assert_eq!(run(&w).iter().filter(|l| l.starts_with("movff X")).count(), 8);
    }

    #[test]
    fn branch_to_next_is_removed() {
        let r = run(&[Item::Br(Cc::Always, "L".into()), Item::Label("L".into())]);
        assert_eq!(r, vec!["L:"]);
        let r = run(&[Item::Br(Cc::Z, "L".into()), ins("nop"), Item::Label("L".into())]);
        assert_eq!(r.len(), 3);
    }

    #[test]
    fn zero_test_after_logic_is_removed() {
        let r = run(&[ins("andlw 0x80"), ins("xorlw 0x00"), Item::Br(Cc::Z, "L".into())]);
        assert_eq!(r, vec!["andlw 0x80", "brZ L"]);
        // `movlw` sets no flags, so the test stays.
        let r = run(&[ins("movlw 0x80"), ins("xorlw 0x00"), Item::Br(Cc::Z, "L".into())]);
        assert_eq!(r.len(), 3);
    }

    #[test]
    fn retarget_build_into_a_banked_byte_needs_the_bank_selected() {
        let mut e = env();
        e.plain.insert("W".into(), (0x120, 2));
        // BSR selects bank 1 all along: `movwf W, b` replaces the store and the two-word copy.
        let mut v = vec![ins("movlb 1"), ins("movwf __A0, c"), ins("movff __A0, W"), Item::Fence];
        assert!(pass_retarget_build(&mut v, &e));
        assert!(matches!(&v[1], Item::Ins(t) if t == "movwf W, b"), "{v:?}");
        assert_eq!(v.len(), 3);
        // The bank is not known at the start of the code: nothing changes.
        let mut v = vec![ins("movwf __A0, c"), ins("movff __A0, W"), Item::Fence];
        assert!(!pass_retarget_build(&mut v, &e));
        // Another bank selected in between: nothing changes.
        let mut v = vec![ins("movlb 1"), ins("movwf __A0, c"), ins("movlb 2"), ins("movff __A0, W"), Item::Fence];
        assert!(!pass_retarget_build(&mut v, &e));
    }

    #[test]
    fn retarget_build_stores_once_into_a_volatile_byte() {
        let mut e = env();
        e.volatile.insert("V".into(), (0x130, 2));
        let mut v = vec![ins("movlb 1"), ins("movwf __A0, c"), ins("movff __A0, V"), Item::Fence];
        assert!(pass_retarget_build(&mut v, &e));
        assert!(matches!(&v[1], Item::Ins(t) if t == "movwf V, b"), "{v:?}");
        // The value is also read before the copy: the volatile byte would be read, so it stays a copy.
        let mut v = vec![ins("movlb 1"), ins("movwf __A0, c"), ins("addwf __A0, f, c"), ins("movff __A0, V"), Item::Fence];
        assert!(!pass_retarget_build(&mut v, &e));
    }

    #[test]
    fn retarget_build_accepts_equivalent_scratch_spellings() {
        let mut v = vec![ins("movwf __A0+1, c"), ins("movff __A1, X"), Item::Fence];
        assert!(pass_retarget_build(&mut v, &env()));
        assert!(matches!(&v[0], Item::Ins(t) if t == "movwf X, c"));
        assert_eq!(v.len(), 2);
    }

    #[test]
    fn result_build_moves_to_saved_copy_before_overlaid_frame_write() {
        let mut e = env();
        e.plain.insert("F__RESULT".into(), (0x20, 2));
        e.plain.insert("G__LOCAL".into(), (0x20, 2));
        let original = vec![
            ins("movff __A0, F__RESULT"),
            Item::Fence,
            ins("movff F__RESULT, X"),
            Item::Fence,
            ins("clrf G__LOCAL, c"),
            ins("movf X, w, c"),
        ];
        let mut v = original.clone();
        assert!(pass_retarget_build(&mut v, &e));
        assert!(matches!(&v[0], Item::Ins(t) if t == "movff __A0, X"));
        assert_eq!(v.len(), original.len() - 1);
        // Reading the overlapping frame byte before overwriting it keeps the copy.
        let mut v = original.clone();
        v.insert(4, ins("movf G__LOCAL, w, c"));
        assert!(!pass_retarget_build(&mut v, &e));
        // A skipped overwrite and a routine return cannot prove the result dead.
        for barrier in [ins("btfsc Y, 0, c"), ins("return 0")] {
            let mut v = original.clone();
            v.insert(4, barrier);
            assert!(!pass_retarget_build(&mut v, &e));
        }
        // Moving the producer earlier must not overwrite a still-needed destination.
        let mut v = original.clone();
        v.insert(1, ins("movf X, w, c"));
        assert!(!pass_retarget_build(&mut v, &e));
        // An alternate name for the source cannot be silently left unretargeted.
        let mut v = original.clone();
        v.insert(1, ins("incf G__LOCAL, f, c"));
        assert!(!pass_retarget_build(&mut v, &e));
        let mut v = original.clone();
        e.keep_writes = true;
        assert!(!pass_retarget_build(&mut v, &e));
        e.keep_writes = false;
        e.shared.insert("F__RESULT".into());
        let mut v = original;
        assert!(!pass_retarget_build(&mut v, &e));
    }

    #[test]
    fn result_build_proves_all_paths_across_indirect_reads() {
        let mut e = env();
        e.plain.insert("F__RESULT".into(), (0x20, 2));
        e.plain.insert("G__LOCAL".into(), (0x20, 2));
        let prefix = vec![ins("movff __A0, F__RESULT"), ins("movff F__RESULT, X")];
        let tail = vec![
            ins("lfsr 0, Y"),
            ins("movf POSTINC0, w, c"),
            Item::Br(Cc::Z, "other".into()),
            ins("clrf G__LOCAL, c"),
            Item::Br(Cc::Always, "done".into()),
            Item::Label("other".into()),
            ins("movwf G__LOCAL, c"),
            Item::Label("done".into()),
            ins("return 0"),
        ];
        let mut original = prefix;
        original.extend(tail);
        let mut v = original.clone();
        assert!(pass_retarget_build(&mut v, &e));
        assert!(matches!(&v[0], Item::Ins(t) if t == "movff __A0, X"));
        let mut v = original.clone();
        v.splice(2..2, [Item::Label("loop".into()), ins("decfsz __D0, f, c"), Item::Br(Cc::Always, "loop".into())]);
        assert!(pass_retarget_build(&mut v, &e));
        let mut v = original.clone();
        v.splice(
            2..2,
            [Item::Label("loop".into()), ins("decfsz __D0, f, c"), Item::Br(Cc::Always, "loop".into()), ins("movf G__LOCAL, w, c")],
        );
        assert!(!pass_retarget_build(&mut v, &e));
        // An address-taken alias exposes the physical result to indirect reads.
        let mut v = original.clone();
        v.insert(2, ins("lfsr 1, G__LOCAL"));
        assert!(!pass_retarget_build(&mut v, &e));
        // One branch reading, returning or targeting unknown code fails.
        for bad in [
            ins("movf G__LOCAL, w, c"),
            ins("return 0"),
            Item::Br(Cc::Always, "missing".into()),
            ins("movf 0x020, w, c"),
            ins("rcall external"),
        ] {
            let mut v = original.clone();
            v[8] = bad;
            assert!(!pass_retarget_build(&mut v, &e));
        }
        // A skip is safe only if both successors overwrite before reading.
        let mut v = original[..2].to_vec();
        v.extend([ins("btfsc Y, 0, c"), ins("clrf G__LOCAL, c"), ins("clrf G__LOCAL, c")]);
        assert!(pass_retarget_build(&mut v, &e));
        let mut v = original[..2].to_vec();
        v.extend([ins("btfsc Y, 0, c"), ins("clrf G__LOCAL, c"), ins("movf G__LOCAL, w, c")]);
        assert!(!pass_retarget_build(&mut v, &e));
    }

    #[test]
    fn dead_scratch_store_before_overwrite() {
        let r = run(&[ins("movff __C0, __A0"), ins("movff __A1, __A0"), Item::Fence]);
        assert_eq!(r, vec!["--"]);
        // The second store is read: it stays, built in the byte it was copied to (`pass_retarget_build`).
        let r = run(&[ins("movff X, __A0"), ins("movwf __A0, c"), ins("movff __A0, Y"), Item::Fence]);
        assert_eq!(r, vec!["movwf Y, c", "--"]);
    }

    #[test]
    fn reload_after_a_conditional_branch_and_the_write_only_copy_go() {
        let r = run_alone(&[
            ins("movf TABLAT, w, c"),
            ins("movwf X, c"),
            Item::Br(Cc::Z, "L".into()),
            ins("movf X, w, c"),
            Item::Call("f".into()),
            Item::Label("L".into()),
        ]);
        assert_eq!(r.len(), 4, "{r:?}");
    }

    #[test]
    fn a_read_of_another_byte_keeps_the_store() {
        let r = run_alone(&[ins("movwf X+1, c"), ins("movf X, w, c"), ins("addwf Y, f, c")]);
        assert_eq!(r.len(), 3, "{r:?}");
    }

    #[test]
    fn stores_to_user_variables_are_kept() {
        let r = run(&[ins("movff __A0, X"), Item::Fence]);
        assert_eq!(r.len(), 2);
        let r = run(&[ins("movwf X, c"), Item::Fence]);
        assert_eq!(r.len(), 2);
    }

    #[test]
    fn scratch_is_live_across_labels_and_calls() {
        let r = run(&[ins("movff X, __A0"), Item::Label("L".into()), ins("movff __A0, Y")]);
        assert_eq!(r.len(), 3);
        let r = run(&[ins("movff X, __A0"), Item::Call("__mul2".into()), Item::Fence]);
        assert_eq!(r.len(), 3);
        // A routine reads its parameters from memory, so the scratch copy is dead.
        let r = run(&[ins("movff X, __A0"), Item::Call("f".into()), Item::Fence]);
        assert_eq!(r.len(), 2);
        // A register-call routine reads `__A` and `__B`.
        let r = run(&[ins("movff X, __A0"), Item::Call("REG".into()), Item::Fence]);
        assert_eq!(r.len(), 3);
    }

    #[test]
    fn copy_is_forwarded_and_the_copy_dies() {
        let r = run(&[ins("movff X, __A0"), ins("movf __A0, w, c"), ins("movwf Y, c"), Item::Fence]);
        assert_eq!(r, vec!["movf X, w, c", "movwf Y, c", "--"]);
        // The source changes in between: no forwarding.
        let r = run(&[ins("movff X, __A0"), ins("clrf X, c"), ins("movf __A0, w, c"), ins("movwf Y, c"), Item::Fence]);
        assert!(r.contains(&"movf __A0, w, c".to_string()), "{r:?}");
    }

    #[test]
    fn forwarded_scratch_in_a_wide_copy() {
        let r = run(&[
            ins("movff X, __A0"),
            ins("movff X+1, __A0+1"),
            ins("movf __A0, w, c"),
            ins("addwf __A1, w, c"),
            ins("movwf Y, c"),
            Item::Fence,
        ]);
        assert_eq!(r, vec!["movf X, w, c", "addwf X+1, w, c", "movwf Y, c", "--"]);
    }

    #[test]
    fn redundant_wreg_loads() {
        let r = run(&[ins("movlw 0x01"), ins("addwf X, f, c"), ins("movlw 0x01"), ins("addwf Y, f, c")]);
        assert_eq!(r, vec!["movlw 0x01", "addwf X, f, c", "addwf Y, f, c"]);
        // A label forgets W.
        // (The load before the label is dead and goes; the one after it stays.)
        let r = run(&[ins("movlw 0x01"), Item::Label("L".into()), ins("movlw 0x01"), ins("addwf Y, f, c")]);
        assert_eq!(r, vec!["L:", "movlw 0x01", "addwf Y, f, c"]);
        // Writing W in between forgets it.
        let r = run(&[ins("movlw 0x01"), ins("addlw 3"), ins("movlw 0x01"), ins("addwf Y, f, c")]);
        assert_eq!(r.len(), 4);
    }

    #[test]
    fn reload_after_store_needs_dead_flags() {
        // movwf X ; movf X,w : the reload goes when nothing reads Z/N afterwards.
        let r = run(&[ins("movwf X, c"), ins("movf X, w, c"), ins("addwf Y, f, c"), ins("movff X, Y")]);
        assert_eq!(r, vec!["movwf X, c", "addwf Y, f, c", "movff X, Y"]);
        // A branch on Z after it needs the flags of the reload.
        let r = run(&[ins("movwf X, c"), ins("movf X, w, c"), Item::Br(Cc::Z, "L".into())]);
        assert_eq!(r.len(), 3);
    }

    #[test]
    fn indirect_write_forgets_memory_copy() {
        let r = run(&[ins("movwf X, c"), ins("movwf POSTINC0, c"), ins("movf X, w, c"), ins("addwf Y, f, c")]);
        assert_eq!(r.len(), 4);
    }

    #[test]
    fn plusw_access_reads_w() {
        let r = run(&[ins("lfsr 0, A"), ins("movf K, w, c"), ins("movf PLUSW0, w, c"), ins("movwf Y, c")]);
        assert_eq!(r.len(), 4);
        let r = run(&[ins("lfsr 0, A"), ins("movf K, w, c"), ins("movff Y, PLUSW0")]);
        assert_eq!(r.len(), 3);
    }

    #[test]
    fn highword_set_becomes_a_clear() {
        let r = narrow_highword(vec![
            ins("movlw highword(S)"),
            ins("movwf TBLPTRU, c"),
            ins("movlw 0"),
            ins("addwfc TBLPTRU, f, c"),
            ins("tblrd*+"),
        ]);
        assert_eq!(r.len(), 2, "{r:?}");
        let r = narrow_highword(vec![ins("movlw highword(S)"), ins("movwf __A2, c"), ins("clrf __A3, c")]);
        assert!(matches!(&r[0], Item::Ins(t) if t == "clrf __A2, c") && r.len() == 2, "{r:?}");
        // W was zero after the code replaced, and a later instruction reads it
        let r = narrow_highword(vec![
            ins("movlw highword(S)"),
            ins("movwf TBLPTRU, c"),
            ins("movlw 0"),
            ins("addwfc TBLPTRU, f, c"),
            ins("tblrd*+"),
            ins("addwfc X, f, c"),
        ]);
        assert!(matches!(&r[1], Item::Ins(t) if t == "movlw 0") && r.len() == 4, "{r:?}");
        // the next instruction reads W or a flag: left alone
        let r = narrow_highword(vec![ins("movlw highword(S)"), ins("movwf __A2, c"), ins("movwf __A3, c")]);
        assert_eq!(r.len(), 3);
        let r = narrow_highword(vec![ins("movlw highword(S)"), ins("movwf __A2, c"), Item::Br(Cc::Z, "_L9".into())]);
        assert_eq!(r.len(), 3);
    }

    #[test]
    fn second_lfsr_of_the_same_array_goes() {
        let r = run(&[
            ins("lfsr 0, A"),
            ins("movf K, w, c"),
            ins("movf PLUSW0, w, c"),
            ins("movwf Y, c"),
            ins("lfsr 0, A"),
            ins("movf K, w, c"),
            ins("movff Y, PLUSW0"),
        ]);
        assert_eq!(r.iter().filter(|t| t.starts_with("lfsr")).count(), 1);
        // an auto-increment, a different array, or a label forgets the pointer
        let r = run(&[
            ins("lfsr 0, A"),
            ins("movf Y, w, c"),
            ins("movwf POSTINC0, c"),
            ins("lfsr 0, A"),
            ins("movf Y, w, c"),
            ins("movwf INDF0, c"),
        ]);
        assert_eq!(r.iter().filter(|t| t.starts_with("lfsr")).count(), 2);
        let r = run(&[ins("lfsr 0, A"), ins("lfsr 0, B"), ins("lfsr 0, A")]);
        assert_eq!(r.iter().filter(|t| t.starts_with("lfsr")).count(), 3);
        let r = run(&[ins("movf Y, w, c"), Item::Br(Cc::Z, "_L9".into()), ins("lfsr 0, A"), Item::Label("_L9".into()), ins("lfsr 0, A")]);
        assert_eq!(r.iter().filter(|t| t.starts_with("lfsr")).count(), 2);
    }

    #[test]
    fn reload_of_a_scratch_byte_just_stored_from_w_goes() {
        let r = run(&[
            ins("lfsr 0, A"),
            ins("movf K, w, c"),
            ins("movf PLUSW0, w, c"),
            ins("movwf __A0, c"),
            ins("movf __A0, w, c"),
            ins("xorwf Y, f, c"),
        ]);
        assert!(!r.contains(&"movf __A0, w, c".to_string()), "{r:?}");
        // flags read afterwards, W changed, or the scratch byte rewritten: the reload stays
        let r = run(&[
            ins("movf Y, w, c"),
            ins("movwf __A0, c"),
            ins("movf __A0, w, c"),
            Item::Br(Cc::Z, "_L9".into()),
            Item::Label("_L9".into()),
            ins("movwf X, c"),
        ]);
        assert!(r.contains(&"movf __A0, w, c".to_string()), "{r:?}");
        let r = run(&[
            ins("movf Y, w, c"),
            ins("movwf __A0, c"),
            ins("movlw 0x05"),
            ins("addwf X, f, c"),
            ins("movf __A0, w, c"),
            ins("xorwf Y, f, c"),
            ins("movwf X, c"),
        ]);
        assert!(r.contains(&"movf __A0, w, c".to_string()), "{r:?}");
        let r = run(&[
            ins("movf Y, w, c"),
            ins("movwf __A0, c"),
            ins("incf __A0, f, c"),
            ins("movf __A0, w, c"),
            ins("xorwf Y, f, c"),
            ins("movwf X, c"),
        ]);
        assert!(r.contains(&"movf __A0, w, c".to_string()), "{r:?}");
    }

    #[test]
    fn a_copy_then_its_reload_is_a_load_and_a_store() {
        let r = run(&[ins("movff X, Y"), ins("movf Y, w, c"), ins("movwf POSTINC0, c"), ins("movf Y, w, c"), ins("movwf POSTINC0, c")]);
        assert!(!r.iter().any(|t| t.starts_with("movff")), "{r:?}");
        // A special register is not read back: the store to it stays as written.
        let r = run(&[ins("movff X, LATB"), ins("movf LATB, w, c"), ins("movwf POSTINC0, c")]);
        assert!(r.contains(&"movff X, LATB".to_string()), "{r:?}");
    }

    #[test]
    fn copy_back_after_a_store_goes() {
        let r = run(&[ins("movff __A0, X"), ins("movff __A1, X+1"), ins("movff X, __A0"), ins("movff X+1, __A1"), ins("addwf Y, f, c")]);
        assert_eq!(r.iter().filter(|t| t.starts_with("movff")).count(), 2, "{r:?}");
        // either byte written in between, or a label: the copy stays
        let r = run(&[ins("movff __A0, X"), ins("incf __A0, f, c"), ins("movff X, __A0"), ins("movf __A0, w, c"), ins("movwf Y, c")]);
        assert!(r.iter().any(|t| t == "movff X, __A0" || t == "movf X, w, c"), "{r:?}");
        let r = run(&[ins("movff __A0, X"), ins("incf X, f, c"), ins("movff X, __A0"), ins("movf __A0, w, c"), ins("movwf Y, c")]);
        assert!(r.iter().any(|t| t == "movff X, __A0" || t == "movf X, w, c"), "{r:?}");
        let r = run(&[ins("movff __A0, X"), ins("movwf POSTINC0, c"), ins("movff X, __A0"), ins("movf __A0, w, c"), ins("movwf Y, c")]);
        assert!(r.iter().any(|t| t == "movff X, __A0" || t == "movf X, w, c"), "{r:?}");
        let r = run(&[
            ins("movff __A0, X"),
            Item::Br(Cc::Z, "_L9".into()),
            Item::Label("_L9".into()),
            ins("movff X, __A0"),
            ins("movf __A0, w, c"),
            ins("movwf Y, c"),
        ]);
        // `pass_movff_reload` makes the copy back `movf X, w / movwf __A0`; once the branch and label go, `X` is `__A0`.
        assert!(r.iter().any(|t| t == "movff X, __A0" || t == "movf X, w, c" || t == "movwf __A0, c"), "{r:?}");
    }

    #[test]
    fn copy_back_into_scratch_is_not_trusted_past_a_statement_end() {
        let r = run(&[ins("movff __A0, X"), Item::Fence, ins("movff X, __A0"), ins("movf __A0, w, c"), ins("movwf Y, c")]);
        assert!(r.iter().any(|t| t == "movff X, __A0" || t == "movf X, w, c"), "{r:?}");
    }

    fn load(add: &str, h: &str) -> Vec<Item> {
        let mut v = vec![ins("movf X, w, c")];
        if !add.is_empty() {
            v.push(ins(&format!("addlw {add}")));
        }
        v.extend([ins("lfsr 0, A"), ins("movf PLUSW0, w, c"), ins(&format!("movwf {h}, c"))]);
        v
    }

    fn reads(r: &[String]) -> usize {
        r.iter().filter(|t| t.starts_with("movf PLUSW0")).count()
    }

    #[test]
    fn element_already_in_a_temp_is_not_loaded_again() {
        let mut s = load("", "Y");
        s.extend(load("", "Y+1"));
        assert_eq!(reads(&run(&s)), 1);
        let mut s = load("0x01", "Y");
        s.extend(load("0x01", "Y+1"));
        s.push(ins("subwf Y, w, c"));
        assert_eq!(reads(&run(&s)), 1);
        // a different offset is a different element
        let mut s = load("", "Y");
        s.extend(load("0x01", "Y+1"));
        assert_eq!(reads(&run(&s)), 2);
        // holder, index or array written in between: loaded again
        for mid in [
            vec![ins("movwf Y, c")],
            vec![ins("incf X, f, c")],
            vec![ins("movlw 1"), ins("movff Y+1, PLUSW0")],
            vec![ins("lfsr 0, A"), ins("movwf POSTINC0, c")],
        ] {
            let mut s = load("", "Y");
            s.extend(mid);
            s.extend(load("", "Y+1"));
            assert_eq!(reads(&run(&s)), 2, "{s:?}");
        }
        // a label between
        let mut s = vec![ins("movf Y, w, c"), Item::Br(Cc::Z, "_L9".into())];
        s.extend(load("", "Y"));
        s.push(Item::Label("_L9".into()));
        s.extend(load("", "Y+1"));
        assert_eq!(reads(&run(&s)), 2);
    }

    #[test]
    fn staged_byte_is_stored_from_its_source() {
        let text = |v: &[Item]| v.iter().filter_map(|i| if let Item::Ins(t) = i { Some(t.clone()) } else { None }).collect::<Vec<_>>();
        let go = |src: Vec<Item>| {
            let mut v = src;
            pass_stage_store(&mut v, &env());
            text(&v)
        };
        // `movf X, w` / `movwf Y`, the index into W, then the store of Y: the store reads X itself.
        let r = go(vec![ins("movf X, w, c"), ins("movwf Y, c"), ins("movf X+1, w, c"), ins("movff Y, PLUSW0"), ins("return")]);
        assert_eq!(r, vec!["movf X+1, w, c", "movff X, PLUSW0", "return"]);
        let r = go(vec![ins("movff X, Y"), ins("movff X+1, Y+1"), ins("movff Y, POSTINC0"), ins("return")]);
        assert_eq!(r, vec!["movff X+1, Y+1", "movff X, POSTINC0", "return"]);
        // Kept: the source is written in between (a scratch byte's writes are tracked apart from other memory), the
        // staged byte is read later, or W is read before it is set again.
        for src in [
            vec![ins("movff __A0, Y"), ins("movff X, __A0"), ins("movff Y, POSTINC0"), ins("return")],
            vec![ins("movff X, Y"), ins("clrf X, c"), ins("movff Y, POSTINC0"), ins("return")],
            vec![ins("movff X, Y"), ins("movff Y, POSTINC0"), ins("movf Y, w, c"), ins("return")],
            vec![
                ins("movff X, Y"),
                ins("movff Y, POSTINC0"),
                Item::Br(Cc::Z, "_L1".into()),
                ins("return"),
                Item::Label("_L1".into()),
                ins("movf Y, w, c"),
                ins("return"),
            ],
            vec![ins("movf X, w, c"), ins("movwf Y, c"), ins("addlw 0x01"), ins("movff Y, PLUSW0"), ins("return")],
        ] {
            let before = text(&src);
            assert_eq!(go(src), before);
        }
    }

    #[test]
    fn skip_and_raw_end_a_run() {
        let r = run(&[ins("movlw 0x01"), ins("btfsc X, 0, c"), ins("movlw 0x01"), ins("addwf Y, f, c")]);
        assert_eq!(r.len(), 4);
        let r = run(&[ins("movlw 0x01"), Item::Raw("movlw 5".into()), ins("movlw 0x01"), ins("addwf Y, f, c")]);
        assert_eq!(r.len(), 4);
    }

    #[test]
    fn the_instruction_after_a_skip_is_left_alone() {
        // Sign extension: the second movlw runs on one path only.
        let r = run(&[
            ins("movlw 0x00"),
            ins("btfsc __A0, 7, c"),
            ins("movlw 0xFF"),
            ins("addwf Y, f, c"),
            ins("movlw 0xFF"),
            ins("addwf Y, f, c"),
        ]);
        assert_eq!(r.len(), 6, "{r:?}");
        // A branch to the next instruction after a skip is not redundant.
        let r = run(&[ins("btfss X, 0, c"), Item::Br(Cc::Always, "L".into()), Item::Label("L".into())]);
        assert_eq!(r.len(), 3, "{r:?}");
        // A conditional copy is not a supplier.
        let r = run(&[ins("btfsc X, 0, c"), ins("movff Y, __A0"), ins("movf __A0, w, c"), ins("movwf Y, c"), Item::Fence]);
        assert!(r.contains(&"movf __A0, w, c".to_string()), "{r:?}");
    }

    #[test]
    fn bit_test_compare_becomes_skip_branch() {
        let seq = |x: &str, cc: Cc| {
            vec![
                ins("movlw 0"),
                ins("movlb 14"),
                ins("btfsc R, 4, b"),
                ins("movlw 1"),
                ins(x),
                Item::Br(cc, "L".into()),
                ins("movlw 0"),
                ins("movwf X, c"),
                Item::Label("L".into()),
                ins("movlw 0"),
                ins("movwf Y, c"),
                Item::Fence,
            ]
        };
        // Boolean = 0 is "bit clear": branch when W (the bit) is non-zero.
        let r = run(&seq("xorlw 0x00", Cc::Nz));
        assert_eq!(&r[..3], ["movlb 14", "btfsc R, 4, b", "brAlways L"], "{r:?}");
        let r = run(&seq("xorlw 0x00", Cc::Z));
        assert_eq!(&r[..3], ["movlb 14", "btfss R, 4, b", "brAlways L"], "{r:?}");
        let r = run(&seq("xorlw 0x01", Cc::Nz));
        assert_eq!(&r[1], "btfss R, 4, b", "{r:?}");
        // btfss complements the Boolean.
        let mut s = seq("xorlw 0x01", Cc::Z);
        s[2] = ins("btfss R, 4, b");
        let r = run(&s);
        assert_eq!(&r[1], "btfss R, 4, b", "{r:?}");
        // W is read at the target: unchanged.
        let mut s = seq("xorlw 0x00", Cc::Nz);
        s[9] = ins("movwf Y, c");
        // (Then `Y` is read, so the store is not one a later store overwrites.)
        s[10] = ins("addwf Y, f, c");
        assert_eq!(run(&s).len(), s.len(), "{:?}", run(&s));
    }

    #[test]
    fn overwritten_store_is_deleted() {
        // `clrf X` then `movff S, X` in a straight run: the clear goes.
        let r = run(&[ins("clrf X, c"), ins("movff S, X"), Item::Fence]);
        assert_eq!(r, ["movff S, X", "--"], "{r:?}");
        // A read in between, a branch, a skip or an indirect access keeps it.
        let r = run(&[ins("clrf X, c"), ins("movf X, w, c"), ins("movwf Y, c"), ins("movff S, X"), Item::Fence]);
        assert_eq!(r[0], "clrf X, c", "{r:?}");
        let r = run(&[
            ins("clrf X, c"),
            Item::Br(Cc::Z, "L".into()),
            ins("movff S, X"),
            Item::Label("L".into()),
            ins("movf X, w, c"),
            ins("movwf Y, c"),
            Item::Fence,
        ]);
        assert_eq!(r[0], "clrf X, c", "{r:?}");
        let r = run(&[ins("clrf X, c"), ins("btfsc R, 1, c"), ins("movff S, X"), Item::Fence]);
        assert_eq!(r[0], "clrf X, c", "{r:?}");
        let r = run(&[ins("clrf X, c"), ins("movf INDF0, w, c"), ins("movwf Y, c"), ins("movff S, X"), Item::Fence]);
        assert_eq!(r[0], "clrf X, c", "{r:?}");
        // A store that reads a device register or steps an FSR is kept: the read itself matters.
        let r = run(&[ins("movff SSP1BUF, X"), ins("movff SSP1BUF, X"), ins("movf X, w, c"), ins("movwf Y, c"), Item::Fence]);
        assert_eq!(&r[..2], ["movff SSP1BUF, X", "movff SSP1BUF, X"], "{r:?}");
        let r = run(&[ins("movff POSTINC0, X"), ins("movff S, X"), ins("movf X, w, c"), ins("movwf Y, c"), Item::Fence]);
        assert_eq!(r[0], "movff POSTINC0, X", "{r:?}");
        // `X+0+1` is the byte `X+1` spelled another way (an array element's word alias): a read of it keeps the store.
        let r =
            run(&[ins("movwf X+1, c"), ins("movff X+0+1, Y"), ins("movff S, X+1"), ins("movf Y, w, c"), ins("movwf T, c"), Item::Fence]);
        assert_eq!(r[0], "movwf X+1, c", "{r:?}");
    }

    #[test]
    fn startup_clear_is_deleted_only_when_nothing_can_see_it() {
        let go = |zero_abs: bool, src: &[Item]| -> Vec<String> {
            let mut e = env();
            e.zero_abs = zero_abs;
            let mut all = vec![Item::Raw("lfsr 0, X+Y+R".into())];
            all.extend_from_slice(src);
            all.push(Item::Fence);
            texts(&optimise(all, &e)).split_off(1)
        };
        // X is at 0x10..0x12. The clear of X, then a store to X in the same run: the clear goes, but only with no handler.
        assert_eq!(go(true, &[ins("clrf 0x10, c"), ins("movff S, X")]), ["movff S, X", "--"]);
        assert_eq!(go(false, &[ins("clrf 0x10, c"), ins("movff S, X")]), ["clrf 0x10, c", "movff S, X", "--"]);
        // The store reaches the low byte only: the clear of the high byte stays (it is read after).
        let r = go(true, &[ins("clrf 0x11, c"), ins("movff S, X"), ins("movf X+1, w, c"), ins("movwf Y, c")]);
        assert_eq!(r[0], "clrf 0x11, c", "{r:?}");
        // A read of the cleared byte before the store keeps the clear.
        let r = go(true, &[ins("clrf 0x10, c"), ins("movf X, w, c"), ins("movwf Y, c"), ins("movff S, X")]);
        assert_eq!(r[0], "clrf 0x10, c", "{r:?}");
        // A scratch byte (0x00 is __A0) and an address no variable has are never named, so their clears stay.
        let r = go(true, &[ins("clrf 0x00, c"), ins("movff S, __A0")]);
        assert_eq!(r[0], "clrf 0x00, c", "{r:?}");
        let r = go(true, &[ins("clrf 0x7F, c"), ins("movff S, X")]);
        assert_eq!(r[0], "clrf 0x7F, c", "{r:?}");
    }

    fn texts(v: &[Item]) -> Vec<String> {
        v.iter()
            .map(|i| match i {
                Item::Ins(t) => t.to_string(),
                Item::Label(l) => format!("{l}:"),
                Item::Br(cc, l) => format!("br{cc:?} {l}"),
                Item::Fence => "--".into(),
                _ => "?".into(),
            })
            .collect()
    }

    #[test]
    fn byref_pointer_reload_is_dropped() {
        let pair = || [ins("movff P, FSR0L"), ins("movff P+1, FSR0H")];
        let mut v: Vec<Item> = pair()
            .into_iter()
            .chain([ins("decf INDF0, f, c"), ins("movf P, w, c")])
            .chain(pair())
            .chain([ins("movf INDF0, w, c")])
            .collect();
        pass_redundant_lfsr(&mut v);
        assert_eq!(texts(&v), ["movff P, FSR0L", "movff P+1, FSR0H", "decf INDF0, f, c", "movf P, w, c", "movf INDF0, w, c"]);
        // A write to the pointer (an inlined second call), a label or a call in between keeps the reload.
        for mid in
            [ins("movwf P+1, c"), ins("movff Y, P"), ins("bcf P, 0, c"), ins("incf P+1, f, c"), Item::Label("L".into()), ins("rcall F")]
        {
            let mut v: Vec<Item> = pair().into_iter().chain([mid]).chain(pair()).collect();
            pass_redundant_lfsr(&mut v);
            assert_eq!(v.len(), 5, "{:?}", texts(&v));
        }
    }

    #[test]
    fn step_then_test_and_incdec_compares() {
        // `decf X, f` has set Z from X: the `movf X, f` test goes.
        let mut v = vec![ins("decf X, f, c"), ins("movf X, f, c"), Item::Br(Cc::Nz, "L".into())];
        pass_repeat_test(&mut v, &env());
        assert_eq!(texts(&v), ["decf X, f, c", "brNz L"]);
        // W just stored to X: `incf X, w` is `addlw 0x01`.
        let mut v = vec![ins("movwf X, c"), ins("incf X, w, c"), Item::Br(Cc::Z, "L".into())];
        pass_incdec_w(&mut v, &env());
        assert_eq!(texts(&v), ["movwf X, c", "addlw 0x01", "brZ L"]);
        // `movf X, w ; xorlw 1 ; bnz` with W and the carry dead on both paths: `decf X, w`.
        let tail = || vec![ins("movlw 5"), ins("movwf Y, c"), Item::Label("L".into()), ins("movlw 6"), ins("movwf Y, c"), Item::Fence];
        let mut v = vec![ins("movf X, w, c"), ins("xorlw 0x01"), Item::Br(Cc::Nz, "L".into())];
        v.extend(tail());
        pass_incdec_test(&mut v);
        assert_eq!(texts(&v)[..2], ["decf X, w, c", "brNz L"]);
        // A chain of compares that goes on with W (`xorlw` again) keeps the xor.
        let mut v =
            vec![ins("movf X, w, c"), ins("xorlw 0xFF"), Item::Br(Cc::Z, "L".into()), ins("xorlw 0xFD"), Item::Br(Cc::Z, "L".into())];
        v.extend(tail());
        pass_incdec_test(&mut v);
        assert_eq!(texts(&v)[1], "xorlw 0xFF");
    }

    #[test]
    fn bit_branch_sees_through_a_skip_over_a_branch() {
        // `(a Or b)`: the fall-through starts with another bit test; W and flags are dead on both paths.
        let s = vec![
            ins("movlw 0"),
            ins("btfsc R, 4, b"),
            ins("movlw 1"),
            ins("xorlw 0x00"),
            Item::Br(Cc::Z, "T".into()),
            ins("btfsc R, 6, b"),
            Item::Br(Cc::Always, "E".into()),
            Item::Label("T".into()),
            ins("movlw 0x60"),
            ins("subwf X, w, c"),
            Item::Fence,
            Item::Label("E".into()),
            Item::Fence,
        ];
        let r = run(&s);
        assert_eq!(&r[..2], ["btfss R, 4, b", "brAlways T"], "{r:?}");
        // W is read after the skip: unchanged.
        let mut s2 = s.clone();
        s2[8] = ins("addwf X, f, c");
        assert_eq!(run(&s2)[0], "movlw 0");
    }

    #[test]
    fn a_flag_stored_as_a_boolean_and_tested_is_one_conditional_branch() {
        // `IsDigit(c)` in a `While`: the carry made a Boolean, stored to a result nobody else reads, and tested.
        let tail = vec![Item::Label("T".into()), ins("movlw 6"), ins("movwf POSTINC0, c"), Item::Fence];
        let mk = |b: &str, br: Cc| {
            let mut v = vec![
                ins("movlw 0"),
                ins(b),
                ins("movlw 1"),
                ins("movwf Z, c"),
                Item::Fence,
                Item::Fence,
                ins("movf Z, w, c"),
                Item::Br(br, "T".into()),
                ins("movlw 5"),
                ins("movwf POSTINC0, c"),
            ];
            v.extend(tail.clone());
            v
        };
        // Carry set and non-zero: `bc`; the clear-test and the zero-branch flip it.
        assert_eq!(&run(&mk("btfsc STATUS, 0, c", Cc::Nz))[..1], ["brC T"]);
        assert_eq!(&run(&mk("btfsc STATUS, 0, c", Cc::Z))[..1], ["brNc T"]);
        assert_eq!(&run(&mk("btfss STATUS, 0, c", Cc::Nz))[..1], ["brNc T"]);
        // A reader of Z elsewhere keeps the Boolean.
        let mut v = mk("btfsc STATUS, 0, c", Cc::Nz);
        v.push(ins("movf Z, w, c"));
        assert_eq!(run(&v)[0], "movlw 0");
    }

    /// `btfsc Q ; <A=1 / B=0 Boolean> ; movwf X ; movf X,w ; bz T ; <rest>`: the five lines of the Boolean build.
    fn bool_seq(before_t: Vec<Item>, at_t: Vec<Item>) -> Vec<Item> {
        let mut v = vec![
            ins("btfsc Q, 1, b"),
            Item::Br(Cc::Always, "X1".into()),
            ins("movlw 1"),
            Item::Br(Cc::Always, "J".into()),
            Item::Label("X1".into()),
            ins("movlw 0"),
            Item::Label("J".into()),
            ins("movwf X, c"),
            Item::Fence,
            ins("movf X, w, c"),
            Item::Br(Cc::Z, "T".into()),
        ];
        v.extend(before_t);
        v.push(Item::Label("T".into()));
        v.extend(at_t);
        v
    }

    #[test]
    fn a_boolean_built_and_tested_at_once_is_a_jump_on_each_path() {
        // Nothing reads X, and WREG and the flags are dead at both destinations: no Boolean at all.
        let s = bool_seq(vec![ins("movlw 5"), ins("movwf Y, c")], vec![ins("movlw 6"), ins("movwf Y, c"), Item::Fence]);
        let r = run_alone(&s);
        assert_eq!(&r[..2], ["btfsc Q, 1, b", "brAlways T"], "{r:?}");
        assert!(!r.iter().any(|l| l.contains(" X")), "{r:?}");
    }

    #[test]
    fn a_boolean_that_is_read_elsewhere_keeps_its_store() {
        let s = bool_seq(vec![ins("movlw 5"), ins("movwf Y, c")], vec![ins("movlw 6"), ins("movwf Y, c"), Item::Fence]);
        let r = run(&s);
        // Each path stores its own value and the reload and test are gone.
        assert_eq!(r.iter().filter(|l| *l == "movwf X, c").count(), 2, "{r:?}");
        assert!(!r.iter().any(|l| l == "movf X, w, c"), "{r:?}");
    }

    #[test]
    fn a_boolean_whose_flags_are_read_at_a_destination_is_left_alone() {
        // The code at T branches on Z: the `movf` is what set it.
        let s = bool_seq(vec![ins("movlw 5"), ins("movwf Y, c")], vec![Item::Br(Cc::Z, "T".into()), ins("movlw 6"), Item::Fence]);
        let r = run_alone(&s);
        assert!(r.iter().any(|l| l == "movf X, w, c"), "{r:?}");
    }

    #[test]
    fn a_boolean_whose_wreg_is_read_at_a_destination_keeps_its_value_in_wreg() {
        // The rest of the code adds WREG to Y: the value must still be in WREG on that path, so its load stays. (The
        // zero path goes straight to T, which overwrites WREG: `pass_dead_loads` drops that load.)
        let s = bool_seq(vec![ins("addwf Y, f, c")], vec![ins("movlw 6"), ins("movwf Y, c"), Item::Fence]);
        let r = run_alone(&s);
        assert!(r.iter().any(|l| l == "movlw 1"), "{r:?}");
        assert!(!r.iter().any(|l| l == "movf X, w, c"), "{r:?}");
    }

    #[test]
    fn a_boolean_stored_in_one_byte_of_a_wider_object_keeps_its_store() {
        // `X+1` is a byte of X, and the code at T reads X: the store stays.
        let mut s = bool_seq(vec![ins("movlw 5"), ins("movwf Y, c")], vec![ins("movf X, w, c"), ins("movwf Y, c"), Item::Fence]);
        for it in s.iter_mut() {
            if let Item::Ins(t) = it {
                *t = Ins::new(t.replace("movwf X, c", "movwf X+1, c"));
            }
        }
        let r = run_alone(&s);
        assert!(r.iter().any(|l| l == "movwf X+1, c"), "{r:?}");
    }

    #[test]
    fn a_store_to_a_byte_of_a_wider_object_nothing_reads_goes() {
        let mut s = bool_seq(vec![ins("movlw 5"), ins("movwf Y, c")], vec![ins("movlw 6"), ins("movwf Y, c"), Item::Fence]);
        for it in s.iter_mut() {
            if let Item::Ins(t) = it {
                *t = Ins::new(t.replace("movwf X, c", "movwf X+1, c").replace("movf X, w, c", "movf X+1, w, c"));
            }
        }
        let r = run_alone(&s);
        assert!(!r.iter().any(|l| l.contains("X+1")), "{r:?}");
    }

    #[test]
    fn a_unary_result_stored_and_read_back_is_made_again_and_its_store_goes() {
        // `comf X, w; movwf Y; ...; movf Y, w` -> the read makes the value again; Y (read nowhere else) loses its store.
        let s = vec![ins("comf X, w, c"), ins("movwf Y, c"), ins("clrf Q, c"), ins("movf Y, w, c"), ins("movwf Q, c"), Item::Fence];
        let r = run_alone(&s);
        assert!(!r.iter().any(|l| l == "movwf Y, c"), "{r:?}");
    }

    #[test]
    fn a_unary_result_is_kept_when_its_source_changes_in_between() {
        let s = vec![ins("comf X, w, c"), ins("movwf Y, c"), ins("incf X, f, c"), ins("movf Y, w, c"), ins("movwf Q, c"), Item::Fence];
        let r = run(&s);
        assert!(r.iter().any(|l| l == "movwf Y, c"), "{r:?}");
    }

    #[test]
    fn a_compare_made_twice_on_the_same_operands_subtracts_once() {
        // `If a = b ... ElseIf a < b`: the second test reads the carry of the first subtract.
        let s = vec![
            ins("movf X, w, c"),
            ins("xorwf Y, w, c"),
            Item::Br(Cc::Nz, "_L1".into()),
            ins("clrf Q, c"),
            ins("movlw 0"),
            ins("return"),
            Item::Label("_L1".into()),
            ins("movf X, w, c"),
            ins("cpfsgt Y, c"),
            Item::Br(Cc::Always, "_L3".into()),
            ins("setf Q, c"),
            Item::Label("_L3".into()),
            ins("movlw 0"),
            ins("return"),
        ];
        let r = run(&s);
        assert!(!r.iter().any(|l| l.starts_with("cpfs")), "{r:?}");
    }

    #[test]
    fn a_pointer_loaded_on_every_way_into_a_label_is_not_loaded_again() {
        let s = vec![
            ins("lfsr 0, X"),
            Item::Label("_L1".into()),
            ins("lfsr 0, X"),
            ins("movf INDF0, w, c"),
            ins("movwf Q, c"),
            ins("decfsz Q, f, c"),
            Item::Br(Cc::Always, "_L1".into()),
            ins("return"),
        ];
        let r = run(&s);
        assert_eq!(r.iter().filter(|l| l.starts_with("lfsr")).count(), 1, "{r:?}");
    }

    #[test]
    fn a_pointer_changed_on_one_way_into_a_label_is_loaded_again() {
        let s = vec![
            ins("lfsr 0, X"),
            Item::Label("_L1".into()),
            ins("lfsr 0, X"),
            ins("movf POSTINC0, w, c"),
            ins("movwf Q, c"),
            ins("decfsz Q, f, c"),
            Item::Br(Cc::Always, "_L1".into()),
            ins("return"),
        ];
        let r = run(&s);
        assert_eq!(r.iter().filter(|l| l.starts_with("lfsr")).count(), 2, "{r:?}");
    }

    #[test]
    fn a_compare_with_the_second_operand_held_in_wreg_is_a_cpfsgt() {
        // `movwf Y` leaves Y in WREG: `movf X, w; subwf Y, w; bc` -> `cpfsgt X; bra`.
        let s = vec![
            ins("movlw 3"),
            ins("movwf Y, c"),
            ins("movf X, w, c"),
            ins("subwf Y, w, c"),
            Item::Br(Cc::C, "_L1".into()),
            ins("movlw 0"),
            ins("return"),
            Item::Label("_L1".into()),
            ins("movlw 0"),
            ins("return"),
        ];
        let r = run(&s);
        assert!(r.iter().any(|l| l.starts_with("cpfs")), "{r:?}");
    }

    #[test]
    fn a_compare_whose_carry_is_read_later_stays_a_subtract() {
        let s = vec![
            ins("movlw 3"),
            ins("movwf Y, c"),
            ins("movf X, w, c"),
            ins("subwf Y, w, c"),
            Item::Br(Cc::C, "_L1".into()),
            ins("rlcf Q, f, c"),
            ins("movlw 0"),
            ins("return"),
            Item::Label("_L1".into()),
            ins("rlcf Q, f, c"),
            ins("movlw 0"),
            ins("return"),
        ];
        let r = run(&s);
        assert!(!r.iter().any(|l| l.starts_with("cpfs")), "{r:?}");
    }

    #[test]
    fn a_value_loaded_twice_by_the_same_instructions_is_loaded_once() {
        let s = vec![
            ins("movf X, w, c"),
            ins("btfsc Q, 1, b"),
            ins("clrf Q, c"),
            ins("movf X, w, c"),
            ins("movwf Y, c"),
            ins("movlw 0"),
            ins("return"),
        ];
        let r = run(&s);
        assert_eq!(r.iter().filter(|l| *l == "movf X, w, c").count(), 1, "{r:?}");
    }

    #[test]
    fn a_value_loaded_twice_is_loaded_again_when_a_byte_it_reads_was_written() {
        let s = vec![ins("movf X, w, c"), ins("clrf X, c"), ins("movf X, w, c"), ins("movwf Y, c"), ins("movlw 0"), ins("return")];
        let r = run(&s);
        assert_eq!(r.iter().filter(|l| *l == "movf X, w, c").count(), 1, "{r:?}");
        assert!(r.iter().any(|l| l == "movf X, w, c") && r.iter().any(|l| l.contains("clrf X")), "{r:?}");
    }

    #[test]
    fn a_skip_that_moves_a_pointer_hands_the_moved_state_to_its_target() {
        let s = vec![
            ins("lfsr 0, X"),
            ins("tstfsz POSTINC0, c"),
            Item::Br(Cc::Always, "_L1".into()),
            Item::Label("_L1".into()),
            ins("lfsr 0, X"),
            ins("movf INDF0, w, c"),
            ins("movwf Q, c"),
            ins("movlw 0"),
            ins("return"),
        ];
        let r = run(&s);
        assert_eq!(r.iter().filter(|l| l.starts_with("lfsr")).count(), 2, "{r:?}");
    }

    #[test]
    fn a_pointer_is_unknown_at_every_label_when_the_code_jumps_through_pcl() {
        let mut s = vec![
            ins("lfsr 0, X"),
            ins("addwf PCL, f, c"),
            Item::Br(Cc::Always, "_L2".into()),
            Item::Label("_L1".into()),
            ins("lfsr 0, X"),
            ins("movf INDF0, w, c"),
            Item::Label("_L2".into()),
            ins("return"),
        ];
        assert!(!pass_lfsr_flow(&mut s));
    }

    #[test]
    fn a_bit_test_that_another_skip_passes_over_is_not_inverted() {
        // `tstfsz Y` skips the `btfsc`; inverting it would change where that skip lands.
        let s = vec![
            ins("tstfsz Y, c"),
            ins("btfsc Q, 1, b"),
            Item::Br(Cc::Always, "L1".into()),
            Item::Br(Cc::Always, "L2".into()),
            Item::Label("L1".into()),
            ins("movlw 1"),
            ins("movwf Y, c"),
            Item::Label("L2".into()),
            ins("movlw 2"),
            ins("movwf Y, c"),
            Item::Fence,
        ];
        let r = run(&s);
        assert!(r.iter().any(|l| l == "btfsc Q, 1, b") && !r.iter().any(|l| l == "btfss Q, 1, b"), "{r:?}");
    }

    #[test]
    fn a_branch_to_a_branch_goes_to_the_final_target() {
        let s = vec![
            Item::Br(Cc::Z, "A".into()),
            ins("movlw 1"),
            ins("movwf X, c"),
            Item::Label("A".into()),
            Item::Br(Cc::Always, "B".into()),
            ins("nop"),
            Item::Label("B".into()),
            ins("movlw 2"),
            ins("movwf Y, c"),
            Item::Fence,
        ];
        let r = run(&s);
        assert_eq!(r[0], "brZ B", "{r:?}");
    }

    #[test]
    fn a_status_bit_test_at_a_destination_reads_the_flags_the_movf_set() {
        // `btfsc STATUS, 2` is a Z test: the `movf` must stay.
        let s = bool_seq(
            vec![ins("btfsc STATUS, 2, c"), ins("movlw 5"), ins("movwf Y, c")],
            vec![ins("movlw 6"), ins("movwf Y, c"), Item::Fence],
        );
        let r = run_alone(&s);
        assert!(r.iter().any(|l| l == "movf X, w, c"), "{r:?}");
    }

    #[test]
    fn call_before_return_becomes_a_jump() {
        let r = run(&[Item::Call("F".into()), Item::Fence, ins("return")]);
        assert_eq!(r, vec!["brAlways F", "--"]);
        // A label between keeps the return for the other path.
        let r = run(&[Item::Call("F".into()), Item::Label("M".into()), ins("return")]);
        assert_eq!(r, vec!["?", "M:", "return"]);
    }

    #[test]
    fn code_after_a_return_without_a_label_is_dropped() {
        let r = run(&[ins("return"), ins("incf X, f, c"), Item::Label("K".into()), ins("incf Y, f, c")]);
        assert_eq!(r, vec!["return", "K:", "incf Y, f, c"]);
    }

    #[test]
    fn instruction_skipped_by_a_test_is_not_dead_after_a_branch() {
        let r = run(&[ins("btfss X, 0, c"), Item::Br(Cc::Always, "L".into()), ins("incf Y, f, c"), Item::Label("L".into())]);
        assert!(r.contains(&"incf Y, f, c".to_string()));
    }

    #[test]
    fn unnamed_labels_go_and_named_ones_stay() {
        let r = run(&[Item::Label("_L1".into()), Item::Label("F".into()), ins("incf X, f, c")]);
        assert_eq!(r, vec!["F:", "incf X, f, c"]);
    }

    #[test]
    fn bank_select_leaves_a_polling_loop() {
        let r = run(&[Item::Label("_L1".into()), ins("movlb 14"), ins("btfss PIR3, 4, b"), Item::Br(Cc::Always, "_L1".into())]);
        assert_eq!(r, vec!["movlb 14", "_L1:", "btfss PIR3, 4, b", "brAlways _L1"]);
        // A call in the loop may change the bank: it stays.
        let r = run(&[Item::Label("_L1".into()), ins("movlb 14"), Item::Call("F".into()), Item::Br(Cc::Always, "_L1".into())]);
        assert_eq!(r[1], "movlb 14");
    }

    #[test]
    fn test_of_a_value_just_stored_repeats_the_load_flags() {
        let r =
            run(&[ins("movf TABLAT, w, c"), ins("movwf X, c"), ins("movf X, f, c"), Item::Br(Cc::Nz, "L".into()), Item::Label("L".into())]);
        assert!(!r.iter().any(|t| t == "movf X, f, c"));
    }
    #[test]
    fn conditional_branch_over_a_jump_is_inverted() {
        let r = run(&[Item::Br(Cc::Nz, "A".into()), Item::Br(Cc::Always, "B".into()), Item::Label("A".into()), ins("incf X, f, c")]);
        assert_eq!(r, vec!["brZ B", "A:", "incf X, f, c"]);
    }
    #[test]
    fn second_bank_select_is_dropped() {
        let r = run(&[
            ins("movlb 15"),
            ins("clrf ANSELA, b"),
            ins("movlb 15"),
            ins("clrf ANSELB, b"),
            Item::Label("K".into()),
            ins("movlb 15"),
        ]);
        assert_eq!(r, vec!["movlb 15", "clrf ANSELA, b", "clrf ANSELB, b", "K:", "movlb 15"]);
    }
    #[test]
    fn argument_in_w_is_used_in_place() {
        let r = run(&[
            Item::Label("F".into()),
            Item::Comment("warg".into()),
            ins("movwf P, c"),
            Item::Label("_L1".into()),
            ins("btfss PIR3, 4, b"),
            Item::Br(Cc::Always, "_L1".into()),
            ins("movf P, w, c"),
            ins("movwf TX1REG, c"),
            ins("return"),
        ]);
        assert!(!r.iter().any(|t| t.contains("P,")), "{r:?}");
    }

    #[test]
    fn argument_in_w_is_stored_when_w_is_clobbered() {
        let r = run(&[
            Item::Label("F".into()),
            Item::Comment("warg".into()),
            ins("movwf P, c"),
            ins("movlw 3"),
            ins("movwf Q, c"),
            ins("movf P, w, c"),
            ins("movwf TX1REG, c"),
            ins("return"),
        ]);
        assert!(r.iter().any(|t| t == "movwf P, c"), "{r:?}");
    }

    #[test]
    fn halt_loop_after_an_endless_loop_is_dropped() {
        let ends = |main: Vec<Item>| {
            let mut v = vec![Item::Label("__reset".into())];
            v.extend(main);
            v.push(Item::Label("__halt".into()));
            v.push(Item::Br(Cc::Always, "__halt".into()));
            optimise(v, &env()).iter().any(|i| matches!(i, Item::Br(Cc::Always, t) if t == "__halt"))
        };
        assert!(!ends(vec![Item::Label("_L1".into()), ins("btg LATB, 0, c"), Item::Br(Cc::Always, "_L1".into())]));
        assert!(ends(vec![ins("btg LATB, 0, c")]));
        // A counted loop's `decfsz` / `bra` falls through when the count runs out.
        assert!(ends(vec![Item::Label("_L1".into()), ins("rlcf X, f, c"), ins("decfsz __D0, f, c"), Item::Br(Cc::Always, "_L1".into())]));
    }

    fn run16(src: &[Item]) -> Vec<String> {
        optimise16(src.to_vec(), &env())
            .iter()
            .map(|i| match i {
                Item::Ins(t) => t.to_string(),
                Item::Label(l) => format!("{l}:"),
                Item::Br(cc, l) => format!("br{cc:?} {l}"),
                Item::SkipBr(t, l) => format!("{t} -> {l}"),
                Item::Fence => "--".into(),
                _ => "?".into(),
            })
            .collect()
    }

    #[test]
    fn p16_global_copy_propagation_preserves_banks_and_aliases() {
        let mut e = env();
        e.plain.insert("SRC".into(), (0xa0, 2));
        e.plain.insert("PARAM".into(), (0x20, 2));
        e.plain.insert("ALIAS".into(), (0xa0, 2));
        e.plain.insert("DEST_ALIAS".into(), (0x20, 2));
        let original = vec![
            ins("movlb 1"),
            ins("movf SRC, w"),
            ins("movlb 0"),
            ins("movwf PARAM"),
            Item::Fence,
            Item::Br(Cc::Z, "_Lcopy".into()),
            ins("nop"),
            Item::Label("_Lcopy".into()),
            ins("movf PARAM, w"),
            ins("movwf Y"),
            ins("movf PARAM, w"),
            ins("movwf Z"),
        ];
        let check = |v: Vec<Item>, e: &Env| {
            CORE16.with(|c| c.set(true));
            let mut v = v;
            let changed = pass_copy_prop(&mut v, e);
            CORE16.with(|c| c.set(false));
            (changed, v)
        };
        let (changed, v) = check(original.clone(), &e);
        assert!(changed);
        assert!(!v.iter().any(|i| matches!(i, Item::Ins(t) if t.contains("PARAM"))));
        assert!(v.windows(3).any(|w| matches!(&w[0], Item::Ins(t) if t == "movlb 1")
            && matches!(&w[1], Item::Ins(t) if t == "movf SRC, w")
            && matches!(&w[2], Item::Ins(t) if t == "movlb 0")));
        for barrier in [ins("clrf ALIAS"), ins("movf DEST_ALIAS, w"), Item::Raw("nop".into()), Item::Call("user_function".into())] {
            let mut v = original.clone();
            v.insert(8, barrier);
            assert!(!check(v, &e).0);
        }
        for n in ["SRC", "ALIAS", "PARAM", "DEST_ALIAS"] {
            let mut e = Env { plain: e.plain.clone(), shared: Default::default(), ..env() };
            e.shared.insert(n.into());
            assert!(!check(original.clone(), &e).0);
        }
        let mut v = original.clone();
        v.insert(0, Item::Br(Cc::Always, "_Lcopy".into()));
        assert!(!check(v, &e).0);
        let mut v = original.clone();
        v.insert(8, ins("movlw low(DEST_ALIAS)"));
        assert!(!check(v, &e).0);
        for barrier in [ins("movf 0x020, w"), Item::Raw("movf 0x20, w".into())] {
            let mut v = original.clone();
            v.push(barrier);
            assert!(!check(v, &e).0);
        }
        let mut v = original.clone();
        v.extend([ins("movf DEST_ALIAS, w"), ins("return")]);
        assert!(!check(v, &e).0);
        let mut v = original.clone();
        v.extend([ins("clrf DEST_ALIAS"), ins("movf DEST_ALIAS, w")]);
        assert!(check(v, &e).0);
        e.keep_writes = true;
        let (changed, v) = check(original, &e);
        assert!(changed);
        assert!(v.iter().any(|i| matches!(i, Item::Ins(t) if t == "movwf PARAM")));
    }

    #[test]
    fn p16_empty_bank_selection_respects_skips_and_barriers() {
        let mut v = vec![ins("movlb 0"), Item::Fence, ins("movlb 1"), ins("movf X, w")];
        assert!(pass_empty_banks16(&mut v));
        assert!(!v.iter().any(|i| matches!(i, Item::Ins(t) if t == "movlb 0")));
        for middle in [ins("movf X, w"), ins("btfsc Y, 0"), Item::Label("_L1".into()), Item::Call("callee".into()), Item::Raw("nop".into())]
        {
            let mut v = vec![ins("movlb 0"), middle, ins("movlb 1")];
            assert!(!pass_empty_banks16(&mut v));
        }
        let mut v = vec![ins("btfsc Y, 0"), ins("movlb 0"), ins("movlb 1")];
        assert!(!pass_empty_banks16(&mut v));
    }

    #[test]
    fn p16_label_used_only_by_a_skip_branch_stays() {
        let r = run16(&[Item::Label("_L1".into()), ins("movwi 0[FSR0]"), Item::SkipBr("decfsz __D0, f".into(), "_L1".into())]);
        assert!(r.contains(&"_L1:".to_string()), "{r:?}");
    }

    #[test]
    fn p16_store_to_a_counted_variable_stays() {
        let mut e = env();
        e.plain.insert("CNT".into(), (0x14, 1));
        let src = [ins("movlw 5"), ins("movwf CNT"), Item::Label("_L1".into()), Item::SkipBr("decfsz CNT, f".into(), "_L1".into())];
        let r = optimise16(src.to_vec(), &e);
        assert!(r.iter().any(|i| matches!(i, Item::Ins(t) if t == "movwf CNT")));
    }

    #[test]
    fn p16_rotate_does_not_set_z() {
        // `rlf` leaves Z alone, so the `movf` before it is not made dead by it.
        let r = run16(&[ins("movf X, w"), ins("rlf Y, f"), Item::Br(Cc::Z, "L".into())]);
        assert!(r.contains(&"movf X, w".to_string()), "{r:?}");
    }
    #[test]
    fn p16_scratch_byte_just_stored_is_not_reloaded() {
        // `movwf __A0` leaves W and `__A0` equal, so the reload goes; a later read of `__A0` is still a read. (The `incf X, f`
        // reads X, so its stores are not write-only.)
        let r = run16(&[
            ins("moviw 0[FSR0]"),
            ins("movwf __A0"),
            ins("movf __A0, w"),
            ins("movwf X"),
            ins("clrf X+1"),
            ins("movf __A0, w"),
            ins("xorwf Y, f"),
            ins("incf X, f"),
            Item::Fence,
        ]);
        assert_eq!(r.iter().position(|t| t == "movf __A0, w"), Some(4), "{r:?}");
        assert!(r.contains(&"movwf X".to_string()), "{r:?}");
        // Something that writes W in between makes the reload real.
        let r = run16(&[ins("movwf __A0"), ins("movlw 3"), ins("movwf Y"), ins("movf __A0, w"), ins("xorwf Y, f"), Item::Fence]);
        assert!(r.contains(&"movf __A0, w".to_string()), "{r:?}");
    }

    /// `P` and `X` are the parameters of two routines and share a byte: the copy into `X` goes only once no pass that follows
    /// names is left to take the store to `P` for one that nothing reads.
    #[test]
    fn a_copy_under_another_name_goes_last() {
        let mut e = env();
        e.plain.insert("P".to_string(), (0x20, 1));
        e.plain.insert("L".to_string(), (0x21, 1));
        e.plain.insert("X1".to_string(), (0x20, 1));
        let code = [ins("movf P, w"), ins("movwf L"), Item::Fence, ins("movf L, w"), ins("movwf X1")];
        let run = |by_address: bool| {
            let mut v = code.to_vec();
            pass_copy_back16(&mut v, &e, by_address);
            v.iter().filter(|i| matches!(i, Item::Ins(t) if t == "movwf X1")).count()
        };
        assert_eq!((run(false), run(true)), (1, 0));
        // the whole optimiser leaves a store to the byte in front of what reads it
        let all = [ins("movf Y, w"), ins("movwf P"), Item::Fence]
            .into_iter()
            .chain(code.iter().cloned())
            .chain([Item::Fence, ins("movf X1, w"), ins("addwf Z, f"), ins("return")])
            .collect::<Vec<_>>();
        let out = optimise16(all, &e);
        let at = |f: &dyn Fn(&str) -> bool| out.iter().position(|i| matches!(i, Item::Ins(t) if f(t)));
        let read = at(&|t| t == "movf X1, w" || t == "movf P, w");
        assert!(read.is_none_or(|r| at(&|t| t == "movwf P" || t == "movwf X1").is_some_and(|w| w < r)), "{out:?}");
    }

    #[test]
    fn a_chain_of_compares_keeps_the_last_one_in_wreg() {
        let run = |code: &[Item]| {
            let mut v = code.to_vec();
            pass_xor_chain16(&mut v, &env());
            v.iter().filter_map(|i| if let Item::Ins(t) = i { Some(t.to_string()) } else { None }).collect::<Vec<_>>()
        };
        let case = |k: &str, l: &str| [ins(&format!("movlw {k}")), ins("xorwf X, w"), Item::Br(Cc::Z, l.into())];
        let chain = |mid: Vec<Item>| [case("0x03", "_L1").to_vec(), mid, case("0x05", "_L2").to_vec()].concat();
        assert_eq!(run(&chain(vec![])), ["movlw 0x03", "xorwf X, w", "xorlw 0x06"]);
        // the variable itself is in WREG
        assert_eq!(run(&[vec![ins("movf X, w")], chain(vec![])].concat()), ["movf X, w", "xorlw 0x03", "xorlw 0x06"]);
        // a store of WREG, or of another variable, changes nothing
        assert_eq!(run(&chain(vec![ins("clrf Y")])), ["movlw 0x03", "xorwf X, w", "clrf Y", "xorlw 0x06"]);
        for barrier in [
            ins("incf X, f"),
            ins("clrf X"),
            ins("movf Y, w"),
            ins("movlw 0x07"),
            ins("incf INDF0, f"),
            Item::Label("_L3".into()),
            Item::Call("F".into()),
            Item::Raw("nop".into()),
        ] {
            assert!(!run(&chain(vec![barrier.clone()])).iter().any(|t| t.starts_with("xorlw")), "{barrier:?}");
        }
        // another variable
        let other = [ins("movlw 0x05"), ins("xorwf Y, w"), Item::Br(Cc::Z, "_L2".into())];
        assert_eq!(run(&[case("0x03", "_L1").to_vec(), other.to_vec()].concat()), ["movlw 0x03", "xorwf X, w", "movlw 0x05", "xorwf Y, w"]);
        // the difference is wanted, not whether there is one
        assert_eq!(
            run(&[case("0x03", "_L1").to_vec(), vec![ins("movlw 0x05"), ins("xorwf X, w"), ins("movwf Y")]].concat()),
            ["movlw 0x03", "xorwf X, w", "movlw 0x05", "xorwf X, w", "movwf Y"]
        );
    }

    fn run16_keep(src: &[Item]) -> Vec<String> {
        let mut e = env();
        e.plain.insert("T".into(), (0x20, 2));
        e.keep_writes = true;
        optimise16(src.to_vec(), &e)
            .iter()
            .map(|i| match i {
                Item::Ins(t) => t.to_string(),
                Item::Fence => "--".into(),
                _ => "?".into(),
            })
            .collect()
    }

    #[test]
    fn p16_value_built_in_scratch_is_built_in_its_destination() {
        let r = run16_keep(&[
            ins("movf X, w"),
            ins("movwf __A0"),
            ins("movf Y, w"),
            ins("addwf __A0, f"),
            ins("movf __A0, w"),
            ins("movwf T"),
            Item::Fence,
        ]);
        assert!(!r.iter().any(|t| t.contains("__A0")), "{r:?}");
        assert!(r.contains(&"addwf T, f".to_string()) && r.contains(&"movwf T".to_string()), "{r:?}");
    }

    #[test]
    fn p16_named_result_retarget_preserves_banks_and_guards() {
        let mut e = env();
        e.plain.insert("F__RESULT".into(), (0x20, 1));
        e.plain.insert("T".into(), (0xa0, 1));
        let src = vec![
            ins("movf X, w"),
            ins("movwf F__RESULT"),
            Item::Fence,
            ins("movf F__RESULT, w"),
            ins("movlb 1"),
            ins("movwf T"),
            ins("movlb 0"),
            ins("clrf F__RESULT"),
            ins("movf T, w"),
            ins("movwf Y"),
        ];
        let mut r = src.clone();
        assert!(pass_result_retarget16(&mut r, &e));
        assert!(!r.iter().any(|i| matches!(i, Item::Ins(t) if t == "movwf F__RESULT")), "{r:?}");
        assert!(
            r.windows(3).any(|w| matches!((&w[0], &w[1], &w[2]),
            (Item::Ins(a), Item::Ins(b), Item::Ins(c)) if a == "movlb 1" && b == "movwf T" && c == "movlb 0")),
            "{r:?}"
        );
        for guard in ["keep", "shared", "read", "alias", "indirect", "destination"] {
            let mut guarded = env();
            guarded.plain = e.plain.clone();
            let mut e = guarded;
            let mut v = src.clone();
            match guard {
                "keep" => e.keep_writes = true,
                "shared" => {
                    e.shared.insert("T".into());
                }
                "read" => {
                    v[7] = ins("movf F__RESULT, w");
                }
                "alias" => {
                    e.plain.insert("ALIAS".into(), (0x20, 1));
                    v.insert(2, ins("movf ALIAS, w"));
                }
                "indirect" => {
                    v.insert(2, ins("moviw 0[FSR0]"));
                }
                "destination" => {
                    v.insert(2, ins("movf T, w"));
                }
                _ => unreachable!(),
            }
            assert!(!pass_result_retarget16(&mut v, &e), "{guard}");
        }
    }

    #[test]
    fn p16_retarget_keeps_scratch_when_the_destination_is_read_in_between() {
        // `T = T + X`-shaped: `T` is read after the scratch byte is first written.
        let r = run16_keep(&[
            ins("movf X, w"),
            ins("movwf __A0"),
            ins("movf T, w"),
            ins("addwf __A0, f"),
            ins("movf __A0, w"),
            ins("movwf T"),
            Item::Fence,
        ]);
        assert!(r.iter().any(|t| t.contains("__A0")), "{r:?}");
    }

    #[test]
    fn p16_retarget_leaves_a_variable_an_interrupt_handler_sees() {
        let mut e = env();
        e.plain.insert("T".into(), (0x20, 2));
        e.keep_writes = true;
        e.shared.insert("T".into());
        let src =
            [ins("movf X, w"), ins("movwf __A0"), ins("movf Y, w"), ins("addwf __A0, f"), ins("movf __A0, w"), ins("movwf T"), Item::Fence];
        let r = optimise16(src.to_vec(), &e);
        assert!(r.iter().any(|i| matches!(i, Item::Ins(t) if t.contains("__A0"))), "{r:?}");
    }

    #[test]
    fn p16_retarget_keeps_scratch_across_a_bank_select() {
        // The destination is in another bank: its stores must stay after the `movlb`.
        let r = run16_keep(&[
            ins("movf X, w"),
            ins("movwf __A0"),
            ins("movf Y, w"),
            ins("addwf __A0, f"),
            ins("movf __A0, w"),
            ins("movlb 2"),
            ins("movwf T"),
            Item::Fence,
        ]);
        assert!(r.iter().any(|t| t.contains("__A0")), "{r:?}");
        let r = run16_keep(&[
            ins("movf X, w"),
            ins("movwf __A0"),
            ins("movlb 2"),
            ins("addwf __A0, f"),
            ins("movf __A0, w"),
            ins("movwf T"),
            Item::Fence,
        ]);
        assert!(r.iter().any(|t| t.contains("__A0")), "{r:?}");
    }

    #[test]
    fn p16_retarget_keeps_scratch_that_is_read_afterwards() {
        let r =
            run16_keep(&[ins("movf X, w"), ins("movwf __A0"), ins("movf __A0, w"), ins("movwf T"), ins("movf __A0, w"), ins("movwf T+1")]);
        assert!(r.iter().any(|t| t.contains("__A0")), "{r:?}");
    }

    fn movlbs(r: &[String]) -> usize {
        r.iter().filter(|t| t.starts_with("movlb")).count()
    }

    #[test]
    fn bank_known_across_a_loop_and_a_join() {
        // The polling loop selects the bank once; the code after it needs no second selection.
        let r = run(&[
            ins("movlb 2"),
            Item::Label("_L1".into()),
            ins("btfsc P, 4, b"),
            Item::Br(Cc::Always, "_L1".into()),
            ins("movlb 2"),
            ins("clrf Q, b"),
        ]);
        assert_eq!(movlbs(&r), 1, "{r:?}");
        // Both paths into the join have bank 3.
        let r = run(&[
            ins("movlb 3"),
            Item::Br(Cc::Z, "_L2".into()),
            ins("incf Q, f, b"),
            Item::Label("_L2".into()),
            ins("movlb 3"),
            ins("clrf P, b"),
        ]);
        assert_eq!(movlbs(&r), 1, "{r:?}");
        // Different banks on the two paths: the selection stays.
        let r = run(&[
            ins("movlb 3"),
            Item::Br(Cc::Z, "_L2".into()),
            ins("movlb 4"),
            Item::Label("_L2".into()),
            ins("movlb 3"),
            ins("clrf P, b"),
        ]);
        assert_eq!(movlbs(&r), 3, "{r:?}");
        // A label raw assembly may jump to has an unknown bank.
        let r = run(&[ins("movlb 3"), Item::Label("_L3".into()), ins("movlb 3"), ins("clrf P, b"), Item::Raw("goto _L3".into())]);
        assert_eq!(movlbs(&r), 2, "{r:?}");
    }

    #[test]
    fn bank_after_a_call_is_what_the_callee_leaves() {
        let r = run(&[
            Item::Call("F".into()),
            ins("movlb 2"),
            ins("clrf P, b"),
            ins("return"),
            Item::Label("F".into()),
            ins("movlb 2"),
            ins("clrf Q, b"),
            ins("return"),
        ]);
        // The call leaves bank 2 behind, so the selection after it goes.
        assert_eq!(movlbs(&r), 1, "{r:?}");
        // A callee with two exits in different banks leaves nothing known.
        let r = run(&[
            Item::Call("F".into()),
            ins("movlb 2"),
            ins("clrf P, b"),
            ins("return"),
            Item::Label("F".into()),
            ins("btfsc Q, 0, c"),
            ins("bra _L1"),
            ins("movlb 2"),
            ins("return"),
            Item::Label("_L1".into()),
            ins("movlb 3"),
            ins("return"),
        ]);
        assert_eq!(movlbs(&r), 3, "{r:?}");
    }

    #[test]
    fn bank_prologue_replaces_several_selections() {
        let r = run(&[
            Item::Label("F".into()),
            ins("btfsc Q, 0, c"),
            ins("bra _L1"),
            ins("movlb 2"),
            ins("clrf P, b"),
            ins("return"),
            Item::Label("_L1".into()),
            ins("movlb 2"),
            ins("setf P, b"),
            ins("return"),
        ]);
        assert_eq!(movlbs(&r), 1, "{r:?}");
        assert_eq!(r[1], "movlb 2", "{r:?}");
    }

    #[test]
    fn port_bits_already_at_that_value_are_not_set_again() {
        let r =
            run(&[ins("clrf ANSELC, b"), ins("bcf ANSELC, 5, b"), ins("bsf TRISC, 5, c"), ins("bcf TRISC, 4, c"), ins("bcf ANSELC, 4, b")]);
        assert_eq!(r, vec!["clrf ANSELC, b", "bsf TRISC, 5, c", "bcf TRISC, 4, c"]);
        // A label can be entered with another value; a bit of the other value is a real change.
        let r = run(&[
            ins("clrf LATB, b"),
            Item::Label("_L1".into()),
            ins("bcf LATB, 1, b"),
            ins("bsf LATB, 2, b"),
            ins("bsf LATB, 2, b"),
            Item::Br(Cc::Z, "_L1".into()),
        ]);
        assert_eq!(r.len(), 6, "{r:?}");
        // A compiler variable named like a port register is not one.
        let r = run(&[ins("clrf X, c"), ins("bcf X, 0, c")]);
        assert_eq!(r.len(), 2, "{r:?}");
    }

    fn w_env() -> Env {
        let mut e = env();
        e.plain.insert("FR".to_string(), (0x20, 1));
        e.byte_results = vec![("F".to_string(), "FR".to_string())];
        e
    }

    fn run_w(src: &[Item]) -> Vec<String> {
        let mut all = vec![Item::Raw("lfsr 0, X+Y+R".into())];
        all.extend_from_slice(src);
        optimise(all, &w_env())
            .iter()
            .map(|i| match i {
                Item::Ins(t) => t.to_string(),
                Item::Label(l) => format!("{l}:"),
                Item::Br(cc, l) => format!("br{cc:?} {l}"),
                Item::Call(l) => format!("call {l}"),
                Item::Fence => "--".into(),
                _ => "?".into(),
            })
            .skip(1)
            .collect()
    }

    #[test]
    fn result_in_wreg_saves_the_load_after_the_call() {
        let callee = [Item::Label("F".into()), ins("movlw 5"), ins("movwf FR, c"), ins("return")];
        let mut src = vec![Item::Call("F".into()), ins("movf FR, w, c"), ins("movwf Y, c"), Item::Fence, ins("return")];
        src.extend(callee.iter().cloned());
        let r = run_w(&src);
        assert_eq!(&r[..3], ["call F", "movwf Y, c", "--"], "{r:?}");
        // The flags the load set are read by the branch: it stays.
        let mut src = vec![
            Item::Call("F".into()),
            ins("movf FR, w, c"),
            Item::Br(Cc::Z, "_L1".into()),
            ins("nop"),
            Item::Label("_L1".into()),
            Item::Fence,
            ins("return"),
        ];
        src.extend(callee.iter().cloned());
        let r = run_w(&src);
        assert_eq!(&r[..2], ["call F", "movf FR, w, c"], "{r:?}");
    }

    #[test]
    fn result_in_wreg_is_not_assumed_where_code_crosses_routines() {
        let l = |t: &str| Item::Label(t.into());
        let call = || [Item::Call("F".into()), ins("movf FR, w, c"), ins("movwf Y, c")];
        let unchanged = |routines: &[Item]| {
            let mut s: Vec<Item> = vec![l("C_main")];
            s.extend(call());
            s.extend(call());
            s.push(ins("return"));
            s.extend_from_slice(routines);
            let before = texts(&s);
            assert!(!pass_w_return(&mut s, &w_env()), "{:?}", texts(&s));
            assert_eq!(texts(&s), before);
        };
        // `F` can leave by the `return` of `G`, where W is not its result.
        unchanged(&[
            l("F"),
            ins("movwf FR, c"),
            Item::Br(Cc::Z, "_L1".into()),
            ins("return"),
            l("C_g"),
            ins("movlw 1"),
            l("_L1"),
            ins("return"),
        ]);
        // `G` leaves by a `return` of `F`: a load of `F`'s result there would replace what `G` has in W.
        unchanged(&[
            l("F"),
            ins("movwf FR, c"),
            ins("clrf X, c"),
            l("_L1"),
            ins("return"),
            l("C_g"),
            ins("movlw 1"),
            Item::Br(Cc::Always, "_L1".into()),
        ]);
        // The last `return` of `F` is skipped on one path, which runs on into `G`.
        unchanged(&[l("F"), ins("movwf FR, c"), ins("btfsc X, 0, c"), ins("return"), l("C_g"), ins("movlw 1"), ins("return")]);
        // The same with a label between the skip and the `return`.
        unchanged(&[l("F"), ins("movwf FR, c"), ins("btfsc X, 0, c"), l("_L2"), ins("return"), l("C_g"), ins("movlw 1"), ins("return")]);
    }

    #[test]
    fn result_in_wreg_costs_a_load_at_a_return_without_it() {
        // The value is in FR only; each such return needs `movf FR, w` first, so one call that saves one load does not pay.
        let callee = [Item::Label("F".into()), ins("clrf FR, c"), ins("return")];
        let mut src = vec![Item::Call("F".into()), ins("movf FR, w, c"), ins("movwf Y, c"), Item::Fence, ins("return")];
        src.extend(callee.iter().cloned());
        let r = run_w(&src);
        assert_eq!(&r[..2], ["call F", "movf FR, w, c"], "{r:?}");
        // Two calls do.
        let mut src = vec![
            Item::Call("F".into()),
            ins("movf FR, w, c"),
            ins("movwf Y, c"),
            ins("incf Y, f, c"),
            Item::Fence,
            Item::Call("F".into()),
            ins("movf FR, w, c"),
            ins("movwf X, c"),
            ins("incf X, f, c"),
            Item::Fence,
            ins("return"),
        ];
        src.extend(callee.iter().cloned());
        let r = run_w(&src);
        assert_eq!(&r[..2], ["call F", "movwf Y, c"], "{r:?}");
        assert!(r.iter().any(|t| t == "movf FR, w, c"), "the return gets the load: {r:?}");
    }

    #[test]
    fn if_chain_on_one_variable_loads_it_once() {
        let r = run(&[
            ins("movf X, w, c"),
            ins("xorlw 0x01"),
            Item::Br(Cc::Nz, "_L1".into()),
            ins("incf Y, f, c"),
            Item::Br(Cc::Always, "_L9".into()),
            Item::Label("_L1".into()),
            ins("movf X, w, c"),
            ins("xorlw 0x02"),
            Item::Br(Cc::Nz, "_L9".into()),
            ins("decf Y, f, c"),
            Item::Label("_L9".into()),
            Item::Fence,
        ]);
        assert!(r.contains(&"xorlw 0x03".to_string()), "{r:?}");
        assert_eq!(r.iter().filter(|t| t.starts_with("movf X")).count(), 1, "{r:?}");
    }

    #[test]
    fn p16_copy_forwarding_selects_and_restores_another_bank() {
        // U is in bank 2, T in bank 0: forwarding must select U and restore bank 0 for X.
        let mut e = env();
        e.plain.insert("T".into(), (0x20, 1));
        e.plain.insert("U".into(), (0x120, 1));
        e.keep_writes = true;
        let src = [
            ins("movlb 2"),
            ins("movf U, w"),
            ins("movlb 0"),
            ins("movwf T"),
            ins("movlw 3"),
            ins("movwf X"),
            ins("movf T, w"),
            ins("addwf X, f"),
            Item::Fence,
        ];
        let r: Vec<String> =
            optimise16(src.to_vec(), &e).iter().filter_map(|i| if let Item::Ins(t) = i { Some(t.to_string()) } else { None }).collect();
        assert!(r.windows(4).any(|w| w == ["movlb 2", "movf U, w", "movlb 0", "addwf X, f"]), "{r:?}");
    }

    #[test]
    fn small_rewrites_of_adjacent_instructions() {
        // movf/addlw 1 is incf into W; op into W then a store back is op into the byte; a self-copy goes.
        let r = run(&[ins("movf X, w, c"), ins("addlw 0x01"), ins("movwf Y, c"), Item::Fence]);
        assert_eq!(r, ["incf X, w, c", "movwf Y, c", "--"]);
        let r = run(&[
            ins("movf Y, w, c"),
            ins("addwf X, w, c"),
            ins("movwf X, c"),
            Item::Fence,
            ins("movlw 1"),
            ins("movwf Y, c"),
            Item::Fence,
        ]);
        assert_eq!(r[..2], ["movf Y, w, c", "addwf X, f, c"]);
        // W is read afterwards: the pair stays.
        let r = run(&[ins("movf Y, w, c"), ins("addwf X, w, c"), ins("movwf X, c"), ins("movwf Y+1, c"), Item::Fence]);
        assert_eq!(r[..3], ["movf Y, w, c", "addwf X, w, c", "movwf X, c"]);
    }

    #[test]
    fn branch_to_a_return_is_a_return() {
        let r = run(&[
            ins("movf X, f, c"),
            Item::Br(Cc::Z, "_L1".into()),
            ins("clrf Y, c"),
            Item::Br(Cc::Always, "_L2".into()),
            Item::Label("_L1".into()),
            ins("setf Y, c"),
            Item::Label("_L2".into()),
            ins("return"),
        ]);
        assert_eq!(r.iter().filter(|t| *t == "return").count(), 2, "{r:?}");
    }
    fn env2() -> Env {
        let mut e = env();
        for (n, a, b) in [("P", 0x20, 2), ("S", 0x22, 2), ("R", 0x24, 2), ("ARR", 0x30, 4)] {
            e.plain.insert(n.to_string(), (a, b));
        }
        e
    }

    fn run2(src: &[Item], e: &Env) -> Vec<String> {
        optimise(src.to_vec(), e)
            .iter()
            .map(|i| match i {
                Item::Ins(t) => t.to_string(),
                Item::Label(l) => format!("{l}:"),
                Item::Br(cc, l) => format!("br{cc:?} {l}"),
                Item::Call(l) => format!("call {l}"),
                Item::Fence => "--".into(),
                _ => "?".into(),
            })
            .collect()
    }

    #[test]
    fn value_built_in_scratch_is_built_in_its_destination() {
        let mut e = env2();
        e.keep_writes = true;
        let src = [ins("movff X, __A0"), ins("movf Y, w, c"), ins("addwf __A0, f, c"), ins("movff __A0, R"), Item::Fence];
        assert_eq!(run2(&src, &e), ["movff X, R", "movf Y, w, c", "addwf R, f, c", "--"]);
        // The destination is read in between: the copy stays.
        let src = [ins("movff X, __A0"), ins("movf R, w, c"), ins("addwf __A0, f, c"), ins("movff __A0, R"), Item::Fence];
        assert!(run2(&src, &e).contains(&"movff __A0, R".to_string()));
        // A variable an interrupt handler can see never holds the half-built value.
        e.shared.insert("R".into());
        let src = [ins("movff X, __A0"), ins("movf Y, w, c"), ins("addwf __A0, f, c"), ins("movff __A0, R"), Item::Fence];
        assert!(run2(&src, &e).contains(&"movff __A0, R".to_string()));
    }

    #[test]
    fn a_variable_that_is_only_a_copy_is_read_from_its_source() {
        let e = env2();
        let user = Item::Raw("lfsr 0, X+Y+R".into());
        // P is a copy of S (an inlined ByVal parameter): its reads take S, the copies go.
        let src = [
            user.clone(),
            ins("movff S, P"),
            ins("movff S+1, P+1"),
            Item::Fence,
            ins("movf P, w, c"),
            ins("addwf R, f, c"),
            ins("movf P+1, w, c"),
            ins("addwfc R+1, f, c"),
            Item::Fence,
        ];
        let r = run2(&src, &e);
        assert_eq!(r[1..], ["--", "movf S, w, c", "addwf R, f, c", "movf S+1, w, c", "addwfc R+1, f, c", "--"]);
        // The source changes before the read: nothing moves.
        let src =
            [user.clone(), ins("movff S, P"), Item::Fence, ins("incf S, f, c"), ins("movf P, w, c"), ins("addwf R, f, c"), Item::Fence];
        assert!(run2(&src, &e).contains(&"movf P, w, c".to_string()));
        // A user routine is called in between (it may write S): nothing moves.
        let src = [
            user.clone(),
            ins("movff S, P"),
            Item::Fence,
            Item::Call("K_F".into()),
            ins("movf P, w, c"),
            ins("addwf R, f, c"),
            Item::Fence,
        ];
        assert!(run2(&src, &e).contains(&"movf P, w, c".to_string()));
        // A store through an FSR reaches S only when its address is taken somewhere.
        let src =
            [user.clone(), ins("movff S, P"), Item::Fence, ins("clrf INDF0, c"), ins("movf P, w, c"), ins("addwf R, f, c"), Item::Fence];
        assert!(run2(&src, &e).contains(&"movf S, w, c".to_string()));
        let src = [
            user.clone(),
            ins("lfsr 1, S"),
            ins("movff S, P"),
            Item::Fence,
            ins("clrf INDF1, c"),
            ins("movf P, w, c"),
            ins("addwf R, f, c"),
            Item::Fence,
        ];
        assert!(run2(&src, &e).contains(&"movf P, w, c".to_string()));
        // P is written a second time: it is not a plain copy.
        let src = [
            user.clone(),
            ins("movff S, P"),
            Item::Fence,
            ins("movf P, w, c"),
            ins("addwf R, f, c"),
            ins("clrf P, c"),
            ins("movf P, w, c"),
            ins("addwf R, f, c"),
            Item::Fence,
        ];
        assert!(run2(&src, &e).contains(&"movff S, P".to_string()));
        // A label inside the region that code outside it branches to is another way in.
        let src = [
            user,
            Item::Br(Cc::Z, "_L9".into()),
            ins("movff S, P"),
            Item::Fence,
            Item::Label("_L9".into()),
            ins("movf P, w, c"),
            ins("addwf R, f, c"),
            Item::Fence,
        ];
        assert!(run2(&src, &e).contains(&"movf P, w, c".to_string()));
    }
    #[test]
    fn equal_tails_keep_one_copy() {
        let e = env2();
        let user = Item::Raw("lfsr 0, X+Y+R+S+P".into());
        // Two arms that end with the same two instructions and the same branch.
        let src = [
            user.clone(),
            ins("movf X, f, c"),
            Item::Br(Cc::Z, "_L1".into()),
            ins("incf P, f, c"),
            ins("clrf S, c"),
            ins("setf R, c"),
            Item::Br(Cc::Always, "_L9".into()),
            Item::Label("_L1".into()),
            ins("decf P, f, c"),
            ins("clrf S, c"),
            ins("setf R, c"),
            Item::Br(Cc::Always, "_L9".into()),
            Item::Label("_L2".into()),
            ins("nop"),
            Item::Label("_L9".into()),
            ins("return"),
        ];
        let r = run2(&src, &e);
        assert_eq!(r.iter().filter(|t| *t == "clrf S, c").count(), 1, "{r:?}");
        assert_eq!(r.iter().filter(|t| *t == "setf R, c").count(), 1, "{r:?}");
        // Not under Optimize = Speed.
        let mut sp = env2();
        sp.speed = true;
        let r = run2(&src, &sp);
        assert_eq!(r.iter().filter(|t| *t == "clrf S, c").count(), 2, "{r:?}");
        // A run that starts right after a skip is not cut there.
        let src = [
            user,
            ins("movf X, f, c"),
            Item::Br(Cc::Z, "_L1".into()),
            ins("btfsc P, 0, c"),
            ins("clrf S, c"),
            Item::Br(Cc::Always, "_L9".into()),
            Item::Label("_L1".into()),
            ins("btfsc P, 1, c"),
            ins("clrf S, c"),
            Item::Br(Cc::Always, "_L9".into()),
            Item::Label("_L2".into()),
            ins("nop"),
            Item::Label("_L9".into()),
            ins("return"),
        ];
        let r = run2(&src, &e);
        assert_eq!(r.iter().filter(|t| *t == "clrf S, c").count(), 2, "{r:?}");
    }
    #[test]
    fn the_new_passes_leave_what_a_skip_passes_over() {
        let e = env2();
        let user = Item::Raw("lfsr 1, X+Y+R+S+P".into());
        // A clear behind a skip does not make the byte a known zero.
        let src = [user.clone(), ins("btfsc P, 0, c"), ins("clrf S, c"), ins("movff S, R"), Item::Fence];
        assert!(run2(&src, &e).contains(&"movff S, R".to_string()));
        // An access behind a skip does not take the pointer step.
        let src = [
            user.clone(),
            ins("btfsc P, 0, c"),
            ins("clrf INDF0, c"),
            ins("movf POSTINC0, w, c"),
            ins("movlw 1"),
            ins("movwf R, c"),
            Item::Fence,
        ];
        let r = run2(&src, &e);
        assert!(r.contains(&"clrf INDF0, c".to_string()) && r.contains(&"movf POSTINC0, w, c".to_string()), "{r:?}");
        // A pair whose first instruction is behind a skip is not merged, and a dead load there stays.
        let src = [user.clone(), ins("movf Y, w, c"), ins("btfsc P, 0, c"), ins("addwf X, w, c"), ins("movwf X, c"), Item::Fence];
        let r = run2(&src, &e);
        assert!(r.contains(&"addwf X, w, c".to_string()) && r.contains(&"movwf X, c".to_string()), "{r:?}");
        let src = [user, ins("btfsc P, 0, c"), ins("movlw 3"), ins("movlw 4"), ins("movwf R, c"), Item::Fence];
        let r = run2(&src, &e);
        assert!(r.contains(&"movlw 3".to_string()), "{r:?}");
    }
    #[test]
    fn tails_of_two_routines_are_not_shared() {
        let e = env2();
        let src = [
            Item::Raw("lfsr 0, X+Y+R+S+P".into()),
            Item::Label("K_ONE".into()),
            ins("movlw 5"),
            ins("movwf S, c"),
            ins("return"),
            Item::Label("K_TWO".into()),
            ins("incf P, f, c"),
            ins("movlw 5"),
            ins("movwf S, c"),
            ins("return"),
        ];
        let r = run2(&src, &e);
        assert_eq!(r.iter().filter(|t| *t == "movwf S, c").count(), 2, "{r:?}");
    }

    /// A dense `Select`: `addwf PCL` (or `brw`) then a run of `bra`. Control reaches each entry by the jump.
    fn table(arm_a: Vec<Item>, arm_b: Vec<Item>, join: Vec<Item>) -> Vec<Item> {
        let mut v = vec![ins("addwf PCL, f, c"), ins("bra _L1"), ins("bra _L2"), Item::Keep(false), Item::Label("_L1".into())];
        v.extend(arm_a);
        v.extend([Item::Br(Cc::Always, "_L3".into()), Item::Label("_L2".into())]);
        v.extend(arm_b);
        v.push(Item::Label("_L3".into()));
        v.extend(join);
        v
    }

    #[test]
    fn a_return_reached_in_another_routines_code_counts_for_the_caller() {
        // `C_b` branches to a local label inside `C_c`, where bank 2 joins bank 1 before the `return`. So the bank after
        // `call C_b` is not known, and the `movlb 1` there stays.
        let l = |t: &str| Item::Label(t.into());
        let mut s = vec![
            l("C_main"),
            Item::Call("C_b".into()),
            ins("movlb 1"),
            ins("movf X, w, b"),
            ins("return"),
            l("C_b"),
            ins("movlb 1"),
            Item::Br(Cc::Z, "_L1".into()),
            ins("return"),
            l("C_c"),
            ins("movlb 2"),
            l("_L1"),
            ins("return"),
        ];
        pass_redundant_movlb_flow(&mut s);
        assert_eq!(s.iter().filter(|i| matches!(i, Item::Ins(t) if t == "movlb 1")).count(), 2, "{:?}", texts(&s));
    }

    #[test]
    fn a_skip_onto_the_next_routine_counts_its_bank_for_the_caller() {
        // `C_a` ends in a skip over a `bra`: taken, it runs on into `C_b`, which leaves bank 2. `C_x` leaves bank 1. So the
        // bank after `call C_a` is not known.
        let l = |t: &str| Item::Label(t.into());
        let mut s = vec![
            l("C_main"),
            Item::Call("C_a".into()),
            ins("movlb 1"),
            ins("movf X, w, b"),
            ins("return"),
            l("C_a"),
            ins("btfsc F, 0, c"),
            Item::Br(Cc::Always, "C_x".into()),
            l("C_b"),
            ins("movlb 2"),
            ins("return"),
            l("C_x"),
            ins("movlb 1"),
            ins("return"),
        ];
        pass_redundant_movlb_flow(&mut s);
        assert_eq!(s.iter().filter(|i| matches!(i, Item::Ins(t) if t == "movlb 1")).count(), 2, "{:?}", texts(&s));
    }

    #[test]
    fn a_bank_change_in_an_arm_only_the_table_reaches_is_seen_at_the_join() {
        // Only entry 1 (not the fall-through) leads to `_L2`. If the second arm were taken for unreachable, `_L3` would
        // be thought to hold bank 3 and the `movlb 3` there would go.
        let mut s = vec![ins("movlb 2")];
        s.extend(table(vec![ins("movlb 3")], vec![], vec![ins("movlb 3"), ins("movf X, w, b"), ins("return")]));
        pass_redundant_movlb_flow(&mut s);
        assert_eq!(s.iter().filter(|i| matches!(i, Item::Ins(t) if t == "movlb 3")).count(), 2, "{:?}", texts(&s));
        // Both arms leave bank 3 (the second one is entered by the table too): the `movlb 3` at the join is redundant.
        let mut s = vec![ins("movlb 2")];
        s.extend(table(vec![ins("movlb 3")], vec![ins("movlb 3")], vec![ins("movlb 3"), ins("movf X, w, b"), ins("return")]));
        assert!(pass_redundant_movlb_flow(&mut s));
        assert_eq!(s.iter().filter(|i| matches!(i, Item::Ins(t) if t == "movlb 3")).count(), 2, "{:?}", texts(&s));
    }

    #[test]
    fn a_pointer_changed_in_an_arm_only_the_table_reaches_is_seen_at_the_join() {
        let mut s = vec![ins("lfsr 0, X")];
        s.extend(table(vec![], vec![ins("lfsr 0, Y")], vec![ins("lfsr 0, X"), ins("movf INDF0, w, c"), ins("return")]));
        assert!(!pass_lfsr_flow(&mut s), "{:?}", texts(&s));
        // Neither arm touches it: the pointer is known at the join, and the table does not make every label unknown.
        let mut s = vec![ins("lfsr 0, X")];
        s.extend(table(vec![], vec![], vec![ins("lfsr 0, X"), ins("movf INDF0, w, c"), ins("return")]));
        assert!(pass_lfsr_flow(&mut s), "{:?}", texts(&s));
    }

    fn rotate_src(extra: &[Item]) -> Vec<Item> {
        let mut v: Vec<Item> =
            ["movf X, w, c", "addwf Y, w, c", "movwf Z, c", "movf X+1, w, c", "addwfc Y+1, w, c", "movwf Z+1, c"].map(ins).to_vec();
        v.push(Item::Fence);
        v.extend(["movff Y, X", "movff Y+1, X+1"].map(ins));
        v.push(Item::Fence);
        v.extend(["movff Z, Y", "movff Z+1, Y+1"].map(ins));
        v.extend_from_slice(extra);
        v
    }

    #[test]
    fn three_variable_rotate_goes_a_byte_at_a_time() {
        let mut src = rotate_src(&[]);
        src.insert(0, Item::Label("L".into()));
        let got = run_alone(&src);
        assert_eq!(
            got,
            [
                "L:",
                "movf X, w, c",
                "addwf Y, w, c",
                "movff Y, X",
                "movwf Y, c",
                "movf X+1, w, c",
                "addwfc Y+1, w, c",
                "movff Y+1, X+1",
                "movwf Y+1, c"
            ]
        );
    }

    #[test]
    fn three_variable_rotate_keeps_a_temporary_that_is_read_later() {
        let mut src = rotate_src(&[ins("movf Z, w, c"), ins("movwf X, c")]);
        src.insert(0, Item::Label("L".into()));
        let got = run_alone(&src);
        assert!(got.iter().any(|t| t == "movwf Z, c"), "{got:?}");
    }
}
