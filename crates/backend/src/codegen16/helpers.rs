//! Multiply and divide routines, written as instruction lists.
//!
//! Calling convention: the first operand is in `A`, the second in `B` (n bytes each, little endian). The
//! result comes back in `A`; division also leaves the remainder in `C`. `C` and `D0` are working storage.

use super::*;
use crate::asm::Cc;

impl<'p> G<'p> {
    pub fn emit_helper(&mut self, name: &str) {
        let n: u32 = name[name.len() - 1..].parse().expect("helper names end in a digit");
        self.depth = 0;
        self.bsr = None;
        self.label(&format!("__{name}"));
        match &name[..name.len() - 1] {
            "mul" => self.mul_helper(n),
            "udiv" => self.udiv_helper(n),
            "divk" => self.divk_helper(n, 1),
            "divten" => self.divten_helper(),
            "divw" => self.divk_helper(n, 2),
            "sdiv" => self.sdiv_helper(n),
            "sdivp" => self.sdiv_pow2_helper(n),
            "strs" => self.str_append_helper(),
            "strc" => self.str_char_helper(),
            "stre" => self.str_end_helper(),
            "strq" => self.str_eq_helper(),
            _ => self.err(format!("unknown helper {name}")),
        }
    }

    fn shl_reg(&mut self, r: usize, n: u32) {
        for i in 0..n {
            let m = self.scr(r, i);
            self.ins(format!("{} {}, f", if i == 0 { "lslf" } else { "rlf" }, m.text()));
        }
    }

    /// A = A * B (low n bytes), shift-and-add over the bits of B.
    fn mul_helper(&mut self, n: u32) {
        // Up to 16 bits (and wider under `Optimize = Speed`) the loop ends when no bit of B is left, not after a
        // fixed count: a small multiplier (a Byte, a constant such as 25) takes a few passes instead of all of them,
        // for the same number of words at 16 bits and one fewer at 8.
        let until_zero = n <= 2 || self.p.speed;
        let d0 = self.d(0);
        for i in 0..n {
            let c = self.c(i);
            self.fo("clrf", &c);
        }
        if !until_zero {
            self.ins(format!("movlw {}", 8 * n));
            self.fo("movwf", &d0);
        }
        let (lp, skip) = (self.fresh(), self.fresh());
        self.label(&lp);
        // The low bit of B, shifted out into carry.
        for i in (0..n).rev() {
            let b = self.b(i);
            self.ins(format!("{} {}, f", if i == n - 1 { "lsrf" } else { "rrf" }, b.text()));
        }
        self.br(Cc::Nc, &skip);
        for i in 0..n {
            let (a, c) = (self.a(i), self.c(i));
            self.fop("movf", &a, "w");
            self.fop(if i == 0 { "addwf" } else { "addwfc" }, &c, "f");
        }
        self.label(&skip);
        self.shl_reg(0, n);
        if until_zero {
            let b0 = self.b(0);
            self.fop("movf", &b0, if n == 1 { "f" } else { "w" });
            for i in 1..n {
                let b = self.b(i);
                self.fop("iorwf", &b, "w");
            }
            self.br(Cc::Nz, &lp);
        } else {
            self.items.push(Item::SkipBr(format!("decfsz {}, f", d0.text()), lp));
        }
        for i in 0..n {
            let (a, c) = (self.a(i), self.c(i));
            self.fop("movf", &c, "w");
            self.fo("movwf", &a);
        }
        self.ins("return");
    }

    /// Exact unsigned Word / 10, with remainder in C. The shift/add estimate
    /// is at most one below floor(n/10); the low-byte residual is in 0..19.
    fn divten_helper(&mut self) {
        for i in 0..2 {
            let (a, c) = (self.a(i), self.c(i));
            self.fop("movf", &a, "w");
            self.fo("movwf", &c);
        }
        // q = (n >> 1) + (n >> 2); q += q >> 4; q += q >> 8.
        for (stage, shifts) in [1, 1, 4, 8].into_iter().enumerate() {
            if stage != 1 {
                for i in 0..2 {
                    let (a, b) = (self.a(i), self.b(i));
                    self.fop("movf", &a, "w");
                    self.fo("movwf", &b);
                }
            }
            if shifts == 8 {
                let (lo, hi) = (self.b(0), self.b(1));
                self.fop("movf", &hi, "w");
                self.fo("movwf", &lo);
                self.fo("clrf", &hi);
            }
            for _ in 0..if shifts == 8 { 0 } else { shifts } {
                let (lo, hi) = (self.b(0), self.b(1));
                self.fop("lsrf", &hi, "f");
                self.fop("rrf", &lo, "f");
            }
            for i in 0..2 {
                let (a, b) = (self.a(i), self.b(i));
                self.fop("movf", &b, "w");
                if stage == 0 {
                    self.fo("movwf", &a);
                } else {
                    self.fop(if i == 0 { "addwf" } else { "addwfc" }, &a, "f");
                }
            }
        }
        for _ in 0..3 {
            let (lo, hi) = (self.a(0), self.a(1));
            self.fop("lsrf", &hi, "f");
            self.fop("rrf", &lo, "f");
        }
        // Only the low byte of n - 10*q is needed; its true value is < 20.
        let (a, b, c, hi) = (self.a(0), self.b(0), self.c(0), self.c(1));
        self.fop("lslf", &a, "w");
        self.fo("movwf", &b);
        self.fop("subwf", &c, "f");
        self.fop("lslf", &b, "f");
        self.fop("lslf", &b, "w");
        self.fop("subwf", &c, "f");
        self.fo("clrf", &hi);
        let done = self.fresh();
        self.ins("movlw 10");
        self.fop("subwf", &c, "w");
        self.br(Cc::Nc, &done);
        self.fo("movwf", &c);
        self.ins("movlw 1");
        self.fop("addwf", &a, "f");
        let a1 = self.a(1);
        self.ins("movlw 0");
        self.fop("addwfc", &a1, "f");
        self.label(&done);
        self.ins("return");
    }

