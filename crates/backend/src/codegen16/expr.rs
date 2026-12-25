//! Expressions: values in WREG (8 bits) or the accumulator A (wider), conditions as branches.

use super::layout::{lin, phys_off};
use super::*;
use crate::asm::Cc;

/// The expression converted to `w` bits (its own signedness decides how it is extended).
/// A byte expression whose high nibble is known to be clear: `x And m` with `m` below 16.
pub(crate) fn hi_nibble_clear(e: &Ex) -> bool {
    match &e.k {
        ExK::Bin(BinKind::And, x, y) => [x, y].iter().any(|v| v.as_const().is_some_and(|m| m & 0xF0 == 0)),
        _ => false,
    }
}

pub(crate) fn fit(e: &Ex, w: u8) -> Ex {
    if e.w == w {
        e.clone()
    } else if let ExK::Const(v) = e.k {
        // A constant is converted now.
        let v = if e.signed && w > e.w { super::stmt::sign_ext(v, e.w) as u32 } else { v };
        Ex::konst(v, w, e.signed)
    } else {
        Ex::new(ExK::Conv(Box::new(e.clone())), w, e.signed)
    }
}

/// Address an FSR holds for a data byte: linear data memory for banked RAM, the plain address otherwise.
pub(crate) fn fsr_addr(addr: u32) -> u32 {
    match lin(addr) {
        Some(l) => 0x2000 + l,
        None => addr,
    }
}

/// The index of a place as a byte, when the whole index is one: an 8-bit expression, or one widened from 8 bits.
fn byte_index(e: &Ex) -> Option<&Ex> {
    match &e.k {
        ExK::Conv(x) if !x.signed && x.w == 8 => Some(x),
        _ if e.w == 8 => Some(e),
        _ => None,
    }
}

/// The low byte of `e`, built from the low bytes of its operands where the operation allows it (a sum, difference,
/// product, bitwise operation or left shift has a low byte that depends on nothing else); anything else is evaluated
/// whole and narrowed.
pub(crate) fn low8(e: &Ex, vars: &[crate::ir::Var]) -> Ex {
    let bin = |k: BinKind, a: Ex, b: Ex| Ex::new(ExK::Bin(k, Box::new(a), Box::new(b)), 8, false);
    match &e.k {
        ExK::Const(v) => Ex::konst(*v, 8, false),
        _ if e.w == 8 => e.clone(),
        ExK::Conv(x) if x.w >= 8 => low8(x, vars),
        ExK::Bin(k @ (BinKind::Add | BinKind::Sub | BinKind::And | BinKind::Or | BinKind::Xor), a, b) => {
            bin(*k, low8(a, vars), low8(b, vars))
        }
        // A product by a constant that `muldiv` turns into shifts (and an add) rather than a call: a power of two, or
        // two set bits of at most 12 with a variable as the other operand.
        ExK::Bin(BinKind::Mul, a, k)
            if let Some(c) = k.as_const().map(|c| c & 0xFF)
                && let la = low8(a, vars)
                && (c.is_power_of_two() || (c.count_ones() == 2 && c <= 12 && fn_cheap(&la, vars))) =>
        {
            bin(BinKind::Mul, la, Ex::konst(c, 8, false))
        }
        ExK::Bin(BinKind::Shl, a, k) if k.as_const().is_some_and(|k| k < 8) => {
            bin(BinKind::Shl, low8(a, vars), Ex::konst(k.as_const().expect("checked"), 8, false))
        }
        // A shift by a byte that is a masked value below 8 (`1 << (i & 7)`): the low byte shifts in a byte.
        ExK::Bin(BinKind::Shl, a, k) if k.w == 8 && matches!(&k.k, ExK::Bin(BinKind::And, _, m) if m.as_const().is_some_and(|m| m < 8)) => {
            bin(BinKind::Shl, low8(a, vars), (**k).clone())
        }
        ExK::Neg(x) => Ex::new(ExK::Neg(Box::new(low8(x, vars))), 8, false),
        ExK::Com(x) => Ex::new(ExK::Com(Box::new(low8(x, vars))), 8, false),
        // The low byte of a plain variable is read alone (not a volatile one: all of it is read, as written).
        ExK::Load(p) if p.bit.is_none() && p.dbit.is_none() && p.idx.is_none() && matches!(p.base, Base::Var(v) if !vars[v].volatile) => {
            Ex::new(e.k.clone(), 8, e.signed)
        }
        _ => fit(e, 8),
    }
}

impl<'p> G<'p> {
    // ---- places ---------------------------------------------------------------------------

    /// Direct memory for a place without an index (a variable or a fixed register), or None.
    pub fn place_mem(&mut self, p: &Place) -> Option<Mem> {
        if p.idx.is_some() {
            return None;
        }
        match &p.base {
            Base::Var(v) => Some(self.var_mem(*v, p.off)),
            // The pack defines a symbol for each single register but not for the 16-bit pairs (ADACQ, TMR1 ...): a
            // place wider than a byte is written with its address.
            Base::Abs { addr, .. } if p.width() > 8 => {
                Some(Mem { sym: format!("0x{:03X}", addr + p.off), base: Some(addr + p.off), off: 0, lin: false })
            }
            Base::Abs { addr, name } => Some(self.reg_mem(name, *addr, p.off)),
            _ => None,
        }
    }

    /// A variable reached through an FSR by its numeric address never appears by name again: the comment keeps the
    /// peephole from treating its stores as dead.
    fn note_address_taken(&mut self, sym: &str) {
        self.items.push(Item::Comment(format!("address of {sym}")));
    }

    /// Constant data address (as an FSR sees it) of a place with no run-time part.
    pub(crate) fn const_fsr_addr(&mut self, p: &Place) -> Option<u32> {
        match (&p.base, &p.idx) {
            (Base::Var(v), None) => {
                let m = self.var_mem(*v, p.off);
                self.note_address_taken(&m.sym);
                Some(m.addr().map_or(0, fsr_addr))
            }
            (Base::Abs { addr, .. }, None) => Some(phys_off(*addr, p.off)),
            _ => None,
        }
    }

    /// Evaluates `e` as an unsigned 16-bit value into A0:A1.
    pub fn ev_a16(&mut self, e: &Ex) {
        let e16 = fit(&Ex { signed: false, ..e.clone() }, 16);
        self.ev(&e16);
    }

    /// An element of the two-array loop: its pointer stays at the low byte until the loop tail.
    pub fn pair_walk_fsr(&self, p: &Place) -> Option<usize> {
        self.pair_walk.iter().position(|&(arr, iv, off, stride)| crate::codegen::stream_elem(p, iv) == Some((arr, off, 0, stride)))
    }

    /// Points FSR`n` at the first byte of an indirect place. Uses A when the place has a run-time index.
    pub fn set_fsr(&mut self, n: u32, p: &Place) {
        // The element a walking loop is at: FSR0 is there already.
        if n == 0
            && let Some((arr, iv, off, stride)) = self.walk
            && (if stride == 2 { crate::codegen::walk_word_elem(p, iv) } else { crate::codegen::walk_elem(p, iv) }) == Some((arr, off))
        {
            return;
        }
        // A constant index through a pointer is part of the offset.
        if let (Base::Ptr(_), Some(i)) = (&p.base, &p.idx)
            && let Some(k) = i.as_const()
        {
            let q = Place { off: p.off.wrapping_add(k) & 0xFFFF, idx: None, ..p.clone() };
            return self.set_fsr(n, &q);
        }
        let (l, h) = (format!("FSR{n}L"), format!("FSR{n}H"));
        if self.byte_offset_fsr(n, p) {
            return;
        }
        // Scale a widened unsigned Byte directly in the destination pointer. Keep the ninth
        // offset bit: indices 128..255 must not wrap as they would in byte arithmetic.
        if self.tgt.opt
            && let Some(idx) = &p.idx
            && let ExK::Bin(BinKind::Shl, x, k) = &idx.k
            && idx.w == 16
            && k.as_const() == Some(1)
            && let ExK::Conv(x) = &x.k
            && x.w == 8
            && !x.signed
            && let Base::Var(v) = p.base
        {
            self.ev(x);
            self.ins(format!("movwf {l}"));
            self.ins(format!("lslf {l}, f"));
            self.ins(format!("clrf {h}"));
            self.ins(format!("rlf {h}, f"));
            let m = self.var_mem(v, p.off);
            self.note_address_taken(&m.sym);
            self.add_fsr(n, m.addr().map_or(0, fsr_addr));
            return;
        }

        let lo = |me: &mut Self, v: u32| {
            if v == 0 {
                me.ins(format!("clrf {l}"));
            } else {
                me.ins(format!("movlw 0x{v:02X}"));
                me.ins(format!("movwf {l}"));
            }
        };
        let hi = |me: &mut Self, v: u32| {
            if v == 0 {
                me.ins(format!("clrf {h}"));
            } else {
                me.ins(format!("movlw 0x{v:02X}"));
                me.ins(format!("movwf {h}"));
            }
        };
        if let Some(a) = self.const_fsr_addr(p) {
            lo(self, a & 0xFF);
            hi(self, (a >> 8) & 0xFF);
            return;
        }
        // A symbol the assembler resolves: a constant table (its high byte carries bit 7 for program memory).
        let flash = match &p.base {
            Base::Flash(i) | Base::FlashNext(i) => {
                self.flash_used.insert(*i);
                Some(self.p.flash[*i].asm.clone())
            }
            _ => None,
        };
        let ptr = if let Base::Ptr(v) = &p.base { Some(*v) } else { None };
        let sym_off = |s: &str, off: u32| if off == 0 { s.to_string() } else { format!("{s}+{off}") };
        match (&p.idx, flash, ptr) {
            (None, Some(s), _) => {
                self.ins(format!("movlw low {}", sym_off(&s, p.off)));
                self.ins(format!("movwf {l}"));
                self.ins(format!("movlw (high ({})) | 0x80", sym_off(&s, p.off)));
                self.ins(format!("movwf {h}"));
            }
            (None, None, Some(v)) => {
                let m = self.var_mem(v, 0);
                if n == 0
                    && let Some(step) = self.fsr0_step(v, &m.sym, p.off)
                {
                    self.add_fsr(0, step);
                    self.fsr0_ptr = Some((v, p.off, self.items.len()));
                    return;
                }
                self.fop("movf", &m, "w");
                self.ins(format!("movwf {l}"));
                self.fop("movf", &m.at(1), "w");
                self.ins(format!("movwf {h}"));
                self.add_fsr(n, p.off);
                if n == 0 {
                    self.fsr0_ptr = Some((v, p.off, self.items.len()));
                }
            }
            (Some(idx), fl, ptr) if byte_index(idx).is_some() => {
                // A byte index is added to the base address in WREG, with the carry into the high byte.
                self.ev(byte_index(idx).expect("checked"));
                if let Some(s) = fl {
                    let at = sym_off(&s, p.off);
                    self.ins(format!("addlw low {at}"));
                    self.ins(format!("movwf {l}"));
                    self.ins(format!("movlw (high ({at})) | 0x80"));
                    self.ins("btfsc STATUS, 0");
                    self.ins(format!("movlw ((high ({at})) + 1) | 0x80"));
                } else if let Some(v) = ptr {
                    let m = self.var_mem(v, 0);
                    self.fop("addwf", &m, "w");
                    self.ins(format!("movwf {l}"));
                    self.fop("movf", &m.at(1), "w");
                    self.ins("btfsc STATUS, 0");
                    self.fop("incf", &m.at(1), "w");
                } else {
                    let k = match &p.base {
                        Base::Var(v) => {
                            let m = self.var_mem(*v, p.off);
                            self.note_address_taken(&m.sym);
                            m.addr().map_or(0, fsr_addr)
                        }
                        Base::Abs { addr, .. } => phys_off(*addr, p.off),
                        _ => 0,
                    };
                    if k & 0xFF != 0 {
                        self.ins(format!("addlw 0x{:02X}", k & 0xFF));
                    }
                    self.ins(format!("movwf {l}"));
                    self.ins(format!("movlw 0x{:02X}", (k >> 8) & 0xFF));
                    if k & 0xFF != 0 {
                        self.ins("btfsc STATUS, 0");
                        self.ins(format!("movlw 0x{:02X}", ((k >> 8) + 1) & 0xFF));
                    }
                }
                self.ins(format!("movwf {h}"));
                if ptr.is_some() {
                    self.add_fsr(n, p.off);
                }
            }
            (Some(idx), fl, ptr) => {
                self.ev_a16(idx);
                let (a0, a1) = (self.a(0), self.a(1));
                if let Some(s) = fl {
                    self.ins(format!("movlw low {}", sym_off(&s, p.off)));
                    self.ins(format!("addwf {}, w", a0.text()));
                    self.ins(format!("movwf {l}"));
                    self.ins(format!("movlw (high ({})) | 0x80", sym_off(&s, p.off)));
                    self.ins(format!("addwfc {}, w", a1.text()));
                    self.ins(format!("movwf {h}"));
                } else if let Some(v) = ptr {
                    let m = self.var_mem(v, 0);
                    self.fop("movf", &m, "w");
                    self.ins(format!("addwf {}, w", a0.text()));
                    self.ins(format!("movwf {l}"));
                    self.fop("movf", &m.at(1), "w");
                    self.ins(format!("addwfc {}, w", a1.text()));
                    self.ins(format!("movwf {h}"));
                    self.add_fsr(n, p.off);
                } else {
                    let k = match &p.base {
                        Base::Var(v) => {
                            let m = self.var_mem(*v, p.off);
                            self.note_address_taken(&m.sym);
                            m.addr().map_or(0, fsr_addr)
                        }
                        Base::Abs { addr, .. } => phys_off(*addr, p.off),
                        _ => 0,
                    };
                    self.ins(format!("movlw 0x{:02X}", k & 0xFF));
                    self.ins(format!("addwf {}, w", a0.text()));
                    self.ins(format!("movwf {l}"));
                    self.ins(format!("movlw 0x{:02X}", (k >> 8) & 0xFF));
                    self.ins(format!("addwfc {}, w", a1.text()));
                    self.ins(format!("movwf {h}"));
                }
            }
            _ => self.err("this place cannot be reached through a pointer register"),
        }
    }

