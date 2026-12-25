//! Enhanced mid-range (PIC16F1xxxx) code generator: IR in, pic-as assembly out.
//!
//! The same IR as the PIC18 generator, a simpler strategy. Facts are in `docs/FACTS-16F1714x.md`.
//!
//! Value model. An expression of 8 bits is evaluated into `WREG`, a wider one into the accumulator
//! `__A0..__A3` (little endian). `__B`, `__C` and `__D` are the second operand, the remainder or
//! product and the counter of the multiply, divide and shift helpers. All four sit in common RAM
//! (visible from every bank, so they never need a bank select). Every routine owns a temporary area
//! in its static frame for the partial results that must survive the evaluation of another operand.
//!
//! Memory. RAM is 80-byte blocks, one per bank (offsets 20h..6Fh), plus 16 bytes of common RAM. Direct
//! operands carry 7 address bits, so `movlb` selects the bank first; the generator remembers the bank it
//! selected (`bsr`) and forgets it at every label and call. Objects over 80 bytes are laid out across
//! consecutive banks, which the linear data memory (FSR 2000h up) shows as one run of bytes; they are
//! reached through an FSR. Indirect access uses `moviw`/`movwi` with FSR0 (and FSR1 for copies).
//!
//! Code. `call` and `goto` carry 11 address bits. Multipage code selects PCLATH before each; tables alone
//! do not require selections when all executable code stays in the reset page and the latch is untouched.
//! The core has no conditional branches, only flag tests that skip, and no `N`/`OV` flags: a signed
//! comparison flips the sign bit of both operands and compares unsigned.

use crate::asm::{Assembled, Cc, Item, assemble16};
use crate::codegen::{Generated, Layout, Obj, Output, Target, independent};
use crate::diag::Span;
use crate::fxhash::{HashMap, HashSet};
use crate::ir::*;
use std::collections::BTreeSet;

const SCRATCH: [&str; 4] = ["A", "B", "C", "D"];

mod emit;
mod expr;
pub(crate) use expr::low8;
mod banks;
mod float;
mod helpers;
pub(crate) mod layout;
mod paging;
mod stmt;

pub use layout::{plan_layout16, ram_ranges16};

/// A run of data memory starting at byte `off` of a symbol: the symbol written to the assembly and the data address of
/// the symbol itself (known once the layout is).
#[derive(Clone, Debug)]
pub(crate) struct Mem {
    pub sym: String,
    pub base: Option<u32>,
    pub off: u32,
    /// The bytes are program data in banked RAM, which a large object lays across banks (see `layout`); a fixed
    /// register or common RAM is plain `base + off`.
    pub lin: bool,
}

impl Mem {
    /// Data address of this byte (an object that crosses banks is not contiguous in data addresses).
    pub fn addr(&self) -> Option<u32> {
        self.base.map(|a| if self.lin { layout::phys_off(a, self.off) } else { a + self.off })
    }
    pub fn at(&self, k: u32) -> Mem {
        Mem { off: self.off + k, ..self.clone() }
    }
    /// The operand text: the symbol plus offset, or the plain address when the bytes are not contiguous.
    pub fn text(&self) -> String {
        match (self.base, self.addr()) {
            (Some(b), Some(a)) if self.lin && a != b + self.off => format!("0x{a:03X}"),
            _ if self.off == 0 => self.sym.clone(),
            _ => format!("{}+{}", self.sym, self.off),
        }
    }
}

/// A source byte of an operation.
#[derive(Clone, Debug)]
pub(crate) enum Sb {
    K(u8),
    M(Mem),
}

/// A whole operand of the byte-wise operations: a constant, memory, or memory zero-extended.
#[derive(Clone, Debug)]
pub(crate) enum Opd {
    K(u32),
    M(Mem),
    /// A memory operand of the given number of bytes, zero-extended.
    Z(Mem, u32),
}

