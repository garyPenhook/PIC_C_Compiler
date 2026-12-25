//! PIC18 code generator: IR in, pic-as assembly out.
//!
//! Value model. An expression of 8 bits is evaluated into `WREG`; wider ones into the
//! accumulator `__A0..__A3` (little endian). `__B`, `__C` and `__D` are the second operand,
//! remainder and counter registers of the multiply/divide/shift helpers. All four live in the
//! Access Bank and are only allocated when used. Every routine owns a temporary area (spills of
//! partial results) in its static frame, so a call can never clobber its caller's temporaries.
//!
//! Layout. The generator runs twice. The first run only counts how often each object is used
//! (weighted by loop depth) and how large each temporary area gets; `plan_layout` then assigns
//! addresses, hottest objects first into the Access Bank; the second run emits final code with
//! exact bank-select decisions.

use crate::asm::{Assembled, Cc, Ins, Item, assemble, words_of, words_of16};
use crate::diag::Span;
use crate::fxhash::{HashMap, HashSet};
use crate::ir::*;
use crate::types::Ty;
use std::collections::{BTreeMap, BTreeSet};

/// The most words a constant shift is written out to when speed is asked for, before it becomes a loop.
const UNROLL: u32 = 21;

// ---- layout ------------------------------------------------------------------------------

/// What the code generator needs to know about the device's RAM.
#[derive(Clone, Debug)]
pub struct Target {
    /// Usable general-purpose RAM ranges `[start, end)` outside the Access Bank, in order.
    pub ram: Vec<(u32, u32)>,
    /// Access Bank RAM `[start, end)`.
    pub access: (u32, u32),
    /// The Access Bank's SFR half `[start, end)`. It is the top of the SFR space on the Q10 and sits
    /// below the Access RAM on the Q41, so a lower address is not necessarily in the Access Bank.
    pub access_sfr: (u32, u32),
    pub sfr: HashMap<String, u32>,
    /// The interrupt controller saves WREG, STATUS, BSR, FSR0..2, PROD and PCLAT itself, on two
    /// levels (VIC, `SHADCON`), and `RETFIE, FAST` restores all of them.
    pub hw_context: bool,
    /// IPEN: register and bit. INTCON bit 5 on the Q10 (DS40002043F p.198), RCON bit 7 on the PIC18(L)F2x/4xK22, whose INTCON bit 5 is
    /// TMR0IE (DS40001412H Registers 4-1 and 9-1 p.56, 109). `None` keeps INTCON bit 5.
    pub ipen: Option<(String, u8)>,
    /// PIC18 program memory in bytes (the enhanced mid-range keeps its size in `pic16`); 0 = not checked.
    pub prog_bytes: u32,
    /// Highest data address plus one; `movff` reaches only the first 4096 bytes (`movffl` beyond).
    pub data_top: u32,
    /// Levels of the hardware return stack.
    pub hw_stack: u32,
    /// Bytes of the software stack that holds the frames and return addresses of recursive routines; `None` gives
    /// room for `SOFT_LEVELS` levels of the deepest frame.
    pub soft_stack: Option<u32>,
    /// Assembly modules are linked with the program, and their data goes in the RAM the program leaves free.
    pub linked_modules: bool,
    /// The stack-overflow flag (register and bit, from the device's own bit names) a software-stack overflow sets
    /// before its `RESET`, as a hardware-stack overflow would; `None` when the part names none.
    pub stkovf: Option<(String, u8)>,
    /// Optimise (`-O0` turns it off, giving the reference build for differential tests).
    pub opt: bool,
    /// Keep stores to variables nothing reads (`--keep-vars`).
    pub keep_vars: bool,
    /// Source file name per `Span::file` id; when set every statement is preceded by a `#line` (or `.loc`) mark. The
    /// marks can keep a peephole pass from matching, so the code that is built comes from a run without them (`lines`)
    /// directive so pic-as writes DWARF line information for the source.
    pub debug_files: Vec<String>,
    /// Set for the enhanced mid-range core (PIC16F1xxxx): banked 80-byte RAM blocks, 14-bit program words.
    pub pic16: Option<Pic16Mem>,
    /// Set for the dsPIC33 core: data RAM and program memory of the part.
    pub dspic: Option<DspicMem>,
}

/// Memory facts of a dsPIC33 part that its code generator needs.
#[derive(Clone, Debug)]
pub struct DspicMem {
    /// General-purpose RAM `[start, end)` in data addresses.
    pub ram: (u32, u32),
    /// Program memory in instruction words (the part's program size is in address units, two per instruction).
    pub prog_words: u32,
    /// Interrupt sources that have a vector, named as in the linker script (`T1` is `__T1Interrupt`), from the `IFSx` flags.
    pub vectors: Vec<String>,
}

/// Memory facts of an enhanced mid-range part that the PIC16 code generator needs.
#[derive(Clone, Debug)]
pub struct Pic16Mem {
    /// General-purpose RAM blocks `[start, end)` in data addresses (`bank * 128 + offset`), lowest first, common RAM left out.
    pub gpr: Vec<(u32, u32)>,
    /// Common RAM, visible from every bank.
    pub common: (u32, u32),
    /// Program memory in words.
    pub prog_words: u32,
    /// Data addresses `[start, end)` that objects placed with `__at` occupy: nothing else is put there.
    pub reserved: Vec<(u32, u32)>,
}

#[derive(Clone, Debug, Default)]
pub struct Layout {
    /// Address of each object (user variables, then scratch, then temporary areas, then the
    /// context save areas).
    pub addr: Vec<Option<u32>>,
    /// Bytes allocated to each object.
    pub size: Vec<u32>,
}

/// An allocatable object.
#[derive(Clone, Debug)]
pub struct Obj {
    pub name: String,
    pub bytes: u32,
    pub weight: u64,
    pub force_access: bool,
    /// Zero-initialised at start-up (user variables only).
    pub zero: bool,
    /// The routine whose frame this object belongs to. Objects of two routines that are never
    /// live together may share addresses; `None` objects (globals, scratch, the main program's
    /// own storage) are exclusive.
    pub owner: Option<usize>,
    /// The program takes the object's address: it never starts at address 0, which a null data pointer holds (C99 6.3.2.3).
    pub addressed: bool,
}

const SCRATCH: [&str; 4] = ["A", "B", "C", "D"];

mod float;

/// Which pairs of routines can never be live at once: neither one can reach the other through
/// the call graph (`calls[f]` lists the routines `f` calls directly; the last entry is the main
/// program). Indexed `[f][g]`.
///
/// An interrupt handler (`isr[f]`) can run at any moment, so it is independent of nothing.
pub fn independent(calls: &[BTreeSet<FuncId>], isr: &[bool]) -> Vec<Vec<bool>> {
    let n = calls.len();
    let mut reach = vec![vec![false; n]; n];
    for f in 0..n {
        let mut stack: Vec<usize> = calls[f].iter().copied().collect();
        while let Some(g) = stack.pop() {
            if !reach[f][g] {
                reach[f][g] = true;
                stack.extend(calls[g].iter().copied());
            }
        }
    }
    (0..n).map(|f| (0..n).map(|g| f != g && !reach[f][g] && !reach[g][f] && !isr[f] && !isr[g]).collect()).collect()
}

/// `calls` (one entry per routine, then the main program) with the calls a routine whose address is taken can get through
/// that address: from every routine with an `Asm` block, and from the main program when
/// it has an `Asm` block. Such a call has no edge of its own, so without these the routine's frame could share RAM with
/// the frame of the routine that calls it. Used for the frame layout only (the stack depth counts direct calls).
pub fn with_indirect_calls(p: &Program, calls: &[BTreeSet<FuncId>]) -> Vec<BTreeSet<FuncId>> {
    let mut out = calls.to_vec();
    let targets = crate::opt::address_taken(p);
    if targets.is_empty() {
        return out;
    }
    let has_asm = |b: &[S]| {
        let mut lines = Vec::new();
        crate::opt::collect_asm(b, &mut lines);
        !lines.is_empty()
    };
    let n = p.funcs.len();
    for (i, set) in out.iter_mut().enumerate() {
        let can = if i < n { has_asm(&p.funcs[i].body) } else { i == n && has_asm(&p.main.body) };
        if can {
            set.extend(targets.iter().copied());
        }
    }
    out
}

/// A run of RAM being filled by `plan_layout`.
struct Region {
    lo: u32,
    hi: u32,
    /// Placed blocks: start, length, owner.
    placed: Vec<(u32, u32, Option<usize>)>,
}

/// A chain of equality tests on one Byte that is dense enough for a jump table (see `Gen::dense_switch`).
pub(crate) struct Dense<'a> {
    pub subject: &'a Place,
    pub signed: bool,
    /// The lowest value as a byte: the table starts there.
    pub lo_byte: u32,
    /// Entries in the table: the span from the lowest value to the highest.
    pub n: usize,
    /// Entry `j` holds the first arm that names the value `lo + j`.
    pub slots: Vec<Option<usize>>,
}

/// Whether the arms are a dense value dispatch on one Byte variable. `unfit` says which variables must not be read
/// once (volatile ones, and those reached through a pointer). The cost is the code that would be written either way:
/// the dispatch and the table against two words a test (`xorlw`, `bnz`) on the PIC18 and three on the 16F, where the
/// branch is a skip and a `bra`; under `Optimize = Speed` the constant time is worth one more word a value.
pub(crate) fn dense_shape<'a>(arms: &'a [(Ex, Vec<S>)], pic16: bool, speed: bool, unfit: &dyn Fn(VarId) -> bool) -> Option<Dense<'a>> {
    let mut subject: Option<&Place> = None;
    let mut vals: Vec<(usize, i32)> = Vec::new();
    let mut signed = false;
    for (a, (c, _)) in arms.iter().enumerate() {
        let mut found = Vec::new();
        if !eq_values(c, &mut subject, &mut signed, &mut found) {
            return None;
        }
        vals.extend(found.into_iter().map(|v| (a, v)));
    }
    let subject = subject?;
    let Base::Var(v) = subject.base else { return None };
    if unfit(v) {
        return None;
    }
    let lo = vals.iter().map(|x| x.1).min()?;
    let hi = vals.iter().map(|x| x.1).max()?;
    let n = (hi - lo + 1) as usize;
    let mut distinct: Vec<i32> = vals.iter().map(|x| x.1).collect();
    distinct.sort_unstable();
    distinct.dedup();
    let count = distinct.len();
    let lo_byte = (lo & 0xFF) as u32;
    let switch_words = n + if pic16 { 5 } else { 6 } + usize::from(lo_byte != 0);
    let chain_words = count * if pic16 { 3 } else { 2 } + if speed { count } else { 0 };
    if count < 4 || n > 100 || switch_words >= chain_words {
        return None;
    }
    let mut slots: Vec<Option<usize>> = vec![None; n];
    for &(a, v) in &vals {
        let j = (v - lo) as usize;
        if slots[j].is_none() {
            slots[j] = Some(a);
        }
    }
    Some(Dense { subject, signed, lo_byte, n, slots })
}

/// Words an item can occupy at most once the assembler has picked the long forms of its branches.
pub(crate) fn largest_words(it: &Item, pic16: bool) -> u32 {
    match it {
        Item::Ins(t) | Item::Raw(t) => {
            if pic16 {
                words_of16(t)
            } else {
                words_of(t)
            }
        }
        Item::Br(..) => 4,
        Item::SkipBr(..) => 5,
        Item::Call(_) => 2,
        Item::Data(b) => b.len() as u32,
        Item::Fit(_) => 128,
        Item::Label(_) | Item::Comment(_) | Item::Fence | Item::Keep(_) | Item::Org(_) => 0,
    }
}

/// A `bra` of a jump table reaches only so far (16F: -256..255 words, PIC18: -1024..1023). `table..table_end` are the
/// `bra` entries; the code from the table to a target is measured at its largest (`words`), with room for the stubs,
/// and a target that may be out of reach is entered through a stub: a `Br` (which the assembler sizes) right after
/// the table (after the `Keep(false)` that closes it). `fresh` makes the stubs' labels.
pub(crate) fn add_table_stubs(
    items: &mut Vec<Item>,
    table: usize,
    table_end: usize,
    targets: &[String],
    reach: u32,
    words: &dyn Fn(&Item) -> u32,
    fresh: &mut dyn FnMut() -> String,
) {
    let mut stubs: Vec<(String, String)> = Vec::new();
    for target in targets {
        let suffix = format!(" {target}");
        if stubs.iter().any(|s| s.1 == *target)
            || !items[table..table_end].iter().any(|it| matches!(it, Item::Ins(t) if t.ends_with(&suffix)))
        {
            continue;
        }
        let Some(at) = (table_end..items.len()).find(|&k| matches!(&items[k], Item::Label(l) if l == target)) else { continue };
        let far: u32 = items[table..at].iter().map(words).sum::<u32>() + 4 * (targets.len() as u32 + 1);
        if far > reach {
            stubs.push((fresh(), target.clone()));
        }
    }
    if stubs.is_empty() {
        return;
    }
    for it in &mut items[table..table_end] {
        if let Item::Ins(t) = it
            && let Some(s) = stubs.iter().find(|s| t.ends_with(&format!(" {}", s.1)))
        {
            *t = Ins::new(format!("bra {}", s.0));
        }
    }
    let code: Vec<Item> =
        stubs.iter().flat_map(|(stub, target)| [Item::Label(stub.clone()), Item::Br(Cc::Always, target.clone())]).collect();
    let after = items[table_end..].iter().position(|it| matches!(it, Item::Keep(false))).map_or(table_end, |k| table_end + k + 1);
    items.splice(after..after, code);
}

/// The values of an `Eq` test (or several, joined by `OrElse`) of one Byte place against constants, as the signed or
/// unsigned values they stand for. False when the condition is anything else or tests another place.
fn eq_values<'a>(e: &'a Ex, subject: &mut Option<&'a Place>, signed: &mut bool, out: &mut Vec<i32>) -> bool {
    match &e.k {
        ExK::OrElse(a, b) => eq_values(a, subject, signed, out) && eq_values(b, subject, signed, out),
        ExK::Cmp(CmpKind::Eq, l, r) => {
            let (load, c) = match (&l.k, &r.k) {
                (ExK::Load(_), ExK::Const(c)) => (&**l, *c),
                (ExK::Const(c), ExK::Load(_)) => (&**r, *c),
                _ => return false,
            };
            let ExK::Load(p) = &load.k else { return false };
            if load.w != 8 || p.bytes() != 1 || p.bit.is_some() || p.idx.is_some() || p.dbit.is_some() || p.indirect() {
                return false;
            }
            if subject.is_some_and(|q| q != p) {
                return false;
            }
            *subject = Some(p);
            *signed = load.signed;
            out.push(if load.signed { i32::from(c as u8 as i8) } else { (c & 0xFF) as i32 });
            true
        }
        _ => false,
    }
}

/// For `bit = c`, `c = bit` or `bit <> c` with `c` 0 or 1: the bit's place and whether the
/// comparison is true when the bit is set.
fn bit_compare<'a>(k: CmpKind, l: &'a Ex, r: &'a Ex) -> Option<(&'a Place, bool)> {
    if !matches!(k, CmpKind::Eq | CmpKind::Ne) {
        return None;
    }
    let (bit, c) = match (&l.k, &r.k) {
        (ExK::Load(p), ExK::Const(c)) | (ExK::Const(c), ExK::Load(p)) => (p, *c),
        _ => return None,
    };
    if bit.bit.is_none() || bit.indirect() || c > 1 {
        return None;
    }
    Some((bit, (k == CmpKind::Eq) == (c == 1)))
}

/// A test of bits of an object: the place, the mask bytes that are not zero and whether it is `<> 0`.
type AndTest<'a> = (&'a Place, Vec<(u32, u8)>, bool);

/// `(x And K) = 0` / `<> 0` where `x` is a directly addressed, zero-extended integer: the place,
/// the bytes of `K` that are not zero as `(byte index, mask)`, and whether the test is `<> 0`.
pub(crate) fn and_test<'a>(k: CmpKind, l: &'a Ex, r: &'a Ex) -> Option<AndTest<'a>> {
    if !matches!(k, CmpKind::Eq | CmpKind::Ne) {
        return None;
    }
    let (and, zero) = match (&l.k, &r.k) {
        (ExK::Bin(..), ExK::Const(z)) => (l, *z),
        (ExK::Const(z), ExK::Bin(..)) => (r, *z),
        _ => return None,
    };
    let ExK::Bin(BinKind::And, a, b) = &and.k else { return None };
    if zero != 0 {
        return None;
    }
    let (x, c) = match (&a.k, &b.k) {
        (_, ExK::Const(c)) => (&**a, *c),
        (ExK::Const(c), _) => (&**b, *c),
        _ => return None,
    };
    // Look through a widening of an unsigned operand: the extra bytes are zero.
    let x = match &x.k {
        ExK::Conv(inner) if !inner.signed && inner.w <= x.w => &**inner,
        _ => x,
    };
    let ExK::Load(p) = &x.k else { return None };
    if p.is_bit() || p.indirect() || (x.signed && x.w < and.w) {
        return None;
    }
    let n = p.bytes();
    let bytes: Vec<(u32, u8)> = (0..n.min(4)).map(|i| (i, (c >> (8 * i)) as u8)).filter(|&(_, m)| m != 0).collect();
    if bytes.is_empty() {
        return None;
    }
    Some((p, bytes, k == CmpKind::Ne))
}

impl Region {
    /// The lowest start where `n` bytes fit without clobbering a block that can be live at the
    /// same time as `owner`. With `one_bank` the bytes stay inside one 256-byte bank, so a single
    /// BSR value covers them.
    fn find(&self, n: u32, owner: Option<usize>, one_bank: bool, indep: &[Vec<bool>], addressed: bool) -> Option<u32> {
        let mut cands: Vec<u32> = vec![self.lo, self.lo + 1];
        for &(s, l, _) in &self.placed {
            cands.push(s);
            cands.push(s + l);
        }
        if one_bank {
            let mut b = (self.lo >> 8) + 1;
            while (b << 8) < self.hi {
                cands.push(b << 8);
                b += 1;
            }
        }
        cands.sort_unstable();
        cands.dedup();
        cands.into_iter().find(|&c| {
            c >= self.lo
                && !(addressed && c == 0)
                && c + n <= self.hi
                && (!one_bank || if n <= 256 { (c >> 8) == ((c + n - 1) >> 8) } else { c & 0xFF == 0 })
                && self.placed.iter().all(|&(s, l, o)| c + n <= s || s + l <= c || matches!((owner, o), (Some(a), Some(b)) if indep[a][b]))
        })
    }
}

pub fn plan_layout(objs: &[Obj], tgt: &Target, indep: &[Vec<bool>], reserved: &[(u32, u32)]) -> Result<Layout, String> {
    let mut addr: Vec<Option<u32>> = vec![None; objs.len()];
    let mut access = Region { lo: tgt.access.0, hi: tgt.access.1, placed: Vec::new() };
    let mut banks: Vec<Region> = tgt.ram.iter().map(|&(lo, hi)| Region { lo, hi, placed: Vec::new() }).collect();
    // RAM the program's objects at fixed addresses occupy is taken before anything is placed (an owner of `None` clashes
    // with every object)
    for &(s, e) in reserved {
        for r in std::iter::once(&mut access).chain(banks.iter_mut()) {
            let (a, b) = (s.max(r.lo), e.min(r.hi));
            if a < b {
                r.placed.push((a, b - a, None));
            }
        }
    }
    // Scratch first, in order, so the helpers' registers sit at fixed low addresses.
    for (i, o) in objs.iter().enumerate() {
        if o.force_access && o.bytes > 0 {
            let Some(a) = access.find(o.bytes, None, false, indep, false) else {
                return Err("out of Access Bank RAM for compiler scratch registers".into());
            };
            addr[i] = Some(a);
            access.placed.push((a, o.bytes, None));
        }
    }
    let mut order: Vec<usize> = (0..objs.len()).filter(|&i| !objs[i].force_access && objs[i].bytes > 0).collect();
    // Densest first: uses per byte, so a large object (the string-literal image, a buffer) used a few times does
    // not take the Access Bank from many small, often used variables (cross-multiplied, no division).
    order.sort_by(|&x, &y| {
        let dx = objs[x].weight as u128 * objs[y].bytes as u128;
        let dy = objs[y].weight as u128 * objs[x].bytes as u128;
        dy.cmp(&dx).then(objs[y].weight.cmp(&objs[x].weight)).then(x.cmp(&y))
    });
    // Hot objects go into the Access Bank while it has room; the rest are banked. Either way an
    // object may sit on top of a frame that is never live at the same time.
    for &i in &order {
        let o = &objs[i];
        if let Some(a) = access.find(o.bytes, o.owner, false, indep, o.addressed) {
            addr[i] = Some(a);
            access.placed.push((a, o.bytes, o.owner));
            continue;
        }
        let mut placed = false;
        for r in banks.iter_mut() {
            if let Some(a) = r.find(o.bytes, o.owner, true, indep, o.addressed) {
                addr[i] = Some(a);
                r.placed.push((a, o.bytes, o.owner));
                placed = true;
                break;
            }
        }
        if !placed {
            return Err(format!("out of data RAM placing `{}` ({} bytes)", o.name, o.bytes));
        }
    }
    Ok(Layout { addr, size: objs.iter().map(|o| o.bytes).collect() })
}

// ---- context saving ------------------------------------------------------------------------

/// The registers the compiler uses behind the program's back. An interrupt handler saves the ones
/// its code touches; `Save(0)` saves them all.
#[derive(Clone, Debug, Default, PartialEq)]
struct Regs {
    /// Bit n: FSRn.
    fsr: u8,
    tbl: bool,
    tablat: bool,
    /// Bit 0: PRODL, bit 1: PRODH.
    prod: u8,
    /// Bytes used of `__A`..`__D`.
    scr: [u32; 4],
    /// PCLATH and PCLATU, which XC8 uses for its jump tables.
    pclat: bool,
}

impl Regs {
    fn full(scr: [u32; 4]) -> Regs {
        Regs { fsr: 0b11, tbl: true, tablat: true, prod: 3, scr, pclat: false }
    }

    fn merge(&mut self, o: &Regs) {
        self.fsr |= o.fsr;
        self.tbl |= o.tbl;
        self.tablat |= o.tablat;
        self.prod |= o.prod;
        self.pclat |= o.pclat;
        for r in 0..4 {
            self.scr[r] = self.scr[r].max(o.scr[r]);
        }
    }

    /// Notes the registers one assembly line mentions.
    fn scan(&mut self, text: &str) {
        let toks: Vec<String> =
            text.split(|c: char| c.is_whitespace() || c == ',').filter(|t| !t.is_empty()).map(|t| t.to_ascii_uppercase()).collect();
        for (i, t) in toks.iter().enumerate() {
            let t = t.as_str();
            if let Some(rest) = t.strip_prefix("__")
                && let Some(r) = rest.chars().next().and_then(|c| "ABCD".find(c))
            {
                let (num, off) = rest[1..].split_once('+').unwrap_or((&rest[1..], "0"));
                if let (Ok(n), Ok(o)) = (num.parse::<u32>(), off.parse::<u32>()) {
                    self.scr[r] = self.scr[r].max(n + o + 1);
                }
                continue;
            }
            match t {
                "FSR0L" | "FSR0H" | "INDF0" | "POSTINC0" | "POSTDEC0" | "PREINC0" | "PLUSW0" => self.fsr |= 1,
                "FSR1L" | "FSR1H" | "INDF1" | "POSTINC1" | "POSTDEC1" | "PREINC1" | "PLUSW1" => self.fsr |= 2,
                "FSR2L" | "FSR2H" | "INDF2" | "POSTINC2" | "POSTDEC2" | "PREINC2" | "PLUSW2" => self.fsr |= 4,
                "LFSR" => match toks.get(i + 1).map(|x| x.as_str()) {
                    Some("0") => self.fsr |= 1,
                    Some("1") => self.fsr |= 2,
                    Some("2") => self.fsr |= 4,
                    _ => self.fsr |= 7,
                },
                "TABLAT" => self.tablat = true,
                // Reading PCL copies the program counter's high bytes to PCLATH and PCLATU (the dense `Select` does).
                "PCL" | "PCLATH" | "PCLATU" => self.pclat = true,
                "PRODL" => self.prod |= 1,
                "PRODH" => self.prod |= 2,
                "MULWF" | "MULLW" => self.prod = 3,
                _ if t.starts_with("TBLPTR") => self.tbl = true,
                _ if t.starts_with("TBLRD") || t.starts_with("TBLWT") => {
                    self.tbl = true;
                    self.tablat = true;
                }
                _ => {}
            }
        }
    }

    /// The register symbols to copy, one byte each.
    fn syms(&self) -> Vec<String> {
        let mut v = Vec::new();
        for n in 0..3 {
            if self.fsr & (1 << n) != 0 {
                v.push(format!("FSR{n}L"));
                v.push(format!("FSR{n}H"));
            }
        }
        if self.tbl {
            v.extend(["TBLPTRL", "TBLPTRH", "TBLPTRU"].map(String::from));
        }
        if self.tablat {
            v.push("TABLAT".into());
        }
        if self.pclat {
            v.extend(["PCLATH", "PCLATU"].map(String::from));
        }
        if self.prod & 1 != 0 {
            v.push("PRODL".into());
        }
        if self.prod & 2 != 0 {
            v.push("PRODH".into());
        }
        for r in 0..4 {
            for i in 0..self.scr[r] {
                v.push(format!("__{}{}", SCRATCH[r], i));
            }
        }
        v
    }
}

/// What the first pass learned about the whole program, for the passes that emit final code.
#[derive(Default, Clone)]
struct Facts {
    /// Registers each routine's code uses, including the shared helpers it calls (but not the
    /// routines it calls).
    regs: Vec<Regs>,
    /// The call graph (the last entry is the main program).
    calls: Vec<BTreeSet<FuncId>>,
}

const CTX_BEGIN: &str = "<ctx";
const CTX_END: &str = "ctx>";

/// Registers used by `items[s..e]` and the labels it calls; context save/restore code is skipped.
fn scan_range(items: &[Item], s: usize, e: usize) -> (Regs, Vec<String>) {
    let mut r = Regs::default();
    let mut calls = Vec::new();
    let mut skip = false;
    for it in &items[s..e] {
        match it {
            Item::Comment(t) if t == CTX_BEGIN => skip = true,
            Item::Comment(t) if t == CTX_END => skip = false,
            _ if skip => {}
            Item::Ins(t) | Item::Raw(t) => r.scan(t),
            Item::Call(t) => calls.push(t.clone()),
            _ => {}
        }
    }
    (r, calls)
}

/// The error for a function that an interrupt routine reaches and the main line (or another interrupt routine) reaches too.
/// The compiler's own routines, which the program never names, are described by what they do, once for all of them.
pub(crate) fn shared_with_isr(name: &str, two_isrs: bool) -> String {
    let who = if two_isrs { "two interrupt routines" } else { "an interrupt routine and the main line" };
    let kind = if name.starts_with("__ll_") {
        Some("`long long` arithmetic")
    } else if name.starts_with("__pf_") {
        // `sprintf` formats with the same routines
        Some("`printf` or `sprintf` formatting")
    } else if name.starts_with("__f") || name == "__utof" || name == "__itof" {
        Some("`float` arithmetic")
    } else {
        None
    };
    match kind {
        Some(k) => format!(
            "{k} is done in {who}: the routines that do it keep their values in storage both would use at once; keep it in one of them"
        ),
        None => format!("'{name}' is called from {who}: its storage would be used by both at once; keep it in one of them"),
    }
}

/// The routines `f` reaches through the call graph (not `f` itself unless it is recursive).
pub(crate) fn reach_from(calls: &[BTreeSet<FuncId>], f: FuncId) -> BTreeSet<FuncId> {
    let mut seen = BTreeSet::new();
    let mut stack: Vec<FuncId> = calls[f].iter().copied().collect();
    while let Some(g) = stack.pop() {
        if seen.insert(g) {
            stack.extend(calls[g].iter().copied());
        }
    }
    seen
}

/// The routines `h` reaches, not counting what it calls inside a `Save` block that names a routine's frame (`SaveIt::Func`):
/// the block copies the frames of that routine and everything it reaches before the call and back after it, so the routine
/// may also run in the main line or under another handler. Only calls written in the handler's own body, inside such a block,
/// are left out; a call of the same routine anywhere else, or a statement this cannot split (a condition that calls, in a
/// statement that holds a `Save`), still counts.
pub(crate) fn reach_unsaved(p: &Program, calls: &[BTreeSet<FuncId>], h: FuncId) -> BTreeSet<FuncId> {
    // calls of `body` outside the top-level `Save` blocks of a routine's frame; a `Save` nested in another statement is not
    // looked for, so everything that statement calls counts
    fn outside(body: &[S], out: &mut BTreeSet<FuncId>) {
        for s in body {
            match &s.st {
                St::Save { items, .. } if items.iter().any(|i| matches!(i, SaveIt::Func(_))) => {}
                _ => stmt_calls(std::slice::from_ref(s), out),
            }
        }
    }
    let mut first = BTreeSet::new();
    match p.funcs.get(h) {
        Some(f) => outside(&f.body, &mut first),
        None => first.extend(calls[h].iter().copied()),
    }
    // calls that are not statements of the body (an `Asm` block, a routine reached through its address) stay
    let covered_only: BTreeSet<FuncId> = {
        let mut all = BTreeSet::new();
        if let Some(f) = p.funcs.get(h) {
            stmt_calls(&f.body, &mut all);
        }
        all.difference(&first).copied().collect()
    };
    let mut seen = BTreeSet::new();
    let mut stack: Vec<FuncId> = calls[h].iter().copied().filter(|c| !covered_only.contains(c)).collect();
    while let Some(g) = stack.pop() {
        if seen.insert(g) {
            stack.extend(calls[g].iter().copied());
        }
    }
    seen
}

fn compute_facts(g: &Gen, items: &[Item]) -> Facts {
    let mut helpers: HashMap<String, (Regs, Vec<String>)> = HashMap::default();
    for (name, s, e) in &g.hranges {
        helpers.insert(name.clone(), scan_range(items, *s, *e));
    }
    let mut regs = vec![Regs::default(); g.p.funcs.len() + 1];
    for (f, s, e) in &g.ranges {
        let (mut r, calls) = scan_range(items, *s, *e);
        let mut seen: BTreeSet<String> = BTreeSet::new();
        let mut stack: Vec<String> = calls.into_iter().filter(|c| helpers.contains_key(c)).collect();
        while let Some(h) = stack.pop() {
            if seen.insert(h.clone()) {
                let (hr, hc) = &helpers[&h];
                r.merge(hr);
                stack.extend(hc.iter().filter(|c| helpers.contains_key(*c)).cloned());
            }
        }
        regs[*f] = r;
    }
    // `save_block` copies the frames of everything a block can reach, a routine called through its address included.
    let calls = with_indirect_calls(g.p, &g.calls);
    if g.p.isr_callees {
        // A handler saves what the routines it calls use as well.
        for &(f, _) in &g.p.isrs {
            let mut merged = regs[f].clone();
            for c in reach_from(&calls, f) {
                merged.merge(&regs[c]);
            }
            regs[f] = merged;
        }
    }
    Facts { regs, calls }
}

// Routines called anywhere in a statement list.
fn place_calls(p: &Place, out: &mut BTreeSet<FuncId>) {
    if let Some(i) = &p.idx {
        ex_calls(i, out);
    }
}

fn src_calls(s: &StrSrc, out: &mut BTreeSet<FuncId>) {
    match s {
        StrSrc::Ram(p) => place_calls(p, out),
        StrSrc::Lit(_) => {}
        StrSrc::Char(e) => ex_calls(e, out),
        StrSrc::Cat { tmp, parts } => {
            place_calls(tmp, out);
            parts.iter().for_each(|p| src_calls(p, out));
        }
    }
}

/// The variable `e` reads when it is a plain load of (part of) one, possibly converted.
fn plain_var(e: &Ex) -> Option<VarId> {
    match &e.k {
        ExK::Conv(x) => plain_var(x),
        ExK::Load(p) if p.idx.is_none() && p.dbit.is_none() => match p.base {
            Base::Var(v) => Some(v),
            _ => None,
        },
        _ => None,
    }
}

fn ex_calls(e: &Ex, out: &mut BTreeSet<FuncId>) {
    match &e.k {
        ExK::Const(_) | ExK::FuncAddr(_) | ExK::FlashAddr(..) => {}
        ExK::Load(p) | ExK::Addr(p) => place_calls(p, out),
        ExK::Neg(x) | ExK::Com(x) | ExK::Conv(x) | ExK::NotB(x) | ExK::Abs(x) => ex_calls(x, out),
        ExK::Bin(_, a, b) | ExK::Cmp(_, a, b) | ExK::AndAlso(a, b) | ExK::OrElse(a, b) => {
            ex_calls(a, out);
            ex_calls(b, out);
        }
        ExK::Call(f, args) => {
            out.insert(*f);
            for (p, a) in args {
                place_calls(p, out);
                ex_calls(a, out);
            }
        }
        ExK::StrEq(a, b) => {
            src_calls(a, out);
            src_calls(b, out);
        }
    }
}

pub(crate) fn stmt_calls(ss: &[S], out: &mut BTreeSet<FuncId>) {
    for s in ss {
        match &s.st {
            St::Assign(p, e) => {
                place_calls(p, out);
                ex_calls(e, out);
            }
            St::Add(p, _) | St::SetBit(p, _) | St::ToggleBit(p) | St::Clear(p) | St::ClearMem(p, _) | St::Direction { place: p, .. } => {
                place_calls(p, out)
            }
            St::Copy { dst, src, .. } => {
                place_calls(dst, out);
                place_calls(src, out);
            }
            St::StrSet { dst, parts, .. } => {
                place_calls(dst, out);
                parts.iter().for_each(|p| src_calls(p, out));
            }
            St::Call(f, args) => {
                out.insert(*f);
                for (p, a) in args {
                    place_calls(p, out);
                    ex_calls(a, out);
                }
            }
            St::If(arms, other) => {
                for (c, b) in arms {
                    ex_calls(c, out);
                    stmt_calls(b, out);
                }
                stmt_calls(other, out);
            }
            St::While(c, b) | St::Repeat(b, c) => {
                ex_calls(c, out);
                stmt_calls(b, out);
            }
            St::For { var, from, limit, body, .. } => {
                place_calls(var, out);
                ex_calls(from, out);
                ex_calls(limit, out);
                stmt_calls(body, out);
            }
            St::Count { counter, body, step, .. } => {
                place_calls(counter, out);
                if let Some((p, _)) = step {
                    place_calls(p, out);
                }
                stmt_calls(body, out);
            }
            St::DelayUs(e) | St::DelayMs(e) => ex_calls(e, out),
            St::Save { body, .. } => stmt_calls(body, out),
            St::Break
            | St::Continue
            | St::Return
            | St::Goto(_)
            | St::GoSub(_)
            | St::SubRet
            | St::Label(_)
            | St::Asm(_)
            | St::Inert(_)
            | St::DelayCycles(_)
            | St::Halt
            | St::Int { .. } => {}
            St::FlashSeek(_, _, e) => {
                if let Some(e) = e {
                    ex_calls(e, out);
                }
            }
            St::FlashSeekAt(e) => ex_calls(e, out),
            St::Held(..) => {}
        }
    }
}

// ---- operands ------------------------------------------------------------------------------

#[derive(Clone, Debug)]
struct Mem {
    sym: String,
    addr: Option<u32>,
    /// Object counted when this memory is touched.
    obj: Option<usize>,
    /// A device register rather than program RAM.
    reg: bool,
}

impl Mem {
    fn at(&self, i: u32) -> Mem {
        Mem {
            sym: if i == 0 { self.sym.clone() } else { format!("{}+{}", self.sym, i) },
            addr: self.addr.map(|a| a + i),
            obj: self.obj,
            reg: self.reg,
        }
    }
}

#[derive(Clone, Debug)]
enum Bs {
    Imm(u8),
    Mem(Mem),
}

/// An operand that needs no code to read: a constant or memory, possibly zero-extended.
#[derive(Clone, Debug)]
enum Src {
    Imm(u32),
    /// Memory holding `real` bytes; higher bytes read as zero.
    Mem(Mem, u32),
}

impl Src {
    fn byte(&self, i: u32) -> Bs {
        match self {
            Src::Imm(v) => Bs::Imm(((*v >> (8 * i)) & 0xFF) as u8),
            Src::Mem(m, real) => {
                if i < *real {
                    Bs::Mem(m.at(i))
                } else {
                    Bs::Imm(0)
                }
            }
        }
    }
}

/// Whether two byte operands may be the same memory (an operand whose address is not known counts as
/// possibly the same).
fn same_mem(a: &Mem, b: &Mem) -> bool {
    let key = |m: &Mem| -> Option<(String, u32)> {
        let mut parts = m.sym.split('+');
        let base = parts.next()?.to_string();
        let mut off = 0;
        for t in parts {
            off += t.parse::<u32>().ok()?;
        }
        Some((base, off))
    };
    match (a.addr, b.addr) {
        (Some(x), Some(y)) => x == y,
        _ => key(a).zip(key(b)).is_none_or(|(x, y)| x == y),
    }
}

/// Whether the Access Bank (`access` RAM and `sfr` half) maps data address `a`.
pub fn in_access(access: (u32, u32), sfr: (u32, u32), a: u32) -> bool {
    (access.0..access.1).contains(&a) || (sfr.0..sfr.1).contains(&a)
}

/// `movff` holds two 12-bit data addresses; beyond them the three-word `movffl` is needed.
const MOVFF_REACH: u32 = 0x1000;

/// The data address an operand names (`SYM`, a number, either followed by `+n` offsets: `C_x+1`, `0x1480+2+1`), when it can
/// be told.
pub(crate) fn operand_addr(op: &str, at: &HashMap<String, u32>) -> Option<u32> {
    let num = |s: &str| match s.strip_prefix("0x").or_else(|| s.strip_prefix("0X")) {
        Some(h) => u32::from_str_radix(h, 16).ok(),
        None => s.parse::<u32>().ok(),
    };
    let mut parts = op.trim().split('+').map(str::trim);
    let base = parts.next()?;
    let mut a = num(base).or_else(|| at.get(base).copied())?;
    for o in parts {
        a += num(o)?;
    }
    Some(a)
}

/// Rewrites each `movff` that names an address past `MOVFF_REACH` as `movffl`, so that the sizes the
/// branch relaxation works with are the sizes `pic-as` really emits.
fn widen_movff(items: Vec<Item>, at: &HashMap<String, u32>) -> Vec<Item> {
    let wide = |t: &str| -> Option<String> {
        let (m, ops) = t.trim_start().split_once(char::is_whitespace)?;
        if !m.eq_ignore_ascii_case("movff") {
            return None;
        }
        let far = ops.split(',').any(|o| operand_addr(o, at).is_some_and(|a| a >= MOVFF_REACH));
        far.then(|| format!("movffl {}", ops.trim()))
    };
    items
        .into_iter()
        .map(|it| match it {
            Item::Ins(t) => Item::Ins(wide(&t).map(Ins::new).unwrap_or(t)),
            Item::Raw(t) => Item::Raw(wide(&t).map(Ins::new).unwrap_or(t)),
            other => other,
        })
        .collect()
}

fn is_access(tgt: &Target, addr: Option<u32>) -> bool {
    match addr {
        None => true,
        Some(a) => in_access(tgt.access, tgt.access_sfr, a),
    }
}

// ---- generator ---------------------------------------------------------------------------

pub struct Output {
    pub text: String,
    pub words: u32,
    pub labels: HashMap<String, u32>,
    /// Program words per function (assembly label, words).
    pub func_words: Vec<(String, u32)>,
}

pub struct FirstPass {
    pub objs: Vec<Obj>,
}

/// An expression of variables and constants with plain operators: working it out leaves FSR0 and FSR1 alone.
pub(crate) fn byte_math(e: &Ex) -> bool {
    match &e.k {
        ExK::Const(_) => true,
        ExK::Load(p) => !p.indirect() && p.bit.is_none() && !matches!(&p.base, Base::Abs { name, .. } if crate::ir::indirect_sfr(name)),
        ExK::Conv(x) | ExK::Neg(x) | ExK::Com(x) => byte_math(x),
        ExK::Bin(BinKind::Add | BinKind::Sub | BinKind::And | BinKind::Or | BinKind::Xor | BinKind::Shl | BinKind::Shr, a, b) => {
            byte_math(a) && byte_math(b)
        }
        _ => false,
    }
}

/// (table, byte offset, byte index, bytes read, the item count right after it).
type TableRead = (usize, u32, Option<Box<Ex>>, u32, usize);

struct Gen<'p> {
    p: &'p Program,
    tgt: &'p Target,
    layout: Option<&'p Layout>,
    items: Vec<Item>,
    bsr: Option<u8>,
    lbl: u32,
    uses: Vec<u64>,
    depth: u32,
    /// How many `block`s the code being generated is inside.
    block_depth: u32,
    cur: usize,
    cur_asm: String,
    temp_cur: u32,
    temp_max: Vec<u32>,
    scratch_max: [u32; 4],
    loops: Vec<(String, String)>,
    called: BTreeSet<FuncId>,
    /// Routines each routine calls directly (the last entry is the main program).
    calls: Vec<BTreeSet<FuncId>>,
    helpers: BTreeSet<String>,
    /// Whether the program has a 16-bit division other than an unsigned one by a byte constant (worked out once).
    div2_other: Option<bool>,
    /// A `For` loop walking a Byte array: (array, loop variable, byte offset of the element the variable picks). While
    /// it is set FSR0 points at that element and every access to it goes through `INDF0`.
    walk: Option<(VarId, VarId, u32)>,
    /// The streaming walkers of the `For` loop being generated (see `stream_plan`); empty outside one.
    stream: Vec<Stream>,
    /// The last constant-table read: (table, byte offset, byte index, bytes read, the item count right after it).
    /// TBLPTR is left just past those bytes, which the next read uses when it is of the element that follows.
    tbl_last: Option<TableRead>,
    /// String literals held in program memory, in first-use order (label `__STR<n>`).
    lits: Vec<Vec<u8>>,
    /// Initial values the start-up code copies to RAM (label `__IVALS`).
    init_table: Vec<u8>,
    errors: Vec<(Span, String)>,
    span: Span,
    nvars: usize,
    /// What the first pass found out (none during the first pass itself).
    facts: Option<&'p Facts>,
    /// Item ranges of each routine and each helper, for `compute_facts`.
    ranges: Vec<(FuncId, usize, usize)>,
    hranges: Vec<(String, usize, usize)>,
    /// Bytes each context save area needed: `Save` blocks first, then one per handler.
    save_max: Vec<u32>,
    /// While generating a handler: the label of its return sequence.
    isr_end: Option<String>,
    /// While generating a handler that returns with `RETFIE, FAST` on a vectored interrupt controller: FSR0..2,
    /// PRODL/H and PCLATH/U come back from the hardware shadow set, so no `Save` in it copies them.
    isr_hw_ctx: bool,
    /// `Save` blocks being generated: loop depth at entry and the code that restores them.
    save_stack: Vec<(usize, Vec<String>)>,
    /// Routines with one Byte parameter, called only by plain calls: the argument travels in WREG.
    warg: BTreeSet<FuncId>,
    /// `reach[f]`: the routines `f` can reach through one or more calls. A call from `f` to a
    /// routine that can reach `f` again is recursive.
    reach: Vec<BTreeSet<FuncId>>,
    /// The most frame bytes the routines had pushed on the software stack at once (nested recursive calls in
    /// one routine's arguments add up).
    soft_max: u32,
    /// Frame bytes the routine being generated has pushed and not yet popped, and the most at any time.
    soft_cur: u32,
    soft_peak: u32,
    /// In a recursive routine: the label of its shared exit, which puts the return address back on the hardware
    /// stack before `RETURN` (see `swret_entry`).
    swret_end: Option<String>,
    /// Whether any routine keeps its return address on the software stack.
    swret_used: bool,
    /// What each routine (with everything it calls) may write and read; `None` when unknown.
    fx: Vec<Option<crate::ir::Effects>>,
    /// The variables an interrupt handler may write or read (`None`: unknown, so any).
    isr_vars: Option<BTreeSet<VarId>>,
}

/// One step of `Gen::spine`: a constant shift of the running value (left?, signed, amount) or `value op operand`.
enum Step<'e> {
    Shift(bool, bool, u32),
    Op(BinKind, &'e Ex),
}

/// The second factor of a partial product in `mul_partials`: a literal byte or byte `j` of `__B`.
enum Fac {
    Lit(u8),
    B,
}

fn weight(depth: u32) -> u64 {
    8u64.pow(depth.min(4))
}

/// The shape `If (x And top) <> 0 Then x = (x << 1) Xor K Else x = x << 1` (or `>> 1` with bit 0, or `= 0` with the
/// arms the other way round) on a directly addressed integer `x`: the place, whether the shift is to the left, the
/// constant (masked to the width) and the width in bytes. The bit tested is the one the shift moves out.
pub(crate) fn shift_out_shape<'a>(arms: &'a [(Ex, Vec<S>)], otherwise: &'a [S]) -> Option<(&'a Place, bool, u32, u32)> {
    let ([(c, then)], [els]) = (arms, otherwise) else { return None };
    let [th] = then.as_slice() else { return None };
    let ExK::Cmp(k, l, r) = &c.k else { return None };
    let (p, bytes, ne) = and_test(*k, l, r)?;
    let [(byte, bit)] = bytes.as_slice() else { return None };
    let (with_k, plain) = if ne { (th, els) } else { (els, th) };
    let (St::Assign(pa, ea), St::Assign(pb, eb)) = (&with_k.st, &plain.st) else { return None };
    if pa != p || pb != p || p.indirect() || p.bit.is_some() || p.dbit.is_some() {
        return None;
    }
    let n = p.bytes();
    let is_shift = |e: &Ex| -> Option<bool> {
        let ExK::Bin(op @ (BinKind::Shl | BinKind::Shr), x, one) = &e.k else { return None };
        (one.as_const() == Some(1)
            && e.w as u32 == 8 * n
            && !(e.signed && *op == BinKind::Shr)
            && matches!(&x.k, ExK::Load(q) if q == p)
            && x.w == e.w)
            .then_some(*op == BinKind::Shl)
    };
    let left = is_shift(eb)?;
    let ExK::Bin(BinKind::Xor, a, b) = &ea.k else { return None };
    let kc = match (is_shift(a), b.as_const(), is_shift(b), a.as_const()) {
        (Some(d), Some(kc), _, _) | (_, _, Some(d), Some(kc)) if d == left => kc,
        _ => return None,
    };
    if ea.w as u32 != 8 * n || (left && (*byte, *bit) != (n - 1, 0x80)) || (!left && (*byte, *bit) != (0, 0x01)) {
        return None;
    }
    Some((p, left, kc & mask(ea.w), n))
}

/// An array element a streaming loop walks (see `CodeGen::stream_plan`): `arr(iv + k)` of `esize` bytes, held by
/// FSR`fsr`, which steps one element a pass with the auto-increment (`down` false) or auto-decrement access.
#[derive(Clone, Debug)]
struct Stream {
    arr: VarId,
    iv: VarId,
    off: u32,
    k: i32,
    esize: u32,
    fsr: u8,
    down: bool,
    /// Accesses generated in the body so far: the pointer steps once a pass, so it must be exactly one.
    touched: u32,
}

/// `p` as the element `arr(iv + k)`, Byte, Word or Long: (array, byte offset into it, k, element size). The index is
/// the loop Byte, or the loop Byte plus or minus a constant (all in 8 bits), widened and doubled once or twice.
pub(crate) fn stream_elem(p: &Place, iv: VarId) -> Option<(VarId, u32, i32, u32)> {
    let (Base::Var(arr), Some(ix)) = (&p.base, &p.idx) else { return None };
    if p.bit.is_some() || p.dbit.is_some() || !matches!(p.width(), 8 | 16 | 32) {
        return None;
    }
    let esize = p.bytes();
    let (x, shift) = match &ix.k {
        ExK::Bin(BinKind::Shl, l, c) => (&**l, c.as_const()?),
        _ => (&**ix, 0),
    };
    if shift != esize.trailing_zeros() {
        return None;
    }
    let ExK::Conv(y) = &x.k else { return None };
    if x.w != 16 || x.signed || y.w != 8 || y.signed {
        return None;
    }
    let is_iv = |e: &Ex| matches!(&e.k, ExK::Load(q) if e.w == 8 && !e.signed && q.base == Base::Var(iv) && q.off == 0 && q.idx.is_none() && q.bit.is_none() && q.dbit.is_none());
    let k = match &y.k {
        _ if is_iv(y) => 0,
        ExK::Bin(BinKind::Add, a, b) if is_iv(a) => b.as_const()? as i32,
        ExK::Bin(BinKind::Add, a, b) if is_iv(b) => a.as_const()? as i32,
        ExK::Bin(BinKind::Sub, a, b) if is_iv(a) => -(b.as_const()? as i32),
        _ => return None,
    };
    if !(-127..=127).contains(&k) {
        return None;
    }
    Some((*arr, p.off, k, esize))
}

/// Array elements as (array, offset, k, size, times named).
type Found = Vec<(VarId, u32, i32, u32, u32)>;

/// The elements `arr(iv + k)` of a loop body as (array, offset, k, size, times named), or `None` when the body is not
/// one a streaming loop can run: statements are plain assignments to variables or to such elements (and counting or
/// clearing of variables), with no call, no branch and no element in the right-hand side of `AndAlso`/`OrElse`.
pub(crate) fn stream_scan(body: &[S], iv: VarId) -> Option<(Found, bool)> {
    // The FSRs and the registers that reach through them belong to the walkers for the length of the loop.
    fn fsr_reg(p: &Place) -> bool {
        matches!(&p.base, Base::Abs { name, .. } if crate::ir::indirect_sfr(name) || name.to_ascii_uppercase().starts_with("FSR"))
    }
    fn place(p: &Place, iv: VarId, cond: bool, out: &mut Found) -> bool {
        if p.dbit.is_some() || fsr_reg(p) || matches!(p.base, Base::Flash(_) | Base::FlashNext(_) | Base::Ptr(_)) {
            return false;
        }
        if !p.indirect() {
            if p.base == Base::Var(iv) {
                // Recorded as an element of size 0 so the caller can tell the body reads the loop variable.
                out.push((iv, 0, 0, 0, 0));
            }
            return true;
        }
        let Some((a, o, k, n)) = stream_elem(p, iv) else { return false };
        if cond {
            return false;
        }
        match out.iter_mut().find(|e| (e.0, e.1, e.2, e.3) == (a, o, k, n)) {
            Some(e) => e.4 += 1,
            None => out.push((a, o, k, n, 1)),
        }
        true
    }
    fn ex(e: &Ex, iv: VarId, cond: bool, out: &mut Found) -> bool {
        match &e.k {
            ExK::Const(_) | ExK::FuncAddr(_) | ExK::FlashAddr(..) => true,
            ExK::Load(p) => place(p, iv, cond, out),
            ExK::Neg(x) | ExK::Com(x) | ExK::Conv(x) | ExK::NotB(x) | ExK::Abs(x) => ex(x, iv, cond, out),
            ExK::Bin(_, a, b) | ExK::Cmp(_, a, b) => ex(a, iv, cond, out) && ex(b, iv, cond, out),
            ExK::AndAlso(a, b) | ExK::OrElse(a, b) => ex(a, iv, cond, out) && ex(b, iv, true, out),
            ExK::Call(..) | ExK::Addr(_) | ExK::StrEq(..) => false,
        }
    }
    let mut out = Found::new();
    for s in body {
        let ok = match &s.st {
            St::Assign(p, e) => (p.indirect() || p.base != Base::Var(iv)) && place(p, iv, false, &mut out) && ex(e, iv, false, &mut out),
            St::Add(p, _) | St::Clear(p) | St::SetBit(p, _) | St::ToggleBit(p) => {
                !p.indirect() && p.dbit.is_none() && !fsr_reg(p) && p.base != Base::Var(iv)
            }
            _ => false,
        };
        if !ok {
            return None;
        }
    }
    let other = out.iter().any(|e| e.3 == 0);
    out.retain(|e| e.3 != 0);
    Some((out, other))
}

/// `p` as the one-byte element `arr(iv)`: the array and the element's byte offset.
pub(crate) fn walk_elem(p: &Place, iv: VarId) -> Option<(VarId, u32)> {
    let (Base::Var(arr), Some(ix)) = (&p.base, &p.idx) else { return None };
    if p.bit.is_some() || p.dbit.is_some() || p.bytes() != 1 {
        return None;
    }
    let x = match &ix.k {
        ExK::Conv(x) if !x.signed => &**x,
        _ => &**ix,
    };
    let ExK::Load(q) = &x.k else { return None };
    (x.w == 8 && !x.signed && q.base == Base::Var(iv) && q.off == 0 && q.idx.is_none() && q.bit.is_none() && q.dbit.is_none())
        .then_some((*arr, p.off))
}

/// Word element indexed by an unsigned Byte widened before its byte scaling.
pub(crate) fn walk_word_elem(p: &Place, iv: VarId) -> Option<(VarId, u32)> {
    let (Base::Var(arr), Some(ix)) = (&p.base, &p.idx) else { return None };
    if p.bit.is_some() || p.dbit.is_some() || p.bytes() != 2 {
        return None;
    }
    let ExK::Bin(BinKind::Shl, x, k) = &ix.k else { return None };
    if ix.w != 16 || k.as_const() != Some(1) {
        return None;
    }
    let ExK::Conv(x) = &x.k else { return None };
    let ExK::Load(q) = &x.k else { return None };
    (x.w == 8 && !x.signed && q.base == Base::Var(iv) && q.off == 0 && q.idx.is_none() && q.bit.is_none() && q.dbit.is_none())
        .then_some((*arr, p.off))
}

/// What `walk_block` finds: the element every indirect place names, and whether the body reads the loop variable
/// other than as that index.
#[derive(Default)]
pub(crate) struct WalkScan {
    pub found: Option<(VarId, u32)>,
    pub other: bool,
    /// The enhanced mid-range core reads constant tables through an FSR too, so a body with one does not walk.
    pub no_flash: bool,
    pub words: bool,
    pub stride: u32,
}

/// A place in the body of a loop that may walk an array: a direct one, a constant-table element, or the element
/// `arr(iv)` of the one array `found` names (set by the first such place).
fn walk_place(p: &Place, iv: VarId, st: &mut WalkScan) -> bool {
    if p.dbit.is_some() {
        return false;
    }
    if matches!(p.base, Base::Flash(_)) {
        return !st.no_flash && p.idx.as_ref().is_none_or(|i| walk_ex(i, iv, st));
    }
    if !p.indirect() {
        if p.base == Base::Var(iv) {
            st.other = true;
        }
        return true;
    }
    match walk_elem(p, iv).or_else(|| st.words.then(|| walk_word_elem(p, iv)).flatten()) {
        Some(e) if st.found.is_none_or(|f| f == e) && (st.stride == 0 || st.stride == p.bytes()) => {
            st.stride = p.bytes();
            st.found = Some(e);
            true
        }
        _ => false,
    }
}

fn walk_ex(e: &Ex, iv: VarId, st: &mut WalkScan) -> bool {
    match &e.k {
        ExK::Const(_) | ExK::FuncAddr(_) | ExK::FlashAddr(..) => true,
        ExK::Load(p) => walk_place(p, iv, st),
        ExK::Neg(x) | ExK::Com(x) | ExK::Conv(x) | ExK::NotB(x) | ExK::Abs(x) => walk_ex(x, iv, st),
        ExK::Bin(_, a, b) | ExK::Cmp(_, a, b) | ExK::AndAlso(a, b) | ExK::OrElse(a, b) => walk_ex(a, iv, st) && walk_ex(b, iv, st),
        ExK::Call(..) | ExK::Addr(_) | ExK::StrEq(..) => false,
    }
}

pub(crate) fn walk_block(body: &[S], iv: VarId, st: &mut WalkScan) -> bool {
    body.iter().all(|s| match &s.st {
        St::Assign(p, e) => p.base != Base::Var(iv) && walk_place(p, iv, st) && walk_ex(e, iv, st),
        St::Add(p, _) | St::Clear(p) | St::SetBit(p, _) | St::ToggleBit(p) => !p.indirect() && p.dbit.is_none() && p.base != Base::Var(iv),
        St::If(arms, other) => arms.iter().all(|(c, b)| walk_ex(c, iv, st) && walk_block(b, iv, st)) && walk_block(other, iv, st),
        St::Count { counter, body, step, .. } => {
            !counter.indirect()
                && counter.base != Base::Var(iv)
                && step.as_ref().is_none_or(|(p, _)| !p.indirect() && p.base != Base::Var(iv))
                && walk_block(body, iv, st)
        }
        St::While(c, b) | St::Repeat(b, c) => walk_ex(c, iv, st) && walk_block(b, iv, st),
        St::For { var, from, limit, body, .. } => {
            !var.indirect() && var.base != Base::Var(iv) && walk_ex(from, iv, st) && walk_ex(limit, iv, st) && walk_block(body, iv, st)
        }
        St::Break | St::Continue => true,
        _ => false,
    })
}

/// `e` recomputed in `w` bits (`w` below `e.w`), when its low `w` bits depend only on the low `w` bits of its operands.
fn narrow_expr(e: &Ex, w: u8, signed: bool) -> Option<Ex> {
    if e.w <= w {
        return None;
    }
    let leaf = |x: &Ex| -> Ex {
        match &x.k {
            ExK::Const(v) => Ex::new(ExK::Const(*v & mask(w)), w, signed),
            ExK::Conv(inner) if inner.w == w => (**inner).clone(),
            _ => narrow_expr(x, w, signed).unwrap_or_else(|| Ex::new(ExK::Conv(Box::new(x.clone())), w, signed)),
        }
    };
    let k = match &e.k {
        ExK::Neg(x) => ExK::Neg(Box::new(leaf(x))),
        ExK::Com(x) => ExK::Com(Box::new(leaf(x))),
        ExK::Bin(op @ (BinKind::Add | BinKind::Sub | BinKind::And | BinKind::Or | BinKind::Xor), l, r) => {
            ExK::Bin(*op, Box::new(leaf(l)), Box::new(leaf(r)))
        }
        // The low bits of a product, and of a left shift by a constant, come from the low bits of the operands too.
        ExK::Bin(BinKind::Mul, l, r) => ExK::Bin(BinKind::Mul, Box::new(leaf(l)), Box::new(leaf(r))),
        ExK::Bin(BinKind::Shl, l, r) if r.as_const().is_some_and(|k| k < u32::from(w)) => {
            ExK::Bin(BinKind::Shl, Box::new(leaf(l)), Box::new(Ex::konst(r.as_const().unwrap(), w, false)))
        }
        ExK::Conv(x) if x.w >= w => return Some(narrow_expr(x, w, signed).unwrap_or_else(|| Ex::new(ExK::Conv(x.clone()), w, signed))),
        _ => return None,
    };
    Some(Ex::new(k, w, signed))
}

impl<'p> Gen<'p> {
    fn new(p: &'p Program, tgt: &'p Target, layout: Option<&'p Layout>, facts: Option<&'p Facts>) -> Gen<'p> {
        let nvars = p.vars.len();
        let nobj = nvars + 4 + p.funcs.len() + 1 + p.n_saves + p.isrs.len();
        // Only the optimiser asks what a call may touch.
        let fx = if tgt.opt { crate::ir::routine_effects(p) } else { Vec::new() };
        let isr_vars = if tgt.opt { Self::isr_vars(p, &fx) } else { None };
        Gen {
            p,
            tgt,
            layout,
            items: Vec::new(),
            bsr: Some(0),
            lbl: 0,
            uses: vec![0; nobj],
            depth: 0,
            block_depth: 0,
            cur: p.funcs.len(),
            cur_asm: p.main.asm.clone(),
            temp_cur: 0,
            temp_max: vec![0; p.funcs.len() + 1],
            scratch_max: [0; 4],
            loops: Vec::new(),
            called: BTreeSet::new(),
            calls: vec![BTreeSet::new(); p.funcs.len() + 1],
            helpers: BTreeSet::new(),
            tbl_last: None,
            div2_other: None,
            walk: None,
            stream: Vec::new(),
            lits: Vec::new(),
            init_table: Vec::new(),
            errors: Vec::new(),
            span: Span::default(),
            nvars,
            facts,
            ranges: Vec::new(),
            hranges: Vec::new(),
            save_max: vec![0; p.n_saves + p.isrs.len()],
            isr_end: None,
            isr_hw_ctx: false,
            save_stack: Vec::new(),
            warg: Self::warg_set(p, tgt),
            reach: Self::reach_sets(p),
            soft_max: 0,
            soft_cur: 0,
            soft_peak: 0,
            swret_end: None,
            swret_used: false,
            fx,
            isr_vars,
        }
    }

    fn isr_vars(p: &Program, fx: &[Option<crate::ir::Effects>]) -> Option<BTreeSet<VarId>> {
        let mut out = BTreeSet::new();
        for &(f, _) in &p.isrs {
            let e = fx.get(f)?.as_ref()?;
            out.extend(e.writes.iter().copied());
            out.extend(e.reads.iter().copied());
        }
        Some(out)
    }

    /// True when the calls in `e` cannot change the variable `v` (nor read it, with `no_read`), so `v` may be read
    /// after `e` is worked out instead of being saved first, or updated before `e` runs. A variable an interrupt
    /// handler uses, or a `Volatile` one, never qualifies.
    fn calls_spare(&self, e: &Ex, v: VarId, no_read: bool) -> bool {
        if !self.var_private(v) {
            return false;
        }
        // Only storage that cannot share an address with a callee's frame: a global, or a variable of the routine
        // being generated (it reaches the callee, so the two frames are never overlaid). A variable of another
        // routine, such as the result of a routine inlined here, may sit on the same bytes as the callee's.
        let owner = self.p.vars[v].owner;
        if !(owner.is_none() || owner == Some(self.cur)) {
            return false;
        }
        let mut calls = BTreeSet::new();
        ex_calls(e, &mut calls);
        calls
            .iter()
            .all(|&f| self.fx.get(f).and_then(|x| x.as_ref()).is_some_and(|x| !x.writes.contains(&v) && !(no_read && x.reads.contains(&v))))
    }

    /// Optimising, and `v` is neither `Volatile` nor used by an interrupt handler (an unknown handler counts as using
    /// everything): nothing but the code being generated can see it change.
    fn var_private(&self, v: VarId) -> bool {
        self.tgt.opt && !self.p.vars[v].volatile && self.isr_vars.as_ref().is_some_and(|s| !s.contains(&v))
    }

    /// The left operand `l` of a binary operation as an operand that needs no code, when it may be read after the
    /// right operand `r` is worked out: always when `r` has no call, otherwise only when `l` is a plain variable the
    /// calls leave alone (else it must be saved first, and the caller gets `None`).
    fn left_src(&self, l: &Ex, r: &Ex) -> Option<Src> {
        let ls = self.simple(l);
        if r.has_call() && matches!(ls, Some(Src::Mem(..))) && !plain_var(l).is_some_and(|v| self.calls_spare(r, v, false)) {
            return None;
        }
        ls
    }

    /// For each routine, the routines it can reach through the call graph.
    fn reach_sets(p: &Program) -> Vec<BTreeSet<FuncId>> {
        let direct: Vec<BTreeSet<FuncId>> = p
            .funcs
            .iter()
            .map(|f| {
                let mut out = BTreeSet::new();
                stmt_calls(&f.body, &mut out);
                out
            })
            .collect();
        (0..direct.len())
            .map(|f| {
                let mut seen: BTreeSet<FuncId> = BTreeSet::new();
                let mut todo: Vec<FuncId> = direct[f].iter().copied().collect();
                while let Some(g) = todo.pop() {
                    if seen.insert(g) {
                        todo.extend(direct[g].iter().copied());
                    }
                }
                seen
            })
            .collect()
    }

    /// True when a call from the routine being generated to `f` can come back to it.
    fn recursive_call(&self, f: FuncId) -> bool {
        self.cur < self.p.funcs.len() && (f == self.cur || self.reach[f].contains(&self.cur))
    }

    /// Where the software stack (the frames pushed by recursive calls) lives.
    fn obj_swstk(&self) -> usize {
        self.nvars + 4 + self.p.funcs.len() + 1 + self.p.n_saves + self.p.isrs.len()
    }

    /// The memory a recursive call must keep safe: every variable of the routine being
    /// generated (parameters, locals, result) and its temporaries, as `(operand, byte)` pairs.
    fn frame_bytes(&mut self) -> Vec<Mem> {
        let mut out = Vec::new();
        for (i, v) in self.p.vars.iter().enumerate() {
            if v.owner != Some(self.cur) || v.bytes == 0 {
                continue;
            }
            let size = self.layout.map_or(v.bytes, |l| l.size[i]);
            if size == 0 {
                continue;
            }
            let m = Mem { sym: v.asm.clone(), addr: self.layout.and_then(|l| l.addr[i]), obj: Some(i), reg: false };
            out.extend((0..v.bytes).map(|k| m.at(k)));
        }
        let t = self.obj_temp(self.cur);
        let tn = match self.layout {
            Some(l) => l.size[t],
            None => self.temp_max[self.cur],
        };
        let tm = self.mem_obj(t, format!("{}__TMP", self.cur_asm));
        out.extend((0..tn).map(|k| tm.at(k)));
        out
    }

    /// Routines that take their one Byte argument in WREG (optimised builds only).
    fn warg_set(p: &Program, tgt: &Target) -> BTreeSet<FuncId> {
        if !tgt.opt {
            return BTreeSet::new();
        }
        let other = crate::opt::reachable_otherwise(p);
        (0..p.funcs.len())
            .filter(|f| {
                let func = &p.funcs[*f];
                !other.contains(f)
                    && !p.isrs.iter().any(|x| x.0 == *f)
                    && func.params.len() == 1
                    // a variadic function takes more than its one named parameter: calls store the rest in an area of
                    // its own, which is a parameter too though it is not listed
                    && !p.vars.iter().enumerate().any(|(i, v)| v.owner == Some(*f) && v.kind == VarKind::Param && i != func.params[0])
                    && matches!(&p.vars[func.params[0]], v if !v.by_ref && v.bytes == 1 && matches!(v.ty, crate::types::Ty::Int(8, _) | crate::types::Ty::Bool | crate::types::Ty::Char))
            })
            .collect()
    }

    fn err(&mut self, msg: impl Into<String>) {
        self.errors.push((self.span, msg.into()));
    }

    // ---- emission primitives ----------------------------------------------------------

    fn ins(&mut self, s: impl Into<String>) {
        self.items.push(Item::Ins(Ins::new(s.into())));
    }

    fn label(&mut self, l: &str) {
        self.items.push(Item::Label(l.to_string()));
        self.bsr = None;
    }

    fn fresh(&mut self) -> String {
        self.lbl += 1;
        format!("_L{}", self.lbl)
    }

    fn br(&mut self, cc: Cc, l: &str) {
        self.items.push(Item::Br(cc, l.to_string()));
    }

    fn obj_scratch(&self, r: usize) -> usize {
        self.nvars + r
    }
    fn obj_temp(&self, f: usize) -> usize {
        self.nvars + 4 + f
    }

    fn mem_obj(&self, obj: usize, sym: String) -> Mem {
        let addr = self.layout.and_then(|l| l.addr[obj]);
        Mem { sym, addr, obj: Some(obj), reg: false }
    }

    fn scr(&mut self, r: usize, i: u32) -> Mem {
        self.scratch_max[r] = self.scratch_max[r].max(i + 1);
        let mut m = self.mem_obj(self.obj_scratch(r), format!("__{}{}", SCRATCH[r], i));
        m.addr = m.addr.map(|a| a + i);
        m
    }
    fn a(&mut self, i: u32) -> Mem {
        self.scr(0, i)
    }
    /// The first byte of `__A`, for code that uses `n` bytes of it by their offset: all of them must have room.
    fn a_wide(&mut self, n: u32) -> Mem {
        self.a(n.max(1) - 1);
        self.a(0)
    }
    fn b(&mut self, i: u32) -> Mem {
        self.scr(1, i)
    }
    fn c(&mut self, i: u32) -> Mem {
        self.scr(2, i)
    }
    fn d(&mut self, i: u32) -> Mem {
        self.scr(3, i)
    }

    fn place_mem(&self, pl: &Place, write: bool) -> Mem {
        let m = match &pl.base {
            Base::Ptr(_) | Base::Flash(_) | Base::FlashNext(_) => unreachable!("an indirect place has no direct memory operand"),
            Base::Var(v) => self.mem_obj(*v, self.p.vars[*v].asm.clone()),
            Base::Abs { addr, name } => {
                // Writes to a port go to its latch (read-modify-write on PORT is unreliable).
                let mut name = name.clone();
                let mut addr = *addr;
                if write && let Some(rest) = name.strip_prefix("PORT") {
                    let lat = format!("LAT{rest}");
                    if let Some(&la) = self.tgt.sfr.get(&lat) {
                        name = lat;
                        addr = la;
                    }
                }
                Mem { sym: name, addr: Some(addr), obj: None, reg: true }
            }
        };
        m.at(pl.off)
    }

    fn temp(&mut self, n: u32) -> Mem {
        let off = self.temp_cur;
        self.temp_cur += n;
        self.temp_max[self.cur] = self.temp_max[self.cur].max(self.temp_cur);
        let base = self.mem_obj(self.obj_temp(self.cur), format!("{}__TMP", self.cur_asm));
        base.at(off)
    }
    fn free(&mut self, n: u32) {
        self.temp_cur -= n;
    }

    /// Selects the bank for a memory operand; returns the access flag.
    fn acc_flag(&mut self, m: &Mem) -> &'static str {
        if let Some(o) = m.obj {
            self.uses[o] += weight(self.depth);
        }
        if is_access(self.tgt, m.addr) {
            return "c";
        }
        let bank = (m.addr.unwrap() >> 8) as u8;
        if self.bsr != Some(bank) {
            self.ins(format!("movlb {bank}"));
            self.bsr = Some(bank);
        }
        "b"
    }

    /// `op f, d, a`
    fn fop(&mut self, op: &str, m: &Mem, d: &str) {
        let a = self.acc_flag(m);
        self.ins(format!("{op} {}, {d}, {a}", m.sym));
    }
    /// `op f, a` (movwf, clrf, setf, tstfsz, negf, cpfseq, mulwf, ...)
    fn fo(&mut self, op: &str, m: &Mem) {
        let a = self.acc_flag(m);
        self.ins(format!("{op} {}, {a}", m.sym));
    }
    /// `op f, bit, a`
    fn fbit(&mut self, op: &str, m: &Mem, bit: u8) {
        let a = self.acc_flag(m);
        self.ins(format!("{op} {}, {bit}, {a}", m.sym));
    }

    fn movff(&mut self, dst: &Mem, src: &Mem) {
        for m in [dst, src] {
            if let Some(o) = m.obj {
                self.uses[o] += weight(self.depth);
            }
        }
        self.ins(format!("movff {}, {}", src.sym, dst.sym));
    }

    // ---- operand access ---------------------------------------------------------------

    /// The memory of a plain, non-volatile Boolean variable: a byte that holds only 0 or 1.
    fn bool_var(&self, e: &Ex) -> Option<Mem> {
        let ExK::Load(p) = &e.k else { return None };
        let Base::Var(v) = p.base else { return None };
        if p.bit.is_some()
            || p.indirect()
            || p.ty != crate::types::Ty::Bool
            || p.bytes() != 1
            || v >= self.p.vars.len()
            || self.p.vars[v].volatile
            || self.p.vars[v].by_ref
        {
            return None;
        }
        Some(self.place_mem(p, false))
    }

    fn simple(&self, e: &Ex) -> Option<Src> {
        match &e.k {
            ExK::Const(v) => Some(Src::Imm(*v & mask(e.w))),
            ExK::Load(p) if p.bit.is_none() && !p.indirect() => Some(Src::Mem(self.place_mem(p, false), p.bytes())),
            ExK::Conv(inner) => {
                let s = self.simple(inner)?;
                if e.w <= inner.w {
                    return Some(match s {
                        Src::Imm(v) => Src::Imm(v & mask(e.w)),
                        Src::Mem(m, real) => Src::Mem(m, real.min(e.w as u32 / 8)),
                    });
                }
                if inner.signed { None } else { Some(s) }
            }
            _ => None,
        }
    }

    fn src_to_w(&mut self, b: &Bs) {
        match b {
            Bs::Imm(k) => self.ins(format!("movlw 0x{k:02X}")),
            Bs::Mem(m) => self.fop("movf", m, "w"),
        }
    }

    /// Writes a byte source into memory.
    fn put_byte(&mut self, dst: &Mem, b: &Bs) {
        match b {
            Bs::Imm(0) => self.fo("clrf", dst),
            Bs::Imm(0xFF) => self.fo("setf", dst),
            Bs::Imm(k) => {
                self.ins(format!("movlw 0x{k:02X}"));
                self.fo("movwf", dst);
            }
            Bs::Mem(m) => {
                if dst.reg {
                    self.fop("movf", m, "w");
                    self.fo("movwf", dst);
                } else {
                    self.movff(dst, m);
                }
            }
        }
    }

    fn store_src(&mut self, dst: &Mem, n: u32, s: &Src) {
        // Constant stores reuse W when consecutive bytes are equal.
        let mut w_has: Option<u8> = None;
        for i in 0..n {
            let b = s.byte(i);
            if let Bs::Imm(k) = b
                && k != 0
                && k != 0xFF
            {
                if w_has != Some(k) {
                    self.ins(format!("movlw 0x{k:02X}"));
                    w_has = Some(k);
                }
                self.fo("movwf", &dst.at(i));
            } else {
                self.put_byte(&dst.at(i), &b);
            }
        }
    }

    // ---- values ---------------------------------------------------------------------------

    fn nb(e: &Ex) -> u32 {
        e.w as u32 / 8
    }

    /// Evaluates `e`: into WREG when 8 bits wide, into `__A` otherwise.
    fn gen_val(&mut self, e: &Ex) {
        let n = Self::nb(e);
        match &e.k {
            ExK::Const(v) => {
                if n == 1 {
                    self.ins(format!("movlw 0x{:02X}", *v & 0xFF));
                } else {
                    let a = self.a_wide(n);
                    self.store_src(&a, n, &Src::Imm(*v));
                }
            }
            ExK::Load(p) => self.load_place(p, n),
            ExK::FuncAddr(_) | ExK::FlashAddr(..) => {
                let (sym, off) = match &e.k {
                    ExK::FuncAddr(f) => {
                        // The routine is linked even when nothing calls it.
                        self.called.insert(*f);
                        (self.p.funcs[*f].asm.clone(), 0)
                    }
                    ExK::FlashAddr(t, off) => (self.p.flash[*t].asm.clone(), *off),
                    _ => unreachable!(),
                };
                let at = if off == 0 { sym } else { format!("{sym}+{off}") };
                // Only the bytes the value has: the upper ones would keep scratch room for nothing.
                let n = Self::nb(e);
                for (k, part) in ["low", "high", "highword"].iter().enumerate().take(n as usize) {
                    let m = self.a(k as u32);
                    self.ins(format!("movlw {part}({at})"));
                    self.fo("movwf", &m);
                }
                for k in 3..n {
                    let m = self.a(k);
                    self.fo("clrf", &m);
                }
            }
            ExK::Addr(p) => {
                if p.indirect() {
                    // Leaves the address in __A0:__A1 as well.
                    self.point_fsr_a(0, p);
                } else {
                    let sym = match &p.base {
                        Base::Var(v) => {
                            self.uses[*v] += weight(self.depth);
                            self.p.vars[*v].asm.clone()
                        }
                        Base::Abs { name, .. } => name.clone(),
                        Base::Ptr(_) | Base::Flash(_) | Base::FlashNext(_) => unreachable!(),
                    };
                    let at = if p.off == 0 { sym } else { format!("{sym}+{}", p.off) };
                    let (a0, a1) = (self.a(0), self.a(1));
                    self.ins(format!("movlw low({at})"));
                    self.fo("movwf", &a0);
                    self.ins(format!("movlw high({at})"));
                    self.fo("movwf", &a1);
                }
            }
            ExK::StrEq(a, b) => {
                let (a, b) = (&self.cat_built(a), &self.cat_built(b));
                let StrSrc::Ram(pa) = a else {
                    self.err("internal: a string comparison needs a variable on the left");
                    return;
                };
                self.point_str(0, pa);
                match b {
                    StrSrc::Ram(pb) => {
                        self.point_str(1, pb);
                        self.call_helper("strqr1".into());
                    }
                    StrSrc::Lit(l) => {
                        self.point_flash(l);
                        self.call_helper("strqf1".into());
                    }
                    StrSrc::Char(_) | StrSrc::Cat { .. } => self.err("internal: a Char in a string comparison"),
                }
            }
            ExK::Conv(inner) => self.gen_conv(inner, e.w, e.signed),
            ExK::Abs(x) => {
                if !self.tgt.opt {
                    self.gen_val(&crate::expand::abs_expand((**x).clone()));
                    return;
                }
                self.gen_val(x);
                if n == 1 {
                    self.ins("btfsc WREG, 7, c");
                    self.ins("negf WREG, c");
                } else {
                    // Negate in place when the sign bit is set.
                    let end = self.fresh();
                    let top = self.a(n - 1);
                    self.fbit("btfss", &top, 7);
                    self.br(Cc::Always, &end);
                    for i in (1..n).rev() {
                        let m = self.a(i);
                        self.fop("comf", &m, "f");
                    }
                    let m = self.a(0);
                    self.fo("negf", &m);
                    self.ins("movlw 0");
                    for i in 1..n {
                        let m = self.a(i);
                        self.fop("addwfc", &m, "f");
                    }
                    self.label(&end);
                }
            }
            ExK::Neg(x) => {
                self.gen_val(x);
                if n == 1 {
                    self.ins("sublw 0");
                } else {
                    for i in (1..n).rev() {
                        let m = self.a(i);
                        self.fop("comf", &m, "f");
                    }
                    let m = self.a(0);
                    self.fo("negf", &m);
                    self.ins("movlw 0");
                    for i in 1..n {
                        let m = self.a(i);
                        self.fop("addwfc", &m, "f");
                    }
                }
            }
            ExK::Com(x) => {
                self.gen_val(x);
                if n == 1 {
                    self.ins("xorlw 0xFF");
                } else {
                    for i in 0..n {
                        let m = self.a(i);
                        self.fop("comf", &m, "f");
                    }
                }
            }
            ExK::Bin(op, l, r) => self.gen_bin(*op, l, r, e),
            // `a And b`, `a Or b` and `Not a` of Boolean variables (always 0 or 1) as a value: bitwise, with no branches.
            ExK::AndAlso(a, b) | ExK::OrElse(a, b) if self.tgt.opt && self.bool_var(a).is_some() && self.bool_var(b).is_some() => {
                let (ma, mb) = (self.bool_var(a).unwrap(), self.bool_var(b).unwrap());
                self.fop("movf", &ma, "w");
                self.fop(if matches!(e.k, ExK::AndAlso(..)) { "andwf" } else { "iorwf" }, &mb, "w");
            }
            ExK::NotB(x) if self.tgt.opt && self.bool_var(x).is_some() => {
                let m = self.bool_var(x).unwrap();
                self.fop("movf", &m, "w");
                self.ins("xorlw 1");
            }
            ExK::Cmp(..) | ExK::AndAlso(..) | ExK::OrElse(..) | ExK::NotB(..) => {
                let (lf, le) = (self.fresh(), self.fresh());
                let start = self.items.len();
                self.cond_jump(e, false, &lf);
                // A test that ends in one flag branch (`x = 3`, `x > 4`) sets the value from the flag with a skip:
                // `movlw 0 / btfsc STATUS, bit / movlw 1` (3 words) instead of `movlw 1 / bra / movlw 0` after the
                // branch (4). `movlw` leaves the flags alone.
                let refs = self.items[start..].iter().filter(|i| matches!(i, Item::Br(_, t) | Item::SkipBr(_, t) if *t == lf)).count();
                let flag = match self.items.last() {
                    Some(Item::Br(cc, t)) if *t == lf && refs == 1 && self.tgt.opt => match cc {
                        Cc::Z => Some((2, "btfss")),
                        Cc::Nz => Some((2, "btfsc")),
                        Cc::C => Some((0, "btfss")),
                        Cc::Nc => Some((0, "btfsc")),
                        Cc::N => Some((4, "btfss")),
                        Cc::Nn => Some((4, "btfsc")),
                        Cc::Ov => Some((3, "btfss")),
                        Cc::Nov => Some((3, "btfsc")),
                        Cc::Always => None,
                    },
                    _ => None,
                };
                // A bit test ends in a skip instruction and `bra`: `movlw 0` / the opposite skip / `movlw 1`.
                let bit_skip = match (self.items.len() >= 2).then(|| (&self.items[self.items.len() - 2], &self.items[self.items.len() - 1]))
                {
                    Some((Item::Ins(i), Item::Br(Cc::Always, t))) if *t == lf && refs == 1 && self.tgt.opt => {
                        if let Some(rest) = i.strip_prefix("btfsc ") {
                            Some(format!("btfss {rest}"))
                        } else {
                            i.strip_prefix("btfss ").map(|rest| format!("btfsc {rest}"))
                        }
                    }
                    _ => None,
                };
                if let Some((bit, skip)) = flag {
                    self.items.pop();
                    self.ins("movlw 0");
                    self.ins(format!("{skip} STATUS, {bit}, c"));
                    self.ins("movlw 1");
                } else if let Some(op) = bit_skip {
                    self.items.pop();
                    self.items.pop();
                    self.ins("movlw 0");
                    self.ins(op);
                    self.ins("movlw 1");
                } else {
                    self.ins("movlw 1");
                    self.br(Cc::Always, &le);
                    self.label(&lf);
                    self.ins("movlw 0");
                    self.label(&le);
                }
            }
            ExK::Call(f, args) => {
                self.do_call(*f, args, true);
                let rv = self.p.funcs[*f].result.expect("a value call has a result");
                // A recursive call has already read its result; a register-call routine leaves it in `__A`
                // (WREG when it is a byte).
                if !self.recursive_call(*f) && !self.p.funcs[*f].reg {
                    let m = self.mem_obj(rv, self.p.vars[rv].asm.clone());
                    if n == 1 {
                        self.fop("movf", &m, "w");
                    } else {
                        for i in 0..n {
                            let d = self.a(i);
                            self.movff(&d, &m.at(i));
                        }
                    }
                }
            }
        }
    }

    /// A special function register by name, for the indirect-addressing registers.
    /// The register that holds the global interrupt enables and IPEN (bits 7, 6 and 5): `INTCON`,
    /// or `INTCON0` on the parts with the vectored interrupt controller `[DS40002214G p.127]`.
    fn intcon(&self) -> Mem {
        self.sfr_mem(if self.tgt.sfr.contains_key("INTCON") { "INTCON" } else { "INTCON0" })
    }

    fn sfr_mem(&self, name: &str) -> Mem {
        Mem { sym: name.to_string(), addr: self.tgt.sfr.get(name).copied(), obj: None, reg: false }
    }

    /// What a pointer variable points at, with no offset: `point_fsr` loads FSRn with two `movff` and nothing else.
    fn plain_pointer(&self, p: &Place) -> bool {
        matches!(p.base, Base::Ptr(_)) && p.off == 0 && p.idx.is_none() && p.bit.is_none() && p.dbit.is_none()
    }

    /// The Byte index expression and the doublings of it that `plusw_point` would use for `p`, if it applies.
    fn plusw_shape(&self, p: &Place) -> Option<(Ex, u32)> {
        let (Base::Var(v), Some(ix)) = (&p.base, &p.idx) else { return None };
        let (x, shift) = match &ix.k {
            ExK::Conv(x) => (x, 0),
            ExK::Bin(BinKind::Shl, l, k) => match (&l.k, k.as_const()) {
                (ExK::Conv(x), Some(k @ 1..=2)) => (x, k),
                _ => return None,
            },
            _ => return None,
        };
        if !self.tgt.opt
            || p.bit.is_some()
            || p.dbit.is_some()
            || p.bytes() > 4
            || x.w != 8
            || x.signed
            || self.p.vars[*v].by_ref
            || self.p.vars[*v].bytes > 128
        {
            return None;
        }
        self.tgt.sfr.get("PLUSW0")?;
        Some(((**x).clone(), shift))
    }

    /// An element of a small array picked by an unsigned Byte variable: FSR0 takes the array and W the byte
    /// offset (the index, doubled once or twice for two- and four-byte elements), so `PLUSW0` (FSR0 + signed W,
    /// hence the 128-byte limit) reaches the element's first byte; a wider element continues with `incf WREG`.
    /// Returns `PLUSW0`; W must hold the offset at the access.
    fn plusw_point(&mut self, p: &Place) -> Option<Mem> {
        if self.walk_hit(p) {
            return Some(self.sfr_mem("INDF0"));
        }
        let (x, shift) = self.plusw_shape(p)?;
        let Base::Var(v) = &p.base else { return None };
        // The index goes to W first (computing it may use FSR0); `lfsr` leaves W alone.
        match self.simple(&x) {
            Some(s) => self.src_to_w(&s.byte(0)),
            None => self.gen_val(&x),
        }
        for _ in 0..shift {
            self.ins("addwf WREG, w, c");
        }
        self.uses[*v] += 1;
        let sym = &self.p.vars[*v].asm;
        let at = if p.off == 0 { sym.clone() } else { format!("{sym}+{}", p.off) };
        self.ins(format!("lfsr 0, {at}"));
        Some(self.sfr_mem("PLUSW0"))
    }

    /// Points FSR0 at the byte an indirect place names: `base + off (+ idx)`, where the base is
    /// an array or the address held by a `ByRef` parameter. Clobbers `__A`.
    fn point_fsr0(&mut self, p: &Place) {
        self.point_fsr(0, p);
    }

    /// Points FSR`n` at the first byte of any RAM place (direct, indexed or through a `ByRef`
    /// parameter). Clobbers `__A` and, when the index needs code, may use FSR0.
    fn point_fsr(&mut self, n: u8, p: &Place) {
        // The element a walking loop is at: FSR0 is there already (its users touch one byte, through INDF0).
        if n == 0 && self.walk_hit(p) {
            return;
        }
        // A Byte index into an array of up to 256 bytes (or one that is not scaled): add it straight to the pointer,
        // `lfsr` / `movf` / `addwf` / `movlw 0` / `addwfc`, without building the address in `__A`.
        if let Base::Var(v) = &p.base
            && p.idx.is_some()
            && self.tgt.opt
            && !self.p.vars[*v].by_ref
        {
            let (ix, shift) = match &p.idx.as_ref().unwrap().k {
                ExK::Conv(x) => (Some(x), 0),
                ExK::Bin(BinKind::Shl, l, k) => match (&l.k, k.as_const()) {
                    (ExK::Conv(x), Some(k @ 1..=2)) => (Some(x), k),
                    _ => (None, 0),
                },
                _ => (None, 0),
            };
            if let Some(x) = ix
                && x.w == 8
                && !x.signed
                && (shift == 0 || self.p.vars[*v].bytes <= 256)
            {
                match self.simple(x) {
                    Some(s) => self.src_to_w(&s.byte(0)),
                    None => self.gen_val(x),
                }
                for _ in 0..shift {
                    self.ins("addwf WREG, w, c");
                }
                self.uses[*v] += 1;
                let sym = &self.p.vars[*v].asm;
                let at = if p.off == 0 { sym.clone() } else { format!("{sym}+{}", p.off) };
                self.ins(format!("lfsr {n}, {at}"));
                let (fl, fh) = (self.sfr_mem(&format!("FSR{n}L")), self.sfr_mem(&format!("FSR{n}H")));
                self.fop("addwf", &fl, "f");
                self.ins("movlw 0");
                self.fop("addwfc", &fh, "f");
                return;
            }
        }
        // A Byte index (not scaled) into the array a `ByRef` parameter points at: `movf` index, `addwf` pointer low,
        // `movwf` FSRnL, `movlw 0`, `addwfc` pointer high, `movwf` FSRnH; no `__A` and no `movff` pair.
        if let Base::Ptr(v) = &p.base
            && p.off == 0
            && self.tgt.opt
            && let Some(ix) = &p.idx
            && let ExK::Conv(x) = &ix.k
            && x.w == 8
            && !x.signed
        {
            match self.simple(x) {
                Some(s) => self.src_to_w(&s.byte(0)),
                None => self.gen_val(x),
            }
            let m = self.mem_obj(*v, self.p.vars[*v].asm.clone());
            let (fl, fh) = (self.sfr_mem(&format!("FSR{n}L")), self.sfr_mem(&format!("FSR{n}H")));
            self.fop("addwf", &m, "w");
            self.fo("movwf", &fl);
            self.ins("movlw 0");
            self.fop("addwfc", &m.at(1), "w");
            self.fo("movwf", &fh);
            return;
        }
        // A 16-bit index held in memory (`p[i]`, `i` a 16-bit variable) into what a pointer variable points at: the sum goes
        // from the two adds straight to FSRn, `movf` / `addwf` / `movwf` for each byte, without `__A0:__A1` and its
        // `movff` pairs.
        if let Base::Ptr(v) = &p.base
            && p.off == 0
            && self.tgt.opt
            && let Some(ix) = &p.idx
            && ix.w == 16
            && let Some(Src::Mem(sm, 2)) = self.simple(ix)
        {
            let m = self.mem_obj(*v, self.p.vars[*v].asm.clone());
            let (fl, fh) = (self.sfr_mem(&format!("FSR{n}L")), self.sfr_mem(&format!("FSR{n}H")));
            self.fop("movf", &m, "w");
            self.fop("addwf", &sm, "w");
            self.fo("movwf", &fl);
            self.fop("movf", &m.at(1), "w");
            self.fop("addwfc", &sm.at(1), "w");
            self.fo("movwf", &fh);
            return;
        }
        // What a pointer points at, with no index (`*p`, `p->field`): the pointer goes straight to FSRn and any offset is
        // added there, not through `__A`, at every optimisation level. When optimising, `pass_redundant_lfsr` can then
        // see a second access to it and drop the reload.
        let fixed = match &p.idx {
            None => Some(0),
            // a negative index in a byte is sign-extended, as working it out in `__A` does
            Some(ix) => ix.as_const().map(|k| if ix.signed && ix.w == 8 { k as u8 as i8 as u32 } else { k }),
        };
        if let Base::Ptr(v) = &p.base
            && let Some(k) = fixed
        {
            let off = p.off.wrapping_add(k) & 0xFFFF;
            let m = self.mem_obj(*v, self.p.vars[*v].asm.clone());
            let (fl, fh) = (self.sfr_mem(&format!("FSR{n}L")), self.sfr_mem(&format!("FSR{n}H")));
            self.movff(&fl, &m);
            self.movff(&fh, &m.at(1));
            if off != 0 {
                self.ins(format!("movlw 0x{:02X}", off & 0xFF));
                self.fop("addwf", &fl, "f");
                self.ins(format!("movlw 0x{:02X}", off >> 8));
                self.fop("addwfc", &fh, "f");
            }
            return;
        }
        // An array indexed by anything else: FSRn takes the array and the index is added there, not in `__A`. The four instructions
        // that add do not name the array, so arrays can share them.
        if self.tgt.opt
            && let Some(ix) = &p.idx
            && let Some(at) = match &p.base {
                Base::Var(v) if !self.p.vars[*v].by_ref => {
                    // counted once, as in `point_fsr_a`
                    self.uses[*v] += 1;
                    let sym = &self.p.vars[*v].asm;
                    Some(if p.off == 0 { sym.clone() } else { format!("{sym}+{}", p.off) })
                }
                Base::Abs { addr, .. } => Some(format!("0x{:X}", addr + p.off)),
                _ => None,
            }
        {
            let from = match self.simple(ix) {
                Some(Src::Mem(m, 2)) if ix.w == 16 => m,
                _ => {
                    self.gen_to_acc(ix);
                    // a product is added to where it is
                    let made = self.items.len().checked_sub(2).is_some_and(|k| {
                        let is = |i: usize, t: &str| matches!(&self.items[i], Item::Ins(x) if x.trim() == t);
                        is(k, "movff PRODL, __A0") && is(k + 1, "movff PRODH, __A1")
                    });
                    if made {
                        self.items.truncate(self.items.len() - 2);
                    }
                    if made { self.sfr_mem("PRODL") } else { self.a(0) }
                }
            };
            let next = if from.sym == "PRODL" {
                self.sfr_mem("PRODH")
            } else if from.sym == self.a(0).sym {
                self.a(1)
            } else {
                from.at(1)
            };
            let (fl, fh) = (self.sfr_mem(&format!("FSR{n}L")), self.sfr_mem(&format!("FSR{n}H")));
            self.ins(format!("lfsr {n}, {at}"));
            self.fop("movf", &from, "w");
            self.fop("addwf", &fl, "f");
            self.fop("movf", &next, "w");
            self.fop("addwfc", &fh, "f");
            return;
        }
        self.point_fsr_a(n, p);
    }

    /// `point_fsr` that also leaves the address in `__A0:__A1`.
    fn point_fsr_a(&mut self, n: u8, p: &Place) {
        if !p.indirect() {
            match &p.base {
                Base::Var(v) => {
                    self.uses[*v] += weight(self.depth);
                    let sym = self.p.vars[*v].asm.clone();
                    let at = if p.off == 0 { sym } else { format!("{sym}+{}", p.off) };
                    self.ins(format!("lfsr {n}, {at}"));
                }
                // an object at a fixed address (`__at`): its address is a number
                Base::Abs { addr, .. } => self.ins(format!("lfsr {n}, 0x{:X}", addr + p.off)),
                _ => self.err("internal: a block operation on a device register"),
            }
            return;
        }
        let (a0, a1) = (self.a(0), self.a(1));
        let ptr = match &p.base {
            Base::Ptr(v) => {
                let m = self.mem_obj(*v, self.p.vars[*v].asm.clone());
                Some((*v, m))
            }
            _ => None,
        };
        if let Some(idx) = &p.idx {
            self.gen_to_acc(idx);
        } else if let Some((_, m)) = &ptr {
            self.movff(&a0, m);
            self.movff(&a1, &m.at(1));
        } else {
            self.err("internal: an indirect place without an index or pointer");
            return;
        }
        match (&p.base, &ptr) {
            (Base::Var(v), _) => {
                // Counted once, not by loop depth: FSR0 access gains nothing from the Access Bank.
                self.uses[*v] += 1;
                let sym = &self.p.vars[*v].asm;
                let at = if p.off == 0 { sym.clone() } else { format!("{sym}+{}", p.off) };
                self.ins(format!("movlw low({at})"));
                self.fop("addwf", &a0, "f");
                self.ins(format!("movlw high({at})"));
                self.fop("addwfc", &a1, "f");
            }
            (_, Some((_, m))) => {
                if p.idx.is_some() {
                    self.fop("movf", m, "w");
                    self.fop("addwf", &a0, "f");
                    self.fop("movf", &m.at(1), "w");
                    self.fop("addwfc", &a1, "f");
                }
                if p.off != 0 {
                    self.ins(format!("movlw 0x{:02X}", p.off & 0xFF));
                    self.fop("addwf", &a0, "f");
                    self.ins(format!("movlw 0x{:02X}", (p.off >> 8) & 0xFF));
                    self.fop("addwfc", &a1, "f");
                }
            }
            // an element of an array at a fixed address (`__at`), the index already in `__A`
            (Base::Abs { addr, .. }, None) if p.idx.is_some() => {
                let at = addr + p.off;
                self.ins(format!("movlw 0x{:02X}", at & 0xFF));
                self.fop("addwf", &a0, "f");
                self.ins(format!("movlw 0x{:02X}", (at >> 8) & 0xFF));
                self.fop("addwfc", &a1, "f");
            }
            _ => self.err("internal: an indirect place on a device register"),
        }
        let (fl, fh) = (self.sfr_mem(&format!("FSR{n}L")), self.sfr_mem(&format!("FSR{n}H")));
        self.movff(&fl, &a0);
        self.movff(&fh, &a1);
    }

    /// Zeroes `bytes` bytes of a structure or array.
    fn clear_mem(&mut self, p: &Place, bytes: u32) {
        if !p.indirect() && bytes <= 6 {
            let m = self.place_mem(p, true);
            for i in 0..bytes {
                self.fo("clrf", &m.at(i));
            }
            return;
        }
        self.point_fsr(0, p);
        // The loop counts in WREG, so a long run is done in chunks of up to 255 bytes; POSTINC0
        // carries on from where the last one stopped.
        let mut left = bytes;
        while left > 0 {
            let n = left.min(255);
            left -= n;
            self.ins(format!("movlw {n}"));
            let l = self.fresh();
            self.label(&l);
            self.ins("clrf POSTINC0, c");
            self.ins("decfsz WREG, f, c");
            self.br(Cc::Always, &l);
        }
    }

    /// `dst = src` for `bytes` bytes. FSR1 is pointed at the source first: the destination's index
    /// may read an array element (FSR0), but nothing that is an index uses FSR1.
    fn copy_mem(&mut self, dst: &Place, src: &Place, bytes: u32) {
        if !dst.indirect() && !src.indirect() && bytes <= 5 {
            let (d, s) = (self.place_mem(dst, true), self.place_mem(src, false));
            for i in 0..bytes {
                self.movff(&d.at(i), &s.at(i));
            }
            return;
        }
        let from_flash = matches!(src.base, Base::Flash(_));
        // The FSR that walks the destination.
        let mut to = 0;
        if from_flash {
            // The destination is pointed first, as its index may itself read a table and move TBLPTR. A source index
            // may read an array through FSR0, so with one the destination is walked by FSR1, which no index uses.
            to = u8::from(src.idx.is_some());
            self.point_fsr(to, dst);
            self.point_tblptr(src);
        } else {
            self.point_fsr(1, src);
            self.point_fsr(0, dst);
        }
        let mut left = bytes;
        while left > 0 {
            let n = left.min(255);
            left -= n;
            self.ins(format!("movlw {n}"));
            let l = self.fresh();
            self.label(&l);
            if from_flash {
                self.ins("tblrd*+");
                self.ins(format!("movff TABLAT, POSTINC{to}"));
            } else {
                self.ins("movff POSTINC1, POSTINC0");
            }
            self.ins("decfsz WREG, f, c");
            self.br(Cc::Always, &l);
        }
    }

    /// Points FSR`fsr` at the first byte of a RAM string (a variable or a `ByRef` parameter).
    fn point_str(&mut self, fsr: u8, p: &Place) {
        // An element picked at run time: the byte offset is worked out first, then added to the pointer.
        if let Some(idx) = &p.idx {
            self.gen_to_acc_16(idx);
        }
        match &p.base {
            Base::Var(v) => {
                self.uses[*v] += weight(self.depth);
                let sym = self.p.vars[*v].asm.clone();
                let at = if p.off == 0 { sym } else { format!("{sym}+{}", p.off) };
                self.ins(format!("lfsr {fsr}, {at}"));
            }
            Base::Ptr(v) => {
                let m = self.mem_obj(*v, self.p.vars[*v].asm.clone());
                let (l, h) = (self.sfr_mem(&format!("FSR{fsr}L")), self.sfr_mem(&format!("FSR{fsr}H")));
                self.movff(&l, &m);
                self.movff(&h, &m.at(1));
                if p.off != 0 {
                    // A String field of a structure passed ByRef.
                    self.ins(format!("movlw 0x{:02X}", p.off & 0xFF));
                    let fl = self.sfr_mem(&format!("FSR{fsr}L"));
                    self.fop("addwf", &fl, "f");
                    self.ins(format!("movlw 0x{:02X}", (p.off >> 8) & 0xFF));
                    let fh = self.sfr_mem(&format!("FSR{fsr}H"));
                    self.fop("addwfc", &fh, "f");
                }
            }
            Base::Abs { .. } | Base::Flash(_) | Base::FlashNext(_) => self.err("internal: a string in a device register or constant table"),
        }
        if p.idx.is_some() {
            let (a0, a1) = (self.a(0), self.a(1));
            let (fl, fh) = (self.sfr_mem(&format!("FSR{fsr}L")), self.sfr_mem(&format!("FSR{fsr}H")));
            self.fop("movf", &a0, "w");
            self.fop("addwf", &fl, "f");
            self.fop("movf", &a1, "w");
            self.fop("addwfc", &fh, "f");
        }
    }

    /// Points TBLPTR at a string literal in program memory (stored once, Null-terminated).
    fn point_flash(&mut self, lit: &[u8]) {
        let n = match self.lits.iter().position(|l| l == lit) {
            Some(n) => n,
            None => {
                self.lits.push(lit.to_vec());
                self.lits.len() - 1
            }
        };
        self.point_table(&format!("__STR{n}"));
    }

    /// Points TBLPTR at a label in program memory.
    fn point_table(&mut self, label: &str) {
        for (reg, op) in [("TBLPTRL", "low"), ("TBLPTRH", "high"), ("TBLPTRU", "highword")] {
            self.ins(format!("movlw {op}({label})"));
            let m = self.sfr_mem(reg);
            self.fo("movwf", &m);
        }
    }

    /// A string operand as a RAM string: a concatenation is built into its hidden String first.
    fn cat_built(&mut self, s: &StrSrc) -> StrSrc {
        let StrSrc::Cat { tmp, parts } = s else { return s.clone() };
        let crate::types::Ty::Str(cap) = tmp.ty else {
            self.err("internal: a concatenation without a String to hold it");
            return s.clone();
        };
        self.str_set(tmp, cap, parts, false);
        StrSrc::Ram(tmp.clone())
    }

    /// `dst = parts[0] + parts[1] + …` through the string helpers: FSR0 is the write pointer,
    /// `__D0` the room left, and each part is appended and the text Null-terminated.
    fn str_set(&mut self, dst: &Place, cap: u32, parts: &[StrSrc], keep: bool) {
        let todo = &parts[keep as usize..];
        if keep && todo.is_empty() {
            return;
        }
        // Char values other than constants are read first: computing one can use FSR0 and the
        // scratch bytes, and a plain variable (`s(0)` of the target itself) must not be read
        // after earlier parts have been written over it.
        let mut saved: Vec<Option<Mem>> = Vec::new();
        let mut ntemps = 0;
        for p in todo {
            match p {
                StrSrc::Char(e) if e.as_const().is_none() => {
                    saved.push(Some(self.spill(e)));
                    ntemps += 1;
                }
                _ => saved.push(None),
            }
        }
        self.point_str(0, dst);
        self.ins(format!("movlw {cap}"));
        let d0 = self.d(0);
        self.fo("movwf", &d0);
        if keep {
            self.call_helper("stre1".into());
        }
        let mut wrote = keep;
        for (p, t) in todo.iter().zip(&saved) {
            match p {
                StrSrc::Ram(pl) => {
                    self.point_str(1, pl);
                    self.call_helper("strr1".into());
                    wrote = true;
                }
                StrSrc::Lit(b) if b.is_empty() => {}
                StrSrc::Lit(b) => {
                    self.point_flash(b);
                    self.call_helper("strf1".into());
                    wrote = true;
                }
                StrSrc::Cat { .. } => self.err("internal: a concatenation inside a concatenation"),
                StrSrc::Char(e) => {
                    match t {
                        Some(m) => self.fop("movf", m, "w"),
                        None => {
                            let k = e.as_const().expect("an unspilled Char is a constant");
                            self.ins(format!("movlw 0x{:02X}", k & 0xFF));
                        }
                    }
                    self.call_helper("strc1".into());
                    wrote = true;
                }
            }
        }
        if !wrote {
            let m = self.sfr_mem("INDF0");
            self.fo("clrf", &m);
        }
        self.free(ntemps);
    }

    /// Points TBLPTR at the byte a constant-table place names: the table's address plus `off`
    /// plus the run-time byte index, if any. Clobbers `__A` when the index needs code.
    fn point_tblptr(&mut self, p: &Place) {
        let Base::Flash(f) = p.base else {
            self.err("internal: TBLPTR for a place that is not a constant table");
            return;
        };
        let sym = self.p.flash[f].asm.clone();
        let at = if p.off == 0 { sym } else { format!("{sym}+{}", p.off) };
        let (tl, th, tu) = (self.sfr_mem("TBLPTRL"), self.sfr_mem("TBLPTRH"), self.sfr_mem("TBLPTRU"));
        // A table of at most 256 bytes: an index inside it fits a byte, so only its low byte is worked out (in W)
        // and added to the address, the carry going up through TBLPTRH and TBLPTRU. (An index outside the table
        // reads some other flash byte either way.)
        if let Some(idx) = &p.idx
            && self.tgt.opt
            && (self.p.flash[f].bytes.len() as u32).saturating_sub(p.off) <= 256
            && !idx.has_call()
        {
            let low = if idx.w == 8 {
                (**idx).clone()
            } else {
                narrow_expr(idx, 8, false).unwrap_or_else(|| Ex::new(ExK::Conv(Box::new((**idx).clone())), 8, false))
            };
            self.gen_val(&low);
            self.ins(format!("addlw low({at})"));
            self.fo("movwf", &tl);
            self.ins(format!("movlw high({at})"));
            self.fo("movwf", &th);
            self.ins("movlw 0");
            self.fop("addwfc", &th, "f");
            self.ins(format!("movlw highword({at})"));
            self.fo("movwf", &tu);
            self.ins("movlw 0");
            self.fop("addwfc", &tu, "f");
            return;
        }
        if let Some(idx) = &p.idx {
            self.gen_to_acc(idx);
            let (a0, a1) = (self.a(0), self.a(1));
            self.ins(format!("movlw low({at})"));
            self.fop("addwf", &a0, "w");
            self.fo("movwf", &tl);
            self.ins(format!("movlw high({at})"));
            self.fop("addwfc", &a1, "w");
            self.fo("movwf", &th);
            self.ins(format!("movlw highword({at})"));
            self.fo("movwf", &tu);
            self.ins("movlw 0");
            self.fop("addwfc", &tu, "f");
        } else {
            for (m, op) in [(&tl, "low"), (&th, "high"), (&tu, "highword")] {
                self.ins(format!("movlw {op}({at})"));
                self.fo("movwf", m);
            }
        }
    }

    /// Whether TBLPTR already points at `p`: the read before it was of the element just below in the same table
    /// (`T(i)` then `T(i + 1)`, the pair an interpolation reads), with the same element size, and nothing since has
    /// touched TBLPTR or the index variable or let other code run. The table has at most 255 elements, so an index
    /// whose `+ 1` wraps was already outside it.
    fn tbl_continues(&self, p: &Place, n: u32) -> bool {
        let (Some((f, off, Some(old), read, at)), Base::Flash(pf), Some(new)) = (&self.tbl_last, &p.base, &p.idx) else { return false };
        if !self.tgt.opt || pf != f || *off != p.off || *read != n || self.p.flash[*f].bytes.len() as u32 / n > 255 {
            return false;
        }
        fn unscale(e: &Ex) -> (&Ex, u32) {
            match &e.k {
                ExK::Bin(BinKind::Shl, x, k) if k.as_const().is_some_and(|k| k < 8) => (x, 1 << k.as_const().unwrap()),
                ExK::Bin(BinKind::Mul, x, k) if k.as_const().is_some() => (x, k.as_const().unwrap()),
                _ => (e, 1),
            }
        }
        fn bare(e: &Ex) -> &Ex {
            match &e.k {
                ExK::Conv(x) if !x.signed => bare(x),
                _ => e,
            }
        }
        let ((xo, so), (xn, sn)) = (unscale(old), unscale(new));
        if so != n || sn != n {
            return false;
        }
        let (xo, xn) = (bare(xo), bare(xn));
        let ExK::Bin(BinKind::Add, a, one) = &xn.k else { return false };
        if one.as_const() != Some(1) || bare(a) != xo {
            return false;
        }
        let ExK::Load(vp) = &xo.k else { return false };
        let Base::Var(v) = vp.base else { return false };
        if vp.indirect() || vp.bit.is_some() || self.p.vars[v].volatile || self.p.vars[v].by_ref || !self.var_private(v) {
            return false;
        }
        let sym = &self.p.vars[v].asm;
        self.items[*at..].iter().all(|it| match it {
            Item::Comment(_) | Item::Fence => true,
            Item::Ins(t) => {
                let u = t.to_ascii_uppercase();
                !u.contains("TBL")
                    && !u.contains(&sym.to_ascii_uppercase())
                    && !u.contains("INDF")
                    && !u.contains("POSTINC")
                    && !u.contains("POSTDEC")
                    && !u.contains("PREINC")
                    && !u.contains("PLUSW")
            }
            _ => false,
        })
    }

    fn load_place(&mut self, p: &Place, n: u32) {
        if let Some(si) = self.stream_hit(p) {
            self.stream_read(si, n);
            return;
        }
        if matches!(p.base, Base::FlashNext(_)) {
            if n != 1 {
                self.err("internal: a table walk reads one byte at a time");
            }
            self.ins("tblrd*+");
            let t = self.sfr_mem("TABLAT");
            self.fop("movf", &t, "w");
            return;
        }
        if let Base::Flash(f) = p.base {
            if !self.tbl_continues(p, n) {
                self.point_tblptr(p);
            }
            let t = self.sfr_mem("TABLAT");
            for i in 0..n {
                self.ins("tblrd*+");
                if n == 1 {
                    self.fop("movf", &t, "w");
                } else {
                    let d = self.a(i);
                    self.movff(&d, &t);
                }
            }
            self.tbl_last = Some((f, p.off, p.idx.clone(), n, self.items.len()));
            return;
        }
        if p.indirect() {
            if (n == 1 || p.bytes() == n)
                && let Some(pw) = self.plusw_point(p)
            {
                if n == 1 {
                    self.fop("movf", &pw, "w");
                } else {
                    for i in 0..n {
                        if i > 0 {
                            self.ins("incf WREG, w, c");
                        }
                        let d = self.a(i);
                        self.movff(&d, &pw);
                    }
                }
                return;
            }
            self.point_fsr0(p);
            if n == 1 {
                let m = self.sfr_mem("INDF0");
                self.fop("movf", &m, "w");
            } else {
                let post = self.sfr_mem("POSTINC0");
                for i in 0..n {
                    let d = self.a(i);
                    self.movff(&d, &post);
                }
            }
            return;
        }
        let m = self.place_mem(p, false);
        if let Some(b) = p.bit {
            self.ins("movlw 0");
            let a = self.acc_flag(&m);
            self.ins(format!("btfsc {}, {b}, {a}", m.sym));
            self.ins("movlw 1");
            return;
        }
        if n == 1 {
            self.fop("movf", &m, "w");
        } else {
            for i in 0..n {
                let d = self.a(i);
                self.movff(&d, &m.at(i));
            }
        }
    }

    fn gen_conv(&mut self, inner: &Ex, w: u8, signed: bool) {
        let (n, ni) = (w as u32 / 8, Self::nb(inner));
        if n == ni {
            self.gen_val(inner);
            return;
        }
        // Reading fewer bytes of a plain variable is just a narrower load.
        if n < ni
            && let ExK::Load(p) = &inner.k
            && p.bit.is_none()
        {
            self.load_place(p, n);
            return;
        }
        // Only the low bytes of a negate, complement, add, subtract or bitwise result depend on the low bytes of the
        // operands, so `Byte = -a` (evaluated as Integer) is computed in the narrow width.
        if n < ni
            && let Some(e) = narrow_expr(inner, w, signed)
        {
            self.gen_val(&e);
            return;
        }
        self.gen_val(inner);
        if n < ni {
            if n == 1 {
                let m = self.a(0);
                self.fop("movf", &m, "w");
            }
            return;
        }
        // Widening.
        if ni == 1 {
            let m = self.a(0);
            self.fo("movwf", &m);
        }
        if inner.signed {
            self.ins("movlw 0");
            let top = self.a(ni - 1);
            self.fbit("btfsc", &top, 7);
            self.ins("movlw 0xFF");
            for i in ni..n {
                let m = self.a(i);
                self.fo("movwf", &m);
            }
        } else {
            for i in ni..n {
                let m = self.a(i);
                self.fo("clrf", &m);
            }
        }
        let _ = signed;
    }

    /// Loads a simple operand into `__A`.
    fn src_to_acc(&mut self, s: &Src, n: u32) {
        let a = self.a_wide(n);
        self.store_src(&a, n, s);
    }

    fn src_to_reg(&mut self, r: usize, s: &Src, n: u32) {
        // All `n` bytes of the register are written: it must be sized for them.
        self.scr(r, n.max(1) - 1);
        let m = self.scr(r, 0);
        self.store_src(&m, n, s);
    }

    /// Leaves `e` in `__A` (any width), copying from W when it is 8 bits.
    fn gen_to_acc(&mut self, e: &Ex) {
        if let Some(s) = self.simple(e) {
            self.src_to_acc(&s, Self::nb(e));
            return;
        }
        self.gen_val(e);
        if Self::nb(e) == 1 {
            let m = self.a(0);
            self.fo("movwf", &m);
        }
    }

    /// Evaluates `e` and saves it in a new temporary.
    fn spill(&mut self, e: &Ex) -> Mem {
        let n = Self::nb(e);
        self.gen_val(e);
        let t = self.temp(n);
        if n == 1 {
            self.fo("movwf", &t);
        } else {
            for i in 0..n {
                let a = self.a(i);
                self.movff(&t.at(i), &a);
            }
        }
        t
    }

    // ---- arithmetic -------------------------------------------------------------------

    fn gen_bin(&mut self, op: BinKind, l: &Ex, r: &Ex, e: &Ex) {
        let n = Self::nb(e);
        match op {
            BinKind::Add | BinKind::Sub | BinKind::And | BinKind::Or | BinKind::Xor => {
                if n == 1 {
                    self.bin_byte(op, l, r)
                } else {
                    self.bin_multi(op, l, r, n)
                }
            }
            BinKind::Mul => self.gen_mul(l, r, e),
            BinKind::Div | BinKind::Mod => self.gen_div(op, l, r, e),
            BinKind::Shl | BinKind::Shr => self.gen_shift(op, l, r, e),
            BinKind::Min | BinKind::Max => self.gen_minmax(op == BinKind::Max, l, r),
        }
    }

    /// Unsigned Byte `Min` / `Max`: W takes `b`, then `cpfsgt` / `cpfslt` skips the load of `a` when `b` wins.
    fn gen_minmax(&mut self, max: bool, a: &Ex, b: &Ex) {
        // The mask form reads each operand twice: only when that is harmless.
        if !self.tgt.opt && crate::ir::reread_safe(&self.p.vars, a) && crate::ir::reread_safe(&self.p.vars, b) {
            self.gen_val(&crate::expand::minmax_expand(max, a.clone(), b.clone()));
            return;
        }
        if a.w != 8 || a.signed {
            self.minmax_wide(max, a, b);
            return;
        }
        let volatile = |m: &Mem| m.reg || m.obj.is_some_and(|o| o < self.p.vars.len() && self.p.vars[o].volatile);
        // The compare reads `a` from memory, and the load reads it again: a volatile variable or a device register is
        // read once, by a spill.
        let a_mem = |s: &Self, e: &Ex| match s.simple(e) {
            Some(Src::Mem(m, _)) if !volatile(&m) => Some(m),
            _ => None,
        };
        let (a, b) = match (a_mem(self, a), a_mem(self, b)) {
            (None, Some(_)) => (b, a),
            _ => (a, b),
        };
        let (m, spilled) = match a_mem(self, a) {
            Some(m) => (m, false),
            None => (self.spill(a), true),
        };
        match self.simple(b) {
            Some(s) => self.src_to_w(&s.byte(0)),
            None => self.gen_val(b),
        }
        self.fo(if max { "cpfslt" } else { "cpfsgt" }, &m);
        self.fop("movf", &m, "w");
        if spilled {
            self.free(1);
        }
    }

    /// Signed Byte and wider `Min` / `Max`: compare the two operands, then copy the winner. `b` is left in `__A`
    /// (or W for a Byte) first when it is evaluated, so only the loser needs a copy.
    fn minmax_wide(&mut self, max: bool, a: &Ex, b: &Ex) {
        let n = Self::nb(a);
        let signed = a.signed;
        let volatile = |g: &Self, m: &Mem| m.reg || m.obj.is_some_and(|o| o < g.p.vars.len() && g.p.vars[o].volatile);
        let plain = |g: &Self, e: &Ex| match g.simple(e) {
            Some(Src::Mem(m, _)) if volatile(g, &m) => None,
            s => s,
        };
        let (a, b) = if plain(self, a).is_none() && plain(self, b).is_some() { (b, a) } else { (a, b) };
        let mut held = 0;
        let sa = match plain(self, a) {
            Some(s) => s,
            None if plain(self, b).is_some() => unreachable!(),
            None => {
                held += n;
                Src::Mem(self.spill(a), n)
            }
        };
        // `b` is in `__A` when it needed code and the Byte case keeps it in a temporary instead.
        let (sb, in_acc) = match plain(self, b) {
            Some(s) => (s, false),
            None if n == 1 => {
                held += 1;
                (Src::Mem(self.spill(b), 1), false)
            }
            None => {
                self.gen_val(b);
                (Src::Mem(self.a(0), n), true)
            }
        };
        let end = self.fresh();
        // The winner of `b` against `a` is `b` when `b < a` (Min) or `a < b` (Max).
        let (x, y) = if max { (&sa, &sb) } else { (&sb, &sa) };
        if n == 1 {
            let take_b = self.fresh();
            // Branch to take_b when b wins.
            self.ord_core(true, signed, 1, x.clone(), Some(y.clone()), None, &take_b);
            let ab = sa.byte(0);
            self.src_to_w(&ab);
            self.br(Cc::Always, &end);
            self.label(&take_b);
            let bb = sb.byte(0);
            self.src_to_w(&bb);
        } else {
            if !in_acc {
                self.src_to_acc(&sb, n);
            }
            self.ord_core(true, signed, n, x.clone(), Some(y.clone()), None, &end);
            self.src_to_acc(&sa, n);
        }
        self.label(&end);
        if held > 0 {
            self.free(held);
        }
    }

    /// `W = W op src` where W holds the left operand.
    fn w_op(&mut self, op: BinKind, s: &Bs) {
        match (op, s) {
            (BinKind::Add, Bs::Imm(k)) => {
                if *k != 0 {
                    self.ins(format!("addlw 0x{k:02X}"))
                }
            }
            (BinKind::Add, Bs::Mem(m)) => self.fop("addwf", m, "w"),
            (BinKind::Sub, Bs::Imm(k)) => {
                if *k != 0 {
                    self.ins(format!("addlw 0x{:02X}", (256 - *k as u32) & 0xFF))
                }
            }
            (BinKind::Sub, Bs::Mem(m)) => {
                self.fop("subwf", m, "w");
                self.ins("sublw 0");
            }
            (BinKind::And, Bs::Imm(k)) => self.ins(format!("andlw 0x{k:02X}")),
            (BinKind::Or, Bs::Imm(k)) => {
                if *k != 0 {
                    self.ins(format!("iorlw 0x{k:02X}"))
                }
            }
            (BinKind::Xor, Bs::Imm(k)) => {
                if *k != 0 {
                    self.ins(format!("xorlw 0x{k:02X}"))
                }
            }
            (BinKind::And, Bs::Mem(m)) => self.fop("andwf", m, "w"),
            (BinKind::Or, Bs::Mem(m)) => self.fop("iorwf", m, "w"),
            (BinKind::Xor, Bs::Mem(m)) => self.fop("xorwf", m, "w"),
            _ => unreachable!(),
        }
    }

    /// `W = src op W` where W holds the right operand.
    fn w_op_rev(&mut self, op: BinKind, s: &Bs) {
        match (op, s) {
            (BinKind::Sub, Bs::Imm(k)) => self.ins(format!("sublw 0x{k:02X}")),
            (BinKind::Sub, Bs::Mem(m)) => self.fop("subwf", m, "w"),
            _ => self.w_op(op, s),
        }
    }

    fn bin_byte(&mut self, op: BinKind, l: &Ex, r: &Ex) {
        let comm = op != BinKind::Sub;
        let ls = self.left_src(l, r);
        let rs = self.simple(r);
        if let Some(rs) = rs {
            let rb = rs.byte(0);
            match (&ls, &rb) {
                // `x - mem` with a simple `x`: `subwf` subtracts W from memory, so load the right operand and
                // subtract it from the left (no trailing negate).
                (Some(s), Bs::Mem(_)) if op == BinKind::Sub => {
                    self.src_to_w(&rb);
                    match s.byte(0) {
                        Bs::Imm(k) => self.ins(format!("sublw 0x{k:02X}")),
                        Bs::Mem(m) => self.fop("subwf", &m, "w"),
                    }
                    return;
                }
                // `k op mem` with a commutative operator: start from the memory operand.
                (Some(Src::Imm(k)), Bs::Mem(_)) if comm => {
                    self.src_to_w(&rb);
                    self.w_op(op, &Bs::Imm(*k as u8));
                    return;
                }
                (Some(s), _) => {
                    let b = s.byte(0);
                    self.src_to_w(&b);
                }
                (None, _) => self.gen_val(l),
            }
            self.w_op(op, &rb);
        } else if let Some(ls) = ls {
            self.gen_val(r);
            self.w_op_rev(op, &ls.byte(0));
        } else {
            let t = self.spill(l);
            self.gen_val(r);
            self.w_op_rev(op, &Bs::Mem(t));
            self.free(1);
        }
    }

    /// `dst op= src` over `n` bytes, with carry between bytes for add and subtract.
    fn chain(&mut self, op: BinKind, dst: &dyn Fn(&mut Self, u32) -> Mem, s: &Src, n: u32) {
        // One byte plus or minus one is a single increment or decrement.
        if n == 1
            && let Src::Imm(k) = s
        {
            let step = match (op, *k & 0xFF) {
                (BinKind::Add, 1) | (BinKind::Sub, 0xFF) => Some("incf"),
                (BinKind::Add, 0xFF) | (BinKind::Sub, 1) => Some("decf"),
                _ => None,
            };
            if let Some(name) = step {
                let d = dst(self, 0);
                self.fop(name, &d, "f");
                return;
            }
        }
        for i in 0..n {
            let b = s.byte(i);
            let d = dst(self, i);
            let (name, skip0) = match op {
                BinKind::Add => (if i == 0 { "addwf" } else { "addwfc" }, i == 0 && matches!(b, Bs::Imm(0))),
                BinKind::Sub => (if i == 0 { "subwf" } else { "subwfb" }, i == 0 && matches!(b, Bs::Imm(0))),
                BinKind::And => ("andwf", false),
                BinKind::Or => ("iorwf", matches!(b, Bs::Imm(0))),
                BinKind::Xor => ("xorwf", matches!(b, Bs::Imm(0))),
                _ => unreachable!(),
            };
            if skip0 {
                // Adding or subtracting zero changes nothing, but the next byte consumes the
                // carry: make it "no carry" (add) / "no borrow" (subtract).
                if n > 1 && matches!(op, BinKind::Add | BinKind::Sub) {
                    self.ins(if op == BinKind::Add { "bcf STATUS, 0, c" } else { "bsf STATUS, 0, c" });
                }
                continue;
            }
            match (op, &b) {
                (BinKind::And, Bs::Imm(0)) => self.fo("clrf", &d),
                (BinKind::And, Bs::Imm(0xFF)) => {}
                (BinKind::Or, Bs::Imm(0xFF)) => self.fo("setf", &d),
                _ => {
                    self.src_to_w(&b);
                    self.fop(name, &d, "f");
                }
            }
        }
    }

    /// The assembler symbol (with offset) of `&x` when `e` is the address of a variable or device register that is
    /// known at link time, so its two bytes can be added as immediates.
    fn static_addr(&mut self, e: &Ex) -> Option<String> {
        let ExK::Addr(q) = &e.k else { return None };
        if e.w != 16 || q.indirect() {
            return None;
        }
        let sym = match &q.base {
            Base::Var(v) => {
                self.uses[*v] += weight(self.depth);
                self.p.vars[*v].asm.clone()
            }
            Base::Abs { name, .. } => name.clone(),
            _ => return None,
        };
        Some(if q.off == 0 { sym } else { format!("{sym}+{}", q.off) })
    }

    fn bin_multi(&mut self, op: BinKind, l: &Ex, r: &Ex, n: u32) {
        // `&x + e` (either way round): `e` is worked out in `__A`, then the address is added as two immediates,
        // instead of being staged in a temporary first.
        if n == 2 && op == BinKind::Add && self.tgt.opt {
            for (a, o) in [(l, r), (r, l)] {
                if self.simple(o).is_none()
                    && matches!(&a.k, ExK::Addr(_))
                    && let Some(at) = self.static_addr(a)
                {
                    self.gen_to_acc(o);
                    let (a0, a1) = (self.a(0), self.a(1));
                    self.ins(format!("movlw low({at})"));
                    self.fop("addwf", &a0, "f");
                    self.ins(format!("movlw high({at})"));
                    self.fop("addwfc", &a1, "f");
                    return;
                }
            }
        }
        let comm = op != BinKind::Sub;
        let a_of = |g: &mut Self, i: u32| g.a(i);
        let ls = self.left_src(l, r);
        let rs = self.simple(r);
        if let Some(rs) = rs {
            self.gen_to_acc(l);
            self.chain(op, &a_of, &rs, n);
        } else if let Some(ls) = ls {
            self.gen_to_acc(r);
            if comm {
                self.chain(op, &a_of, &ls, n);
            } else {
                // A = L - A
                let lm = match &ls {
                    Src::Mem(m, real) if *real == n => m.clone(),
                    other => {
                        self.src_to_reg(1, other, n);
                        self.b(0)
                    }
                };
                self.rsub(&lm, n);
            }
        } else {
            let t = self.spill(l);
            self.gen_to_acc(r);
            if comm {
                self.chain(op, &a_of, &Src::Mem(t.clone(), n), n);
            } else {
                self.rsub(&t, n);
            }
            self.free(n);
        }
    }

    /// `A = M - A` over `n` bytes.
    fn rsub(&mut self, m: &Mem, n: u32) {
        for i in 0..n {
            let a = self.a(i);
            self.fop("movf", &a, "w");
            self.fop(if i == 0 { "subwf" } else { "subwfb" }, &m.at(i), "w");
            self.fo("movwf", &a);
        }
    }

    // ---- multiply, divide, shift ----------------------------------------------------------

    /// Puts `l` in `__A` and `r` in `__B` (n bytes each).
    /// True when working out `x` is known to leave `__B` as it is: a constant, a variable, an element of an array of
    /// variables indexed by such an expression, a widening, a sum with a constant or a variable, a product of two
    /// bytes, or a shift left by one.
    fn keeps_b(x: &Ex) -> bool {
        match &x.k {
            ExK::Const(_) => true,
            ExK::Conv(i) => Self::keeps_b(i),
            ExK::Load(p) => !p.is_bit() && matches!(p.base, Base::Var(_)) && p.dbit.is_none() && p.idx.as_deref().is_none_or(Self::keeps_b),
            ExK::Bin(BinKind::Shl, a, c) => c.as_const() == Some(1) && Self::keeps_b(a),
            ExK::Bin(BinKind::Add, a, c) => (c.as_const().is_some() || Self::plain_operand(c)) && Self::keeps_b(a),
            // Two zero-extended bytes (a constant of up to 0xFF counts) are one `mullw` / `mulwf` into PRODH:PRODL.
            ExK::Bin(BinKind::Mul, a, c) if x.w >= 16 => [a, c].iter().all(|f| {
                let mut f: &Ex = f;
                while let ExK::Conv(i) = &f.k
                    && i.w == f.w
                {
                    f = i;
                }
                match &f.k {
                    ExK::Conv(i) if i.w == 8 && !i.signed => Self::keeps_b(i),
                    ExK::Const(v) => *v <= 0xFF,
                    _ => false,
                }
            }),
            _ => false,
        }
    }

    /// A constant, a variable, or the unsigned widening of one: read straight from where it is, with no code that
    /// could touch `__B`.
    fn plain_operand(x: &Ex) -> bool {
        match &x.k {
            ExK::Const(_) => true,
            ExK::Load(p) => !p.is_bit() && matches!(p.base, Base::Var(_)) && p.dbit.is_none() && p.idx.is_none(),
            ExK::Conv(i) => (i.w >= x.w || !i.signed) && Self::plain_operand(i),
            _ => false,
        }
    }

    fn prep_ab(&mut self, l: &Ex, r: &Ex, n: u32) {
        let ls = self.left_src(l, r);
        let rs = self.simple(r);
        // The right operand is an element a streaming loop walks: it is read straight into `__B` (reading it moves
        // nothing in `__A`), after the left one is in `__A`.
        if n >= 2
            && let ExK::Load(q) = &r.k
            && r.w as u32 == 8 * n
            && q.bytes() == n
            && let Some(si) = self.stream_hit(q)
        {
            self.gen_to_acc(l);
            self.stream_read_to(si, n, true);
            return;
        }
        if let Some(rs) = rs {
            self.gen_to_acc(l);
            self.src_to_reg(1, &rs, n);
        } else if let Some(ls) = ls {
            self.gen_to_acc(r);
            self.a_to_b(n);
            self.src_to_acc(&ls, n);
        } else if self.tgt.opt && !l.has_call() && !r.has_call() && Self::nb(l) == n && Self::nb(r) == n && Self::keeps_b(l) {
            // `l` is worked out in `__A` and the W register and leaves `__B` alone: `r` goes to `__B` through `__A`
            // (four copies, not the eight of waiting in a temporary).
            self.gen_to_acc(r);
            self.a_to_b(n);
            self.gen_to_acc(l);
        } else if !l.has_call() && !r.has_call() && Self::nb(l) == n && Self::nb(r) == n {
            // Nothing in either operand has a side effect, so `r` can wait in the temporary and move into `__B`
            // while `l` is evaluated straight into `__A`.
            let t = self.spill(r);
            self.gen_to_acc(l);
            for i in 0..n {
                let b = self.b(i);
                self.movff(&b, &t.at(i));
            }
            self.free(n);
        } else {
            let t = self.spill(l);
            self.gen_to_acc(r);
            self.a_to_b(n);
            let a = self.a_wide(n);
            self.store_src(&a, n, &Src::Mem(t, n));
            self.free(n);
        }
    }

    fn a_to_b(&mut self, n: u32) {
        for i in 0..n {
            let (b, a) = (self.b(i), self.a(i));
            self.movff(&b, &a);
        }
    }

    fn call_helper(&mut self, name: String) {
        self.items.push(Item::Call(format!("__{name}")));
        self.helpers.insert(name);
        self.bsr = None;
    }

    /// An 8-bit multiply into PRODH:PRODL.
    fn mul8(&mut self, x: &Ex, y: &Ex) {
        let xs = self.left_src(x, y);
        let ys = self.simple(y);
        let mulw = |g: &mut Self, s: &Bs| match s {
            Bs::Imm(k) => g.ins(format!("mullw 0x{k:02X}")),
            Bs::Mem(m) => g.fo("mulwf", m),
        };
        if let Some(ys) = ys {
            match &xs {
                Some(s) => {
                    let b = s.byte(0);
                    self.src_to_w(&b)
                }
                None => self.gen_val(x),
            }
            mulw(self, &ys.byte(0));
        } else if let Some(xs) = xs {
            self.gen_val(y);
            mulw(self, &xs.byte(0));
        } else {
            let t = self.spill(x);
            self.gen_val(y);
            mulw(self, &Bs::Mem(t));
            self.free(1);
        }
    }

    fn gen_mul(&mut self, l: &Ex, r: &Ex, e: &Ex) {
        let narrow = |x: &Ex| -> Option<Ex> {
            // A conversion that keeps the width only reinterprets the sign (`Integer(Byte)` is a zero-extend inside one).
            let mut x = x;
            while let ExK::Conv(i) = &x.k
                && i.w == x.w
            {
                x = i;
            }
            match &x.k {
                ExK::Conv(i) if i.w == 8 && !i.signed => Some((**i).clone()),
                ExK::Const(v) if *v <= 0xFF => Some(Ex::konst(*v, 8, false)),
                _ => None,
            }
        };
        let n = Self::nb(e);
        if n == 1 {
            // `(x And 3) * 16`: the high nibble is clear, so `swapf` alone is the product (`mullw` and `movf PRODL`).
            let nib =
                |x: &Ex| matches!(&x.k, ExK::Bin(BinKind::And, a, b) if [a, b].iter().any(|v| v.as_const().is_some_and(|m| m & 0xF0 == 0)));
            for (x, k) in [(l, r), (r, l)] {
                if k.as_const() == Some(16) && nib(x) && self.tgt.opt {
                    self.gen_val(x);
                    self.ins("swapf WREG, w, c");
                    return;
                }
            }
            self.mul8(l, r);
            self.ins("movf PRODL, w, c");
            return;
        }
        // Two zero-extended bytes: one hardware multiply.
        if let (Some(x), Some(y)) = (narrow(l), narrow(r)) {
            self.mul8(&x, &y);
            let a0 = self.a(0);
            self.movff_sfr(&a0, "PRODL");
            let a1 = self.a(1);
            self.movff_sfr(&a1, "PRODH");
            for i in 2..n {
                let m = self.a(i);
                self.fo("clrf", &m);
            }
            return;
        }
        // A 16-bit value times a byte (zero-extended) into 16 bits: two hardware multiplies with the byte left in W
        // (`mulwf` keeps it). The product mod 2^16 is the same signed or unsigned, so there is no correction:
        // `lo = (x0 * b).lo`, `hi = (x0 * b).hi + (x1 * b).lo`. The wide operand's bytes are read once each, from
        // where it is or from `__A`.
        if n == 2 {
            for (x, y) in [(l, r), (r, l)] {
                let (Some(b), None) = (narrow(y), narrow(x)) else { continue };
                if y.as_const().is_some() || x.as_const().is_some() || Self::nb(x) != 2 {
                    continue;
                }
                let m = match self.left_src(x, &b) {
                    Some(Src::Mem(m, 2)) => {
                        self.gen_val(&b);
                        m
                    }
                    Some(_) => continue,
                    None => {
                        // The byte is read after `x` is worked out, so `x` must not be able to change it.
                        let Some(s) = self.simple(&b).filter(|_| !x.has_call()) else { continue };
                        self.gen_to_acc(x);
                        self.src_to_w(&s.byte(0));
                        self.a(0)
                    }
                };
                let (a0, a1) = (self.a(0), self.a(1));
                self.fo("mulwf", &m.at(1));
                self.movff_sfr(&a1, "PRODL");
                self.fo("mulwf", &m);
                self.movff_sfr(&a0, "PRODL");
                self.ins("movf PRODH, w, c");
                self.fop("addwf", &a1, "f");
                return;
            }
        }
        // Two sign-extended 16-bit values into 32 bits: one shared routine with four hardware multiplies, and
        // only the 16-bit operands are loaded.
        if n == 4 {
            let s16 = |x: &Ex| -> Option<Ex> {
                match &x.k {
                    ExK::Conv(i) if i.w == 16 && i.signed => Some((**i).clone()),
                    _ => None,
                }
            };
            if let (Some(x), Some(y)) = (s16(l), s16(r)) {
                self.prep_ab(&x, &y, 2);
                self.call_helper("smul4".to_string());
                return;
            }
        }
        // A constant factor: shift for a power of two, otherwise one `MULLW` per non-zero byte of it.
        let mask = crate::ir::mask(e.w);
        let (var, k) = match (l.as_const(), r.as_const()) {
            (_, Some(k)) => (l, k & mask),
            (Some(k), None) => (r, k & mask),
            _ => {
                self.prep_ab(l, r, n);
                self.call_helper(format!("mul{n}"));
                return;
            }
        };
        if k == 0 {
            if var.has_call() {
                self.gen_val(var);
            }
            self.gen_val(&Ex::konst(0, e.w, e.signed));
        } else if k.is_power_of_two() {
            if k > 1 {
                self.shift_const(var, true, false, k.trailing_zeros(), n);
            } else {
                self.gen_to_acc(var);
            }
        } else {
            // an unsigned value widened from fewer bytes has zero bytes above them: no product is made from those
            let zext = |x: &Ex| -> Option<(Ex, u32)> {
                let mut x = x;
                while let ExK::Conv(i) = &x.k
                    && i.w == x.w
                {
                    x = i;
                }
                match &x.k {
                    ExK::Conv(i) if !i.signed && i.w < x.w && i.w % 8 == 0 => Some(((**i).clone(), u32::from(i.w / 8))),
                    _ => None,
                }
            };
            let nx = narrow(var).map(|b| (b, 1)).or_else(|| zext(var));
            let op = nx.as_ref().map_or(var, |x| &x.0);
            // A plain variable is read where it is: each byte may be read once per factor byte, so not a register,
            // a `Volatile` one or one an interrupt handler uses (it could change between the reads).
            let from = match (self.tgt.opt, self.simple(op), plain_var(op)) {
                (true, Some(Src::Mem(mm, real)), Some(v)) if !mm.reg && self.var_private(v) => Some((mm, real)),
                _ => None,
            };
            let mut m = nx.as_ref().map_or(n, |x| x.1);
            if from.is_none() {
                self.gen_to_acc(op);
            }
            if let Some((_, real)) = &from {
                m = m.min(*real);
            }
            let mut pairs = Vec::new();
            for j in 0..n {
                let kj = (k >> (8 * j)) as u8;
                for i in 0..m.min(n - j) {
                    if kj != 0 {
                        pairs.push((i, j, Fac::Lit(kj)));
                    }
                }
            }
            self.mul_partials_from(n, pairs, from.as_ref().map(|f| &f.0));
        }
    }

    /// `__A = sum of the partial products` (mod 2^(8n)): each `(i, j, f)` is byte `i` of `__A` times
    /// factor byte `j`, added at byte `i + j`. The lowest pair is stored, the rest are added into `__C`.
    fn mul_partials(&mut self, n: u32, pairs: Vec<(u32, u32, Fac)>) {
        self.mul_partials_from(n, pairs, None);
    }

    /// `mul_partials` with the first factor read from `src` (a variable) instead of `__A`: `__A` is then free, so
    /// the sum is built there directly, not in `__C` and copied over (2 words a byte).
    fn mul_partials_from(&mut self, n: u32, mut pairs: Vec<(u32, u32, Fac)>, src: Option<&Mem>) {
        // 16 bits by a constant, read from a variable: the high byte's products first, the low byte's last. Each
        // byte of the variable is then read before the result byte of the same weight is written, so
        // `x = x * k` (and `x * k + c`) is built in `x` itself by `pass_retarget_build`, with no copy back.
        if n == 2
            && self.tgt.opt
            && let Some(m) = src
            && pairs.iter().all(|p| matches!(p.2, Fac::Lit(_)))
            && let Some(k0) = pairs.iter().find_map(|p| if let (0, 0, Fac::Lit(k)) = p { Some(*k) } else { None })
            && pairs.iter().any(|p| matches!(p, (1, 0, Fac::Lit(_))))
        {
            let k1 = pairs.iter().find_map(|p| if let (0, 1, Fac::Lit(k)) = p { Some(*k) } else { None });
            let (a0, a1) = (self.a(0), self.a(1));
            self.fop("movf", &m.at(1), "w");
            self.ins(format!("mullw 0x{k0:02X}"));
            self.movff_sfr(&a1, "PRODL");
            if let Some(k1) = k1 {
                self.fop("movf", m, "w");
                self.ins(format!("mullw 0x{k1:02X}"));
                self.ins("movf PRODL, w, c");
                self.fop("addwf", &a1, "f");
            }
            self.fop("movf", m, "w");
            self.ins(format!("mullw 0x{k0:02X}"));
            self.movff_sfr(&a0, "PRODL");
            self.ins("movf PRODH, w, c");
            self.fop("addwf", &a1, "f");
            return;
        }
        pairs.sort_by_key(|p| p.0 + p.1);
        let direct = src.is_some();
        let acc = |g: &mut Self, t: u32| if direct { g.a(t) } else { g.c(t) };
        for (idx, (i, j, f)) in pairs.iter().enumerate() {
            let ai = match src {
                Some(m) => m.at(*i),
                None => self.a(*i),
            };
            self.fop("movf", &ai, "w");
            match f {
                Fac::Lit(k) => self.ins(format!("mullw 0x{k:02X}")),
                Fac::B => {
                    let bj = self.b(*j);
                    self.fo("mulwf", &bj);
                }
            }
            let s = i + j;
            if idx == 0 {
                for t in 0..n {
                    let c = acc(self, t);
                    if t == s {
                        self.movff_sfr(&c, "PRODL");
                    } else if t == s + 1 {
                        self.movff_sfr(&c, "PRODH");
                    } else {
                        self.fo("clrf", &c);
                    }
                }
                continue;
            }
            let cs = acc(self, s);
            self.ins("movf PRODL, w, c");
            self.fop("addwf", &cs, "f");
            if s + 1 < n {
                let c1 = acc(self, s + 1);
                self.ins("movf PRODH, w, c");
                self.fop("addwfc", &c1, "f");
                if s + 2 < n {
                    self.ins("movlw 0");
                    for t in s + 2..n {
                        let c = acc(self, t);
                        self.fop("addwfc", &c, "f");
                    }
                }
            }
        }
        if !direct {
            for t in 0..n {
                let (a, c) = (self.a(t), self.c(t));
                self.movff(&a, &c);
            }
        }
    }

    fn movff_sfr(&mut self, dst: &Mem, sfr: &str) {
        if let Some(o) = dst.obj {
            self.uses[o] += weight(self.depth);
        }
        self.ins(format!("movff {sfr}, {}", dst.sym));
    }

    /// A multiplier `m`, shift `s` from 8 to 15 and a flag with `(n * m [+ m]) >> s == n / k` for every byte `n`, `m` a byte.
    /// The flag says the product gets `m` added (`m = floor(2^s / k)`), for the divisors such as 7 whose rounded-up
    /// multiplier does not fit a byte. The plain form and the smallest shift win, because each bit past 8 costs a `rrncf`.
    fn recip_byte(k: u32) -> Option<(u32, u32, bool)> {
        if !(3..=255).contains(&k) {
            return None;
        }
        let up = (8..=15).find_map(|s| {
            let m = (1u32 << s).div_ceil(k);
            (m <= 255 && (0..=255u32).all(|n| (n * m) >> s == n / k)).then_some((m, s, false))
        });
        up.or_else(|| {
            (8..=15).find_map(|s| {
                let m = (1u32 << s) / k;
                (m != 0 && m <= 255 && (0..=255u32).all(|n| (n * m + m) >> s == n / k)).then_some((m, s, true))
            })
        })
    }

    /// Unsigned Byte `l / k` and `l Mod k` with a constant `k`: `mullw m` and a shift of `PRODH` instead of the helper.
    fn div_byte_const(&mut self, op: BinKind, l: &Ex, k: u32) -> bool {
        let Some((m, s, inc)) = Self::recip_byte(k) else { return false };
        let src = match self.simple(l) {
            // A volatile variable is read once: `Mod` would otherwise see two different values.
            Some(Src::Mem(mem, _)) if !mem.obj.is_some_and(|o| o < self.p.vars.len() && self.p.vars[o].volatile) => Some(mem),
            _ => None,
        };
        let (n, spilled) = match src {
            Some(mem) => {
                self.fop("movf", &mem, "w");
                (mem, false)
            }
            None => {
                let t = self.spill(l);
                self.fop("movf", &t, "w");
                (t, true)
            }
        };
        self.ins(format!("mullw {m}"));
        if inc {
            // (n + 1) * m is at most 256 * m, so the sum fits the product registers and only PRODH is used.
            self.ins(format!("movlw {m}"));
            self.ins("addwf PRODL, w, c");
            self.ins("movlw 0");
            self.ins("addwfc PRODH, f, c");
        }
        match s - 8 {
            0 => self.ins("movf PRODH, w, c"),
            4 => {
                self.ins("swapf PRODH, w, c");
                self.ins("andlw 0x0F");
            }
            j => {
                self.ins("rrncf PRODH, w, c");
                for _ in 1..j {
                    self.ins("rrncf WREG, w, c");
                }
                self.ins(format!("andlw 0x{:02X}", 0xFFu32 >> j));
            }
        }
        if op == BinKind::Mod {
            self.ins(format!("mullw {k}"));
            self.ins("movf PRODL, w, c");
            self.fop("subwf", &n, "w");
        }
        if spilled {
            self.free(1);
        }
        true
    }

    /// A 16-bit multiplier `m` and shift `s` (16..=31) with `n * m >> s == n / k` for every Word `n`.
    fn recip_word(k: u32) -> Option<(u32, u32)> {
        if !(3..=0xFFFF).contains(&k) || k.is_power_of_two() {
            return None;
        }
        (16..=31).find_map(|s| {
            let m = (1u64 << s).div_ceil(k as u64);
            if m > 0xFFFF {
                return None;
            }
            (0..=0xFFFFu64).all(|n| (n * m) >> s == n / k as u64).then_some((m as u32, s))
        })
    }

    /// Unsigned Word `l / k` and `l Mod k` with a constant `k`: a 16 x 16 multiply by the reciprocal and a shift of the
    /// 32-bit product, instead of the helper. `Mod` multiplies the quotient back and subtracts it from the dividend.
    fn div_word_const(&mut self, op: BinKind, l: &Ex, k: u32) -> bool {
        let Some((m, s)) = Self::recip_word(k) else { return false };
        let t = if op == BinKind::Mod {
            let t = self.spill(l);
            self.src_to_acc(&Src::Mem(t.clone(), 2), 2);
            Some(t)
        } else {
            self.gen_to_acc(l);
            None
        };
        let mut pairs = Vec::new();
        for j in 0..2 {
            let mj = (m >> (8 * j)) as u8;
            for i in 0..2 {
                if mj != 0 {
                    pairs.push((i, j, Fac::Lit(mj)));
                }
            }
        }
        self.mul_partials(4, pairs);
        let q = s / 8;
        for i in 0..2 {
            let a = self.a(i);
            if i + q < 4 {
                let src = self.a(i + q);
                self.movff(&a, &src);
            } else {
                self.fo("clrf", &a);
            }
        }
        if s % 8 > 0 {
            self.shift_acc(false, false, s % 8, 2);
        }
        if let Some(t) = t {
            let pairs = (0..2).flat_map(|j| (0..2 - j).map(move |i| (i, j, (k >> (8 * j)) as u8))).filter(|p| p.2 != 0);
            self.mul_partials(2, pairs.map(|(i, j, b)| (i, j, Fac::Lit(b))).collect());
            self.rsub(&t, 2);
            self.free(2);
        }
        true
    }

    fn gen_div(&mut self, op: BinKind, l: &Ex, r: &Ex, e: &Ex) {
        let n = Self::nb(e);
        // An unsigned division by a constant power of two is a logical shift right, and the remainder a mask of the low
        // bits: no call of a division routine.
        if !e.signed
            && self.tgt.opt
            && let Some(k) = r.as_const()
            && k.is_power_of_two()
            && k >= 2
        {
            if op == BinKind::Div {
                self.gen_shift(BinKind::Shr, l, &Ex::konst(k.trailing_zeros(), 8, false), e);
            } else {
                let mask = Ex::konst(k - 1, e.w, false);
                if n == 1 { self.bin_byte(BinKind::And, l, &mask) } else { self.bin_multi(BinKind::And, l, &mask, n) }
            }
            return;
        }
        if n == 2
            && !e.signed
            && self.tgt.opt
            && self.p.speed
            && let Some(k) = r.as_const()
            && self.div_word_const(op, l, k)
        {
            return;
        }
        if n == 1
            && !e.signed
            && self.tgt.opt
            && let Some(k) = r.as_const()
            && self.div_byte_const(op, l, k)
        {
            return;
        }
        if op == BinKind::Div
            && e.signed
            && self.tgt.opt
            && let Some(k) = r.as_const()
            && k.is_power_of_two()
            && (2..=256).contains(&k)
        {
            self.div_signed_pow2(l, k.trailing_zeros(), n);
            return;
        }
        if op == BinKind::Mod
            && e.signed
            && self.tgt.opt
            && let Some(k) = r.as_const()
            && k.is_power_of_two()
            && (2..=256).contains(&k)
        {
            self.mod_signed_pow2(l, k.trailing_zeros(), n);
            return;
        }
        // An unsigned LongWord by a byte constant: the byte-divisor helper (a 32-step loop of about a quarter of the
        // cost, and far shorter than `__div4`). Under `Optimize = Speed` `__div4` keeps its fast path for small operands.
        // A Word by a byte constant uses the same kind of helper (`__divk2`, an 8-bit remainder: 17 words and about
        // half the cycles of `__div2`) unless the program divides Words in some other way too: `__div2` is then
        // linked anyway and a second helper would only add words.
        let fits = |k: u32| (3..=255).contains(&k) && !k.is_power_of_two();
        let word_ok = n == 2 && !self.p.speed && {
            if self.div2_other.is_none() {
                let other = crate::opt::any_ex(self.p, &|x: &Ex| match &x.k {
                    ExK::Bin(BinKind::Div | BinKind::Mod, _, d) if x.w == 16 => x.signed || !d.as_const().is_some_and(fits),
                    _ => false,
                });
                self.div2_other = Some(other);
            }
            self.div2_other == Some(false)
        };
        let byte_k = r.as_const().filter(|&k| (n == 4 || word_ok) && !e.signed && !self.p.speed && self.tgt.opt && fits(k));
        if let Some(k) = byte_k {
            self.gen_to_acc(l);
            let b0 = self.b(0);
            self.ins(format!("movlw {k}"));
            self.fo("movwf", &b0);
            self.call_helper(format!("divk{n}"));
        } else {
            self.prep_ab(l, r, n);
            let s = if e.signed { "s" } else { "" };
            self.call_helper(format!("{s}div{n}"));
        }
        if op == BinKind::Mod {
            for i in 0..n {
                let (a, c) = (self.a(i), self.c(i));
                self.movff(&a, &c);
            }
        }
        if n == 1 {
            let m = self.a(0);
            self.fop("movf", &m, "w");
        }
    }

    /// Signed `x / 2^k` (1 <= k <= 8), truncating toward zero: a negative `x` gets `2^k - 1` added, then an
    /// arithmetic shift right.
    fn div_signed_pow2(&mut self, l: &Ex, k: u32, n: u32) {
        self.gen_to_acc(l);
        let top = self.a(n - 1);
        if k == 1 {
            // The bias is the sign bit itself, taken through the carry.
            self.fop("rlcf", &top, "w");
            self.ins("movlw 0");
            for i in 0..n {
                let m = self.a(i);
                self.fop("addwfc", &m, "f");
            }
        } else {
            self.ins("movlw 0");
            self.fbit("btfsc", &top, 7);
            self.ins(format!("movlw 0x{:02X}", (1u32 << k) - 1));
            let a0 = self.a(0);
            self.fop("addwf", &a0, "f");
            self.ins("movlw 0");
            for i in 1..n {
                let m = self.a(i);
                self.fop("addwfc", &m, "f");
            }
        }
        self.shift_acc(false, true, k, n);
        if n == 1 {
            let m = self.a(0);
            self.fop("movf", &m, "w");
        }
    }

    /// Signed `x Mod 2^k` (1 <= k <= 8), the remainder taking the sign of `x`: the low `k` bits, or for a negative `x`
    /// with a non-zero low part those bits with every higher bit set.
    fn mod_signed_pow2(&mut self, l: &Ex, k: u32, n: u32) {
        self.gen_to_acc(l);
        let m = (1u32 << k) - 1;
        let (store, end) = (self.fresh(), self.fresh());
        let a0 = self.a(0);
        let top = self.a(n - 1);
        self.fop("movf", &a0, "w");
        self.ins(format!("andlw 0x{m:02X}"));
        self.fbit("btfss", &top, 7);
        self.br(Cc::Always, &store);
        self.br(Cc::Z, &store);
        if m != 0xFF {
            self.ins(format!("iorlw 0x{:02X}", !m & 0xFF));
        }
        self.fo("movwf", &a0);
        for i in 1..n {
            let b = self.a(i);
            self.fo("setf", &b);
        }
        self.br(Cc::Always, &end);
        self.label(&store);
        self.fo("movwf", &a0);
        for i in 1..n {
            let b = self.a(i);
            self.fo("clrf", &b);
        }
        self.label(&end);
        if n == 1 {
            self.fop("movf", &a0, "w");
        }
    }

    fn gen_shift(&mut self, op: BinKind, l: &Ex, r: &Ex, e: &Ex) {
        let n = Self::nb(e);
        let left = op == BinKind::Shl;
        if let Some(k) = r.as_const() {
            if k == 0 {
                self.gen_val(l);
                return;
            }
            if k >= e.w as u32 && (left || !e.signed) {
                // Everything shifted out.
                self.gen_val(&Ex::konst(0, e.w, e.signed));
                return;
            }
            if n == 1 {
                self.shift_byte(left, e.signed, k, l);
                return;
            }
            self.shift_const(l, left, e.signed, k.min(e.w as u32), n);
            return;
        }
        // Variable count.
        let ls = self.simple(l);
        if let Some(s) = ls
            && !r.has_call()
        {
            self.gen_val(r);
            let d = self.d(1);
            self.fo("movwf", &d);
            self.src_to_acc(&s, n);
        } else {
            let t = self.spill(l);
            self.gen_val(r);
            let d = self.d(1);
            self.fo("movwf", &d);
            let a = self.a_wide(n);
            self.store_src(&a, n, &Src::Mem(t, n));
            self.free(n);
        }
        let kind = if left {
            "shl"
        } else if e.signed {
            "sar"
        } else {
            "shr"
        };
        self.call_helper(format!("{kind}{n}"));
        if n == 1 {
            let m = self.a(0);
            self.fop("movf", &m, "w");
        }
    }

    fn shift_byte(&mut self, left: bool, signed: bool, k: u32, l: &Ex) {
        // Unsigned `x >> 1` of a variable: clear carry and rotate it through, 2 words (the `rrncf` form needs a mask).
        if !left
            && !signed
            && k == 1
            && self.tgt.opt
            && let Some(s) = self.simple(l)
            && let Bs::Mem(m) = s.byte(0)
        {
            self.ins("bcf STATUS, 0, c");
            self.fop("rrcf", &m, "w");
            return;
        }
        if let Some(s) = self.simple(l) {
            let b = s.byte(0);
            self.src_to_w(&b);
        } else {
            self.gen_val(l);
        }
        if left {
            if k <= 3 {
                for _ in 0..k {
                    self.ins("addwf WREG, w, c");
                }
            } else if k == 4
                && matches!(&l.k, ExK::Bin(BinKind::And, x, y) if [x, y].iter().any(|v| v.as_const().is_some_and(|m| m & 0xF0 == 0)))
            {
                // `(x And 3) << 4`: the high nibble is clear, so `swapf` alone gives the result (`mullw` and `movf PRODL`: 2 words).
                self.ins("swapf WREG, w, c");
            } else {
                self.ins(format!("mullw {}", 1u32 << k));
                self.ins("movf PRODL, w, c");
            }
        } else if !signed {
            // A right rotate by k then a mask; the rotate is the shortest of `rrncf` k times, `rlncf` 8 - k times, or
            // `swapf` (a rotate by 4) and the rest (x >> 7 is `rlncf` + `andlw 1`).
            let (swap, n, right) = [(false, k, true), (false, 8 - k, false), (true, k.abs_diff(4), k >= 4)]
                .into_iter()
                .min_by_key(|&(sw, n, _)| n + sw as u32)
                .expect("three choices");
            if swap {
                self.ins("swapf WREG, w, c");
            }
            for _ in 0..n {
                self.ins(if right { "rrncf WREG, w, c" } else { "rlncf WREG, w, c" });
            }
            self.ins(format!("andlw 0x{:02X}", 0xFFu32 >> k));
        } else {
            let a0 = self.a(0);
            self.fo("movwf", &a0);
            self.shift_acc(false, true, k, 1);
            self.fop("movf", &a0, "w");
        }
    }

    /// Whether a 16-bit value is known to be 0 to 255: a widened unsigned byte, a constant or a mask of that size, or
    /// one of those shifted right.
    fn upper_zero(e: &Ex) -> bool {
        match &e.k {
            ExK::Const(v) => *v <= 0xFF,
            ExK::Conv(i) if i.w == e.w => Self::upper_zero(i),
            ExK::Conv(i) => i.w == 8 && !i.signed,
            ExK::Bin(BinKind::And, a, b) => [a, b].iter().any(|v| v.as_const().is_some_and(|m| m <= 0xFF)),
            ExK::Bin(BinKind::Shr, a, k) => k.as_const().is_some() && Self::upper_zero(a),
            _ => false,
        }
    }

    /// Evaluates `l` into `__A` (n bytes) and shifts it by the constant `k`, 1 or more.
    fn shift_const(&mut self, l: &Ex, left: bool, signed: bool, k: u32, n: u32) {
        let byte = self.tgt.opt && n == 2 && k < 8 && Self::upper_zero(l);
        self.gen_to_acc(l);
        if byte && !left {
            // The high byte is zero and stays so.
            let a0 = self.a(0);
            self.shift_one_byte(&a0, false, k);
        } else if byte && k >= 3 {
            // One `mullw` gives both bytes of the product.
            let (a0, a1) = (self.a(0), self.a(1));
            let (lo, hi) = (self.sfr_mem("PRODL"), self.sfr_mem("PRODH"));
            self.fop("movf", &a0, "w");
            self.ins(format!("mullw {}", 1u32 << k));
            self.movff(&a0, &lo);
            self.movff(&a1, &hi);
        } else {
            self.shift_acc(left, signed, k, n);
        }
    }

    /// Shifts the byte at `m`, unsigned, by `r` (1 to 7) where it is: carry rotates for one or two places, else a
    /// rotate (`swapf` is four places) and a mask, 4 words at most.
    fn shift_one_byte(&mut self, m: &Mem, left: bool, r: u32) {
        if r <= 2 {
            for _ in 0..r {
                self.ins("bcf STATUS, 0, c");
                self.fop(if left { "rlcf" } else { "rrcf" }, m, "f");
            }
            return;
        }
        // The rotate in right places.
        let by = if left { 8 - r } else { r };
        let (swap, n, right) = [(false, by, true), (false, 8 - by, false), (true, by.abs_diff(4), by >= 4)]
            .into_iter()
            .min_by_key(|&(sw, n, _)| n + sw as u32)
            .expect("three choices");
        if swap {
            self.fop("swapf", m, "f");
        }
        for _ in 0..n {
            self.fop(if right { "rrncf" } else { "rlncf" }, m, "f");
        }
        let mask = if left { (0xFFu32 << r) & 0xFF } else { 0xFF >> r };
        self.ins(format!("movlw 0x{mask:02X}"));
        self.fop("andwf", m, "f");
    }

    /// Shifts a 16-bit value in `__A` by `r` (1 to 7), unsigned, with two `mullw`: 10 words and cycles for any `r`.
    fn shift_word_mul(&mut self, left: bool, r: u32) {
        let (a0, a1) = (self.a(0), self.a(1));
        let (lo, hi) = (self.sfr_mem("PRODL"), self.sfr_mem("PRODH"));
        let k = 1u32 << if left { r } else { 8 - r };
        // The byte whose bits cross into the other one goes second.
        let (first, second) = if left { (&a1, &a0) } else { (&a0, &a1) };
        self.fop("movf", first, "w");
        self.ins(format!("mullw {k}"));
        self.movff(first, if left { &lo } else { &hi });
        self.fop("movf", second, "w");
        self.ins(format!("mullw {k}"));
        self.fop("movf", if left { &hi } else { &lo }, "w");
        self.fop("iorwf", first, "f");
        self.movff(second, if left { &lo } else { &hi });
    }

    /// Shifts `__A` (n bytes) by the constant `k`.
    fn shift_acc(&mut self, left: bool, signed: bool, k: u32, n: u32) {
        let (q, r) = (k / 8, k % 8);
        let total = n * 8;
        if k >= total {
            // Only reachable for a signed right shift: fill with the sign.
            self.ins("movlw 0");
            let top = self.a(n - 1);
            self.fbit("btfsc", &top, 7);
            self.ins("movlw 0xFF");
            for i in 0..n {
                let m = self.a(i);
                self.fo("movwf", &m);
            }
            return;
        }
        if q > 0 {
            if left {
                for i in (q..n).rev() {
                    let (d, s) = (self.a(i), self.a(i - q));
                    self.movff(&d, &s);
                }
                for i in 0..q {
                    let m = self.a(i);
                    self.fo("clrf", &m);
                }
            } else {
                if signed {
                    self.ins("movlw 0");
                    let top = self.a(n - 1);
                    self.fbit("btfsc", &top, 7);
                    self.ins("movlw 0xFF");
                }
                for i in 0..n - q {
                    let (d, s) = (self.a(i), self.a(i + q));
                    self.movff(&d, &s);
                }
                for i in n - q..n {
                    let m = self.a(i);
                    if signed {
                        self.fo("movwf", &m);
                    } else {
                        self.fo("clrf", &m);
                    }
                }
            }
        }
        if r == 0 {
            return;
        }
        let one = |g: &mut Self| {
            if left {
                g.ins("bcf STATUS, 0, c");
                for i in q..n {
                    let m = g.a(i);
                    g.fop("rlcf", &m, "f");
                }
            } else {
                if signed {
                    // The sign into the carry: `rlcf top, w` leaves `top` alone.
                    let top = g.a(n - 1);
                    g.fop("rlcf", &top, "w");
                } else {
                    g.ins("bcf STATUS, 0, c");
                }
                for i in (0..n - q).rev() {
                    let m = g.a(i);
                    g.fop("rrcf", &m, "f");
                }
            }
        };
        let speed = self.p.speed && self.tgt.opt;
        if r >= 3 && n - q == 1 && !signed && self.tgt.opt {
            // One byte left to shift.
            let m = if left { self.a(n - 1) } else { self.a(0) };
            self.shift_one_byte(&m, left, r);
        } else if speed && r >= 4 && n == 2 && q == 0 && !signed {
            self.shift_word_mul(left, r);
        } else if r <= 2 || speed && r * (n - q + 1) <= UNROLL {
            for _ in 0..r {
                one(self);
            }
        } else {
            let d = self.d(0);
            self.ins(format!("movlw {r}"));
            self.fo("movwf", &d);
            let l = self.fresh();
            self.label(&l);
            one(self);
            self.fop("decfsz", &d, "f");
            self.br(Cc::Always, &l);
        }
    }

    // ---- conditions -----------------------------------------------------------------------

    /// Jumps to `target` when `e` evaluates to `when`; falls through otherwise.
    fn cond_jump(&mut self, e: &Ex, when: bool, target: &str) {
        match &e.k {
            ExK::Const(v) => {
                if (*v != 0) == when {
                    self.br(Cc::Always, target);
                }
            }
            ExK::NotB(x) => self.cond_jump(x, !when, target),
            ExK::AndAlso(a, b) => {
                if !when {
                    self.cond_jump(a, false, target);
                    self.cond_jump(b, false, target);
                } else {
                    let skip = self.fresh();
                    self.cond_jump(a, false, &skip);
                    self.cond_jump(b, true, target);
                    self.label(&skip);
                }
            }
            ExK::OrElse(a, b) => {
                if when {
                    self.cond_jump(a, true, target);
                    self.cond_jump(b, true, target);
                } else {
                    let skip = self.fresh();
                    self.cond_jump(a, true, &skip);
                    self.cond_jump(b, false, target);
                    self.label(&skip);
                }
            }
            ExK::Cmp(k, l, r) => {
                // `bit = 0` / `bit = 1` / `bit <> 0` is a bit test, not a compare.
                if let Some((p, set)) = bit_compare(*k, l, r) {
                    let m = self.place_mem(p, false);
                    self.fbit(if set == when { "btfsc" } else { "btfss" }, &m, p.bit.unwrap());
                    self.br(Cc::Always, target);
                    return;
                }
                // `(x And K) <> 0` tests only the bytes K touches: `btfsc` for a single bit.
                if self.tgt.opt
                    && let Some((p, bytes, ne)) = and_test(*k, l, r)
                {
                    let m = self.place_mem(p, false);
                    // Jump on "some masked bit set" when `ne == when`, else on "all masked bits clear".
                    let on_set = ne == when;
                    let skip = self.fresh();
                    let last = bytes.len() - 1;
                    for (n, &(i, mask)) in bytes.iter().enumerate() {
                        let mb = m.at(i);
                        // The final byte decides the fall-through case itself; earlier ones skip on a set bit.
                        let jump_if_set = on_set || n != last;
                        let dest = if on_set || n == last { target } else { &skip };
                        if mask.is_power_of_two() {
                            self.fbit(if jump_if_set { "btfsc" } else { "btfss" }, &mb, mask.trailing_zeros() as u8);
                            self.br(Cc::Always, dest);
                        } else {
                            self.ins(format!("movlw 0x{mask:02X}"));
                            self.fop("andwf", &mb, "w");
                            self.br(if jump_if_set { Cc::Nz } else { Cc::Z }, dest);
                        }
                    }
                    if !on_set && bytes.len() > 1 {
                        self.label(&skip);
                    }
                    return;
                }
                let kind = if when { *k } else { k.negate() };
                self.cmp_jump(kind, l, r, target);
            }
            ExK::Load(p) if p.bit.is_some() => {
                let m = self.place_mem(p, false);
                // btfsc skips the branch when the bit is clear.
                self.fbit(if when { "btfsc" } else { "btfss" }, &m, p.bit.unwrap());
                self.br(Cc::Always, target);
            }
            ExK::Load(p) if p.bytes() == 1 && !p.indirect() => {
                let m = self.place_mem(p, false);
                self.fop("movf", &m, "f");
                self.br(if when { Cc::Nz } else { Cc::Z }, target);
            }
            _ => {
                // Any other Boolean value: evaluate it and test W.
                self.gen_val(e);
                if Self::nb(e) > 1 {
                    self.err("internal: a truth value wider than one byte");
                    return;
                }
                self.ins("iorlw 0");
                self.br(if when { Cc::Nz } else { Cc::Z }, target);
            }
        }
    }

    fn cmp_jump(&mut self, kind: CmpKind, l: &Ex, r: &Ex, target: &str) {
        let n = Self::nb(l);
        let signed = l.signed;
        match kind {
            CmpKind::Eq | CmpKind::Ne => self.eq_jump(kind == CmpKind::Eq, l, r, n, target),
            _ => self.ord_jump(kind, l, r, n, signed, target),
        }
    }

    fn eq_jump(&mut self, eq: bool, l: &Ex, r: &Ex, n: u32, target: &str) {
        let mut ls = self.left_src(l, r);
        let mut rs = self.simple(r);
        let mut held = 0;
        if n == 1 {
            // `x = 0` and `x <> 0` need no W: movf sets Z.
            for (a, b) in [(&ls, &rs), (&rs, &ls)] {
                if let (Some(Src::Mem(m, _)), Some(Src::Imm(0))) = (a, b) {
                    let m = m.clone();
                    self.fop("movf", &m, "f");
                    self.br(if eq { Cc::Z } else { Cc::Nz }, target);
                    return;
                }
            }
            // `x = 255` and `x = 1`: `incf` / `decf x, w` leaves Z set exactly then (2 words, not 3). When `x` was
            // just stored from W, `pass_incdec_w` turns it into `addlw` on W.
            if self.tgt.opt {
                for (a, b) in [(&ls, &rs), (&rs, &ls)] {
                    if let (Some(Src::Mem(m, _)), Some(Src::Imm(k @ (1 | 0xFF)))) = (a, b) {
                        let (m, op) = (m.clone(), if *k == 1 { "decf" } else { "incf" });
                        self.fop(op, &m, "w");
                        self.br(if eq { Cc::Z } else { Cc::Nz }, target);
                        return;
                    }
                }
            }
            let other = match (&ls, &rs) {
                (Some(a), Some(b)) => {
                    // Start from a memory operand so a constant folds into the xor.
                    let (first, second) = if matches!(a, Src::Imm(_)) && matches!(b, Src::Mem(..)) { (b, a) } else { (a, b) };
                    let fb = first.byte(0);
                    self.src_to_w(&fb);
                    second.byte(0)
                }
                (None, Some(b)) => {
                    self.gen_val(l);
                    b.byte(0)
                }
                (Some(a), None) => {
                    self.gen_val(r);
                    a.byte(0)
                }
                (None, None) => {
                    let t = self.spill(l);
                    held = 1;
                    self.gen_val(r);
                    Bs::Mem(t)
                }
            };
            match other {
                Bs::Imm(k) => self.ins(format!("xorlw 0x{k:02X}")),
                Bs::Mem(m) => self.fop("xorwf", &m, "w"),
            }
            self.br(if eq { Cc::Z } else { Cc::Nz }, target);
            if held > 0 {
                self.free(held);
            }
            return;
        }
        // Wide `x = 0` / `x <> 0`: OR the bytes together in W (n + 1 words, the byte-by-byte test is 2n).
        if self.tgt.opt {
            for (a, b) in [(&ls, &rs), (&rs, &ls)] {
                if let (Some(Src::Mem(m, real)), Some(Src::Imm(0))) = (a, b)
                    && *real == n
                {
                    let m = m.clone();
                    self.fop("movf", &m, "w");
                    for i in 1..n {
                        self.fop("iorwf", &m.at(i), "w");
                    }
                    self.br(if eq { Cc::Z } else { Cc::Nz }, target);
                    return;
                }
            }
        }
        // Wide: both operands as byte sources.
        if ls.is_none() && rs.is_none() {
            let t = self.spill(l);
            held += n;
            ls = Some(Src::Mem(t, n));
        }
        if rs.is_none() {
            self.gen_val(r);
            rs = Some(Src::Mem(self.a(0), n));
        }
        if ls.is_none() {
            self.gen_val(l);
            ls = Some(Src::Mem(self.a(0), n));
        }
        let (ls, rs) = (ls.unwrap(), rs.unwrap());
        let skip = self.fresh();
        for i in 0..n {
            let (lb, rb) = (ls.byte(i), rs.byte(i));
            match (&lb, &rb) {
                // A byte against 0xFF or 1: `incf` / `decf` it into W sets Z exactly when it matches.
                (Bs::Imm(k @ (1 | 0xFF)), Bs::Mem(m)) | (Bs::Mem(m), Bs::Imm(k @ (1 | 0xFF))) if self.tgt.opt => {
                    let op = if *k == 1 { "decf" } else { "incf" };
                    let m = m.clone();
                    self.fop(op, &m, "w");
                }
                (Bs::Imm(_), Bs::Mem(_)) => {
                    self.src_to_w(&rb);
                    if let Bs::Imm(k) = lb {
                        self.ins(format!("xorlw 0x{k:02X}"));
                    }
                }
                _ => {
                    self.src_to_w(&lb);
                    match rb {
                        Bs::Imm(k) => self.ins(format!("xorlw 0x{k:02X}")),
                        Bs::Mem(m) => self.fop("xorwf", &m, "w"),
                    }
                }
            }
            if eq {
                // Any differing byte means not equal; only the last byte can take the branch.
                if i + 1 < n {
                    self.br(Cc::Nz, &skip);
                } else {
                    self.br(Cc::Z, target);
                }
            } else {
                self.br(Cc::Nz, target);
            }
        }
        if eq {
            self.label(&skip);
        }
        if held > 0 {
            self.free(held);
        }
    }

    /// Branches on the carry of `X - Y` (already computed) for unsigned `X < Y` / `X >= Y`.
    fn flag_branch(&mut self, lt: bool, target: &str) {
        self.br(if lt { Cc::Nc } else { Cc::C }, target);
    }

    /// An ordered compare with one constant side, as `x op K` with the constant on the right, and `x > K` /
    /// `x <= K` as `x >= K + 1` / `x < K + 1`, so the cases below see one form: the constant folds into the
    /// subtract instead of being staged in `__B`, and `x > -1` reaches the sign-bit test. K + 1 is not taken when
    /// it would wrap (K the largest value of the type), when `x > 0` / `x <= 0` has the OR test below (a signed
    /// multi-byte variable), or for one byte when `x` needs code (W - K has no single instruction; `sublw` gives
    /// K - W, which is the `>` / `<=` form). `None` when neither side, or both, is a constant.
    fn const_right<'e>(&self, kind: CmpKind, l: &'e Ex, r: &'e Ex, n: u32, signed: bool) -> Option<(CmpKind, &'e Ex, Ex)> {
        let imm = |e: &Ex| match self.simple(e) {
            Some(Src::Imm(k)) => Some(k),
            _ => None,
        };
        let (kind, x, k) = match (imm(l), imm(r)) {
            (None, Some(k)) => (kind, l, k),
            (Some(k), None) => {
                let flipped = match kind {
                    CmpKind::Lt => CmpKind::Gt,
                    CmpKind::Gt => CmpKind::Lt,
                    CmpKind::Le => CmpKind::Ge,
                    _ => CmpKind::Le,
                };
                (flipped, r, k)
            }
            _ => return None,
        };
        // `simple` masks a constant to the operand's width, so K + 1 only has to stay below the top value.
        let top = if signed { mask(x.w) >> 1 } else { mask(x.w) };
        let xs = self.simple(x);
        let or_test = signed && n >= 2 && k == 0 && matches!(xs, Some(Src::Mem(_, real)) if real == n);
        let bump = matches!(kind, CmpKind::Gt | CmpKind::Le) && k != top && !or_test && (n >= 2 || xs.is_some());
        let (kind, k) = match kind {
            CmpKind::Gt if bump => (CmpKind::Ge, k.wrapping_add(1) & mask(x.w)),
            CmpKind::Le if bump => (CmpKind::Lt, k.wrapping_add(1) & mask(x.w)),
            _ => (kind, k),
        };
        Some((kind, x, Ex::konst(k, x.w, x.signed)))
    }

    fn ord_jump(&mut self, kind: CmpKind, l: &Ex, r: &Ex, n: u32, signed: bool, target: &str) {
        let norm;
        let (kind, l, r) = match self.const_right(kind, l, r, n, signed).filter(|_| self.tgt.opt) {
            Some((kind, x, k)) => {
                norm = k;
                (kind, x, &norm)
            }
            None => (kind, l, r),
        };
        // Unsigned `x >= 1` and `x < 1` (so also `x > 0`, `x <= 0`, `0 < x`) on a variable are `x <> 0` and `x = 0`:
        // `movf`/`iorwf` and one branch instead of a subtract per byte.
        if !signed
            && self.tgt.opt
            && matches!(kind, CmpKind::Lt | CmpKind::Ge)
            && matches!(self.simple(r), Some(Src::Imm(1)))
            && matches!(self.simple(l), Some(Src::Mem(_, real)) if real == n)
        {
            self.eq_jump(kind == CmpKind::Lt, l, &Ex::konst(0, l.w, l.signed), n, target);
            return;
        }
        // A signed value against zero is a test of its sign bit: `x < 0` and `x >= 0`.
        if signed && self.tgt.opt {
            let zero = |g: &Self, e: &Ex| matches!(g.simple(e), Some(Src::Imm(0)));
            let sign = match kind {
                CmpKind::Lt | CmpKind::Ge if zero(self, r) => Some(l),
                _ => None,
            };
            if let Some(x) = sign {
                let neg = kind == CmpKind::Lt;
                if let Some(Src::Mem(m, real)) = self.simple(x)
                    && real == n
                {
                    self.fbit(if neg { "btfsc" } else { "btfss" }, &m.at(n - 1), 7);
                    self.br(Cc::Always, target);
                    return;
                }
                if !x.has_call() && n == 1 {
                    // The flags of `iorlw 0` carry the sign of W.
                    self.gen_val(x);
                    self.ins("iorlw 0");
                    self.br(if neg { Cc::N } else { Cc::Nn }, target);
                    return;
                }
            }
        }
        // `x > 0` and `x <= 0` on a signed multi-byte variable: the sign bit decides a negative value, and an OR of
        // the bytes in W tells zero from positive.
        if signed && n >= 2 && self.tgt.opt {
            let zero = |g: &Self, e: &Ex| matches!(g.simple(e), Some(Src::Imm(0)));
            let pos = match kind {
                CmpKind::Gt if zero(self, r) => Some((l, true)),
                CmpKind::Le if zero(self, r) => Some((l, false)),
                _ => None,
            };
            if let Some((x, gt)) = pos
                && let Some(Src::Mem(m, real)) = self.simple(x)
                && real == n
            {
                if gt {
                    let fall = self.fresh();
                    self.fbit("btfsc", &m.at(n - 1), 7);
                    self.br(Cc::Always, &fall);
                    self.fop("movf", &m, "w");
                    for i in 1..n {
                        self.fop("iorwf", &m.at(i), "w");
                    }
                    self.br(Cc::Nz, target);
                    self.label(&fall);
                } else {
                    self.fbit("btfsc", &m.at(n - 1), 7);
                    self.br(Cc::Always, target);
                    self.fop("movf", &m, "w");
                    for i in 1..n {
                        self.fop("iorwf", &m.at(i), "w");
                    }
                    self.br(Cc::Z, target);
                }
                return;
            }
        }
        // An unsigned 16-bit compare against a multiple of 256 (`x >= 256`, `x < 512`, and so `x > 255`, `x <= 511`)
        // only looks at the high byte.
        if !signed
            && n == 2
            && self.tgt.opt
            && matches!(kind, CmpKind::Lt | CmpKind::Ge)
            && let (Some(Src::Mem(m, 2)), Some(Src::Imm(b))) = (self.simple(l), self.simple(r))
            && b % 256 == 0
            && (256..=255 * 256).contains(&b)
        {
            let hi = m.at(1);
            let lt = kind == CmpKind::Lt;
            if b == 256 {
                self.fop("movf", &hi, "f");
                self.br(if lt { Cc::Z } else { Cc::Nz }, target);
            } else {
                self.ins(format!("movlw {}", b >> 8));
                self.fop("subwf", &hi, "w");
                self.br(if lt { Cc::Nc } else { Cc::C }, target);
            }
            return;
        }
        // Reduce to `X < Y` or `X >= Y`, swapping the operands for > and <=.
        let swapped = matches!(kind, CmpKind::Gt | CmpKind::Le);
        let lt = matches!(kind, CmpKind::Lt | CmpKind::Gt);
        let mut ls = self.left_src(l, r);
        let mut rs = self.simple(r);
        let mut held = 0;
        if ls.is_none() && rs.is_none() {
            // Both need code: evaluate `l` first and keep it.
            let t = self.spill(l);
            held += n;
            ls = Some(Src::Mem(t, n));
        }
        let (xe, ye, mut xs, ys) = if swapped { (r, l, rs.take(), ls.take()) } else { (l, r, ls.take(), rs.take()) };
        // One unsigned byte, X needing code and Y in memory: X is left in W and compared where it is. `cpfsgt Y`
        // skips when Y > W, so the instruction after it runs exactly when X >= Y; no temporary, two words fewer.
        if xs.is_none()
            && n == 1
            && !signed
            && self.tgt.opt
            && held == 0
            && let Some(Src::Mem(ym, 1)) = &ys
            && !ym.reg
        {
            let ym = ym.clone();
            self.gen_val(xe);
            self.fo("cpfsgt", &ym);
            if lt {
                let over = self.fresh();
                self.br(Cc::Always, &over);
                self.br(Cc::Always, target);
                self.label(&over);
            } else {
                self.br(Cc::Always, target);
            }
            return;
        }
        // X must be constant or memory. Against a constant Y (`x - 2000 < 1001` of a range test), X is computed
        // into __A: Y needs no code, so nothing overwrites it, and the constant folds into the subtract.
        if xs.is_none() {
            if self.tgt.opt && n >= 2 && matches!(ys, Some(Src::Imm(_))) {
                self.gen_val(xe);
                xs = Some(Src::Mem(self.a(0), n));
            } else {
                let t = self.spill(xe);
                held += n;
                xs = Some(Src::Mem(t, n));
            }
        }
        self.ord_core(lt, signed, n, xs.unwrap(), ys, Some(ye), target);
        if held > 0 {
            self.free(held);
        }
    }

    /// `X < Y` (`lt`) or `X >= Y` branches to `target`. `X` is a constant or memory; `Y` is too, or is `ye`
    /// (evaluated here, after which `X` must not live in `__A`/`__B`).
    #[allow(clippy::too_many_arguments)]
    fn ord_core(&mut self, lt: bool, signed: bool, n: u32, xs: Src, mut ys: Option<Src>, ye: Option<&Ex>, target: &str) {
        // A signed `X < 0` / `X >= 0` is X's sign bit (X computed into __A; a variable is caught in `ord_jump`).
        if signed
            && n >= 2
            && self.tgt.opt
            && matches!(ys, Some(Src::Imm(0)))
            && let Src::Mem(m, real) = &xs
            && *real == n
        {
            self.fbit(if lt { "btfsc" } else { "btfss" }, &m.at(n - 1), 7);
            self.br(Cc::Always, target);
            return;
        }
        if n == 1 {
            match ys.take() {
                Some(s) => {
                    let b = s.byte(0);
                    self.src_to_w(&b);
                }
                None => self.gen_val(ye.expect("a right side that needs code")),
            }
            match xs.byte(0) {
                Bs::Imm(k) => self.ins(format!("sublw 0x{k:02X}")),
                Bs::Mem(m) => self.fop("subwf", &m, "w"),
            }
        } else {
            // Y first when it needs code (it may use __B), then X as memory.
            if ys.is_none() {
                self.gen_val(ye.expect("a right side that needs code"));
                ys = Some(Src::Mem(self.a(0), n));
            }
            let ys = ys.unwrap();
            let xm = match xs {
                Src::Mem(m, real) if real == n => m,
                other => {
                    self.src_to_reg(1, &other, n);
                    self.b(0)
                }
            };
            // Against a constant: the low bytes of the constant that are zero cannot borrow, so the subtract starts
            // at its first non-zero byte. A signed compare is decided by X's sign bit when the signs differ and is
            // the unsigned compare when they agree, which needs no biased copy of the top byte.
            if self.tgt.opt
                && let Src::Imm(k) = &ys
            {
                let k = *k;
                let first = (0..n).find(|i| (k >> (8 * i)) & 0xFF != 0).unwrap_or(n - 1).min(n - 1);
                let core = |g: &mut Self| {
                    for i in first..n {
                        g.ins(format!("movlw 0x{:02X}", (k >> (8 * i)) & 0xFF));
                        g.fop(if i == first { "subwf" } else { "subwfb" }, &xm.at(i), "w");
                    }
                };
                if !signed {
                    core(self);
                    self.flag_branch(lt, target);
                    return;
                }
                let kneg = (k >> (8 * n - 1)) & 1 == 1;
                let top = xm.at(n - 1);
                // The sign of X alone settles it when it differs from K's: a negative X is below a K >= 0, a
                // non-negative X is not below a negative K.
                let settled_true = lt != kneg;
                self.fbit(if kneg { "btfss" } else { "btfsc" }, &top, 7);
                if settled_true {
                    self.br(Cc::Always, target);
                    core(self);
                    self.flag_branch(lt, target);
                } else {
                    let skip = self.fresh();
                    self.br(Cc::Always, &skip);
                    core(self);
                    self.flag_branch(lt, target);
                    self.label(&skip);
                }
                return;
            }
            // Signed: add 0x80 to both top bytes and compare unsigned, so only the carry chain matters. The overflow
            // flag of a multi-byte subtract is not relied on: the MDB simulator gives OV = 0 for `SUBWFB` of
            // 0x80 - 0x7F with borrow. X's biased top byte is
            // staged in __D2; Y's is biased in W just before the last subtract (XORLW changes only N and Z, so the
            // borrow survives), which needs no second register.
            // Only a signed compare takes a scratch register (an unsigned one must not reserve __D0..__D2).
            let d2 = signed.then(|| self.d(2));
            if let Some(d2) = &d2 {
                self.fop("movf", &xm.at(n - 1), "w");
                self.ins("xorlw 0x80");
                self.fo("movwf", d2);
            }
            for i in 0..n {
                let yb = ys.byte(i);
                if let Some(d2) = d2.as_ref().filter(|_| i + 1 == n) {
                    match yb {
                        Bs::Imm(k) => self.ins(format!("movlw 0x{:02X}", k ^ 0x80)),
                        Bs::Mem(_) => {
                            self.src_to_w(&yb);
                            self.ins("xorlw 0x80");
                        }
                    }
                    self.fop("subwfb", d2, "w");
                } else {
                    self.src_to_w(&yb);
                    self.fop(if i == 0 { "subwf" } else { "subwfb" }, &xm.at(i), "w");
                }
            }
            self.flag_branch(lt, target);
            return;
        }
        if signed {
            // One byte: W holds X - Y from SUBWF or SUBLW, both of which set N and OV, and signed X < Y is N xor OV.
            // Flipping W's sign bit when OV is set (XORLW sets N) leaves N alone as the answer: one branch instead
            // of `bov`/`bn`/`bra`/`bnn`.
            self.ins("btfsc STATUS, 3, c");
            self.ins("xorlw 0x80");
            self.br(if lt { Cc::N } else { Cc::Nn }, target);
            return;
        }
        self.flag_branch(lt, target);
    }

    // ---- statements -----------------------------------------------------------------------

    /// Works out a table address of one or two bytes in `TBLPTR` itself. Not one that is itself read from a table, or that calls
    /// a routine: those use `TBLPTR` on the way.
    fn sum_to_tblptr(&mut self, e: &Ex) -> bool {
        struct Reads(bool);
        impl crate::opt::Visit for Reads {
            fn ex(&mut self, e: &Ex) {
                self.0 |= match &e.k {
                    ExK::Load(p) => !matches!(p.base, Base::Var(_)) || p.idx.is_some(),
                    ExK::Const(_) | ExK::FlashAddr(..) | ExK::Conv(_) => false,
                    ExK::Bin(op, ..) => !matches!(op, BinKind::Add | BinKind::Sub),
                    _ => true,
                };
            }
        }
        let mut r = Reads(false);
        crate::opt::w_ex(&mut r, e);
        let Some(addr) = self.sfr_mem("TBLPTRL").addr.filter(|_| self.tgt.opt && !r.0) else { return false };
        let to = Place {
            base: Base::Abs { name: "TBLPTRL".into(), addr },
            off: 0,
            bit: None,
            idx: None,
            dbit: None,
            ty: crate::types::Ty::Int(e.w, false),
        };
        self.store(&to, e);
        true
    }

    fn store(&mut self, p: &Place, e: &Ex) {
        if let Some(si) = self.stream_hit(p) {
            self.stream_write(si, e);
            return;
        }
        // `arr(i) = 0`, `= 255`, `arr(i) = arr(i) + 1` and `- 1` on a one-byte element reached through PLUSW0: the
        // instruction takes no operand from W, which holds the index (a `movlw` would overwrite it).
        if p.indirect() && p.bytes() == 1 && p.bit.is_none() && self.tgt.opt {
            let op = match &e.k {
                ExK::Const(0) => Some("clrf"),
                ExK::Const(k) if *k & 0xFF == 0xFF && e.w == 8 => Some("setf"),
                ExK::Bin(op @ (BinKind::Add | BinKind::Sub), l, r) if e.w == 8 => {
                    let same =
                        |x: &Ex| matches!(&x.k, ExK::Load(q) if q == p) && !x.has_call() && crate::ir::steady_address(&self.p.vars, p);
                    match (op, r.as_const(), l.as_const()) {
                        (BinKind::Add, Some(1), _) if same(l) => Some("incf"),
                        (BinKind::Add, _, Some(1)) if same(r) => Some("incf"),
                        (BinKind::Add, Some(255), _) if same(l) => Some("decf"),
                        (BinKind::Sub, Some(1), _) if same(l) => Some("decf"),
                        (BinKind::Sub, Some(255), _) if same(l) => Some("incf"),
                        _ => None,
                    }
                }
                _ => None,
            };
            if let Some(op) = op
                && let Some(pw) = self.plusw_point(p)
            {
                match op {
                    "incf" | "decf" => self.fop(op, &pw, "f"),
                    _ => self.fo(op, &pw),
                }
                return;
            }
        }
        // `arr(i) = arr(i) op operand` with an operand that needs no code: point FSR0 once, then work on the element
        // in place (the operand goes through W after the pointer is set, which uses W for the index).
        if p.indirect()
            && self.tgt.opt
            && p.bit.is_none()
            && p.bytes() <= 4
            && !p.idx.as_ref().is_some_and(|i| i.has_call())
            && crate::ir::steady_address(&self.p.vars, p)
            && let ExK::Bin(op @ (BinKind::Add | BinKind::Sub | BinKind::And | BinKind::Or | BinKind::Xor), l, r) = &e.k
            && e.w as u32 == 8 * p.bytes()
        {
            let same = |x: &Ex| matches!(&x.k, ExK::Load(q) if q == p) && x.w == e.w;
            let operand = if same(l) {
                Some(&**r)
            } else if *op != BinKind::Sub && same(r) {
                Some(&**l)
            } else {
                None
            };
            if let Some(src) = operand.and_then(|x| self.simple(x)) {
                let n = p.bytes();
                // One byte, plus or minus 1: `incf` / `decf` on the byte, no constant in W.
                let step = match (op, &src) {
                    (BinKind::Add, Src::Imm(1)) | (BinKind::Sub, Src::Imm(255)) => Some("incf"),
                    (BinKind::Sub, Src::Imm(1)) | (BinKind::Add, Src::Imm(255)) => Some("decf"),
                    _ => None,
                };
                if let Some(step) = step.filter(|_| n == 1) {
                    self.point_fsr0(p);
                    let ind = self.sfr_mem("INDF0");
                    self.fop(step, &ind, "f");
                    return;
                }
                self.point_fsr0(p);
                let (post, ind) = (self.sfr_mem("POSTINC0"), self.sfr_mem("INDF0"));
                for i in 0..n {
                    let b = src.byte(i);
                    let name = match (op, i) {
                        (BinKind::Add, 0) => "addwf",
                        (BinKind::Add, _) => "addwfc",
                        (BinKind::Sub, 0) => "subwf",
                        (BinKind::Sub, _) => "subwfb",
                        (BinKind::And, _) => "andwf",
                        (BinKind::Or, _) => "iorwf",
                        _ => "xorwf",
                    };
                    self.src_to_w(&b);
                    self.fop(name, if i + 1 < n { &post } else { &ind }, "f");
                }
                return;
            }
        }
        // The element a walking loop is at: the value goes straight to INDF0 (no index in W to protect).
        if self.walk_hit(p) && e.w == 8 {
            let ind = self.sfr_mem("INDF0");
            match self.simple(e) {
                Some(sv) => self.put_byte(&ind, &sv.byte(0)),
                None => {
                    self.gen_val(e);
                    self.fo("movwf", &ind);
                }
            }
            return;
        }
        // `a[i] = *s` of two to four bytes into a small array picked by a Byte variable, from a place named through a pointer
        // or an index: FSR0 points at the source, FSR1 at the array (`lfsr 1`, W the offset), and the bytes go across
        // `movff POSTINC0, PLUSW1`, not through a temporary.
        if p.indirect()
            && self.tgt.opt
            && (2..=4).contains(&p.bytes())
            && e.w as u32 == 8 * p.bytes()
            && let ExK::Load(q) = &e.k
            && q.indirect()
            && q.bit.is_none()
            && q.dbit.is_none()
            && q.bytes() == p.bytes()
            && !matches!(q.base, Base::Flash(_) | Base::FlashNext(_))
            && self.plusw_shape(q).is_none()
            && !self.walk_hit(p)
            && !self.walk_hit(q)
            && !q.sel().any(|x| x.has_call())
            && let Some((x, shift)) = self.plusw_shape(p)
            && byte_math(&x)
            && let Base::Var(v) = &p.base
            && self.tgt.sfr.contains_key("PLUSW1")
        {
            let n = p.bytes();
            self.point_fsr(0, q);
            match self.simple(&x) {
                Some(xs) => self.src_to_w(&xs.byte(0)),
                None => self.gen_val(&x),
            }
            for _ in 0..shift {
                self.ins("addwf WREG, w, c");
            }
            self.uses[*v] += 1;
            let sym = &self.p.vars[*v].asm;
            let at = if p.off == 0 { sym.clone() } else { format!("{sym}+{}", p.off) };
            self.ins(format!("lfsr 1, {at}"));
            let (post, pw) = (self.sfr_mem("POSTINC0"), self.sfr_mem("PLUSW1"));
            for i in 0..n {
                if i > 0 {
                    self.ins("incf WREG, w, c");
                }
                self.movff(&pw, &post);
            }
            return;
        }
        if p.indirect() {
            // The value is settled before FSR0 is loaded, since computing either can use FSR0.
            let n = p.bytes();
            let post = self.sfr_mem("POSTINC0");
            let direct = |s: &Src| (0..n).all(|i| matches!(s.byte(i), Bs::Mem(_) | Bs::Imm(0 | 0xFF)));
            // Another constant is staged in a temporary first: a `movlw` would overwrite the index in W.
            if let Some(s) = self.simple(e).filter(|s| direct(s) || self.plusw_shape(p).is_none()) {
                // A constant goes through W, which holds the index at the access: it keeps the long form.
                // (or a 0 / 255 byte, which `clrf` / `setf` write without W)
                if direct(&s)
                    && let Some(pw) = self.plusw_point(p)
                {
                    for i in 0..n {
                        if i > 0 {
                            self.ins("incf WREG, w, c");
                        }
                        match s.byte(i) {
                            Bs::Mem(src) => self.movff(&pw, &src),
                            Bs::Imm(0) => self.fo("clrf", &pw),
                            _ => self.fo("setf", &pw),
                        }
                    }
                    return;
                }
                self.point_fsr0(p);
                let ind = self.sfr_mem("INDF0");
                for i in 0..n {
                    self.put_byte(if i + 1 < n { &post } else { &ind }, &s.byte(i));
                }
            } else if n == 1 && e.w == 8 && self.tgt.opt && self.plain_pointer(p) {
                // `*p = value`: the two `movff` that load FSR0 leave W alone, so the value waits there.
                self.gen_val(e);
                self.point_fsr0(p);
                let ind = self.sfr_mem("INDF0");
                self.fo("movwf", &ind);
            } else if n == 1
                && e.w == 8
                && self.tgt.opt
                && byte_math(e)
                && self.simple(e).is_none()
                && self.plusw_shape(p).is_none()
                && !p.sel().any(|x| x.has_call())
            {
                // A value that leaves FSR0 alone is worked out once the pointer is set, as a simple one is.
                self.point_fsr0(p);
                self.gen_val(e);
                let ind = self.sfr_mem("INDF0");
                self.fo("movwf", &ind);
            } else {
                // A constant (or a mix of constants and variables) is written into the temporary directly, not
                // built in `__A` and copied.
                let t = match self.simple(e) {
                    Some(s) if self.tgt.opt => {
                        let t = self.temp(n);
                        self.store_src(&t, n, &s);
                        t
                    }
                    _ => self.spill(e),
                };
                if let Some(pw) = self.plusw_point(p) {
                    for i in 0..n {
                        if i > 0 {
                            self.ins("incf WREG, w, c");
                        }
                        self.movff(&pw, &t.at(i));
                    }
                    self.free(n);
                    return;
                }
                self.point_fsr0(p);
                let ind = self.sfr_mem("INDF0");
                for i in 0..n {
                    self.movff(if i + 1 < n { &post } else { &ind }, &t.at(i));
                }
                self.free(n);
            }
            return;
        }
        if let Some(b) = p.bit {
            self.store_bit(p, b, e);
            return;
        }
        let n = p.bytes();
        let dst = self.place_mem(p, true);
        if let Some(s) = self.simple(e) {
            self.store_src(&dst, n, &s);
            return;
        }
        // `y = Not x` and `y = -x` (`0 - x`) of a variable as wide as `y`: byte by byte through W, or in `y` itself
        // when `x` is `y`, instead of a copy into `__A`, the operation there and a copy out.
        if self.tgt.opt && !dst.reg {
            let (com, inner) = match &e.k {
                ExK::Com(x) => (true, Some(&**x)),
                ExK::Neg(x) => (false, Some(&**x)),
                ExK::Bin(BinKind::Sub, z, x) if z.as_const() == Some(0) => (false, Some(&**x)),
                _ => (false, None),
            };
            if let Some(x) = inner
                && e.w as u32 == 8 * n
                && let Some(Src::Mem(sm, real)) = self.simple(x)
                && real == n
                && !sm.reg
            {
                let same = (0..n).all(|i| same_mem(&dst.at(i), &sm.at(i)));
                let apart = (0..n).all(|i| (0..n).all(|j| !same_mem(&dst.at(i), &sm.at(j))));
                if same && com {
                    for i in 0..n {
                        self.fop("comf", &dst.at(i), "f");
                    }
                    return;
                }
                if same && n >= 2 {
                    for i in (1..n).rev() {
                        self.fop("comf", &dst.at(i), "f");
                    }
                    self.fo("negf", &dst);
                    self.ins("movlw 0");
                    for i in 1..n {
                        self.fop("addwfc", &dst.at(i), "f");
                    }
                    return;
                }
                if same {
                    self.fo("negf", &dst);
                    return;
                }
                if apart && com {
                    for i in 0..n {
                        self.fop("comf", &sm.at(i), "w");
                        self.fo("movwf", &dst.at(i));
                    }
                    return;
                }
                if apart && n >= 2 {
                    // 0 - x: the low byte with `sublw`, each higher one as 0 - x - borrow (`subfwb`: W - f - borrow).
                    self.fop("movf", &sm, "w");
                    self.ins("sublw 0");
                    self.fo("movwf", &dst);
                    for i in 1..n {
                        self.ins("movlw 0");
                        self.fop("subfwb", &sm.at(i), "w");
                        self.fo("movwf", &dst.at(i));
                    }
                    return;
                }
            }
        }
        // `w = @x` (the address of a variable or SFR, a Word): the two address bytes are written straight into the
        // destination, not built in `__A` and copied out.
        if n == 2
            && e.w == 16
            && self.tgt.opt
            && let ExK::Addr(q) = &e.k
            && !q.indirect()
        {
            let sym = match &q.base {
                Base::Var(v) => {
                    self.uses[*v] += weight(self.depth);
                    Some(self.p.vars[*v].asm.clone())
                }
                Base::Abs { name, .. } => Some(name.clone()),
                _ => None,
            };
            if let Some(sym) = sym {
                let at = if q.off == 0 { sym } else { format!("{sym}+{}", q.off) };
                self.ins(format!("movlw low({at})"));
                self.fo("movwf", &dst.at(0));
                self.ins(format!("movlw high({at})"));
                self.fo("movwf", &dst.at(1));
                return;
            }
        }
        // `x = ((x op a) op b) …` and `x = (x >> k) op a`: each step is applied to `x` in place, in order, when no
        // later step reads `x` (it has changed by then) and no call in a step can change it or, after the first
        // change, read it.
        if self.tgt.opt
            && !dst.reg
            && let Some(steps) = self.spine(p, &dst, e)
            && steps.len() >= 2
        {
            for st in steps {
                match st {
                    Step::Shift(left, signed, k) => {
                        let done = self.shift_direct(&dst, &dst, left, signed, k, n);
                        assert!(done, "internal error: an in-place shift the spine accepted was refused");
                    }
                    Step::Op(op, x) => self.fold_into(op, &dst, x, n),
                }
            }
            return;
        }
        // In-place read-modify-write: `x = x op operand` (or `operand op x` for a commutative op).
        if let ExK::Bin(op, l, r) = &e.k
            && matches!(op, BinKind::Add | BinKind::Sub | BinKind::And | BinKind::Or | BinKind::Xor)
        {
            let operand = if self.is_load_of(p, &dst, l, e.w) {
                Some(&**r)
            } else if *op != BinKind::Sub && self.tgt.opt && self.is_load_of(p, &dst, r, e.w) {
                Some(&**l)
            } else {
                None
            };
            // The operand is worked out first, then folded into `x`: a call in it must leave `x` alone, since `x`
            // is read after it.
            if let Some(x) = operand
                && (self.simple(x).is_some()
                    || (self.tgt.opt
                        && Self::nb(x) == n
                        && (!x.has_call() || matches!(p.base, Base::Var(v) if self.calls_spare(x, v, false)))))
            {
                self.fold_into(*op, &dst, x, n);
                return;
            }
        }
        // `w = hi * 256 + lo`, `(hi << 8) Or lo` with Byte `hi` and `lo`: one move per byte.
        if n == 2
            && self.tgt.opt
            && let ExK::Bin(op, l, r) = &e.k
            && matches!(op, BinKind::Add | BinKind::Or | BinKind::Xor)
        {
            for (h, o) in [(l, r), (r, l)] {
                let v = match &h.k {
                    ExK::Bin(BinKind::Shl, v, k) if k.as_const() == Some(8) => Some(v),
                    ExK::Bin(BinKind::Mul, v, k) if k.as_const() == Some(256) => Some(v),
                    ExK::Bin(BinKind::Mul, k, v) if k.as_const() == Some(256) => Some(v),
                    _ => None,
                };
                if let Some(v) = v
                    && let Some(Src::Mem(hm, 1)) = self.simple(v)
                    && let Some(lo) = self.simple(o)
                {
                    let lo_ok = match &lo {
                        Src::Imm(k) => *k < 256,
                        Src::Mem(m, 1) => !same_mem(&dst.at(1), m),
                        _ => false,
                    };
                    if lo_ok && !same_mem(&dst.at(0), &hm) {
                        self.movff(&dst.at(1), &hm);
                        match lo {
                            Src::Imm(k) => {
                                self.ins(format!("movlw 0x{k:02X}"));
                                self.fo("movwf", &dst.at(0));
                            }
                            Src::Mem(m, _) => self.movff(&dst.at(0), &m),
                        }
                        return;
                    }
                }
            }
        }
        if n > 1
            && self.tgt.opt
            && let ExK::Bin(op, l, r) = &e.k
            && matches!(op, BinKind::Add | BinKind::Sub | BinKind::And | BinKind::Or | BinKind::Xor)
            && let (Some(ls), Some(rs)) = (self.simple(l), self.simple(r))
            && self.bin_direct(*op, &dst, &ls, &rs, n)
        {
            return;
        }
        // `y = (x >> k) Xor K` (also Or, And, `<<`, either operand order): shift into the destination, then fold the
        // constant into it byte by byte, instead of building the value in `__A` and copying it out.
        if n > 1
            && self.tgt.opt
            && let ExK::Bin(op, l, r) = &e.k
            && matches!(op, BinKind::And | BinKind::Or | BinKind::Xor)
        {
            for (sh, k) in [(l, r), (r, l)] {
                if let ExK::Bin(sop @ (BinKind::Shl | BinKind::Shr), v, amt) = &sh.k
                    && let Some(amt) = amt.as_const()
                    && sh.w == e.w
                    && v.w == e.w
                    && let Some(ks) = self.simple(k)
                    && matches!(ks, Src::Imm(_))
                    && let Some(Src::Mem(sm, real)) = self.simple(v)
                    && real == n
                    && self.shift_direct(&dst, &sm, *sop == BinKind::Shl, sh.signed, amt, n)
                {
                    let d2 = dst.clone();
                    self.chain(*op, &move |_g: &mut Self, i| d2.at(i), &ks, n);
                    return;
                }
            }
        }
        if n > 1
            && self.tgt.opt
            && let ExK::Bin(op, l, r) = &e.k
        {
            // `x << k`, `x >> k` and `x * 2^k` (either way round) on a variable.
            let shift = match op {
                BinKind::Shl | BinKind::Shr => r.as_const().map(|k| (&**l, k, *op == BinKind::Shl)),
                BinKind::Mul => match (l.as_const(), r.as_const()) {
                    (_, Some(c)) => Some((&**l, c, true)),
                    (Some(c), None) => Some((&**r, c, true)),
                    _ => None,
                }
                .and_then(|(v, c, left)| {
                    let c = c & crate::ir::mask(e.w);
                    (c.is_power_of_two() && c > 1).then(|| (v, c.trailing_zeros(), left))
                }),
                _ => None,
            };
            if let Some((v, k, left)) = shift
                && v.w == e.w
                && let Some(Src::Mem(sm, real)) = self.simple(v)
                && real == n
                && self.shift_direct(&dst, &sm, left, e.signed, k, n)
            {
                return;
            }
        }
        // `x = Abs(x)` and `y = Abs(x)`: negate the destination itself when its sign bit is set (no round trip through
        // `__A`). A destination that only partly overlaps the source takes the general path.
        if self.tgt.opt
            && !dst.reg
            && let ExK::Abs(x) = &e.k
            && x.w == e.w
            && !x.has_call()
            && let Some(Src::Mem(sm, real)) = self.simple(x)
            && real == n
        {
            let inplace = sm.sym == dst.sym && sm.addr == dst.addr;
            let apart = (0..n).all(|i| (0..n).all(|j| !same_mem(&dst.at(i), &sm.at(j))));
            if inplace || (apart && n > 1) {
                if !inplace {
                    for i in 0..n {
                        self.movff(&dst.at(i), &sm.at(i));
                    }
                }
                if n == 1 {
                    self.fbit("btfsc", &dst, 7);
                    self.fo("negf", &dst);
                } else {
                    let end = self.fresh();
                    self.fbit("btfss", &dst.at(n - 1), 7);
                    self.br(Cc::Always, &end);
                    for i in (1..n).rev() {
                        self.fop("comf", &dst.at(i), "f");
                    }
                    self.fo("negf", &dst);
                    self.ins("movlw 0");
                    for i in 1..n {
                        self.fop("addwfc", &dst.at(i), "f");
                    }
                    self.label(&end);
                }
                return;
            }
        }
        if self.min_max_store(&dst, e, n) {
            return;
        }
        // A zero-extended value (`sink = Crc16(48)`, `t = data(i)`): its own bytes are stored, the rest cleared, not
        // built in `__A` with cleared upper bytes and copied out.
        if self.tgt.opt
            && n > 1
            && !dst.reg
            && let ExK::Conv(inner) = &e.k
            && !inner.signed
            && inner.w < e.w
        {
            let m = Self::nb(inner);
            self.gen_val(inner);
            if m == 1 {
                self.fo("movwf", &dst);
            } else {
                for i in 0..m {
                    let a = self.a(i);
                    self.put_byte(&dst.at(i), &Bs::Mem(a));
                }
            }
            for i in m..n {
                self.fo("clrf", &dst.at(i));
            }
            return;
        }
        self.gen_val(e);
        if n == 1 {
            self.fo("movwf", &dst);
        } else {
            for i in 0..n {
                let a = self.a(i);
                self.put_byte(&dst.at(i), &Bs::Mem(a));
            }
        }
    }

    /// Whether `x` loads the whole of the scalar place `p` (held at `dst`) at width `w`.
    fn is_load_of(&self, p: &Place, dst: &Mem, x: &Ex, w: u8) -> bool {
        matches!(&x.k, ExK::Load(lp) if lp.bit.is_none() && !lp.indirect() && lp.base == p.base && lp.off == p.off && self.place_mem(lp, false).sym == dst.sym)
            && x.w == w
    }

    /// The steps that turn `p` into `e` when `e` is a left-leaning chain over `p` itself: `((p op a) op b) …`, with
    /// constant shifts of the running value allowed (`(p >> k) + a`). Every step is `p`'s width. Each operand is
    /// one that `fold_into` takes; after the first change to `p` no operand may read it, and a call in any
    /// operand must leave `p` alone (and not read it once it has changed). `None` when `e` has another shape.
    fn spine<'e>(&self, p: &Place, dst: &Mem, e: &'e Ex) -> Option<Vec<Step<'e>>> {
        let Base::Var(v) = p.base else { return None };
        if p.idx.is_some() || p.bit.is_some() || p.dbit.is_some() || !self.var_private(v) {
            return None;
        }
        let n = p.bytes();
        let mut out = Vec::new();
        if !self.spine_walk(p, dst, e, e.w, &mut out) {
            return None;
        }
        for (i, st) in out.iter().enumerate() {
            match st {
                Step::Shift(_, _, k) => {
                    if n < 2 || *k == 0 || *k >= n * 8 {
                        return None;
                    }
                }
                Step::Op(_, x) => {
                    let changed = i > 0;
                    if self.simple(x).is_none() && Self::nb(x) != n {
                        return None;
                    }
                    // Once `x` has changed, an operand must not see it: not by name, nor through a pointer that may
                    // hold its address.
                    if changed && (x.touches(v, true) || crate::ir::reads_through_pointer(x)) {
                        return None;
                    }
                    if x.has_call() && !self.calls_spare(x, v, changed) {
                        return None;
                    }
                }
            }
        }
        Some(out)
    }

    fn spine_walk<'e>(&self, p: &Place, dst: &Mem, e: &'e Ex, w: u8, out: &mut Vec<Step<'e>>) -> bool {
        if e.w != w {
            return false;
        }
        if self.is_load_of(p, dst, e, w) {
            return true;
        }
        let mark = out.len();
        match &e.k {
            ExK::Bin(op @ (BinKind::Add | BinKind::Sub | BinKind::And | BinKind::Or | BinKind::Xor), l, r) => {
                if self.spine_walk(p, dst, l, w, out) {
                    out.push(Step::Op(*op, r));
                    return true;
                }
                out.truncate(mark);
                // `a op (x …)`: taking the right side first moves `a` after everything in it, so only when that cannot
                // change what anything sees: `a` is a constant, or neither side has a call.
                let reorder_ok = l.as_const().is_some() || (!l.has_call() && !r.has_call());
                if *op != BinKind::Sub && reorder_ok && self.spine_walk(p, dst, r, w, out) {
                    out.push(Step::Op(*op, l));
                    return true;
                }
                out.truncate(mark);
                false
            }
            ExK::Bin(op @ (BinKind::Shl | BinKind::Shr), l, k) => {
                let Some(k) = k.as_const() else { return false };
                if self.spine_walk(p, dst, l, w, out) {
                    out.push(Step::Shift(*op == BinKind::Shl, e.signed, k));
                    return true;
                }
                out.truncate(mark);
                false
            }
            _ => false,
        }
    }

    /// `dst op= x` over `n` bytes, `x` worked out first: an operand that needs no code is used as it is, one of `n`
    /// bytes is built in `__A` (WREG for one byte), and a zero-extended narrower one is built at its own width with
    /// the missing bytes taken as zero.
    fn fold_into(&mut self, op: BinKind, dst: &Mem, x: &Ex, n: u32) {
        let d2 = dst.clone();
        if let Some(xs) = self.simple(x) {
            // `x = x + 1` and `x = x - 1` on 16 bits are the same code as `Inc(x)` and `Dec(x)`.
            if n == 2
                && self.tgt.opt
                && let Src::Imm(c) = xs
                && matches!(op, BinKind::Add | BinKind::Sub)
            {
                let c = c & 0xFFFF;
                let delta = if op == BinKind::Add { c } else { c.wrapping_neg() };
                if delta & 0xFFFF == 1 || delta & 0xFFFF == 0xFFFF {
                    self.add_const_mem(&d2, n, delta);
                    return;
                }
            }
            self.chain(op, &move |_g: &mut Self, i| d2.at(i), &xs, n);
            return;
        }
        // A sign-extended variable: its own bytes go in through W, then the sign fill (0 or 0xFF, chosen without
        // touching the carry) for the upper bytes of `dst`, instead of extending it in `__A` first.
        if self.tgt.opt
            && n > 1
            && let ExK::Conv(inner) = &x.k
            && inner.signed
            && inner.w < x.w
            && let Some(Src::Mem(im, real)) = self.simple(inner)
            && real == Self::nb(inner)
            && real < n
            && !im.reg
            && !im.obj.is_some_and(|o| o < self.p.vars.len() && self.p.vars[o].volatile)
            && (0..n).all(|i| (0..real).all(|j| !same_mem(&dst.at(i), &im.at(j))))
        {
            let name = |i: u32| match (op, i) {
                (BinKind::Add, 0) => "addwf",
                (BinKind::Add, _) => "addwfc",
                (BinKind::Sub, 0) => "subwf",
                (BinKind::Sub, _) => "subwfb",
                (BinKind::And, _) => "andwf",
                (BinKind::Or, _) => "iorwf",
                _ => "xorwf",
            };
            for i in 0..real {
                self.fop("movf", &im.at(i), "w");
                self.fop(name(i), &dst.at(i), "f");
            }
            self.ins("movlw 0");
            self.fbit("btfsc", &im.at(real - 1), 7);
            self.ins("movlw 0xFF");
            for i in real..n {
                self.fop(name(i), &dst.at(i), "f");
            }
            return;
        }
        let (v, m) = match &x.k {
            ExK::Conv(inner) if !inner.signed && inner.w < x.w && n > 1 => (&**inner, Self::nb(inner)),
            _ => (x, n),
        };
        self.gen_val(v);
        if m == 1 {
            let name = match op {
                BinKind::Add => "addwf",
                BinKind::Sub => "subwf",
                BinKind::And => "andwf",
                BinKind::Or => "iorwf",
                _ => "xorwf",
            };
            self.fop(name, &dst.at(0), "f");
            match op {
                BinKind::Add | BinKind::Sub if n > 1 => {
                    self.ins("movlw 0");
                    for i in 1..n {
                        self.fop(if op == BinKind::Add { "addwfc" } else { "subwfb" }, &dst.at(i), "f");
                    }
                }
                BinKind::And => {
                    for i in 1..n {
                        self.fo("clrf", &dst.at(i));
                    }
                }
                _ => {}
            }
        } else {
            let a = self.a_wide(m);
            self.chain(op, &move |_g: &mut Self, i| d2.at(i), &Src::Mem(a, m), n);
        }
    }

    /// `x = Max(x, o)`, `x = Min(o, x)` and `d = Max(a, b)` for operands that need no code: the winner is copied
    /// straight into the destination (a conditional copy when it is one of the operands), not through `__A`.
    /// Returns false, emitting nothing, when the operands do not fit that shape.
    fn min_max_store(&mut self, dst: &Mem, e: &Ex, n: u32) -> bool {
        let ExK::Bin(op @ (BinKind::Min | BinKind::Max), l, r) = &e.k else { return false };
        if !self.tgt.opt || dst.reg || (n == 1 && !e.signed) || l.w != e.w || r.w != e.w || l.has_call() || r.has_call() {
            return false;
        }
        let (Some(ls), Some(rs)) = (self.simple(l), self.simple(r)) else { return false };
        let volatile = |g: &Self, s: &Src| matches!(s, Src::Mem(m, _) if m.obj.is_some_and(|o| o < g.p.vars.len() && g.p.vars[o].volatile));
        if volatile(self, &ls) || volatile(self, &rs) {
            return false;
        }
        let is_dst = |s: &Src| matches!(s, Src::Mem(m, real) if *real == n && m.sym == dst.sym && m.addr == dst.addr);
        let apart = |s: &Src| match s {
            Src::Mem(m, real) => (0..n).all(|i| (0..(*real).min(n)).all(|j| !same_mem(&dst.at(i), &m.at(j)))),
            _ => true,
        };
        let signed = e.signed;
        let max = *op == BinKind::Max;
        let (dl, dr) = (is_dst(&ls), is_dst(&rs));
        if dl && dr {
            return false;
        }
        if dl || dr {
            // `a` is the destination, `o` the other operand.
            let o = if dl { rs } else { ls };
            if !apart(&o) {
                return false;
            }
            let a = Src::Mem(dst.clone(), n);
            let end = self.fresh();
            // Skip the copy when the destination already wins: `a >= o` for Max, `o >= a` for Min.
            let (x, y) = if max { (a, o.clone()) } else { (o.clone(), a) };
            self.ord_core(false, signed, n, x, Some(y), None, &end);
            for i in 0..n {
                self.put_byte(&dst.at(i), &o.byte(i));
            }
            self.label(&end);
            return true;
        }
        if !apart(&ls) || !apart(&rs) {
            return false;
        }
        // Neither operand is the destination: `d = b`, then `d = a` unless `b` wins.
        let end = self.fresh();
        for i in 0..n {
            self.put_byte(&dst.at(i), &rs.byte(i));
        }
        let (x, y) = if max { (ls.clone(), rs) } else { (rs, ls.clone()) };
        self.ord_core(true, signed, n, x, Some(y), None, &end);
        for i in 0..n {
            self.put_byte(&dst.at(i), &ls.byte(i));
        }
        self.label(&end);
        true
    }

    /// `dst = l op r` for two simple operands, each byte routed through W (`movf l,w / addwf r,w / movwf dst`)
    /// instead of through `__A`, which costs a `movff` pair per byte. Returns false, emitting nothing, when
    /// the operands do not fit that shape.
    fn bin_direct(&mut self, op: BinKind, dst: &Mem, ls: &Src, rs: &Src, n: u32) -> bool {
        let carry = matches!(op, BinKind::Add | BinKind::Sub);
        let bytes: Vec<(Bs, Bs)> = (0..n).map(|i| (ls.byte(i), rs.byte(i))).collect();
        for (i, (lb, rb)) in bytes.iter().enumerate() {
            let both_imm = matches!((lb, rb), (Bs::Imm(_), Bs::Imm(_)));
            if carry
                && (both_imm
                    || (i == 0 && matches!((lb, rb), (Bs::Imm(0), _) | (_, Bs::Imm(0))))
                    || (op == BinKind::Sub && i > 0 && matches!(lb, Bs::Imm(_))))
            {
                return false;
            }
        }
        // A byte of `dst` written before a later source byte is read would corrupt it (overlapping aliases).
        let same = same_mem;
        let mut mems: Vec<Mem> = (0..n).map(|i| dst.at(i)).collect();
        for (j, (lb, rb)) in bytes.iter().enumerate() {
            for b in [lb, rb] {
                if let Bs::Mem(m) = b {
                    if (0..j).any(|i| same(m, &dst.at(i as u32))) {
                        return false;
                    }
                    mems.push(m.clone());
                }
            }
        }
        // Only worth it when no bank switches creep in: everything in the Access Bank, or all in one bank.
        let acc = mems.iter().all(|m| is_access(self.tgt, m.addr));
        let one_bank = mems.iter().all(|m| !is_access(self.tgt, m.addr))
            && mems.iter().all(|m| m.addr.map(|a| a >> 8) == mems[0].addr.map(|a| a >> 8));
        if !acc && !one_bank {
            return false;
        }
        for (i, (lb, rb)) in bytes.into_iter().enumerate() {
            let d = dst.at(i as u32);
            match op {
                BinKind::Add | BinKind::Sub => {
                    let (name, plain) = match (op, i) {
                        (BinKind::Add, 0) => ("addwf", true),
                        (BinKind::Add, _) => ("addwfc", false),
                        (_, 0) => ("subwf", true),
                        _ => ("subwfb", false),
                    };
                    if op == BinKind::Add {
                        // W takes the immediate (or the left operand), the file register the other memory operand.
                        let (w, f) = match (&lb, &rb) {
                            (Bs::Mem(_), Bs::Mem(_)) => (&lb, &rb),
                            (Bs::Imm(_), _) => (&lb, &rb),
                            _ => (&rb, &lb),
                        };
                        match (plain, w, f) {
                            (true, Bs::Mem(_), Bs::Imm(k)) | (true, Bs::Imm(k), Bs::Mem(_)) => {
                                let m = if let Bs::Mem(m) = w {
                                    m
                                } else if let Bs::Mem(m) = f {
                                    m
                                } else {
                                    unreachable!()
                                };
                                self.fop("movf", m, "w");
                                self.w_op(BinKind::Add, &Bs::Imm(*k));
                            }
                            (_, _, Bs::Mem(fm)) => {
                                self.src_to_w(w);
                                self.fop(name, fm, "w");
                            }
                            _ => unreachable!(),
                        }
                    } else {
                        match (&lb, &rb) {
                            // k - r: sublw takes the literal as the minuend (byte 0 only, see above).
                            (Bs::Imm(k), Bs::Mem(m)) => {
                                self.fop("movf", m, "w");
                                self.ins(format!("sublw 0x{k:02X}"));
                            }
                            (Bs::Mem(lm), _) => {
                                self.src_to_w(&rb);
                                self.fop(name, lm, "w");
                            }
                            _ => unreachable!(),
                        }
                    }
                    self.fo("movwf", &d);
                }
                _ => {
                    // Logic: keep a memory operand on the left.
                    let (lb, rb) = if matches!(lb, Bs::Imm(_)) && matches!(rb, Bs::Mem(_)) { (rb, lb) } else { (lb, rb) };
                    match (&lb, &rb) {
                        (Bs::Mem(_), Bs::Imm(k)) => match (op, *k) {
                            (BinKind::And, 0) => self.fo("clrf", &d),
                            (BinKind::Or, 0xFF) => self.fo("setf", &d),
                            (BinKind::And, 0xFF) | (BinKind::Or, 0) | (BinKind::Xor, 0) => {
                                if let Bs::Mem(m) = &lb
                                    && m.sym != d.sym
                                {
                                    self.put_byte(&d, &lb);
                                }
                            }
                            _ => {
                                self.src_to_w(&lb);
                                self.w_op(op, &rb);
                                self.fo("movwf", &d);
                            }
                        },
                        _ => {
                            self.src_to_w(&lb);
                            self.w_op(op, &rb);
                            self.fo("movwf", &d);
                        }
                    }
                }
            }
        }
        true
    }

    /// `dst = src << k` or `src >> k` for a constant `0 < k < 8n`, with the bytes moved and rotated where they lie
    /// instead of through `__A` (which costs a `movff` pair per byte). Whole bytes are moved first, then the
    /// remaining `k % 8` bits are rotated through the carry, in place in `dst`. Returns false, emitting nothing, when
    /// the operands do not fit that shape.
    fn shift_direct(&mut self, dst: &Mem, src: &Mem, left: bool, signed: bool, k: u32, n: u32) -> bool {
        if k == 0 || k >= n * 8 || dst.reg || src.reg {
            return false;
        }
        let (q, r) = (k / 8, k % 8);
        let strict = |a: &Mem, b: &Mem| a.sym == b.sym && a.addr == b.addr;
        let in_place = (0..n).all(|i| strict(&dst.at(i), &src.at(i)));
        // Any other overlap (aliases) would make the byte order matter.
        if !in_place && (0..n).any(|i| (0..n).any(|j| same_mem(&dst.at(i), &src.at(j)))) {
            return false;
        }
        let (d, s) = (|i: u32| dst.at(i), |i: u32| src.at(i));
        let m = n - q;
        let mut passes = r;
        if q > 0 {
            if !left && signed {
                // The fill for the top bytes, read before anything is overwritten.
                self.ins("movlw 0");
                self.fbit("btfsc", &s(n - 1), 7);
                self.ins("movlw 0xFF");
            }
            if left {
                for i in (q..n).rev() {
                    self.movff(&d(i), &s(i - q));
                }
                for i in 0..q {
                    self.fo("clrf", &d(i));
                }
            } else {
                for i in 0..m {
                    self.movff(&d(i), &s(i + q));
                }
                for i in m..n {
                    if signed {
                        self.fo("movwf", &d(i));
                    } else {
                        self.fo("clrf", &d(i));
                    }
                }
            }
        } else if !in_place && n == 2 && r == 4 && !signed && {
            let mems: Vec<Mem> = (0..n).flat_map(|i| [d(i), s(i)]).collect();
            mems.iter().all(|x| is_access(self.tgt, x.addr))
                || (mems.iter().all(|x| !is_access(self.tgt, x.addr))
                    && mems.iter().all(|x| x.addr.map(|a| a >> 8) == mems[0].addr.map(|a| a >> 8)))
        } {
            // A 16-bit shift by 4 into another variable: swap the nibbles (9 words, the bit loop is 12).
            let (hi_mask, lo_mask) = ("0xF0", "0x0F");
            if left {
                self.fop("swapf", &s(1), "w");
                self.ins(format!("andlw {hi_mask}"));
                self.fo("movwf", &d(1));
                self.fop("swapf", &s(0), "w");
                self.ins(format!("andlw {lo_mask}"));
                self.fop("iorwf", &d(1), "f");
                self.fop("swapf", &s(0), "w");
                self.ins(format!("andlw {hi_mask}"));
                self.fo("movwf", &d(0));
            } else {
                self.fop("swapf", &s(0), "w");
                self.ins(format!("andlw {lo_mask}"));
                self.fo("movwf", &d(0));
                self.fop("swapf", &s(1), "w");
                self.ins(format!("andlw {hi_mask}"));
                self.fop("iorwf", &d(0), "f");
                self.fop("swapf", &s(1), "w");
                self.ins(format!("andlw {lo_mask}"));
                self.fo("movwf", &d(1));
            }
            passes = 0;
        } else if !in_place {
            let mems: Vec<Mem> = (0..n).flat_map(|i| [d(i), s(i)]).collect();
            let acc = mems.iter().all(|x| is_access(self.tgt, x.addr));
            let one_bank = mems.iter().all(|x| !is_access(self.tgt, x.addr))
                && mems.iter().all(|x| x.addr.map(|a| a >> 8) == mems[0].addr.map(|a| a >> 8));
            if acc || one_bank {
                // The first bit goes straight from `src` to `dst` through W.
                if !left && signed {
                    self.fop("rlcf", &s(n - 1), "w");
                } else {
                    self.ins("bcf STATUS, 0, c");
                }
                for j in 0..n {
                    let i = if left { j } else { n - 1 - j };
                    self.fop(if left { "rlcf" } else { "rrcf" }, &s(i), "w");
                    self.fo("movwf", &d(i));
                }
                passes -= 1;
            } else {
                for i in 0..n {
                    self.movff(&d(i), &s(i));
                }
            }
        }
        // One byte left to shift, already where the result goes.
        if r >= 3 && m == 1 && !signed && (q > 0 || in_place) && self.tgt.opt {
            let b = if left { d(n - 1) } else { d(0) };
            self.shift_one_byte(&b, left, r);
            return true;
        }
        if passes == 0 {
            return true;
        }
        let pass = |g: &mut Self| {
            if left {
                g.ins("bcf STATUS, 0, c");
                for i in q..n {
                    g.fop("rlcf", &d(i), "f");
                }
            } else {
                if signed {
                    g.fop("rlcf", &d(n - 1), "w");
                } else {
                    g.ins("bcf STATUS, 0, c");
                }
                for i in (0..m).rev() {
                    g.fop("rrcf", &d(i), "f");
                }
            }
        };
        // Unrolled costs `passes * (m + 1)` words, the loop `m + 5`.
        if passes * (m + 1) <= m + 5 || self.p.speed && passes * (m + 1) <= UNROLL {
            for _ in 0..passes {
                pass(self);
            }
        } else {
            let c = self.d(0);
            self.ins(format!("movlw {passes}"));
            self.fo("movwf", &c);
            let l = self.fresh();
            self.label(&l);
            pass(self);
            self.fop("decfsz", &c, "f");
            self.br(Cc::Always, &l);
        }
        true
    }

    fn store_bit(&mut self, p: &Place, b: u8, e: &Ex) {
        let dst = self.place_mem(p, true);
        if let Some(v) = e.as_const() {
            self.fbit(if v & 1 != 0 { "bsf" } else { "bcf" }, &dst, b);
            return;
        }
        // Copy of another bit.
        if let ExK::Load(sp) = &e.k
            && let Some(sb) = sp.bit
        {
            let src = self.place_mem(sp, false);
            if src.sym == dst.sym && sb == b {
                return;
            }
            let (sa, da) = (is_access(self.tgt, src.addr), is_access(self.tgt, dst.addr));
            let same_bank = src.addr.zip(dst.addr).is_some_and(|(x, y)| x >> 8 == y >> 8);
            if (sa && da) || same_bank || (self.layout.is_none()) {
                self.fbit("bcf", &dst, b);
                self.fbit("btfsc", &src, sb);
                self.fbit("bsf", &dst, b);
                return;
            }
        }
        let (lf, le) = (self.fresh(), self.fresh());
        self.cond_jump(e, false, &lf);
        self.fbit("bsf", &dst, b);
        self.br(Cc::Always, &le);
        self.label(&lf);
        self.fbit("bcf", &dst, b);
        self.label(&le);
    }

    /// Two bytes that need no bank switch between them (both in the Access Bank, or in one bank).
    fn same_bank(&self, a: &Mem, b: &Mem) -> bool {
        match (is_access(self.tgt, a.addr), is_access(self.tgt, b.addr)) {
            (true, true) => true,
            (false, false) => a.addr.map(|x| x >> 8) == b.addr.map(|x| x >> 8),
            _ => false,
        }
    }

    fn add_const(&mut self, p: &Place, delta: u32) {
        // `place_mem` has no index, so a place reached through an index or pointer is read, added to and stored
        // like an `Assign` (the PIC16 and dsPIC33 generators do the same).
        if p.indirect() || p.dbit.is_some() {
            if p.is_bit() {
                // Storing a bit also goes through `place_mem`; the front ends refuse this form.
                debug_assert!(false, "internal: St::Add on an indexed bit place: {p:?}");
                self.err("internal: an add to a bit reached through an index or pointer");
                return;
            }
            let (w, sg) = (p.width(), p.signed());
            let cur = Ex::new(ExK::Load(p.clone()), w, sg);
            let sum = Ex::new(ExK::Bin(BinKind::Add, Box::new(cur), Box::new(Ex::konst(delta & mask(w), w, sg))), w, sg);
            self.store(p, &sum);
            return;
        }
        let dst = self.place_mem(p, true);
        self.add_const_mem(&dst, p.bytes(), delta);
    }

    fn add_const_mem(&mut self, dst: &Mem, n: u32, delta: u32) {
        let dst = dst.clone();
        let k = delta & mask((n * 8) as u8);
        if n == 1 && k == 1 {
            self.fop("incf", &dst, "f");
        } else if n == 1 && k == 0xFF {
            self.fop("decf", &dst, "f");
        } else if n == 2 && k == 1 && self.same_bank(&dst, &dst.at(1)) {
            // The skip must jump over the second increment, so no bank switch may sit between them.
            self.fop("infsnz", &dst, "f");
            self.fop("incf", &dst.at(1), "f");
        } else if n == 2 && k == 0xFFFF && self.same_bank(&dst, &dst.at(1)) {
            // `decf` clears C when the low byte was 0 (a borrow), and only then does the high byte drop.
            self.fop("decf", &dst, "f");
            self.ins("btfss STATUS, 0, c");
            self.fop("decf", &dst.at(1), "f");
        } else {
            let d2 = dst.clone();
            self.chain(BinKind::Add, &move |_g: &mut Self, i| d2.at(i), &Src::Imm(k), n);
        }
    }

    /// `want` is true when the call's value is wanted: for a recursive call it is read before the
    /// caller's own `Result` is put back, and left where `gen_val` expects it.
    fn do_call(&mut self, f: FuncId, args: &[(Place, Ex)], want: bool) {
        self.called.insert(f);
        self.calls[self.cur].insert(f);
        // A recursive call would run over this activation's variables, so they wait on the
        // software stack (FSR2) for the call and are put back after it.
        let frame = if self.recursive_call(f) { self.frame_bytes() } else { Vec::new() };
        let rec = self.recursive_call(f);
        if rec {
            // A call in an argument pushes the frame again before the first push is popped.
            self.soft_cur += frame.len() as u32;
            self.soft_peak = self.soft_peak.max(self.soft_cur);
            self.soft_max = self.soft_max.max(self.soft_cur);
            for m in &frame {
                self.ins(format!("movff {}, PREINC2", m.sym));
            }
        }
        // Arguments that contain calls are evaluated first, so a nested call cannot overwrite
        // a parameter that was already stored.
        let nested = args.len() > 1 && args.iter().any(|(_, e)| e.has_call());
        if self.p.funcs[f].reg && !rec {
            // A register-call routine: the operands go in `__A` and `__B`.
            match args {
                [(_, a)] => self.gen_to_acc(a),
                // A second parameter narrower than four bytes (`FScale`'s exponent step) goes in the low bytes of `__B`.
                [(_, a), (_, b)] if self.p.vars[self.p.funcs[f].params[1]].bytes < 4 => {
                    self.prep_ab(a, b, self.p.vars[self.p.funcs[f].params[1]].bytes)
                }
                [(_, a), (_, b)] => match b.sign_flipped() {
                    Some(x) => {
                        self.prep_ab(a, x, 4);
                        let b3 = self.b(3);
                        self.fbit("btg", &b3, 7);
                    }
                    None => self.prep_ab(a, b, 4),
                },
                _ => self.err("a register-call routine takes one or two operands"),
            }
        } else if self.warg.contains(&f) {
            // The one argument goes in WREG; the routine stores it itself.
            if let [(_, e)] = args {
                if e.w == 8 {
                    self.gen_val(e);
                } else {
                    let conv = Ex::new(ExK::Conv(Box::new(e.clone())), 8, false);
                    self.gen_val(&conv);
                }
            }
        } else if nested && !rec {
            // Only a value computed before the last call needs to wait in a temporary; constants
            // are stored at the end, and the last call's value and everything after it go straight
            // into the parameters (no call follows that could overwrite them).
            let last = args.iter().rposition(|(_, e)| e.has_call()).unwrap_or(0);
            let mut held: Vec<(usize, Mem, u32)> = Vec::new();
            let mut later: Vec<usize> = Vec::new();
            for (i, (pl, e)) in args.iter().enumerate() {
                if i >= last {
                    self.store(pl, e);
                } else if matches!(e.k, ExK::Const(_) | ExK::FlashAddr(..) | ExK::FuncAddr(_)) {
                    later.push(i);
                } else {
                    held.push((i, self.spill(e), Self::nb(e)));
                }
            }
            for (i, t, n) in &held {
                let dst = self.place_mem(&args[*i].0, true);
                self.store_src(&dst, *n, &Src::Mem(t.clone(), *n));
            }
            for i in later {
                self.store(&args[i].0, &args[i].1);
            }
            self.free(held.iter().map(|h| h.2).sum());
        } else if nested || (rec && args.len() > 1) {
            // A recursive call stores into the very parameters its arguments may read.
            let mut temps = Vec::new();
            for (_, e) in args {
                let t = self.spill(e);
                temps.push((t, Self::nb(e)));
            }
            for ((pl, _), (t, n)) in args.iter().zip(&temps) {
                let dst = self.place_mem(pl, true);
                self.store_src(&dst, *n, &Src::Mem(t.clone(), *n));
            }
            let total: u32 = temps.iter().map(|t| t.1).sum();
            self.free(total);
        } else {
            for (pl, e) in args {
                self.store(pl, e);
            }
        }
        self.items.push(Item::Call(self.p.funcs[f].asm.clone()));
        self.bsr = None;
        if rec {
            if want && let Some(rv) = self.p.funcs[f].result {
                let n = self.p.vars[rv].bytes;
                let m = self.mem_obj(rv, self.p.vars[rv].asm.clone());
                if n == 1 {
                    self.fop("movf", &m, "w");
                } else {
                    for i in 0..n {
                        let d = self.a(i);
                        self.movff(&d, &m.at(i));
                    }
                }
            }
            for m in frame.iter().rev() {
                self.ins(format!("movff POSTDEC2, {}", m.sym));
            }
            self.soft_cur -= frame.len() as u32;
            self.bsr = None;
        }
    }

    fn block(&mut self, ss: &[S]) {
        let outer = self.span;
        self.block_depth += 1;
        for s in ss {
            // the program body's call of `main` is the start-up code's, not a statement of the source
            match s.st {
                St::Call(..) if self.cur == self.p.funcs.len() => self.runtime_marker(),
                _ => self.line_marker(s.span),
            }
            self.stmt(s);
            // Nothing is carried in WREG or the scratch registers from one statement to the next.
            self.items.push(Item::Fence);
        }
        self.block_depth -= 1;
        // what follows a nested block (a loop's step and test) belongs to the statement that holds it
        if self.block_depth > 0 {
            self.span = outer;
            self.line_marker(outer);
        }
    }

    /// What follows is the compiler's own code, from no line of the source.
    pub(crate) fn runtime_marker(&mut self) {
        if !self.tgt.debug_files.is_empty() {
            self.items.push(Item::Comment(RUNTIME_LINE.into()));
        }
    }

    /// `#line` for the statement about to be emitted (debug builds only; the peephole pass skips comments).
    fn line_marker(&mut self, span: Span) {
        let Some(name) = self.tgt.debug_files.get(span.file as usize) else { return };
        if span.line == 0 {
            return;
        }
        let m = format!("#line {} \"{}\"", span.line, name.replace('\\', "/"));
        if !matches!(self.items.iter().rev().find(|i| !matches!(i, Item::Fence)), Some(Item::Comment(t)) if *t == m) {
            self.items.push(Item::Comment(m));
        }
    }

    fn stmt(&mut self, s: &S) {
        self.span = s.span;
        match &s.st {
            St::Assign(p, e) => self.store(p, e),
            St::Add(p, d) => self.add_const(p, *d),
            St::StrSet { dst, cap, parts, keep } => self.str_set(dst, *cap, parts, *keep),
            St::SetBit(p, _) | St::ToggleBit(p) | St::Clear(p) if p.indirect() || p.dbit.is_some() => {
                if matches!(s.st, St::Clear(_)) && p.bit.is_none() {
                    // Every byte of the element, whatever its type (`clear_mem` points FSR0 at it).
                    self.clear_mem(p, p.bytes());
                } else {
                    // `place_mem` has no index: the bit would land in the wrong byte. The front ends lower these to an `Assign`.
                    debug_assert!(false, "internal: a bit statement on an indexed, pointer or run-time-bit place: {p:?}");
                    self.err("internal: a bit set, toggle or clear on a place reached through an index or pointer");
                }
            }
            St::SetBit(p, v) => {
                let m = self.place_mem(p, true);
                self.fbit(if *v { "bsf" } else { "bcf" }, &m, p.bit.unwrap());
            }
            St::ToggleBit(p) => {
                let m = self.place_mem(p, true);
                self.fbit("btg", &m, p.bit.unwrap());
            }
            St::Clear(p) => {
                let m = self.place_mem(p, true);
                if let Some(b) = p.bit {
                    self.fbit("bcf", &m, b);
                } else {
                    for i in 0..p.bytes() {
                        self.fo("clrf", &m.at(i));
                    }
                }
            }
            St::ClearMem(p, n) => self.clear_mem(p, *n),
            St::Copy { dst, src, bytes } => self.copy_mem(dst, src, *bytes),
            St::Direction { place, output } => self.direction(place, *output),
            St::Call(f, args) => self.do_call(*f, args, false),
            // Written into the table when everything has its place (`Program::write_held`).
            St::Held(_, at) => {
                for (_, e) in at {
                    if let ExK::Addr(Place { base: Base::Var(v), .. }) = &e.k {
                        self.uses[*v] += 1;
                    }
                }
            }
            St::FlashSeekAt(e) => {
                // The address is three bytes of the value; TBLPTR is loaded from them, and a table read already made
                // is no longer where TBLPTR points.
                let (tl, th, tu) = (self.sfr_mem("TBLPTRL"), self.sfr_mem("TBLPTRH"), self.sfr_mem("TBLPTRU"));
                // the value without the zero extensions that widen it
                let mut core = e;
                while let ExK::Conv(x) = &core.k {
                    if x.signed || x.w >= core.w {
                        break;
                    }
                    core = x;
                }
                match core.w {
                    // a pointer kept in one byte: the table page is the same for all of them (`Program::flash_pool`)
                    8 if self.p.flash_pool => {
                        let page = self
                            .p
                            .flash
                            .iter()
                            .find(|f| f.alias.is_none() && !f.bytes.is_empty())
                            .map(|f| f.asm.clone())
                            .unwrap_or_default();
                        if !self.sum_to_tblptr(core) {
                            self.gen_to_acc(core);
                            let a0 = self.a(0);
                            self.movff(&tl, &a0);
                        }
                        self.ins(format!("movlw high({page})"));
                        self.fo("movwf", &th);
                        self.fo("clrf", &tu);
                    }
                    // a 16-bit address (a pointer kept in two bytes, program memory below 64 KB): the upper byte is zero
                    16 if !core.signed => {
                        if !self.sum_to_tblptr(core) {
                            self.gen_to_acc(core);
                            let (a0, a1) = (self.a(0), self.a(1));
                            self.movff(&tl, &a0);
                            self.movff(&th, &a1);
                        }
                        self.fo("clrf", &tu);
                    }
                    _ => {
                        self.gen_to_acc(e);
                        let (a0, a1, a2) = (self.a(0), self.a(1), self.a(2));
                        self.movff(&tl, &a0);
                        self.movff(&th, &a1);
                        self.movff(&tu, &a2);
                    }
                }
                self.tbl_last = None;
            }
            St::FlashSeek(f, off, idx) => {
                let at = Place {
                    base: Base::Flash(*f),
                    off: *off,
                    bit: None,
                    idx: idx.clone().map(Box::new),
                    dbit: None,
                    ty: crate::types::Ty::Int(8, false),
                };
                self.point_tblptr(&at);
            }
            St::If(arms, otherwise) if self.tgt.opt && self.shift_out_if(arms, otherwise) => {}
            St::If(arms, otherwise) if self.tgt.opt && self.dense_switch(arms, otherwise) => {}
            St::If(arms, otherwise) => {
                let end = self.fresh();
                let mut done = false;
                // a constant condition decides at compile time, unless a `goto` can enter what it skips
                let blocks: Vec<&[S]> = arms.iter().map(|(_, b)| b.as_slice()).chain(std::iter::once(otherwise.as_slice())).collect();
                let entered = arms.iter().any(|(c, _)| c.as_const().is_some()) && crate::ir::entered_from_outside(self.p, &blocks);
                for (i, (c, body)) in arms.iter().enumerate() {
                    if let Some(v) = c.as_const().filter(|_| !entered) {
                        if v != 0 {
                            self.block(body);
                            done = true;
                            break;
                        }
                        continue;
                    }
                    let last = i + 1 == arms.len() && otherwise.is_empty();
                    let next = self.fresh();
                    self.cond_jump(c, false, &next);
                    self.block(body);
                    if !last {
                        self.br(Cc::Always, &end);
                    }
                    self.label(&next);
                }
                if !done {
                    self.block(otherwise);
                }
                self.label(&end);
            }
            St::While(c, body) => {
                let (top, cond, end) = (self.fresh(), self.fresh(), self.fresh());
                self.depth += 1;
                if c.as_const().is_some_and(|v| v != 0) {
                    self.label(&top);
                    self.loops.push((top.clone(), end.clone()));
                    self.block(body);
                    self.loops.pop();
                    self.br(Cc::Always, &top);
                } else {
                    self.br(Cc::Always, &cond);
                    self.label(&top);
                    self.loops.push((cond.clone(), end.clone()));
                    self.block(body);
                    self.loops.pop();
                    self.label(&cond);
                    self.cond_jump(c, true, &top);
                }
                self.depth -= 1;
                self.label(&end);
            }
            St::Repeat(body, c) => {
                let (top, cont, end) = (self.fresh(), self.fresh(), self.fresh());
                self.depth += 1;
                self.label(&top);
                self.loops.push((cont.clone(), end.clone()));
                self.block(body);
                self.loops.pop();
                self.label(&cont);
                self.cond_jump(c, false, &top);
                self.depth -= 1;
                self.label(&end);
            }
            St::For { var, from, limit, step, body, free } => self.for_loop(var, from, limit, *step, body, *free),
            St::Count { counter, count, body, step } => {
                let (top, cont, end) = (self.fresh(), self.fresh(), self.fresh());
                self.store(counter, &Ex::konst(*count as u32, 8, false));
                self.depth += 1;
                self.label(&top);
                self.loops.push((cont.clone(), end.clone()));
                self.block(body);
                self.loops.pop();
                self.label(&cont);
                let m = self.place_mem(counter, true);
                if let Some((var, k)) = step {
                    // Leave before stepping so the variable never goes past its last value.
                    self.fop("dcfsnz", &m, "f");
                    self.br(Cc::Always, &end);
                    self.add_const(var, *k);
                } else {
                    self.fop("decfsz", &m, "f");
                }
                self.br(Cc::Always, &top);
                self.depth -= 1;
                self.label(&end);
            }
            St::Break => {
                if let Some((_, end)) = self.loops.last().cloned() {
                    self.unwind_saves(self.loops.len());
                    self.br(Cc::Always, &end);
                }
            }
            St::Continue => {
                if let Some((cont, _)) = self.loops.last().cloned() {
                    self.unwind_saves(self.loops.len());
                    self.br(Cc::Always, &cont);
                }
            }
            St::Return => {
                self.unwind_saves(0);
                match self.isr_end.clone().or_else(|| self.swret_end.clone()) {
                    Some(end) => self.br(Cc::Always, &end),
                    None => self.ins("return"),
                }
            }
            St::Int { level, on } => self.int_control(*level, *on),
            St::Save { id, items, body } => self.save_block(*id, items, body),
            St::Goto(l) => {
                let name = self.p.label_names[*l].clone();
                self.br(Cc::Always, &name);
            }
            St::GoSub(l) => {
                let name = self.p.label_names[*l].clone();
                self.items.push(Item::Call(name));
            }
            St::SubRet => self.ins("return"),
            St::Label(l) => {
                let name = self.p.label_names[*l].clone();
                self.label(&name);
            }
            St::Asm(lines) if crate::ir::jmp_marker(lines).is_some() => {
                self.jmp_state(crate::ir::jmp_marker(lines) == Some(true));
            }
            St::Asm(lines) => {
                // Variables, scratch registers and routines named in the block need storage or code.
                for l in lines {
                    for tok in l.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_')) {
                        if let Some(i) = self.p.vars.iter().position(|v| v.asm == tok) {
                            self.uses[i] += weight(self.depth);
                        } else if let Some(f) = self.p.funcs.iter().position(|f| f.asm == tok) {
                            self.called.insert(f);
                            self.calls[self.cur].insert(f);
                        } else if let Some(r) = SCRATCH.iter().position(|s| {
                            tok.strip_prefix("__")
                                .and_then(|t| t.strip_prefix(*s))
                                .is_some_and(|d| d.len() == 1 && (b'0'..=b'3').contains(&d.as_bytes()[0]))
                        }) {
                            self.scr(r, u32::from(tok.as_bytes()[3] - b'0'));
                        }
                    }
                }
                for l in lines {
                    self.items.push(Item::Raw(Ins::new(l.clone())));
                }
                self.bsr = None;
            }
            // (`nop` as a raw line: it is there for its time, so nothing may be shared or moved around it)
            St::Inert(l) => self.items.push(if l == "nop" { Item::Raw(Ins::new(l.clone())) } else { Item::Ins(Ins::new(l.clone())) }),
            St::DelayUs(e) => self.delay(e, false),
            St::DelayMs(e) => self.delay(e, true),
            St::DelayCycles(n) => {
                self.items.push(Item::Keep(true));
                self.emit_cycles(*n, 0);
                self.items.push(Item::Keep(false));
            }
            St::Halt => {
                let l = self.fresh();
                self.label(&l);
                self.br(Cc::Always, &l);
            }
        }
    }

    // ---- interrupts -----------------------------------------------------------------------

    /// `Enable`/`Disable`. With priorities (IPEN = 1) GIEH (INTCON bit 7) gates every interrupt
    /// and GIEL (bit 6) the low-priority ones; without, bit 7 is GIE and bit 6 PEIE
    /// `[DS40002043F p.198]`. Clearing the global bit is retried until it reads back clear, since an
    /// interrupt taken just then would return with it set again (on the Q10; the Q41 does not do that).
    fn int_control(&mut self, level: Level, on: bool) {
        let m = self.intcon();
        self.items.push(Item::Keep(true));
        match (on, level) {
            (true, Level::High) => self.fbit("bsf", &m, 7),
            // Without priorities the vectored controller has only GIE; bit 6 (GIEL) is reserved then
            // [DS40002214G p.127], and setting it makes the simulator vector twice.
            (true, Level::Single) if self.tgt.hw_context => self.fbit("bsf", &m, 7),
            (true, _) => {
                self.fbit("bsf", &m, 6);
                self.fbit("bsf", &m, 7);
            }
            (false, Level::Low) => self.fbit("bcf", &m, 6),
            // The vectored controller does not set the enable again on `RETFIE`; a request that is
            // pending when the bit clears is dropped [DS40002214G p.124, "Aborting Interrupts"].
            (false, _) if self.tgt.hw_context => self.fbit("bcf", &m, 7),
            (false, _) => {
                let l = self.fresh();
                self.label(&l);
                self.fbit("bcf", &m, 7);
                self.fbit("btfsc", &m, 7);
                self.br(Cc::Always, &l);
            }
        }
        self.items.push(Item::Keep(false));
    }

    // ---- recursion: return addresses on the software stack ---------------------------------------

    /// `<setjmp.h>`: saves into `__jmp_state`, or restores from it, the stack pointer, the return address on top of the
    /// hardware stack (TOS and STKPTR are readable and writable [DS40002043F 11.1.2.1, p.110; DS40002214G 9.1.3.1, p.60; DS40001412H 5.1.2.1, p.66])
    /// and, in a program with recursion, the software stack pointer. Interrupts are kept out meanwhile. The restore
    /// returns, to the caller of the `setjmp` that saved the state.
    fn jmp_state(&mut self, restore: bool) {
        let Some(v) = self.p.vars.iter().position(|v| v.asm == "C___jmp_state") else {
            self.errors.push((self.span, "internal: <setjmp.h> without its state".into()));
            return;
        };
        let state = self.mem_obj(v, "C___jmp_state".into());
        let mut regs = vec!["STKPTR", "TOSL", "TOSH", "TOSU"];
        if (0..self.p.funcs.len()).any(|f| self.reach[f].contains(&f)) {
            regs.extend(["FSR2L", "FSR2H"]);
        }
        self.items.push(Item::Keep(true));
        self.ins("bcf STATUS, 0, c");
        self.gie_off();
        for (k, r) in regs.into_iter().enumerate() {
            let reg = self.sfr_mem(r);
            let kept = state.at(k as u32);
            let (from, to) = if restore { (kept, reg) } else { (reg, kept) };
            self.fop("movf", &from, "w");
            self.fo("movwf", &to);
        }
        self.gie_back();
        if restore {
            self.ins("return");
        }
        self.items.push(Item::Keep(false));
        self.bsr = None;
    }

    /// Whether interrupts can be running, so that the return-stack accesses below need GIE clear.
    /// A handler, or raw assembly anywhere (which may enable
    /// interrupts behind the compiler's back).
    fn swret_masks(&self) -> bool {
        !self.p.isrs.is_empty() || has_any_asm(self.p)
    }

    /// Clears GIE (GIEH with priorities: INTCON bit 7 gates every interrupt, `int_control`) and leaves its old value in
    /// C, which the caller has cleared. Nothing between here and `gie_back` may change C.
    fn gie_off(&mut self) {
        let m = self.intcon();
        self.fbit("btfsc", &m, 7);
        self.ins("bsf STATUS, 0, c");
        if self.tgt.hw_context {
            self.fbit("bcf", &m, 7);
        } else {
            // An interrupt taken as the bit clears returns with it set again on the Q10 (see `int_control`).
            let l = self.fresh();
            self.label(&l);
            self.fbit("bcf", &m, 7);
            self.fbit("btfsc", &m, 7);
            self.br(Cc::Always, &l);
        }
    }

    fn gie_back(&mut self) {
        let m = self.intcon();
        self.ins("btfsc STATUS, 0, c");
        self.fbit("bsf", &m, 7);
    }

    /// Entry of a recursive routine. Its return address moves from the hardware stack to the software stack (FSR2),
    /// so the depth of a recursion is bounded by the software stack and not by the hardware stack's 31 levels:
    /// TOSU:TOSH:TOSL are readable and POP drops the top entry [DS40002043F 11.1.2.1 and 11.1.2.4, p.110-112]. The data
    /// sheet requires GIE clear while the stack is accessed (p.110). Every routine then holds at most one hardware
    /// level of its own, so `stack_depth`, which counts a cycle of calls once, is exact again.
    ///
    /// First the software stack is checked for room for this level: three bytes of return address and the most frame
    /// bytes the routine pushes before its next call (worked out with its body, so `swret_exit` fills the limit in).
    /// A routine that pushes frames is itself recursive, so every push is covered by a check. On overflow the routine
    /// sets the part's stack-overflow flag and executes RESET, which is what a hardware-stack overflow does with STVREN
    /// set (p.111); RESET leaves the flag as it was (PCON0, p.93), so the program can tell after the restart.
    /// Returns the positions of the two `movlw` of the limit.
    fn swret_entry(&mut self) -> (usize, usize) {
        self.swret_used = true;
        let end = self.fresh();
        self.swret_end = Some(end);
        let (lo, hi) = (self.sfr_mem("FSR2L"), self.sfr_mem("FSR2H"));
        self.items.push(Item::Keep(true));
        // C = 1 (no borrow) when FSR2 >= the limit.
        let at_lo = self.items.len();
        self.ins("movlw 0");
        self.fop("subwf", &lo, "w");
        let at_hi = self.items.len();
        self.ins("movlw 0");
        self.fop("subwfb", &hi, "w");
        let ovf = format!("{}__ovf", self.cur_asm);
        self.br(Cc::C, &ovf);
        // C is clear here.
        let mask = self.swret_masks();
        if mask {
            self.gie_off();
        }
        // MOVFF may read the TOS registers (it may not write them, p.657).
        for r in ["TOSL", "TOSH", "TOSU"] {
            self.ins(format!("movff {r}, PREINC2"));
        }
        self.ins("pop");
        if mask {
            self.gie_back();
        }
        self.items.push(Item::Keep(false));
        (at_lo, at_hi)
    }

    /// The shared exit of a recursive routine (each `Return` jumps here): PUSH makes a new top entry, the return address
    /// goes into it from the software stack, then RETURN. W is free: results come back in memory. Then the overflow trap.
    fn swret_exit(&mut self, at: (usize, usize)) {
        let end = self.swret_end.take().expect("swret_entry set the exit label");
        self.label(&end);
        self.items.push(Item::Keep(true));
        let mask = self.swret_masks();
        if mask {
            self.ins("bcf STATUS, 0, c");
            self.gie_off();
        }
        self.ins("push");
        for r in ["TOSU", "TOSH", "TOSL"] {
            self.ins("movf POSTDEC2, w, c");
            let m = self.sfr_mem(r);
            self.fo("movwf", &m);
        }
        if mask {
            self.gie_back();
        }
        self.ins("return");
        let ovf = format!("{}__ovf", self.cur_asm);
        self.label(&ovf);
        if let Some((reg, bit)) = self.tgt.stkovf.clone() {
            let m = self.sfr_mem(&reg);
            self.fbit("bsf", &m, bit);
        }
        self.ins("reset");
        self.items.push(Item::Keep(false));
        // The limit: overflow when FSR2 (the last byte pushed) + 3 + the frame bytes reaches the end of the stack.
        let need = 3 + self.soft_peak;
        let lim = match self.layout {
            Some(l) => {
                let o = self.obj_swstk();
                match l.addr[o] {
                    Some(a) if l.size[o] >= need => a + l.size[o] - need,
                    _ => {
                        let name = self.p.funcs[self.cur].name.clone();
                        self.err(format!(
                            "the software stack ({} bytes) has no room for one level of the recursive routine `{name}`, which needs {need}",
                            l.size[o]
                        ));
                        0
                    }
                }
            }
            None => 0,
        };
        self.items[at.0] = Item::Ins(Ins::new(format!("movlw 0x{:02X}", lim & 0xFF)));
        self.items[at.1] = Item::Ins(Ins::new(format!("movlw 0x{:02X}", (lim >> 8) & 0xFF)));
    }

    fn save_sym(&self, k: usize) -> String {
        if k < self.p.n_saves { format!("__SAV{k}") } else { format!("__ISV{}", k - self.p.n_saves) }
    }

    /// The code that copies `syms` into save area `k` and back (in reverse order).
    fn ctx_lists(&mut self, k: usize, syms: &[String]) -> (Vec<String>, Vec<String>) {
        if self.layout.is_some() {
            self.save_max[k] = self.save_max[k].max(syms.len() as u32);
        }
        let area = self.save_sym(k);
        let at = |i: usize| if i == 0 { area.clone() } else { format!("{area}+{i}") };
        let save = syms.iter().enumerate().map(|(i, s)| format!("movff {s}, {}", at(i))).collect();
        let restore = syms.iter().enumerate().rev().map(|(i, s)| format!("movff {}, {s}", at(i))).collect();
        (save, restore)
    }

    /// Emits context save or restore code, which no pass may touch.
    fn emit_ctx(&mut self, code: &[String]) {
        if code.is_empty() {
            return;
        }
        self.items.push(Item::Comment(CTX_BEGIN.into()));
        self.items.push(Item::Keep(true));
        for c in code {
            self.ins(c.clone());
        }
        self.items.push(Item::Keep(false));
        self.items.push(Item::Comment(CTX_END.into()));
    }

    /// Restores the `Save` blocks a jump leaves: those opened at loop depth `min_loops` or deeper.
    fn unwind_saves(&mut self, min_loops: usize) {
        let lists: Vec<Vec<String>> = self.save_stack.iter().rev().filter(|(l, _)| *l >= min_loops).map(|(_, r)| r.clone()).collect();
        for r in lists {
            self.emit_ctx(&r);
        }
    }

    /// `Save(items) … Restore`. Inside a handler the frames (and working registers) of every
    /// routine the block calls are saved as well, whether or not they are listed: a routine's
    /// frame may share addresses with main-line storage.
    fn save_block(&mut self, id: usize, items: &[SaveIt], body: &[S]) {
        let mut syms: Vec<String> = Vec::new();
        if let (Some(layout), Some(facts)) = (self.layout, self.facts) {
            let in_isr = self.isr_end.is_some();
            let mut callees = BTreeSet::new();
            stmt_calls(body, &mut callees);
            // A routine named in an `Asm` block is reached as well.
            let mut lines = Vec::new();
            crate::opt::collect_asm(body, &mut lines);
            // So is, through its address, any routine whose address the program takes.
            if !lines.is_empty() {
                callees.extend(crate::opt::address_taken(self.p));
            }
            for l in lines {
                for tok in l.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_')).filter(|t| !t.is_empty()) {
                    if let Some(f) = self.p.funcs.iter().position(|f| f.asm == tok) {
                        callees.insert(f);
                    }
                }
            }
            let closure = |roots: &BTreeSet<FuncId>| {
                let mut all: BTreeSet<FuncId> = BTreeSet::new();
                let mut stack: Vec<FuncId> = roots.iter().copied().collect();
                while let Some(f) = stack.pop() {
                    if all.insert(f) {
                        stack.extend(facts.calls[f].iter().copied());
                    }
                }
                all
            };
            let mut roots: BTreeSet<FuncId> = if in_isr { callees.clone() } else { BTreeSet::new() };
            for it in items {
                if let SaveIt::Func(f) = it {
                    roots.insert(*f);
                }
            }
            let mut regs = Regs::default();
            if in_isr {
                // The handler's entry code already saves the registers its own code uses (this block's statements
                // and the helpers they call included), so the block adds those of the routines it reaches, which
                // is all that `0` could add here too.
                for f in closure(&callees) {
                    regs.merge(&facts.regs[f]);
                }
                if self.isr_hw_ctx {
                    regs.fsr = 0;
                    regs.prod = 0;
                    regs.pclat = false;
                }
            } else if items.contains(&SaveIt::Regs) {
                let scr = [0, 1, 2, 3].map(|r| layout.size[self.obj_scratch(r)]);
                regs = Regs::full(scr);
            }
            syms.extend(regs.syms());
            // Memory, by address so that overlaid frames are copied once.
            let mut bytes: std::collections::BTreeMap<u32, String> = std::collections::BTreeMap::new();
            let mut add = |sym: &str, addr: Option<u32>, n: u32| {
                if let Some(a) = addr {
                    for b in 0..n {
                        bytes.entry(a + b).or_insert_with(|| if b == 0 { sym.to_string() } else { format!("{sym}+{b}") });
                    }
                }
            };
            for it in items {
                if let SaveIt::Var(v) = it {
                    add(&self.p.vars[*v].asm, layout.addr[*v], layout.size[*v]);
                }
            }
            for f in closure(&roots) {
                for (i, v) in self.p.vars.iter().enumerate() {
                    if v.owner == Some(f) {
                        add(&v.asm, layout.addr[i], layout.size[i]);
                    }
                }
                let t = self.obj_temp(f);
                add(&format!("{}__TMP", self.p.funcs[f].asm), layout.addr[t], layout.size[t]);
            }
            syms.extend(bytes.into_values());
        }
        let (save, restore) = self.ctx_lists(id, &syms);
        self.emit_ctx(&save);
        self.save_stack.push((self.loops.len(), restore.clone()));
        self.block(body);
        self.save_stack.pop();
        self.emit_ctx(&restore);
        self.bsr = None;
    }

    /// Whether the handler at `level` may return with `RETFIE, FAST` (the hardware shadow copy of
    /// `WREG`, `STATUS` and `BSR`). With two priorities a high-priority interrupt overwrites the
    /// copy a low-priority handler relies on, so that one saves them in software
    /// `[DS40002043F p.112]`.
    ///
    /// With the vectored interrupt controller each of the two levels has its own shadow set, so
    /// `RETFIE, FAST` is always safe `[DS40002214G p.120-121]`.
    fn isr_shadow(&self, level: Level) -> bool {
        // with vector tables the controller has put the vector number in `WREG` before the first instruction of the handler
        // `[DS40002214G 11.7 p.121]`: only its own copy holds what the interrupted code had there
        if !self.p.ivt.is_empty() {
            return true;
        }
        if self.tgt.hw_context {
            return self.p.isr_shadow;
        }
        let dual = self.p.isrs.iter().any(|x| x.1 == Level::High) && self.p.isrs.iter().any(|x| x.1 == Level::Low);
        self.p.isr_shadow && !(level == Level::Low && dual)
    }

    /// One interrupt handler: entry label, context save, body, context restore, `RETFIE`.
    fn gen_isr(&mut self, j: usize) {
        let p = self.p;
        let (f, level) = p.isrs[j];
        let func = &p.funcs[f];
        self.cur = f;
        self.cur_asm = func.asm.clone();
        self.temp_cur = 0;
        self.depth = 0;
        self.bsr = None;
        let start = self.items.len();
        self.items.push(Item::Comment(format!("Interrupt {}", func.name)));
        self.runtime_marker();
        if p.ivt.is_empty() {
            self.label(if level == Level::Low { "__ISR_L" } else { "__ISR_H" });
        }
        self.label(&func.asm);
        self.line_marker(func.span);
        // the controller leaves the vector number in `WREG` `[DS40002214G 11.7 p.121]`: it goes to the routine's parameter
        // before anything else uses the register
        if let [v] = func.params[..] {
            let m = self.mem_obj(v, p.vars[v].asm.clone());
            self.fo("movwf", &m);
        }
        let shadow = self.isr_shadow(level);
        let mut syms: Vec<String> = Vec::new();
        if !shadow {
            syms.extend(["WREG", "STATUS", "BSR"].map(String::from));
        }
        if let Some(facts) = self.facts {
            let mut regs = facts.regs[f].clone();
            if shadow && self.tgt.hw_context {
                // FSR0..2, PRODL/H, PCLATH/U are saved on entry and restored by `RETFIE, FAST` as well [DS40002214G p.121].
                regs.fsr = 0;
                regs.prod = 0;
                regs.pclat = false;
            }
            syms.extend(regs.syms());
        }
        let (save, restore) = self.ctx_lists(p.n_saves + j, &syms);
        self.emit_ctx(&save);
        let end = format!("__isr_end{j}");
        self.isr_end = Some(end.clone());
        self.isr_hw_ctx = shadow && self.tgt.hw_context;
        self.block(&func.body);
        self.isr_end = None;
        self.isr_hw_ctx = false;
        self.label(&end);
        self.emit_ctx(&restore);
        self.ins(if shadow { "retfie f" } else { "retfie" });
        self.ranges.push((f, start, self.items.len()));
    }

    fn direction(&mut self, p: &Place, output: bool) {
        let Base::Abs { name, .. } = &p.base else {
            self.err("Input/Output needs a port bit or a port");
            return;
        };
        let tris = name.strip_prefix("PORT").map(|r| format!("TRIS{r}"));
        let Some((t, ta)) = tris.and_then(|t| self.tgt.sfr.get(&t).map(|a| (t.clone(), *a))) else {
            self.err(format!("`{name}` has no direction register"));
            return;
        };
        let m = Mem { sym: t, addr: Some(ta), obj: None, reg: true }.at(p.off);
        match p.bit {
            Some(b) => self.fbit(if output { "bcf" } else { "bsf" }, &m, b),
            None => {
                for i in 0..p.bytes() {
                    self.fo(if output { "clrf" } else { "setf" }, &m.at(i));
                }
            }
        }
    }

    fn for_loop(&mut self, var: &Place, from: &Ex, limit: &Ex, step: i64, body: &[S], free: bool) {
        let (w, sg) = (var.width(), var.signed());
        let load = |p: &Place| Ex::new(ExK::Load(p.clone()), w, sg);
        // A Byte array indexed by the loop variable and nothing else through an FSR: FSR0 walks the array.
        let walking = self.walk_plan(var, from, step, body);
        let (streams, reads_var) = match if walking.is_none() { self.stream_plan(var, from, limit, step, body) } else { None } {
            Some((p, o)) => (Some(p), o),
            None => (None, true),
        };
        // The body never reads the variable and nothing reads it afterwards: it just counts the passes down.
        if let (Some(plan), false, true, Some(a), Some(l)) = (&streams, reads_var, free, from.as_const(), limit.as_const())
            && (if step > 0 { l >= a } else { a >= l })
        {
            let n = (l.abs_diff(a) + 1) & 0xFF;
            self.store(var, &Ex::konst(n, w, sg));
            self.stream_start(plan, a);
            let (top, cont, end) = (self.fresh(), self.fresh(), self.fresh());
            self.depth += 1;
            self.label(&top);
            self.loops.push((cont.clone(), end.clone()));
            self.block(body);
            self.loops.pop();
            self.label(&cont);
            self.stream_end();
            if let Some(Src::Mem(vm, _)) = self.simple(&load(var)) {
                self.fop("decfsz", &vm, "f");
            }
            self.br(Cc::Always, &top);
            self.depth -= 1;
            self.label(&end);
            return;
        }
        // The body names the variable only as that index and nothing reads it afterwards: it just counts the passes
        // down (a start of 0 is 256 passes), with `decfsz` at the end.
        let counted = match (walking, limit.as_const()) {
            (Some((_, _, _, start, true)), Some(l)) if free && l >= start && l - start <= 255 => Some((l - start + 1) & 0xFF),
            _ => None,
        };
        if let (Some(n), Some((arr, iv, off, start, _))) = (counted, walking) {
            self.store(var, &Ex::konst(n, w, sg));
            let (top, cont, end) = (self.fresh(), self.fresh(), self.fresh());
            self.uses[arr] += 1;
            let sym = self.p.vars[arr].asm.clone();
            self.ins(format!("lfsr 0, {sym}+{}", off + start));
            self.walk = Some((arr, iv, off));
            self.depth += 1;
            self.label(&top);
            self.loops.push((cont.clone(), end.clone()));
            self.block(body);
            self.loops.pop();
            self.label(&cont);
            self.walk = None;
            let post = self.sfr_mem("POSTINC0");
            self.fop("movf", &post, "w");
            if let Some(Src::Mem(vm, _)) = self.simple(&load(var)) {
                self.fop("decfsz", &vm, "f");
            }
            self.br(Cc::Always, &top);
            self.depth -= 1;
            self.label(&end);
            return;
        }
        self.store(var, from);
        let (top, cont, end) = (self.fresh(), self.fresh(), self.fresh());
        // Skip the entry test when both ends are constants that make the loop run, or when the start is the
        // lowest value of the type counting up (the highest counting down): no limit of that type can fail it.
        let v = |x: u32| if sg { sign_ext(x, w) } else { x as i64 };
        let runs = match (from.as_const(), limit.as_const()) {
            (Some(f), Some(l)) => {
                if step > 0 {
                    v(f) <= v(l)
                } else {
                    v(f) >= v(l)
                }
            }
            (Some(f), None) if self.tgt.opt && limit.w == w && limit.signed == sg => {
                let (lo, hi) = if sg { (-(1i64 << (w - 1)), (1i64 << (w - 1)) - 1) } else { (0, mask(w) as i64) };
                if step > 0 { v(f) == lo } else { v(f) == hi }
            }
            _ => false,
        };
        self.depth += 1;
        if !runs {
            let kind = if step > 0 { CmpKind::Gt } else { CmpKind::Lt };
            self.cmp_jump(kind, &load(var), limit, &end);
        }
        if let Some((arr, iv, off, start, _)) = walking {
            self.uses[arr] += 1;
            let sym = self.p.vars[arr].asm.clone();
            self.ins(format!("lfsr 0, {sym}+{}", off + start));
            self.walk = Some((arr, iv, off));
        }
        if let Some(plan) = &streams {
            self.stream_start(plan, from.as_const().unwrap_or(0));
        }
        self.label(&top);
        self.loops.push((cont.clone(), end.clone()));
        self.block(body);
        self.loops.pop();
        self.label(&cont);
        if streams.is_some() {
            self.stream_end();
        }
        if walking.is_some() {
            self.walk = None;
            // On to the next element (the read itself is not used).
            let post = self.sfr_mem("POSTINC0");
            self.fop("movf", &post, "w");
        }
        if free && self.tgt.opt && (step == 1 || step == -1) && self.free_loop_end(var, from, limit, step, &top) {
            self.depth -= 1;
            self.label(&end);
            return;
        }
        if step == 1 || step == -1 {
            self.cmp_jump(CmpKind::Eq, &load(var), limit, &end);
        } else {
            // Exit when fewer than |step| remain, so the counter never wraps past the limit.
            let (a, b) = if step > 0 { (limit.clone(), load(var)) } else { (load(var), limit.clone()) };
            let rem = Ex::new(ExK::Bin(BinKind::Sub, Box::new(Ex { signed: false, ..a }), Box::new(Ex { signed: false, ..b })), w, false);
            let k = Ex::konst(step.unsigned_abs() as u32, w, false);
            self.cmp_jump(CmpKind::Lt, &rem, &k, &end);
        }
        self.add_const(var, step as u32);
        self.br(Cc::Always, &top);
        self.depth -= 1;
        self.label(&end);
    }

    /// A dense run of equality tests on one Byte (a `Select` with `Case` values, or an `If`/`ElseIf` chain) as a
    /// computed jump: one `sublw` range test, then `addwf PCL` (PIC18) or `brw` (16F) into a table of `bra`, so the
    /// time does not depend on the value and the table is a word per value of the range against two or three for
    /// each test. The subject must be a plain non-volatile Byte variable (it is read once). Returns whether it
    /// emitted the code; when not, nothing has been written.
    ///
    /// PIC18: `movf PCL, w` first copies the program counter's high bytes to PCLATH and PCLATU, which `addwf PCL`
    /// writes back, so the table must lie in the 256-byte block of that read (`Item::Fit`) because the add wraps in
    /// the low byte `[DS40002214G p.60, p.62]`. An interrupt between the two instructions is safe: a handler that
    /// reads PCL saves PCLATH and PCLATU (`Regs::scan`), and the vectored controller saves them itself.
    /// 16F: `brw` adds W (unsigned) to the program counter `[DS40002343F p.596]`.
    fn dense_switch(&mut self, arms: &[(Ex, Vec<S>)], otherwise: &[S]) -> bool {
        let pic16 = self.tgt.pic16.is_some();
        let Some(d) = dense_shape(arms, pic16, self.p.speed, &|v| self.p.vars[v].volatile || self.p.vars[v].by_ref) else { return false };
        let (n, lo_byte, slots) = (d.n, d.lo_byte, d.slots);
        let subj = Ex::new(ExK::Load(d.subject.clone()), 8, d.signed);
        let end = self.fresh();
        let arm_l: Vec<String> = arms.iter().map(|_| self.fresh()).collect();
        let dflt = if otherwise.is_empty() { end.clone() } else { self.fresh() };
        // PIC18: the latch first (it clobbers W), in a region of its own so that nothing deletes it as a dead load.
        // From there to the end of the table the code must stay in one 256-byte block (`Fit`).
        if !pic16 {
            self.items.push(Item::Fit(true));
            self.items.push(Item::Keep(true));
            self.ins("movf PCL, w, c");
            self.items.push(Item::Keep(false));
        }
        self.gen_val(&subj);
        self.items.push(Item::Keep(true));
        if lo_byte != 0 {
            self.ins(format!("addlw 0x{:02X}", (256 - lo_byte) & 0xFF));
        }
        // W = (n - 1) - (value - lo): no borrow (C set) exactly inside the range, and W counts the table from its end.
        self.ins(format!("sublw 0x{:02X}", n - 1));
        self.br(Cc::Nc, &dflt);
        if pic16 {
            self.ins("brw");
        } else {
            self.ins("rlncf WREG, w, c");
            self.ins("addwf PCL, f, c");
        }
        let table = self.items.len();
        for j in 0..n {
            let target = slots[n - 1 - j].map_or_else(|| dflt.clone(), |a| arm_l[a].clone());
            self.ins(format!("bra {target}"));
        }
        let table_end = self.items.len();
        if !pic16 {
            self.items.push(Item::Fit(false));
        }
        self.items.push(Item::Keep(false));
        self.bsr = None;
        for (i, (_, body)) in arms.iter().enumerate() {
            self.label(&arm_l[i]);
            self.block(body);
            if i + 1 != arms.len() || !otherwise.is_empty() {
                self.br(Cc::Always, &end);
            }
        }
        if !otherwise.is_empty() {
            self.label(&dflt);
            self.block(otherwise);
        }
        self.label(&end);
        let mut targets = vec![dflt.clone()];
        targets.extend(arm_l.iter().cloned());
        let reach: u32 = if pic16 { 180 } else { 700 };
        let words = |it: &Item| largest_words(it, pic16);
        add_table_stubs(&mut self.items, table, table_end, &targets, reach, &words, &mut || {
            self.lbl += 1;
            format!("_L{}", self.lbl)
        });
        true
    }

    /// `If (x And top) <> 0 Then x = (x << 1) Xor K Else x = x << 1` (a CRC or LFSR step; also `>> 1` with bit 0, and
    /// the test written `= 0` with the arms the other way round): the bit tested is the one the shift moves out, so
    /// the shift is done once, in place, and the carry decides whether the constant is folded in. Emits the code and
    /// returns true when the statement has that shape.
    fn shift_out_if(&mut self, arms: &[(Ex, Vec<S>)], otherwise: &[S]) -> bool {
        let Some((p, left, kc, n)) = shift_out_shape(arms, otherwise) else { return false };
        if matches!(p.base, Base::Var(v) if self.p.vars[v].volatile) {
            return false;
        }
        let dst = self.place_mem(p, true);
        if dst.reg {
            return false;
        }
        self.ins("bcf STATUS, 0, c");
        if left {
            for i in 0..n {
                self.fop("rlcf", &dst.at(i), "f");
            }
        } else {
            for i in (0..n).rev() {
                self.fop("rrcf", &dst.at(i), "f");
            }
        }
        let end = self.fresh();
        self.br(Cc::Nc, &end);
        let d2 = dst.clone();
        self.chain(BinKind::Xor, &move |_g: &mut Self, i| d2.at(i), &Src::Imm(kc), n);
        self.label(&end);
        true
    }

    /// Whether `p` is the element the walking loop is at (see `walk`).
    fn walk_hit(&self, p: &Place) -> bool {
        let Some((arr, iv, off)) = self.walk else { return false };
        walk_elem(p, iv) == Some((arr, off))
    }

    /// The array a `For` loop over a Byte variable from a constant, stepping up by one, can walk with FSR0:
    /// (array, loop variable, element offset, start value). Every place the body reaches through an FSR is the
    /// one-byte element `arr(var)` of one array, and the body has nothing else that could use an FSR or let other
    /// code run: no call, string or block operation, raw assembly, jump or `Save`. Not inside another walking loop.
    fn walk_plan(&self, var: &Place, from: &Ex, step: i64, body: &[S]) -> Option<(VarId, VarId, u32, u32, bool)> {
        if !self.tgt.opt || self.walk.is_some() || step != 1 || var.width() != 8 || var.signed() {
            return None;
        }
        let Base::Var(iv) = var.base else { return None };
        if var.off != 0
            || var.idx.is_some()
            || var.bit.is_some()
            || var.dbit.is_some()
            || self.p.vars[iv].bytes != 1
            || self.p.vars[iv].by_ref
            || !self.var_private(iv)
        {
            return None;
        }
        let start = from.as_const()?;
        self.tgt.sfr.get("POSTINC0")?;
        let mut st = WalkScan::default();
        if !walk_block(body, iv, &mut st) {
            return None;
        }
        let (arr, off) = st.found?;
        let a = &self.p.vars[arr];
        if a.by_ref || a.volatile || arr == iv {
            return None;
        }
        Some((arr, iv, off, start, !st.other))
    }

    /// The streaming walkers for a `For` loop over a Byte variable from a constant to a constant, stepping by one
    /// either way, whose body is straight-line (`stream_scan`) and names each of up to two array elements `arr(i + k)`
    /// exactly once. Each element gets an FSR (0, then 1) pointing at it before the loop; reading or writing it
    /// takes all its bytes through `POSTINC` (counting up, low byte first) or `POSTDEC` (counting down, high byte
    /// first), which leaves the FSR on the same element of the next pass: no index is worked out, no pointer is
    /// reloaded and nothing is stepped separately. FSR2 is the software stack, so two elements is the most.
    fn stream_plan(&self, var: &Place, from: &Ex, limit: &Ex, step: i64, body: &[S]) -> Option<(Vec<Stream>, bool)> {
        if !self.tgt.opt || self.walk.is_some() || !self.stream.is_empty() || !(step == 1 || step == -1) || var.width() != 8 || var.signed()
        {
            return None;
        }
        let Base::Var(iv) = var.base else { return None };
        if var.off != 0
            || var.idx.is_some()
            || var.bit.is_some()
            || var.dbit.is_some()
            || self.p.vars[iv].bytes != 1
            || self.p.vars[iv].by_ref
            || !self.var_private(iv)
        {
            return None;
        }
        let (start, last) = (from.as_const()? as i64, limit.as_const()? as i64);
        let (lo, hi) = (start.min(last), start.max(last));
        for n in ["POSTINC0", "POSTDEC0", "POSTINC1", "POSTDEC1"] {
            self.tgt.sfr.get(n)?;
        }
        let (found, other) = stream_scan(body, iv)?;
        if found.is_empty() || found.len() > 2 || found.iter().any(|e| e.4 != 1) {
            return None;
        }
        let mut out = Vec::new();
        for (n, (arr, off, k, esize, _)) in found.into_iter().enumerate() {
            let a = &self.p.vars[arr];
            if a.by_ref || a.volatile || arr == iv || lo + i64::from(k) < 0 || hi + i64::from(k) > 255 {
                return None;
            }
            out.push(Stream { arr, iv, off, k, esize, fsr: n as u8, down: step < 0, touched: 0 });
        }
        Some((out, other))
    }

    /// Points each walker at its element for the first pass (the loop variable starts at `start`) and makes them the
    /// ones the body's accesses go through.
    fn stream_start(&mut self, plan: &[Stream], start: u32) {
        for st in plan {
            self.uses[st.arr] += 1;
            let sym = self.p.vars[st.arr].asm.clone();
            let first = i64::from(st.off)
                + (i64::from(start) + i64::from(st.k)) * i64::from(st.esize)
                + if st.down { i64::from(st.esize) - 1 } else { 0 };
            self.ins(format!("lfsr {}, {sym}+{first}", st.fsr));
        }
        self.stream = plan.to_vec();
    }

    /// The body is done: every walker was reached exactly once, or the pointers would be off.
    fn stream_end(&mut self) {
        if self.stream.iter().any(|s| s.touched != 1) {
            self.err("internal: a streaming array loop did not touch each element once");
        }
        self.stream.clear();
    }

    /// The streaming walker for `p`, when it is the element one names.
    fn stream_hit(&self, p: &Place) -> Option<usize> {
        if self.stream.is_empty() || p.idx.is_none() {
            return None;
        }
        let iv = self.stream[0].iv;
        let (arr, off, k, esize) = stream_elem(p, iv)?;
        self.stream.iter().position(|s| (s.arr, s.off, s.k, s.esize) == (arr, off, k, esize))
    }

    fn stream_post(&self, s: &Stream) -> Mem {
        self.sfr_mem(&format!("{}{}", if s.down { "POSTDEC" } else { "POSTINC" }, s.fsr))
    }

    /// Reads the low `n` bytes of the element walker `si` is at (into `__A`, or W for one byte) and leaves its FSR
    /// on the same element of the next pass: the bytes not read are stepped over.
    fn stream_read(&mut self, si: usize, n: u32) {
        self.stream_read_to(si, n, false);
    }

    /// `stream_read` into `__B` instead of `__A` when `to_b` (two or more bytes).
    fn stream_read_to(&mut self, si: usize, n: u32, to_b: bool) {
        self.stream[si].touched += 1;
        let s = self.stream[si].clone();
        let post = self.stream_post(&s);
        let one = |g: &mut Self, i: u32| {
            if n == 1 {
                g.fop("movf", &post, "w");
            } else {
                let d = if to_b { g.b(i) } else { g.a(i) };
                g.movff(&d, &post);
            }
        };
        if s.down {
            for _ in n..s.esize {
                self.fop("movf", &post, "w");
            }
            for i in (0..n).rev() {
                one(self, i);
            }
        } else {
            for i in 0..n {
                one(self, i);
            }
            for _ in n..s.esize {
                if n == 1 {
                    // The byte read is in W: step the pointer without touching it.
                    let (l, h) = (self.sfr_mem(&format!("FSR{}L", s.fsr)), self.sfr_mem(&format!("FSR{}H", s.fsr)));
                    self.fop("infsnz", &l, "f");
                    self.fop("incf", &h, "f");
                } else {
                    self.fop("movf", &post, "w");
                }
            }
        }
    }

    /// Writes `e` (as wide as the element) to the element walker `si` is at.
    fn stream_write(&mut self, si: usize, e: &Ex) {
        self.stream[si].touched += 1;
        let s = self.stream[si].clone();
        let post = self.stream_post(&s);
        let n = s.esize;
        let order: Vec<u32> = if s.down { (0..n).rev().collect() } else { (0..n).collect() };
        // One element copied to another (distinct elements, so the bytes cannot overlap): each byte goes straight
        // from one FSR to the other.
        if let ExK::Load(q) = &e.k
            && e.w as u32 == 8 * n
            && q.bytes() == n
            && let Some(sj) = self.stream_hit(q)
            && sj != si
            && (self.stream[sj].arr != s.arr || self.stream[sj].off == s.off)
        {
            self.stream[sj].touched += 1;
            let src = self.stream_post(&self.stream[sj].clone());
            for _ in &order {
                self.movff(&post, &src);
            }
            return;
        }
        match self.simple(e) {
            Some(src) => {
                for i in order {
                    self.put_byte(&post, &src.byte(i));
                }
            }
            None if n == 1 => {
                self.gen_val(e);
                self.fo("movwf", &post);
            }
            None => {
                self.gen_to_acc(e);
                for i in order {
                    let a = self.a(i);
                    self.movff(&post, &a);
                }
            }
        }
    }

    /// The end of a `For` stepping by one whose variable nothing reads after the loop: step first, then go round
    /// again unless the value just left was the limit. One word and one cycle a pass less than testing first.
    fn free_loop_end(&mut self, var: &Place, from: &Ex, limit: &Ex, step: i64, top: &str) -> bool {
        let (w, sg) = (var.width(), var.signed());
        let load = Ex::new(ExK::Load(var.clone()), w, sg);
        let k = limit.as_const();
        if w == 8
            && let (Some(Src::Mem(vm, _)), Some(ls)) = (self.simple(&load), self.simple(limit))
        {
            // The value after the limit is zero: the stepping instruction is the test.
            if k.map(|l| l.wrapping_add(step as u32) & 0xFF) == Some(0) {
                self.fop(if step > 0 { "incfsz" } else { "decfsz" }, &vm, "f");
                self.br(Cc::Always, top);
                return true;
            }
            if let Some(b) = crate::ir::end_bit(from, limit, step, w, sg) {
                self.fop(if step > 0 { "incf" } else { "decf" }, &vm, "f");
                if step > 0 {
                    self.fbit("btfss", &vm, b);
                    self.br(Cc::Always, top);
                } else {
                    // `decf` leaves the sign bit in N.
                    self.br(Cc::Nn, top);
                }
                return true;
            }
            self.fop("movf", &vm, "w");
            self.fop(if step > 0 { "incf" } else { "decf" }, &vm, "f");
            match ls.byte(0) {
                Bs::Imm(k) => self.ins(format!("xorlw 0x{k:02X}")),
                Bs::Mem(m) => self.fop("xorwf", &m, "w"),
            }
            self.br(Cc::Nz, top);
            return true;
        }
        let Some(l) = k else { return false };
        self.add_const(var, step as u32);
        if let (Some(b), Some(Src::Mem(vm, _))) = (crate::ir::end_bit(from, limit, step, w, sg), self.simple(&load)) {
            self.fbit("btfss", &vm.at(u32::from(b / 8)), b % 8);
            self.br(Cc::Always, top);
            return true;
        }
        self.cmp_jump(CmpKind::Ne, &load, &Ex::konst(l.wrapping_add(step as u32) & mask(w), w, sg), top);
        true
    }

    // ---- delays ---------------------------------------------------------------------------

    fn fcy_per_us(&self) -> f64 {
        self.p.clock_mhz / 4.0
    }

    fn delay(&mut self, e: &Ex, ms: bool) {
        if self.p.clock_mhz <= 0.0 {
            self.err("DelayMS/DelayUS need a `Clock = <MHz>` line");
            return;
        }
        if let Some(n) = e.as_const() {
            let per = if ms { self.fcy_per_us() * 1000.0 } else { self.fcy_per_us() };
            let cycles = (n as f64 * per).round() as u64;
            self.items.push(Item::Keep(true));
            self.emit_cycles(cycles, 0);
            self.items.push(Item::Keep(false));
            return;
        }
        if e.w > 16 {
            self.err("a delay by a variable count wider than 16 bits");
            return;
        }
        let exact = if ms { self.fcy_per_us() * 1000.0 } else { self.fcy_per_us() };
        if (exact - exact.round()).abs() > 1e-9 {
            self.err(format!(
                "at {} MHz one {} is {exact} instruction cycles; a delay by a variable count needs a whole number (use a constant)",
                self.p.clock_mhz,
                if ms { "millisecond" } else { "microsecond" }
            ));
            return;
        }
        let per = exact.round() as i64;
        // The counter starts at the complement of the value and steps up to zero, the step at the top: a value of 0
        // runs no pass. A Byte steps with `incfsz` (3 cycles a pass); a Word with an `incfsz` chain whose two
        // paths back are both 5 cycles (the low byte not wrapping goes through a second `bra`).
        let byte = e.w <= 8;
        let overhead = if byte { 3 } else { 5 };
        let body = per - overhead;
        if body < 0 {
            // `overhead` cycles per unit at four clocks a cycle.
            let mhz = 4.0 * overhead as f64 / if ms { 1000.0 } else { 1.0 };
            self.err(format!(
                "a variable {} of a {} needs a Clock of at least {mhz} MHz; use a constant",
                if ms { "DelayMS" } else { "DelayUS" },
                if byte { "Byte" } else { "Word" }
            ));
            return;
        }
        let (a0, a1) = (self.a(0), self.a(1));
        if byte {
            self.gen_val(e);
            self.items.push(Item::Keep(true));
            self.ins("xorlw 0xFF");
            self.fo("movwf", &a0);
        } else {
            self.gen_to_acc(e);
            self.items.push(Item::Keep(true));
            self.fop("comf", &a0, "f");
            self.fop("comf", &a1, "f");
        }
        let (lp, step) = (self.fresh(), self.fresh());
        self.br(Cc::Always, &step);
        self.label(&lp);
        self.emit_cycles(body as u64, 0);
        self.label(&step);
        self.fop("incfsz", &a0, "f");
        if byte {
            self.br(Cc::Always, &lp);
        } else {
            let back = self.fresh();
            self.br(Cc::Always, &back);
            self.fop("incfsz", &a1, "f");
            self.label(&back);
            self.br(Cc::Always, &lp);
        }
        self.items.push(Item::Keep(false));
    }

    fn gen_to_acc_16(&mut self, e: &Ex) {
        if e.w == 8 {
            self.gen_to_acc(e);
            let a1 = self.a(1);
            self.fo("clrf", &a1);
        } else {
            self.gen_to_acc(e);
        }
    }

    /// Emits code that takes exactly `n` cycles, using counter registers from `D<first>` up.
    fn emit_cycles(&mut self, n: u64, first: u32) {
        if n == 0 {
            return;
        }
        // Up to 12 cycles, branches to the next word and a `nop`: no counter byte, so no RAM and nothing for a handler
        // to save (a counter loop would be a word shorter from 10 cycles up).
        if n <= 12 {
            for _ in 0..n / 2 {
                let l = self.fresh();
                self.br(Cc::Always, &l);
                self.items.push(Item::Label(l));
            }
            if n % 2 == 1 {
                self.ins("nop");
            }
            return;
        }
        if n <= 769 {
            // setup 2 + 3c + (-1) ... one counter loop costs 3c + 1 cycles for c in 1..=256
            let c = ((n - 1) / 3).clamp(1, 256);
            // A count of 256 is set with `clrf`, one cycle less.
            let used = 3 * c + 1 - u64::from(c == 256);
            let ctr = self.d(first);
            if c == 256 {
                self.fo("clrf", &ctr);
            } else {
                self.ins(format!("movlw {c}"));
                self.fo("movwf", &ctr);
            }
            let l = self.fresh();
            self.label(&l);
            self.fop("decfsz", &ctr, "f");
            self.br(Cc::Always, &l);
            self.emit_cycles(n - used, first);
            return;
        }
        // M passes of an exact inner block of P cycles, the last falling through its `decfsz`.
        let m = 256u64;
        // The count (256) is set with `clrf`: M * (P + 3) in all.
        let p = (n / m).saturating_sub(3);
        let used = m * (p + 3);
        let ctr = self.d(first);
        self.fo("clrf", &ctr);
        let l = self.fresh();
        self.label(&l);
        self.emit_cycles(p, first + 1);
        self.fop("decfsz", &ctr, "f");
        self.br(Cc::Always, &l);
        self.emit_cycles(n - used, first);
    }

    // ---- helper routines ------------------------------------------------------------------

    fn emit_helper(&mut self, name: &str) {
        let num: u32 = name.chars().last().and_then(|c| c.to_digit(10)).unwrap_or(1);
        let n = num;
        let kind = &name[..name.len() - 1];
        self.cur = self.p.funcs.len();
        self.cur_asm = format!("__{name}");
        self.label(&format!("__{name}"));
        self.bsr = None;
        match kind {
            // 16 x 16 -> 16: the two cross products go into `__C1` first, then the low product, whose low byte is
            // written over `__A0` only after `__A0` has been read for the last time. The result is finished in
            // `__A` with no copy (15 words, not 18).
            "mul" if n == 2 && self.tgt.opt => {
                let (a0, a1, b0, b1, c1) = (self.a(0), self.a(1), self.b(0), self.b(1), self.c(1));
                self.fop("movf", &a1, "w");
                self.fo("mulwf", &b0);
                self.movff_sfr(&c1, "PRODL");
                self.fop("movf", &a0, "w");
                self.fo("mulwf", &b1);
                self.ins("movf PRODL, w, c");
                self.fop("addwf", &c1, "f");
                self.fop("movf", &a0, "w");
                self.fo("mulwf", &b0);
                self.movff_sfr(&a0, "PRODL");
                self.ins("movf PRODH, w, c");
                self.fop("addwf", &c1, "w");
                self.fo("movwf", &a1);
                self.ins("return");
            }
            "mul" => {
                let mut pairs = Vec::new();
                for j in 0..n {
                    for i in 0..n - j {
                        pairs.push((i, j, Fac::B));
                    }
                }
                self.mul_partials(n, pairs);
                self.ins("return");
            }
            "smul" => {
                // `__A` (16 bits, signed) times `__B` (16 bits, signed) into the 32 bits of `__A`: the unsigned
                // product, less each operand shifted up 16 where the other is negative. The upper bytes of both
                // operands are free, so the product forms in `__A2:__A3` (high half) and `__B2:__B3` (low half)
                // while the operands stay intact for the corrections.
                let (a0, a1, a2, a3) = (self.a(0), self.a(1), self.a(2), self.a(3));
                let (b0, b1, b2, b3) = (self.b(0), self.b(1), self.b(2), self.b(3));
                self.fop("movf", &a1, "w");
                self.fo("mulwf", &b1);
                self.movff_sfr(&a2, "PRODL");
                self.movff_sfr(&a3, "PRODH");
                self.fop("movf", &a0, "w");
                self.fo("mulwf", &b0);
                self.movff_sfr(&b2, "PRODL");
                self.movff_sfr(&b3, "PRODH");
                for (x, y) in [(&a0, &b1), (&a1, &b0)] {
                    self.fop("movf", x, "w");
                    self.fo("mulwf", y);
                    self.ins("movf PRODL, w, c");
                    self.fop("addwf", &b3, "f");
                    self.ins("movf PRODH, w, c");
                    self.fop("addwfc", &a2, "f");
                    self.ins("movlw 0");
                    self.fop("addwfc", &a3, "f");
                }
                for (tested, lo, hi) in [(&b1, &a0, &a1), (&a1, &b0, &b1)] {
                    let skip = self.fresh();
                    self.fbit("btfss", tested, 7);
                    self.br(Cc::Always, &skip);
                    self.fop("movf", lo, "w");
                    self.fop("subwf", &a2, "f");
                    self.fop("movf", hi, "w");
                    self.fop("subwfb", &a3, "f");
                    self.label(&skip);
                }
                self.movff(&a0, &b2);
                self.movff(&a1, &b3);
                self.ins("return");
            }
            "div" => {
                if n >= 2 && self.p.speed {
                    // Operands that fit the lower half of the width (the usual case) run the shorter routine, which has
                    // a loop half as long. It leaves the upper bytes of the quotient (already zero in `__A`) alone
                    // and the upper bytes of the remainder are cleared here.
                    let t = if n == 4 { 2 } else { n - 1 };
                    let slow = self.fresh();
                    let a = self.a(t);
                    self.fop("movf", &a, "w");
                    for i in t + 1..n {
                        let a = self.a(i);
                        self.fop("iorwf", &a, "w");
                    }
                    for i in t..n {
                        let b = self.b(i);
                        self.fop("iorwf", &b, "w");
                    }
                    self.br(Cc::Nz, &slow);
                    // A zero divisor stays on the full routine: its quotient is all ones across the whole width.
                    let b0 = self.b(0);
                    self.fop("movf", &b0, "w");
                    for i in 1..t {
                        let b = self.b(i);
                        self.fop("iorwf", &b, "w");
                    }
                    self.br(Cc::Z, &slow);
                    for i in t..n {
                        let c = self.c(i);
                        self.fo("clrf", &c);
                    }
                    self.helpers.insert(format!("div{t}"));
                    self.br(Cc::Always, &format!("__div{t}"));
                    self.label(&slow);
                }
                for i in 0..n {
                    let c = self.c(i);
                    self.fo("clrf", &c);
                }
                let d0 = self.d(0);
                self.ins(format!("movlw {}", 8 * n));
                self.fo("movwf", &d0);
                // The remainder starts at zero, so before shift k it is at most the top k - 1 bits of the dividend and
                // the shift never carries out of its top byte: no test of that carry is needed.
                let (lp, setq, next) = (self.fresh(), self.fresh(), self.fresh());
                self.label(&lp);
                self.ins("bcf STATUS, 0, c");
                for i in 0..n {
                    let a = self.a(i);
                    self.fop("rlcf", &a, "f");
                }
                for i in 0..n {
                    let c = self.c(i);
                    self.fop("rlcf", &c, "f");
                }
                self.sub_cb(n);
                self.br(Cc::C, &setq);
                for i in 0..n {
                    let (b, c) = (self.b(i), self.c(i));
                    self.fop("movf", &b, "w");
                    self.fop(if i == 0 { "addwf" } else { "addwfc" }, &c, "f");
                }
                self.br(Cc::Always, &next);
                self.label(&setq);
                let a0 = self.a(0);
                self.fbit("bsf", &a0, 0);
                self.label(&next);
                self.fop("decfsz", &d0, "f");
                self.br(Cc::Always, &lp);
                self.ins("return");
            }
            "divk" => {
                // `__A` (n bytes) / the byte in `__B0`, quotient in `__A`, remainder in `__C0` (`__C1..` zero). One bit per
                // step: shift the dividend into the remainder, whose carry-out (a ninth bit) or comparison with the
                // divisor decides the quotient bit. The remainder is below the divisor, so it always fits a byte.
                for i in 0..n {
                    let c = self.c(i);
                    self.fo("clrf", &c);
                }
                let d0 = self.d(0);
                self.ins(format!("movlw {}", 8 * n));
                self.fo("movwf", &d0);
                let (lp, sub, next) = (self.fresh(), self.fresh(), self.fresh());
                self.label(&lp);
                self.ins("bcf STATUS, 0, c");
                for i in 0..n {
                    let a = self.a(i);
                    self.fop("rlcf", &a, "f");
                }
                let (c0, b0, a0) = (self.c(0), self.b(0), self.a(0));
                self.fop("rlcf", &c0, "f");
                self.br(Cc::C, &sub);
                self.fop("movf", &b0, "w");
                self.fop("subwf", &c0, "w");
                self.br(Cc::Nc, &next);
                self.label(&sub);
                self.fop("movf", &b0, "w");
                self.fop("subwf", &c0, "f");
                self.fbit("bsf", &a0, 0);
                self.label(&next);
                self.fop("decfsz", &d0, "f");
                self.br(Cc::Always, &lp);
                self.ins("return");
            }
            "sdiv" => {
                // Signs: D1 bit 0 = dividend negative, bit 1 = divisor negative.
                let d1 = self.d(1);
                self.fo("clrf", &d1);
                let (pa, pb) = (self.fresh(), self.fresh());
                let top = self.a(n - 1);
                self.fbit("btfss", &top, 7);
                self.br(Cc::Always, &pa);
                self.fbit("bsf", &d1, 0);
                self.neg_reg(0, n);
                self.label(&pa);
                let topb = self.b(n - 1);
                self.fbit("btfss", &topb, 7);
                self.br(Cc::Always, &pb);
                self.fbit("bsf", &d1, 1);
                self.neg_reg(1, n);
                self.label(&pb);
                self.call_helper(format!("div{n}"));
                let rd = self.fresh();
                // quotient negative when exactly one operand was: bit 0 xor bit 1 of `__D1`. A nonzero divisor gives a
                // magnitude of at most 2^(8n-1), so the top bit is set only by a zero divisor (all ones, which must stay
                // -1) or by exactly 2^(8n-1), which negates to itself: either way the negation is skipped.
                self.fop("rrncf", &d1, "w");
                self.fop("xorwf", &d1, "w");
                let qtop = self.a(n - 1);
                self.fbit("btfsc", &qtop, 7);
                self.ins("bcf WREG, 0, c");
                self.ins("btfss WREG, 0, c");
                self.br(Cc::Always, &rd);
                self.neg_reg(0, n);
                self.label(&rd);
                // remainder takes the dividend's sign
                let end = self.fresh();
                self.fbit("btfss", &d1, 0);
                self.br(Cc::Always, &end);
                self.neg_reg(2, n);
                self.label(&end);
                self.ins("return");
            }
            "shl" | "shr" | "sar" => {
                let d1 = self.d(1);
                let (lp, done) = (self.fresh(), self.fresh());
                // A count of 8 or more moves whole bytes first, so at most seven passes are left.
                if n >= 2 && self.tgt.opt {
                    let (bytes, bits) = (self.fresh(), self.fresh());
                    self.label(&bytes);
                    self.ins("movlw 8");
                    self.fop("subwf", &d1, "w");
                    self.br(Cc::Nc, &bits);
                    self.fo("movwf", &d1);
                    match kind {
                        "shl" => {
                            for i in (1..n).rev() {
                                let (d, s) = (self.a(i), self.a(i - 1));
                                self.movff(&d, &s);
                            }
                            let low = self.a(0);
                            self.fo("clrf", &low);
                        }
                        _ => {
                            for i in 0..n - 1 {
                                let (d, s) = (self.a(i), self.a(i + 1));
                                self.movff(&d, &s);
                            }
                            let top = self.a(n - 1);
                            if kind == "shr" {
                                self.fo("clrf", &top);
                            } else {
                                // All ones or all zeros, from the sign the top byte still has.
                                self.ins("movlw 0");
                                self.fbit("btfsc", &top, 7);
                                self.ins("movlw 0xFF");
                                self.fo("movwf", &top);
                            }
                        }
                    }
                    // Two bytes have one to give.
                    if n > 2 {
                        self.br(Cc::Always, &bytes);
                    }
                    self.label(&bits);
                }
                self.fop("movf", &d1, "f");
                self.br(Cc::Z, &done);
                self.label(&lp);
                match kind {
                    "shl" => {
                        self.ins("bcf STATUS, 0, c");
                        for i in 0..n {
                            let a = self.a(i);
                            self.fop("rlcf", &a, "f");
                        }
                    }
                    "shr" => {
                        self.ins("bcf STATUS, 0, c");
                        for i in (0..n).rev() {
                            let a = self.a(i);
                            self.fop("rrcf", &a, "f");
                        }
                    }
                    _ => {
                        let top = self.a(n - 1);
                        self.fop("movf", &top, "w");
                        self.ins("rlcf WREG, w, c");
                        for i in (0..n).rev() {
                            let a = self.a(i);
                            self.fop("rrcf", &a, "f");
                        }
                    }
                }
                self.fop("decfsz", &d1, "f");
                self.br(Cc::Always, &lp);
                self.label(&done);
                self.ins("return");
            }
            // String helpers. FSR0 is the destination (or the left string), FSR1 a RAM source,
            // TBLPTR a source in program memory, `__D0` the room left in the destination.
            "strr" | "strf" => {
                let (lp, done) = (self.fresh(), self.fresh());
                let d0 = self.d(0);
                self.label(&lp);
                self.fop("movf", &d0, "f");
                self.br(Cc::Z, &done);
                if kind == "strr" {
                    self.ins("movf POSTINC1, w, c");
                } else {
                    self.ins("tblrd*+");
                    self.ins("movf TABLAT, w, c");
                }
                self.br(Cc::Z, &done);
                self.ins("movwf POSTINC0, c");
                self.fop("decf", &d0, "f");
                self.br(Cc::Always, &lp);
                self.label(&done);
                self.ins("clrf INDF0, c");
                self.ins("return");
            }
            "strc" => {
                let done = self.fresh();
                let d0 = self.d(0);
                self.ins("iorlw 0");
                self.br(Cc::Z, &done);
                self.fop("movf", &d0, "f");
                self.br(Cc::Z, &done);
                self.ins("movwf POSTINC0, c");
                self.fop("decf", &d0, "f");
                self.label(&done);
                self.ins("clrf INDF0, c");
                self.ins("return");
            }
            "stre" => {
                let (lp, done) = (self.fresh(), self.fresh());
                let d0 = self.d(0);
                self.label(&lp);
                self.ins("movf INDF0, f, c");
                self.br(Cc::Z, &done);
                self.fop("movf", &d0, "f");
                self.br(Cc::Z, &done);
                self.ins("movf POSTINC0, w, c");
                self.fop("decf", &d0, "f");
                self.br(Cc::Always, &lp);
                self.label(&done);
                self.ins("return");
            }
            "strqr" | "strqf" => {
                let (lp, ne) = (self.fresh(), self.fresh());
                let d0 = self.d(0);
                self.label(&lp);
                if kind == "strqr" {
                    self.ins("movf POSTINC1, w, c");
                } else {
                    self.ins("tblrd*+");
                    self.ins("movf TABLAT, w, c");
                }
                self.fo("movwf", &d0);
                self.ins("movf POSTINC0, w, c");
                self.fop("xorwf", &d0, "w");
                self.br(Cc::Nz, &ne);
                self.fop("movf", &d0, "f");
                self.br(Cc::Nz, &lp);
                self.ins("retlw 1");
                self.label(&ne);
                self.ins("retlw 0");
            }
            _ => self.err(format!("unknown helper {name}")),
        }
    }

    /// `C -= B` over `n` bytes (borrow ends in the carry flag).
    fn sub_cb(&mut self, n: u32) {
        for i in 0..n {
            let (b, c) = (self.b(i), self.c(i));
            self.fop("movf", &b, "w");
            self.fop(if i == 0 { "subwf" } else { "subwfb" }, &c, "f");
        }
    }

    /// Negates scratch register `r` in place.
    fn neg_reg(&mut self, r: usize, n: u32) {
        for i in (1..n).rev() {
            let m = self.scr(r, i);
            self.fop("comf", &m, "f");
        }
        let m0 = self.scr(r, 0);
        self.fo("negf", &m0);
        self.ins("movlw 0");
        for i in 1..n {
            let m = self.scr(r, i);
            self.fop("addwfc", &m, "f");
        }
    }
}

fn sign_ext(v: u32, w: u8) -> i64 {
    if w >= 32 {
        v as i32 as i64
    } else if v & (1 << (w - 1)) != 0 {
        (v | !mask(w)) as i32 as i64
    } else {
        v as i64
    }
}

// ---- driver -----------------------------------------------------------------------------

/// Levels of the hardware return stack of a device description that does not give them (the Q10's).
pub const HW_STACK_LEVELS: u32 = 31;

/// Whether the program has raw assembly anywhere: in the main program or any routine.
pub(crate) fn has_any_asm(p: &Program) -> bool {
    let mut lines = Vec::new();
    crate::opt::collect_asm(&p.main.body, &mut lines);
    for f in &p.funcs {
        crate::opt::collect_asm(&f.body, &mut lines);
    }
    !lines.is_empty()
}

/// An error when raw assembly in recursive routine `f` returns by itself: the return address is on the software stack
/// (`Gen::swret_entry`), so only `Return`, which goes through the routine's exit, may leave it.
pub(crate) fn asm_return_in_recursive(p: &Program, f: FuncId) -> Option<String> {
    let mut lines = Vec::new();
    crate::opt::collect_asm(&p.funcs[f].body, &mut lines);
    let returns = lines.iter().any(|l| {
        let code = l.split(';').next().unwrap_or("");
        let code = code.rsplit_once(':').map_or(code, |x| x.1);
        matches!(code.split_whitespace().next().map(str::to_ascii_lowercase).as_deref(), Some("return" | "retlw" | "retfie"))
    });
    returns.then(|| format!("raw assembly in the recursive routine `{}` returns by itself; its return address is on the software stack, so leave it with Return", p.funcs[f].name))
}

/// Levels of recursion the software stack holds when a build that links C does not size it (`Target::soft_stack`).
pub const SOFT_LEVELS: u32 = 32;

/// Moves the software stack (the last object) to the largest block of general-purpose RAM outside the Access Bank
/// that no other object uses, when that is larger than its place: a recursion is then bounded by the RAM the program
/// leaves free. FSR2 addresses data memory linearly, so the block may span banks; it stays within one RAM range.
fn grow_soft_stack(layout: &mut Layout, objs: &mut [Obj], tgt: &Target, reserved: &[(u32, u32)]) {
    let k = objs.len() - 1;
    let mut used: Vec<(u32, u32)> =
        (0..k).filter_map(|i| layout.addr[i].filter(|_| layout.size[i] > 0).map(|a| (a, a + layout.size[i]))).collect();
    used.extend_from_slice(reserved);
    used.sort();
    let mut best = (0u32, 0u32);
    for &(lo, hi) in &tgt.ram {
        let mut at = lo;
        for &(a, e) in used.iter().filter(|&&(a, e)| e > lo && a < hi) {
            if a > at && a - at > best.1 - best.0 {
                best = (at, a);
            }
            at = at.max(e);
        }
        if hi > at && hi - at > best.1 - best.0 {
            best = (at, hi);
        }
    }
    if best.1 - best.0 > layout.size[k] {
        layout.addr[k] = Some(best.0);
        layout.size[k] = best.1 - best.0;
        objs[k].bytes = best.1 - best.0;
    }
}

/// The most hardware-stack levels the program can use at once: the deepest chain of calls from
/// the main program (helpers included), plus one level for each interrupt priority that can be
/// taken on top of it, plus that handler's own deepest chain. A `call`/`rcall` in a raw `Asm`
/// block to a label the compiler does not know counts as one level with nothing below it.
fn stack_depth(g: &Gen, items: &[Item]) -> u32 {
    fn raw_target(line: &str) -> Option<String> {
        let t = line.split(';').next().unwrap_or("").trim();
        let t = t.rsplit_once(':').map_or(t, |x| x.1).trim();
        let mut w = t.split_whitespace();
        let m = w.next()?.to_ascii_lowercase();
        if m != "call" && m != "rcall" {
            return None;
        }
        Some(w.next()?.trim_end_matches(',').to_string())
    }
    fn callees(items: &[Item], s: usize, e: usize) -> Vec<String> {
        let mut v = Vec::new();
        // A call to a label inside the routine is a `GoSub`; `gosub_levels` counts those.
        let inside = |t: &str| items[s + 1..e].iter().any(|b| matches!(b, Item::Label(l) if l == t));
        for it in &items[s..e] {
            match it {
                Item::Call(t) if inside(t) => {}
                Item::Call(t) => v.push(t.clone()),
                Item::Raw(t) => v.extend(t.lines().filter_map(raw_target)),
                _ => {}
            }
        }
        v
    }
    let mut bodies: HashMap<String, (usize, usize)> = HashMap::default();
    for (f, s, e) in &g.ranges {
        if !g.p.isrs.iter().any(|x| x.0 == *f) {
            bodies.insert(g.p.funcs[*f].asm.clone(), (*s, *e));
        }
    }
    for (h, s, e) in &g.hranges {
        bodies.insert(h.clone(), (*s, *e));
    }
    /// Levels a routine's own `GoSub`s add: one for each distinct label inside the routine that a call names
    /// (a subroutine can be inside another, so the chain through them is at most that long).
    fn gosub_levels(items: &[Item], s: usize, e: usize, bodies: &HashMap<String, (usize, usize)>) -> u32 {
        let mut inside: Vec<&str> = Vec::new();
        for it in &items[s + 1..e] {
            if let Item::Label(l) = it {
                inside.push(l);
            }
        }
        let mut hit: Vec<&str> = Vec::new();
        for it in &items[s..e] {
            if let Item::Call(t) = it
                && !bodies.contains_key(t)
                && inside.contains(&t.as_str())
                && !hit.contains(&t.as_str())
            {
                hit.push(t);
            }
        }
        hit.len() as u32
    }
    fn depth(
        name: &str,
        items: &[Item],
        bodies: &HashMap<String, (usize, usize)>,
        memo: &mut HashMap<String, u32>,
        active: &mut Vec<String>,
    ) -> u32 {
        if let Some(&d) = memo.get(name) {
            return d;
        }
        let Some(&(s, e)) = bodies.get(name) else { return 0 };
        if active.iter().any(|a| a == name) {
            return 0;
        }
        active.push(name.to_string());
        let d = callees(items, s, e).iter().map(|c| 1 + depth(c, items, bodies, memo, active)).max().unwrap_or(0)
            + gosub_levels(items, s, e, bodies);
        active.pop();
        memo.insert(name.to_string(), d);
        d
    }
    let mut memo = HashMap::default();
    let pos = |l: &str| items.iter().position(|i| matches!(i, Item::Label(x) if x == l));
    let main = match (pos("__reset"), pos("__halt")) {
        (Some(s), Some(e)) if s < e => {
            callees(items, s, e).iter().map(|c| 1 + depth(c, items, &bodies, &mut memo, &mut Vec::new())).max().unwrap_or(0)
                + gosub_levels(items, s, e, &bodies)
        }
        _ => 0,
    };
    // One entry level per priority (a high handler can interrupt a low one, which can interrupt
    // the main program); the deepest handler at a priority is the one to count.
    let mut high = None;
    let mut low = None;
    for (f, s, e) in &g.ranges {
        if let Some(&(_, level)) = g.p.isrs.iter().find(|x| x.0 == *f) {
            let d = 1
                + callees(items, *s, *e).iter().map(|c| 1 + depth(c, items, &bodies, &mut memo, &mut Vec::new())).max().unwrap_or(0)
                + gosub_levels(items, *s, *e, &bodies);
            let slot = if level == Level::Low { &mut low } else { &mut high };
            *slot = Some(slot.map_or(d, |x: u32| x.max(d)));
        }
    }
    main + high.unwrap_or(0) + low.unwrap_or(0)
}

/// The data RAM ranges (start, end exclusive) the program places its own objects in. A build that
/// calls C hands them to the linker as reserved so that C data goes elsewhere.
pub fn ram_ranges(objs: &[Obj], layout: &Layout) -> Vec<(u32, u32)> {
    let mut r: Vec<(u32, u32)> = objs
        .iter()
        .enumerate()
        .filter_map(|(i, o)| layout.addr.get(i).copied().flatten().filter(|_| o.bytes > 0).map(|a| (a, a + o.bytes)))
        .collect();
    r.sort();
    let mut out: Vec<(u32, u32)> = Vec::new();
    for (s, e) in r {
        match out.last_mut() {
            Some(l) if s <= l.1 => l.1 = l.1.max(e),
            _ => out.push((s, e)),
        }
    }
    out
}

pub struct Generated {
    pub out: Output,
    /// Most hardware-stack levels the program can use at once (see `stack_depth`).
    pub stack_levels: u32,
    pub objs: Vec<Obj>,
    pub layout: Layout,
    pub errors: Vec<(Span, String)>,
    /// Variables and routine ranges for the debugger.
    pub debug: crate::dwarf::DebugInfo,
}

/// Count occupied physical RAM bytes, including overlapping routine frames only once.
pub(crate) fn occupied_ram(g: &Generated, pic16: bool) -> usize {
    let mut bytes = HashSet::default();
    for (i, o) in g.objs.iter().enumerate() {
        if let Some(a) = g.layout.addr[i] {
            for off in 0..o.bytes {
                bytes.insert(if pic16 { crate::codegen16::layout::phys_off(a, off) } else { a + off });
            }
        }
    }
    bytes.len()
}

/// Runs one generation pass over the whole program.
fn run_pass<'p>(p: &'p Program, tgt: &'p Target, layout: Option<&'p Layout>, facts: Option<&'p Facts>) -> (Gen<'p>, Vec<Item>) {
    // Safety: the generator borrows `p`, `tgt` and `layout` for the same lifetime.
    let mut g = Gen::new(p, tgt, layout, facts);
    if p.powerup {
        g.items.push(Item::Keep(true));
        g.ins("goto powerup");
        g.label("start");
        g.items.push(Item::Keep(false));
    }
    // Vectors. Reset jumps over them; with one handler (IPEN = 0) it sits right at 0x08, with two
    // priorities each vector jumps to its handler, and an unserved vector spins.
    //
    // With the vectored interrupt controller (MVECEN = 0) the word at each vector must be a `goto`
    // `[DS40002214G p.114]`: a handler written straight at 0008h is entered with the return address
    // pushed twice, so it runs twice (seen in the MPLAB X simulator), as Microchip's own compiler
    // places a `goto` there as well.
    if !p.ivt.is_empty() {
        // Vector tables: a word per source holding its handler's address / 4. A handler's address need not be a multiple
        // of four, so each is entered through a two-word `goto` of its own, in a row after the last table that starts on one.
        // A source without a handler keeps the erased word, which points outside the program memory: the part resets
        // `[DS40002214G 11.3.4 p.115]`.
        g.items.push(Item::Br(Cc::Always, "__reset".into()));
        let end = p.ivt.iter().map(|t| t.base + 2 * t.entries.len() as u32).max().unwrap_or(0);
        let stubs = end.div_ceil(4) * 4;
        for t in &p.ivt {
            g.items.push(Item::Org(t.base / 2));
            let words = t.entries.iter().map(|e| e.map_or(0xFFFF, |k| ((stubs + 4 * k as u32) >> 2) as u16));
            g.items.push(Item::Data(words.flat_map(u16::to_le_bytes).collect()));
        }
        g.items.push(Item::Org(stubs / 2));
        for (k, &(f, _)) in p.isrs.iter().enumerate() {
            g.items.push(Item::Label(format!("__vstub{k}")));
            g.items.push(Item::Ins(Ins::new(format!("goto {}", p.funcs[f].asm))));
        }
        for j in 0..p.isrs.len() {
            g.gen_isr(j);
        }
        g.bsr = Some(0);
    } else if !p.isrs.is_empty() {
        let vic = g.tgt.hw_context;
        let jump = |label: &str| if vic { Item::Ins(Ins::new(format!("goto {label}"))) } else { Item::Br(Cc::Always, label.into()) };
        g.items.push(Item::Br(Cc::Always, "__reset".into()));
        let hi = p.isrs.iter().position(|x| x.1 != Level::Low);
        let lo = p.isrs.iter().position(|x| x.1 == Level::Low);
        if p.isrs.iter().any(|x| x.1 != Level::Single) {
            for (vec, at, label, h) in [("__v_hi", 4, "__ISR_H", hi), ("__v_lo", 12, "__ISR_L", lo)] {
                g.items.push(Item::Org(at));
                g.items.push(Item::Label(vec.into()));
                match h {
                    Some(_) => g.items.push(jump(label)),
                    None => g.items.push(jump(vec)),
                }
            }
            for j in [hi, lo].into_iter().flatten() {
                g.gen_isr(j);
            }
        } else if let Some(j) = hi {
            g.items.push(Item::Org(4));
            if vic {
                g.items.push(jump("__ISR_H"));
            }
            g.gen_isr(j);
        }
        g.bsr = Some(0);
    }
    // Start-up.
    g.cur = p.funcs.len();
    g.cur_asm = p.main.asm.clone();
    g.temp_cur = 0;
    g.depth = 0;
    g.items.push(Item::Label("__reset".into()));
    g.runtime_marker();
    match g.startup() {
        // the stores the start-up code has made as a copy from program memory are left out of the body
        Some((skip, keep)) => {
            g.block(&keep);
            g.block(&p.main.body[skip..]);
        }
        None => g.block(&p.main.body),
    }
    let halt = "__halt".to_string();
    g.label(&halt);
    g.br(Cc::Always, &halt);
    // Reachable routines, in call order.
    let mut done: BTreeSet<FuncId> = BTreeSet::new();
    let mut order = Vec::new();
    loop {
        let next = g.called.iter().find(|f| !done.contains(f)).copied();
        let Some(f) = next else { break };
        done.insert(f);
        order.push(f);
        let func = &p.funcs[f];
        g.cur = f;
        g.cur_asm = func.asm.clone();
        g.temp_cur = 0;
        g.depth = 0;
        g.bsr = None;
        g.items.push(Item::Comment(format!("Sub/Function {}", func.name)));
        let start = g.items.len();
        g.label(&func.asm);
        g.line_marker(func.span);
        if g.warg.contains(&f) {
            let m = g.mem_obj(func.params[0], p.vars[func.params[0]].asm.clone());
            // The marker names the parameter, so a pass can tell its store from any other `movwf` that ends up next to it.
            g.items.push(Item::Comment(format!("warg {}", p.vars[func.params[0]].asm)));
            g.fo("movwf", &m);
        }
        g.soft_cur = 0;
        g.soft_peak = 0;
        let swret = g.reach[f].contains(&f);
        if swret && let Some(e) = asm_return_in_recursive(p, f) {
            g.span = func.span;
            g.err(e);
        }
        let check = if swret { Some(g.swret_entry()) } else { None };
        match (func.reg, func.name.as_str()) {
            (true, "__fadd") => g.emit_fadd(),
            (true, "__fmul") => g.emit_fmul(),
            (true, "__fmulerr") => g.emit_fmulerr(),
            (true, "__fdiv") => g.emit_fdiv(),
            _ => g.block(&func.body),
        }
        if let Some(at) = check {
            g.swret_exit(at);
        }
        g.ranges.push((f, start, g.items.len()));
    }
    // Helpers (which may call others).
    let mut emitted: BTreeSet<String> = BTreeSet::new();
    loop {
        let next = g.helpers.iter().find(|h| !emitted.contains(*h)).cloned();
        let Some(h) = next else { break };
        emitted.insert(h.clone());
        g.items.push(Item::Comment(format!("helper {h}")));
        g.runtime_marker();
        let start = g.items.len();
        g.emit_helper(&h);
        g.hranges.push((format!("__{h}"), start, g.items.len()));
    }
    // String literals follow the code, each Null-terminated and padded to a whole word.
    g.runtime_marker();
    let lits = g.lits.clone();
    for (n, lit) in lits.iter().enumerate() {
        let mut bytes = lit.clone();
        bytes.push(0);
        if bytes.len() % 2 == 1 {
            bytes.push(0);
        }
        g.items.push(Item::Label(format!("__STR{n}")));
        g.items.push(Item::Data(bytes));
    }
    // The initial values the start-up code copies, padded the same way.
    if !g.init_table.is_empty() {
        let mut bytes = std::mem::take(&mut g.init_table);
        if bytes.len() % 2 == 1 {
            bytes.push(0);
        }
        g.items.push(Item::Label(INIT_TABLE.into()));
        g.items.push(Item::Data(bytes));
    }
    // Constant tables, padded to a whole word (a view of a merged table is in that table).
    // a table without bytes is a declaration nothing defines and nothing reads
    for f in p.flash.iter().filter(|f| f.alias.is_none() && !f.bytes.is_empty()) {
        let mut bytes = f.bytes.clone();
        if bytes.len() % 2 == 1 {
            bytes.push(0);
        }
        g.items.push(Item::Label(f.asm.clone()));
        g.items.push(Item::Data(bytes));
    }
    let items = std::mem::take(&mut g.items);
    (g, items)
}

/// The value of a constant or of the address of a variable, `at` giving the address a variable is reached by.
pub(crate) fn placed_value(e: &Ex, at: &dyn Fn(VarId) -> Option<u32>) -> Option<u32> {
    match &e.k {
        ExK::Const(c) => Some(*c),
        ExK::Addr(p) if p.idx.is_none() && p.bit.is_none() && p.dbit.is_none() => match p.base {
            Base::Var(v) => Some((at(v)? + p.off) & 0xFFFF),
            _ => None,
        },
        ExK::Conv(x) if !x.signed && e.w >= x.w => placed_value(x, at),
        ExK::Bin(BinKind::Or, a, b) => Some(placed_value(a, at)? | placed_value(b, at)?),
        _ => None,
    }
}

/// The stores at the start of the program that stay behind the copies of the start-up images (`data_images`): the bytes they
/// write. A constant that goes to one of them later (another member of the same union, C99 6.7.8p19) must not be moved in
/// front of the store it replaces.
#[derive(Default)]
pub(crate) struct KeptStores(Vec<(u32, u32)>);

impl KeptStores {
    /// Notes a store to `pl`; false when it is not known which bytes it writes.
    pub(crate) fn keep(&mut self, pl: &Place, layout: &Layout) -> bool {
        let (Base::Var(v), None, None, None, Ty::Int(w, _)) = (&pl.base, &pl.bit, &pl.idx, &pl.dbit, &pl.ty) else { return false };
        let Some(a) = layout.addr[*v] else { return false };
        self.0.push((a + pl.off, a + pl.off + u32::from(*w).div_ceil(8)));
        true
    }

    /// Whether one of the stores writes any of the `n` bytes at `a`.
    pub(crate) fn hit(&self, a: u32, n: u32) -> bool {
        self.0.iter().any(|&(lo, hi)| lo < a + n && a < hi)
    }
}

/// The address of something in program memory, widened or not.
pub(crate) fn flash_address(e: &Ex) -> bool {
    match &e.k {
        ExK::FlashAddr(..) => true,
        ExK::Conv(x) => flash_address(x),
        _ => false,
    }
}

/// The label of the table of initial values.
const INIT_TABLE: &str = "__IVALS";

/// What the start-up code copies from program memory (`Gen::data_images`).
#[derive(Default)]
struct Images {
    /// Address and bytes of each run.
    runs: Vec<(u32, Vec<u8>)>,
    /// The variables whose initial value is in one.
    vars: BTreeSet<VarId>,
    /// Statements of the program body the start-up code replaces, and the ones among them that stay.
    skip: usize,
    keep: Vec<S>,
}

impl<'p> Gen<'p> {
    /// Zeroing of variables and initial values, then the body. Returns, when the start-up code has taken over the first
    /// statements of the program body (constant stores to globals, written as a copy from program memory), how many
    /// statements to skip and the ones among them still to be generated.
    fn startup(&mut self) -> Option<(usize, Vec<S>)> {
        // The table the controller reads is the one at `IVTBASE`, which a reset leaves at 8 `[DS40002214G 11.13.3 p.129]`:
        // the lowest table of the program is made the active one, before anything can be enabled.
        if let Some(base) = self.p.ivt.first().map(|t| t.base).filter(|&b| b != 8) {
            for (k, name) in ["IVTBASEL", "IVTBASEH", "IVTBASEU"].into_iter().enumerate() {
                let Some(&addr) = self.tgt.sfr.get(name) else {
                    self.err(format!("the device has no register {name}"));
                    continue;
                };
                let m = Mem { sym: name.to_string(), addr: Some(addr), obj: None, reg: true };
                self.ins(format!("movlw 0x{:02X}", (base >> (8 * k)) & 0xFF));
                self.fo("movwf", &m);
            }
        }
        // Priority levels are switched on before anything can be enabled (IPEN: INTCON bit 5, RCON bit 7 on the K22).
        if self.p.isrs.iter().any(|x| x.1 != Level::Single) {
            match self.tgt.ipen.clone() {
                Some((reg, bit)) => {
                    let m = self.sfr_mem(&reg);
                    self.fbit("bsf", &m, bit);
                }
                None => {
                    let m = self.intcon();
                    self.fbit("bsf", &m, 5);
                }
            }
        }
        let layout = self.layout?;
        // The software stack for recursive calls.
        if layout.size[self.obj_swstk()] > 0 {
            // FSR2 points at the last byte pushed.
            self.ins("lfsr 2, __SWSTK - 1");
        }
        // Zero ranges: all allocated user variables, merged.
        let mut ranges: Vec<(u32, u32)> = Vec::new();
        for (i, v) in self.p.vars.iter().enumerate() {
            // A routine's own variables share overlaid storage and are cleared on entry instead.
            if v.owner.is_none()
                && !v.persistent
                && let Some(a) = layout.addr[i]
            {
                ranges.push((a, a + v.bytes));
            }
        }
        ranges.sort();
        let mut merged: Vec<(u32, u32)> = Vec::new();
        for r in ranges {
            match merged.last_mut() {
                Some(l) if l.1 == r.0 => l.1 = r.1,
                _ => merged.push(r),
            }
        }
        // Variables that are about to be given a value need no clearing.
        let inits: Vec<(usize, u32)> = self
            .p
            .vars
            .iter()
            .enumerate()
            .filter(|(i, v)| v.init.is_some() && layout.addr[*i].is_some() && v.kind == VarKind::Global)
            .map(|(i, v)| (i, v.init.unwrap()))
            .collect();
        let mut covered: BTreeSet<u32> = BTreeSet::new();
        for (i, _) in &inits {
            let a = layout.addr[*i].unwrap();
            for b in 0..self.p.vars[*i].bytes {
                covered.insert(a + b);
            }
        }
        // Two spans with only this program's own storage between them (overlaid locals, scratch,
        // temporaries: all free to hold zero at reset) are cleared as one when that is no longer.
        let mut own: Vec<(u32, u32)> =
            layout.addr.iter().zip(&layout.size).filter_map(|(a, &n)| a.filter(|_| n > 0).map(|a| (a, a + n))).collect();
        // `__persistent` objects keep what they hold: no span may run over one
        let kept: Vec<(u32, u32)> =
            self.p.vars.iter().zip(&layout.addr).filter_map(|(v, a)| a.filter(|_| v.persistent).map(|a| (a, a + v.bytes))).collect();
        own.retain(|r| !kept.contains(r));
        own.sort();
        let mut joined: Vec<(u32, u32)> = Vec::new();
        for (s, e) in own {
            match joined.last_mut() {
                Some(l) if s <= l.1 => l.1 = l.1.max(e),
                _ => joined.push((s, e)),
            }
        }
        let own = joined;
        // Words of `zero_range`: one `clrf` a byte, `lfsr` and one counted loop, or `lfsr` and the loop to an end address.
        let cost = |len: u32| {
            if len <= 4 {
                len
            } else if len <= 255 {
                6
            } else {
                9
            }
        };
        // The blocks of data RAM: the Access Bank's RAM half and the banked RAM, joined where they touch.
        let mut blocks: Vec<(u32, u32)> = vec![self.tgt.access];
        for &(s, e) in &self.tgt.ram {
            match blocks.last_mut() {
                Some(l) if l.1 == s => l.1 = e,
                _ => blocks.push((s, e)),
            }
        }
        // the bytes of objects placed with `__at` are the program's to keep: a block stops at them
        for &(rs, re) in self.p.reserved.iter().chain(&kept) {
            blocks = blocks.into_iter().flat_map(|(s, e)| [(s, e.min(rs)), (s.max(re), e)]).filter(|(s, e)| s < e).collect();
        }
        // Runs `i..=j` of `all` may be cleared as one span when the bytes between them are this program's own storage,
        // or bytes nobody owns (this program is the whole image) and the span stays inside one
        // block of data RAM: they hold nothing, so they may be zeroed as well.
        let joinable = |lo: u32, hi: u32| own.iter().any(|&(s, e)| s <= lo && hi <= e) || blocks.iter().any(|&(s, e)| s <= lo && hi <= e);
        let images = self.data_images(layout, &inits, &joinable);
        for (lo, bytes) in &images.runs {
            covered.extend(*lo..*lo + bytes.len() as u32);
        }
        let mut all: Vec<(u32, u32)> = Vec::new();
        for (s, e) in merged {
            let mut run: Option<u32> = None;
            for a in s..=e {
                let need = a < e && !covered.contains(&a);
                match (need, run) {
                    (true, None) => run = Some(a),
                    (false, Some(r)) => {
                        all.push((r, a));
                        run = None;
                    }
                    _ => {}
                }
            }
        }
        // The cheapest split into spans (a few `clrf` before a loop are often cheaper folded into it, which a
        // left-to-right merge of neighbours does not see): best[j] is the cost of clearing the first j runs.
        let n = all.len();
        let mut best: Vec<(u32, usize)> = vec![(0, 0); n + 1];
        for j in 1..=n {
            best[j] = (u32::MAX, j - 1);
            for i in (0..j).rev() {
                if i < j - 1 && !joinable(all[i].0, all[j - 1].1) {
                    break;
                }
                let c = best[i].0.saturating_add(cost(all[j - 1].1 - all[i].0));
                if c < best[j].0 {
                    best[j] = (c, i);
                }
            }
        }
        let mut spans: Vec<(u32, u32)> = Vec::new();
        let mut j = n;
        while j > 0 {
            let i = best[j].1;
            spans.push((all[i].0, all[j - 1].1));
            j = i;
        }
        spans.reverse();
        for (a, b) in spans {
            self.zero_range(a, b - a);
        }
        for (i, v) in inits {
            if images.vars.contains(&i) {
                continue;
            }
            let m = self.mem_obj(i, self.p.vars[i].asm.clone());
            let n = self.p.vars[i].bytes;
            self.store_src(&m, n, &Src::Imm(v));
        }
        // The images follow each other in one table, so TBLPTR is loaded once and runs on from each to the next.
        if !images.runs.is_empty() {
            self.point_table(INIT_TABLE);
        }
        for (lo, bytes) in images.runs {
            self.copy_image(lo, bytes.len());
            self.init_table.extend(bytes);
        }
        if images.skip == 0 { None } else { Some((images.skip, images.keep)) }
    }

    /// The initial values of single variables (`inits`), and those of arrays and structures, which are stores of constants
    /// that open the program body, one for each non-zero byte: two words a byte, or one where W already holds the value or
    /// for 0 and 0xFF. Where it is shorter they are copied from a table in program memory instead, half a word a byte. The
    /// bytes from the first to the last stored one of an object are in its image, as zeros where nothing is stored, and
    /// objects that lie near each other share one, with zeros in the gap where `joinable` allows it.
    fn data_images(&self, layout: &Layout, inits: &[(usize, u32)], joinable: &dyn Fn(u32, u32) -> bool) -> Images {
        let body = &self.p.main.body;
        // per object: its bytes by address (a later store wins) and the statements that wrote them
        let mut objs: BTreeMap<VarId, (BTreeMap<u32, u8>, Vec<usize>)> = BTreeMap::new();
        for &(i, v) in inits {
            let a = layout.addr[i].unwrap();
            objs.entry(i).or_default().0.extend((0..self.p.vars[i].bytes).map(|k| (a + k, (v >> (8 * k)) as u8)));
        }
        let mut leading = 0;
        let mut kept = KeptStores::default();
        for (n, st) in body.iter().enumerate() {
            if let St::Held(..) = &st.st {
                continue;
            }
            let St::Assign(pl, ex) = &st.st else { break };
            // The address of something in program memory is not known yet: that store stays, after the copies.
            if flash_address(ex) && kept.keep(pl, layout) {
                continue;
            }
            let (Base::Var(v), None, None, None, Ty::Int(w, _), Some(c)) =
                (&pl.base, &pl.bit, &pl.idx, &pl.dbit, &pl.ty, placed_value(ex, &|v| layout.addr[v]))
            else {
                break;
            };
            let var = &self.p.vars[*v];
            let Some(a) = layout.addr[*v] else { break };
            if var.kind != VarKind::Global
                || var.owner.is_some()
                || var.persistent
                || !matches!(*w, 8 | 16 | 24 | 32)
                || pl.off + u32::from(*w) / 8 > var.bytes
            {
                break;
            }
            if kept.hit(a + pl.off, u32::from(*w) / 8) {
                break;
            }
            let e = objs.entry(*v).or_default();
            e.0.extend((0..u32::from(*w) / 8).map(|k| (a + pl.off + k, (c >> (8 * k)) as u8)));
            e.1.push(n);
            leading = n + 1;
        }
        // Each object as (address, bytes, variable), in address order, and the bytes of code its stores take.
        let mut runs: Vec<(u32, Vec<u8>, VarId)> = Vec::new();
        let mut stmts: HashMap<VarId, Vec<usize>> = HashMap::default();
        for (v, (m, st)) in objs {
            let (Some((&lo, _)), Some((&hi, _))) = (m.first_key_value(), m.last_key_value()) else { continue };
            runs.push((lo, (lo..=hi).map(|a| m.get(&a).copied().unwrap_or(0)).collect(), v));
            stmts.insert(v, st);
        }
        runs.sort();
        let mut last = None;
        let direct: Vec<u32> = runs
            .iter()
            .map(|(_, bytes, v)| {
                let mut words = 0;
                for &b in bytes {
                    match b {
                        // a single variable is stored whole; the zeros of an array are left to the clearing
                        0 => words += u32::from(stmts[v].is_empty()),
                        0xFF => words += 1,
                        _ => {
                            words += 1 + u32::from(last != Some(b));
                            last = Some(b);
                        }
                    }
                }
                2 * words
            })
            .collect();
        // Bytes of code and table to copy a run of `len` bytes: `lfsr`, then the count and the loop for each 255.
        let far = ["TABLAT", "POSTINC0"].iter().any(|r| self.tgt.sfr.get(*r).is_some_and(|&a| a >= MOVFF_REACH));
        let image = |len: u32| 4 + (12 + 2 * u32::from(far)) * len.div_ceil(255) + len;
        // The cheapest split into images and stores: best[j] is the cost of the first j objects, and the first object of
        // the image that ends with object j - 1 (None: that object is stored).
        let end = |k: usize| runs[k].0 + runs[k].1.len() as u32;
        let mut best: Vec<(u32, Option<usize>)> = vec![(0, None)];
        for j in 1..=runs.len() {
            let mut b = (best[j - 1].0 + direct[j - 1], None);
            for i in (0..j).rev() {
                let len = end(j - 1) - runs[i].0;
                // Objects that overlap are not joined, nor any with something to keep between them.
                if i + 1 < j && (end(i) > runs[i + 1].0 || !joinable(runs[i].0, end(j - 1))) {
                    break;
                }
                let c = best[i].0 + image(len);
                if c < b.0 {
                    b = (c, Some(i));
                }
            }
            best.push(b);
        }
        // TBLPTR is loaded once, for all the images, and the table may need a byte to fill its last word.
        if best[runs.len()].0 + 12 + 1 >= direct.iter().sum() {
            return Images::default();
        }
        let mut out = Images::default();
        let mut gone: BTreeSet<usize> = BTreeSet::new();
        let mut j = runs.len();
        while j > 0 {
            let Some(i) = best[j].1 else {
                j -= 1;
                continue;
            };
            let lo = runs[i].0;
            let mut bytes = vec![0u8; (end(j - 1) - lo) as usize];
            for (a, b, v) in &runs[i..j] {
                bytes[(a - lo) as usize..][..b.len()].copy_from_slice(b);
                out.vars.insert(*v);
                gone.extend(&stmts[v]);
            }
            out.runs.push((lo, bytes));
            j = i;
        }
        out.runs.reverse();
        if !gone.is_empty() {
            out.skip = leading;
            out.keep = (0..leading).filter(|n| !gone.contains(n)).map(|n| body[n].clone()).collect();
        }
        out
    }

    /// Copies `len` bytes from program memory, where TBLPTR points, to data memory at `addr`.
    fn copy_image(&mut self, addr: u32, len: usize) {
        self.ins(format!("lfsr 0, 0x{addr:03X}"));
        let mut left = len;
        while left > 0 {
            let chunk = left.min(255);
            self.ins(format!("movlw {chunk}"));
            let l = self.fresh();
            self.label(&l);
            self.ins("tblrd*+");
            self.ins("movff TABLAT, POSTINC0");
            self.ins("decfsz WREG, f, c");
            self.br(Cc::Always, &l);
            left -= chunk;
        }
    }

    fn zero_range(&mut self, addr: u32, len: u32) {
        let mem = |a: u32| Mem { sym: format!("0x{a:03X}"), addr: Some(a), obj: None, reg: false };
        if len <= 4 {
            for i in 0..len {
                self.fo("clrf", &mem(addr + i));
            }
            return;
        }
        self.ins(format!("lfsr 0, 0x{addr:03X}"));
        // Past one chunk, a single loop that runs until FSR0 reaches the end is shorter than a chunk loop per 255
        // bytes (7 words after the `lfsr` against 4 a chunk), at one more cycle a byte.
        if len > 255 {
            let end = addr + len;
            let l = self.fresh();
            self.label(&l);
            self.ins("clrf POSTINC0, c");
            self.ins(format!("movlw 0x{:02X}", end & 0xFF));
            self.ins("cpfseq FSR0L, c");
            self.br(Cc::Always, &l);
            self.ins(format!("movlw 0x{:02X}", (end >> 8) & 0xFF));
            self.ins("cpfseq FSR0H, c");
            self.br(Cc::Always, &l);
            return;
        }
        let mut left = len;
        while left > 0 {
            let chunk = left.min(255);
            self.ins(format!("movlw {chunk}"));
            let l = self.fresh();
            self.label(&l);
            self.ins("clrf POSTINC0, c");
            self.ins("decfsz WREG, f, c");
            self.br(Cc::Always, &l);
            left -= chunk;
        }
    }
}

/// The item ranges of the routines `inline_single_calls` may move into their call: not an interrupt handler, not
/// declared `NoInline`.
pub(crate) fn inlinable_ranges(p: &Program, isr_mask: &[bool], ranges: &[(FuncId, usize, usize)]) -> Vec<(String, usize, usize)> {
    ranges.iter().filter(|(f, _, _)| !isr_mask[*f] && !p.funcs[*f].no_inline).map(|(f, s, e)| (p.funcs[*f].asm.clone(), *s, *e)).collect()
}

/// The routine labels (by number, see `inline_single_calls`) one item names: the one it calls, and the ones it names
/// otherwise (a branch to it, or a token of an instruction or `Asm` line). The tokens of the instruction of a
/// `SkipBr` are not looked at, only its branch.
#[derive(Clone, Default)]
struct Names {
    call: Option<usize>,
    other: Vec<usize>,
}

fn names_of(it: &Item, label_no: &HashMap<String, usize>) -> Names {
    match it {
        Item::Call(t) => Names { call: label_no.get(t.as_str()).copied(), other: Vec::new() },
        Item::Br(_, t) | Item::SkipBr(_, t) => Names { call: None, other: label_no.get(t.as_str()).copied().into_iter().collect() },
        Item::Ins(t) | Item::Raw(t) => Names {
            call: None,
            other: t.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_')).filter_map(|tok| label_no.get(tok).copied()).collect(),
        },
        _ => Names::default(),
    }
}

/// A routine called from exactly one place, and from nowhere else (not by address, not by a jump),
/// is moved into the call: the `rcall` and the `return` go. Its `return`s other than the last
/// become jumps to the end. `ranges` are the routines' item ranges (label first).
pub(crate) fn inline_single_calls(mut items: Vec<Item>, mut ranges: Vec<(String, usize, usize)>) -> Vec<Item> {
    // The routine labels by number (a label named by two ranges is one entry, as it was one key of the map).
    let mut label_no: HashMap<String, usize> = HashMap::default();
    for (l, _, _) in &ranges {
        let n = label_no.len();
        label_no.entry(l.clone()).or_insert(n);
    }
    // What each item names (see `Names`), worked out once per item and moved with it: the walk that is made again
    // after each inline then reads these instead of splitting every instruction into tokens again.
    let mut named: Vec<Names> = items.iter().map(|it| names_of(it, &label_no)).collect();
    let mut serial = 0;
    'again: loop {
        // For every routine label: the items calling it, and whether anything else names it (a branch, or a token
        // of an instruction or `Asm` line). One walk over the items, made again after each inline.
        let mut refs: Vec<(Vec<usize>, bool)> = vec![(Vec::new(), false); label_no.len()];
        for (i, n) in named.iter().enumerate() {
            if let Some(l) = n.call {
                refs[l].0.push(i);
            }
            for &l in &n.other {
                refs[l].1 = true;
            }
        }
        for r in 0..ranges.len() {
            let (label, s, e) = ranges[r].clone();
            if !matches!(items.get(s), Some(Item::Label(l)) if *l == label) {
                continue;
            }
            let (calls, other) = &refs[label_no[&label]];
            if calls.len() != 1 || *other || (s..e).contains(&calls[0]) {
                continue;
            }
            let calls = calls.clone();
            let body = &items[s + 1..e];
            if body.iter().any(|it| matches!(it, Item::Raw(_) | Item::Org(_) | Item::Data(_))) {
                continue;
            }
            // A `GoSub` inside it: that subroutine's `return` is not the routine's own.
            if body.iter().any(|it| matches!(it, Item::Call(t) if body.iter().any(|b| matches!(b, Item::Label(l) if l == t)))) {
                continue;
            }
            // A `retfie` would leave the caller as well. A `retlw` that is not the last instruction becomes two (`movlw`,
            // then the jump to the end), so a skip right before it would skip only the first: such a body stays a routine.
            let op = |it: &Item| match it {
                Item::Ins(t) => t.split_whitespace().next().map(str::to_string),
                _ => None,
            };
            let skips = |m: &str| {
                matches!(m, "btfsc" | "btfss" | "decfsz" | "dcfsnz" | "incfsz" | "infsnz" | "tstfsz" | "cpfseq" | "cpfsgt" | "cpfslt")
            };
            let tail = body.iter().rposition(|it| !matches!(it, Item::Comment(_) | Item::Fence));
            let skipped_retlw = body.iter().enumerate().any(|(k, it)| {
                op(it).as_deref() == Some("retlw")
                    && Some(k) != tail
                    && body[..k].iter().rev().find(|b| !matches!(b, Item::Comment(_) | Item::Fence)).and_then(op).is_some_and(|m| skips(&m))
            });
            if skipped_retlw || body.iter().any(|it| op(it).as_deref() == Some("retfie")) {
                continue;
            }
            let is_ret = |it: &Item| matches!(it, Item::Ins(t) if t.trim() == "return");
            // `retlw k` (the PIC16 string compare hands its result back so) leaves `k` in W: inside the caller it is
            // `movlw k`, which changes no flag either, then the jump to the end.
            let retlw = |it: &Item| match it {
                Item::Ins(t) => {
                    let mut w = t.split_whitespace();
                    (w.next() == Some("retlw")).then(|| w.collect::<Vec<_>>().join(" "))
                }
                _ => None,
            };
            let last = body.iter().rposition(|it| !matches!(it, Item::Comment(_) | Item::Fence));
            let end = format!("_Lr{serial}");
            serial += 1;
            let mut inl: Vec<Item> = Vec::new();
            let mut jumps = false;
            for (k, it) in body.iter().enumerate() {
                if is_ret(it) {
                    if Some(k) != last {
                        inl.push(Item::Br(Cc::Always, end.clone()));
                        jumps = true;
                    }
                } else if let Some(k_lit) = retlw(it) {
                    inl.push(Item::Ins(Ins::new(format!("movlw {k_lit}"))));
                    if Some(k) != last {
                        inl.push(Item::Br(Cc::Always, end.clone()));
                        jumps = true;
                    }
                } else {
                    inl.push(it.clone());
                }
            }
            if jumps {
                inl.push(Item::Label(end));
            }
            // Drop the routine (and its heading comment), put the body at the call.
            let from = if s > 0 && matches!(&items[s - 1], Item::Comment(t) if t.starts_with("Sub/Function ") || t.starts_with("helper ")) {
                s - 1
            } else {
                s
            };
            let c = calls[0];
            // The caller's line, put back once the routine's own lines end.
            let resume = items[..c].iter().rev().find_map(|it| match it {
                Item::Comment(t) if t.starts_with("#line ") => Some(it.clone()),
                _ => None,
            });
            let mut map = vec![0usize; items.len() + 1];
            let mut out: Vec<Item> = Vec::with_capacity(items.len());
            let mut out_named: Vec<Names> = Vec::with_capacity(items.len());
            for (i, (it, n)) in std::mem::take(&mut items).into_iter().zip(std::mem::take(&mut named)).enumerate() {
                map[i] = out.len();
                if (from..e).contains(&i) {
                    continue;
                }
                if i == c {
                    out_named.extend(inl.iter().chain(resume.iter()).map(|x| names_of(x, &label_no)));
                    out.extend(inl.iter().cloned());
                    out.extend(resume.clone());
                } else {
                    out.push(it);
                    out_named.push(n);
                }
            }
            let last_ix = map.len() - 1;
            map[last_ix] = out.len();
            ranges.remove(r);
            for rg in ranges.iter_mut() {
                rg.1 = map[rg.1];
                rg.2 = map[rg.2];
            }
            items = out;
            named = out_named;
            continue 'again;
        }
        return items;
    }
}

/// The line mark for code from no line of the source (start-up, runtime helpers, shared blocks, constant data). It names
/// an assembly file, which a debugger does not show as source.
pub(crate) const RUNTIME_LINE: &str = "#line 1 \"cpic-runtime.s\"";

/// Generates code for `p`. A global that only ever receives stores is dropped by the peephole pass after the
/// data layout is fixed, so it would keep its RAM byte (and its start-up zeroing); when that happens the stores
/// are removed from the IR and the program is generated again without it.
pub fn generate(p: &Program, tgt: &Target) -> Generated {
    if tgt.dspic.is_some() {
        return crate::codegen33::generate(p, tgt);
    }
    if tgt.pic16.is_some() {
        return crate::codegen16::generate(p, tgt);
    }
    let mut g = generate_base(p, tgt);
    if !g.errors.is_empty() || !tgt.opt || tgt.keep_vars {
        return g;
    }
    let mut storage = None;
    for pass in [
        crate::opt::without_dead_updates as fn(&Program, &Target) -> Option<Program>,
        crate::opt::compact_storage,
        crate::opt::without_array_clears,
        crate::opt::coalesce_copies,
        crate::opt::coalesce_params,
    ] {
        if let Some(q) = pass(storage.as_ref().unwrap_or(p), tgt) {
            let candidate = generate_base(&q, tgt);
            if candidate.errors.is_empty()
                && candidate.out.words <= g.out.words
                && occupied_ram(&candidate, false) <= occupied_ram(&g, false)
            {
                g = candidate;
                storage = Some(q);
            }
        }
    }
    g
}

fn generate_base(p: &Program, tgt: &Target) -> Generated {
    let (g, unreferenced) = generate_inner(p, tgt);
    if unreferenced.is_empty() || !g.errors.is_empty() || !tgt.opt || tgt.keep_vars {
        return fits_flash(g, tgt);
    }
    let names: std::collections::HashSet<String> = unreferenced.into_iter().collect();
    if let Some(p2) = crate::opt::without_write_only(p, &names) {
        let (g2, _) = generate_inner(&p2, tgt);
        if g2.errors.is_empty() && g2.out.words <= g.out.words {
            return fits_flash(g2, tgt);
        }
    }
    fits_flash(g, tgt)
}

/// The image must fit the part's program memory, as `codegen16` checks for the enhanced mid-range (E-ROM).
fn fits_flash(mut g: Generated, tgt: &Target) -> Generated {
    if g.errors.is_empty() && tgt.prog_bytes > 0 && g.out.words * 2 > tgt.prog_bytes {
        g.errors.push((
            Span::default(),
            format!("the program needs {} bytes of program memory but the device has {}", g.out.words * 2, tgt.prog_bytes),
        ));
    }
    g
}

/// The objects no instruction names any more, as the passes over the code took out every use: temporary areas (object
/// `first + f` is that of routine `f`), and one-value temporaries and locals of the program. They are given no address,
/// and returned, so that a second layout can place them after everything else: what they kept apart then moves down.
/// Only the listing and the RAM count change here; the code was generated with each of them in a place of its own.
pub(crate) fn drop_idle(p: &Program, items: &[Item], objs: &[Obj], layout: &mut Layout, first: usize, routines: usize) -> HashSet<usize> {
    let taken = crate::opt::address_taken_vars(p.funcs.iter().map(|f| &f.body[..]).chain(std::iter::once(&p.main.body[..])));
    // An array or structure may be reached by its address as a number, so only single values are dropped.
    let single = |i: usize| {
        let v = &p.vars[i];
        matches!(v.kind, VarKind::Hidden | VarKind::Local)
            && matches!(v.ty, Ty::Int(..))
            && v.bytes <= 4
            && !v.volatile
            && !v.by_ref
            && !taken.contains(&i)
    };
    let cand: Vec<usize> = (0..p.vars.len())
        .filter(|&i| single(i))
        .chain(first..first + routines)
        .filter(|&i| layout.addr[i].is_some() && objs[i].bytes > 0)
        .collect();
    let names: HashSet<&str> = cand.iter().map(|&i| objs[i].name.as_str()).collect();
    let mut seen: HashSet<&str> = HashSet::default();
    note_symbols(items, &names, &mut seen);
    let idle: HashSet<usize> = cand.into_iter().filter(|&i| !seen.contains(objs[i].name.as_str())).collect();
    for &i in &idle {
        layout.addr[i] = None;
    }
    idle
}

/// Whether `it` mentions the identifier `name`; the symbols of `names` found in `items` are added to `seen`.
fn note_symbols<'a>(items: &'a [Item], names: &HashSet<&'a str>, seen: &mut HashSet<&'a str>) {
    let mut note = |t: &'a str| {
        for w in t.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_')) {
            if names.contains(w) {
                seen.insert(w);
            }
        }
    };
    for it in items {
        match it {
            Item::Ins(t) | Item::Raw(t) => note(t),
            Item::Label(t) | Item::Call(t) | Item::Br(_, t) | Item::Comment(t) => note(t),
            Item::SkipBr(a, b) => {
                note(a);
                note(b);
            }
            _ => {}
        }
    }
}

/// `generate_laid`, laid out again when objects turn out to be unused and that takes less RAM.
fn generate_inner(p: &Program, tgt: &Target) -> (Generated, Vec<String>) {
    let (g, unreferenced, idle) = generate_laid(p, tgt, &HashSet::default());
    if idle.is_empty() || !g.errors.is_empty() {
        return (g, unreferenced);
    }
    let (g2, unreferenced2, _) = generate_laid(p, tgt, &idle);
    if g2.errors.is_empty() && g2.out.words <= g.out.words && occupied_ram(&g2, false) < occupied_ram(&g, false) {
        (g2, unreferenced2)
    } else {
        (g, unreferenced)
    }
}

/// `idle`: the objects found unused (`drop_idle`), which the layout places last.
fn generate_laid(p: &Program, tgt: &Target, idle: &HashSet<usize>) -> (Generated, Vec<String>, HashSet<usize>) {
    // Pass 1 sizes the objects; later passes emit code against the layout and repeat with the
    // sizes they actually needed until the two agree.
    let (g1, items1) = run_pass(p, tgt, None, None);
    let mut facts = compute_facts(&g1, &items1);
    let mut uses = g1.uses.clone();
    let mut scratch = g1.scratch_max;
    let mut temps = g1.temp_max.clone();
    let mut errors: Vec<(Span, String)> = Vec::new();
    let pass1_errors = g1.errors.clone();
    let mut isr_mask = vec![false; p.funcs.len() + 1];
    for &(f, _) in &p.isrs {
        isr_mask[f] = true;
    }
    let all_calls = with_indirect_calls(p, &g1.calls);
    if p.isr_callees {
        // what a handler reaches is live whenever the interrupt comes: its frame is kept apart from every other
        for &(h, _) in &p.isrs {
            for c in reach_unsaved(p, &all_calls, h) {
                isr_mask[c] = true;
            }
        }
        // ... and it may not also run in the main line or under another handler: one frame cannot serve two at once
        let main = p.funcs.len();
        let mut owners: Vec<Vec<usize>> = vec![Vec::new(); p.funcs.len() + 1];
        for (k, &(h, _)) in p.isrs.iter().enumerate() {
            for c in reach_unsaved(p, &all_calls, h) {
                owners[c].push(k);
            }
        }
        let from_main = reach_from(&all_calls, main);
        for (c, o) in owners.iter().enumerate().take(p.funcs.len()) {
            if !o.is_empty() && (from_main.contains(&c) || o.len() > 1) {
                let msg = shared_with_isr(&p.funcs[c].name, o.len() > 1);
                if !errors.iter().any(|(_, m)| *m == msg) {
                    errors.push((p.funcs[c].span, msg));
                }
            }
        }
    }
    let indep = independent(&all_calls, &isr_mask);
    let nvars = p.vars.len();
    let mut save_bytes = vec![0u32; p.n_saves + p.isrs.len()];
    let mut soft = g1.soft_max;
    let mut swret = g1.swret_used;
    drop(g1);
    // an object whose address is taken is kept off address 0, where its address would be the null pointer
    let taken = crate::opt::address_taken_vars(p.funcs.iter().map(|f| &f.body[..]).chain(std::iter::once(&p.main.body[..])));
    let mut result = None;
    for _round in 0..6 {
        let mut objs: Vec<Obj> = Vec::new();
        for (i, v) in p.vars.iter().enumerate() {
            let addressed = taken.contains(&i);
            objs.push(Obj {
                name: v.asm.clone(),
                bytes: if uses[i] > 0 { v.bytes } else { 0 },
                weight: if idle.contains(&i) { 0 } else { uses[i] },
                force_access: false,
                zero: true,
                owner: v.owner,
                addressed,
            });
        }
        for r in 0..4 {
            objs.push(Obj {
                name: format!("__{}", SCRATCH[r]),
                bytes: scratch[r],
                weight: u64::MAX,
                force_access: true,
                zero: false,
                owner: None,
                addressed: false,
            });
        }
        for f in 0..=p.funcs.len() {
            let asm = if f < p.funcs.len() { p.funcs[f].asm.clone() } else { p.main.asm.clone() };
            objs.push(Obj {
                name: format!("{asm}__TMP"),
                bytes: temps[f],
                weight: if idle.contains(&(nvars + 4 + f)) { 0 } else { uses[nvars + 4 + f] },
                force_access: false,
                zero: false,
                owner: if f < p.funcs.len() { Some(f) } else { None },
                addressed: false,
            });
        }
        for (k, &n) in save_bytes.iter().enumerate() {
            let name = if k < p.n_saves { format!("__SAV{k}") } else { format!("__ISV{}", k - p.n_saves) };
            objs.push(Obj { name, bytes: n, weight: 0, force_access: false, zero: false, owner: None, addressed: false });
        }
        // Every level of recursion pushes a return address (three bytes) and at most `soft` bytes of frames.
        // Unsized, it is placed with room for one level and then takes the largest block of RAM left free (`grow_soft_stack`);
        // with assembly modules the free RAM is the linker's to place their data in: the stack then keeps its usual size
        let grow = tgt.soft_stack.is_none() && !tgt.linked_modules;
        let sw_bytes = match (swret, tgt.soft_stack) {
            (false, _) => 0,
            (true, Some(n)) => n,
            (true, None) if grow => soft + 3,
            (true, None) => SOFT_LEVELS * (soft + 3),
        };
        objs.push(Obj {
            name: "__SWSTK".into(),
            bytes: sw_bytes,
            weight: 0,
            force_access: false,
            zero: false,
            owner: None,
            addressed: false,
        });
        let layout = match plan_layout(&objs, tgt, &indep, &p.reserved) {
            Ok(mut l) => {
                if swret && grow {
                    grow_soft_stack(&mut l, &mut objs, tgt, &p.reserved);
                }
                l
            }
            Err(e) => {
                errors.push((Span::default(), e));
                Layout { addr: vec![None; objs.len()], size: vec![0; objs.len()] }
            }
        };
        let (g2, items) = run_pass(p, tgt, Some(&layout), Some(&facts));
        let grew = (0..4).any(|r| g2.scratch_max[r] > scratch[r])
            || (0..temps.len()).any(|f| g2.temp_max[f] > temps[f])
            || (0..nvars).any(|i| g2.uses[i] > 0 && uses[i] == 0)
            || (0..save_bytes.len()).any(|k| g2.save_max[k] > save_bytes[k])
            || g2.soft_max > soft
            || (g2.swret_used && !swret);
        if grew {
            for k in 0..save_bytes.len() {
                save_bytes[k] = save_bytes[k].max(g2.save_max[k]);
            }
            soft = soft.max(g2.soft_max);
            swret |= g2.swret_used;
            for r in 0..4 {
                scratch[r] = scratch[r].max(g2.scratch_max[r]);
            }
            for f in 0..temps.len() {
                temps[f] = temps[f].max(g2.temp_max[f]);
            }
            for i in 0..uses.len() {
                uses[i] = uses[i].max(g2.uses[i]);
            }
            continue;
        }
        // The register facts came from a pass without a layout; they must hold for the final code.
        let now = compute_facts(&g2, &items);
        if now.regs != facts.regs {
            facts = now;
            continue;
        }
        errors.extend(g2.errors.iter().cloned());
        let helpers: Vec<String> = g2.helpers.iter().cloned().collect();
        let levels = stack_depth(&g2, &items);
        // A recursive routine's entry and exit work on its own return address, so it stays a routine.
        let mut keep_mask = isr_mask.clone();
        for f in 0..p.funcs.len() {
            keep_mask[f] |= g2.reach[f].contains(&f);
        }
        let ranges = inlinable_ranges(p, &keep_mask, &g2.ranges);
        result = Some((objs, layout, items, helpers, levels, ranges));
        break;
    }
    if errors.is_empty() && result.is_none() {
        errors = pass1_errors;
    }
    let Some((objs, mut layout, items, helpers, stack_levels, ranges)) = result else {
        errors.push((Span::default(), "internal: data layout did not settle".into()));
        return (
            Generated {
                out: Output { text: String::new(), words: 0, labels: HashMap::default(), func_words: vec![] },
                stack_levels: 0,
                objs: vec![],
                layout: Layout::default(),
                errors,
                debug: Default::default(),
            },
            Vec::new(),
            HashSet::default(),
        );
    };
    let items = if tgt.opt {
        let items = inline_single_calls(items, ranges);
        let mut plain: HashMap<String, (u32, u32)> = HashMap::default();
        for (i, o) in objs.iter().enumerate() {
            if let Some(a) = layout.addr[i]
                && !(i < nvars && p.vars[i].volatile)
            {
                let name = if i >= nvars && i < nvars + 4 { format!("__{}0", SCRATCH[i - nvars]) } else { o.name.clone() };
                plain.insert(name, (a, o.bytes));
            }
        }
        let mut volatile: HashMap<String, (u32, u32)> = HashMap::default();
        for (i, o) in objs.iter().enumerate() {
            if let Some(a) = layout.addr[i]
                && i < nvars
                && p.vars[i].volatile
            {
                volatile.insert(o.name.clone(), (a, o.bytes));
            }
        }
        for n in ["PRODL", "PRODH"] {
            if let Some(&a) = tgt.sfr.get(n) {
                plain.insert(n.to_string(), (a, 1));
            }
        }
        // Variables another flow of control can see; with raw assembly in a handler, every variable.
        let shared: HashSet<String> = match crate::opt::interrupt_vars(p) {
            Some(vs) => objs.iter().enumerate().filter(|(i, _)| *i < nvars && vs.contains(i)).map(|(_, o)| o.name.clone()).collect(),
            None => plain.keys().cloned().collect(),
        };
        let results: HashSet<String> = p.funcs.iter().filter_map(|f| f.result).map(|v| p.vars[v].asm.clone()).collect();
        let held: HashSet<String> = p.held_vars().into_iter().map(|v| p.vars[v].asm.clone()).collect();
        // Entered from outside the item list: reset, the interrupt vectors and handlers.
        let closed_entries = Some({
            let mut v: Vec<String> = ["__reset", "__ISR_H", "__ISR_L", "__v_hi", "__v_lo"].iter().map(|s| s.to_string()).collect();
            v.extend(p.isrs.iter().map(|(f, _)| p.funcs[*f].asm.clone()));
            if !p.ivt.is_empty() {
                v.extend((0..p.isrs.len()).map(|k| format!("__vstub{k}")));
            }
            v
        });
        crate::peephole::optimise(
            items,
            &crate::peephole::Env {
                plain,
                access: tgt.access,
                access_sfr: tgt.access_sfr,
                keep_writes: tgt.keep_vars,
                reg_calls: p.funcs.iter().filter(|f| f.reg).map(|f| f.asm.clone()).collect(),
                byte_results: p
                    .funcs
                    .iter()
                    .filter(|f| !f.reg)
                    .filter_map(|f| {
                        f.result
                            .filter(|&v| p.vars[v].bytes == 1 && !p.vars[v].volatile && !p.vars[v].by_ref)
                            .map(|v| (f.asm.clone(), p.vars[v].asm.clone()))
                    })
                    .collect(),
                shared,
                zero_abs: p.isrs.is_empty(),
                speed: p.speed,
                closed_entries,
                volatile,
                held,
                results,
            },
        )
    } else {
        items
    };
    let idle_found = if tgt.opt { drop_idle(p, &items, &objs, &mut layout, nvars + 4, p.funcs.len() + 1) } else { HashSet::default() };
    let items = if tgt.data_top > MOVFF_REACH {
        let mut at: HashMap<String, u32> = tgt.sfr.clone();
        for (i, o) in objs.iter().enumerate() {
            if let Some(a) = layout.addr[i] {
                if i >= nvars && i < nvars + 4 {
                    for k in 0..o.bytes {
                        at.insert(format!("__{}{}", SCRATCH[i - nvars], k), a + k);
                    }
                } else {
                    at.insert(o.name.clone(), a);
                }
            }
        }
        widen_movff(items, &at)
    } else {
        items
    };
    // An image that ends below 64 KB needs no upper table-pointer byte arithmetic (absolute code only: a module linked to it may
    // hold a table anywhere). The size counts from address 0, so it covers the code after an interrupt vector.
    let below_64k = tgt.opt && assemble(&items, 0).words * 2 <= 0x10000;
    let items = if below_64k && !(tgt.linked_modules && items.iter().any(|it| matches!(it, Item::Org(_)))) {
        let items = crate::peephole::narrow_highword(items);
        // (a table that ends at 0xFFFF would step the pointer to 0x10000)
        if !tgt.linked_modules && !p.powerup && assemble(&items, 0).words * 2 < 0x10000 {
            crate::tables::clear_upper_once(items)
        } else {
            items
        }
    } else {
        items
    };
    // Variables with storage that no instruction mentions any more. (A shared row is given addresses, not names.)
    let mut unreferenced: Vec<String> = Vec::new();
    if tgt.opt {
        let cand: Vec<usize> = (0..nvars)
            .filter(|&i| {
                layout.addr[i].is_some()
                    && objs[i].bytes > 0
                    && p.vars[i].kind == VarKind::Global
                    && !p.vars[i].volatile
                    && !p.vars[i].by_ref
            })
            .collect();
        let names: HashSet<&str> = cand.iter().map(|&i| p.vars[i].asm.as_str()).collect();
        let mut seen: HashSet<&str> = HashSet::default();
        note_symbols(&items, &names, &mut seen);
        unreferenced = cand.iter().map(|&i| p.vars[i].asm.clone()).filter(|n| !seen.contains(n.as_str())).collect();
    }
    // Repeated instruction runs into shared blocks (not when speed is asked for). A run that does not end in a call costs one stack level while it runs, in the main chain
    // and in each interrupt priority, so those are used only when the device has three levels to spare.
    let ram_at: HashMap<String, u32> = objs
        .iter()
        .enumerate()
        .filter_map(|(i, o)| Some((i, o, layout.addr[i]?)))
        .flat_map(|(i, o, a)| {
            if i >= nvars && i < nvars + 4 {
                (0..o.bytes).map(|k| (format!("__{}{k}", SCRATCH[i - nvars]), a + k)).collect()
            } else {
                vec![(o.name.clone(), a)]
            }
        })
        .collect();
    let ram_addr = |o: &str| operand_addr(o, &ram_at).filter(|_| !o.starts_with(|c: char| c.is_ascii_digit()));
    let ram = crate::outline::rows::Ram {
        core: crate::outline::Core::Pic18,
        addr: &ram_addr,
        copy: if tgt.sfr.get("POSTINC0").is_some_and(|&a| a >= MOVFF_REACH) { "movffl" } else { "movff" },
        outside: tgt.linked_modules,
    };
    let share = |items: &[Item]| {
        if !tgt.opt || p.speed {
            return items.to_vec();
        }
        let plain = stack_levels + 3 <= tgt.hw_stack;
        // With rows of bytes as calls too (`outline::rows`), where a block can be used inside one: two levels at a time.
        let mut programs = vec![items.to_vec()];
        if stack_levels + 6 <= tgt.hw_stack {
            programs.extend(crate::outline::rows::share_rows(items, &ram));
        }
        // A call costs one word when it can be an `rcall` (a small image) and two when it cannot: both prices are tried, the
        // blocks put next to their callers, and the smallest image kept.
        let words = |items: &[Item]| assemble(items, 0).words;
        let out = crate::outline::smallest_way(
            programs,
            words,
            |items, price, first_pick| crate::outline::outline_priced(items.to_vec(), plain, price, first_pick),
            |(_, shared)| {
                let out = crate::outline::undo_dear_blocks(crate::outline::place_near_callers(shared));
                (words(&out), out)
            },
        );
        crate::outline::endings::merge_when_smaller(out, crate::outline::Core::Pic18, &words).1
    };
    // An index into a table that lies in one page needs no carry; keeping the tables in a page may take padding, so the
    // smaller image is kept. (With pointers of one byte the tables share a page as it is.) The search for shared blocks is
    // most of the time a large program takes, so the two images are made at the same time.
    let items = match if tgt.opt && !tgt.linked_modules { crate::tables::drop_index_carry(&items) } else { None } {
        Some((alt, need)) => {
            let (alt, plain) = crate::opt::both(|| share(&alt), || share(&items));
            match if p.flash_pool { Some(alt) } else { crate::tables::in_page(alt, &need) } {
                Some(alt) if assemble(&alt, 0).words < assemble(&plain, 0).words => alt,
                _ => plain,
            }
        }
        None => share(&items),
    };
    // Pointers of one byte (`Program::flash_pool`): the tables are one block that must not cross a 256-byte page.
    let items = if p.flash_pool {
        let first = p.flash.iter().find(|f| f.alias.is_none() && !f.bytes.is_empty()).map(|f| f.asm.clone());
        let size: u32 = p
            .flash
            .iter()
            .filter(|f| f.alias.is_none() && !f.bytes.is_empty())
            .map(|f| f.bytes.len() as u32 + (f.bytes.len() as u32 & 1))
            .sum();
        let at = first.as_ref().and_then(|l| items.iter().position(|it| matches!(it, Item::Label(n) if n == l)));
        match (first, at) {
            (Some(l), Some(i)) => {
                let start = assemble(&items, 0).labels.get(&l).copied().unwrap_or(0) * 2;
                if (start & 0xFF) + size > 255 {
                    let mut items = items;
                    items.insert(i, Item::Data(vec![0; (256 - (start & 0xFF)) as usize]));
                    items
                } else {
                    items
                }
            }
            _ => items,
        }
    } else {
        items
    };
    // Tables that hold addresses of other tables (`FlashObj::relocs`): the sizes are fixed, so the labels do not move
    // when the bytes are written.
    let items = if p.flash.iter().any(FlashObj::has_addresses) {
        let labels = assemble(&items, 0).labels;
        let mut items = items;
        for (t, f) in p.flash.iter().enumerate().filter(|(_, f)| f.alias.is_none() && f.has_addresses()) {
            let Some(at) = items.iter().position(|it| matches!(it, Item::Label(n) if *n == f.asm)) else { continue };
            let Some(Item::Data(bytes)) = items.get_mut(at + 1) else { continue };
            p.write_held(t, bytes, &|v| layout.addr[v]);
            for &(off, t, toff) in &f.relocs {
                let (m, o) = p.flash[t].alias.unwrap_or((t, 0));
                let Some(&w) = labels.get(&p.flash[m].asm) else { continue };
                let addr = w * 2 + o + toff;
                for k in 0..3 {
                    bytes[off as usize + k] = (addr >> (8 * k)) as u8;
                }
            }
        }
        items
    } else {
        items
    };
    let asmd: Assembled = assemble(&items, 0);
    let mut text = String::new();
    text.push_str(&format!("; cpic output for {}\n", p.device));
    text.push_str("#include <xc.inc>\n\n");
    if p.powerup {
        text.push_str("GLOBAL powerup, start\n");
    }
    for (name, _, v) in &p.config {
        text.push_str(&format!("CONFIG {name} = 0x{v:02X}\n"));
    }
    text.push_str(&p.edata_asm(1));
    match p.fixed_asm(1, asmd.words * 2) {
        Ok(t) => text.push_str(&t),
        Err(e) => errors.push((Span::default(), e)),
    }
    text.push_str("\n; ---- data (addresses chosen by the compiler)\n");
    for (i, o) in objs.iter().enumerate() {
        if let Some(a) = layout.addr[i] {
            if i >= nvars && i < nvars + 4 {
                let r = i - nvars;
                for k in 0..o.bytes {
                    text.push_str(&format!("__{}{} equ 0x{:03X}\n", SCRATCH[r], k, a + k));
                }
                continue;
            }
            let note = if i < nvars {
                format!("  ; {} ({} byte{})", p.vars[i].name, o.bytes, if o.bytes == 1 { "" } else { "s" })
            } else {
                String::new()
            };
            text.push_str(&format!("{} equ 0x{:03X}{}\n", o.name, a, note));
        }
    }
    // The program's labels, and its objects in RAM, as global symbols: `pic-as` then puts them in the ELF symbol table and
    // the map, so a debugger and `pic-objdump` show the names. The scratch bytes are not.
    let mut globals: Vec<&str> = asmd.labels.keys().filter(|k| !k.starts_with("_L")).map(String::as_str).collect();
    globals.extend(
        objs.iter()
            .enumerate()
            .filter(|(i, o)| layout.addr[*i].is_some() && o.bytes > 0 && !(*i >= nvars && *i < nvars + 4))
            .map(|(_, o)| o.name.as_str()),
    );
    globals.sort_unstable();
    globals.dedup();
    for chunk in globals.chunks(8) {
        text.push_str(&format!("GLOBAL {}\n", chunk.join(", ")));
    }
    text.push_str("\nPSECT code,class=CODE,abs,delta=1\n    ORG 0x0000\n");
    for l in &asmd.lines {
        text.push_str(l);
        text.push('\n');
    }
    // Label table for tools (simulator harness): byte addresses of the non-local labels.
    let mut syms: Vec<(&String, &u32)> = asmd.labels.iter().filter(|(k, _)| !k.starts_with("_L")).collect();
    syms.sort();
    for (k, v) in syms {
        text.push_str(&format!(";SYM {k} 0x{:04X}\n", v * 2));
    }
    text.push_str("    END __reset\n");
    // Function sizes from label positions.
    // The program body starts at `__reset`; handlers placed before it (and the vectors) are entries of their own, so the
    // body is not counted in the routine that happens to come first.
    let mut starts: Vec<(String, u32)> = match asmd.labels.get("__reset") {
        Some(&r) if r > 0 => vec![("(reset and interrupt vectors)".into(), 0), ("(start-up and program body)".into(), r)],
        _ => vec![("(start-up and program body)".into(), 0)],
    };
    for f in &p.funcs {
        if let Some(&a) = asmd.labels.get(&f.asm) {
            starts.push((f.asm.clone(), a));
        }
    }
    for h in &helpers {
        if let Some(&a) = asmd.labels.get(&format!("__{h}")) {
            starts.push((format!("__{h}"), a));
        }
    }
    // String literals and constant tables (fonts, `Const` arrays, the string-literal image) follow the code:
    // one entry, so their bytes are not counted in the routine placed just before them.
    let data_at = ["__STR0", INIT_TABLE]
        .map(String::from)
        .into_iter()
        .chain(p.flash.iter().map(|f| f.asm.clone()))
        .filter_map(|l| asmd.labels.get(&l).copied())
        .min();
    if let Some(a) = data_at {
        starts.push(("(string literals and constant tables)".into(), a));
    }
    let first_row = asmd.labels.iter().filter(|(l, _)| l.starts_with(crate::outline::rows::LABEL)).map(|(_, &a)| a).min();
    for a in first_row.into_iter().chain(asmd.labels.get("__PL0").copied()) {
        starts.push(("(shared code blocks)".into(), a));
    }
    starts.sort_by_key(|s| s.1);
    let mut func_words: Vec<(String, u32)> = Vec::new();
    for (i, (n, a)) in starts.iter().enumerate() {
        let end = starts.get(i + 1).map(|s| s.1).unwrap_or(asmd.words);
        // (shared code can stand in two places)
        match func_words.iter_mut().find(|(m, _)| m == n) {
            Some((_, words)) => *words += end - a,
            None => func_words.push((n.clone(), end - a)),
        }
    }
    let mut debug = crate::dwarf::DebugInfo::default();
    {
        debug.end = asmd.words * 2;
        // A routine runs up to the next routine, helper or interrupt handler (or the start-up code).
        let mut bounds: Vec<u32> = starts.iter().map(|s| s.1).collect();
        bounds.extend(asmd.labels.get("__reset").copied());
        for (f, _) in &p.isrs {
            bounds.extend(asmd.labels.get(&p.funcs[*f].asm).copied());
        }
        bounds.push(asmd.words);
        let mut scope_of = vec![None; p.funcs.len()];
        for (f, func) in p.funcs.iter().enumerate() {
            if let Some(&low) = asmd.labels.get(&func.asm) {
                let high = bounds.iter().copied().filter(|&b| b > low).min().unwrap_or(asmd.words);
                scope_of[f] = Some(debug.funcs.len());
                debug.funcs.push(crate::dwarf::DFunc { name: func.name.clone(), low: low * 2, high: high * 2 });
            }
        }
        // The runtime helpers (division, multiplication ...) are routines too: a stop inside one names it.
        for h in &helpers {
            if let Some(&low) = asmd.labels.get(&format!("__{h}")) {
                let high = bounds.iter().copied().filter(|&b| b > low).min().unwrap_or(asmd.words);
                debug.funcs.push(crate::dwarf::DFunc { name: format!("__{h}"), low: low * 2, high: high * 2 });
            }
        }
        // `main` is called once, so it is usually inlined into the start-up code: it is then what runs from `__reset` to
        // `__halt`, and its locals are its own there.
        if let (Some(m), Some(&low), Some(&halt)) =
            (p.funcs.iter().position(|f| f.name == "main"), asmd.labels.get("__reset"), asmd.labels.get("__halt"))
            && scope_of[m].is_none()
        {
            scope_of[m] = Some(debug.funcs.len());
            debug.funcs.push(crate::dwarf::DFunc { name: "main".into(), low: low * 2, high: (halt + 1) * 2 });
        }
        // Where the program ends: an empty range, so a debugger can stop there (`__halt`).
        if let Some(&h) = asmd.labels.get("__halt") {
            debug.funcs.push(crate::dwarf::DFunc { name: "__halt".into(), low: h * 2, high: h * 2 });
        }
        for (i, v) in p.vars.iter().enumerate() {
            let Some(addr) = layout.addr[i] else { continue };
            if v.bytes == 0 || !v.in_debugger() || objs[i].bytes == 0 {
                continue;
            }
            let mut name = v.name.clone();
            let scope = match v.owner.or(v.static_in) {
                None => None,
                Some(o) => match scope_of[o] {
                    Some(s) => Some(s),
                    // A routine that was inlined has no range of its own: its locals are listed with the globals as
                    // `Routine.name` (their RAM may be shared with other routines').
                    None => {
                        name = format!("{}.{}", p.funcs[o].name, v.name);
                        None
                    }
                },
            };
            debug.vars.push(crate::dwarf::DVar {
                name,
                ctype: v.ctype.clone(),
                ty: if v.by_ref { crate::types::WORD } else { v.ty.clone() },
                bytes: v.bytes,
                addr,
                scope,
                param: matches!(v.kind, VarKind::Param),
            });
        }
    }
    (
        Generated { out: Output { text, words: asmd.words, labels: asmd.labels, func_words }, stack_levels, objs, layout, errors, debug },
        unreferenced,
        idle_found,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::asm::words_of;

    #[test]
    fn access_bank_is_two_ranges() {
        // Q10: Access RAM 000h..060h, SFR half F60h..1000h; every address in between is banked.
        assert!(in_access((0, 0x60), (0xF60, 0x1000), 0x10));
        assert!(in_access((0, 0x60), (0xF60, 0x1000), 0xF60));
        assert!(!in_access((0, 0x60), (0xF60, 0x1000), 0x60));
        assert!(!in_access((0, 0x60), (0xF60, 0x1000), 0xF5F));
        // Q41: Access RAM 0500h..0560h and the SFR half 0460h..0500h; the low SFRs are banked.
        let q41 = ((0x500, 0x560), (0x460, 0x500));
        assert!(in_access(q41.0, q41.1, 0x4D6), "INTCON0 is a fast SFR");
        assert!(in_access(q41.0, q41.1, 0x500));
        assert!(in_access(q41.0, q41.1, 0x4C8), "LATC / TRISC (04C0h / 04C8h) are fast SFRs");
        assert!(!in_access(q41.0, q41.1, 0x45F), "below 0460h needs BSR");
        assert!(!in_access(q41.0, q41.1, 0x560), "past the Access RAM");
        assert!(!in_access(q41.0, q41.1, 0x40));
    }

    #[test]
    fn movff_becomes_movffl_only_beyond_4096() {
        let at: HashMap<String, u32> =
            [("NEAR".to_string(), 0x0FFF), ("FAR".to_string(), 0x1000), ("WIDE".to_string(), 0x14FF)].into_iter().collect();
        let run = |t: &str| match widen_movff(vec![Item::Ins(t.into())], &at).remove(0) {
            Item::Ins(s) => s,
            _ => unreachable!(),
        };
        assert_eq!(run("movff NEAR, __A0"), "movff NEAR, __A0");
        assert_eq!(run("movff FAR, __A0"), "movffl FAR, __A0");
        assert_eq!(run("movff __A0, WIDE+1"), "movffl __A0, WIDE+1");
        assert_eq!(run("movff POSTINC0, 0x1100"), "movffl POSTINC0, 0x1100");
        // a number with offsets, as an object placed with `__at` is named
        assert_eq!(run("movff 0x1480+1, __A0+1"), "movffl 0x1480+1, __A0+1");
        assert_eq!(run("movff 0xFFC+2+2, __A0"), "movffl 0xFFC+2+2, __A0");
        assert_eq!(run("movff 0xFFC+2+1, __A0"), "movff 0xFFC+2+1, __A0");
        assert_eq!(run("movff 0xFFC+2, __A0"), "movff 0xFFC+2, __A0");
        assert_eq!(run("movwf FAR, c"), "movwf FAR, c");
        assert_eq!(words_of("movffl A, B"), 3);
    }

    /// `St::Add` and a whole-place `St::Clear` on an element chosen at run time update that element, not
    /// element 0 (`place_mem` has no index, so they go through `store`).
    #[test]
    fn indexed_add_and_clear_use_the_index() {
        use crate::types::{BYTE, Ty, WORD};
        let var = |i: usize, name: &str, ty: Ty, bytes: u32| Var {
            asm: name.into(),
            name: name.into(),
            ty,
            bytes,
            kind: VarKind::Global,
            owner: None,
            init: None,
            by_ref: false,
            volatile: i == 2,
            persistent: false,
            even: false,
            static_in: None,
            ctype: None,
        };
        let idx = Ex::new(ExK::Load(Place { base: Base::Var(1), off: 0, bit: None, idx: None, dbit: None, ty: BYTE }), 16, false);
        let elem = |ty: Ty| Place { base: Base::Var(0), off: 0, bit: None, idx: Some(Box::new(idx.clone())), dbit: None, ty };
        let sink = Place { base: Base::Var(2), off: 0, bit: None, idx: None, dbit: None, ty: WORD };
        let s = |st: St| S { st, span: Default::default() };
        let body = vec![
            s(St::Assign(Place { base: Base::Var(1), off: 0, bit: None, idx: None, dbit: None, ty: BYTE }, Ex::konst(3, 8, false))),
            s(St::Add(elem(WORD), 0x0102)),
            s(St::Clear(elem(BYTE))),
            s(St::Assign(sink, Ex::new(ExK::Load(elem(WORD)), 16, false))),
        ];
        let main = Func {
            asm: "main".into(),
            name: "main".into(),
            params: vec![],
            result: None,
            body,
            span: Default::default(),
            reg: false,
            no_inline: true,
        };
        let p = Program {
            exported: Default::default(),
            reserved: Vec::new(),
            has_int24: false,
            odd_elems: false,
            core_pointers: false,
            flash_small: false,
            narrowed: Vec::new(),
            flash_pool: false,
            seek_sum: false,
            structs: Default::default(),
            vars: vec![var(0, "ARR", Ty::Array(Box::new(BYTE), 8), 8), var(1, "I", BYTE, 1), var(2, "SINK", WORD, 2)],
            funcs: vec![],
            flash: vec![],
            fixed: vec![],
            powerup: false,
            main,
            label_names: vec![],
            device: String::new(),
            clock_mhz: 64.0,
            config: vec![],
            edata: vec![],
            isrs: vec![],
            ivt: vec![],
            n_saves: 0,
            isr_shadow: true,
            isr_callees: false,
            fetch_nop: true,
            speed: false,
        };
        for opt in [false, true] {
            let tgt = Target {
                ram: vec![(0x100, 0x400)],
                access: (0, 0x60),
                access_sfr: (0xf60, 0x1000),
                sfr: Default::default(),
                hw_context: false,
                ipen: None,
                prog_bytes: 0x8000,
                data_top: 0x1000,
                hw_stack: 31,
                soft_stack: None,
                linked_modules: false,
                stkovf: None,
                opt,
                keep_vars: true,
                debug_files: vec![],
                pic16: None,
                dspic: None,
            };
            let g = generate(&p, &tgt);
            assert!(g.errors.is_empty(), "opt={opt}: {:?}", g.errors);
            let text = &g.out.text;
            // The element is reached through FSR0; a direct `ARR` operand would be element 0.
            let direct: Vec<&str> = text
                .lines()
                .filter(|l| {
                    let t = l.split(';').next().unwrap_or("").trim();
                    (t.starts_with("incf")
                        || t.starts_with("addwf")
                        || t.starts_with("addwfc")
                        || t.starts_with("clrf")
                        || t.starts_with("infsnz"))
                        && t.contains("ARR")
                })
                .collect();
            assert!(direct.is_empty(), "opt={opt}: element 0 updated directly: {direct:?}\n{text}");
        }
    }

    /// Every object in RAM but the scratch bytes is a global symbol, in a debug build as in another: the compiler's own
    /// objects (temporaries, save areas) as well as the program's variables.
    #[test]
    fn every_ram_object_is_global_with_or_without_debug_files() {
        use crate::types::{Ty, WORD};
        let var = |i: usize, name: &str, ty: Ty, bytes: u32| Var {
            asm: name.into(),
            name: name.into(),
            ty,
            bytes,
            kind: VarKind::Global,
            owner: None,
            init: None,
            by_ref: false,
            volatile: i == 2,
            persistent: false,
            even: false,
            static_in: None,
            ctype: None,
        };
        let s = |st: St| S { st, span: Default::default() };
        let one = |v: usize, ty: Ty| Place { base: Base::Var(v), off: 0, bit: None, idx: None, dbit: None, ty };
        let ld = |v: usize| Ex::new(ExK::Load(one(v, WORD)), 16, false);
        let bin = |k: BinKind, a: Ex, b: Ex| Ex::new(ExK::Bin(k, Box::new(a), Box::new(b)), 16, false);
        // (A * B) + (B * A) * A: the first product is kept in a temporary while the second is made
        let sum = bin(BinKind::Add, bin(BinKind::Mul, ld(0), ld(1)), bin(BinKind::Mul, bin(BinKind::Mul, ld(1), ld(0)), ld(0)));
        let body = vec![s(St::Assign(one(2, WORD), sum))];
        let main = Func {
            asm: "main".into(),
            name: "main".into(),
            params: vec![],
            result: None,
            body,
            span: Default::default(),
            reg: false,
            no_inline: true,
        };
        let p = Program {
            exported: Default::default(),
            reserved: Vec::new(),
            has_int24: false,
            odd_elems: false,
            core_pointers: false,
            flash_small: false,
            narrowed: Vec::new(),
            flash_pool: false,
            seek_sum: false,
            structs: Default::default(),
            vars: vec![var(0, "A", WORD, 2), var(1, "B", WORD, 2), var(2, "SINK", WORD, 2)],
            funcs: vec![],
            flash: vec![],
            fixed: vec![],
            powerup: false,
            main,
            label_names: vec![],
            device: String::new(),
            clock_mhz: 64.0,
            config: vec![],
            edata: vec![],
            isrs: vec![],
            ivt: vec![],
            n_saves: 0,
            isr_shadow: true,
            isr_callees: false,
            fetch_nop: true,
            speed: false,
        };
        for debug in [false, true] {
            let tgt = Target {
                ram: vec![(0x100, 0x400)],
                access: (0, 0x60),
                access_sfr: (0xf60, 0x1000),
                sfr: Default::default(),
                hw_context: false,
                ipen: None,
                prog_bytes: 0x8000,
                data_top: 0x1000,
                hw_stack: 31,
                soft_stack: None,
                linked_modules: false,
                stkovf: None,
                opt: false,
                keep_vars: true,
                debug_files: if debug { vec!["t.c".into()] } else { vec![] },
                pic16: None,
                dspic: None,
            };
            let g = generate(&p, &tgt);
            assert!(g.errors.is_empty(), "debug={debug}: {:?}", g.errors);
            let text = &g.out.text;
            let globals: Vec<&str> = text.lines().filter_map(|l| l.strip_prefix("GLOBAL ")).flat_map(|l| l.split(", ")).collect();
            let defined: Vec<&str> = text
                .lines()
                .filter_map(|l| l.split_once(" equ ").map(|(n, _)| n))
                .filter(|n| !n.starts_with("__A") && !n.starts_with("__B") && !n.starts_with("__C") && !n.starts_with("__D"))
                .collect();
            assert!(
                defined.iter().any(|n| !["A", "B", "SINK"].contains(n)),
                "debug={debug}: no object of the compiler's own: {defined:?}\n{text}"
            );
            for n in defined {
                assert!(globals.contains(&n), "debug={debug}: {n} is not global\n{text}");
            }
        }
    }
}
