//! `long long` and `unsigned long long` (ADR 0005). The back end has no 64-bit integers, so the type is an eight-byte object
//! copied like a structure (`CTy::Agg` with `ll` set), and its arithmetic is done by the library `include/__ll.h`.
//!
//! A value of this type that is not a constant is held in a hidden eight-byte temporary, and its `Val::ex` is the address of
//! that temporary (`ExK::Addr`): operators call a library routine with the addresses of their operands and of a fresh
//! temporary for the result. A constant is a `Val` with `k` set and no code; it is stored into a temporary only when some
//! routine needs its bytes.

use crate::ctype::Kind;
use crate::ast::{BinOp, Expr, Quals};
use crate::ctype::*;
use crate::expr::{LVal, Val};
use crate::lower::*;
use backend::diag::Span;
use backend::ir::*;
use backend::types::Ty;

/// The 32-bit word at byte `off` of the temporary at `p`.
fn word(p: &Place, off: u32) -> Place {
    Place {
        off: p.off + off,
        ty: Ty::Int(32, false),
        ..p.clone()
    }
}

fn load32(p: &Place, off: u32) -> Ex {
    Ex::new(ExK::Load(word(p, off)), 32, false)
}

fn bytes8() -> Ty {
    Ty::Array(Box::new(Ty::Int(8, false)), 8)
}

fn addr(p: &Place) -> Ex {
    Ex::new(ExK::Addr(p.clone()), 16, false)
}