pub(crate) struct G<'p> {
    pub p: &'p Program,
    pub tgt: &'p Target,
    pub layout: Option<&'p Layout>,
    pub items: Vec<Item>,
    pub bsr: Option<u32>,
    pub lbl: u32,
    pub uses: Vec<u64>,
    pub depth: u32,
    /// How many `block`s the code being generated is inside.
    pub block_depth: u32,
    pub cur: usize,
    pub cur_asm: String,
    pub div_pair: Vec<(Ex, Mem)>,
    pub temp_cur: u32,
    pub temp_max: Vec<u32>,
    pub scratch_max: [u32; 4],
    pub loops: Vec<(String, String)>,
    pub called: BTreeSet<FuncId>,
    pub calls: Vec<BTreeSet<FuncId>>,
    pub helpers: BTreeSet<String>,
    /// Trial policy for signed power-of-two division and whether it was used.
    pub pow2_div: bool,
    pub pow2_div_used: bool,
    pub errors: Vec<(Span, String)>,
    pub span: Span,
    pub nvars: usize,
    pub ranges: Vec<(FuncId, usize, usize)>,
    pub hranges: Vec<(String, usize, usize)>,
    pub save_max: Vec<u32>,
    pub isr_end: Option<String>,
    pub flash_used: BTreeSet<usize>,
    /// A `For` loop walking a Byte or Word array: (array, loop variable, byte offset, stride). While
    /// it is set FSR0 points at that element and `set_fsr(0, ..)` of it emits nothing.
    pub walk: Option<(VarId, VarId, u32, u32)>,
    /// Read-only array walkers held in FSR0 and FSR1 for a straight-line loop.
    pub pair_walk: Vec<(VarId, VarId, u32, u32)>,
    /// The pointer variable and offset FSR0 was last loaded with, and the number of items then (`fsr0_step`).
    pub fsr0_ptr: Option<(VarId, u32, usize)>,
    pub addr_taken: std::collections::HashSet<VarId>,
    /// Scratch bytes in use in the previous round: the size of the registers a handler saves.
    pub isr_scratch: [u32; 4],
    /// Routines each routine calls, as the previous round found out (a `Save` copies the frames of everything its
    /// body can reach).
    pub prev_calls: Vec<BTreeSet<FuncId>>,
    /// `Save` blocks being generated: loop depth at entry and the restore copies.
    pub save_stack: Vec<(usize, Vec<(Mem, Mem)>)>,
    /// `reach[f]`: the routines `f` can reach through one or more calls (from the previous round's call graph).
    pub reach: Vec<BTreeSet<FuncId>>,
    /// The most frame bytes the routines had pushed on the software stack at once (nested recursive calls in one
    /// routine's arguments add up).
    pub soft_max: u32,
    /// Frame bytes the routine being generated has pushed and not yet popped, and the most at any time.
    pub soft_cur: u32,
    pub soft_peak: u32,
    /// In a recursive routine: the label of its shared exit (see `swret_entry`).
    pub swret_end: Option<String>,
    /// Whether any routine keeps its return address on the software stack.
    pub swret_used: bool,
    /// String literals held in program memory, in first-use order (label `__STR<n>`).
    pub lits: Vec<Vec<u8>>,
    /// Initial values the start-up code copies to RAM (label `__IVALS`).
    pub init_table: Vec<u8>,
}

fn reachability(calls: &[BTreeSet<FuncId>]) -> Vec<BTreeSet<FuncId>> {
    (0..calls.len())
        .map(|f| {
            let mut seen: BTreeSet<FuncId> = BTreeSet::new();
            let mut stack: Vec<FuncId> = calls[f].iter().copied().collect();
            while let Some(g) = stack.pop() {
                if seen.insert(g) {
                    stack.extend(calls[g].iter().copied());
                }
            }
            seen
        })
        .collect()
}

pub(crate) fn weight(depth: u32) -> u64 {
    1u64 << (3 * depth.min(6))
}

