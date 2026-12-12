//! The floating-point routines in enhanced mid-range assembly. They are those of `codegen/float.rs`, the PIC18's, step
//! for step: that file says how the registers are used. Here `incf` and `decf` set no Carry, and there is no `cpfslt`
//! or `tstfsz`.

use super::{G, Mem};
use crate::asm::{Cc, Item};

impl G<'_> {
    /// `__fadd`: `__A` + `__B` into `__A`.
    pub(super) fn emit_fadd(&mut self) {
        let [a0, a1, a2, a3] = [0, 1, 2, 3].map(|i| self.a(i));
        let [b0, b1, b2, b3] = [0, 1, 2, 3].map(|i| self.b(i));
        let (ea, eb) = (self.c(0), self.c(1));
        let (sign, differ) = (self.c(2), self.c(3));
        let [ordered, finite, nan, done, both_b, both_zero, align, bits, shift, aligned, add, norm, round, up, pack] =
            std::array::from_fn(|_| self.fresh());

        self.fop("movf", &b3, "w");
        self.fop("xorwf", &a3, "w");
        self.fo("movwf", &differ);
        for (lo, hi, e) in [(&a2, &a3, &ea), (&b2, &b3, &eb)] {
            self.fop("rlf", lo, "w");
            self.fop("rlf", hi, "w");
            self.fo("movwf", e);
        }
        // the operand of larger magnitude goes to `__A`
        for (i, (x, y)) in [(&a0, &b0), (&a1, &b1), (&a2, &b2), (&ea, &eb)].into_iter().enumerate() {
            self.fop("movf", y, "w");
            self.fop(if i == 0 { "subwf" } else { "subwfb" }, x, "w");
        }
        self.br(Cc::C, &ordered);
        for (x, y) in [(&a0, &b0), (&a1, &b1), (&a2, &b2), (&a3, &b3), (&ea, &eb)] {
            self.fop("movf", y, "w");
            self.fop("xorwf", x, "w");
            self.fop("xorwf", x, "f");
            self.fop("xorwf", y, "f");
        }
        self.label(&ordered);
        self.fop("movf", &a3, "w");
        self.fo("movwf", &sign);
        self.f_skip_br("incfsz", &ea, "w", &finite);
        // an infinity or a NaN: a NaN, or infinities of unlike signs, give a NaN, and anything else the infinity
        self.fop("movf", &a2, "w");
        self.ins("andlw 0x7F");
        self.fop("iorwf", &a1, "w");
        self.fop("iorwf", &a0, "w");
        self.br(Cc::Nz, &nan);
        // (no `return` right after a skip: in an inlined routine it is a branch, which a paged program makes two words)
        self.fop("incf", &eb, "w");
        self.br(Cc::Nz, &done);
        self.f_skip_br("btfss", &differ, "7", &done);
        // of unlike signs: the one NaN, 0x7FC00000, whichever infinity is in `__A`
        self.fbit("bcf", &a3, 7);
        self.label(&nan);
        self.fbit("bsf", &a2, 6);
        self.label(&done);
        self.ins("return");

        self.label(&finite);
        self.fop("movf", &eb, "w");
        self.br(Cc::Nz, &both_b);
        // the smaller operand is zero: the other is the sum, and two zeros are negative only when both are
        self.fop("movf", &ea, "w");
        self.br(Cc::Z, &both_zero);
        self.ins("return");
        self.label(&both_zero);
        self.fop("movf", &b3, "w");
        self.fop("andwf", &a3, "f");
        self.ins("movlw 0x80");
        self.fop("andwf", &a3, "f");
        for x in [&a0, &a1, &a2] {
            self.fo("clrf", x);
        }
        self.ins("return");

        self.label(&both_b);
        self.fop("movf", &eb, "w");
        self.fop("subwf", &ea, "w");
        self.fo("movwf", &eb);
        self.fbit("bsf", &a2, 7);
        self.fbit("bsf", &b2, 7);
        self.fo("clrf", &a3);
        self.fo("clrf", &b3);
        // past 32 places only the sticky bit is left
        self.ins("movlw 32");
        self.fop("subwf", &eb, "w");
        self.ins("movlw 32");
        self.ins("btfsc STATUS, 0");
        self.fo("movwf", &eb);
        self.label(&align);
        self.ins("movlw 8");
        self.fop("subwf", &eb, "w");
        self.br(Cc::Nc, &bits);
        self.fo("movwf", &eb);
        self.fop("movf", &b3, "f");
        self.ins("btfss STATUS, 2");
        self.fbit("bsf", &b0, 0);
        for (from, to) in [(&b0, &b3), (&b1, &b0), (&b2, &b1)] {
            self.fop("movf", from, "w");
            self.fo("movwf", to);
        }
        self.fo("clrf", &b2);
        self.br(Cc::Always, &align);
        self.label(&bits);
        self.fop("movf", &eb, "w");
        self.br(Cc::Z, &aligned);
        self.label(&shift);
        self.ins("bcf STATUS, 0");
        for x in [&b2, &b1, &b0, &b3] {
            self.fop("rrf", x, "f");
        }
        self.ins("btfsc STATUS, 0");
        self.fbit("bsf", &b3, 0);
        self.f_skip_br("decfsz", &eb, "f", &shift);

        self.label(&aligned);
        self.f_skip_br("btfss", &differ, "7", &add);
        // the difference, never negative; an exact cancellation is +0, which `__A` then holds
        self.fop("movf", &b3, "w");
        self.fop("subwf", &a3, "f");
        for (x, y) in [(&a0, &b0), (&a1, &b1), (&a2, &b2)] {
            self.fop("movf", y, "w");
            self.fop("subwfb", x, "f");
        }
        self.fop("movf", &a0, "w");
        for x in [&a1, &a2, &a3] {
            self.fop("iorwf", x, "w");
        }
        self.br(Cc::Nz, &norm);
        self.ins("return");
        self.label(&norm);
        self.f_skip_br("btfsc", &a2, "7", &round);
        self.ins("bcf STATUS, 0");
        for x in [&a3, &a0, &a1, &a2] {
            self.fop("rlf", x, "f");
        }
        self.f_skip_br("decfsz", &ea, "f", &norm);
        for x in [&a0, &a1, &a2] {
            self.fo("clrf", x);
        }
        self.fop("movf", &sign, "w");
        self.ins("andlw 0x80");
        self.fo("movwf", &a3);
        self.ins("return");

        self.label(&add);
        self.fop("movf", &b3, "w");
        self.fo("movwf", &a3);
        for (i, (x, y)) in [(&a0, &b0), (&a1, &b1), (&a2, &b2)].into_iter().enumerate() {
            self.fop("movf", y, "w");
            self.fop(if i == 0 { "addwf" } else { "addwfc" }, x, "f");
        }
        self.br(Cc::Nc, &round);
        for x in [&a2, &a1, &a0, &a3] {
            self.fop("rrf", x, "f");
        }
        self.ins("btfsc STATUS, 0");
        self.fbit("bsf", &a3, 0);
        self.fop("incf", &ea, "f");
        self.f_skip_br("incfsz", &ea, "w", &round);
        // overflow: an exponent of 255 over a zero mantissa is the infinity
        for x in [&a0, &a1, &a2] {
            self.fo("clrf", x);
        }
        self.br(Cc::Always, &pack);

        self.label(&round);
        self.f_skip_br("btfss", &a3, "7", &pack);
        self.ins("movlw 0x7F");
        self.fop("andwf", &a3, "w");
        self.br(Cc::Nz, &up);
        self.f_skip_br("btfss", &a0, "0", &pack);
        self.label(&up);
        self.ins("movlw 1");
        self.fop("addwf", &a0, "f");
        self.ins("movlw 0");
        self.fop("addwfc", &a1, "f");
        self.fop("addwfc", &a2, "f");
        self.br(Cc::Nc, &pack);
        // the mantissa carried out and is zero: the next power of two, or the infinity at exponent 255
        self.fop("incf", &ea, "f");

        self.label(&pack);
        self.ins("bcf STATUS, 0");
        self.fop("rrf", &ea, "w");
        self.fo("movwf", &a3);
        self.fbit("bcf", &a2, 7);
        self.ins("btfsc STATUS, 0");
        self.fbit("bsf", &a2, 7);
        self.fbit("btfsc", &sign, 7);
        self.fbit("bsf", &a3, 7);
        self.ins("return");
    }

    /// `__fmul`: `__A` * `__B` into `__A`. The part has no multiplier: the 48-bit product of the mantissas is made in 24
    /// steps of adding `__A` and shifting right, its low half `__B0..__B2` (where the other mantissa was) and its high
    /// half `__C1..__C3`, with the count in `__C0`. `__D0` holds the sign in its bit 7 and `__B3:__A3` ends as the exponent.
    pub(super) fn emit_fmul(&mut self) {
        let [a0, a1, a2, a3] = [0, 1, 2, 3].map(|i| self.a(i));
        let [b0, b1, b2, b3] = [0, 1, 2, 3].map(|i| self.b(i));
        let sign = self.d(0);
        let [special, zero, infinity, nan, left, normal, up, pack] = std::array::from_fn(|_| self.fresh());
        let finite: [String; 2] = std::array::from_fn(|_| self.fresh());

        self.fop("movf", &b3, "w");
        self.fop("xorwf", &a3, "w");
        self.fo("movwf", &sign);
        // the exponents: `__A3` and `__B3`
        for (lo, hi) in [(&a2, &a3), (&b2, &b3)] {
            self.fop("rlf", lo, "w");
            self.fop("rlf", hi, "f");
        }
        for e in [&a3, &b3] {
            self.fop("incf", e, "w");
            self.br(Cc::Z, &special);
        }
        for e in [&a3, &b3] {
            self.fop("movf", e, "w");
            self.br(Cc::Z, &zero);
        }
        self.fbit("bsf", &a2, 7);
        self.fbit("bsf", &b2, 7);

        let p = [b0.clone(), b1.clone(), b2.clone(), self.c(1), self.c(2), self.c(3)];
        let count = self.c(0);
        let [step, skip, shift] = std::array::from_fn(|_| self.fresh());
        for x in &p[3..] {
            self.fo("clrf", x);
        }
        self.ins("movlw 24");
        self.fo("movwf", &count);
        self.label(&step);
        self.f_skip_br("btfss", &b0, "0", &skip);
        for (i, (x, y)) in [(&a0, &p[3]), (&a1, &p[4]), (&a2, &p[5])].into_iter().enumerate() {
            self.fop("movf", x, "w");
            self.fop(if i == 0 { "addwf" } else { "addwfc" }, y, "f");
        }
        self.br(Cc::Always, &shift);
        self.label(&skip);
        self.ins("bcf STATUS, 0");
        self.label(&shift);
        for x in p.iter().rev() {
            self.fop("rrf", x, "f");
        }
        self.f_skip_br("decfsz", &count, "f", &step);

        // `__B3:__A3` is the biased exponent, `ea + eb - 127`, as a signed word
        self.fop("movf", &b3, "w");
        self.fop("addwf", &a3, "f");
        self.fo("clrf", &b3);
        self.fop("rlf", &b3, "f");
        self.ins("movlw 127");
        self.fop("subwf", &a3, "f");
        self.ins("movlw 0");
        self.fop("subwfb", &b3, "f");
        // the leading one is bit 47 or bit 46 of the product: bring it to bit 47
        self.f_skip_br("btfss", &p[5], "7", &left);
        self.fop("incf", &a3, "f");
        self.ins("btfsc STATUS, 2");
        self.fop("incf", &b3, "f");
        self.br(Cc::Always, &normal);
        self.label(&left);
        self.ins("bcf STATUS, 0");
        for x in &p {
            self.fop("rlf", x, "f");
        }
        self.label(&normal);
        for (from, to) in [(&p[3], &a0), (&p[4], &a1), (&p[5], &a2)] {
            self.fop("movf", from, "w");
            self.fo("movwf", to);
        }
        // the guard byte, with whatever lies below it in its bit 0
        self.fop("movf", &p[0], "w");
        self.fop("iorwf", &p[1], "w");
        self.ins("btfss STATUS, 2");
        self.fbit("bsf", &p[2], 0);
        // exponents from 255 up are the infinity, and negative ones zero
        self.f_skip_br("btfsc", &b3, "7", &zero);
        self.fop("movf", &b3, "w");
        self.br(Cc::Nz, &infinity);
        self.fop("incf", &a3, "w");
        self.br(Cc::Z, &infinity);

        self.f_skip_br("btfss", &p[2], "7", &pack);
        self.ins("movlw 0x7F");
        self.fop("andwf", &p[2], "w");
        self.br(Cc::Nz, &up);
        self.f_skip_br("btfss", &a0, "0", &pack);
        self.label(&up);
        self.ins("movlw 1");
        self.fop("addwf", &a0, "f");
        self.ins("movlw 0");
        self.fop("addwfc", &a1, "f");
        self.fop("addwfc", &a2, "f");
        self.br(Cc::Nc, &pack);
        self.fop("incf", &a3, "f");

        self.label(&pack);
        self.f_pack_tail(&sign, &zero);

        // an operand is an infinity or a NaN: a NaN, or zero times infinity, is a NaN
        self.label(&special);
        for (i, (e, m0, m1, m2)) in [(&a3, &a0, &a1, &a2), (&b3, &b0, &b1, &b2)].into_iter().enumerate() {
            self.fop("incf", e, "w");
            self.br(Cc::Nz, &finite[i]);
            self.fop("movf", m2, "w");
            self.ins("andlw 0x7F");
            self.fop("iorwf", m1, "w");
            self.fop("iorwf", m0, "w");
            self.br(Cc::Nz, &nan);
            self.label(&finite[i]);
        }
        for e in [&a3, &b3] {
            self.fop("movf", e, "w");
            self.br(Cc::Z, &nan);
        }
        self.f_inf_nan_tail(&sign, &infinity, &nan);
    }

    /// `__fdiv`: `__A` / `__B` into `__A`. The quotient of the mantissas is made in `__C0..__C2` by 24 steps of
    /// comparing and subtracting, the remainder staying in `__A0..__A2`; a one put in `__C0` falls out of `__C2` with
    /// the last of them. `__C3` holds the sign in its bit 7 and `__B3:__A3` ends as the exponent.
    pub(super) fn emit_fdiv(&mut self) {
        let [a0, a1, a2, a3] = [0, 1, 2, 3].map(|i| self.a(i));
        let [b0, b1, b2, b3] = [0, 1, 2, 3].map(|i| self.b(i));
        let q = [self.c(0), self.c(1), self.c(2)];
        let sign = self.c(3);
        let [a_special, b_special, by_zero, compare, subtract, push, divided, round, zero, infinity, nan] =
            std::array::from_fn(|_| self.fresh());

        self.fop("movf", &b3, "w");
        self.fop("xorwf", &a3, "w");
        self.fo("movwf", &sign);
        // the exponents: `__A3` and `__B3`
        for (lo, hi) in [(&a2, &a3), (&b2, &b3)] {
            self.fop("rlf", lo, "w");
            self.fop("rlf", hi, "f");
        }
        self.fop("incf", &a3, "w");
        self.br(Cc::Z, &a_special);
        self.fop("incf", &b3, "w");
        self.br(Cc::Z, &b_special);
        self.fop("movf", &b3, "w");
        self.br(Cc::Z, &by_zero);
        self.fop("movf", &a3, "w");
        self.br(Cc::Z, &zero);
        self.fbit("bsf", &a2, 7);
        self.fbit("bsf", &b2, 7);

        // `__B3:__A3` is the biased exponent, `ea - eb + 127`, as a signed word
        self.fop("movf", &b3, "w");
        self.fop("subwf", &a3, "f");
        self.fo("clrf", &b3);
        self.ins("movlw 0");
        self.fop("subwfb", &b3, "f");
        self.ins("movlw 127");
        self.fop("addwf", &a3, "f");
        self.ins("movlw 0");
        self.fop("addwfc", &b3, "f");
        self.ins("movlw 1");
        self.fo("movwf", &q[0]);
        self.fo("clrf", &q[1]);
        self.fo("clrf", &q[2]);
        // a dividend mantissa below the divisor's is taken one place higher, so that the quotient's leading bit is one
        let dividend = [a0.clone(), a1.clone(), a2.clone()];
        let divisor = [b0.clone(), b1.clone(), b2.clone()];
        self.f_minus(&dividend, &divisor, "w");
        self.br(Cc::C, &subtract);
        self.ins("movlw 1");
        self.fop("subwf", &a3, "f");
        self.ins("movlw 0");
        self.fop("subwfb", &b3, "f");
        self.ins("bcf STATUS, 0");
        for x in &dividend {
            self.fop("rlf", x, "f");
        }
        self.br(Cc::Always, &subtract);

        self.label(&compare);
        self.f_minus(&dividend, &divisor, "w");
        self.br(Cc::Nc, &push);
        self.label(&subtract);
        self.f_minus(&dividend, &divisor, "f");
        self.ins("bsf STATUS, 0");
        // Carry is the quotient's next bit
        self.label(&push);
        for x in &q {
            self.fop("rlf", x, "f");
        }
        self.br(Cc::C, &divided);
        // the remainder doubles; what it shifts out makes it certainly not below the divisor
        for x in &dividend {
            self.fop("rlf", x, "f");
        }
        self.br(Cc::C, &subtract);
        self.br(Cc::Always, &compare);

        // one more bit of the quotient rounds it. It cannot be a tie, and rounding up cannot carry out of the mantissa.
        self.label(&divided);
        self.ins("bcf STATUS, 0");
        for x in &dividend {
            self.fop("rlf", x, "f");
        }
        self.br(Cc::C, &round);
        self.f_minus(&dividend, &divisor, "w");
        self.label(&round);
        self.ins("movlw 0");
        for x in &q {
            self.fop("addwfc", x, "f");
        }
        // exponents from 255 up are the infinity, and negative ones zero
        self.f_skip_br("btfsc", &b3, "7", &zero);
        self.fop("movf", &b3, "w");
        self.br(Cc::Nz, &infinity);
        self.fop("incf", &a3, "w");
        self.br(Cc::Z, &infinity);
        for (from, to) in [(&q[0], &a0), (&q[1], &a1), (&q[2], &a2)] {
            self.fop("movf", from, "w");
            self.fo("movwf", to);
        }
        self.f_pack_tail(&sign, &zero);

        // `__A` is an infinity or a NaN: with a NaN in either, or an infinity in both, the result is a NaN
        self.label(&a_special);
        self.f_nan_if_mantissa(0, &nan);
        self.fop("incf", &b3, "w");
        self.br(Cc::Z, &nan);
        self.br(Cc::Always, &infinity);
        // a finite number over an infinity is zero
        self.label(&b_special);
        self.f_nan_if_mantissa(1, &nan);
        self.br(Cc::Always, &zero);
        // zero over zero is a NaN, anything else over zero an infinity
        self.label(&by_zero);
        self.fop("movf", &a3, "w");
        self.br(Cc::Z, &nan);
        self.f_inf_nan_tail(&sign, &infinity, &nan);
    }

    /// The skip instruction `op m, last` and after it a branch to `l`, taken when nothing is skipped. One item, so
    /// that a paged program can make the branch `movlp; goto` without the skip landing between them.
    fn f_skip_br(&mut self, op: &str, m: &Mem, last: &str, l: &str) {
        self.items.push(Item::SkipBr(format!("{op} {}, {last}", m.text()), l.to_string()));
    }

    /// `x` - `y` of three bytes, into `W` alone (`d` is "w") or into `x`; Carry is set when nothing was borrowed.
    fn f_minus(&mut self, x: &[Mem; 3], y: &[Mem; 3], d: &str) {
        for (i, (x, y)) in x.iter().zip(y).enumerate() {
            self.fop("movf", y, "w");
            self.fop(if i == 0 { "subwf" } else { "subwfb" }, x, d);
        }
    }

    /// Branches to `nan` when the operand (0 for `__A`, 1 for `__B`), whose exponent is 255, has a fraction.
    fn f_nan_if_mantissa(&mut self, operand: usize, nan: &str) {
        let [m0, m1, m2] = [0, 1, 2].map(|i| if operand == 0 { self.a(i) } else { self.b(i) });
        self.fop("movf", &m2, "w");
        self.ins("andlw 0x7F");
        self.fop("iorwf", &m1, "w");
        self.fop("iorwf", &m0, "w");
        self.br(Cc::Nz, nan);
    }

    /// Ends a routine with the number whose mantissa is in `__A0..__A2`, biased exponent in `__A3` and sign in
    /// bit 7 of `sign`; an exponent of zero, and a branch to `zero`, give the zero of that sign.
    fn f_pack_tail(&mut self, sign: &Mem, zero: &str) {
        let [a0, a1, a2, a3] = [0, 1, 2, 3].map(|i| self.a(i));
        self.fop("movf", &a3, "w");
        self.br(Cc::Z, zero);
        self.ins("bcf STATUS, 0");
        self.fop("rrf", &a3, "f");
        self.fbit("bcf", &a2, 7);
        self.ins("btfsc STATUS, 0");
        self.fbit("bsf", &a2, 7);
        self.fbit("btfsc", sign, 7);
        self.fbit("bsf", &a3, 7);
        self.ins("return");

        self.label(zero);
        for x in [&a0, &a1, &a2] {
            self.fo("clrf", x);
        }
        self.fop("movf", sign, "w");
        self.ins("andlw 0x80");
        self.fo("movwf", &a3);
        self.ins("return");
    }

    /// Ends a routine with, at `infinity`, the infinity of the sign in bit 7 of `sign` and, at `nan`, the one NaN.
    fn f_inf_nan_tail(&mut self, sign: &Mem, infinity: &str, nan: &str) {
        let [a0, a1, a2, a3] = [0, 1, 2, 3].map(|i| self.a(i));
        self.label(infinity);
        self.fo("clrf", &a0);
        self.fo("clrf", &a1);
        self.ins("movlw 0x80");
        self.fo("movwf", &a2);
        self.fop("movf", sign, "w");
        self.ins("iorlw 0x7F");
        self.fo("movwf", &a3);
        self.ins("return");
        self.label(nan);
        self.fo("clrf", &a0);
        self.fo("clrf", &a1);
        self.ins("movlw 0xC0");
        self.fo("movwf", &a2);
        self.ins("movlw 0x7F");
        self.fo("movwf", &a3);
        self.ins("return");
    }
}