    /// What to add to FSR0 to get from the pointer in `v` plus the offset it was last loaded with to `v` plus `off`,
    /// when it still holds that: since the load there is only straight-line code that writes neither FSR0 nor `v`.
    fn fsr0_step(&self, v: VarId, sym: &str, off: u32) -> Option<u32> {
        let (held, at, from) = self.fsr0_ptr?;
        let step = off.wrapping_sub(at);
        // A store through a pointer could change `v` itself only if its address is taken.
        if !self.tgt.opt || held != v || !(-32..32).contains(&(step as i32)) || self.p.vars[v].volatile || self.addr_taken.contains(&v) {
            return None;
        }
        let kept = |item: &Item| match item {
            Item::Comment(_) | Item::Fence => true,
            Item::Ins(t) => {
                let t = t.as_str();
                let op = t.split_whitespace().next().unwrap_or("");
                let names_v = t.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_')).any(|w| w == sym);
                !matches!(op, "call" | "callw" | "goto" | "bra" | "brw" | "return" | "retfie" | "retlw" | "reset")
                    && (!t.contains("FSR0") || matches!(op, "moviw" | "movwi") && t.contains('['))
                    && (!names_v || t.ends_with(", w"))
            }
            _ => false,
        };
        self.items.get(from..)?.iter().all(kept).then_some(step)
    }

    /// An element of a variable or constant table of at most 256 bytes, picked by a run-time index: the element lies in
    /// the object (C leaves any other access undefined), so its offset from the start is one byte and only the low byte
    /// of the index is computed. When the object does not cross a 256-byte boundary of the FSR's addresses (a variable
    /// whose address is known), FSR`n`H is that of the object; otherwise the offset (the place's own offset folded in,
    /// so it is the whole offset however the index is signed) is added to the low byte of the start and the carry goes
    /// to the high byte. False, emitting nothing, for any other place.
    fn byte_offset_fsr(&mut self, n: u32, p: &Place) -> bool {
        let Some(idx) = &p.idx else { return false };
        if !self.tgt.opt || p.dbit.is_some() {
            return false;
        }
        // The start as the FSR sees it (a number, or a symbol of program memory), the object's size, and whether its
        // FSR addresses stay inside one 256-byte page.
        // Decided before anything is emitted or counted: the general path does its own.
        let (start, size, one_page) = match &p.base {
            Base::Var(v) if !self.p.vars[*v].by_ref => {
                let size = self.p.vars[*v].bytes;
                match self.layout.and_then(|l| l.addr[*v]) {
                    Some(a) => {
                        let f = fsr_addr(a);
                        (Ok(f), size, size > 0 && f >> 8 == (f + size - 1) >> 8)
                    }
                    None => (Ok(0), size, false),
                }
            }
            Base::Flash(i) => (Err(self.p.flash[*i].asm.clone()), self.p.flash[*i].bytes.len() as u32, false),
            _ => return false,
        };
        if size == 0 || size > 256 {
            return false;
        }
        // An unsigned byte index on an object that may cross a page: the general path below adds it with the carry in
        // as few words.
        if !one_page && byte_index(idx).is_some() {
            return false;
        }
        match &p.base {
            Base::Var(v) => {
                let m = self.var_mem(*v, 0);
                self.note_address_taken(&m.sym);
            }
            Base::Flash(i) => {
                self.flash_used.insert(*i);
            }
            _ => {}
        }
        let (l, h) = (format!("FSR{n}L"), format!("FSR{n}H"));
        let prog = self.p;
        let vars = &prog.vars;
        let off8 = if one_page || p.off == 0 {
            low8(idx, vars)
        } else {
            Ex::new(ExK::Bin(BinKind::Add, Box::new(low8(idx, vars)), Box::new(Ex::konst(p.off, 8, false))), 8, false)
        };
        self.ev(&off8);
        match start {
            Ok(f) if one_page => {
                // Every byte of the object has the high byte of its start; the low byte is that of start + off + index
                // modulo 256, whatever the sign of `off` or of the index.
                let lo = f.wrapping_add(p.off) & 0xFF;
                if lo != 0 {
                    self.ins(format!("addlw 0x{lo:02X}"));
                }
                self.ins(format!("movwf {l}"));
                if (f >> 8) & 0xFF == 0 {
                    self.ins(format!("clrf {h}"));
                } else {
                    self.ins(format!("movlw 0x{:02X}", (f >> 8) & 0xFF));
                    self.ins(format!("movwf {h}"));
                }
            }
            Ok(f) => {
                if f & 0xFF != 0 {
                    self.ins(format!("addlw 0x{:02X}", f & 0xFF));
                }
                self.ins(format!("movwf {l}"));
                self.ins(format!("movlw 0x{:02X}", (f >> 8) & 0xFF));
                if f & 0xFF != 0 {
                    self.ins("btfsc STATUS, 0");
                    self.ins(format!("movlw 0x{:02X}", ((f >> 8) + 1) & 0xFF));
                }
                self.ins(format!("movwf {h}"));
            }
            Err(s) => {
                self.ins(format!("addlw low ({s})"));
                self.ins(format!("movwf {l}"));
                self.ins(format!("movlw (high ({s})) | 0x80"));
                self.ins("btfsc STATUS, 0");
                self.ins(format!("movlw ((high ({s})) + 1) | 0x80"));
                self.ins(format!("movwf {h}"));
            }
        }
        true
    }

    /// FSR`n` += `k`.
    pub fn add_fsr(&mut self, n: u32, k: u32) {
        let k = k as i32;
        if k == 0 {
            return;
        }
        if (-32..32).contains(&k) {
            self.ins(format!("addfsr FSR{n}, {k}"));
        } else {
            self.ins(format!("movlw 0x{:02X}", k & 0xFF));
            self.ins(format!("addwf FSR{n}L, f"));
            self.ins(format!("movlw 0x{:02X}", (k >> 8) & 0xFF));
            self.ins(format!("addwfc FSR{n}H, f"));
        }
    }

    // ---- operands --------------------------------------------------------------------------

    /// True for a constant or a plain variable/register: an operand that needs no evaluation.
    pub fn simple(&self, e: &Ex) -> bool {
        match &e.k {
            ExK::Const(_) => true,
            ExK::Load(p) => !p.indirect() && !p.is_bit() && matches!(p.base, Base::Var(_) | Base::Abs { .. }),
            _ => false,
        }
    }

    /// The expression as an operand of the byte-wise operations. A complex expression is evaluated and
    /// kept in the temporary area (this uses A and WREG, so it comes before the other operand).
    pub fn operand(&mut self, e: &Ex) -> Opd {
        match &e.k {
            ExK::Const(v) => Opd::K(*v),
            ExK::Load(p) if self.simple(e) => Opd::M(self.place_mem(p).expect("simple place")),
            // An unsigned variable widened: the extra bytes are zero, no evaluation needed.
            ExK::Conv(x) if !x.signed && x.w < e.w && self.simple(x) && matches!(x.k, ExK::Load(_)) => {
                let ExK::Load(p) = &x.k else { unreachable!() };
                let m = self.place_mem(p).expect("simple place");
                Opd::Z(m, (x.w / 8) as u32)
            }
            _ => {
                let n = (e.w / 8) as u32;
                self.ev(e);
                let t = self.temp(n);
                self.spill(&t, n, e.w == 8);
                Opd::M(t)
            }
        }
    }

