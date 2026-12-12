//! The floating-point routines in enhanced mid-range assembly. They are those of `codegen/float.rs`, the PIC18's, step
//! for step: that file says how the registers are used. Here `incf` and `decf` set no Carry, and there is no `cpfslt`
//! or `tstfsz`.

use super::G;
use crate::asm::Cc;

impl G<'_> {
    /// `__fadd`: `__A` + `__B` into `__A`.
    pub(super) fn emit_fadd(&mut self) {
        let [a0, a1, a2, a3] = [0, 1, 2, 3].map(|i| self.a(i));
        let [b0, b1, b2, b3] = [0, 1, 2, 3].map(|i| self.b(i));
        let (ea, eb) = (self.c(0), self.c(1));
        let (sign, differ) = (self.c(2), self.c(3));
        let [ordered, finite, nan, both_b, both_zero, align, bits, shift, aligned, add, norm, round, up, pack] =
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
        self.fop("incfsz", &ea, "w");
        self.br(Cc::Always, &finite);
        // an infinity or a NaN: a NaN, or infinities of unlike signs, give a NaN, and anything else the infinity
        self.fop("movf", &a2, "w");
        self.ins("andlw 0x7F");
        self.fop("iorwf", &a1, "w");
        self.fop("iorwf", &a0, "w");
        self.br(Cc::Nz, &nan);
        self.fop("incfsz", &eb, "w");
        self.ins("return");
        self.fbit("btfss", &differ, 7);
        self.ins("return");
        // of unlike signs: the one NaN, 0x7FC00000, whichever infinity is in `__A`
        self.fbit("bcf", &a3, 7);
        self.label(&nan);
        self.fbit("bsf", &a2, 6);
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
        self.fop("decfsz", &eb, "f");
        self.br(Cc::Always, &shift);

        self.label(&aligned);
        self.fbit("btfss", &differ, 7);
        self.br(Cc::Always, &add);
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
        self.fbit("btfsc", &a2, 7);
        self.br(Cc::Always, &round);
        self.ins("bcf STATUS, 0");
        for x in [&a3, &a0, &a1, &a2] {
            self.fop("rlf", x, "f");
        }
        self.fop("decfsz", &ea, "f");
        self.br(Cc::Always, &norm);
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
        self.fop("incfsz", &ea, "w");
        self.br(Cc::Always, &round);
        // overflow: an exponent of 255 over a zero mantissa is the infinity
        for x in [&a0, &a1, &a2] {
            self.fo("clrf", x);
        }
        self.br(Cc::Always, &pack);

        self.label(&round);
        self.fbit("btfss", &a3, 7);
        self.br(Cc::Always, &pack);
        self.ins("movlw 0x7F");
        self.fop("andwf", &a3, "w");
        self.br(Cc::Nz, &up);
        self.fbit("btfss", &a0, 0);
        self.br(Cc::Always, &pack);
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
        self.fbit("btfss", &b0, 0);
        self.br(Cc::Always, &skip);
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
        self.fop("decfsz", &count, "f");
        self.br(Cc::Always, &step);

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
        self.fbit("btfss", &p[5], 7);
        self.br(Cc::Always, &left);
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
        self.fbit("btfsc", &b3, 7);
        self.br(Cc::Always, &zero);
        self.fop("movf", &b3, "w");
        self.br(Cc::Nz, &infinity);
        self.fop("incf", &a3, "w");
        self.br(Cc::Z, &infinity);

        self.fbit("btfss", &p[2], 7);
        self.br(Cc::Always, &pack);
        self.ins("movlw 0x7F");
        self.fop("andwf", &p[2], "w");
        self.br(Cc::Nz, &up);
        self.fbit("btfss", &a0, 0);
        self.br(Cc::Always, &pack);
        self.label(&up);
        self.ins("movlw 1");
        self.fop("addwf", &a0, "f");
        self.ins("movlw 0");
        self.fop("addwfc", &a1, "f");
        self.fop("addwfc", &a2, "f");
        self.br(Cc::Nc, &pack);
        self.fop("incf", &a3, "f");

        // an exponent of zero, after rounding, is too small for a normal number
        self.label(&pack);
        self.fop("movf", &a3, "w");
        self.br(Cc::Z, &zero);
        self.ins("bcf STATUS, 0");
        self.fop("rrf", &a3, "f");
        self.fbit("bcf", &a2, 7);
        self.ins("btfsc STATUS, 0");
        self.fbit("bsf", &a2, 7);
        self.fbit("btfsc", &sign, 7);
        self.fbit("bsf", &a3, 7);
        self.ins("return");

        self.label(&zero);
        for x in [&a0, &a1, &a2] {
            self.fo("clrf", x);
        }
        self.fop("movf", &sign, "w");
        self.ins("andlw 0x80");
        self.fo("movwf", &a3);
        self.ins("return");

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
        self.label(&infinity);
        self.fo("clrf", &a0);
        self.fo("clrf", &a1);
        self.ins("movlw 0x80");
        self.fo("movwf", &a2);
        self.fop("movf", &sign, "w");
        self.ins("iorlw 0x7F");
        self.fo("movwf", &a3);
        self.ins("return");
        self.label(&nan);
        self.fo("clrf", &a0);
        self.fo("clrf", &a1);
        self.ins("movlw 0xC0");
        self.fo("movwf", &a2);
        self.ins("movlw 0x7F");
        self.fo("movwf", &a3);
        self.ins("return");
    }
}