    /// Unsigned division by a nonzero byte or word; the extra remainder bit is carry.
    /// Clear all n result bytes so Mod and paired expressions see a zero-extended remainder.
    fn divk_helper(&mut self, n: u32, width: u32) {
        for i in 0..n {
            let c = self.c(i);
            self.fo("clrf", &c);
        }
        let d = self.d(0);
        self.ins(format!("movlw {}", n * 8));
        self.fo("movwf", &d);
        let (lp, sub, next) = (self.fresh(), self.fresh(), self.fresh());
        self.label(&lp);
        self.shl_reg(0, n);
        let a = self.a(0);
        for i in 0..width {
            let c = self.c(i);
            self.fop("rlf", &c, "f");
        }
        self.br(Cc::C, &sub);
        for i in 0..width {
            let (b, c) = (self.b(i), self.c(i));
            self.fop("movf", &b, "w");
            self.fop(if i == 0 { "subwf" } else { "subwfb" }, &c, "w");
        }
        self.br(Cc::Nc, &next);
        self.label(&sub);
        for i in 0..width {
            let (b, c) = (self.b(i), self.c(i));
            self.fop("movf", &b, "w");
            self.fop(if i == 0 { "subwf" } else { "subwfb" }, &c, "f");
        }
        self.ins(format!("bsf {}, 0", a.text()));
        self.label(&next);
        self.items.push(Item::SkipBr(format!("decfsz {}, f", d.text()), lp));
        self.ins("return");
    }

    /// A = A / B, C = A mod B, unsigned (restoring division). B = 0 gives A = all ones, C = A.
    fn udiv_helper(&mut self, n: u32) {
        let d0 = self.d(0);
        for i in 0..n {
            let c = self.c(i);
            self.fo("clrf", &c);
        }
        self.ins(format!("movlw {}", 8 * n));
        self.fo("movwf", &d0);
        let (lp, nosub) = (self.fresh(), self.fresh());
        self.label(&lp);
        // C:A <<= 1 (the top bit of A moves into C).
        self.shl_reg(0, n);
        for i in 0..n {
            let c = self.c(i);
            self.ins(format!("rlf {}, f", c.text()));
        }
        // C >= B ?  (carry set when no borrow)
        for i in 0..n {
            let (b, c) = (self.b(i), self.c(i));
            self.fop("movf", &b, "w");
            self.fop(if i == 0 { "subwf" } else { "subwfb" }, &c, "w");
        }
        self.br(Cc::Nc, &nosub);
        for i in 0..n {
            let (b, c) = (self.b(i), self.c(i));
            self.fop("movf", &b, "w");
            self.fop(if i == 0 { "subwf" } else { "subwfb" }, &c, "f");
        }
        let a0 = self.a(0);
        self.ins(format!("bsf {}, 0", a0.text()));
        self.label(&nosub);
        self.items.push(Item::SkipBr(format!("decfsz {}, f", d0.text()), lp));
        self.ins("return");
    }

    /// A / 2^D0, truncating toward zero. W is the bias 2^D0-1.
    /// Only counts 1..7 are passed; division by 256 uses byte moves inline.
    fn sdiv_pow2_helper(&mut self, n: u32) {
        let top = self.a(n - 1);
        self.ins(format!("btfss {}, 7", top.text()));
        self.ins("movlw 0");
        let a0 = self.a(0);
        self.fop("addwf", &a0, "f");
        self.ins("movlw 0");
        for i in 1..n {
            let m = self.a(i);
            self.fop("addwfc", &m, "f");
        }
        let lp = self.fresh();
        self.label(&lp);
        for i in (0..n).rev() {
            let m = self.a(i);
            self.ins(format!("{} {}, f", if i == n - 1 { "asrf" } else { "rrf" }, m.text()));
        }
        let d0 = self.d(0);
        self.items.push(Item::SkipBr(format!("decfsz {}, f", d0.text()), lp));
        self.ins("return");
    }