    /// Like [`operand`](Self::operand), for the byte-wise operations that read an operand through `opd_byte`: an
    /// unsigned value widened from fewer bytes is kept at its own width, the rest being zero.
    pub fn operand_nz(&mut self, e: &Ex) -> Opd {
        match &e.k {
            ExK::Conv(x) if !x.signed && x.w < e.w && !self.simple(x) => {
                let n = (x.w / 8) as u32;
                self.ev(x);
                let t = self.temp(n);
                self.spill(&t, n, x.w == 8);
                Opd::Z(t, n)
            }
            _ => self.operand(e),
        }
    }

    /// Stores the value just evaluated (WREG or A) into `t`.
    pub fn spill(&mut self, t: &Mem, n: u32, in_w: bool) {
        if in_w {
            self.fo("movwf", t);
        } else {
            for k in 0..n {
                let a = self.a(k);
                self.fop("movf", &a, "w");
                self.fo("movwf", &t.at(k));
            }
        }
    }

    // ---- values ----------------------------------------------------------------------------

    /// Evaluates `e` into WREG (8 bits) or A (wider).
    pub fn ev(&mut self, e: &Ex) {
        let n = (e.w / 8) as u32;
        if let Some((_, m)) = self.div_pair.iter().find(|(x, _)| x == e).cloned() {
            for i in 0..n {
                self.fop("movf", &m.at(i), "w");
                if n > 1 {
                    let a = self.a(i);
                    self.fo("movwf", &a);
                }
            }
            return;
        }
        match &e.k {
            ExK::Const(v) => {
                if n == 1 {
                    self.ins(format!("movlw 0x{:02X}", v & 0xFF));
                } else {
                    for k in 0..n {
                        let b = (v >> (8 * k)) & 0xFF;
                        let a = self.a(k);
                        if b == 0 {
                            self.fo("clrf", &a);
                        } else {
                            self.ins(format!("movlw 0x{b:02X}"));
                            self.fo("movwf", &a);
                        }
                    }
                }
            }
            ExK::Load(p) => self.load_place(p, e),
            ExK::Abs(x) => self.ev(&crate::expand::abs_expand((**x).clone())),
            ExK::Neg(x) => {
                let x = fit(x, e.w);
                self.ev(&x);
                if n == 1 {
                    self.ins("sublw 0");
                } else {
                    for k in 0..n {
                        let a = self.a(k);
                        self.ins(format!("comf {}, f", a.text()));
                    }
                    let a0 = self.a(0);
                    self.ins(format!("incf {}, f", a0.text()));
                    for k in 1..n {
                        let a = self.a(k);
                        self.ins("btfsc STATUS, 2");
                        self.ins(format!("incf {}, f", a.text()));
                    }
                }
            }
            ExK::Com(x) => {
                let x = fit(x, e.w);
                self.ev(&x);
                if n == 1 {
                    self.ins("xorlw 0xFF");
                } else {
                    for k in 0..n {
                        let a = self.a(k);
                        self.ins(format!("comf {}, f", a.text()));
                    }
                }
            }
            ExK::Bin(k, a, b) => self.bin(*k, a, b, e),
            ExK::Conv(x) => self.conv(x, e),
            ExK::Cmp(..) | ExK::AndAlso(..) | ExK::OrElse(..) | ExK::NotB(..) => {
                let (t, end) = (self.fresh(), self.fresh());
                let start = self.items.len();
                self.cond_jump(e, &t, true);
                // A test that ends in one bit skip or one flag branch sets the value with a skip: `movlw 0` / skip /
                // `movlw 1` (3 words) instead of the branch, `movlw 0`, `bra`, `movlw 1` (5). `movlw` leaves the flags alone.
                let refs = self.items[start..].iter().filter(|i| matches!(i, Item::Br(_, l) | Item::SkipBr(_, l) if *l == t)).count();
                // A skip that tests WREG (`btfsc WREG, 7`) would test the `movlw 0` put before it: not this way.
                let skip = match self.items.last() {
                    Some(Item::SkipBr(op, l)) if *l == t && refs == 1 && !op.to_ascii_uppercase().contains("WREG") => Some(op.clone()),
                    Some(Item::Br(cc, l)) if *l == t && refs == 1 => match cc {
                        Cc::Z => Some("btfsc STATUS, 2".to_string()),
                        Cc::Nz => Some("btfss STATUS, 2".to_string()),
                        Cc::C => Some("btfsc STATUS, 0".to_string()),
                        Cc::Nc => Some("btfss STATUS, 0".to_string()),
                        _ => None,
                    },
                    _ => None,
                };
                if let Some(op) = skip {
                    self.items.pop();
                    self.ins("movlw 0");
                    self.ins(op);
                    self.ins("movlw 1");
                    return;
                }
                self.ins("movlw 0");
                self.br(Cc::Always, &end);
                self.label(&t);
                self.ins("movlw 1");
                self.label(&end);
            }
            ExK::Call(f, args) => {
                let rec = self.recursive_call(*f);
                self.call_func(*f, args, true);
                // A register-call routine leaves its value in A (WREG when it is a byte).
                if self.p.funcs[*f].reg && !rec {
                    return;
                }
                let Some(r) = self.p.funcs[*f].result else {
                    self.err("a routine without a result used as a value");
                    return;
                };
                if rec {
                    // The value is already in A.
                    if n == 1 {
                        let a0 = self.a(0);
                        self.fop("movf", &a0, "w");
                    }
                    return;
                }
                for k in 0..n {
                    let m = self.var_mem(r, k);
                    self.fop("movf", &m, "w");
                    if n > 1 {
                        let a = self.a(k);
                        self.fo("movwf", &a);
                    }
                }
            }
            ExK::Addr(p) => {
                if let Some(a) = self.const_fsr_addr(p) {
                    for (k, v) in [a & 0xFF, (a >> 8) & 0xFF].into_iter().enumerate() {
                        let m = self.a(k as u32);
                        if v == 0 {
                            self.fo("clrf", &m);
                        } else {
                            self.ins(format!("movlw 0x{v:02X}"));
                            self.fo("movwf", &m);
                        }
                    }
                } else {
                    self.set_fsr(0, p);
                    let (a0, a1) = (self.a(0), self.a(1));
                    self.ins("movf FSR0L, w");
                    self.fo("movwf", &a0);
                    self.ins("movf FSR0H, w");
                    self.fo("movwf", &a1);
                }
                for k in 2..n {
                    let m = self.a(k);
                    self.fo("clrf", &m);
                }
            }
            ExK::FuncAddr(f) => {
                self.called.insert(*f);
                self.calls[self.cur].insert(*f);
                let label = self.p.funcs[*f].asm.clone();
                self.word_address(&label, n, false);
            }
            ExK::FlashAddr(i, off) => {
                let label = if *off == 0 { self.p.flash[*i].asm.clone() } else { format!("{}+{off}", self.p.flash[*i].asm) };
                self.word_address(&label, n, true);
            }
            ExK::StrEq(a, b) => {
                let (a, b) = (&self.cat_built(a), &self.cat_built(b));
                let StrSrc::Ram(pa) = a else {
                    self.err("internal: a string comparison needs a variable on the left");
                    return;
                };
                if pa.idx.as_ref().is_some_and(|i| i.uses_fsr()) {
                    self.unsupported("a string element whose index reads an array");
                    return;
                }
                match b {
                    StrSrc::Ram(pb) => {
                        self.set_fsr(1, pb);
                        self.set_fsr(0, pa);
                    }
                    StrSrc::Lit(l) => {
                        self.set_fsr(0, pa);
                        self.point_flash(l);
                    }
                    StrSrc::Char(_) | StrSrc::Cat { .. } => {
                        self.err("internal: a Char in a string comparison");
                        return;
                    }
                }
                self.call_helper("strq1");
            }
        }
    }

    /// The program-memory word address of a label, as a value of `n` bytes in A. With `fsr` it is the address an FSR
    /// reads the byte at (bit 7 of the high byte set, Example 9-2 of DS40002343F): what `AddressOf` of a table gives.
    fn word_address(&mut self, label: &str, n: u32, fsr: bool) {
        let (a0, a1) = (self.a(0), self.a(1));
        self.ins(format!("movlw low ({label})"));
        self.fo("movwf", &a0);
        let flag = if fsr { " | 0x80" } else { "" };
        self.ins(format!("movlw ((({label}) >> 8) & 0x7F){flag}"));
        self.fo("movwf", &a1);
        for k in 2..n {
            let m = self.a(k);
            self.fo("clrf", &m);
        }
    }

    /// Loads the value of a place into WREG or A.
    fn load_place(&mut self, p: &Place, e: &Ex) {
        let n = (e.w / 8) as u32;
        if p.dbit.is_some() {
            self.unsupported("a bit of an array element chosen at run time");
            return;
        }
        if let Some(bit) = p.bit {
            if let Some(m) = self.place_mem(p) {
                self.sel(&m);
                self.ins("movlw 0");
                self.ins(format!("btfsc {}, {bit}", m.text()));
                self.ins("movlw 1");
            } else {
                self.set_fsr(0, p);
                self.ins("movf INDF0, w");
                self.ins(format!("andlw 0x{:02X}", 1u32 << bit));
                self.ins("movlw 0");
                self.ins("btfss STATUS, 2");
                self.ins("movlw 1");
            }
            if n > 1 {
                let a0 = self.a(0);
                self.fo("movwf", &a0);
                for k in 1..n {
                    let m = self.a(k);
                    self.fo("clrf", &m);
                }
            }
            return;
        }
        let pn = p.bytes().min(n);
        if let Some(m) = self.place_mem(p) {
            for k in 0..pn {
                self.fop("movf", &m.at(k), "w");
                if n > 1 {
                    let a = self.a(k);
                    self.fo("movwf", &a);
                }
            }
        } else if matches!(p.base, Base::FlashNext(_)) {
            // Read through the table pointer (FSR1) and step it.
            self.ins("moviw FSR1++");
            if n > 1 {
                let a0 = self.a(0);
                self.fo("movwf", &a0);
                for k in 1..n {
                    let m = self.a(k);
                    self.fo("clrf", &m);
                }
            }
            return;
        } else {
            let fsr = match self.pair_walk_fsr(p) {
                Some(fsr) => fsr,
                None => {
                    self.set_fsr(0, p);
                    0
                }
            };
            for k in 0..pn {
                self.ins(format!("moviw {k}[FSR{fsr}]"));
                if n > 1 {
                    let a = self.a(k);
                    self.fo("movwf", &a);
                }
            }
        }
        // A place narrower than the value (not expected: lowering converts) is zero-extended.
        for k in pn..n {
            let a = self.a(k);
            self.fo("clrf", &a);
        }
    }