impl<'p> G<'p> {
    fn new(p: &'p Program, tgt: &'p Target, layout: Option<&'p Layout>, isr_scratch: [u32; 4], prev_calls: Vec<BTreeSet<FuncId>>) -> G<'p> {
        let nf = p.funcs.len();
        G {
            p,
            tgt,
            layout,
            items: Vec::new(),
            bsr: None,
            lbl: 0,
            uses: vec![0; p.vars.len() + 4 + nf + 1],
            depth: 0,
            block_depth: 0,
            cur: nf,
            cur_asm: p.main.asm.clone(),
            div_pair: Vec::new(),
            temp_cur: 0,
            temp_max: vec![0; nf + 1],
            scratch_max: [0; 4],
            loops: Vec::new(),
            called: BTreeSet::new(),
            calls: vec![BTreeSet::new(); nf + 1],
            helpers: BTreeSet::new(),
            pow2_div: false,
            pow2_div_used: false,
            errors: Vec::new(),
            span: Span::default(),
            nvars: p.vars.len(),
            ranges: Vec::new(),
            hranges: Vec::new(),
            save_max: vec![0; p.n_saves + p.isrs.len()],
            isr_end: None,
            flash_used: BTreeSet::new(),
            walk: None,
            pair_walk: Vec::new(),
            fsr0_ptr: None,
            addr_taken: crate::opt::address_taken_vars(p.funcs.iter().map(|f| &f.body[..]).chain([&p.main.body[..]])).into_iter().collect(),
            isr_scratch,
            reach: reachability(&prev_calls),
            prev_calls,
            save_stack: Vec::new(),
            soft_max: 0,
            soft_cur: 0,
            soft_peak: 0,
            swret_end: None,
            swret_used: false,
            lits: Vec::new(),
            init_table: Vec::new(),
        }
    }

    pub fn err(&mut self, msg: impl Into<String>) {
        let m = msg.into();
        if !self.errors.iter().any(|e| e.1 == m) {
            self.errors.push((self.span, m));
        }
    }

    pub fn unsupported(&mut self, what: &str) {
        self.err(format!("{what} is not supported on the enhanced mid-range core yet"));
    }
}

/// Runs one generation pass over the whole program.
fn run_pass<'p>(
    p: &'p Program,
    tgt: &'p Target,
    layout: Option<&'p Layout>,
    isr_scratch: [u32; 4],
    prev_calls: Vec<BTreeSet<FuncId>>,
    pow2_div: bool,
) -> (G<'p>, Vec<Item>) {
    let mut g = G::new(p, tgt, layout, isr_scratch, prev_calls);
    g.pow2_div = pow2_div;
    // PIC16F13145 family, erratum 1.3.1 (DS80001115F p.3): above 16 MHz the first instruction fetched after a Reset, a wake-up or
    // an interrupt can fail on silicon A2 and A3. The work around is a NOP where that fetch happens: at 0000h (the code starts at
    // 0001h) and, as the same fetch happens on entering the handler, at 0004h. `#option FetchNop = false` removes them (silicon A4).
    let fetch_nop = p.fetch_nop && p.clock_mhz > 16.0 && p.device.starts_with("PIC16F131");
    // Vectors: reset at 0, the single interrupt vector at 4 (hardware saves WREG, STATUS, BSR, FSRs and PCLATH).
    if fetch_nop {
        g.ins("nop");
    }
    if p.powerup {
        g.items.push(Item::Keep(true));
        g.ins("pagesel powerup");
        g.ins("goto powerup");
        g.items.push(Item::Keep(false));
    }
    if !p.isrs.is_empty() {
        if !p.powerup {
            g.items.push(Item::Br(Cc::Always, "__reset".into()));
        }
        g.items.push(Item::Org(4));
        if fetch_nop {
            g.ins("nop");
        }
        g.gen_isr(0);
    }
    g.cur = p.funcs.len();
    g.cur_asm = p.main.asm.clone();
    g.temp_cur = 0;
    g.depth = 0;
    g.bsr = None;
    // where XC8's `powerup` routine returns to (`goto start`): the start-up code itself, so that only the jump to the routine
    // has to fit below the interrupt vector
    if p.powerup {
        g.items.push(Item::Keep(true));
        g.label("start");
        g.items.push(Item::Keep(false));
    }
    g.label("__reset");
    g.runtime_marker();
    match g.startup() {
        // the stores the start-up code has made as a copy from program memory are left out of the body
        Some((skip, keep)) => {
            g.block(&keep);
            g.block(&p.main.body[skip..]);
        }
        None => g.block(&p.main.body),
    }
    g.label("__halt");
    g.br(Cc::Always, "__halt");
    let mut done: BTreeSet<FuncId> = BTreeSet::new();
    loop {
        let next = g.called.iter().find(|f| !done.contains(f)).copied();
        let Some(f) = next else { break };
        done.insert(f);
        let func = &p.funcs[f];
        g.cur = f;
        g.cur_asm = func.asm.clone();
        g.temp_cur = 0;
        g.depth = 0;
        g.bsr = None;
        g.items.push(Item::Comment(format!("Sub/Function {}", func.name)));
        let start = g.items.len();
        g.label(&func.asm);
        g.soft_cur = 0;
        g.soft_peak = 0;
        let swret = g.reach[f].contains(&f);
        if swret && let Some(e) = crate::codegen::asm_return_in_recursive(p, f) {
            g.span = func.span;
            g.err(e);
        }
        g.line_marker(func.span);
        let check = if swret { Some(g.swret_entry()) } else { None };
        match (func.reg, func.name.as_str()) {
            (true, "__fadd") => g.emit_fadd(),
            (true, "__fmul") => g.emit_fmul(),
            (true, "__fdiv") => g.emit_fdiv(),
            _ => g.block(&func.body),
        }
        if let Some(at) = check {
            g.swret_exit(at);
        }
        g.ranges.push((f, start, g.items.len()));
    }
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
    g.runtime_marker();
    // String literals, each Null-terminated, one `retlw` per byte like the constant tables.
    let lits = g.lits.clone();
    for (n, lit) in lits.iter().enumerate() {
        let mut bytes = lit.clone();
        bytes.push(0);
        g.items.push(Item::Label(format!("__STR{n}")));
        g.items.push(Item::Data(bytes));
    }
    // The initial values the start-up code copies, one `retlw` per byte as well.
    if !g.init_table.is_empty() {
        g.items.push(Item::Label(stmt::INIT_TABLE.into()));
        let table = std::mem::take(&mut g.init_table);
        g.items.push(Item::Data(table));
    }
    // Constant tables: one `retlw` per byte, so FSR reads see the byte in the low 8 bits of the word.
    for f in p.flash.iter().filter(|f| f.alias.is_none()) {
        g.items.push(Item::Label(f.asm.clone()));
        g.items.push(Item::Data(f.bytes.clone()));
    }
    let items = std::mem::take(&mut g.items);
    (g, items)
}

