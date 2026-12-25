//! `_BitInt(N)` (C23 6.2.5.2, 6.3.1.1, ADR 0013): integers of exactly N bits.
//!
//! A `_BitInt(N)` lives in the smallest of 8, 16, 24 and 32 bits that holds N (`bitint_container`), and what it holds is
//! always the value: sign-extended for a signed type, zero-extended for an unsigned one, so the bits past the N-th are never
//! anything else. An operation is done in the container, as the integer of that width and signedness, and its result is
//! wrapped to N bits again (`bitint_tag`). So the code generator and the library never see the type: it is a tag the front
//! end puts on the integers it already has. Unlike a standard integer type it is not promoted (6.3.1.1p2), and of two
//! operands the one that is wider decides the type of the result, the standard type when the widths are the same (6.3.1.8).
//! The widest is `BITINT_MAX`, 32 bits.

use crate::ctype::Kind;
use crate::ctype::*;
use crate::expr::Val;
use crate::ast::BinOp;
use crate::lower::*;
use backend::diag::Span;
use backend::ir::*;

impl Lower<'_> {
    /// `v` as the integer of its container: the same bits, and no tag.
    pub(crate) fn demote(&self, v: Val) -> Val {
        Val { ty: v.ty.container(), ..v }
    }

    /// `v`, an integer of the container's width and signedness holding any bits, as a `_BitInt(n)`: the bits past the N-th
    /// are made the sign (signed) or zero (unsigned).
    pub(crate) fn bitint_tag(&mut self, v: Val, n: u8, signed: bool) -> Val {
        let to = CTy::BitInt(n, signed);
        if let Some(k) = v.k {
            return self.cv(to, k);
        }
        let cw = bitint_container(n);
        let ex = conv(self.full(&v), cw, signed);
        let ex = if n == cw {
            ex
        } else if !signed {
            let m = konst((1i128 << n) - 1, cw, false);
            Ex::new(ExK::Bin(BinKind::And, Box::new(ex), Box::new(m)), cw, false)
        } else {
            // sign-extend from bit N-1: shift it up to the top of a width the shifts handle, and back down
            let w = if cw <= 16 { 16 } else { 32 };
            let count = konst(i128::from(w - n), 8, false);
            let up = Ex::new(ExK::Bin(BinKind::Shl, Box::new(conv(ex, w, true)), Box::new(count.clone())), w, true);
            let down = Ex::new(ExK::Bin(BinKind::Shr, Box::new(up), Box::new(count)), w, true);
            conv(down, cw, true)
        };
        Val { ty: to, ex, k: None, boolean: false }
    }

    /// A conversion in which one side is a `_BitInt`: a value that does not fit loses its high bits (6.3.1.3).
    pub(crate) fn bitint_convert(&mut self, v: Val, to: &CTy, span: Span, warn: bool) -> Option<Val> {
        if v.ty == *to {
            return Some(v);
        }
        let CTy::BitInt(n, s) = to else {
            let d = self.demote(v);
            return self.convert(d, to, span, warn);
        };
        let (n, s) = (*n, *s);
        if let Some(k) = v.k
            && (v.ty.is_integer() || v.ty.is_bitint())
        {
            let r = wrap(k, n, s);
            if warn && r != k {
                self.diags.warn(
                    "W-OVERFLOW",
                    span,
                    format!("the constant {k} does not fit '{}' and becomes {r}", to.name()),
                );
            }
            return Some(self.cv(to.clone(), r));
        }
        let d = self.demote(v);
        let w = self.convert(d, &to.container(), span, warn)?;
        Some(self.bitint_tag(w, n, s))
    }

    /// A binary operator with a `_BitInt` operand. Two integers meet in the type of the wider; a standard type as wide as
    /// the `_BitInt` (after its promotions) wins, as the one of greater rank; a floating, `long long`, complex or pointer
    /// operand takes the `_BitInt` as the integer it is.
    pub(crate) fn bitint_arith(&mut self, op: BinOp, a: Val, b: Val, span: Span) -> Option<Val> {
        let int_like = |t: &CTy| t.is_integer() || t.is_bitint();
        if !int_like(&a.ty) || !int_like(&b.ty) {
            let (a, b) = (self.demote(a), self.demote(b));
            return self.arith(op, a, b, span);
        }
        if matches!(op, BinOp::Shl | BinOp::Shr) {
            // the result has the type of the left operand alone, and the count is an integer of any type
            let b = self.demote(b);
            let CTy::BitInt(n, s) = a.ty.clone() else {
                return self.arith(op, a, b, span);
            };
            let r = self.arith(op, self.demote(a), b, span)?;
            let r = self.convert(r, &CTy::Int(bitint_container(n), s, Kind::Std), span, false)?;
            return Some(self.bitint_tag(r, n, s));
        }
        let pa = if a.ty.is_bitint() { a.ty.clone() } else { promote(&a.ty) };
        let pb = if b.ty.is_bitint() { b.ty.clone() } else { promote(&b.ty) };
        let (wa, wb) = (pa.value_width(), pb.value_width());
        // a standard operand that is at least as wide as a `_BitInt` one is the type of both
        let std_wins = match (pa.is_bitint(), pb.is_bitint()) {
            (true, false) => wb >= wa,
            (false, true) => wa >= wb,
            _ => false,
        };
        if std_wins {
            let ct = if pa.is_bitint() { pb } else { pa };
            let (a, b) = (self.convert(a, &ct, span, false)?, self.convert(b, &ct, span, false)?);
            return self.arith(op, a, b, span);
        }
        let (sa, sb) = (pa.signed(), pb.signed());
        let (n, s) = if sa == sb {
            (wa.max(wb), sa)
        } else {
            let (u, sg) = if sa { (wb, wa) } else { (wa, wb) };
            if u >= sg { (u, false) } else { (sg, true) }
        };
        let rt = CTy::BitInt(n, s);
        let (a, b) = (self.convert(a, &rt, span, false)?, self.convert(b, &rt, span, false)?);
        let (a, b) = (self.demote(a), self.demote(b));
        let r = self.arith(op, a, b, span)?;
        if matches!(op, BinOp::Lt | BinOp::Gt | BinOp::Le | BinOp::Ge | BinOp::Eq | BinOp::Ne) {
            return Some(r);
        }
        let r = self.convert(r, &CTy::Int(bitint_container(n), s, Kind::Std), span, false)?;
        Some(self.bitint_tag(r, n, s))
    }

    /// `-x` and `~x` of a `_BitInt`, which keep its type: `0 - x` and `x ^ -1`.
    pub(crate) fn bitint_unary(&mut self, neg: bool, v: Val, span: Span) -> Option<Val> {
        let ty = v.ty.clone();
        if neg {
            let zero = self.cv(ty, 0);
            self.bitint_arith(BinOp::Sub, zero, v, span)
        } else {
            let ones = self.cv(ty, -1);
            self.bitint_arith(BinOp::BitXor, v, ones, span)
        }
    }
}