    fn conv(&mut self, x: &Ex, e: &Ex) {
        let (sn, dn) = ((x.w / 8) as u32, (e.w / 8) as u32);
        // The low bytes of a plain variable are read alone: a byte that is dropped is not loaded (a read through an
        // FSR cannot be removed afterwards, it might be a register).
        if dn < sn
            && let ExK::Load(pl) = &x.k
            && pl.bit.is_none()
            && pl.dbit.is_none()
            && matches!(pl.base, Base::Flash(_) | Base::Var(_))
            && !matches!(pl.base, Base::Var(v) if self.p.vars[v].volatile)
        {
            self.ev(&Ex { k: x.k.clone(), w: e.w, signed: x.signed });
            return;
        }
        self.ev(x);
        if dn == sn {
            return;
        }
        if dn < sn {
            if dn == 1 {
                let a0 = self.a(0);
                self.fop("movf", &a0, "w");
            }
            return;
        }
        if sn == 1 {
            let a0 = self.a(0);
            self.fo("movwf", &a0);
        }
        if x.signed {
            let top = self.a(sn - 1);
            self.ins("movlw 0");
            self.ins(format!("btfsc {}, 7", top.text()));
            self.ins("movlw 0xFF");
            for k in sn..dn {
                let m = self.a(k);
                self.fo("movwf", &m);
            }
        } else {
            for k in sn..dn {
                let m = self.a(k);
                self.fo("clrf", &m);
            }
        }
    }

    // ---- arithmetic ------------------------------------------------------------------------

    fn bin(&mut self, k: BinKind, a: &Ex, b: &Ex, e: &Ex) {
        match k {
            BinKind::Add | BinKind::Sub | BinKind::And | BinKind::Or | BinKind::Xor => self.alu(k, a, b, e),
            BinKind::Shl | BinKind::Shr => self.shift(k, a, b, e),
            BinKind::Mul | BinKind::Div | BinKind::Mod => self.muldiv(k, a, b, e),
            BinKind::Min | BinKind::Max => self.minmax(k == BinKind::Max, a, b, e),
        }
    }

    /// Unsigned `Min` / `Max`: the compare sets C, then `b` replaces `a` when it wins. A Byte against a constant is a
    /// skip: `movlw k; subwf a,w; movf a,w; btfsc/btfss C; movlw k` for a plain variable (five words), and for any
    /// other `a` (evaluated once into W) `movwf A0; sublw k; movf A0,w; btfss/btfsc C; movlw k`. Wider or non-constant
    /// ones branch over the copy of `b`. Each operand is read once unless reading it twice is harmless ([`reread_safe`]:
    /// not a register, a `Volatile` variable or a call). Signed values use the mask form when that is harmless too.
    ///
    /// [`reread_safe`]: crate::ir::reread_safe
    fn minmax(&mut self, max: bool, a: &Ex, b: &Ex, e: &Ex) {
        let twice_ok = |g: &Self, x: &Ex| crate::ir::reread_safe(&g.p.vars, x);
        if a.signed || b.signed {
            if twice_ok(self, a) && twice_ok(self, b) {
                self.ev(&crate::expand::minmax_expand(max, a.clone(), b.clone()));
                return;
            }
            // Flip the sign bits: the unsigned order of the flipped values is the signed order of the values.
            let n = (e.w / 8) as u32;
            let flip = Ex::konst(0x80u32 << (8 * (n - 1)), e.w, false);
            let fa = Ex::new(ExK::Bin(BinKind::Xor, Box::new(Ex { signed: false, ..a.clone() }), Box::new(flip.clone())), e.w, false);
            let fb = Ex::new(ExK::Bin(BinKind::Xor, Box::new(Ex { signed: false, ..b.clone() }), Box::new(flip.clone())), e.w, false);
            let ue = Ex { signed: false, ..e.clone() };
            self.minmax(max, &fa, &fb, &ue);
            let top = if n == 1 { None } else { Some(self.a(n - 1)) };
            match top {
                None => self.ins("xorlw 0x80"),
                Some(t) => {
                    self.ins("movlw 0x80");
                    self.fop("xorwf", &t, "f");
                }
            }
            return;
        }
        let n = (e.w / 8) as u32;
        if n == 1
            && let Some(k) = b.as_const()
        {
            let k = k & 0xFF;
            if let ExK::Load(p) = &a.k
                && self.simple(a)
                && twice_ok(self, a)
            {
                let am = self.place_mem(p).expect("simple place");
                self.ins(format!("movlw 0x{k:02X}"));
                self.fop("subwf", &am, "w");
                self.fop("movf", &am, "w");
                self.ins(if max { "btfss STATUS, 0" } else { "btfsc STATUS, 0" });
                self.ins(format!("movlw 0x{k:02X}"));
                return;
            }
            self.ev(a);
            let a0 = self.a(0);
            self.fo("movwf", &a0);
            self.ins(format!("sublw 0x{k:02X}"));
            self.fop("movf", &a0, "w");
            // C is set when k >= a: Min keeps a then, Max takes k.
            self.ins(if max { "btfsc STATUS, 0" } else { "btfss STATUS, 0" });
            self.ins(format!("movlw 0x{k:02X}"));
            return;
        }
        // `b` is read by the compare and again by the copy: anything that must be read once goes to a temporary first.
        let bo = if self.simple(b) && !twice_ok(self, b) {
            self.ev(b);
            let t = self.temp(n);
            self.spill(&t, n, n == 1);
            Opd::M(t)
        } else {
            self.operand(b)
        };
        self.ev(a);
        if n == 1 {
            let a0 = self.a(0);
            self.fo("movwf", &a0);
        }
        for i in 0..n {
            let s = self.opd_byte(&bo, i);
            self.ld_w(&s);
            let am = self.a(i);
            self.fop(if i == 0 { "subwf" } else { "subwfb" }, &am, "w");
        }
        let keep = self.fresh();
        self.br(if max { Cc::C } else { Cc::Nc }, &keep);
        for i in 0..n {
            let s = self.opd_byte(&bo, i);
            self.ld_w(&s);
            let am = self.a(i);
            self.fo("movwf", &am);
        }
        self.label(&keep);
        if n == 1 {
            let a0 = self.a(0);
            self.fop("movf", &a0, "w");
        }
    }

    fn alu(&mut self, k: BinKind, a: &Ex, b: &Ex, e: &Ex) {
        let n = (e.w / 8) as u32;
        let (a, b) = (fit(a, e.w), fit(b, e.w));
        // A constant on the left of a commutative operation goes to the right, where `addlw` / `andlw` / `iorlw` /
        // `xorlw` take it (`64 + x` was a copy to a temporary, `movlw`, `addwf`).
        let (a, b) = if matches!(k, BinKind::Add | BinKind::And | BinKind::Or | BinKind::Xor)
            && matches!(a.k, ExK::Const(_))
            && !matches!(b.k, ExK::Const(_))
        {
            (b, a)
        } else {
            (a, b)
        };
        let bo = self.operand_nz(&b);
        if n == 1 {
            // a - b with a plain: load b, then subtract it from a in place.
            if k == BinKind::Sub {
                match (&a.k, &bo) {
                    (ExK::Const(ka), _) => {
                        let s = self.opd_byte(&bo, 0);
                        self.ld_w(&s);
                        self.ins(format!("sublw 0x{:02X}", ka & 0xFF));
                        return;
                    }
                    (ExK::Load(p), _) if self.simple(&a) => {
                        let am = self.place_mem(p).expect("simple place");
                        let s = self.opd_byte(&bo, 0);
                        self.ld_w(&s);
                        self.fop("subwf", &am, "w");
                        return;
                    }
                    _ => {}
                }
            }
            self.ev(&a);
            match (&bo, k) {
                (Opd::K(v), BinKind::Add) => {
                    if v & 0xFF != 0 {
                        self.ins(format!("addlw 0x{:02X}", v & 0xFF));
                    }
                }
                (Opd::K(v), BinKind::Sub) => {
                    if v & 0xFF != 0 {
                        self.ins(format!("addlw 0x{:02X}", (256 - (v & 0xFF)) & 0xFF));
                    }
                }
                (Opd::K(v), BinKind::And) => {
                    if v & 0xFF != 0xFF {
                        self.ins(format!("andlw 0x{:02X}", v & 0xFF));
                    }
                }
                (Opd::K(v), BinKind::Or) => {
                    if v & 0xFF != 0 {
                        self.ins(format!("iorlw 0x{:02X}", v & 0xFF));
                    }
                }
                (Opd::K(v), BinKind::Xor) => {
                    if v & 0xFF != 0 {
                        self.ins(format!("xorlw 0x{:02X}", v & 0xFF));
                    }
                }
                (Opd::M(m), BinKind::Sub) => {
                    let a0 = self.a(0);
                    self.fo("movwf", &a0);
                    self.fop("movf", m, "w");
                    self.fop("subwf", &a0, "w");
                }
                (Opd::M(m), _) => {
                    let op = match k {
                        BinKind::Add => "addwf",
                        BinKind::And => "andwf",
                        BinKind::Or => "iorwf",
                        _ => "xorwf",
                    };
                    self.fop(op, m, "w");
                }
                _ => unreachable!("not an ALU operation"),
            }
            return;
        }
        let name = |i: u32| match (k, i) {
            (BinKind::Add, 0) => "addwf",
            (BinKind::Add, _) => "addwfc",
            (BinKind::Sub, 0) => "subwf",
            (BinKind::Sub, _) => "subwfb",
            (BinKind::And, _) => "andwf",
            (BinKind::Or, _) => "iorwf",
            _ => "xorwf",
        };
        // Two variables in one bank, or a variable and a constant: the sum is built in A, with no copy of `a` there first.
        if self.tgt.opt
            && let ExK::Load(p) = &a.k
            && self.simple(&a)
            && p.width() == a.w
            && let Some(m) = self.place_mem(p)
            && match &bo {
                Opd::M(b) | Opd::Z(b, _) => together(&m, b),
                _ => true,
            }
        {
            for i in 0..n {
                let s = self.opd_byte(&bo, i);
                let am = self.a(i);
                match (k, &s) {
                    (BinKind::And, Sb::K(0xFF)) | (BinKind::Or | BinKind::Xor, Sb::K(0)) => self.fop("movf", &m.at(i), "w"),
                    (BinKind::And, Sb::K(0)) => {
                        self.fo("clrf", &am);
                        continue;
                    }
                    _ => {
                        self.ld_w(&s);
                        self.fop(name(i), &m.at(i), "w");
                    }
                }
                self.fo("movwf", &am);
            }
            return;
        }
        self.ev(&a);
        for i in 0..n {
            let s = self.opd_byte(&bo, i);
            let am = self.a(i);
            match (k, &s) {
                (BinKind::And, Sb::K(0xFF)) | (BinKind::Or | BinKind::Xor, Sb::K(0)) => continue,
                (BinKind::And, Sb::K(0)) => {
                    self.fo("clrf", &am);
                    continue;
                }
                _ => {}
            }
            self.ld_w(&s);
            self.fop(name(i), &am, "f");
        }
    }