    /// Signed division: the quotient takes the sign of A xor B, the remainder the sign of A (C code semantics).
    fn sdiv_helper(&mut self, n: u32) {
        // D1 bit 0: A was negative; bit 1: the signs differ.
        let d1 = self.d(1);
        self.fo("clrf", &d1);
        let (pa, pb) = (self.fresh(), self.fresh());
        let top_a = self.a(n - 1);
        // Negative A: remember it and negate. The jump is taken when the sign bit is clear.
        self.items.push(Item::SkipBr(format!("btfss {}, 7", top_a.text()), pa.clone()));
        self.fbit("bsf", &d1, 0);
        self.fbit("bsf", &d1, 1);
        self.neg_reg(0, n);
        self.label(&pa);
        let top_b = self.b(n - 1);
        self.items.push(Item::SkipBr(format!("btfss {}, 7", top_b.text()), pb.clone()));
        self.ins("movlw 2");
        self.fop("xorwf", &d1, "f");
        self.neg_reg(1, n);
        self.label(&pb);
        self.helpers.insert(format!("udiv{n}"));
        self.call(&format!("__udiv{n}"));
        let (q, r) = (self.fresh(), self.fresh());
        // A nonzero divisor gives a magnitude of at most 2^(8n-1), so the top bit is set only by a zero divisor (all
        // ones, which must stay -1) or by exactly 2^(8n-1), which negates to itself: skip the negation for both.
        let top_q = self.a(n - 1);
        self.fbit("btfsc", &top_q, 7);
        self.fbit("bcf", &d1, 1);
        self.fbit("btfss", &d1, 1);
        self.br(Cc::Always, &q);
        self.neg_reg(0, n);
        self.label(&q);
        self.fbit("btfss", &d1, 0);
        self.br(Cc::Always, &r);
        self.neg_reg(2, n);
        self.label(&r);
        self.ins("return");
    }

    fn neg_reg(&mut self, r: usize, n: u32) {
        for i in 0..n {
            let m = self.scr(r, i);
            self.ins(format!("comf {}, f", m.text()));
        }
        let m0 = self.scr(r, 0);
        self.ins(format!("incf {}, f", m0.text()));
        for i in 1..n {
            let m = self.scr(r, i);
            self.ins("btfsc STATUS, 2");
            self.ins(format!("incf {}, f", m.text()));
        }
    }

    // ---- strings --------------------------------------------------------------------------------
    //
    // FSR0 is the destination (or the left string), FSR1 the source (RAM, or program memory with bit 7 of FSR1H
    // set: both read through `moviw`), `D2` the room left in the destination (the multiply, divide and shift routines that an index may need use D0 and D1).

    /// Appends the string at FSR1 to the one at FSR0 (stopping when D0 reaches zero) and Null-terminates it.
    fn str_append_helper(&mut self) {
        let (lp, done) = (self.fresh(), self.fresh());
        let d0 = self.d(2);
        self.label(&lp);
        self.fop("movf", &d0, "f");
        self.br(Cc::Z, &done);
        self.ins("moviw FSR1++");
        self.br(Cc::Z, &done);
        self.ins("movwi FSR0++");
        self.fop("decf", &d0, "f");
        self.br(Cc::Always, &lp);
        self.label(&done);
        self.ins("clrw");
        self.ins("movwi 0[FSR0]");
        self.ins("return");
    }

    /// Appends the character in WREG (unless it is Null or the room is gone) and Null-terminates.
    fn str_char_helper(&mut self) {
        let done = self.fresh();
        let d0 = self.d(2);
        self.ins("iorlw 0");
        self.br(Cc::Z, &done);
        self.fop("movf", &d0, "f");
        self.br(Cc::Z, &done);
        self.ins("movwi FSR0++");
        self.fop("decf", &d0, "f");
        self.label(&done);
        self.ins("clrw");
        self.ins("movwi 0[FSR0]");
        self.ins("return");
    }

    /// Moves FSR0 to the Null of the string it points at, or as far as D0 allows.
    fn str_end_helper(&mut self) {
        let (lp, done) = (self.fresh(), self.fresh());
        let d0 = self.d(2);
        self.label(&lp);
        self.ins("moviw 0[FSR0]");
        self.br(Cc::Z, &done);
        self.fop("movf", &d0, "f");
        self.br(Cc::Z, &done);
        self.ins("addfsr FSR0, 1");
        self.fop("decf", &d0, "f");
        self.br(Cc::Always, &lp);
        self.label(&done);
        self.ins("return");
    }

    /// WREG = 1 when the strings at FSR0 and FSR1 are equal.
    fn str_eq_helper(&mut self) {
        let (lp, ne) = (self.fresh(), self.fresh());
        let d0 = self.d(0);
        self.label(&lp);
        self.ins("moviw FSR1++");
        self.fo("movwf", &d0);
        self.ins("moviw FSR0++");
        self.fop("xorwf", &d0, "w");
        self.br(Cc::Nz, &ne);
        self.fop("movf", &d0, "f");
        self.br(Cc::Nz, &lp);
        self.ins("retlw 1");
        self.label(&ne);
        self.ins("retlw 0");
    }
}
