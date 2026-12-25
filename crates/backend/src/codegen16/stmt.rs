//! Statements, routine calls, interrupt entry, start-up and delays.

use super::expr::{fit, fsr_addr};
use super::*;
use crate::asm::{Cc, Ins};
use crate::types::Ty;
use std::collections::BTreeMap;

impl<'p> G<'p> {
    pub fn block(&mut self, b: &[S]) {
        let outer = self.span;
        self.block_depth += 1;
        let mut i = 0;
        while i < b.len() {
            let mark = self.temp_cur;
            let paired = self.tgt.opt && i + 1 < b.len() && self.prepare_div_pair(&b[i], &b[i + 1]);
            // `d[n++] = v % 10; v /= 10;`: a step of a variable the second statement does not mention may stand between
            // the two (it changes neither operand, and the first statement's store is checked not to).
            let gap = !paired
                && self.tgt.opt
                && i + 2 < b.len()
                && matches!(&b[i + 1].st, St::Add(p, _) if p.idx.is_none() && p.bit.is_none()
                    && matches!(p.base, Base::Var(v) if !crate::ir::mentions(std::slice::from_ref(&b[i + 2]), v)))
                && self.prepare_div_pair(&b[i], &b[i + 2]);
            // as on the PIC18: the program body's call of `main` is no statement of the source
            match b[i].st {
                St::Call(..) if self.cur == self.p.funcs.len() => self.runtime_marker(),
                _ => self.line_marker(b[i].span),
            }
            self.stmt(&b[i]);
            if paired {
                self.line_marker(b[i + 1].span);
                self.stmt(&b[i + 1]);
                self.div_pair.clear();
                i += 1;
            } else if gap {
                for s in &b[i + 1..=i + 2] {
                    self.line_marker(s.span);
                    self.stmt(s);
                }
                self.div_pair.clear();
                i += 2;
            }
            self.temp_cur = mark;
            i += 1;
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
            self.items.push(Item::Comment(crate::codegen::RUNTIME_LINE.into()));
        }
    }

    /// Share adjacent quotient/remainder assignments, including casts and constant arithmetic.
    fn prepare_div_pair(&mut self, first: &S, second: &S) -> bool {
        fn division(e: &Ex) -> Option<&Ex> {
            match &e.k {
                ExK::Bin(BinKind::Div | BinKind::Mod, _, _) => Some(e),
                ExK::Conv(x) => division(x),
                ExK::Bin(BinKind::Add | BinKind::Sub, a, b) if b.as_const().is_some() => division(a),
                ExK::Bin(BinKind::Add, a, b) if a.as_const().is_some() => division(b),
                _ => None,
            }
        }
        let (St::Assign(dst, x), St::Assign(_, y)) = (&first.st, &second.st) else { return false };
        let (Some(x), Some(y)) = (division(x), division(y)) else { return false };
        let (ExK::Bin(k, a, b), ExK::Bin(l, c, d)) = (&x.k, &y.k) else { return false };
        if b.as_const().is_some_and(|v| v.is_power_of_two()) || k == l || a != c || b != d || x.w != y.w || x.signed != y.signed {
            return false;
        }
        // Restrict operands to stable scalars; the first store must not change either.
        let stable = |e: &Ex| {
            let mut e = e;
            while let ExK::Conv(v) = &e.k {
                e = v;
            }
            match &e.k {
                ExK::Const(_) => true,
                ExK::Load(p) => {
                    matches!(p.base, Base::Var(v) if !self.p.vars[v].volatile && !self.p.vars[v].by_ref)
                        && !p.indirect()
                        && !p.is_bit()
                        && p.base != dst.base
                }
                _ => false,
            }
        };
        if !stable(a)
            || !stable(b)
            || !matches!(dst.base, Base::Var(v) if !self.p.vars[v].by_ref)
            || dst.idx.as_ref().is_some_and(|e| e.has_call())
            || dst.dbit.is_some()
        {
            return false;
        }
        self.span = first.span;
        let n = u32::from(x.w / 8);
        let q = self.temp(n);
        let r = self.temp(n);
        let div = Ex::new(ExK::Bin(BinKind::Div, a.clone(), b.clone()), x.w, x.signed);
        self.ev(&div);
        if n == 1 {
            let a = self.a(0);
            self.fo("movwf", &a);
        }
        for i in 0..n {
            let a = self.a(i);
            self.fop("movf", &a, "w");
            self.fo("movwf", &q.at(i));
            let c = self.c(i);
            self.fop("movf", &c, "w");
            self.fo("movwf", &r.at(i));
        }
        self.div_pair.push((div, q));
        self.div_pair.push((Ex::new(ExK::Bin(BinKind::Mod, a.clone(), b.clone()), x.w, x.signed), r));
        true
    }

    /// A dense run of equality tests on one Byte as a computed jump: `brw` adds W (unsigned) to the program counter
    /// `[DS40002343F p.596]`, so after a range test the table is a run of `bra`, one word per value of the range. See
    /// `crate::codegen::dense_shape` for what qualifies. Returns whether it emitted the code.
    fn dense_switch(&mut self, arms: &[(Ex, Vec<S>)], otherwise: &[S]) -> bool {
        let Some(d) = crate::codegen::dense_shape(arms, true, self.p.speed, &|v| self.p.vars[v].volatile || self.p.vars[v].by_ref) else {
            return false;
        };
        let (n, lo_byte, slots) = (d.n, d.lo_byte, d.slots);
        let subj = Ex::new(ExK::Load(d.subject.clone()), 8, d.signed);
        let end = self.fresh();
        let arm_l: Vec<String> = arms.iter().map(|_| self.fresh()).collect();
        let dflt = if otherwise.is_empty() { end.clone() } else { self.fresh() };
        self.ev(&subj);
        self.items.push(Item::Keep(true));
        if lo_byte != 0 {
            self.ins(format!("addlw 0x{:02X}", (256 - lo_byte) & 0xFF));
        }
        // W = (n - 1) - (value - lo): no borrow (C set) exactly inside the range, and W counts the table from its end.
        self.ins(format!("sublw 0x{:02X}", n - 1));
        self.br(Cc::Nc, &dflt);
        self.ins("brw");
        let table = self.items.len();
        for j in 0..n {
            let target = slots[n - 1 - j].map_or_else(|| dflt.clone(), |a| arm_l[a].clone());
            self.ins(format!("bra {target}"));
        }
        let table_end = self.items.len();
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
        let words = |it: &Item| crate::codegen::largest_words(it, true);
        crate::codegen::add_table_stubs(&mut self.items, table, table_end, &targets, 180, &words, &mut || {
            self.lbl += 1;
            format!("_L{}", self.lbl)
        });
        true
    }