    /// One step of a shift of the n-byte accumulator.
    fn shift1(&mut self, left: bool, signed: bool, n: u32) {
        if left {
            for i in 0..n {
                let a = self.a(i);
                self.ins(format!("{} {}, f", if i == 0 { "lslf" } else { "rlf" }, a.text()));
            }
        } else {
            for i in (0..n).rev() {
                let a = self.a(i);
                let op = if i == n - 1 { if signed { "asrf" } else { "lsrf" } } else { "rrf" };
                self.ins(format!("{op} {}, f", a.text()));
            }
        }
    }

    fn shift(&mut self, k: BinKind, a: &Ex, b: &Ex, e: &Ex) {
        let n = (e.w / 8) as u32;
        let left = k == BinKind::Shl;
        let a = fit(a, e.w);
        if let Some(c) = b.as_const() {
            self.ev(&a);
            if c == 0 {
                return;
            }
            if n == 1 {
                // In WREG itself (a core register in every bank): `swapf` + a mask for the first four places of an
                // unsigned shift, then one `addwf`/`lsrf`/`asrf WREG, w` per place.
                if (left || !e.signed) && c >= 8 {
                    self.ins("movlw 0");
                } else {
                    let mut c = c.min(7);
                    if c == 7 && !e.signed {
                        // Two rotates through carry move the end bit round to the other end: 3 words, not 5.
                        let op = if left { "rrf" } else { "rlf" };
                        self.ins(format!("{op} WREG, w"));
                        self.ins(format!("{op} WREG, w"));
                        self.ins(if left { "andlw 0x80" } else { "andlw 0x01" });
                        return;
                    }
                    if c >= 4 && !e.signed {
                        self.ins("swapf WREG, w");
                        // `(x And 3) << 4`: the high nibble of the operand is clear, so the swap leaves a clear low nibble.
                        if !(left && hi_nibble_clear(&a)) {
                            self.ins(if left { "andlw 0xF0" } else { "andlw 0x0F" });
                        }
                        c -= 4;
                    }
                    let op = if left {
                        "addwf"
                    } else if e.signed {
                        "asrf"
                    } else {
                        "lsrf"
                    };
                    for _ in 0..c {
                        self.ins(format!("{op} WREG, w"));
                    }
                }
                return;
            }
            let (q, r) = (c / 8, c % 8);
            if q >= n {
                if !left && e.signed {
                    let top = self.a(n - 1);
                    self.ins("movlw 0");
                    self.ins(format!("btfsc {}, 7", top.text()));
                    self.ins("movlw 0xFF");
                    for i in 0..n {
                        let m = self.a(i);
                        self.fo("movwf", &m);
                    }
                } else {
                    for i in 0..n {
                        let m = self.a(i);
                        self.fo("clrf", &m);
                    }
                }
                return;
            }
            if q > 0 {
                let fill = if !left && e.signed {
                    let top = self.a(n - 1);
                    let d0 = self.d(0);
                    self.ins("movlw 0");
                    self.ins(format!("btfsc {}, 7", top.text()));
                    self.ins("movlw 0xFF");
                    self.fo("movwf", &d0);
                    Some(d0)
                } else {
                    None
                };
                if left {
                    for i in (q..n).rev() {
                        let (s, d) = (self.a(i - q), self.a(i));
                        self.fop("movf", &s, "w");
                        self.fo("movwf", &d);
                    }
                    for i in 0..q {
                        let m = self.a(i);
                        self.fo("clrf", &m);
                    }
                } else {
                    for i in 0..n - q {
                        let (s, d) = (self.a(i + q), self.a(i));
                        self.fop("movf", &s, "w");
                        self.fo("movwf", &d);
                    }
                    for i in n - q..n {
                        let m = self.a(i);
                        match &fill {
                            Some(d0) => {
                                self.fop("movf", d0, "w");
                                self.fo("movwf", &m);
                            }
                            None => self.fo("clrf", &m),
                        }
                    }
                }
            }
            for _ in 0..r {
                self.shift1(left, e.signed, n);
            }
            return;
        }
        // Run-time count: evaluate it first (it may be a call), then the value.
        let cnt = fit(&Ex { signed: false, ..b.clone() }, 8);
        if self.tgt.opt {
            // The loop is entered at its test with the count one too high: no test for a count of 0 (255 steps 256 times on the way
            // to 0, which shifts nothing more in).
            let (top, test) = (self.fresh(), self.fresh());
            let d0 = self.d(0);
            let one_more = |g: &mut Self, o: Option<&Opd>| {
                match o {
                    Some(Opd::M(m)) => g.fop("incf", m, "w"),
                    Some(o) => {
                        let s = g.opd_byte(o, 0);
                        g.ld_w(&s);
                        g.ins("addlw 1");
                    }
                    None => g.ins("addlw 1"),
                }
                g.fo("movwf", &d0);
            };
            // A byte that needs no scratch to load is shifted in WREG.
            if n == 1 && self.simple(&a) {
                if self.simple(&cnt) {
                    let co = self.operand(&cnt);
                    one_more(self, Some(&co));
                } else {
                    self.ev(&cnt);
                    one_more(self, None);
                }
                self.ev(&a);
                self.br(Cc::Always, &test);
                self.label(&top);
                self.ins(format!(
                    "{} WREG, w",
                    if left {
                        "lslf"
                    } else if e.signed {
                        "asrf"
                    } else {
                        "lsrf"
                    }
                ));
                self.label(&test);
                self.items.push(Item::SkipBr(format!("decfsz {}, f", d0.text()), top));
                return;
            }
            let co = self.operand(&cnt);
            self.ev(&a);
            if n == 1 {
                let a0 = self.a(0);
                self.fo("movwf", &a0);
            }
            one_more(self, Some(&co));
            self.br(Cc::Always, &test);
            self.label(&top);
            self.shift1(left, e.signed, n);
            self.label(&test);
            self.items.push(Item::SkipBr(format!("decfsz {}, f", d0.text()), top));
            if n == 1 {
                let a0 = self.a(0);
                self.fop("movf", &a0, "w");
            }
            return;
        }
        let co = self.operand(&cnt);
        self.ev(&a);
        if n == 1 {
            let a0 = self.a(0);
            self.fo("movwf", &a0);
        }
        let s = self.opd_byte(&co, 0);
        self.ld_w(&s);
        let d0 = self.d(0);
        self.fo("movwf", &d0);
        let (top, done) = (self.fresh(), self.fresh());
        self.fop("movf", &d0, "f");
        self.br(Cc::Z, &done);
        self.label(&top);
        self.shift1(left, e.signed, n);
        self.items.push(Item::SkipBr(format!("decfsz {}, f", d0.text()), top));
        self.label(&done);
        if n == 1 {
            let a0 = self.a(0);
            self.fop("movf", &a0, "w");
        }
    }

    /// Puts the operands of a register-call routine in `A` and `B` (four bytes each; `b` is absent for a
    /// routine with one operand). `a` is evaluated before `b` whenever either calls a routine, as the arguments
    /// of a call are; without calls the order does not show and `b` goes first, which saves a copy.
    pub fn load_ab(&mut self, a: &Ex, b: Option<&Ex>) {
        let a = fit(a, 32);
        let Some(b) = b else {
            self.ev(&a);
            return;
        };
        let b = fit(b, 32);
        if !a.has_call() && !b.has_call() {
            let bo = self.operand(&b);
            self.ev(&a);
            self.fill_b(&bo);
        } else if b.as_const().is_some() {
            self.ev(&a);
            self.fill_b(&Opd::K(b.as_const().unwrap()));
        } else {
            // `a` waits in the temporary area while `b` is computed (a call in `b` would clobber `A`).
            self.ev(&a);
            let t = self.temp(4);
            self.spill(&t, 4, false);
            if self.simple(&b) {
                let bo = self.operand(&b);
                self.fill_b(&bo);
            } else {
                self.ev(&b);
                for i in 0..4 {
                    let (a, bm) = (self.a(i), self.b(i));
                    self.fop("movf", &a, "w");
                    self.fo("movwf", &bm);
                }
            }
            for i in 0..4 {
                let a = self.a(i);
                self.fop("movf", &t.at(i), "w");
                self.fo("movwf", &a);
            }
        }
    }

    /// Copies the four bytes of `bo` into `B`.
    fn fill_b(&mut self, bo: &Opd) {
        for i in 0..4 {
            let s = self.opd_byte(bo, i);
            self.ld_w(&s);
            let bm = self.b(i);
            self.fo("movwf", &bm);
        }
    }

    /// Signed division truncates toward zero. Add 2^k-1 to negative dividends
    /// before the arithmetic shift, including carry into every higher byte.
    fn div_signed_pow2(&mut self, a: &Ex, k: u32, n: u32) {
        self.ev(a);
        if n == 1 {
            let a0 = self.a(0);
            self.fo("movwf", &a0);
        }
        if !self.p.speed && n > 1 && k < 8 {
            // Share the bias and counted shift between sites. W carries the
            // negative-dividend bias; D0 carries the number of shifts.
            let d0 = self.d(0);
            self.ins(format!("movlw {k}"));
            self.fo("movwf", &d0);
            self.ins(format!("movlw 0x{:02X}", (1u32 << k) - 1));
            let name = format!("sdivp{n}");
            self.helpers.insert(name.clone());
            self.call(&format!("__{name}"));
            return;
        }
        let top = self.a(n - 1);
        self.ins("movlw 0");
        self.ins(format!("btfsc {}, 7", top.text()));
        self.ins(format!("movlw 0x{:02X}", (1u32 << k) - 1));
        let a0 = self.a(0);
        self.fop("addwf", &a0, "f");
        if n > 1 {
            self.ins("movlw 0");
            for i in 1..n {
                let m = self.a(i);
                self.fop("addwfc", &m, "f");
            }
        }
        if k == 8 {
            // Whole-byte shift. Copy low to high so sources survive until read,
            // then extend the sign from the original top byte.
            for i in 0..n - 1 {
                let (s, d) = (self.a(i + 1), self.a(i));
                self.fop("movf", &s, "w");
                self.fo("movwf", &d);
            }
            self.ins("movlw 0");
            self.ins(format!("btfsc {}, 7", top.text()));
            self.ins("movlw 0xFF");
            self.fo("movwf", &top);
        } else {
            for _ in 0..k {
                self.shift1(false, true, n);
            }
        }
        if n == 1 {
            let a0 = self.a(0);
            self.fop("movf", &a0, "w");
        }
    }