/// Levels of the hardware return stack the program can use at once: the deepest chain of calls from the
/// main program or the interrupt handler (which adds one level on top of the main chain).
fn stack_depth(g: &G, items: &[Item]) -> u32 {
    fn callees(items: &[Item], s: usize, e: usize) -> Vec<String> {
        // A call to a label inside the routine is a `GoSub`; `gosub_levels` counts those.
        let inside = |t: &str| items[s + 1..e].iter().any(|b| matches!(b, Item::Label(l) if l == t));
        items[s..e]
            .iter()
            .filter_map(|it| match it {
                Item::Call(t) if inside(t) => None,
                Item::Call(t) => Some(t.clone()),
                Item::Raw(t) | Item::Ins(t) => {
                    let t = t.split(';').next().unwrap_or("").trim();
                    let mut w = t.split_whitespace();
                    let m = w.next()?.to_ascii_lowercase();
                    (m == "call" || m == "fcall").then(|| w.next().map(|x| x.to_string())).flatten()
                }
                _ => None,
            })
            .collect()
    }
    let mut bodies: HashMap<String, (usize, usize)> = HashMap::default();
    for (f, s, e) in &g.ranges {
        bodies.insert(g.p.funcs[*f].asm.clone(), (*s, *e));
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
    let mut isr = 0;
    for (f, s, e) in &g.ranges {
        if g.p.isrs.iter().any(|x| x.0 == *f) {
            isr = isr.max(
                1 + callees(items, *s, *e).iter().map(|c| 1 + depth(c, items, &bodies, &mut memo, &mut Vec::new())).max().unwrap_or(0)
                    + gosub_levels(items, *s, *e, &bodies),
            );
        }
    }
    main + isr
}

/// Generates code for `p`. A global that is only ever stored to (a `For` variable nobody reads) keeps its RAM and
/// its start-up zeroing if the stores stay in the program, so when `opt::without_write_only` finds such globals the
/// program is generated again without those stores (kept only if it is not larger).
pub fn generate(p: &Program, tgt: &Target) -> Generated {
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
    ] {
        if let Some(q) = pass(storage.as_ref().unwrap_or(p), tgt) {
            let candidate = generate_base(&q, tgt);
            if candidate.errors.is_empty()
                && candidate.out.words <= g.out.words
                && crate::codegen::occupied_ram(&candidate, true) <= crate::codegen::occupied_ram(&g, true)
            {
                g = candidate;
                storage = Some(q);
            }
        }
    }
    g
}

fn generate_base(p: &Program, tgt: &Target) -> Generated {
    let g = generate_inner(p, tgt);
    if !g.errors.is_empty() || !tgt.opt || tgt.keep_vars {
        return g;
    }
    let names: std::collections::HashSet<String> = p.vars.iter().filter(|v| v.kind == VarKind::Global).map(|v| v.asm.clone()).collect();
    if let Some(p2) = crate::opt::without_write_only(p, &names) {
        let g2 = generate_inner(&p2, tgt);
        if g2.errors.is_empty() && g2.out.words <= g.out.words {
            return g2;
        }
    }
    g
}

fn generate_inner(p: &Program, tgt: &Target) -> Generated {
    let (candidate, used) = generate_banked(p, tgt, tgt.opt);
    if !used || p.speed {
        return candidate;
    }
    // A general divider may still be needed elsewhere. Keep the specialization
    // only when final layout, paging and scratch allocation do not grow.
    let (baseline, _) = generate_banked(p, tgt, false);
    if candidate.errors.is_empty()
        && (!baseline.errors.is_empty()
            || (candidate.out.words <= baseline.out.words
                && crate::codegen::occupied_ram(&candidate, true) <= crate::codegen::occupied_ram(&baseline, true)))
    {
        candidate
    } else {
        baseline
    }
}

fn generate_banked(p: &Program, tgt: &Target, pow2_div: bool) -> (Generated, bool) {
    let (baseline, used) = generate_placed(p, tgt, false, pow2_div);
    if !tgt.opt || !baseline.errors.is_empty() || baseline.objs.len() > 512 {
        return (baseline, used);
    }
    let banks: HashSet<u32> = baseline
        .objs
        .iter()
        .zip(&baseline.layout.addr)
        .filter(|(o, _)| !o.force_access && o.bytes <= 80)
        .filter_map(|(_, a)| a.filter(|&a| layout::lin(a).is_some()).map(|a| a >> 7))
        .collect();
    if banks.is_empty() {
        return (baseline, used);
    }
    let (candidate, _) = generate_placed(p, tgt, true, pow2_div);
    // Frames that share bytes in one bank may not in two: more RAM is taken only while the part has plenty, and never from
    // the software stack, which may be all that was left free.
    let stack = |g: &Generated| {
        g.objs.iter().position(|o| o.name == "__SWSTK").map_or(0, |k| if g.layout.addr[k].is_some() { g.objs[k].bytes as usize } else { 0 })
    };
    let taken = |g: &Generated| crate::codegen::occupied_ram(g, true) - stack(g);
    let (more, less) = (taken(&candidate), taken(&baseline));
    let ram: u32 = tgt.pic16.iter().flat_map(|m| &m.gpr).map(|&(s, e)| e - s).sum();
    if candidate.errors.is_empty()
        && candidate.out.words < baseline.out.words
        && stack(&candidate) >= stack(&baseline)
        && (more <= less || 2 * more as u32 <= ram)
    {
        (candidate, used)
    } else {
        (baseline, used)
    }
}