    /// `#line` for the statement about to be emitted (debug builds only; pic-as turns it into the line table).
    pub(crate) fn line_marker(&mut self, span: Span) {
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
        let mark = self.temp_cur;
        match &s.st {
            St::Assign(p, e) => self.store(p, e),
            St::Add(p, k) => self.add_const(p, *k),
            St::SetBit(p, on) => self.bit_op(p, if *on { 1 } else { 0 }),
            St::ToggleBit(p) => self.bit_op(p, 2),
            St::Clear(p) => self.clear_place(p),
            St::ClearMem(p, n) => self.clear_mem(p, *n),
            St::Copy { dst, src, bytes } => self.copy_mem(dst, src, *bytes),
            St::StrSet { dst, cap, parts, keep } => self.str_set(dst, *cap, parts, *keep),
            St::Direction { place, output } => self.direction(place, *output),
            St::Call(f, args) => self.call_func(*f, args, false),
            // Written into the table when everything has its place (`Program::write_held`).
            St::Held(_, at) => {
                for (_, e) in at {
                    if let ExK::Addr(p) = &e.k {
                        self.const_fsr_addr(p);
                    }
                }
            }
            St::FlashSeekAt(e) => {
                // A generic pointer (24 bits): FSR1 takes its low 16 bits. A program memory address has bit 15 set,
                // which makes `moviw` read the flash word's low byte; a data address reads data memory.
                // `P + k` of a two-byte pointer: the FSR is set as for `P[k]`, with no sum built in A first.
                if self.tgt.opt
                    && e.w == 24
                    && let ExK::Conv(x) = &e.k
                    && x.w == 16
                    && let ExK::Bin(BinKind::Add, a, k) = &x.k
                    && let ExK::Load(q) = &a.k
                    && a.w == 16
                    && k.w == 16
                    && q.idx.is_none()
                    && q.dbit.is_none()
                    && q.bit.is_none()
                    && q.off == 0
                    && q.width() == 16
                    && let Base::Var(pv) = q.base
                    && self.p.vars[pv].bytes == 2
                    && !self.p.vars[pv].volatile
                    && !self.p.vars[pv].by_ref
                {
                    let pl = Place { base: Base::Ptr(pv), off: 0, bit: None, idx: Some(k.clone()), dbit: None, ty: crate::types::BYTE };
                    self.set_fsr(1, &pl);
                } else {
                    // A two-byte pointer widened: the upper byte would go nowhere, so it is not made.
                    match &e.k {
                        ExK::Conv(x) if self.tgt.opt && x.w == 16 => self.ev(x),
                        _ => self.ev(e),
                    }
                    let (a0, a1) = (self.a(0), self.a(1));
                    self.fop("movf", &a0, "w");
                    self.ins("movwf FSR1L");
                    self.fop("movf", &a1, "w");
                    self.ins("movwf FSR1H");
                }
            }
            St::FlashSeek(i, n, idx) => {
                // FSR1 is the table pointer; `Base::FlashNext` loads read through it and advance it.
                let p =
                    Place { base: Base::Flash(*i), off: *n, bit: None, idx: idx.clone().map(Box::new), dbit: None, ty: crate::types::BYTE };
                self.set_fsr(1, &p);
            }
            // A CRC or LFSR step: the bit tested is the one the shift moves out, so shift once and let the carry
            // decide whether the constant is folded in (`crate::codegen::shift_out_shape`).
            St::If(arms, other)
                if self.tgt.opt
                    && crate::codegen::shift_out_shape(arms, other).is_some_and(|(p, ..)| {
                        !matches!(p.base, Base::Var(v) if self.p.vars[v].volatile) && self.place_mem(p).is_some()
                    }) =>
            {
                let (p, left, kc, n) = crate::codegen::shift_out_shape(arms, other).expect("checked");
                let m = self.place_mem(p).expect("checked");
                if left {
                    self.fop("lslf", &m.at(0), "f");
                    for i in 1..n {
                        self.fop("rlf", &m.at(i), "f");
                    }
                } else {
                    self.fop("lsrf", &m.at(n - 1), "f");
                    for i in (0..n - 1).rev() {
                        self.fop("rrf", &m.at(i), "f");
                    }
                }
                let end = self.fresh();
                self.br(Cc::Nc, &end);
                for i in 0..n {
                    let b = (kc >> (8 * i)) & 0xFF;
                    if b != 0 {
                        self.ins(format!("movlw 0x{b:02X}"));
                        self.fop("xorwf", &m.at(i), "f");
                    }
                }
                self.label(&end);
            }
            St::If(arms, other) if self.tgt.opt && self.dense_switch(arms, other) => {}
            St::If(arms, other) => {
                let end = self.fresh();
                for (i, (c, body)) in arms.iter().enumerate() {
                    let next = self.fresh();
                    self.cond_jump(c, &next, false);
                    self.block(body);
                    if i + 1 < arms.len() || !other.is_empty() {
                        self.br(Cc::Always, &end);
                    }
                    self.label(&next);
                }
                self.block(other);
                self.label(&end);
            }
            St::While(c, body) => {
                let (top, end) = (self.fresh(), self.fresh());
                self.depth += 1;
                self.label(&top);
                self.cond_jump(c, &end, false);
                self.loops.push((top.clone(), end.clone()));
                self.block(body);
                self.loops.pop();
                self.br(Cc::Always, &top);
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
                self.cond_jump(c, &top, false);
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
                let m = self.place_mem(counter).expect("a loop counter is a plain variable");
                self.sel(&m);
                if let Some((var, k)) = step {
                    // Leave before stepping so the variable never goes past its last value.
                    let more = self.fresh();
                    self.items.push(Item::SkipBr(format!("decfsz {}, f", m.text()), more.clone()));
                    self.br(Cc::Always, &end);
                    self.label(&more);
                    self.add_const(var, *k);
                    self.br(Cc::Always, &top);
                } else {
                    self.items.push(Item::SkipBr(format!("decfsz {}, f", m.text()), top));
                }
                self.depth -= 1;
                self.label(&end);
            }
            St::Break => match self.loops.last().cloned() {
                Some((_, end)) => {
                    self.unwind_saves(self.loops.len());
                    self.br(Cc::Always, &end);
                }
                None => self.err("Break outside a loop"),
            },
            St::Continue => match self.loops.last().cloned() {
                Some((cont, _)) => {
                    self.unwind_saves(self.loops.len());
                    self.br(Cc::Always, &cont);
                }
                None => self.err("Continue outside a loop"),
            },
            St::Return => {
                self.unwind_saves(0);
                match self.isr_end.clone().or_else(|| self.swret_end.clone()) {
                    Some(end) => self.br(Cc::Always, &end),
                    None => self.ins("return"),
                }
            }
            St::Goto(l) => {
                let name = self.p.label_names[*l].clone();
                self.br(Cc::Always, &name);
            }
            St::GoSub(l) => {
                let name = self.p.label_names[*l].clone();
                self.call(&name);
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
                for l in lines {
                    for tok in l.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_')) {
                        if let Some(i) = self.p.vars.iter().position(|v| v.asm == tok) {
                            self.uses[i] += weight(self.depth);
                        }
                        if let Some(f) = self.p.funcs.iter().position(|f| f.asm == tok) {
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
            St::Halt => self.br(Cc::Always, "__halt"),
            St::Int { level, on } => self.int_control(*level, *on),
            St::Save { id, items, body } => self.save_block(*id, items, body),
        }
        self.temp_cur = mark;
        self.items.push(Item::Fence);
    }

    // ---- stores ----------------------------------------------------------------------------

    pub fn store(&mut self, p: &Place, e: &Ex) {
        if p.dbit.is_some() {
            self.unsupported("a bit of an array element chosen at run time");
            return;
        }
        if p.is_bit() {
            self.store_bit(p, e);
            return;
        }
        let w = p.width();
        let n = (w / 8) as u32;
        let e = fit(e, w);
        if let Some(m) = self.place_mem(p) {
            // `w = @x`: the address of a variable or register is a constant, written straight into the destination.
            let e = match &e.k {
                ExK::Addr(q) => match self.const_fsr_addr(q) {
                    Some(a) => Ex::konst(a & 0xFFFF, e.w, false),
                    None => e,
                },
                _ => e,
            };
            if let ExK::Const(v) = e.k {
                let mut last: Option<u32> = None;
                for k in 0..n {
                    let b = (v >> (8 * k)) & 0xFF;
                    if b == 0 {
                        self.fo("clrf", &m.at(k));
                    } else {
                        if last != Some(b) {
                            self.ins(format!("movlw 0x{b:02X}"));
                            last = Some(b);
                        }
                        self.fo("movwf", &m.at(k));
                    }
                }
                return;
            }
            // `x = x >> 1`, `x = x << 1`: each byte is read and written once, as through the accumulator, so a volatile
            // variable is shifted where it is too.
            if self.tgt.opt
                && let ExK::Bin(op @ (BinKind::Shl | BinKind::Shr), l, k) = &e.k
                && k.as_const() == Some(1)
                && matches!(&l.k, ExK::Load(lp) if lp == p)
                && matches!(p.base, Base::Var(_))
                && l.w == w
            {
                if *op == BinKind::Shl {
                    for i in 0..n {
                        self.fop(if i == 0 { "lslf" } else { "rlf" }, &m.at(i), "f");
                    }
                } else {
                    for i in (0..n).rev() {
                        self.fop(
                            if i < n - 1 {
                                "rrf"
                            } else if e.signed {
                                "asrf"
                            } else {
                                "lsrf"
                            },
                            &m.at(i),
                            "f",
                        );
                    }
                }
                return;
            }
            // `x = x op y` is done in place, byte by byte, without going through the accumulator.
            if let ExK::Bin(op @ (BinKind::Add | BinKind::Sub | BinKind::And | BinKind::Or | BinKind::Xor), l, r) = &e.k
                && matches!(&l.k, ExK::Load(lp) if lp == p)
                && l.w == w
                && !r.has_call()
                && !matches!(&r.k, ExK::Load(rp) if rp != p && rp.base == p.base)
            {
                self.in_place(p, &m, *op, &fit(r, w));
                return;
            }
            // `w = F(...)` of a routine that leaves its value in its result variable: copied from there byte by byte,
            // not into __A first.
            if n > 1
                && let ExK::Call(f, args) = &e.k
                && e.w == w
                && !self.recursive_call(*f)
                && !self.p.funcs[*f].reg
                && let Some(r) = self.p.funcs[*f].result
                && self.p.vars[r].bytes == n
            {
                self.call_func(*f, args, true);
                for k in 0..n {
                    let rm = self.var_mem(r, k);
                    self.fop("movf", &rm, "w");
                    self.fo("movwf", &m.at(k));
                }
                return;
            }
            // A plain variable (or an unsigned narrower one, zero-extended) stored to memory byte by byte through WREG,
            // not evaluated into __A and copied from there. A source that shares storage with the destination at another
            // offset (an array element's alias) still goes through __A, which reads every byte before the first store.
            if n > 1 {
                let src = match &e.k {
                    ExK::Conv(x) if !x.signed && x.w < e.w && matches!(x.k, ExK::Load(_)) => x,
                    _ => &e,
                };
                if let ExK::Load(rp) = &src.k
                    && self.simple(src)
                    && !(rp != p && rp.base == p.base)
                {
                    let o = self.operand(&e);
                    for k in 0..n {
                        match self.opd_byte(&o, k) {
                            Sb::K(0) => self.fo("clrf", &m.at(k)),
                            sb => {
                                self.ld_w(&sb);
                                self.fo("movwf", &m.at(k));
                            }
                        }
                    }
                    return;
                }
            }
            // A wider value read through FSR0 goes straight to the destination, not into __A first.
            if n > 1 && self.tgt.opt {
                let src = match &e.k {
                    ExK::Conv(x) if x.w == w => x,
                    _ => &e,
                };
                if let ExK::Load(rp) = &src.k
                    && rp.indirect()
                    && !rp.is_bit()
                    && rp.width() == w
                    && rp.base != p.base
                    && !matches!(rp.base, Base::FlashNext(_))
                {
                    let fsr = match self.pair_walk_fsr(rp) {
                        Some(f) => f,
                        None => {
                            self.set_fsr(0, rp);
                            0
                        }
                    };
                    for k in 0..n {
                        self.ins(format!("moviw {k}[FSR{fsr}]"));
                        self.fo("movwf", &m.at(k));
                    }
                    return;
                }
            }
            self.ev(&e);
            if n == 1 {
                self.fo("movwf", &m);
            } else {
                for k in 0..n {
                    let a = self.a(k);
                    self.fop("movf", &a, "w");
                    self.fo("movwf", &m.at(k));
                }
            }
            return;
        }
        if self.tgt.opt && self.element_op(p, &e) {
            return;
        }
        // Through FSR0. A value that is cheap to compute afterwards is computed after the pointer is set;
        // anything else is evaluated first and parked in the temporary area.
        if self.simple(&e) {
            self.set_fsr(0, p);
            let o = self.operand(&e);
            for k in 0..n {
                let s = self.opd_byte(&o, k);
                self.ld_w(&s);
                self.ins(format!("movwi {k}[FSR0]"));
            }
            return;
        }
        // One byte worked out without FSR0: after the pointer is set too, so that it goes from WREG to its place.
        if n == 1 && self.tgt.opt && crate::codegen::byte_math(&e) && !p.sel().any(|x| x.has_call()) {
            self.set_fsr(0, p);
            self.ev(&e);
            self.ins("movwi 0[FSR0]");
            return;
        }
        let o = self.operand(&e);
        self.set_fsr(0, p);
        for k in 0..n {
            let s = self.opd_byte(&o, k);
            self.ld_w(&s);
            self.ins(format!("movwi {k}[FSR0]"));
        }
    }

    /// `a[i] = a[i] op r`: the pointer is set once, and the element is changed where it is. Not where the address is made of
    /// something volatile, which the statement reads twice.
    fn element_op(&mut self, p: &Place, e: &Ex) -> bool {
        let n = p.bytes();
        let ExK::Bin(op @ (BinKind::Add | BinKind::Sub | BinKind::And | BinKind::Or | BinKind::Xor), l, r) = &e.k else { return false };
        let same = |x: &Ex| matches!(&x.k, ExK::Load(q) if q == p) && x.w == e.w;
        let r = if same(l) {
            &**r
        } else if *op != BinKind::Sub && same(r) {
            &**l
        } else {
            return false;
        };
        // (a loop that walks an array keeps FSR0 at the element: it may not move)
        let once = crate::ir::steady_address(&self.p.vars, p);
        if u32::from(e.w) != 8 * n
            || p.is_bit()
            || matches!(p.base, Base::FlashNext(_))
            || r.has_call()
            || !once
            || n > 1 && (self.walk.is_some() || !self.pair_walk.is_empty())
        {
            return false;
        }
        // (a constant taken away is one added)
        let (op, k) = match (r.as_const(), op) {
            (Some(k), BinKind::Sub) => (&BinKind::Add, Some(k.wrapping_neg() & mask(e.w))),
            (Some(k), _) => (op, Some(k & mask(e.w))),
            _ => (op, None),
        };
        let o = match k {
            Some(k) => Opd::K(k),
            None => self.operand_nz(r),
        };
        self.set_fsr(0, p);
        if *op == BinKind::Add && (k == Some(1) || n == 1 && k == Some(0xFF)) {
            self.ins(if k == Some(1) { "incf INDF0, f" } else { "decf INDF0, f" });
            for _ in 1..n {
                self.ins("addfsr FSR0, 1");
                self.ins("btfsc STATUS, 2");
                self.ins("incf INDF0, f");
            }
            return true;
        }
        let mut at = 0;
        for i in 0..n {
            let s = self.opd_byte(&o, i);
            if matches!((op, &s), (BinKind::And, Sb::K(0xFF)) | (BinKind::Or | BinKind::Xor, Sb::K(0))) {
                continue;
            }
            if i > at {
                self.ins(format!("addfsr FSR0, {}", i - at));
                at = i;
            }
            if matches!((op, &s), (BinKind::And, Sb::K(0))) {
                self.ins("clrf INDF0");
                continue;
            }
            self.ld_w(&s);
            let name = match (op, i) {
                (BinKind::Add, 0) => "addwf",
                (BinKind::Add, _) => "addwfc",
                (BinKind::Sub, 0) => "subwf",
                (BinKind::Sub, _) => "subwfb",
                (BinKind::And, _) => "andwf",
                (BinKind::Or, _) => "iorwf",
                _ => "xorwf",
            };
            self.ins(format!("{name} INDF0, f"));
        }
        true
    }

    /// `place = place op r` on the variable's own bytes.
    fn in_place(&mut self, p: &Place, m: &Mem, op: BinKind, r: &Ex) {
        let n = p.bytes();
        // A constant added or subtracted is the same as an increment of the place.
        if let Some(k) = r.as_const() {
            match op {
                BinKind::Add => return self.add_const(p, k),
                BinKind::Sub => return self.add_const(p, k.wrapping_neg()),
                _ => {}
            }
        }
        // A zero-extended operand that needs code is worked out at its own width (`crc = crc Xor data(i)` on a LongWord): the upper bytes are zero.
        let o = self.operand_nz(r);
        for i in 0..n {
            let s = self.opd_byte(&o, i);
            match (op, &s) {
                (BinKind::And, Sb::K(0xFF)) | (BinKind::Or | BinKind::Xor, Sb::K(0)) => continue,
                (BinKind::And, Sb::K(0)) => {
                    self.fo("clrf", &m.at(i));
                    continue;
                }
                _ => {}
            }
            self.ld_w(&s);
            let name = match (op, i) {
                (BinKind::Add, 0) => "addwf",
                (BinKind::Add, _) => "addwfc",
                (BinKind::Sub, 0) => "subwf",
                (BinKind::Sub, _) => "subwfb",
                (BinKind::And, _) => "andwf",
                (BinKind::Or, _) => "iorwf",
                _ => "xorwf",
            };
            self.fop(name, &m.at(i), "f");
        }
    }

    /// Assignment to a single bit: any non-zero value sets it.
    fn store_bit(&mut self, p: &Place, e: &Ex) {
        let bit = p.bit.expect("bit place");
        if let Some(v) = e.as_const() {
            self.bit_op(p, if v & 1 != 0 { 1 } else { 0 });
            return;
        }
        let (set, end) = (self.fresh(), self.fresh());
        let e8 = fit(e, 8);
        // Evaluate first (it may use FSR0), then act on the bit.
        let o = self.operand(&e8);
        let s = self.opd_byte(&o, 0);
        self.ld_w(&s);
        self.ins("andlw 1");
        self.br(Cc::Nz, &set);
        self.bit_op(p, 0);
        self.br(Cc::Always, &end);
        self.label(&set);
        self.bit_op(p, 1);
        self.label(&end);
        let _ = bit;
    }

    /// 0 clears the bit, 1 sets it, 2 toggles it.
    fn bit_op(&mut self, p: &Place, op: u8) {
        let bit = p.bit.expect("bit place");
        if let Some(m) = self.place_mem(p) {
            match op {
                0 => self.fbit("bcf", &m, bit),
                1 => self.fbit("bsf", &m, bit),
                _ => {
                    self.ins(format!("movlw 0x{:02X}", 1u32 << bit));
                    self.fop("xorwf", &m, "f");
                }
            }
            return;
        }
        self.set_fsr(0, p);
        let mask = 1u32 << bit;
        match op {
            0 => {
                self.ins(format!("movlw 0x{:02X}", !mask & 0xFF));
                self.ins("andwf INDF0, f");
            }
            1 => {
                self.ins(format!("movlw 0x{mask:02X}"));
                self.ins("iorwf INDF0, f");
            }
            _ => {
                self.ins(format!("movlw 0x{mask:02X}"));
                self.ins("xorwf INDF0, f");
            }
        }
    }

    fn clear_place(&mut self, p: &Place) {
        if p.is_bit() {
            self.bit_op(p, 0);
            return;
        }
        let n = p.bytes();
        if let Some(m) = self.place_mem(p) {
            for k in 0..n {
                self.fo("clrf", &m.at(k));
            }
        } else {
            self.set_fsr(0, p);
            self.ins("clrw");
            for k in 0..n {
                self.ins(format!("movwi {k}[FSR0]"));
            }
        }
    }

    fn clear_mem(&mut self, p: &Place, n: u32) {
        if let Some(m) = self.place_mem(p)
            && n <= 4
            && !self.crosses_bank(&m, n)
        {
            for k in 0..n {
                self.fo("clrf", &m.at(k));
            }
            return;
        }
        self.set_fsr(0, p);
        self.counted_loop(n, true, &["movwi FSR0++"]);
    }

    /// `n` passes of `body` (instructions that leave WREG alone unless they are the move itself), counted in D0
    /// (and D1 above 255). With `zero` WREG is cleared first and holds 0 for the whole loop.
    fn counted_loop(&mut self, n: u32, zero: bool, body: &[&str]) {
        let d0 = self.d(0);
        let l = self.fresh();
        if n <= 255 {
            self.ins(format!("movlw {n}"));
            self.fo("movwf", &d0);
        } else {
            // The low counter runs `n mod 256` passes the first time round and 256 after that.
            let d1 = self.d(1);
            self.ins(format!("movlw {}", n & 0xFF));
            self.fo("movwf", &d0);
            self.ins(format!("movlw {}", (n >> 8) + u32::from(n & 0xFF != 0)));
            self.fo("movwf", &d1);
        }
        if zero {
            self.ins("clrw");
        }
        self.label(&l);
        for b in body {
            self.ins(*b);
        }
        self.items.push(Item::SkipBr(format!("decfsz {}, f", d0.text()), l.clone()));
        if n > 255 {
            let d1 = self.d(1);
            self.items.push(Item::SkipBr(format!("decfsz {}, f", d1.text()), l));
        }
    }

    fn crosses_bank(&self, m: &Mem, n: u32) -> bool {
        match (m.addr(), m.at(n.saturating_sub(1)).addr()) {
            (Some(a), Some(b)) => a >> 7 != b >> 7,
            _ => false,
        }
    }

    fn copy_mem(&mut self, dst: &Place, src: &Place, bytes: u32) {
        if let (Some(d), Some(s)) = (self.place_mem(dst), self.place_mem(src))
            && bytes <= 4
            && !self.crosses_bank(&d, bytes)
            && !self.crosses_bank(&s, bytes)
        {
            self.copy_bytes(&d, &s, bytes);
            return;
        }
        if src.idx.as_ref().is_some_and(|i| i.uses_fsr()) {
            self.unsupported("a copy whose source index reads an array");
            return;
        }
        // Destination first: its index may be worked out with FSR0.
        self.set_fsr(1, dst);
        self.set_fsr(0, src);
        self.counted_loop(bytes, false, &["moviw FSR0++", "movwi FSR1++"]);
    }

    pub fn add_const(&mut self, p: &Place, k: u32) {
        let w = p.width();
        let n = (w / 8) as u32;
        let kk = k & crate::ir::mask(w);
        if kk == 0 && !p.is_bit() {
            return;
        }
        if !p.is_bit()
            && let Some(m) = self.place_mem(p)
        {
            self.sel(&m);
            if n == 1 {
                match kk {
                    1 => self.fop("incf", &m, "f"),
                    255 => self.fop("decf", &m, "f"),
                    _ => {
                        self.ins(format!("movlw 0x{kk:02X}"));
                        self.fop("addwf", &m, "f");
                    }
                }
            } else if kk == 1 && !self.crosses_bank(&m, n) {
                // The skip must jump over exactly one instruction, so no bank switch may sit between them.
                self.fop("incf", &m, "f");
                for i in 1..n {
                    self.ins("btfsc STATUS, 2");
                    self.fop("incf", &m.at(i), "f");
                }
            } else {
                for i in 0..n {
                    let b = (kk >> (8 * i)) & 0xFF;
                    if i > 0 && b == 0 {
                        self.ins("movlw 0");
                    } else {
                        self.ins(format!("movlw 0x{b:02X}"));
                    }
                    self.fop(if i == 0 { "addwf" } else { "addwfc" }, &m.at(i), "f");
                }
            }
            return;
        }
        let cur = Ex::new(ExK::Load(p.clone()), w, p.signed());
        let sum = Ex::new(ExK::Bin(BinKind::Add, Box::new(cur), Box::new(Ex::konst(kk, w, p.signed()))), w, p.signed());
        self.store(p, &sum);
    }

    /// The array a `For` over a Byte variable from a constant, stepping up by one, can walk with FSR0: (array, loop
    /// variable, element offset, start value, byte stride). Not inside another walking loop, and not when an interrupt handler can
    /// see the variable.
    fn walk_plan(&mut self, var: &Place, from: &Ex, step: i64, body: &[S]) -> Option<(VarId, VarId, u32, u32, u32)> {
        if !self.tgt.opt || self.walk.is_some() || step != 1 || var.width() != 8 || var.signed() {
            return None;
        }
        let Base::Var(iv) = var.base else { return None };
        let v = &self.p.vars[iv];
        if var.off != 0 || var.idx.is_some() || var.bit.is_some() || var.dbit.is_some() || v.bytes != 1 || v.by_ref || v.volatile {
            return None;
        }
        if !crate::opt::interrupt_vars(self.p).is_some_and(|s| !s.contains(&iv)) {
            return None;
        }
        let start = from.as_const()?;
        let mut st = crate::codegen::WalkScan { no_flash: true, words: true, ..Default::default() };
        if !crate::codegen::walk_block(body, iv, &mut st) {
            return None;
        }
        let (arr, off) = st.found?;
        let a = &self.p.vars[arr];
        (!a.by_ref && !a.volatile && arr != iv).then_some((arr, iv, off, start, st.stride))
    }

    /// Two read-only streams. Keep pointers stationary during the body so arithmetic can
    /// read operands in either order; step both at the common loop tail.
    fn pair_walk_plan(&self, var: &Place, from: &Ex, limit: &Ex, step: i64, body: &[S]) -> Option<Vec<(VarId, VarId, u32, u32)>> {
        if !self.tgt.opt
            || self.walk.is_some()
            || !self.pair_walk.is_empty()
            || step != 1
            || var.width() != 8
            || var.signed()
            || var.indirect()
            || var.off != 0
            || var.bit.is_some()
            || var.dbit.is_some()
        {
            return None;
        }
        let Base::Var(iv) = var.base else { return None };
        let v = &self.p.vars[iv];
        if v.by_ref || v.volatile || v.bytes != 1 || !crate::opt::interrupt_vars(self.p).is_some_and(|s| !s.contains(&iv)) {
            return None;
        }
        let (start, last) = (from.as_const()?, limit.as_const()?);
        if start > last || last > 255 || body.iter().any(|s| matches!(&s.st, St::Assign(p, _) if p.indirect())) {
            return None;
        }
        let (found, _) = crate::codegen::stream_scan(body, iv)?;
        if found.len() != 2 {
            return None;
        }
        let mut plan = Vec::new();
        for (arr, off, k, stride, count) in found {
            let a = &self.p.vars[arr];
            if k != 0 || count != 1 || a.by_ref || a.volatile || arr == iv {
                return None;
            }
            plan.push((arr, iv, off, stride));
        }
        Some(plan)
    }

    /// A single descending element copy. Two stationary pointers preserve source order
    /// even when the arrays overlap; byte offsets never mutate either pointer in the body.
    fn descending_copy_plan(&self, var: &Place, from: &Ex, limit: &Ex, step: i64, body: &[S]) -> Option<Vec<(Place, u32)>> {
        if !self.tgt.opt
            || self.walk.is_some()
            || !self.pair_walk.is_empty()
            || step != -1
            || var.width() != 8
            || var.signed()
            || var.indirect()
            || var.off != 0
            || var.bit.is_some()
            || var.dbit.is_some()
        {
            return None;
        }
        let Base::Var(iv) = var.base else { return None };
        let v = &self.p.vars[iv];
        if v.by_ref || v.volatile || v.bytes != 1 || !crate::opt::interrupt_vars(self.p).is_some_and(|s| !s.contains(&iv)) {
            return None;
        }
        let (start, last) = (from.as_const()?, limit.as_const()?);
        if start > 255 || last > start {
            return None;
        }
        let [stmt] = body else { return None };
        let St::Assign(dst, value) = &stmt.st else { return None };
        let ExK::Load(src) = &value.k else { return None };
        if dst.width() != src.width() || dst.signed() != src.signed() {
            return None;
        }
        let mut plan = Vec::new();
        for p in [dst, src] {
            let (arr, off, k, stride) = crate::codegen::stream_elem(p, iv)?;
            let a = &self.p.vars[arr];
            if a.by_ref || a.volatile || arr == iv {
                return None;
            }
            // Byte index arithmetic must not wrap: a linear pointer would differ.
            if last as i64 + (k as i64) < 0 || start as i64 + k as i64 > 255 {
                return None;
            }
            let first = off.checked_add((start as i64 + k as i64) as u32 * stride)?;
            if first.checked_add(stride)? > a.bytes {
                return None;
            }
            plan.push((Place { base: Base::Var(arr), off: first, idx: None, bit: None, dbit: None, ty: p.ty.clone() }, stride));
        }
        Some(plan)
    }

    fn for_loop(&mut self, var: &Place, from: &Ex, limit: &Ex, step: i64, body: &[S], free: bool) {
        let (w, sg) = (var.width(), var.signed());
        let load = |p: &Place| Ex::new(ExK::Load(p.clone()), w, sg);
        self.store(var, from);
        let (top, cont, end) = (self.fresh(), self.fresh(), self.fresh());
        let runs = match (from.as_const(), limit.as_const()) {
            (Some(f), Some(l)) => {
                let v = |x: u32| if sg { sign_ext(x, w) } else { x as i64 };
                if step > 0 { v(f) <= v(l) } else { v(f) >= v(l) }
            }
            _ => false,
        };
        self.depth += 1;
        if !runs {
            let kind = if step > 0 { CmpKind::Gt } else { CmpKind::Lt };
            self.cmp_jump(kind, &load(var), limit, &end, true);
        }
        // A Byte or Word array indexed by the loop variable and nothing else through an FSR: FSR0 walks the array, set once
        // here and stepped with `addfsr` at the end of each pass (see `codegen::walk_block` for what the body may hold).
        let copy = self.descending_copy_plan(var, from, limit, step, body);
        let walking = self.walk_plan(var, from, step, body);
        let pair = if walking.is_none() { self.pair_walk_plan(var, from, limit, step, body) } else { None };
        if let Some(plan) = &pair {
            for (fsr, &(arr, _, off, stride)) in plan.iter().enumerate() {
                let first = Place {
                    base: Base::Var(arr),
                    off: off + from.as_const().unwrap() * stride,
                    idx: None,
                    bit: None,
                    dbit: None,
                    ty: crate::types::BYTE,
                };
                self.set_fsr(fsr as u32, &first);
            }
            self.pair_walk = plan.clone();
        }
        if let Some((arr, iv, off, start, stride)) = walking {
            let first = Place { base: Base::Var(arr), off: off + start * stride, idx: None, bit: None, dbit: None, ty: crate::types::BYTE };
            self.set_fsr(0, &first);
            self.walk = Some((arr, iv, off, stride));
        }
        if let Some(plan) = &copy {
            for (fsr, (p, _)) in plan.iter().enumerate() {
                self.set_fsr(fsr as u32, p);
            }
        }
        self.label(&top);
        self.loops.push((cont.clone(), end.clone()));
        if let Some(plan) = &copy {
            self.line_marker(body[0].span);
            self.span = body[0].span;
            // Read the complete value before writing, matching normal assignment semantics.
            for k in 0..plan[0].1 {
                self.ins(format!("moviw {k}[FSR1]"));
                let a = self.a(k);
                self.fo("movwf", &a);
            }
            for k in 0..plan[0].1 {
                let a = self.a(k);
                self.fop("movf", &a, "w");
                self.ins(format!("movwi {k}[FSR0]"));
            }
        } else {
            self.block(body);
        }
        self.loops.pop();
        self.label(&cont);
        if let Some(plan) = copy {
            for (fsr, (_, stride)) in plan.into_iter().enumerate() {
                self.ins(format!("addfsr FSR{fsr}, -{stride}"));
            }
        }
        if let Some((_, _, _, _, stride)) = walking {
            self.walk = None;
            self.ins(format!("addfsr FSR0, {stride}"));
        }
        if let Some(plan) = pair {
            self.pair_walk.clear();
            for (fsr, (_, _, _, stride)) in plan.into_iter().enumerate() {
                self.ins(format!("addfsr FSR{fsr}, {stride}"));
            }
        }
        // Nothing reads the variable after the loop: step first, then go round again unless the limit was just left.
        if free
            && self.tgt.opt
            && (step == 1 || step == -1)
            && let Some(l) = limit.as_const()
        {
            let m = if w >= 32 { u32::MAX } else { (1u32 << w) - 1 };
            self.add_const(var, step as u32);
            // (minus one in a byte is `incfsz v, w`, as short as the bit test)
            let bit = crate::ir::end_bit(from, limit, step, w, sg).filter(|_| step > 0 || w > 8);
            if let (Some(b), Some(vm)) = (bit, self.place_mem(var)) {
                let byte = vm.at(u32::from(b / 8));
                self.sel(&byte);
                self.items.push(Item::SkipBr(format!("btfss {}, {}", byte.text(), b % 8), top));
            } else {
                self.cmp_jump(CmpKind::Ne, &load(var), &Ex::konst(l.wrapping_add(step as u32) & m, w, sg), &top, true);
            }
            self.depth -= 1;
            self.label(&end);
            return;
        }
        if step == 1 || step == -1 {
            self.cmp_jump(CmpKind::Eq, &load(var), limit, &end, true);
        } else {
            // Leave when fewer than |step| remain, so the counter never wraps past the limit.
            let (a, b) = if step > 0 { (limit.clone(), load(var)) } else { (load(var), limit.clone()) };
            let rem = Ex::new(ExK::Bin(BinKind::Sub, Box::new(Ex { signed: false, ..a }), Box::new(Ex { signed: false, ..b })), w, false);
            let k = Ex::konst(step.unsigned_abs() as u32, w, false);
            self.cmp_jump(CmpKind::Lt, &rem, &k, &end, true);
        }
        self.add_const(var, step as u32);
        self.br(Cc::Always, &top);
        self.depth -= 1;
        self.label(&end);
    }

    // ---- strings ------------------------------------------------------------------------------

    /// Points FSR1 at a string literal in program memory (stored once, Null-terminated).
    pub fn point_flash(&mut self, lit: &[u8]) {
        let n = match self.lits.iter().position(|l| l == lit) {
            Some(n) => n,
            None => {
                self.lits.push(lit.to_vec());
                self.lits.len() - 1
            }
        };
        self.ins(format!("movlw low __STR{n}"));
        self.ins("movwf FSR1L");
        self.ins(format!("movlw (high __STR{n}) | 0x80"));
        self.ins("movwf FSR1H");
    }

    pub fn call_helper(&mut self, name: &str) {
        self.helpers.insert(name.to_string());
        self.call(&format!("__{name}"));
    }

    /// A string operand as a RAM string: a concatenation is built into its hidden String first.
    pub(super) fn cat_built(&mut self, s: &StrSrc) -> StrSrc {
        let StrSrc::Cat { tmp, parts } = s else { return s.clone() };
        let crate::types::Ty::Str(cap) = tmp.ty else {
            self.err("internal: a concatenation without a String to hold it");
            return s.clone();
        };
        self.str_set(tmp, cap, parts, false);
        StrSrc::Ram(tmp.clone())
    }

    /// `dst = parts[0] + parts[1] + ...` through the string helpers: FSR0 is the write pointer, `D2` the room
    /// left, and each part is appended and the text Null-terminated.
    fn str_set(&mut self, dst: &Place, cap: u32, parts: &[StrSrc], keep: bool) {
        let todo = &parts[keep as usize..];
        if keep && todo.is_empty() {
            return;
        }
        if cap > 255 {
            self.unsupported("a string longer than 255 characters");
            return;
        }
        // Char values other than constants are read first: computing one can use FSR0 and the scratch bytes, and a
        // plain variable (`s(0)` of the target itself) must not be read after earlier parts have been written over it.
        let mut saved: Vec<Option<Mem>> = Vec::new();
        for p in todo {
            match p {
                StrSrc::Char(e) if e.as_const().is_none() => {
                    let e8 = fit(e, 8);
                    self.ev(&e8);
                    let t = self.temp(1);
                    self.fo("movwf", &t);
                    saved.push(Some(t));
                }
                _ => saved.push(None),
            }
        }
        // A source addressed with a run-time index that itself reads through an FSR would undo the pointer set up before it.
        if todo.iter().any(|p| matches!(p, StrSrc::Ram(pl) if pl.idx.as_ref().is_some_and(|i| i.uses_fsr()))) {
            self.unsupported("a string element whose index reads an array");
            return;
        }
        self.set_fsr(0, dst);
        let d0 = self.d(2);
        self.ins(format!("movlw {cap}"));
        self.fo("movwf", &d0);
        if keep {
            self.call_helper("stre1");
        }
        let mut wrote = keep;
        for (p, t) in todo.iter().zip(&saved) {
            match p {
                StrSrc::Ram(pl) => {
                    self.set_fsr(1, pl);
                    self.call_helper("strs1");
                    wrote = true;
                }
                StrSrc::Lit(b) if b.is_empty() => {}
                StrSrc::Lit(b) => {
                    self.point_flash(b);
                    self.call_helper("strs1");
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
                    self.call_helper("strc1");
                    wrote = true;
                }
            }
        }
        if !wrote {
            self.ins("clrw");
            self.ins("movwi 0[FSR0]");
        }
    }

    // ---- calls --------------------------------------------------------------------------------

    /// True when a call from the routine being generated to `f` can come back to it.
    pub fn recursive_call(&self, f: FuncId) -> bool {
        self.cur < self.p.funcs.len() && (f == self.cur || self.reach[f].contains(&self.cur))
    }

    /// Every byte of the running routine's frame: its variables and its temporary area.
    fn frame_bytes(&mut self) -> Vec<Mem> {
        let mut out = Vec::new();
        for i in 0..self.p.vars.len() {
            let v = &self.p.vars[i];
            if v.owner != Some(self.cur) || v.bytes == 0 {
                continue;
            }
            let bytes = v.bytes;
            if self.layout.is_some_and(|l| l.size[i] == 0) {
                continue;
            }
            let m = self.var_mem(i, 0);
            out.extend((0..bytes).map(|k| m.at(k)));
        }
        let obj = self.nvars + 4 + self.cur;
        let tn = match self.layout {
            Some(l) => l.size[obj],
            None => self.temp_max[self.cur],
        };
        let sym = format!("{}__TMP", self.cur_asm);
        let tm = self.obj_mem(obj, sym, 0);
        out.extend((0..tn).map(|k| tm.at(k)));
        out
    }

    /// FSR0 = the software stack pointer.
    fn load_ssp(&mut self) -> (Mem, Mem) {
        let obj = self.nvars + 4 + self.p.funcs.len() + 1 + self.p.n_saves + self.p.isrs.len() + 1;
        let base = self.layout.and_then(|l| l.addr[obj]);
        let lo = Mem { sym: "__SSP".into(), base, off: 0, lin: false };
        let hi = lo.at(1);
        self.ins(format!("movf {}, w", lo.text()));
        self.ins("movwf FSR0L");
        self.ins(format!("movf {}, w", hi.text()));
        self.ins("movwf FSR0H");
        (lo, hi)
    }

    fn save_ssp(&mut self, lo: &Mem, hi: &Mem) {
        self.ins("movf FSR0L, w");
        self.ins(format!("movwf {}", lo.text()));
        self.ins("movf FSR0H, w");
        self.ins(format!("movwf {}", hi.text()));
    }

    /// Calls routine `f`. `want` is set when the value is wanted: after a recursive call it is left in A (the
    /// caller's frame is put back first, which uses WREG); otherwise the caller reads the result variable.
    pub fn call_func(&mut self, f: FuncId, args: &[(Place, Ex)], want: bool) {
        self.called.insert(f);
        self.calls[self.cur].insert(f);
        // A recursive call would run over this activation's variables, so they wait on the software stack for
        // the call and are put back after it.
        let rec = self.recursive_call(f);
        let frame = if rec { self.frame_bytes() } else { Vec::new() };
        if rec {
            // A call in an argument pushes the frame again before the first push is popped.
            self.soft_cur += frame.len() as u32;
            self.soft_peak = self.soft_peak.max(self.soft_cur);
            self.soft_max = self.soft_max.max(self.soft_cur);
            // The pointer moves past the frame before the frame is written: a handler that runs meanwhile and enters a
            // recursive routine pushes above it, not over the bytes being copied.
            let (lo, hi) = self.load_ssp();
            let n = frame.len() as u32;
            self.ins(format!("movlw 0x{:02X}", n & 0xFF));
            self.ins(format!("addwf {}, f", lo.text()));
            self.ins(format!("movlw 0x{:02X}", (n >> 8) & 0xFF));
            self.ins(format!("addwfc {}, f", hi.text()));
            for m in &frame {
                self.fop("movf", m, "w");
                self.ins("movwi FSR0++");
            }
        }
        if self.p.funcs[f].reg && !rec {
            match args {
                [(_, a)] => self.load_ab(a, None),
                [(_, a), (_, b)] => match b.sign_flipped() {
                    Some(x) => {
                        self.load_ab(a, Some(x));
                        self.ins("movlw 0x80");
                        let b3 = self.b(3);
                        self.fop("xorwf", &b3, "f");
                    }
                    None => self.load_ab(a, Some(b)),
                },
                _ => self.err("a register-call routine takes one or two operands"),
            }
            let asm = self.p.funcs[f].asm.clone();
            self.call(&asm);
            return;
        }
        // An argument that calls a routine is evaluated first, into the temporary area, so the parameters
        // being filled in cannot be overwritten by a nested call to the same routine. A recursive call stores
        // into the very parameters its arguments may read, so with several arguments they all go through
        // the temporary area.
        let park_all = rec && args.len() > 1;
        let mut parked: Vec<Option<Opd>> = Vec::new();
        for (p, e) in args {
            if e.has_call() || park_all {
                let e = fit(e, p.width());
                let n = (e.w / 8) as u32;
                self.ev(&e);
                let t = self.temp(n);
                self.spill(&t, n, e.w == 8);
                parked.push(Some(Opd::M(t)));
            } else {
                parked.push(None);
            }
        }
        for ((p, e), park) in args.iter().zip(parked) {
            match park {
                Some(o) => {
                    let n = p.bytes();
                    if let Some(m) = self.place_mem(p) {
                        for k in 0..n {
                            let s = self.opd_byte(&o, k);
                            self.ld_w(&s);
                            self.fo("movwf", &m.at(k));
                        }
                    } else {
                        self.set_fsr(0, p);
                        for k in 0..n {
                            let s = self.opd_byte(&o, k);
                            self.ld_w(&s);
                            self.ins(format!("movwi {k}[FSR0]"));
                        }
                    }
                }
                None => self.store(p, e),
            }
        }
        let asm = self.p.funcs[f].asm.clone();
        self.call(&asm);
        if rec {
            if want && let Some(rv) = self.p.funcs[f].result {
                let n = self.p.vars[rv].bytes;
                for k in 0..n {
                    let m = self.var_mem(rv, k);
                    self.fop("movf", &m, "w");
                    let a = self.a(k);
                    self.fo("movwf", &a);
                }
            }
            let (lo, hi) = self.load_ssp();
            for m in frame.iter().rev() {
                self.ins("moviw --FSR0");
                self.fo("movwf", m);
            }
            self.save_ssp(&lo, &hi);
            self.soft_cur -= frame.len() as u32;
            self.bsr = None;
        }
    }

    // ---- recursion: return addresses on the software stack -----------------------------------------

    /// Whether interrupts can be running, so that the return-stack accesses below need GIE clear: a handler, or raw
    /// assembly anywhere (it may enable interrupts behind the compiler's back).
    fn swret_masks(&self) -> bool {
        !self.p.isrs.is_empty() || crate::codegen::has_any_asm(self.p)
    }

    /// Clears GIE (INTCON bit 7, a core register) and leaves its old value in C, which the caller has cleared; nothing
    /// up to `gie_back` may change C. Retried as in `int_control`.
    fn gie_off(&mut self) {
        self.ins("btfsc INTCON, 7");
        self.ins("bsf STATUS, 0");
        let l = self.fresh();
        self.label(&l);
        self.ins("bcf INTCON, 7");
        self.items.push(Item::SkipBr("btfsc INTCON, 7".into(), l));
    }

    fn gie_back(&mut self) {
        self.ins("btfsc STATUS, 0");
        self.ins("bsf INTCON, 7");
    }

    /// `<setjmp.h>`: saves into `__jmp_state`, or restores from it, STKPTR and the TOSH:TOSL it points at, which are
    /// readable and writable [DS40002325C 9.5.1, p.52], PCLATH as the caller of `setjmp` expects it, and in a program with
    /// recursion the software stack pointer. Interrupts are kept out meanwhile. The restore returns, to the caller of the
    /// `setjmp` that saved the state.
    fn jmp_state(&mut self, restore: bool) {
        let Some(v) = self.p.vars.iter().position(|v| v.asm == "C___jmp_state") else {
            self.errors.push((self.span, "internal: <setjmp.h> without its state".into()));
            return;
        };
        let mut regs: Vec<Mem> = ["STKPTR", "TOSL", "TOSH", "PCLATH"].into_iter().map(|r| self.stack_reg(r)).collect();
        if (0..self.p.funcs.len()).any(|f| self.reach[f].contains(&f)) {
            let obj = self.nvars + 4 + self.p.funcs.len() + 1 + self.p.n_saves + self.p.isrs.len() + 1;
            let ssp = Mem { sym: "__SSP".into(), base: self.layout.and_then(|l| l.addr[obj]), off: 0, lin: false };
            regs.extend([ssp.clone(), ssp.at(1)]);
        }
        self.items.push(Item::Keep(true));
        self.ins("bcf STATUS, 0");
        self.gie_off();
        for (k, reg) in regs.into_iter().enumerate() {
            let kept = self.var_mem(v, k as u32);
            let (from, to) = if restore { (kept, reg) } else { (reg, kept) };
            self.fop("movf", &from, "w");
            self.fo("movwf", &to);
        }
        self.gie_back();
        if restore {
            self.ins("return");
        }
        self.items.push(Item::Keep(false));
    }

    fn stack_reg(&mut self, name: &str) -> Mem {
        self.sfr(name).unwrap_or_else(|| Mem { sym: name.to_string(), base: None, off: 0, lin: false })
    }

    /// Entry of a recursive routine on the enhanced mid-range core: the return address moves from the hardware stack
    /// (16 levels) to the software stack. The core has no PUSH or POP; STKPTR is moved and TOSH:TOSL, which are
    /// readable and writable, are read at the position it gives [DS40002343F 9.5.1, p.52-53]. Interrupts are kept out
    /// meanwhile (care is needed when STKPTR changes with interrupts enabled, p.53). As on the PIC18 (`codegen::Gen::
    /// swret_entry`), the software stack is first checked for room for this level, two bytes of return address and the
    /// most frame bytes the routine pushes before its next call, and an overflow sets STKOVF and resets.
    /// Returns the positions of the two `movlw` of the limit, which `swret_exit` fills in.
    pub fn swret_entry(&mut self) -> (usize, usize) {
        self.swret_used = true;
        let end = self.fresh();
        self.swret_end = Some(end);
        let obj = self.nvars + 4 + self.p.funcs.len() + 1 + self.p.n_saves + self.p.isrs.len() + 1;
        let lo = Mem { sym: "__SSP".into(), base: self.layout.and_then(|l| l.addr[obj]), off: 0, lin: false };
        self.items.push(Item::Keep(true));
        // C = 1 (no borrow) when the pointer (the next free byte) >= the limit.
        let at_lo = self.items.len();
        self.ins("movlw 0");
        self.fop("subwf", &lo, "w");
        let at_hi = self.items.len();
        self.ins("movlw 0");
        self.fop("subwfb", &lo.at(1), "w");
        let ovf = format!("{}__ovf", self.cur_asm);
        self.br(Cc::C, &ovf);
        // C is clear here.
        let mask = self.swret_masks();
        if mask {
            self.gie_off();
        }
        let (slo, shi) = self.load_ssp();
        for r in ["TOSL", "TOSH"] {
            let m = self.stack_reg(r);
            self.fop("movf", &m, "w");
            self.ins("movwi FSR0++");
        }
        let sp = self.stack_reg("STKPTR");
        self.fop("decf", &sp, "f");
        self.save_ssp(&slo, &shi);
        if mask {
            self.gie_back();
        }
        self.items.push(Item::Keep(false));
        (at_lo, at_hi)
    }

    /// The shared exit of a recursive routine: STKPTR moves up one, the return address goes back into TOSH:TOSL, then
    /// RETURN (results come back in memory, so W is free). Then the overflow trap.
    pub fn swret_exit(&mut self, at: (usize, usize)) {
        let end = self.swret_end.take().expect("swret_entry set the exit label");
        self.label(&end);
        self.items.push(Item::Keep(true));
        let mask = self.swret_masks();
        if mask {
            self.ins("bcf STATUS, 0");
            self.gie_off();
        }
        let (slo, shi) = self.load_ssp();
        let sp = self.stack_reg("STKPTR");
        self.fop("incf", &sp, "f");
        for r in ["TOSH", "TOSL"] {
            self.ins("moviw --FSR0");
            let m = self.stack_reg(r);
            self.fo("movwf", &m);
        }
        self.save_ssp(&slo, &shi);
        if mask {
            self.gie_back();
        }
        self.ins("return");
        let ovf = format!("{}__ovf", self.cur_asm);
        self.label(&ovf);
        if let Some((reg, bit)) = self.tgt.stkovf.clone()
            && let Some(m) = self.sfr(&reg)
        {
            self.fbit("bsf", &m, bit);
        }
        self.ins("reset");
        self.items.push(Item::Keep(false));
        // Overflow when the pointer + 2 + the frame bytes passes the end of the stack.
        let need = 2 + self.soft_peak;
        let sw = self.nvars + 4 + self.p.funcs.len() + 1 + self.p.n_saves + self.p.isrs.len();
        let lim = match self.layout {
            Some(l) => match l.addr[sw] {
                Some(a) if l.size[sw] >= need => fsr_addr(a) + l.size[sw] + 1 - need,
                _ => {
                    let name = self.p.funcs[self.cur].name.clone();
                    self.err(format!(
                        "the software stack ({} bytes) has no room for one level of the recursive routine `{name}`, which needs {need}",
                        l.size[sw]
                    ));
                    0
                }
            },
            None => 0,
        };
        self.items[at.0] = Item::Ins(Ins::new(format!("movlw 0x{:02X}", lim & 0xFF)));
        self.items[at.1] = Item::Ins(Ins::new(format!("movlw 0x{:02X}", (lim >> 8) & 0xFF)));
    }

    // ---- Save ... Restore -------------------------------------------------------------------------

    fn restore_copies(&mut self, pairs: &[(Mem, Mem)]) {
        for (slot, src) in pairs {
            self.fop("movf", slot, "w");
            self.fo("movwf", src);
        }
    }

    /// Emits the restore copies of the `Save` blocks opened inside `min_loops` loops or fewer (a jump out of them).
    fn unwind_saves(&mut self, min_loops: usize) {
        let lists: Vec<Vec<(Mem, Mem)>> = self.save_stack.iter().rev().filter(|(l, _)| *l >= min_loops).map(|(_, r)| r.clone()).collect();
        for r in lists {
            self.restore_copies(&r);
        }
    }

    /// Copies the working registers, variables and frames named by `items` to a private area, runs `body`, copies
    /// them back. In a handler the frames of everything the body calls are copied too (the interrupted code may
    /// be in the middle of using them).
    fn save_block(&mut self, id: usize, items: &[SaveIt], body: &[S]) {
        let mut bytes: Vec<Mem> = Vec::new();
        if self.layout.is_some() {
            let in_isr = self.isr_end.is_some();
            let mut callees = BTreeSet::new();
            stmt_calls(body, &mut callees);
            // An `Asm` block can call any routine whose address the program takes, and so can the routines it reaches.
            let mut lines = Vec::new();
            crate::opt::collect_asm(body, &mut lines);
            if !lines.is_empty() {
                callees.extend(crate::opt::address_taken(self.p));
            }
            let prev = crate::codegen::with_indirect_calls(self.p, &self.prev_calls);
            let closure = move |roots: &BTreeSet<FuncId>| {
                let mut all: BTreeSet<FuncId> = BTreeSet::new();
                let mut stack: Vec<FuncId> = roots.iter().copied().collect();
                while let Some(f) = stack.pop() {
                    if all.insert(f) {
                        stack.extend(prev[f].iter().copied());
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
            if items.contains(&SaveIt::Regs) {
                for r in 0..4 {
                    for k in 0..self.isr_scratch[r] {
                        bytes.push(self.scr(r, k));
                    }
                }
                if !in_isr {
                    for n in ["FSR0L", "FSR0H", "FSR1L", "FSR1H"] {
                        bytes.extend(self.sfr(n));
                    }
                }
            }
            for it in items {
                if let SaveIt::Var(v) = it {
                    for k in 0..self.p.vars[*v].bytes {
                        bytes.push(self.var_mem(*v, k));
                    }
                }
            }
            for f in closure(&roots) {
                for i in 0..self.p.vars.len() {
                    if self.p.vars[i].owner == Some(f) {
                        for k in 0..self.p.vars[i].bytes {
                            bytes.push(self.var_mem(i, k));
                        }
                    }
                }
                let obj = self.nvars + 4 + f;
                let n = self.layout.map_or(0, |l| l.size[obj]);
                let sym = format!("{}__TMP", self.p.funcs[f].asm);
                for k in 0..n {
                    bytes.push(Mem { sym: sym.clone(), base: self.layout.and_then(|l| l.addr[obj]), off: k, lin: true });
                }
            }
            // The same byte reached twice (a variable inside a frame) is copied once.
            let mut seen = BTreeSet::new();
            bytes.retain(|m| m.addr().is_none_or(|a| seen.insert(a)));
        }
        let obj = self.nvars + 4 + self.p.funcs.len() + 1 + id;
        if self.layout.is_some() {
            self.save_max[id] = self.save_max[id].max(bytes.len() as u32);
        }
        let area = format!("__SAV{id}");
        let pairs: Vec<(Mem, Mem)> = bytes
            .iter()
            .enumerate()
            .map(|(i, m)| (Mem { sym: area.clone(), base: self.layout.and_then(|l| l.addr[obj]), off: i as u32, lin: true }, m.clone()))
            .collect();
        for (slot, src) in &pairs {
            self.fop("movf", src, "w");
            self.fo("movwf", slot);
        }
        self.save_stack.push((self.loops.len(), pairs.clone()));
        self.block(body);
        self.save_stack.pop();
        self.restore_copies(&pairs);
        self.bsr = None;
    }

    // ---- ports, interrupts, delays ----------------------------------------------------------------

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
        let m = self.reg_mem(&t, ta, p.off);
        match p.bit {
            Some(b) => self.fbit(if output { "bcf" } else { "bsf" }, &m, b),
            None => {
                for i in 0..p.bytes() {
                    if output {
                        self.fo("clrf", &m.at(i));
                    } else {
                        self.ins("movlw 0xFF");
                        self.fo("movwf", &m.at(i));
                    }
                }
            }
        }
    }

    fn int_control(&mut self, level: Level, on: bool) {
        let Some(m) = self.sfr("INTCON") else {
            self.err("this device has no INTCON register");
            return;
        };
        self.items.push(Item::Keep(true));
        match (on, level) {
            (true, _) => {
                self.fbit("bsf", &m, 6);
                self.fbit("bsf", &m, 7);
            }
            (false, Level::Low) => self.fbit("bcf", &m, 6),
            (false, _) => {
                // An interrupt taken between the clear and the next instruction would set GIE again on `retfie`.
                let l = self.fresh();
                self.label(&l);
                self.fbit("bcf", &m, 7);
                self.items.push(Item::SkipBr("btfsc INTCON, 7".into(), l));
            }
        }
        self.items.push(Item::Keep(false));
    }

    fn fcy_per_us(&self) -> f64 {
        self.p.clock_mhz / 4.0
    }

    fn delay(&mut self, e: &Ex, ms: bool) {
        if self.p.clock_mhz <= 0.0 {
            self.err("DelayMS/DelayUS need a `Clock = <MHz>` line");
            return;
        }
        let unit = if ms { self.fcy_per_us() * 1000.0 } else { self.fcy_per_us() };
        if let Some(n) = e.as_const() {
            let cycles = (n as f64 * unit).round() as u64;
            self.items.push(Item::Keep(true));
            self.emit_cycles(cycles, 0);
            self.items.push(Item::Keep(false));
            return;
        }
        if e.w > 16 {
            self.err("a delay by a variable count wider than 16 bits");
            return;
        }
        if (unit - unit.round()).abs() > 1e-9 {
            self.err(format!(
                "at {} MHz one {} is {unit} instruction cycles; a delay by a variable count needs a whole number (use a constant)",
                self.p.clock_mhz,
                if ms { "millisecond" } else { "microsecond" }
            ));
            return;
        }
        let per = unit.round() as i64;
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
        self.ev(&Ex { signed: false, ..e.clone() });
        self.items.push(Item::Keep(true));
        if byte {
            self.ins("xorlw 0xFF");
            self.fo("movwf", &a0);
        } else {
            self.fop("comf", &a0, "f");
            self.fop("comf", &a1, "f");
        }
        let (lp, step) = (self.fresh(), self.fresh());
        self.ins(format!("bra {step}"));
        self.items.push(Item::Label(lp.clone()));
        self.emit_cycles(body as u64, 0);
        self.items.push(Item::Label(step));
        self.fop("incfsz", &a0, "f");
        if byte {
            self.items.push(Item::Ins(Ins::new(format!("bra {lp}"))));
        } else {
            let back = self.fresh();
            self.items.push(Item::Ins(Ins::new(format!("bra {back}"))));
            self.fop("incfsz", &a1, "f");
            self.items.push(Item::Label(back));
            self.items.push(Item::Ins(Ins::new(format!("bra {lp}"))));
        }
        self.items.push(Item::Keep(false));
    }

    /// Code that takes exactly `n` cycles, using counters from `D<first>` up.
    fn emit_cycles(&mut self, n: u64, first: u32) {
        if n == 0 {
            return;
        }
        // Up to 12 cycles, branches to the next word and a `nop`: no counter byte, so no RAM and nothing for a handler
        // to save (a counter loop would be a word shorter from 10 cycles up).
        if n <= 12 {
            for _ in 0..n / 2 {
                let l = self.fresh();
                self.ins(format!("bra {l}"));
                self.items.push(Item::Label(l));
            }
            if n % 2 == 1 {
                self.ins("nop");
            }
            return;
        }
        if n <= 769 {
            // One counter loop costs 3c + 1 cycles for c in 1..=256.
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
            self.items.push(Item::Label(l.clone()));
            self.items.push(Item::Ins(Ins::new(format!("decfsz {}, f", ctr.text()))));
            self.items.push(Item::Ins(Ins::new(format!("bra {l}"))));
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
        self.items.push(Item::Label(l.clone()));
        self.emit_cycles(p, first + 1);
        self.items.push(Item::Ins(Ins::new(format!("decfsz {}, f", ctr.text()))));
        self.items.push(Item::Ins(Ins::new(format!("bra {l}"))));
        self.emit_cycles(n - used, first);
    }

    // ---- start-up and interrupt entry -------------------------------------------------------------

    /// The software stack pointer, zeroing of variables and initial values. Returns, when the start-up code has taken over
    /// the first statements of the program body (see `data_images`), how many statements to skip and the ones among them
    /// still to be generated.
    pub fn startup(&mut self) -> Option<(usize, Vec<S>)> {
        let layout = self.layout?;
        // The software stack pointer of recursive calls.
        let sw = self.nvars + 4 + self.p.funcs.len() + 1 + self.p.n_saves + self.p.isrs.len();
        if layout.size[sw] > 0 {
            let a = fsr_addr(layout.addr[sw].unwrap_or(0));
            let lo = Mem { sym: "__SSP".into(), base: layout.addr[sw + 1], off: 0, lin: false };
            self.ins(format!("movlw 0x{:02X}", a & 0xFF));
            self.ins(format!("movwf {}", lo.text()));
            self.ins(format!("movlw 0x{:02X}", (a >> 8) & 0xFF));
            self.ins(format!("movwf {}", lo.at(1).text()));
        }
        // Zero ranges in the address space an FSR sees: all allocated program-wide variables, merged.
        let mut ranges: Vec<(u32, u32)> = Vec::new();
        for (i, v) in self.p.vars.iter().enumerate() {
            // A routine's own variables share overlaid storage and are cleared on entry instead. A `__persistent` object is
            // not cleared at all: it keeps what it held over a reset.
            if v.owner.is_none()
                && !v.persistent
                && let Some(a) = layout.addr[i]
                && v.bytes > 0
            {
                ranges.push((fsr_addr(a), v.bytes));
            }
        }
        ranges.sort();
        let mut merged: Vec<(u32, u32)> = Vec::new();
        for (a, n) in ranges {
            match merged.last_mut() {
                Some(l) if l.0 + l.1 == a => l.1 += n,
                _ => merged.push((a, n)),
            }
        }
        // Variables about to be given a value need no clearing.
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
            let a = fsr_addr(layout.addr[*i].unwrap());
            for b in 0..self.p.vars[*i].bytes {
                covered.insert(a + b);
            }
        }
        let spans_without = |covered: &BTreeSet<u32>| {
            let mut spans: Vec<(u32, u32)> = Vec::new();
            for &(s, n) in &merged {
                let mut run: Option<u32> = None;
                for a in s..=s + n {
                    let need = a < s + n && !covered.contains(&a);
                    match (need, run) {
                        (true, None) => run = Some(a),
                        (false, Some(r)) => {
                            spans.push((r, a - r));
                            run = None;
                        }
                        _ => {}
                    }
                }
            }
            spans
        };
        let mut spans = spans_without(&covered);
        let mut images = Images::default();
        // Two runs of linear data memory a few bytes apart are cleared as one, the bytes between included: one loop
        // instead of two (or of a loop and `clrf`s). Clearing those bytes at reset changes nothing a program can see
        // (a routine's own variables and the compiler's temporaries are not yet written, a global given a value is
        // given it after this), except for a `__persistent` object and one placed with `__at`, which are never
        // cleared. Common RAM is left alone: it holds the loop's counter and the stack pointer set above.
        if self.tgt.opt {
            let mut keep: BTreeSet<u32> = BTreeSet::new();
            for (i, v) in self.p.vars.iter().enumerate() {
                if v.persistent
                    && let Some(a) = layout.addr[i]
                {
                    let f = fsr_addr(a);
                    keep.extend(f..f + v.bytes);
                }
            }
            for &(s, e) in &self.p.reserved {
                keep.extend((s..e).filter_map(super::layout::lin).map(|l| 0x2000 + l));
            }
            spans = join_clear_spans(spans, &keep);
            images = self.data_images(layout, &inits, &keep);
            // What an image covers needs no clearing, but leaving it out can cut one clear loop in two: the shorter way.
            covered.extend(images.runs.iter().flat_map(|(a, bytes)| *a..*a + bytes.len() as u32));
            let apart = join_clear_spans(spans_without(&covered), &keep);
            if clear_words(&apart) <= clear_words(&spans) {
                spans = apart;
            }
        }
        // FSR0 is left where the last loop stopped; a run that starts there needs no new address.
        let mut fsr0: Option<u32> = None;
        for (a, len) in spans {
            self.zero_range(a, len, &mut fsr0);
        }
        for (i, v) in inits {
            if images.vars.contains(&i) {
                continue;
            }
            let n = self.p.vars[i].bytes;
            let m = self.var_mem(i, 0);
            for k in 0..n {
                let b = (v >> (8 * k)) & 0xFF;
                if b == 0 {
                    self.fo("clrf", &m.at(k));
                } else {
                    self.ins(format!("movlw 0x{b:02X}"));
                    self.fo("movwf", &m.at(k));
                }
            }
        }
        // The images follow each other in one table, so FSR1 is loaded once and runs on from each to the next.
        if !images.runs.is_empty() {
            self.ins(format!("movlw low {INIT_TABLE}"));
            self.ins("movwf FSR1L");
            self.ins(format!("movlw (high {INIT_TABLE}) | 0x80"));
            self.ins("movwf FSR1H");
        }
        for (a, bytes) in images.runs {
            let n = bytes.len() as u32;
            self.point_fsr0(a, &mut fsr0);
            self.counted_loop(n, false, &["moviw FSR1++", "movwi FSR0++"]);
            fsr0 = Some(a + n);
            self.init_table.extend(bytes);
        }
        if images.skip == 0 { None } else { Some((images.skip, images.keep)) }
    }

    /// The initial values of arrays and structures are stores of constants that open the program body, one for each
    /// non-zero byte (two words each, or one where W already holds the value). Where it is shorter, they are copied from a
    /// table in program memory instead, one word a byte, with the initialised variables that lie between or beside them.
    /// The bytes from the first to the last stored one of an object are in its image, as zeros where nothing is stored.
    fn data_images(&self, layout: &Layout, inits: &[(usize, u32)], keep: &BTreeSet<u32>) -> Images {
        let body = &self.p.main.body;
        // per object: its bytes by FSR address (a later store wins) and the statements that wrote them
        let mut objs: BTreeMap<VarId, (BTreeMap<u32, u8>, Vec<usize>)> = BTreeMap::new();
        for &(i, v) in inits {
            let a = fsr_addr(layout.addr[i].unwrap());
            objs.entry(i).or_default().0.extend((0..self.p.vars[i].bytes).map(|k| (a + k, (v >> (8 * k)) as u8)));
        }
        let mut leading = 0;
        let mut kept = crate::codegen::KeptStores::default();
        for (n, st) in body.iter().enumerate() {
            if let St::Held(..) = &st.st {
                continue;
            }
            let St::Assign(pl, ex) = &st.st else { break };
            // The address of something in program memory is not known yet: that store stays, after the copies.
            if crate::codegen::flash_address(ex) && kept.keep(pl, layout) {
                continue;
            }
            let value = crate::codegen::placed_value(ex, &|v| layout.addr[v].map(fsr_addr));
            let (Base::Var(v), None, None, None, Ty::Int(w, _), Some(c)) = (&pl.base, &pl.bit, &pl.idx, &pl.dbit, &pl.ty, value) else {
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
            let a = fsr_addr(a) + pl.off;
            e.0.extend((0..u32::from(*w) / 8).map(|k| (a + k, (c >> (8 * k)) as u8)));
            e.1.push(n);
            leading = n + 1;
        }
        // Each object as (address, bytes, variable), in address order, and the words its stores take.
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
            .map(|(_, bytes, _)| {
                let mut words = 0;
                for &b in bytes.iter().filter(|&&b| b != 0) {
                    words += 1 + u32::from(last != Some(b));
                    last = Some(b);
                }
                words
            })
            .collect();
        // The cheapest split into images and stores: best[j] is the cost of the first j objects, and the first object of
        // the image that ends with object j - 1 (None: that object is stored).
        let end = |k: usize| runs[k].0 + runs[k].1.len() as u32;
        let mut best: Vec<(u32, Option<usize>)> = vec![(0, None)];
        for j in 1..=runs.len() {
            let mut b = (best[j - 1].0 + direct[j - 1], None);
            for i in (0..j).rev() {
                // Objects join over a small gap, as the runs to clear do (`join_clear_spans`): the bytes in it are zeros.
                if i + 1 < j && !joins(end(i), runs[i + 1].0, runs[i].0, keep) {
                    break;
                }
                let c = best[i].0 + image_words(end(j - 1) - runs[i].0);
                if c < b.0 {
                    b = (c, Some(i));
                }
            }
            best.push(b);
        }
        // FSR1 is loaded once, for all the images
        if best[runs.len()].0 + 4 >= direct.iter().sum() {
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

    /// FSR0 to data address `a`, where `fsr0` is what it is known to hold.
    fn point_fsr0(&mut self, a: u32, fsr0: &mut Option<u32>) {
        for (reg, shift) in [("FSR0L", 0), ("FSR0H", 8)] {
            let b = (a >> shift) & 0xFF;
            if fsr0.is_none_or(|f| (f >> shift) & 0xFF != b) {
                self.ins(format!("movlw 0x{b:02X}"));
                self.ins(format!("movwf {reg}"));
            }
        }
        *fsr0 = Some(a);
    }

    /// Clears `len` bytes at FSR address `addr`.
    fn zero_range(&mut self, addr: u32, len: u32, fsr0: &mut Option<u32>) {
        if len <= 4 {
            for i in 0..len {
                let a = addr + i;
                // Back to a data address: the linear space is bank * 80 + offset - 20h.
                let phys = if a >= 0x2000 { super::layout::phys(a - 0x2000) } else { a };
                let m = Mem { sym: format!("0x{phys:03X}"), base: Some(phys), off: 0, lin: false };
                self.fo("clrf", &m);
            }
            return;
        }
        let mut a = addr;
        let mut left = len;
        let d0 = self.d(0);
        while left > 0 {
            let chunk = left.min(255);
            self.point_fsr0(a, fsr0);
            self.ins(format!("movlw {chunk}"));
            self.fo("movwf", &d0);
            self.ins("clrw");
            let l = self.fresh();
            self.items.push(Item::Label(l.clone()));
            self.ins("movwi FSR0++");
            self.items.push(Item::SkipBr(format!("decfsz {}, f", d0.text()), l));
            a += chunk;
            left -= chunk;
            *fsr0 = Some(a);
        }
    }

    /// The interrupt handler: the hardware saved WREG, STATUS, BSR, the FSRs and PCLATH; the compiler's scratch
    /// registers (common RAM, shared with the interrupted code) are saved here when the handler or anything it
    /// calls uses them.
    pub fn gen_isr(&mut self, j: usize) {
        let p = self.p;
        let (f, _level) = p.isrs[j];
        let func = &p.funcs[f];
        self.cur = f;
        self.cur_asm = func.asm.clone();
        self.temp_cur = 0;
        self.depth = 0;
        self.bsr = None;
        let start = self.items.len();
        self.items.push(Item::Comment(format!("Interrupt {}", func.name)));
        self.runtime_marker();
        self.label("__ISR_H");
        self.label(&func.asm);
        self.line_marker(func.span);
        let body_at = self.items.len();
        let end = format!("__isr_end{j}");
        self.isr_end = Some(end.clone());
        self.block(&func.body);
        self.isr_end = None;
        self.label(&end);
        // Which scratch bytes does the handler touch? Any call or raw assembly may reach every register.
        let any = self.items[body_at..].iter().any(|it| matches!(it, Item::Call(_) | Item::Raw(_)));
        let mut regs: Vec<(usize, u32)> = Vec::new();
        for r in 0..4 {
            for k in 0..self.isr_scratch[r] {
                let name = format!("__{}{}", SCRATCH[r], k);
                let used = any || self.items[body_at..].iter().any(|it| matches!(it, Item::Ins(t) | Item::Raw(t) if t.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_')).any(|tok| tok == name)));
                if used {
                    regs.push((r, k));
                }
            }
        }
        if self.layout.is_some() {
            let k = p.n_saves + j;
            self.save_max[k] = self.save_max[k].max(regs.len() as u32);
        }
        let obj = self.nvars + 4 + p.funcs.len() + 1 + p.n_saves + j;
        let area = format!("__ISV{j}");
        let saved_items = std::mem::take(&mut self.items);
        let mut texts = Vec::new();
        for pass in 0..2 {
            self.bsr = None;
            for (i, &(r, k)) in regs.iter().enumerate() {
                let src = self.scr(r, k);
                let slot = Mem { sym: area.clone(), base: self.layout.and_then(|l| l.addr[obj]), off: i as u32, lin: true };
                self.fop("movf", if pass == 0 { &src } else { &slot }, "w");
                self.fo("movwf", if pass == 0 { &slot } else { &src });
            }
            texts.push(std::mem::take(&mut self.items));
        }
        self.items = saved_items;
        let epi = texts.pop().expect("epilogue");
        let pro = texts.pop().expect("prologue");
        self.items.splice(body_at..body_at, pro);
        self.items.extend(epi);
        self.ins("retfie");
        self.ranges.push((f, start, self.items.len()));
    }
}

pub(crate) fn sign_ext(v: u32, w: u8) -> i64 {
    if w >= 32 {
        v as i32 as i64
    } else if v & (1 << (w - 1)) != 0 {
        (v | !crate::ir::mask(w)) as i32 as i64
    } else {
        v as i64
    }
}

/// The routines a statement list calls directly.
pub(crate) fn stmt_calls(ss: &[S], out: &mut BTreeSet<FuncId>) {
    fn ex(e: &Ex, out: &mut BTreeSet<FuncId>) {
        match &e.k {
            ExK::Call(f, args) => {
                out.insert(*f);
                for (p, a) in args {
                    place(p, out);
                    ex(a, out);
                }
            }
            ExK::Load(p) | ExK::Addr(p) => place(p, out),
            ExK::Neg(x) | ExK::Com(x) | ExK::Conv(x) | ExK::NotB(x) | ExK::Abs(x) => ex(x, out),
            ExK::Bin(_, a, b) | ExK::Cmp(_, a, b) | ExK::AndAlso(a, b) | ExK::OrElse(a, b) => {
                ex(a, out);
                ex(b, out);
            }
            ExK::Const(_) | ExK::FuncAddr(_) | ExK::FlashAddr(..) | ExK::StrEq(..) => {}
        }
    }
    fn place(p: &Place, out: &mut BTreeSet<FuncId>) {
        if let Some(i) = &p.idx {
            ex(i, out);
        }
    }
    for s in ss {
        match &s.st {
            St::Assign(p, e) => {
                place(p, out);
                ex(e, out);
            }
            St::Call(f, args) => {
                out.insert(*f);
                for (p, a) in args {
                    place(p, out);
                    ex(a, out);
                }
            }
            St::If(arms, other) => {
                for (c, b) in arms {
                    ex(c, out);
                    stmt_calls(b, out);
                }
                stmt_calls(other, out);
            }
            St::While(c, b) | St::Repeat(b, c) => {
                ex(c, out);
                stmt_calls(b, out);
            }
            St::For { from, limit, body, .. } => {
                ex(from, out);
                ex(limit, out);
                stmt_calls(body, out);
            }
            St::Count { body, .. } | St::Save { body, .. } => stmt_calls(body, out),
            St::DelayUs(e) | St::DelayMs(e) => ex(e, out),
            _ => {}
        }
    }
}

/// The label of the table of initial values.
pub(crate) const INIT_TABLE: &str = "__IVALS";

/// What the start-up code copies from program memory (`G::data_images`).
#[derive(Default)]
struct Images {
    /// FSR address and bytes of each run.
    runs: Vec<(u32, Vec<u8>)>,
    /// The variables whose initial value is in one.
    vars: BTreeSet<VarId>,
    /// Statements of the program body the start-up code replaces, and the ones among them that stay.
    skip: usize,
    keep: Vec<S>,
}

/// Words to copy a run of `len` bytes: its table, FSR0, the count and the loop (a second counter above 255 bytes).
fn image_words(len: u32) -> u32 {
    len + if len <= 255 { 10 } else { 14 }
}

/// Words of the code that clears `spans` (`G::zero_range`).
fn clear_words(spans: &[(u32, u32)]) -> u32 {
    let mut fsr0 = None;
    let mut words = 0;
    for &(a, n) in spans {
        if n <= 4 {
            words += n;
            continue;
        }
        words += 6 * n.div_ceil(255)
            + [0, 8].iter().filter(|&&s| fsr0.is_none_or(|f: u32| (f >> s) & 0xFF != (a >> s) & 0xFF)).count() as u32 * 2;
        fsr0 = Some(a + n);
    }
    words
}

/// Whether a run that starts at `start` and ends before `end` may go on to `next`, the bytes between written as zeros.
fn joins(end: u32, next: u32, start: u32, keep: &BTreeSet<u32>) -> bool {
    start >= 0x2000 && next >= end && next - end <= 16 && !(end..next).any(|b| keep.contains(&b))
}

/// Start-up clearing: runs `(FSR address, length)` in increasing order, each joined to the one before when both are in
/// linear data memory (2000h up), at most 16 bytes lie between, and none of those is in `keep`.
pub(crate) fn join_clear_spans(spans: Vec<(u32, u32)>, keep: &BTreeSet<u32>) -> Vec<(u32, u32)> {
    let mut joined: Vec<(u32, u32)> = Vec::new();
    for (a, n) in spans {
        match joined.last_mut() {
            Some(l) if joins(l.0 + l.1, a, l.0, keep) => {
                l.1 = a + n - l.0;
            }
            _ => joined.push((a, n)),
        }
    }
    joined
}

#[cfg(test)]
mod tests {
    use super::join_clear_spans;
    use std::collections::BTreeSet;

    #[test]
    fn start_up_clears_join_across_small_gaps_of_linear_memory_only() {
        let none = BTreeSet::new();
        // A two-byte gap (a temporary) between two arrays: one run.
        assert_eq!(join_clear_spans(vec![(0x2000, 32), (0x2022, 34)], &none), vec![(0x2000, 68)]);
        // Three runs, gaps of 16 and 17 bytes: the first two join.
        assert_eq!(join_clear_spans(vec![(0x2000, 4), (0x2014, 4), (0x2029, 2)], &none), vec![(0x2000, 24), (0x2029, 2)]);
        // Common RAM (the loop counter and the stack pointer live there) is never joined, to anything.
        assert_eq!(join_clear_spans(vec![(0x0070, 2), (0x0073, 1), (0x2000, 4)], &none), vec![(0x0070, 2), (0x0073, 1), (0x2000, 4)]);
        // A byte to keep (`__persistent`, `__at`) in the gap keeps the runs apart; next to it, they still join.
        let keep: BTreeSet<u32> = [0x2005].into_iter().collect();
        assert_eq!(join_clear_spans(vec![(0x2000, 4), (0x2006, 2), (0x2009, 1)], &keep), vec![(0x2000, 4), (0x2006, 4)]);
    }
}