    fn muldiv(&mut self, k: BinKind, a: &Ex, b: &Ex, e: &Ex) {
        let n = (e.w / 8) as u32;
        let (a, b) = (fit(a, e.w), fit(b, e.w));
        if self.pow2_div && k == BinKind::Div && e.signed
            && let Some(c) = b.as_const()
            && c.is_power_of_two() && (2..=256).contains(&c)
            // A set sign bit denotes a negative divisor at this width.
            && c < (1u32 << (e.w - 1))
        {
            self.pow2_div_used = true;
            self.div_signed_pow2(&a, c.trailing_zeros(), n);
            return;
        }
        // An unsigned division by a constant power of two is a logical shift right, and the remainder a mask of the low
        // bits, as in `gen_div` of the PIC18.
        if self.tgt.opt
            && matches!(k, BinKind::Div | BinKind::Mod)
            && !e.signed
            && let Some(c) = b.as_const()
            && c.is_power_of_two()
            && c >= 2
        {
            if k == BinKind::Div {
                let sh = Ex::konst(c.trailing_zeros(), 8, false);
                self.shift(BinKind::Shr, &a, &sh, e);
            } else {
                let mask = Ex::konst(c - 1, e.w, false);
                self.ev(&Ex::new(ExK::Bin(BinKind::And, Box::new(a), Box::new(mask)), e.w, false));
            }
            return;
        }
        // Multiplication by a power of two is a shift.
        if k == BinKind::Mul
            && let Some(c) = b.as_const()
            && c.is_power_of_two()
        {
            let sh = Ex::konst(c.trailing_zeros(), 8, false);
            self.shift(BinKind::Shl, &a, &sh, e);
            return;
        }
        // A multiplication by a constant of two set bits (3, 5, 6, 9, 10, 12) is two shifts and an add when the other operand
        // is a variable, read twice: with no multiplication left the helper and the setup of its call are not needed.
        if self.tgt.opt
            && k == BinKind::Mul
            && n <= 2
            && let Some(c) = b.as_const()
            && c.count_ones() == 2
            && c <= 12
            && fn_cheap(&a, &self.p.vars)
        {
            let (lo, hi) = (c.trailing_zeros(), 31 - c.leading_zeros());
            let shl = |x: &Ex, by: u32| {
                if by == 0 {
                    x.clone()
                } else {
                    Ex::new(ExK::Bin(BinKind::Shl, Box::new(x.clone()), Box::new(Ex::konst(by, 8, false))), e.w, e.signed)
                }
            };
            let sum = Ex::new(ExK::Bin(BinKind::Add, Box::new(shl(&a, hi)), Box::new(shl(&a, lo))), e.w, e.signed);
            self.ev(&sum);
            return;
        }
        // The same for an operand that is not read twice: it is evaluated once and copied, `((x << d) + x) << lo`.
        if self.tgt.opt
            && k == BinKind::Mul
            && n <= 2
            && let Some(c) = b.as_const()
            && c.count_ones() == 2
            && c <= 12
        {
            let (lo, hi) = (c.trailing_zeros(), 31 - c.leading_zeros());
            self.ev(&a);
            let (a0, b0) = (self.a(0), self.b(0));
            if n == 1 {
                self.fo("movwf", &b0);
                for _ in 0..hi - lo {
                    self.fop("lslf", &b0, "f");
                }
                self.fop("addwf", &b0, "w");
                if lo > 0 {
                    self.fo("movwf", &b0);
                    for _ in 1..lo {
                        self.fop("lslf", &b0, "f");
                    }
                    self.fop("lslf", &b0, "w");
                }
            } else {
                let (a1, b1) = (self.a(1), self.b(1));
                let shift = |me: &mut Self| {
                    me.fop("lslf", &a0, "f");
                    me.fop("rlf", &a1, "f");
                };
                for (from, to) in [(&a0, &b0), (&a1, &b1)] {
                    self.fop("movf", from, "w");
                    self.fo("movwf", to);
                }
                for _ in 0..hi - lo {
                    shift(self);
                }
                self.fop("movf", &b0, "w");
                self.fop("addwf", &a0, "f");
                self.fop("movf", &b1, "w");
                self.fop("addwfc", &a1, "f");
                for _ in 0..lo {
                    shift(self);
                }
            }
            return;
        }
        // Both operands are already addressed by the read-only paired walk. Load B directly:
        // evaluating these loads into A cannot overwrite B or either pointer. Keep the
        // ordinary evaluation path for every other expression (especially helper calls).
        if self.tgt.opt
            && k == BinKind::Mul
            && let (Some(_), Some((p, sn, signed))) = (self.walk_operand(&a), self.walk_operand(&b))
        {
            let fsr = self.pair_walk_fsr(p).expect("paired operand");
            for i in 0..sn {
                self.ins(format!("moviw {i}[FSR{fsr}]"));
                let m = self.b(i);
                self.fo("movwf", &m);
            }
            if signed && sn < n {
                let top = self.b(sn - 1);
                self.ins("movlw 0");
                self.ins(format!("btfsc {}, 7", top.text()));
                self.ins("movlw 0xFF");
            }
            for i in sn..n {
                let m = self.b(i);
                if signed {
                    self.fo("movwf", &m);
                } else {
                    self.fo("clrf", &m);
                }
            }
            self.ev(&a);
            if n == 1 {
                let m = self.a(0);
                self.fo("movwf", &m);
            }
            let name = format!("mul{n}");
            self.helpers.insert(name.clone());
            self.call(&format!("__{name}"));
            if n == 1 {
                let m = self.a(0);
                self.fop("movf", &m, "w");
            }
            return;
        }
        let bo = self.operand(&b);
        self.ev(&a);
        if n == 1 {
            let a0 = self.a(0);
            self.fo("movwf", &a0);
        }
        for i in 0..n {
            let s = self.opd_byte(&bo, i);
            self.ld_w(&s);
            let bm = self.b(i);
            self.fo("movwf", &bm);
        }
        let name = match (k, e.signed) {
            (BinKind::Mul, _) => format!("mul{n}"),
            (_, false) if self.tgt.opt && n == 2 && b.as_const() == Some(10) => "divten2".to_string(),
            (_, false) if self.tgt.opt && n > 1 && b.as_const().is_some_and(|c| (1..=255).contains(&c)) => format!("divk{n}"),
            (_, false) if self.tgt.opt && n > 2 && b.as_const().is_some_and(|c| (256..=65535).contains(&c)) => format!("divw{n}"),
            (_, false) => format!("udiv{n}"),
            (_, true) => format!("sdiv{n}"),
        };
        self.helpers.insert(name.clone());
        self.call(&format!("__{name}"));
        if k == BinKind::Mod {
            for i in 0..n {
                let (c, a) = (self.c(i), self.a(i));
                self.fop("movf", &c, "w");
                self.fo("movwf", &a);
            }
        }
        if n == 1 {
            let a0 = self.a(0);
            self.fop("movf", &a0, "w");
        }
    }