impl Lower<'_> {
    /// A hidden eight-byte variable of the type `ty`.
    pub(crate) fn ll_temp(&mut self, ty: &CTy) -> LVal {
        let t = self.temp_agg(ty);
        LVal {
            loc: Loc::Var(t),
            off: 0,
            idx: None,
            ty: ty.clone(),
            q: Quals::default(),
            name: "(temporary)".into(),
            bits: None,
        }
    }

    pub(crate) fn ll_place_pub(&self, lv: &LVal) -> Place {
        self.ll_temp_place(lv)
    }

    /// The place of a temporary made by `ll_temp`.
    fn ll_temp_place(&self, lv: &LVal) -> Place {
        let Loc::Var(v) = lv.loc else { unreachable!() };
        Place {
            base: Base::Var(v),
            off: 0,
            bit: None,
            idx: None,
            dbit: None,
            ty: bytes8(),
        }
    }

    /// The value held in the temporary `lv`.
    pub(crate) fn ll_val(&self, lv: &LVal) -> Val {
        let p = self.ll_temp_place(lv);
        Val {
            ty: lv.ty.clone(),
            ex: addr(&p),
            k: None,
            boolean: false,
        }
    }

    /// Where the bytes of a 64-bit value are: its temporary, or a new one that a constant is stored into.
    pub(crate) fn ll_place(&mut self, v: &Val, span: Span) -> Place {
        if let (None, ExK::Addr(p)) = (v.k, &v.ex.k) {
            return Place {
                ty: bytes8(),
                ..p.clone()
            };
        }
        let k = v.k.unwrap_or(0);
        let t = self.ll_temp(&v.ty);
        let p = self.ll_temp_place(&t);
        let bits = (k & 0xFFFF_FFFF_FFFF_FFFF) as u64;
        self.span = span;
        self.emit(St::Assign(
            word(&p, 0),
            Ex::konst(bits as u32, 32, false),
        ));
        self.emit(St::Assign(
            word(&p, 4),
            Ex::konst((bits >> 32) as u32, 32, false),
        ));
        p
    }

    /// A 64-bit lvalue read into a temporary (C99 6.3.2.1: the value, not the object).
    pub(crate) fn ll_load(&mut self, lv: &LVal, span: Span) -> Option<Val> {
        if matches!(lv.loc, Loc::DerefGen(_) | Loc::Flash(_)) {
            // a generic pointer is read by `read_generic`; a constant table of these is kept in RAM
            self.unsupported(span, "reading a 'long long' from program memory");
            return None;
        }
        let t = self.ll_temp(&lv.ty);
        let dst = self.ll_temp_place(&t);
        let src = Place {
            ty: bytes8(),
            ..self.place_of(lv)
        };
        self.span = span;
        self.emit(St::Copy {
            dst,
            src,
            bytes: 8,
        });
        Some(self.ll_val(&t))
    }

    /// Stores the 64-bit value `v` (already of the type of `lv`) in `lv`.
    pub(crate) fn ll_store(&mut self, lv: &LVal, v: &Val, span: Span) {
        let src = self.ll_place(v, span);
        let dst = Place {
            ty: bytes8(),
            ..self.place_of(lv)
        };
        self.span = span;
        self.emit(St::Copy {
            dst,
            src,
            bytes: 8,
        });
    }

    /// The two words of a value, to pass as the pieces of a by-value argument or to store: a constant gives constants.
    pub(crate) fn ll_words(&mut self, v: &Val, span: Span) -> (Ex, Ex) {
        if let Some(k) = v.k {
            let bits = (k & 0xFFFF_FFFF_FFFF_FFFF) as u64;
            return (
                Ex::konst(bits as u32, 32, false),
                Ex::konst((bits >> 32) as u32, 32, false),
            );
        }
        let p = self.ll_place(v, span);
        (load32(&p, 0), load32(&p, 4))
    }

    /// A Boolean that is true when the 64-bit value is not zero.
    pub(crate) fn ll_truth(&self, v: &Val) -> Ex {
        if let Some(k) = v.k {
            return Ex::konst(u32::from(k != 0), 8, false);
        }
        let ExK::Addr(p) = &v.ex.k else {
            unreachable!("a 64-bit value that is not constant is held in a temporary")
        };
        let or = Ex::new(
            ExK::Bin(
                BinKind::Or,
                Box::new(load32(p, 0)),
                Box::new(load32(p, 4)),
            ),
            32,
            false,
        );
        compare(CmpKind::Ne, or, konst(0, 32, false))
    }

    /// Conversions with a 64-bit type on either side (C99 6.3.1).
    pub(crate) fn ll_convert(&mut self, v: Val, to: &CTy, span: Span, warn: bool) -> Option<Val> {
        let bad = |l: &mut Self, v: &Val| {
            l.err(
                "E-TYPE",
                span,
                format!("cannot convert '{}' to '{}'", v.ty.name(), to.name()),
            );
            None
        };
        if v.ty.is_ll() && to.is_ll() {
            return Some(match v.k {
                Some(k) => self.cv(to.clone(), k),
                None => Val {
                    ty: to.clone(),
                    ..v
                },
            });
        }
        if to.is_ll() {
            let sg = to.signed();
            if v.ty.is_float() {
                if let Some(k) = v.k {
                    let f = f32::from_bits(k as u32);
                    let r = if sg {
                        i128::from(f as i64)
                    } else {
                        i128::from(f as u64)
                    };
                    return Some(self.cv(to.clone(), r));
                }
                let t = self.ll_temp(to);
                let p = self.ll_temp_place(&t);
                let sgn = Ex::konst(u32::from(sg), 8, false);
                self.fcall("__ll_fromf", vec![addr(&p), v.ex.clone(), sgn], CTy::Void, span)?;
                return Some(self.ll_val(&t));
            }
            if !v.ty.is_integer() {
                return bad(self, &v);
            }
            if let Some(k) = v.k {
                return Some(self.cv(to.clone(), k));
            }
            let x = conv(self.full(&v), 32, v.ty.signed());
            let t = self.ll_temp(to);
            let p = self.ll_temp_place(&t);
            let name = if v.ty.signed() { "__ll_from_s" } else { "__ll_from_u" };
            self.fcall(name, vec![addr(&p), x], CTy::Void, span)?;
            return Some(self.ll_val(&t));
        }
        // from a 64-bit type
        if *to == CTy::Bool {
            return Some(Val {
                ty: CTy::Bool,
                ex: self.truth(&v),
                k: None,
                boolean: false,
            });
        }
        if to.is_float() {
            if let Some(k) = v.k {
                return Some(self.cv(to.clone(), i128::from((k as f32).to_bits())));
            }
            let p = self.ll_place(&v, span);
            let sgn = Ex::konst(u32::from(v.ty.signed()), 8, false);
            return self.fcall("__ll_tof", vec![addr(&p), sgn], to.clone(), span);
        }
        if !to.is_integer() {
            return bad(self, &v);
        }
        if let Some(k) = v.k {
            let r = wrap(k, to.width(), to.signed());
            if warn && r != k {
                self.diags.warn(
                    "W-OVERFLOW",
                    span,
                    format!(
                        "the constant {k} does not fit '{}' and becomes {r}",
                        to.name()
                    ),
                );
            }
            return Some(self.cv(to.clone(), r));
        }
        let p = self.ll_place(&v, span);
        let ex = conv(load32(&p, 0), to.width(), to.signed());
        Some(self.mk(to.clone(), ex))
    }

    /// The binary operators with a 64-bit operand.
    pub(crate) fn ll_arith(&mut self, op: BinOp, a: Val, b: Val, span: Span) -> Option<Val> {
        if matches!(op, BinOp::Shl | BinOp::Shr) {
            return self.ll_shift(op, a, b, span);
        }
        if a.ty.is_float() || b.ty.is_float() {
            // the float library does the arithmetic: both sides become floats
            return self.float_arith_pub(op, a, b, span);
        }
        let ct = common(&a.ty, &b.ty);
        let a = self.convert(a, &ct, span, false)?;
        let b = self.convert(b, &ct, span, false)?;
        let sg = ct.signed();
        let cmp = matches!(
            op,
            BinOp::Lt | BinOp::Gt | BinOp::Le | BinOp::Ge | BinOp::Eq | BinOp::Ne
        );
        if let (Some(x), Some(y)) = (a.k, b.k) {
            if cmp {
                let r = match op {
                    BinOp::Lt => x < y,
                    BinOp::Gt => x > y,
                    BinOp::Le => x <= y,
                    BinOp::Ge => x >= y,
                    BinOp::Eq => x == y,
                    _ => x != y,
                };
                return Some(self.cv(INT, i128::from(r)));
            }
            let r = match op {
                BinOp::Add => Some(x.wrapping_add(y)),
                BinOp::Sub => Some(x.wrapping_sub(y)),
                BinOp::Mul => Some(x.wrapping_mul(y)),
                BinOp::BitAnd => Some(x & y),
                BinOp::BitOr => Some(x | y),
                BinOp::BitXor => Some(x ^ y),
                BinOp::Div | BinOp::Mod if y == 0 => {
                    self.diags.warn(
                        "W-DIV0",
                        span,
                        "division by zero (the result is all ones, DIALECT.md)",
                    );
                    None
                }
                BinOp::Div => Some(x / y),
                BinOp::Mod => Some(x % y),
                _ => unreachable!(),
            };
            if let Some(r) = r {
                return Some(self.cv(ct, r));
            }
        }
        let (pa, pb) = (self.ll_place(&a, span), self.ll_place(&b, span));
        if cmp {
            let u8t = CTy::Int(8, false, Kind::Std);
            let call = |l: &mut Self, n: &str, x: &Place, y: &Place| {
                l.fcall(n, vec![addr(x), addr(y)], u8t.clone(), span)
            };
            let lt = if sg { "__ll_lts" } else { "__ll_ltu" };
            let ex = match op {
                BinOp::Eq => call(self, "__ll_eq", &pa, &pb)?.ex,
                BinOp::Ne => not_b(call(self, "__ll_eq", &pa, &pb)?.ex),
                BinOp::Lt => call(self, lt, &pa, &pb)?.ex,
                BinOp::Gt => call(self, lt, &pb, &pa)?.ex,
                BinOp::Le => not_b(call(self, lt, &pb, &pa)?.ex),
                _ => not_b(call(self, lt, &pa, &pb)?.ex),
            };
            return Some(self.bool_val(ex));
        }
        let name = match op {
            BinOp::Add => "__ll_add",
            BinOp::Sub => "__ll_sub",
            BinOp::Mul => "__ll_mul",
            BinOp::BitAnd => "__ll_and",
            BinOp::BitOr => "__ll_or",
            BinOp::BitXor => "__ll_xor",
            BinOp::Div if sg => "__ll_divs",
            BinOp::Div => "__ll_divu",
            BinOp::Mod if sg => "__ll_mods",
            _ => "__ll_modu",
        };
        let t = self.ll_temp(&ct);
        let pr = self.ll_temp_place(&t);
        self.fcall(name, vec![addr(&pr), addr(&pa), addr(&pb)], CTy::Void, span)?;
        Some(self.ll_val(&t))
    }

    /// `<<` and `>>` with a 64-bit left operand; the count is any integer (a count of 64 or more is the dialect's, DIALECT.md).
    fn ll_shift(&mut self, op: BinOp, a: Val, b: Val, span: Span) -> Option<Val> {
        let ct = a.ty.clone();
        let sg = ct.signed();
        if let (Some(x), Some(c)) = (a.k, b.k) {
            let r = if !(0..64).contains(&c) {
                if op == BinOp::Shr && sg && x < 0 { -1 } else { 0 }
            } else if op == BinOp::Shl {
                x << c
            } else {
                x >> c
            };
            return Some(self.cv(ct, r));
        }
        // a 64-bit count is cut to its low 16 bits, which is enough to tell whether it is 64 or more in nearly every case
        let n = if b.ty.is_ll() || b.ty.is_integer() {
            self.convert(b, &UINT, span, false)?
        } else {
            self.err(
                "E-TYPE",
                span,
                format!("the count of a shift must be an integer, not '{}'", b.ty.name()),
            );
            return None;
        };
        let pa = self.ll_place(&a, span);
        let name = match (op, sg) {
            (BinOp::Shl, _) => "__ll_shl",
            (_, true) => "__ll_sar",
            _ => "__ll_shr",
        };
        let t = self.ll_temp(&ct);
        let pr = self.ll_temp_place(&t);
        let n = self.full(&n);
        self.fcall(name, vec![addr(&pr), addr(&pa), n], CTy::Void, span)?;
        Some(self.ll_val(&t))
    }

    /// `-x` and `~x` on a 64-bit value.
    pub(crate) fn ll_unary(&mut self, neg: bool, v: Val, span: Span) -> Option<Val> {
        if let Some(k) = v.k {
            return Some(self.cv(v.ty.clone(), if neg { -k } else { !k }));
        }
        let pa = self.ll_place(&v, span);
        let t = self.ll_temp(&v.ty);
        let pr = self.ll_temp_place(&t);
        let name = if neg { "__ll_neg" } else { "__ll_not" };
        self.fcall(name, vec![addr(&pr), addr(&pa)], CTy::Void, span)?;
        Some(self.ll_val(&t))
    }
}

