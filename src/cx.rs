//! `_Complex` (C99 6.2.5p11). `float`, `double` and `long double` share a representation, so the three complex types do
//! too: an object of eight bytes, the real part in the low four. It is held, copied and passed as a `long long` is
//! (`ll.rs`); a constant has the bits of both parts in `Val::k`. The arithmetic is the library `include/__complex.h`.

use crate::ctype::Kind;
use crate::ast::{BinOp, Expr};
use crate::ctype::*;
use crate::expr::Val;
use crate::lower::*;
use backend::diag::Span;
use backend::ir::*;

/// The bits of the parts of a complex constant.
fn split(k: i128) -> (f32, f32) {
    (f32::from_bits(k as u32), f32::from_bits((k >> 32) as u32))
}

fn join(re: f32, im: f32) -> i128 {
    // a subnormal result is zero, as the floating-point library's are
    let bits = |f: f32| if f.is_subnormal() { f.to_bits() & 0x8000_0000 } else { f.to_bits() };
    i128::from(bits(re)) | (i128::from(bits(im)) << 32)
}

impl Lower<'_> {
    /// A value of the complex type `ty` from the bits of its parts, held in a temporary.
    fn cx_make(&mut self, ty: &CTy, re: Ex, im: Ex, span: Span) -> Val {
        let t = self.ll_temp(ty);
        let p = self.ll_place_pub(&t);
        self.span = span;
        for (off, ex) in [(0, re), (4, im)] {
            let part = Place {
                off,
                ty: backend::types::Ty::Int(32, false),
                ..p.clone()
            };
            self.emit(St::Assign(part, ex));
        }
        self.ll_val(&t)
    }

    /// A Boolean that is true when either part is not zero (of either sign).
    pub(crate) fn cx_truth(&self, v: &Val) -> Ex {
        if let Some(k) = v.k {
            return Ex::konst(u32::from(k as u64 & 0x7FFF_FFFF_7FFF_FFFF != 0), 8, false);
        }
        let ExK::Addr(p) = &v.ex.k else {
            unreachable!("a complex value that is not constant is held in a temporary")
        };
        let part = |off| {
            Ex::new(ExK::Load(Place { off: p.off + off, ty: backend::types::Ty::Int(32, false), ..p.clone() }), 32, false)
        };
        let (re, im) = (part(0), part(4));
        let or = Ex::new(ExK::Bin(BinKind::Or, Box::new(re), Box::new(im)), 32, false);
        let magnitude = Ex::new(
            ExK::Bin(BinKind::And, Box::new(or), Box::new(konst(0x7FFF_FFFF, 32, false))),
            32,
            false,
        );
        compare(CmpKind::Ne, magnitude, konst(0, 32, false))
    }

    /// Conversions with a complex type on either side (C99 6.3.1.6, 6.3.1.7): a real value gets a zero imaginary part,
    /// and a complex one made real loses its imaginary part.
    pub(crate) fn cx_convert(&mut self, v: Val, to: &CTy, span: Span, warn: bool) -> Option<Val> {
        if v.ty.is_complex() && to.is_complex() {
            return Some(Val { ty: to.clone(), ..v });
        }
        let other = if to.is_complex() { &v.ty } else { to };
        if !(other.is_arithmetic() || *to == CTy::Bool) {
            self.err(
                "E-TYPE",
                span,
                format!("cannot convert '{}' to '{}'", v.ty.name(), to.name()),
            );
            return None;
        }
        if to.is_complex() {
            let re = self.convert(v, &CTy::Float(to.real_kind()), span, false)?;
            return Some(match re.k {
                Some(k) => self.cv(to.clone(), i128::from(k as u32)),
                None => {
                    let ex = self.full(&re);
                    self.cx_make(to, ex, konst(0, 32, false), span)
                }
            });
        }
        if *to == CTy::Bool {
            return Some(Val {
                ty: CTy::Bool,
                ex: self.cx_truth(&v),
                k: None,
                boolean: false,
            });
        }
        let real = CTy::Float(v.ty.real_kind());
        let re = match v.k {
            Some(k) => self.cv(real, i128::from(k as u32)),
            None => {
                let (ex, _) = self.ll_words(&v, span);
                self.mk(real, ex)
            }
        };
        self.convert(re, to, span, warn)
    }

    /// `__builtin_complex(re, im)`: the value of those two parts, which `CMPLX` and `_Complex_I` are.
    pub(crate) fn cx_builtin(&mut self, args: &[Expr], span: Span) -> Option<Val> {
        let [re, im] = args else {
            self.err("E-TYPE", span, "'__builtin_complex' takes the real and the imaginary part");
            return None;
        };
        // the parts keep their floating type, whose complex type the result then is
        let part = |l: &mut Self, e: &Expr| {
            let v = l.rv(e)?;
            let real = CTy::Float(v.ty.real_kind());
            l.convert(v, &real, e.span, false)
        };
        let mark = self.cur.len();
        let mut re = part(self, re)?;
        let second = self.cur.len();
        let im = part(self, im)?;
        let ty = CTy::complex(common(&re.ty, &im.ty).real_kind());
        // a second argument that makes a call leaves the first as it was
        if self.cur.len() > second && self.cur.len() > mark {
            let mut at = second;
            self.freeze_val(&mut re, &mut at);
        }
        Some(match (re.k, im.k) {
            (Some(x), Some(y)) => {
                let k = i128::from(x as u32) | (i128::from(y as u32) << 32);
                self.cv(ty, k)
            }
            _ => {
                let (x, y) = (self.full(&re), self.full(&im));
                self.cx_make(&ty, x, y, span)
            }
        })
    }

    /// `-z` (`+z` is `z`).
    pub(crate) fn cx_neg(&mut self, v: Val, span: Span) -> Option<Val> {
        if let Some(k) = v.k {
            return Some(self.cv(v.ty.clone(), k ^ 0x8000_0000_8000_0000));
        }
        self.cx_call("__cx_neg", &v, None, span)
    }

    /// Calls a routine that writes a complex result, of the type of `a`, from the complex operand `a` and, for some, a
    /// second one.
    fn cx_call(&mut self, name: &str, a: &Val, b: Option<Ex>, span: Span) -> Option<Val> {
        let pa = self.ll_place(a, span);
        let t = self.ll_temp(&a.ty);
        let pr = self.ll_place_pub(&t);
        let at = |p: &Place| Ex::new(ExK::Addr(p.clone()), 16, false);
        let mut args = vec![at(&pr), at(&pa)];
        args.extend(b);
        self.fcall(name, args, CTy::Void, span)?;
        Some(self.ll_val(&t))
    }

    /// `+ - * /`, `==` and `!=` with a complex operand. A real operand stays real, so that it does not put a zero into
    /// the imaginary part of the arithmetic (an infinity times that zero would be a NaN).
    pub(crate) fn cx_arith(&mut self, op: BinOp, a: Val, b: Val, span: Span) -> Option<Val> {
        let cmp = matches!(op, BinOp::Eq | BinOp::Ne);
        if !cmp && !matches!(op, BinOp::Add | BinOp::Sub | BinOp::Mul | BinOp::Div) {
            self.err(
                "E-TYPE",
                span,
                "a complex number has '+', '-', '*', '/', '==' and '!=' and no other binary operator",
            );
            return None;
        }
        // which operand is real: it is converted to `float`, the other stays as it is
        let ra = !a.ty.is_complex();
        let rb = !b.ty.is_complex();
        // the type of the result, and the floating type a real operand has in it
        let rt = CTy::complex(common(&a.ty, &b.ty).real_kind());
        let to = |real: bool| if real && !cmp { CTy::Float(rt.real_kind()) } else { rt.clone() };
        // `x / z` needs both as complex
        let ta = if op == BinOp::Div { rt.clone() } else { to(ra) };
        let a = self.convert(a, &ta, span, false)?;
        let b = self.convert(b, &to(rb), span, false)?;
        if let (Some(x), Some(y)) = (a.k, b.k)
            && let Some(v) = self.cx_fold(op, &rt, x, a.ty.is_float(), y, b.ty.is_float())
        {
            return Some(v);
        }
        if cmp {
            let (pa, pb) = (self.ll_place(&a, span), self.ll_place(&b, span));
            let at = |p: &Place| Ex::new(ExK::Addr(p.clone()), 16, false);
            let eq = self.fcall("__cx_eq", vec![at(&pa), at(&pb)], CTy::Int(8, false, Kind::Std), span)?.ex;
            return Some(self.bool_val(if op == BinOp::Eq { eq } else { not_b(eq) }));
        }
        if a.ty.is_float() {
            // `x + z`, `x - z`, `x * z`
            let x = a.ex;
            let name = match op {
                BinOp::Add => "__cx_addr",
                BinOp::Sub => "__cx_rsub",
                _ => "__cx_mulr",
            };
            return self.cx_call(name, &b, Some(x), span);
        }
        if b.ty.is_float() {
            let name = match op {
                BinOp::Add => "__cx_addr",
                BinOp::Sub => "__cx_subr",
                BinOp::Mul => "__cx_mulr",
                _ => "__cx_divr",
            };
            return self.cx_call(name, &a, Some(b.ex), span);
        }
        let name = match op {
            BinOp::Add => "__cx_add",
            BinOp::Sub => "__cx_sub",
            BinOp::Mul => "__cx_mul",
            _ => "__cx_div",
        };
        let pb = self.ll_place(&b, span);
        let pb = Ex::new(ExK::Addr(pb), 16, false);
        self.cx_call(name, &a, Some(pb), span)
    }

    /// Two constant operands, by the formulas of the library; `None` leaves a division by zero to run time.
    fn cx_fold(&mut self, op: BinOp, rt: &CTy, x: i128, x_real: bool, y: i128, y_real: bool) -> Option<Val> {
        let (a, mut b) = split(x);
        let (c, mut d) = split(y);
        // a real constant is its bits alone, so its imaginary half is zero here; it takes no part in the formulas
        if x_real {
            b = 0.0;
        }
        if y_real {
            d = 0.0;
        }
        if matches!(op, BinOp::Eq | BinOp::Ne) {
            let eq = a == c && b == d;
            return Some(self.cv(INT, i128::from(eq == (op == BinOp::Eq))));
        }
        let (re, im) = match (op, x_real, y_real) {
            (BinOp::Add, true, _) => (a + c, d),
            (BinOp::Add, _, true) => (a + c, b),
            (BinOp::Add, ..) => (a + c, b + d),
            (BinOp::Sub, true, _) => (a - c, -d),
            (BinOp::Sub, _, true) => (a - c, b),
            (BinOp::Sub, ..) => (a - c, b - d),
            (BinOp::Mul, true, _) => (c * a, d * a),
            (BinOp::Mul, _, true) => (a * c, b * c),
            (BinOp::Mul, ..) => (a * c - b * d, a * d + b * c),
            (_, _, true) => (a / c, b / c),
            _ => {
                if c == 0.0 && d == 0.0 {
                    return None;
                }
                if c.abs() >= d.abs() {
                    let t = d / c;
                    let n = c + d * t;
                    ((a + b * t) / n, (b - a * t) / n)
                } else {
                    let t = c / d;
                    let n = c * t + d;
                    ((a * t + b) / n, (b * t - a) / n)
                }
            }
        };
        Some(self.cv(rt.clone(), join(re, im)))
    }
}