/// `generate_laid`, laid out again when objects turn out to be unused and that takes less RAM.
fn generate_placed(p: &Program, tgt: &Target, affinity: bool, pow2_div: bool) -> (Generated, bool) {
    let (g, used, idle) = generate_laid(p, tgt, affinity, pow2_div, &Default::default());
    if idle.is_empty() || !g.errors.is_empty() {
        return (g, used);
    }
    let (g2, used2, _) = generate_laid(p, tgt, affinity, pow2_div, &idle);
    if g2.errors.is_empty()
        && g2.out.words <= g.out.words
        && crate::codegen::occupied_ram(&g2, true) < crate::codegen::occupied_ram(&g, true)
    {
        (g2, used2)
    } else {
        (g, used)
    }
}

/// `idle`: the objects found unused (`codegen::drop_idle`), which the layout places last.
fn generate_laid(
    p: &Program,
    tgt: &Target,
    affinity: bool,
    pow2_div: bool,
    idle: &crate::fxhash::HashSet<usize>,
) -> (Generated, bool, crate::fxhash::HashSet<usize>) {
    let mem = tgt.pic16.as_ref().expect("the PIC16 generator needs the enhanced mid-range memory description");
    // RAM taken by objects placed with `__at` is not for the compiler's own objects.
    let mem_with_reserved = crate::codegen::Pic16Mem { reserved: p.reserved.clone(), ..mem.clone() };
    let mem = &mem_with_reserved;
    let nvars = p.vars.len();
    let nf = p.funcs.len();
    // What this core does not have: interrupt priorities (one vector).
    // Each error points at the declaration it is about (the routine's span), not at 0:0.
    let at = |f: FuncId| p.funcs[f].span;
    let mut unsupported: Vec<(Span, String)> = Vec::new();
    // The first handler in the source is the one kept; each later one is reported.
    let mut handlers: Vec<Span> = p.isrs.iter().map(|&(f, _)| at(f)).collect();
    handlers.sort_by_key(|s| (s.file, s.line, s.col));
    for &s in handlers.iter().skip(1) {
        unsupported.push((
            s,
            "the enhanced mid-range core has a single interrupt vector, so a program can have one Interrupt handler".to_string(),
        ));
    }
    for &(f, l) in &p.isrs {
        if l != Level::Single {
            unsupported.push((at(f), "the enhanced mid-range core has no interrupt priorities; leave out ipLow/ipHigh".to_string()));
        }
    }
    if !unsupported.is_empty() {
        return (
            Generated {
                out: Output { text: String::new(), words: 0, labels: HashMap::default(), func_words: vec![] },
                stack_levels: 0,
                objs: vec![],
                layout: Layout::default(),
                errors: unsupported,
                debug: Default::default(),
            },
            false,
            Default::default(),
        );
    }
    let (g1, items1) = run_pass(p, tgt, None, [0; 4], vec![BTreeSet::new(); nf + 1], pow2_div);
    let pow2_div_used = g1.pow2_div_used;
    let mut calls = g1.calls.clone();
    let mut soft = g1.soft_max;
    let mut swret = g1.swret_used;
    let mut uses = g1.uses.clone();
    let mut scratch = g1.scratch_max;
    let mut temps = g1.temp_max.clone();
    let mut save_bytes = vec![0u32; p.n_saves + p.isrs.len()];
    let mut isr_mask = vec![false; nf + 1];
    for &(f, _) in &p.isrs {
        isr_mask[f] = true;
    }
    let all_calls = crate::codegen::with_indirect_calls(p, &g1.calls);
    if p.isr_callees {
        // What a handler reaches runs whenever the interrupt comes, so its frame is kept apart from every other (as on
        // the PIC18): a routine of the main line that shares those bytes would be overwritten in the middle of a statement.
        for &(h, _) in &p.isrs {
            for c in crate::codegen::reach_unsaved(p, &all_calls, h) {
                isr_mask[c] = true;
            }
        }
    }
    let indep = independent(&all_calls, &isr_mask);
    let pass1_errors = g1.errors.clone();
    drop(g1);
    let mut errors: Vec<(Span, String)> = Vec::new();
    if p.isr_callees {
        // ... and it may not also run in the main line or under another handler: one frame cannot serve two at once. The
        // copying of shared routines (`duplicate_for_interrupts`) should have made this unreachable; if it did not, this
        // says so (as the PIC18 and dsPIC generators do) rather than letting the two overwrite each other.
        let main = nf;
        let mut owners: Vec<Vec<usize>> = vec![Vec::new(); nf + 1];
        for (k, &(h, _)) in p.isrs.iter().enumerate() {
            for c in crate::codegen::reach_unsaved(p, &all_calls, h) {
                owners[c].push(k);
            }
        }
        let from_main = crate::codegen::reach_from(&all_calls, main);
        for (c, o) in owners.iter().enumerate().take(nf) {
            if !o.is_empty() && (from_main.contains(&c) || o.len() > 1) {
                let msg = crate::codegen::shared_with_isr(&p.funcs[c].name, o.len() > 1);
                if !errors.iter().any(|(_, m)| *m == msg) {
                    errors.push((p.funcs[c].span, msg));
                }
            }
        }
    }
    let mut result = None;
    for _round in 0..6 {
        let mut objs: Vec<Obj> = Vec::new();
        for (i, v) in p.vars.iter().enumerate() {
            objs.push(Obj {
                name: v.asm.clone(),
                bytes: if uses[i] > 0 { v.bytes } else { 0 },
                weight: if idle.contains(&i) { 0 } else { uses[i] },
                force_access: false,
                zero: true,
                owner: v.owner,
                addressed: false,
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
        for f in 0..=nf {
            let asm = if f < nf { p.funcs[f].asm.clone() } else { p.main.asm.clone() };
            objs.push(Obj {
                name: format!("{asm}__TMP"),
                bytes: temps[f],
                weight: if idle.contains(&(nvars + 4 + f)) { 0 } else { uses[nvars + 4 + f] },
                force_access: false,
                zero: false,
                owner: if f < nf { Some(f) } else { None },
                addressed: false,
            });
        }
        for (k, &n) in save_bytes.iter().enumerate() {
            let name = if k < p.n_saves { format!("__SAV{k}") } else { format!("__ISV{}", k - p.n_saves) };
            objs.push(Obj { name, bytes: n, weight: 0, force_access: false, zero: false, owner: None, addressed: false });
        }
        // The software stack for the frames and return addresses of recursive routines (two bytes of return address and
        // at most `soft` bytes of frames a level), and its pointer (common RAM). Unsized, it takes the largest run of
        // banked RAM left free (`layout::grow_soft_stack`).
        let sw_bytes = match (swret, tgt.soft_stack) {
            (false, _) => 0,
            (true, Some(n)) => n,
            (true, None) => soft + 2,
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
        objs.push(Obj {
            name: "__SSP".into(),
            bytes: if swret { 2 } else { 0 },
            weight: u64::MAX,
            force_access: true,
            zero: false,
            owner: None,
            addressed: false,
        });
        let grows = swret && tgt.soft_stack.is_none();
        let planned = match (affinity, grows) {
            (true, true) => layout::plan_affinity_below_stack(&mut objs, mem, &indep, &items1, &tgt.sfr),
            (true, false) => layout::plan_affinity(&objs, mem, &indep, &items1, &tgt.sfr),
            (false, _) => plan_layout16(&objs, mem, &indep),
        };
        let layout = match planned {
            Ok(mut l) => {
                if grows && !affinity {
                    layout::grow_soft_stack(&mut l, &mut objs, mem);
                }
                l
            }
            Err(e) => {
                errors.push((Span::default(), e));
                Layout { addr: vec![None; objs.len()], size: vec![0; objs.len()] }
            }
        };
        let (g2, items) = run_pass(p, tgt, Some(&layout), scratch, calls.clone(), pow2_div);
        let grew = (0..4).any(|r| g2.scratch_max[r] > scratch[r])
            || (0..temps.len()).any(|f| g2.temp_max[f] > temps[f])
            || (0..nvars).any(|i| g2.uses[i] > 0 && uses[i] == 0)
            || (0..save_bytes.len()).any(|k| g2.save_max[k] > save_bytes[k])
            || g2.soft_max > soft
            || (g2.swret_used && !swret);
        let calls_changed = g2.calls != calls;
        if calls_changed {
            calls = g2.calls.clone();
        }
        soft = soft.max(g2.soft_max);
        swret |= g2.swret_used;
        if grew || calls_changed {
            for k in 0..save_bytes.len() {
                save_bytes[k] = save_bytes[k].max(g2.save_max[k]);
            }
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
        errors.extend(g2.errors.iter().cloned());
        let levels = stack_depth(&g2, &items);
        let helpers: Vec<String> = g2.helpers.iter().cloned().collect();
        // A recursive routine's entry and exit work on its own return address, so it stays a routine.
        let mut keep_mask = isr_mask.clone();
        for f in 0..nf {
            keep_mask[f] |= g2.reach[f].contains(&f);
        }
        let mut ranges = crate::codegen::inlinable_ranges(p, &keep_mask, &g2.ranges);
        ranges.extend(g2.hranges.iter().cloned());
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
            pow2_div_used,
            Default::default(),
        );
    };
    let items = if tgt.opt {
        let items = crate::codegen::inline_single_calls(items, ranges);
        let mut plain: HashMap<String, (u32, u32)> = HashMap::default();
        for (i, o) in objs.iter().enumerate() {
            if let Some(a) = layout.addr[i]
                && !(i < nvars && p.vars[i].volatile)
            {
                let name = if i >= nvars && i < nvars + 4 { format!("__{}0", SCRATCH[i - nvars]) } else { o.name.clone() };
                plain.insert(name, (a, o.bytes));
            }
        }
        // Variables another flow of control can see; with raw assembly in a handler, every variable.
        let shared: HashSet<String> = match crate::opt::interrupt_vars(p) {
            Some(vs) => objs.iter().enumerate().filter(|(i, _)| *i < nvars && vs.contains(i)).map(|(_, o)| o.name.clone()).collect(),
            None => plain.keys().cloned().collect(),
        };
        let items = crate::peephole::optimise16(
            items,
            &crate::peephole::Env {
                plain,
                access: (0, 0),
                access_sfr: (0, 0),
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
                zero_abs: false,
                speed: p.speed,
                closed_entries: None,
                volatile: Default::default(),
                held: p.held_vars().into_iter().map(|v| p.vars[v].asm.clone()).collect(),
                results: p.funcs.iter().filter_map(|f| f.result).map(|v| p.vars[v].asm.clone()).collect(),
            },
        );
        banks::tidy(items, tgt.linked_modules)
    } else {
        items
    };
    let idle_found = if tgt.opt { crate::codegen::drop_idle(p, &items, &objs, &mut layout, nvars + 4, nf + 1) } else { Default::default() };
    let build = |items: &[Item]| -> Assembled {
        let mut asmd: Assembled = assemble16(items, 0, false);
        let multipage = asmd.words > 2048 && !(tgt.opt && paging::reset_page(items, &asmd, p, tgt, &objs, &layout));
        if multipage {
            asmd = if tgt.opt && paging::trackable(items, p, tgt, &objs, &layout) {
                crate::asm::assemble16_tracked(items, 0)
            } else {
                assemble16(items, 0, true)
            };
        }
        asmd
    };
    // Repeated instruction runs into shared blocks, kept only when the whole image (with its paging) is smaller. A run
    // that does not end in a call costs a hardware-stack level while it runs, so those need three levels to spare.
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
    let ram_addr = |o: &str| crate::codegen::operand_addr(o, &ram_at).filter(|_| !o.starts_with(|c: char| c.is_ascii_digit()));
    let ram = crate::outline::rows::Ram { core: crate::outline::Core::Pic16, addr: &ram_addr, copy: "", outside: tgt.linked_modules };
    let share = |items: &[Item]| -> (u32, Vec<Item>) {
        let as_is = (build(items).words, items.to_vec());
        if !tgt.opt || p.speed {
            return as_is;
        }
        let plain = stack_levels + 3 <= tgt.hw_stack;
        // With rows of bytes as calls too (`outline::rows`), where a block can be used inside one: two levels at a time. The
        // pointer reaches the bytes in any bank, so the bank selected for a row may be one nothing needs now.
        let mut programs = vec![items.to_vec()];
        if stack_levels + 6 <= tgt.hw_stack {
            let rows = crate::outline::rows::share_rows(items, &ram);
            programs.extend(rows.into_iter().map(|i| banks::tidy(i, tgt.linked_modules)));
        }
        let words = |items: &[Item]| build(items).words;
        let out = crate::outline::smallest_way(
            programs,
            words,
            |items, price, first_pick| crate::outline::outline_core(items.to_vec(), plain, price, first_pick, crate::outline::Core::Pic16),
            |out| out,
        );
        let shared = crate::outline::endings::merge_when_smaller(out, crate::outline::Core::Pic16, &words);
        if shared.0 < as_is.0 { shared } else { as_is }
    };
    // An index into a table that lies in one page needs no carry; the smaller image is kept, as on the PIC18.
    let items = match if tgt.opt && !tgt.linked_modules { crate::tables::drop_index_carry16(&items) } else { None } {
        Some((alt, need)) => {
            let ((_, alt), (words, plain)) = crate::opt::both(|| share(&alt), || share(&items));
            match crate::tables::in_page16(alt, &need, &|v| build(v).labels) {
                Some(alt) if build(&alt).words < words => alt,
                _ => plain,
            }
        }
        None => share(&items).1,
    };
    let mut asmd = build(&items);
    // Tables that hold addresses of other tables (`FlashObj::relocs`): a word of the table holds one byte of the address
    // as the FSR reads it (the word address, with bit 15 set). The sizes are fixed, so the layout is the same again.
    if p.flash.iter().any(|f| f.has_addresses()) {
        let mut items = items;
        for (t, f) in p.flash.iter().enumerate().filter(|(_, f)| f.alias.is_none() && f.has_addresses()) {
            let Some(at) = items.iter().position(|it| matches!(it, Item::Label(n) if *n == f.asm)) else { continue };
            let Some(Item::Data(bytes)) = items.get_mut(at + 1) else { continue };
            p.write_held(t, bytes, &|v| layout.addr[v].map(expr::fsr_addr));
            for &(off, t, toff) in &f.relocs {
                let (m, o) = p.flash[t].alias.unwrap_or((t, 0));
                let Some(&w) = asmd.labels.get(&p.flash[m].asm) else { continue };
                let addr = w + o + toff;
                bytes[off as usize] = addr as u8;
                bytes[off as usize + 1] = ((addr >> 8) & 0x7F) as u8 | 0x80;
                bytes[off as usize + 2] = 0;
            }
        }
        asmd = build(&items);
    }
    let mut text = String::new();
    text.push_str(&format!("; cpic output for {}\n", p.device));
    text.push_str("#include <xc.inc>\n\n");
    if p.powerup {
        text.push_str("GLOBAL powerup, start\n");
    }
    for (name, _, v) in &p.config {
        text.push_str(&format!("CONFIG {name} = 0x{v:04X}\n"));
    }
    text.push_str(&p.edata_asm(2));
    match p.fixed_asm(2, asmd.words) {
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
    text.push_str("\nPSECT code,class=CODE,abs,delta=2\n    ORG 0x0000\n");
    for l in &asmd.lines {
        text.push_str(l);
        text.push('\n');
    }
    // Label table for tools (simulator harness): word addresses of the non-local labels.
    let mut syms: Vec<(&String, &u32)> = asmd.labels.iter().filter(|(k, _)| !k.starts_with("_L")).collect();
    syms.sort();
    for (k, v) in syms {
        text.push_str(&format!(";SYM {k} 0x{:04X}\n", v));
    }
    text.push_str("    END __reset\n");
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
    // String literals and constant tables follow the code: one entry, not part of the routine before them.
    let data_at = ["__STR0", stmt::INIT_TABLE]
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
    if asmd.words > mem.prog_words {
        errors.push((
            Span::default(),
            format!("the program needs {} words of program memory but the device has {}", asmd.words, mem.prog_words),
        ));
    }
    let mut debug = crate::dwarf::DebugInfo::default();
    {
        // Word addresses throughout: the units of the program counter on this core.
        debug.end = asmd.words;
        let mut bounds: Vec<u32> = starts.iter().map(|s| s.1).collect();
        bounds.extend(asmd.labels.get("__reset").copied());
        for (f, _) in &p.isrs {
            bounds.extend(asmd.labels.get(&p.funcs[*f].asm).copied());
        }
        bounds.push(asmd.words);
        let mut scope_of = vec![None; nf];
        for (f, func) in p.funcs.iter().enumerate() {
            if let Some(&low) = asmd.labels.get(&func.asm) {
                let high = bounds.iter().copied().filter(|&b| b > low).min().unwrap_or(asmd.words);
                scope_of[f] = Some(debug.funcs.len());
                debug.funcs.push(crate::dwarf::DFunc { name: func.name.clone(), low, high });
            }
        }
        // an inlined `main`, as on the PIC18
        if let (Some(m), Some(&low), Some(&halt)) =
            (p.funcs.iter().position(|f| f.name == "main"), asmd.labels.get("__reset"), asmd.labels.get("__halt"))
            && scope_of[m].is_none()
        {
            scope_of[m] = Some(debug.funcs.len());
            debug.funcs.push(crate::dwarf::DFunc { name: "main".into(), low, high: halt + 1 });
        }
        if let Some(&h) = asmd.labels.get("__halt") {
            debug.funcs.push(crate::dwarf::DFunc { name: "__halt".into(), low: h, high: h });
        }
        for (i, v) in p.vars.iter().enumerate() {
            let Some(addr) = layout.addr[i] else { continue };
            if v.bytes == 0 || !v.in_debugger() || objs[i].bytes == 0 {
                continue;
            }
            // An object that runs across banks is not one run of data addresses: leave it out.
            if layout::phys_off(addr, v.bytes - 1) != addr + v.bytes - 1 {
                continue;
            }
            let mut name = v.name.clone();
            let scope = match v.owner.or(v.static_in) {
                None => None,
                Some(o) => match scope_of[o] {
                    Some(s) => Some(s),
                    // inlined, as on the PIC18: listed with the globals as `Routine.name`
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
        pow2_div_used,
        idle_found,
    )
}