    /// A paired array load, optionally widened once. No arithmetic or calls can clobber B.
    fn walk_operand<'e>(&self, e: &'e Ex) -> Option<(&'e Place, u32, bool)> {
        let x = match &e.k {
            ExK::Conv(x) if x.w <= e.w => x.as_ref(),
            _ => e,
        };
        let ExK::Load(p) = &x.k else { return None };
        if p.is_bit() || p.bytes() != (x.w / 8) as u32 {
            return None;
        }
        self.pair_walk_fsr(p)?;
        Some((p, (x.w / 8) as u32, x.signed))
    }

    // ---- conditions --------------------------------------------------------------------------

    /// Branches to `target` when the truth of `e` equals `sense`; falls through otherwise.
    pub fn cond_jump(&mut self, e: &Ex, target: &str, sense: bool) {
        match &e.k {
            ExK::Const(v) => {
                if (*v != 0) == sense {
                    self.br(Cc::Always, target);
                }
            }
            ExK::NotB(x) => self.cond_jump(x, target, !sense),
            ExK::AndAlso(a, b) => {
                if sense {
                    let skip = self.fresh();
                    self.cond_jump(a, &skip, false);
                    self.cond_jump(b, target, true);
                    self.label(&skip);
                } else {
                    self.cond_jump(a, target, false);
                    self.cond_jump(b, target, false);
                }
            }
            ExK::OrElse(a, b) => {
                if sense {
                    self.cond_jump(a, target, true);
                    self.cond_jump(b, target, true);
                } else {
                    let skip = self.fresh();
                    self.cond_jump(a, &skip, true);
                    self.cond_jump(b, target, false);
                    self.label(&skip);
                }
            }
            // `bit = 1`, `bit <> 0` and the like: one bit skip on the bit itself, not the bit turned into a byte and compared.
            ExK::Cmp(k, a, b) => match self.bit_vs_const(a, b) {
                Some((bit, c)) if matches!(k, CmpKind::Eq | CmpKind::Ne) => {
                    let s = if (c == 1) == (*k == CmpKind::Eq) { sense } else { !sense };
                    self.cond_jump(&bit, target, s);
                }
                _ => {
                    // `(x And K) <> 0` / `= 0` of a variable tests only the bytes K touches: a bit skip for one bit,
                    // `movlw` / `andwf` for several, instead of the masked value built in __A and compared.
                    if self.tgt.opt
                        && let Some((p, bytes, ne)) = crate::codegen::and_test(*k, a, b)
                        && let Some(m) = self.place_mem(p)
                    {
                        let on_set = ne == sense;
                        let skip = self.fresh();
                        let last = bytes.len() - 1;
                        for (n, &(i, mask)) in bytes.iter().enumerate() {
                            let mb = m.at(i);
                            // The final byte decides the fall-through case itself; earlier ones leave on a set bit.
                            let jump_if_set = on_set || n != last;
                            let dest = if on_set || n == last { target.to_string() } else { skip.clone() };
                            if mask.is_power_of_two() {
                                self.sel(&mb);
                                let op = if jump_if_set { "btfsc" } else { "btfss" };
                                self.items.push(Item::SkipBr(format!("{op} {}, {}", mb.text(), mask.trailing_zeros()), dest));
                            } else {
                                self.ins(format!("movlw 0x{mask:02X}"));
                                self.fop("andwf", &mb, "w");
                                self.br(if jump_if_set { Cc::Nz } else { Cc::Z }, &dest);
                            }
                        }
                        if !on_set && bytes.len() > 1 {
                            self.label(&skip);
                        }
                        return;
                    }
                    self.cmp_jump(*k, a, b, target, sense)
                }
            },
            ExK::Load(p) if p.bit.is_some() && p.dbit.is_none() && self.place_mem(p).is_some() => {
                let m = self.place_mem(p).expect("checked");
                self.sel(&m);
                // Branch when the instruction does not skip: `btfsc` skips on a clear bit.
                let op = if sense { "btfsc" } else { "btfss" };
                self.items.push(Item::SkipBr(format!("{op} {}, {}", m.text(), p.bit.expect("bit")), target.to_string()));
            }
            _ => {
                self.ev(e);
                if e.w > 8 {
                    let a0 = self.a(0);
                    self.fop("movf", &a0, "w");
                    for k in 1..(e.w / 8) as u32 {
                        let a = self.a(k);
                        self.fop("iorwf", &a, "w");
                    }
                } else {
                    self.ins("iorlw 0");
                }
                self.br(if sense { Cc::Nz } else { Cc::Z }, target);
            }
        }
    }

    /// A bit-test operand (a one-bit load the bit-skip arm of [`Self::cond_jump`] takes, perhaps zero-extended) compared with the
    /// constant 0 or 1, either way round: the load and the constant.
    fn bit_vs_const(&mut self, a: &Ex, b: &Ex) -> Option<(Ex, u32)> {
        fn bit_load(e: &Ex) -> Option<&Ex> {
            match &e.k {
                ExK::Load(p) if p.bit.is_some() && p.dbit.is_none() && !e.signed => Some(e),
                ExK::Conv(x) if !x.signed => bit_load(x),
                _ => None,
            }
        }
        for (x, y) in [(a, b), (b, a)] {
            if let (Some(l), ExK::Const(c)) = (bit_load(x), &y.k)
                && *c <= 1
                && let ExK::Load(p) = &l.k
                && self.place_mem(p).is_some()
            {
                return Some((l.clone(), *c));
            }
        }
        None
    }

    /// Branches to `target` when `a <kind> b` equals `sense`.
    pub fn cmp_jump(&mut self, kind: CmpKind, a: &Ex, b: &Ex, target: &str, sense: bool) {
        let kind = if sense { kind } else { kind.negate() };
        let w = a.w.max(b.w);
        let signed = a.signed && b.signed;
        let (a, b) = (fit(a, w), fit(b, w));
        if signed && self.tgt.opt && !matches!(kind, CmpKind::Eq | CmpKind::Ne) && self.signed_const_jump(kind, &a, &b, target) {
            return;
        }
        // Unsigned against 0 or 1 where the answer is "is it zero": `x > 0`, `x >= 1`, `0 < x`, `1 <= x` are `x <> 0`,
        // and the negations `x = 0`; `movf x, f` and a branch per byte, not the value copied to __A and subtracted.
        if !signed {
            let k = |e: &Ex| e.as_const().map(|c| c & mask(w));
            let zero_test = match (kind, k(&a), k(&b)) {
                (CmpKind::Gt, None, Some(0)) | (CmpKind::Ge, None, Some(1)) => Some((&a, false)),
                (CmpKind::Le, None, Some(0)) | (CmpKind::Lt, None, Some(1)) => Some((&a, true)),
                (CmpKind::Lt, Some(0), None) | (CmpKind::Le, Some(1), None) => Some((&b, false)),
                (CmpKind::Ge, Some(0), None) | (CmpKind::Gt, Some(1), None) => Some((&b, true)),
                _ => None,
            };
            if let Some((x, eq)) = zero_test
                && self.simple(x)
            {
                let z = Ex::konst(0, x.w, false);
                self.eq_jump(x, &z, target, eq);
                return;
            }
        }
        // An unsigned 16-bit variable against a multiple of 256 (`x >= 256`, `x < 512`, and so `x > 255`, `x <= 511`) only
        // needs its high byte: `movf hi, f` and a branch for 256, `movlw`/`subwf hi, w` and a branch for the others.
        if !signed && w == 16 && matches!(kind, CmpKind::Lt | CmpKind::Ge | CmpKind::Gt | CmpKind::Le) {
            let (kind, x, c) = match (&a.k, &b.k) {
                (ExK::Load(_), ExK::Const(c)) if self.simple(&a) => (kind, &a, *c & 0xFFFF),
                (ExK::Const(c), ExK::Load(_)) if self.simple(&b) => (
                    match kind {
                        CmpKind::Lt => CmpKind::Gt,
                        CmpKind::Gt => CmpKind::Lt,
                        CmpKind::Le => CmpKind::Ge,
                        _ => CmpKind::Le,
                    },
                    &b,
                    *c & 0xFFFF,
                ),
                _ => (kind, &a, u32::MAX),
            };
            // `x > K` is `x >= K + 1` and `x <= K` is `x < K + 1`; the limit is then the multiple of 256.
            let (lt, lim) = match kind {
                CmpKind::Lt => (true, c),
                CmpKind::Ge => (false, c),
                CmpKind::Le => (true, c.wrapping_add(1)),
                _ => (false, c.wrapping_add(1)),
            };
            if c <= 0xFFFF && lim % 256 == 0 && (256..=255 * 256).contains(&lim) {
                let ExK::Load(p) = &x.k else { unreachable!() };
                let hi = self.place_mem(p).expect("simple place").at(1);
                if lim == 256 {
                    self.fop("movf", &hi, "f");
                    self.br(if lt { Cc::Z } else { Cc::Nz }, target);
                } else {
                    self.ins(format!("movlw {}", lim >> 8));
                    self.fop("subwf", &hi, "w");
                    self.br(if lt { Cc::Nc } else { Cc::C }, target);
                }
                return;
            }
        }
        // An unsigned value of more than a byte against a constant, with the constant subtracted from the value where it is: `x > K` as
        // `x >= K + 1` (and `x <= K` as `x < K + 1`), so that the constant is never built in RAM.
        let (kind, a, b) = if !signed && w > 8 && self.tgt.opt && a.as_const().is_some() && b.as_const().is_none() {
            (kind.swap(), b, a)
        } else {
            (kind, a, b)
        };
        let (kind, b) = match (kind, b.as_const().map(|k| k & mask(w))) {
            (CmpKind::Gt | CmpKind::Le, Some(k)) if !signed && w > 8 && self.tgt.opt && k != mask(w) => {
                (if kind == CmpKind::Gt { CmpKind::Ge } else { CmpKind::Lt }, Ex::konst(k + 1, w, false))
            }
            _ => (kind, b),
        };
        match kind {
            CmpKind::Eq | CmpKind::Ne => self.eq_jump(&a, &b, target, kind == CmpKind::Eq),
            _ if w == 8 && !signed => self.cmp8(kind, a, b, target),
            CmpKind::Lt | CmpKind::Ge => {
                self.order(&a, &b, signed);
                self.br(if kind == CmpKind::Lt { Cc::Nc } else { Cc::C }, target);
            }
            CmpKind::Gt | CmpKind::Le => {
                // a > b is b < a, a <= b is b >= a: C after b - a.
                self.order(&b, &a, signed);
                self.br(if kind == CmpKind::Gt { Cc::Nc } else { Cc::C }, target);
            }
        }
    }

    /// A signed ordered compare with a constant on one side, branching to `target` when it holds; false (nothing
    /// emitted) when neither side is a constant. With the constant `K` on the right and `x > K` / `x <= K` taken as
    /// `x >= K + 1` / `x < K + 1`: against 0 the answer is x's sign bit; one byte is compared unsigned after `xorlw 0x80`
    /// (W ^ 80h >= K ^ 80h is the carry of adding its negation); a wider x is below a K >= 0 when negative and not below
    /// a negative K when not, and with equal signs the unsigned subtract from K's first non-zero byte decides.
    fn signed_const_jump(&mut self, kind: CmpKind, a: &Ex, b: &Ex, target: &str) -> bool {
        let (kind, x, k) = match (a.as_const(), b.as_const()) {
            (None, Some(k)) => (kind, a, k & mask(a.w)),
            (Some(k), None) => {
                let flipped = match kind {
                    CmpKind::Lt => CmpKind::Gt,
                    CmpKind::Gt => CmpKind::Lt,
                    CmpKind::Le => CmpKind::Ge,
                    _ => CmpKind::Le,
                };
                (flipped, b, k & mask(b.w))
            }
            _ => return false,
        };
        if x.w > 32 {
            return false;
        }
        let (top, bottom) = (mask(x.w) >> 1, (mask(x.w) >> 1) + 1);
        // An answer known without x is only taken when leaving x unread changes nothing: a plain variable.
        let pure = matches!(&x.k, ExK::Load(p) if p.idx.is_none() && matches!(p.base, Base::Var(v) if !self.p.vars[v].volatile));
        let fixed = matches!(kind, CmpKind::Gt | CmpKind::Le) && k == top || matches!(kind, CmpKind::Lt | CmpKind::Ge) && k == bottom;
        if fixed && !pure {
            return false;
        }
        let (lt, k) = match kind {
            CmpKind::Gt if k == top => return true,
            CmpKind::Le if k == top => {
                self.br(Cc::Always, target);
                return true;
            }
            CmpKind::Gt => (false, k.wrapping_add(1) & mask(x.w)),
            CmpKind::Le => (true, k.wrapping_add(1) & mask(x.w)),
            CmpKind::Lt => (true, k),
            _ => (false, k),
        };
        // Nothing is below the smallest value; everything is at least it.
        if k == bottom {
            if !lt {
                self.br(Cc::Always, target);
            }
            return true;
        }
        // A value sign-extended from fewer bytes, against a constant in its own range: compared at its own width.
        if let ExK::Conv(y) = &x.k
            && y.signed
            && y.w < x.w
            && y.w >= 8
        {
            let kv = super::stmt::sign_ext(k, x.w);
            let (lo, hi) = (-(1i64 << (y.w - 1)), (1i64 << (y.w - 1)) - 1);
            if (lo..=hi).contains(&kv) {
                let kind = if lt { CmpKind::Lt } else { CmpKind::Ge };
                return self.signed_const_jump(kind, y, &Ex::konst(kv as u32, y.w, true), target);
            }
        }
        let n = (x.w / 8) as u32;
        // x as memory: a plain variable where it is, anything else in WREG (one byte) or A.
        let xm = match &x.k {
            ExK::Load(p) if self.simple(x) => Some(self.place_mem(p).expect("simple place")),
            _ => None,
        };
        if k == 0 {
            let topm = match &xm {
                Some(m) => m.at(n - 1),
                None => {
                    self.ev(x);
                    if n == 1 { self.reg_mem("WREG", 0x09, 0) } else { self.a(n - 1) }
                }
            };
            self.sel(&topm);
            let op = if lt { "btfsc" } else { "btfss" };
            self.items.push(Item::SkipBr(format!("{op} {}, 7", topm.text()), target.to_string()));
            return true;
        }
        if n == 1 {
            match &xm {
                Some(m) => self.fop("movf", m, "w"),
                None => self.ev(x),
            }
            self.ins("xorlw 0x80");
            self.ins(format!("addlw 0x{:02X}", (0x100 - (k ^ 0x80)) & 0xFF));
            self.br(if lt { Cc::Nc } else { Cc::C }, target);
            return true;
        }
        // Read twice below (the sign, then the subtract): a volatile variable or a register is read once, into A.
        let stable = matches!(&x.k, ExK::Load(p) if matches!(p.base, Base::Var(v) if !self.p.vars[v].volatile));
        let xm = match xm.filter(|_| stable) {
            Some(m) => m,
            None => {
                self.ev(x);
                self.a(0)
            }
        };
        let kneg = (k >> (8 * n - 1)) & 1 == 1;
        let topm = xm.at(n - 1);
        // The instruction after the skip runs when the signs differ, which settles the answer: x < K when x < 0 <= K.
        let settled_true = lt != kneg;
        let skip = self.fresh();
        self.sel(&topm);
        let op = if kneg { "btfss" } else { "btfsc" };
        let dest = if settled_true { target.to_string() } else { skip.clone() };
        self.items.push(Item::SkipBr(format!("{op} {}, 7", topm.text()), dest));
        let first = (0..n).find(|i| (k >> (8 * i)) & 0xFF != 0).unwrap_or(n - 1);
        for i in first..n {
            self.ins(format!("movlw 0x{:02X}", (k >> (8 * i)) & 0xFF));
            self.fop(if i == first { "subwf" } else { "subwfb" }, &xm.at(i), "w");
        }
        self.br(if lt { Cc::Nc } else { Cc::C }, target);
        if !settled_true {
            self.label(&skip);
        }
        true
    }

    /// An unsigned byte compare in WREG: `sublw`/`subwf` leave C set when the operand in memory (or the literal) is at
    /// least the one in WREG, so the operand that must be in WREG is the right side of `>=` and `<`, the left side of
    /// `<=` and `>`. The sides swap when that puts a computed value in memory and a plain one in WREG.
    fn cmp8(&mut self, kind: CmpKind, a: Ex, b: Ex, target: &str) {
        let (mut kind, mut a, mut b) = (kind, a, b);
        let plain = |me: &Self, e: &Ex| matches!(e.k, ExK::Const(_)) || me.simple(e);
        let w_is_b = matches!(kind, CmpKind::Ge | CmpKind::Lt);
        let (u, v) = if w_is_b { (&b, &a) } else { (&a, &b) };
        if !plain(self, v) && plain(self, u) {
            std::mem::swap(&mut a, &mut b);
            kind = match kind {
                CmpKind::Ge => CmpKind::Le,
                CmpKind::Le => CmpKind::Ge,
                CmpKind::Lt => CmpKind::Gt,
                _ => CmpKind::Lt,
            };
        }
        let w_is_b = matches!(kind, CmpKind::Ge | CmpKind::Lt);
        let (u, v) = if w_is_b { (&b, &a) } else { (&a, &b) };
        let vo = self.operand(v);
        self.ev(u);
        match &vo {
            Opd::K(k) => self.ins(format!("sublw 0x{:02X}", k & 0xFF)),
            Opd::M(m) => self.fop("subwf", m, "w"),
            Opd::Z(..) => unreachable!("a byte operand"),
        }
        self.br(if matches!(kind, CmpKind::Ge | CmpKind::Le) { Cc::C } else { Cc::Nc }, target);
    }

    /// Leaves C set when `x >= y` (unsigned, or signed after flipping both sign bits).
    fn order(&mut self, x: &Ex, y: &Ex, signed: bool) {
        let n = (x.w / 8) as u32;
        let yo = self.operand(y);
        // A plain variable is subtracted from where it is, not copied to __A first; of a signed one only the top byte is
        // copied, to have its sign bit flipped.
        if self.tgt.opt
            && n > 1
            && let ExK::Load(p) = &x.k
            && self.simple(x)
            && p.width() == x.w
            && matches!(p.base, Base::Var(v) if !signed || !self.p.vars[v].volatile)
        {
            // (a `volatile` one is read once a byte, low byte first, as a copy of it would be)
            let m = self.place_mem(p).expect("simple place");
            let top = self.a(n - 1);
            if signed {
                self.fop("movf", &m.at(n - 1), "w");
                self.ins("xorlw 0x80");
                self.fo("movwf", &top);
            }
            // Subtracting the zero bytes at the low end of a constant borrows nothing: the first other byte starts the subtraction.
            let whole = matches!(p.base, Base::Var(v) if self.p.vars[v].volatile);
            let first = match y.as_const() {
                Some(k) if !signed && !whole => (0..n - 1).take_while(|&i| (k >> (8 * i)) & 0xFF == 0).count() as u32,
                _ => 0,
            };
            for i in first..n {
                let s = self.opd_byte(&yo, i);
                self.ld_w(&s);
                let flipped = signed && i == n - 1;
                if flipped {
                    self.ins("xorlw 0x80");
                }
                let xm = if flipped { top.clone() } else { m.at(i) };
                self.fop(if i == first { "subwf" } else { "subwfb" }, &xm, "w");
            }
            return;
        }
        self.ev(x);
        if n == 1 {
            let a0 = self.a(0);
            self.fo("movwf", &a0);
        }
        let top = self.a(n - 1);
        if signed {
            self.ins("movlw 0x80");
            self.fop("xorwf", &top, "f");
        }
        for i in 0..n {
            let s = self.opd_byte(&yo, i);
            self.ld_w(&s);
            if signed && i == n - 1 {
                self.ins("xorlw 0x80");
            }
            let am = self.a(i);
            self.fop(if i == 0 { "subwf" } else { "subwfb" }, &am, "w");
        }
    }

    fn eq_jump(&mut self, a: &Ex, b: &Ex, target: &str, eq: bool) {
        // A constant on the left and a value that needs the accumulator on the right: compare the other way round.
        if a.as_const().is_some() && b.as_const().is_none() && !self.simple(b) {
            return self.eq_jump(b, a, target, eq);
        }
        let n = (a.w / 8) as u32;
        let bo = self.operand(b);
        // An array element or what a pointer points at: a byte at a time as it is read, with no copy in A.
        if self.tgt.opt
            && n > 1
            && let ExK::Load(p) = &a.k
            && p.indirect()
            && !p.is_bit()
            && !matches!(p.base, Base::FlashNext(_))
            && u32::from(p.width()) == 8 * n
        {
            let fsr = match self.pair_walk_fsr(p) {
                Some(fsr) => fsr,
                None => {
                    self.set_fsr(0, p);
                    0
                }
            };
            // against zero: the bytes are ORed together, and one branch decides
            let zero = matches!(bo, Opd::K(k) if k & mask(a.w) == 0);
            let a0 = self.a(0);
            let ne = self.fresh();
            for i in 0..n {
                let last = i == n - 1;
                self.ins(format!("moviw {i}[FSR{fsr}]"));
                if zero {
                    match i {
                        0 => self.fo("movwf", &a0),
                        _ => self.fop("iorwf", &a0, if last { "w" } else { "f" }),
                    }
                } else {
                    match self.opd_byte(&bo, i) {
                        // (`moviw` has set Z)
                        Sb::K(0) => {}
                        Sb::K(k) => self.ins(format!("xorlw 0x{k:02X}")),
                        s => {
                            let Sb::M(m) = &s else { unreachable!() };
                            self.fop("xorwf", m, "w");
                        }
                    }
                }
                if last {
                    self.br(if eq { Cc::Z } else { Cc::Nz }, target);
                } else if !zero {
                    self.br(Cc::Nz, if eq { &ne } else { target });
                }
            }
            self.label(&ne);
            return;
        }
        // The left side: a plain variable is compared in place, anything else goes through A.
        let ao = if self.simple(a) {
            match &a.k {
                ExK::Load(p) => Opd::M(self.place_mem(p).expect("simple place")),
                _ => Opd::K(a.as_const().unwrap_or(0)),
            }
        } else if self.tgt.opt
            && n > 1
            && let ExK::Call(f, args) = &a.k
            && !self.recursive_call(*f)
            && !self.p.funcs[*f].reg
            && let Some(r) = self.p.funcs[*f].result
            && self.p.vars[r].bytes == n
        {
            // the result is compared where the routine left it
            self.call_func(*f, args, true);
            Opd::M(self.var_mem(r, 0))
        } else {
            self.ev(a);
            if n == 1 {
                let a0 = self.a(0);
                self.fo("movwf", &a0);
            }
            Opd::M(self.a(0))
        };
        // A constant on the left swaps with a variable on the right.
        let (ao, bo) = if matches!(ao, Opd::K(_)) { (bo, ao) } else { (ao, bo) };
        let Opd::M(am) = &ao else {
            // Both constants: decided now.
            let (Opd::K(x), Opd::K(y)) = (&ao, &bo) else { unreachable!() };
            let mask = if a.w >= 32 { u32::MAX } else { (1u32 << a.w) - 1 };
            if ((x & mask) == (y & mask)) == eq {
                self.br(Cc::Always, target);
            }
            return;
        };
        // A wide value against zero: the bytes are ORed in W and one branch decides (one word a byte after the first, not
        // `movf` and a branch for each). It leaves W changed, as the other tests here do.
        if n > 1 && matches!(bo, Opd::K(k) if k & mask(a.w) == 0) {
            self.fop("movf", &am.at(0), "w");
            for i in 1..n {
                self.fop("iorwf", &am.at(i), "w");
            }
            self.br(if eq { Cc::Z } else { Cc::Nz }, target);
            return;
        }
        let ne = self.fresh();
        for i in 0..n {
            let s = self.opd_byte(&bo, i);
            let last = i == n - 1;
            match &s {
                Sb::K(0) => {
                    self.fop("movf", &am.at(i), "f");
                }
                // `incf` / `decf` into W sets Z exactly when the byte is 0xFF / 1 (one word, not `movlw` + `xorwf`).
                Sb::K(k @ (1 | 0xFF)) => {
                    let op = if *k == 1 { "decf" } else { "incf" };
                    self.fop(op, &am.at(i), "w");
                }
                _ => {
                    self.ld_w(&s);
                    self.fop("xorwf", &am.at(i), "w");
                }
            }
            if last {
                self.br(if eq { Cc::Z } else { Cc::Nz }, target);
            } else if eq {
                self.br(Cc::Nz, &ne);
            } else {
                self.br(Cc::Nz, target);
            }
        }
        self.label(&ne);
    }
}

/// Whether going from one of these to the other needs no bank selection, as far as is known (before the first layout, nothing is).
fn together(a: &Mem, b: &Mem) -> bool {
    let bank = |m: &Mem| m.addr().filter(|x| (0x0C..0x70).contains(&(x & 0x7F))).map(|x| x >> 7);
    match (bank(a), bank(b)) {
        (Some(x), Some(y)) => x == y,
        _ => true,
    }
}

/// An operand that is a variable, possibly widened: cheap to read twice.
fn fn_cheap(e: &Ex, vars: &[crate::ir::Var]) -> bool {
    match &e.k {
        // not a volatile one: it would be read twice
        ExK::Load(pl) => matches!(pl.base, Base::Var(v) if !vars[v].volatile) && pl.idx.is_none() && pl.dbit.is_none(),
        ExK::Conv(x) => fn_cheap(x, vars),
        _ => false,
    }
}