impl Lower<'_> {
    /// `=` and `op=` on a 64-bit object. The value of the expression, when wanted, is the object read back.
    pub(crate) fn assign_ll(
        &mut self,
        span: Span,
        op: Option<BinOp>,
        mut lv: LVal,
        l: &Expr,
        r: &Expr,
        want: bool,
    ) -> Option<Val> {
        if !self.modifiable(&lv, l.span) {
            return None;
        }
        let mark = self.cur.len();
        let rhs = self.rv(r)?;
        if self.cur.len() > mark {
            self.freeze_lval(&mut lv, mark);
        }
        let new = match op {
            None => self.assign_conv(rhs, &lv.ty, r.span)?,
            Some(bop) => {
                let old = self.read(&lv, span)?;
                let res = self.arith(bop, old, rhs, span)?;
                self.convert(res, &lv.ty, span, false)?
            }
        };
        self.ll_store(&lv, &new, span);
        if want {
            self.ll_load(&lv, span)
        } else {
            Some(self.void_val())
        }
    }

    /// A 64-bit argument: its two words go into the parameter, as the pieces of a structure do.
    pub(crate) fn ll_arg(
        &mut self,
        e: &Expr,
        pt: &CTy,
        param: VarId,
        out: &mut Vec<(Place, Ex)>,
    ) -> Option<()> {
        let v = self.rv(e)?;
        let v = self.assign_conv(v, pt, e.span)?;
        let (lo, hi) = self.ll_words(&v, e.span);
        for (off, ex) in [(0, lo), (4, hi)] {
            out.push((
                Place {
                    base: Base::Var(param),
                    off,
                    bit: None,
                    idx: None,
                    dbit: None,
                    ty: Ty::Int(32, false),
                },
                ex,
            ));
        }
        Some(())
    }
}
