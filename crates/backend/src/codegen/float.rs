//! The floating-point routines written in PIC18 assembly. Their rules are those of `include/__float.h`: IEEE single
//! precision, round to nearest even, denormals read as zero and too-small results made zero (sign kept).

use super::{Gen, Mem};
use crate::asm::Cc;

impl Gen<'_> {
    /// `__fadd`: `__A` + `__B` into `__A`. `__C0` and `__C1` hold the exponents (`__C1` then their difference), `__C2` the
    /// top byte of the operand of larger magnitude (its sign is the result's) and bit 7 of `__C3` whether the signs
    /// differ. While they are added the mantissas are `__A2..__A0` and `__B2..__B0`, with a guard byte below each in
    /// `__A3` and `__B3`, whose bits also collect what is shifted out below them (the sticky bit).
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
            self.fop("rlcf", lo, "w");
            self.fop("rlcf", hi, "w");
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
        self.fo("cpfslt", &eb);
        self.fo("movwf", &eb);
        self.label(&align);
        self.ins("movlw 8");
        self.fop("subwf", &eb, "w");
        self.br(Cc::Nc, &bits);
        self.fo("movwf", &eb);
        self.fo("tstfsz", &b3);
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
        self.ins("bcf STATUS, 0, c");
        for x in [&b2, &b1, &b0, &b3] {
            self.fop("rrcf", x, "f");
        }
        self.ins("btfsc STATUS, 0, c");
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
        self.ins("bcf STATUS, 0, c");
        for x in [&a3, &a0, &a1, &a2] {
            self.fop("rlcf", x, "f");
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
            self.fop("rrcf", x, "f");
        }
        self.ins("btfsc STATUS, 0, c");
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
        self.ins("bcf STATUS, 0, c");
        self.fop("rrcf", &ea, "w");
        self.fo("movwf", &a3);
        self.fbit("bcf", &a2, 7);
        self.ins("btfsc STATUS, 0, c");
        self.fbit("bsf", &a2, 7);
        self.fbit("btfsc", &sign, 7);
        self.fbit("bsf", &a3, 7);
        self.ins("return");
    }

    /// `__fmul`: `__A` * `__B` into `__A`. The 48-bit product of the mantissas is `__C0..__C3, __D0, __D1`, made from
    /// nine 8 by 8 multiplications; `__D2` holds the sign in its bit 7 and `__B3:__A3` ends as the exponent.
    pub(super) fn emit_fmul(&mut self) {
        let [a0, a1, a2, a3] = [0, 1, 2, 3].map(|i| self.a(i));
        let [b0, b1, b2, b3] = [0, 1, 2, 3].map(|i| self.b(i));
        let sign = self.d(2);
        let [special, zero, infinity, nan, up, pack] = std::array::from_fn(|_| self.fresh());
        let finite: [String; 2] = std::array::from_fn(|_| self.fresh());

        self.fop("movf", &b3, "w");
        self.fop("xorwf", &a3, "w");
        self.fo("movwf", &sign);
        // the exponents: `__A3` and `__B3`
        for (lo, hi) in [(&a2, &a3), (&b2, &b3)] {
            self.fop("rlcf", lo, "w");
            self.fop("rlcf", hi, "f");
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

        let p = self.f_mantissa_product();

        self.f_product_normal(&p);
        for (from, to) in [(&p[3], &a0), (&p[4], &a1), (&p[5], &a2)] {
            self.fop("movf", from, "w");
            self.fo("movwf", to);
        }
        // the guard byte, with whatever lies below it in its bit 0
        self.fop("movf", &p[0], "w");
        self.fop("iorwf", &p[1], "w");
        self.ins("btfss STATUS, 2, c");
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

    /// The 48-bit product of the mantissas in `__A2..__A0` and `__B2..__B0`, their leading ones set, from nine 8 by 8
    /// multiplications: `__C0..__C3, __D0, __D1`, the low byte first.
    fn f_mantissa_product(&mut self) -> [Mem; 6] {
        let p = [self.c(0), self.c(1), self.c(2), self.c(3), self.d(0), self.d(1)];
        let ma = [0, 1, 2].map(|i| self.a(i));
        let mb = [0, 1, 2].map(|i| self.b(i));
        // the products that do not overlap give the sum its first value
        for i in 0..3 {
            self.fop("movf", &ma[i], "w");
            self.fo("mulwf", &mb[i]);
            self.movff_sfr(&p[2 * i], "PRODL");
            self.movff_sfr(&p[2 * i + 1], "PRODH");
        }
        for (i, j) in [(0, 1), (1, 0), (0, 2), (2, 0), (1, 2), (2, 1)] {
            self.fop("movf", &ma[i], "w");
            self.fo("mulwf", &mb[j]);
            let at = i + j;
            self.ins("movf PRODL, w, c");
            self.fop("addwf", &p[at], "f");
            self.ins("movf PRODH, w, c");
            self.fop("addwfc", &p[at + 1], "f");
            if at + 2 < 6 {
                self.ins("movlw 0");
                for x in &p[at + 2..] {
                    self.fop("addwfc", x, "f");
                }
            }
        }
        p
    }

    /// `__B3:__A3`, the two exponents apart in `__A3` and `__B3`, made `ea + eb - 127` as a signed word and the product
    /// of the mantissas brought to have its leading one at bit 47, which may add one to the exponent.
    fn f_product_normal(&mut self, p: &[Mem; 6]) {
        let (a3, b3) = (self.a(3), self.b(3));
        let [left, normal] = std::array::from_fn(|_| self.fresh());
        // `__B3:__A3` is the biased exponent, `ea + eb - 127`, as a signed word
        self.fop("movf", &b3, "w");
        self.fop("addwf", &a3, "f");
        self.fo("clrf", &b3);
        self.fop("rlcf", &b3, "f");
        self.ins("movlw 127");
        self.fop("subwf", &a3, "f");
        self.ins("movlw 0");
        self.fop("subwfb", &b3, "f");
        // the leading one is bit 47 or bit 46 of the product: bring it to bit 47
        self.fbit("btfss", &p[5], 7);
        self.br(Cc::Always, &left);
        self.fop("incf", &a3, "f");
        self.ins("btfsc STATUS, 2, c");
        self.fop("incf", &b3, "f");
        self.br(Cc::Always, &normal);
        self.label(&left);
        self.ins("bcf STATUS, 0, c");
        for x in p {
            self.fop("rlcf", x, "f");
        }
        self.label(&normal);
    }

    /// `__fmulerr`: what rounding `__A` * `__B` lost, `a * b - (float)(a * b)`, exact, into `__A`. It is +0 where the
    /// product is exact, and where an operand or the rounded product is not a normal number.
    pub(super) fn emit_fmulerr(&mut self) {
        let [a0, a1, a2, a3] = [0, 1, 2, 3].map(|i| self.a(i));
        let [b2, b3] = [2, 3].map(|i| self.b(i));
        let sign = self.d(2);
        let [none, down, up, carries, have, bytes, bits] = std::array::from_fn(|_| self.fresh());

        self.fop("movf", &b3, "w");
        self.fop("xorwf", &a3, "w");
        self.fo("movwf", &sign);
        for (lo, hi) in [(&a2, &a3), (&b2, &b3)] {
            self.fop("rlcf", lo, "w");
            self.fop("rlcf", hi, "f");
        }
        for e in [&a3, &b3] {
            self.fop("incf", e, "w");
            self.br(Cc::Z, &none);
            self.fop("movf", e, "w");
            self.br(Cc::Z, &none);
        }
        self.fbit("bsf", &a2, 7);
        self.fbit("bsf", &b2, 7);
        let p = self.f_mantissa_product();
        self.f_product_normal(&p);
        // a product out of range has no error to give
        self.fop("movf", &b3, "w");
        self.br(Cc::Nz, &none);
        self.fop("incf", &a3, "w");
        self.br(Cc::Z, &none);
        self.fop("movf", &a3, "w");
        self.br(Cc::Z, &none);
        // the product was rounded up when the low half is over a half, or a half and the mantissa odd: the error is then
        // what is missing to the next step, of the opposite sign
        self.fbit("btfss", &p[2], 7);
        self.br(Cc::Always, &down);
        self.ins("movlw 0x7F");
        self.fop("andwf", &p[2], "w");
        self.fop("iorwf", &p[1], "w");
        self.fop("iorwf", &p[0], "w");
        self.br(Cc::Nz, &up);
        self.fbit("btfss", &p[3], 0);
        self.br(Cc::Always, &down);
        self.label(&up);
        // a round up that carries out of the largest exponent makes the product an infinity
        self.fop("movf", &p[3], "w");
        self.fop("andwf", &p[4], "w");
        self.fop("andwf", &p[5], "w");
        self.ins("addlw 1");
        self.br(Cc::Nz, &carries);
        self.fop("movf", &a3, "w");
        self.ins("addlw 2");
        self.br(Cc::Z, &none);
        self.label(&carries);
        for x in &p[..3] {
            self.fop("comf", x, "f");
        }
        self.ins("movlw 1");
        self.fop("addwf", &p[0], "f");
        self.ins("movlw 0");
        self.fop("addwfc", &p[1], "f");
        self.fop("addwfc", &p[2], "f");
        self.ins("movlw 0x80");
        self.fop("xorwf", &sign, "f");
        self.label(&down);
        self.fop("movf", &p[0], "w");
        self.fop("iorwf", &p[1], "w");
        self.fop("iorwf", &p[2], "w");
        self.br(Cc::Z, &none);
        // the error is `__C2..__C0` at 24 places below the product: brought to a mantissa's leading one
        self.ins("movlw 24");
        self.fop("subwf", &a3, "f");
        self.ins("movlw 0");
        self.fop("subwfb", &b3, "f");
        self.label(&bytes);
        self.fop("movf", &p[2], "w");
        self.br(Cc::Nz, &bits);
        for (from, to) in [(&p[1], &p[2]), (&p[0], &p[1])] {
            self.fop("movf", from, "w");
            self.fo("movwf", to);
        }
        self.fo("clrf", &p[0]);
        self.ins("movlw 8");
        self.fop("subwf", &a3, "f");
        self.ins("movlw 0");
        self.fop("subwfb", &b3, "f");
        self.br(Cc::Always, &bytes);
        self.label(&bits);
        self.fbit("btfsc", &p[2], 7);
        self.br(Cc::Always, &have);
        self.ins("bcf STATUS, 0, c");
        for x in &p[..3] {
            self.fop("rlcf", x, "f");
        }
        self.ins("movlw 1");
        self.fop("subwf", &a3, "f");
        self.ins("movlw 0");
        self.fop("subwfb", &b3, "f");
        self.br(Cc::Always, &bits);
        self.label(&have);
        // too small for a normal number
        self.fbit("btfsc", &b3, 7);
        self.br(Cc::Always, &none);
        self.fop("movf", &a3, "w");
        self.br(Cc::Z, &none);
        for (from, to) in [(&p[0], &a0), (&p[1], &a1), (&p[2], &a2)] {
            self.fop("movf", from, "w");
            self.fo("movwf", to);
        }
        // the exponent is in `__A3`: its low bit goes to the top of `__A2`, and the sign above the rest
        self.ins("bcf STATUS, 0, c");
        self.fop("rrcf", &a3, "f");
        self.fbit("bcf", &a2, 7);
        self.ins("btfsc STATUS, 0, c");
        self.fbit("bsf", &a2, 7);
        self.fbit("btfsc", &sign, 7);
        self.fbit("bsf", &a3, 7);
        self.ins("return");
        self.label(&none);
        for x in [&a0, &a1, &a2, &a3] {
            self.fo("clrf", x);
        }
        self.ins("return");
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
            self.fop("rlcf", lo, "w");
            self.fop("rlcf", hi, "f");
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
        self.ins("bcf STATUS, 0, c");
        for x in &dividend {
            self.fop("rlcf", x, "f");
        }
        self.br(Cc::Always, &subtract);

        self.label(&compare);
        self.f_minus(&dividend, &divisor, "w");
        self.br(Cc::Nc, &push);
        self.label(&subtract);
        self.f_minus(&dividend, &divisor, "f");
        self.ins("bsf STATUS, 0, c");
        // Carry is the quotient's next bit
        self.label(&push);
        for x in &q {
            self.fop("rlcf", x, "f");
        }
        self.br(Cc::C, &divided);
        // the remainder doubles; what it shifts out makes it certainly not below the divisor
        for x in &dividend {
            self.fop("rlcf", x, "f");
        }
        self.br(Cc::C, &subtract);
        self.br(Cc::Always, &compare);

        // one more bit of the quotient rounds it. It cannot be a tie, and rounding up cannot carry out of the mantissa.
        self.label(&divided);
        self.ins("bcf STATUS, 0, c");
        for x in &dividend {
            self.fop("rlcf", x, "f");
        }
        self.br(Cc::C, &round);
        self.f_minus(&dividend, &divisor, "w");
        self.label(&round);
        self.ins("movlw 0");
        for x in &q {
            self.fop("addwfc", x, "f");
        }
        // exponents from 255 up are the infinity, and negative ones zero
        self.fbit("btfsc", &b3, 7);
        self.br(Cc::Always, &zero);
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
        self.ins("bcf STATUS, 0, c");
        self.fop("rrcf", &a3, "f");
        self.fbit("bcf", &a2, 7);
        self.ins("btfsc STATUS, 0, c");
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
