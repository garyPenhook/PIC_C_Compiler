//! Expressions: typed values, conversions, lvalues, assignments and calls (C99 6.5).

use crate::ctype::{Kind, distinct, names_of_difference};
use crate::ast::*;
use crate::ctype::*;
use crate::lower::*;
use backend::diag::{Severity, Span};
use backend::ir::*;
use backend::types::Ty;

/// The value of an expression: its C type, the IR expression, and the integer value when it is a constant.
/// `boolean` marks a comparison or logical result: the IR expression is an 8-bit 0/1 although the C type is `int`.
#[derive(Clone, Debug)]
pub(crate) struct Val {
    pub ty: CTy,
    pub ex: Ex,
    pub k: Option<i128>,
    pub boolean: bool,
}

/// An object, or part of one: where it is, the constant byte offset, the run-time byte offset (16 bits) and the type found there.
#[derive(Clone, Debug)]
pub(crate) struct LVal {
    pub loc: Loc,
    pub off: u32,
    pub idx: Option<Ex>,
    pub ty: CTy,
    pub q: Quals,
    pub name: String,
    /// A bit-field: its first bit in the byte at `off`, and its width. `ty` is the member's type (`field_value_ty` gives the
    /// type of a value read from it).
    pub bits: Option<(u8, u8)>,
}

/// Levels of one expression tree the checker and the back end will walk.
const MAX_EXPR_DEPTH: u32 = 2000;

/// The type of a wide character constant or the element of a wide string: `wchar_t` is `long` (32 bits, signed) as in XC8;
/// `char16_t` is `unsigned int` and `char32_t` is `unsigned long` (C11 6.10.8.2).
pub(crate) fn wide_ty(k: WKind) -> CTy {
    match k {
        WKind::Wide => LONG,
        WKind::U16 => UINT,
        WKind::U32 => ULONG,
    }
}

/// A value the library can hold: too small a number is zero (no denormals).
fn flush(f: f32) -> f32 {
    if f.is_subnormal() { 0.0 * f } else { f }
}

/// Whether a comma operator is written anywhere in `e` (outside type names), evaluated or not: the cheap test that comes
/// before the one that looks at what is evaluated.
fn has_comma(e: &Expr) -> bool {
    match &e.k {
        ExprK::Comma(..) => true,
        ExprK::Unary(_, x)
        | ExprK::PreInc(x)
        | ExprK::PreDec(x)
        | ExprK::PostInc(x)
        | ExprK::PostDec(x)
        | ExprK::Member(x, ..)
        | ExprK::Cast(_, x)
        | ExprK::SizeofExpr(x) => has_comma(x),
        ExprK::Binary(_, a, b) | ExprK::Assign(_, a, b) | ExprK::Index(a, b) => has_comma(a) || has_comma(b),
        ExprK::Cond(c, a, b) => has_comma(c) || has_comma(a) || has_comma(b),
        ExprK::Call(f, args) => has_comma(f) || args.iter().any(has_comma),
        ExprK::Generic(c, assocs) => has_comma(c) || assocs.iter().any(|a| has_comma(&a.expr)),
        _ => false,
    }
}

/// The value of a bit-field out of the bytes that hold it (`ex`, unsigned, as wide as they are): shifted down, cut to the
/// width and, for a signed field, extended from its top bit.
fn cut_bits(mut ex: Ex, shift: u8, width: u8, signed: bool) -> Ex {
    let sw = ex.w;
    let bin = |op, a: Ex, b: Ex, s: bool| Ex::new(ExK::Bin(op, Box::new(a), Box::new(b)), sw, s);
    if shift > 0 {
        ex = bin(BinKind::Shr, ex, Ex::konst(u32::from(shift), 8, false), false);
    }
    if shift + width < sw {
        ex = bin(BinKind::And, ex, konst((1i128 << width) - 1, sw, false), false);
    }
    if signed && width < sw {
        // (v ^ s) - s with s the sign bit of the field: the field's value in the wider type
        let top = konst(1i128 << (width - 1), sw, false);
        ex = bin(BinKind::Sub, bin(BinKind::Xor, ex, top.clone(), false), top, true);
    }
    conv(ex, sw, signed)
}

fn binkind(op: BinOp) -> BinKind {
    match op {
        BinOp::Add => BinKind::Add,
        BinOp::Sub => BinKind::Sub,
        BinOp::Mul => BinKind::Mul,
        BinOp::Div => BinKind::Div,
        BinOp::Mod => BinKind::Mod,
        BinOp::BitAnd => BinKind::And,
        BinOp::BitOr => BinKind::Or,
        BinOp::BitXor => BinKind::Xor,
        BinOp::Shl => BinKind::Shl,
        BinOp::Shr => BinKind::Shr,
        _ => unreachable!("not an arithmetic operator"),
    }
}

fn cmpkind(op: BinOp) -> CmpKind {
    match op {
        BinOp::Lt => CmpKind::Lt,
        BinOp::Gt => CmpKind::Gt,
        BinOp::Le => CmpKind::Le,
        BinOp::Ge => CmpKind::Ge,
        BinOp::Eq => CmpKind::Eq,
        BinOp::Ne => CmpKind::Ne,
        _ => unreachable!("not a comparison"),
    }
}

fn opname(op: BinOp) -> &'static str {
    match op {
        BinOp::Add => "+",
        BinOp::Sub => "-",
        BinOp::Mul => "*",
        BinOp::Div => "/",
        BinOp::Mod => "%",
        BinOp::Shl => "<<",
        BinOp::Shr => ">>",
        BinOp::Lt => "<",
        BinOp::Gt => ">",
        BinOp::Le => "<=",
        BinOp::Ge => ">=",
        BinOp::Eq => "==",
        BinOp::Ne => "!=",
        BinOp::BitAnd => "&",
        BinOp::BitXor => "^",
        BinOp::BitOr => "|",
        BinOp::LogAnd => "&&",
        BinOp::LogOr => "||",
    }
}

/// Whether an expression is built on the address of a named object, which is never null.
fn names_an_object(ex: &Ex) -> bool {
    match &ex.k {
        ExK::Addr(_) | ExK::FlashAddr(..) => true,
        ExK::Conv(x) => names_an_object(x),
        ExK::Bin(BinKind::Add | BinKind::Sub | BinKind::Or, a, b) => {
            names_an_object(a) || names_an_object(b)
        }
        _ => false,
    }
}

/// Whether an expression is an address in program memory (a string literal or a constant table).
fn is_flash_address(ex: &Ex) -> bool {
    match &ex.k {
        ExK::FlashAddr(..) => true,
        ExK::Conv(x) => is_flash_address(x),
        ExK::Bin(BinKind::Add | BinKind::Sub, a, b) => is_flash_address(a) || is_flash_address(b),
        _ => false,
    }
}

/// The generic form (24 bits, bit 23 set) of a 16-bit data address. An address that is not known to name an object may be
/// null, and null stays null: bit 23 is set only when the address is not 0.
fn generic_of_data(ex: Ex) -> Ex {
    let named = names_an_object(&ex);
    let bit23 = if named {
        konst(0x80_0000, 24, false)
    } else {
        let nz = Ex::boolean(ExK::Cmp(
            CmpKind::Ne,
            Box::new(ex.clone()),
            Box::new(konst(0, 16, false)),
        ));
        Ex::new(
            ExK::Bin(
                BinKind::Shl,
                Box::new(conv(nz, 24, false)),
                Box::new(Ex::konst(23, 8, false)),
            ),
            24,
            false,
        )
    };
    Ex::new(
        ExK::Bin(BinKind::Or, Box::new(conv(ex, 24, false)), Box::new(bit23)),
        24,
        false,
    )
}

/// True when evaluating the expression has no effect: no call and no access to a volatile object or device register.
fn pure(ex: &Ex, vars: &[Var]) -> bool {
    let place_ok = |p: &Place| {
        let base_ok = match &p.base {
            Base::Var(v) | Base::Ptr(v) => !vars[*v].volatile,
            Base::Abs { .. } => false,
            _ => true,
        };
        base_ok && p.sel().all(|i| pure(i, vars))
    };
    match &ex.k {
        ExK::Const(_) | ExK::FuncAddr(_) | ExK::FlashAddr(..) => true,
        ExK::Load(p) | ExK::Addr(p) => place_ok(p),
        ExK::Neg(x) | ExK::Abs(x) | ExK::Com(x) | ExK::Conv(x) | ExK::NotB(x) => pure(x, vars),
        ExK::Bin(_, a, b) | ExK::Cmp(_, a, b) | ExK::AndAlso(a, b) | ExK::OrElse(a, b) => {
            pure(a, vars) && pure(b, vars)
        }
        ExK::Call(..) | ExK::StrEq(..) => false,
    }
}

/// The value is the same whenever it is computed: nothing is read and nothing called.
fn fixed(e: &Ex) -> bool {
    match &e.k {
        ExK::Const(_) | ExK::FuncAddr(_) | ExK::FlashAddr(..) => true,
        ExK::Addr(p) => matches!(p.base, Base::Var(_)) && p.sel().all(fixed),
        ExK::Neg(x) | ExK::Com(x) | ExK::Conv(x) | ExK::NotB(x) | ExK::Abs(x) => fixed(x),
        ExK::Bin(_, a, b) | ExK::Cmp(_, a, b) | ExK::AndAlso(a, b) | ExK::OrElse(a, b) => fixed(a) && fixed(b),
        ExK::Load(_) | ExK::Call(..) | ExK::StrEq(..) => false,
    }
}

impl Lower<'_> {
    // ---- values ---------------------------------------------------------------------------------

    pub(crate) fn cv(&self, ty: CTy, k: i128) -> Val {
        if ty.is_wide() {
            // a 64-bit constant has no IR expression: it is stored into a temporary when something needs its bytes
            let k = wrap(k, 64, ty.signed());
            return Val {
                ex: Ex::konst(0, 8, false),
                ty,
                k: Some(k),
                boolean: false,
            };
        }
        let (w, s) = (ty.width(), ty.signed());
        let k = if ty == CTy::Bool {
            i128::from(k != 0)
        } else {
            wrap(k, ty.value_width(), s)
        };
        Val {
            ex: konst(k, w, s),
            ty,
            k: Some(k),
            boolean: false,
        }
    }
    pub(crate) fn mk(&self, ty: CTy, ex: Ex) -> Val {
        let k = const_value(&ex);
        Val {
            ty,
            ex,
            k,
            boolean: false,
        }
    }
    /// A comparison or logical result: type `int`, held as a Boolean.
    pub(crate) fn bool_val(&self, ex: Ex) -> Val {
        match const_value(&ex) {
            Some(k) => self.cv(INT, k),
            None => Val {
                ty: INT,
                ex,
                k: None,
                boolean: true,
            },
        }
    }
    pub(crate) fn void_val(&self) -> Val {
        Val {
            ty: CTy::Void,
            ex: Ex::konst(0, 8, false),
            k: None,
            boolean: false,
        }
    }
    /// The value at the width of its type.
    pub(crate) fn full(&self, v: &Val) -> Ex {
        if v.boolean {
            conv(v.ex.clone(), v.ty.width(), v.ty.signed())
        } else {
            v.ex.clone()
        }
    }
    /// The value as a Boolean `Ex`: true when it is not zero.
    pub(crate) fn truth(&self, v: &Val) -> Ex {
        if v.boolean {
            return v.ex.clone();
        }
        if v.ty.is_ll() {
            return self.ll_truth(v);
        }
        if v.ty.is_complex() {
            return self.cx_truth(v);
        }
        if v.ty.is_float() {
            // zero of either sign is false; everything else, a not-a-number included, is true
            if let Some(k) = v.k {
                return Ex::konst(u32::from(k & 0x7FFF_FFFF != 0), 8, false);
            }
            let m = Ex::new(
                ExK::Bin(
                    BinKind::And,
                    Box::new(v.ex.clone()),
                    Box::new(konst(0x7FFF_FFFF, 32, false)),
                ),
                32,
                false,
            );
            return compare(CmpKind::Ne, m, konst(0, 32, false));
        }
        if let Some(k) = v.k {
            return Ex::konst(u32::from(k != 0), 8, false);
        }
        if v.ty == CTy::Bool {
            return v.ex.clone();
        }
        let z = konst(0, v.ex.w, v.ex.signed);
        compare(CmpKind::Ne, v.ex.clone(), z)
    }

    /// Converts `v` to type `to` (C99 6.3.1). `warn` reports a constant that changes value.
    pub(crate) fn convert(&mut self, v: Val, to: &CTy, span: Span, warn: bool) -> Option<Val> {
        if *to == CTy::Void {
            return Some(self.void_val());
        }
        if v.ty.is_bitint() || to.is_bitint() {
            return self.bitint_convert(v, to, span, warn);
        }
        if v.ty.is_pointer() || to.is_pointer() {
            return self.convert_ptr(v, to, span, warn);
        }
        if v.ty.is_complex() || to.is_complex() {
            return self.cx_convert(v, to, span, warn);
        }
        if v.ty.is_ll() || to.is_ll() {
            return self.ll_convert(v, to, span, warn);
        }
        if v.ty.is_float() || to.is_float() {
            return self.convert_float(v, to, span);
        }
        if !v.ty.is_integer() {
            match &v.ty {
                CTy::Void => self.err("E-TYPE", span, "a value of type void is used here"),
                t => self.err(
                    "E-TYPE",
                    span,
                    format!("cannot convert '{}' to '{}'", t.name(), to.name()),
                ),
            }
            return None;
        }
        if !to.is_integer() {
            self.err(
                "E-TYPE",
                span,
                format!("cannot convert '{}' to '{}'", v.ty.name(), to.name()),
            );
            return None;
        }
        if let Some(k) = v.k {
            let r = if *to == CTy::Bool {
                i128::from(k != 0)
            } else {
                wrap(k, to.width(), to.signed())
            };
            if warn && r != k && *to != CTy::Bool {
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
        if *to == CTy::Bool {
            return Some(Val {
                ty: CTy::Bool,
                ex: self.truth(&v),
                k: None,
                boolean: false,
            });
        }
        let ex = if v.boolean { v.ex.clone() } else { v.ex };
        let ex = conv(ex, to.width(), to.signed());
        Some(Val {
            ty: to.clone(),
            k: const_value(&ex),
            ex,
            boolean: false,
        })
    }

    /// A call of a routine of the floating-point library (`include/__float.h`) with arguments already at the width the routine
    /// takes; `ret` is the type of its result.
    pub(crate) fn fcall(&mut self, name: &str, args: Vec<Ex>, ret: CTy, span: Span) -> Option<Val> {
        let Some(Sym::Func(id)) = self.lookup(name).cloned() else {
            self.err(
                "E-DECL",
                span,
                format!("the floating-point routine '{name}' is missing"),
            );
            return None;
        };
        self.fsyms[id].called = true;
        let params = self.fsyms[id].params.clone();
        let ptys = self.fsyms[id].ty.params.clone();
        if let Some(fid) = self.fid {
            self.call_edges.push((fid, id, span));
        }
        let out: Vec<(Place, Ex)> = args
            .into_iter()
            .enumerate()
            .map(|(i, a)| {
                (
                    Place {
                        base: Base::Var(params[i]),
                        off: 0,
                        bit: None,
                        idx: None,
                        dbit: None,
                        ty: ptys[i].ir(),
                    },
                    a,
                )
            })
            .collect();
        self.span = span;
        if ret == CTy::Void {
            self.emit(St::Call(id, out));
            return Some(self.void_val());
        }
        let ex = Ex::new(ExK::Call(id, out), ret.width(), ret.signed());
        Some(Val {
            ty: ret,
            ex,
            k: None,
            boolean: false,
        })
    }

    /// Conversions to and from `float` (C99 6.3.1.4, 6.3.1.5), done at compile time for a constant.
    fn convert_float(&mut self, v: Val, to: &CTy, span: Span) -> Option<Val> {
        let from = v.ty.clone();
        let bad = |l: &mut Self| {
            l.err(
                "E-TYPE",
                span,
                format!("cannot convert '{}' to '{}'", from.name(), to.name()),
            );
            None
        };
        if v.ty.is_float() && to.is_float() {
            return Some(Val { ty: to.clone(), ..v });
        }
        if v.ty.is_float() {
            if *to == CTy::Bool {
                return Some(Val {
                    ty: CTy::Bool,
                    ex: self.truth(&v),
                    k: None,
                    boolean: false,
                });
            }
            let CTy::Int(w, s, _) = to else { return bad(self) };
            if let Some(k) = v.k {
                let f = f32::from_bits(k as u32);
                // the library's rules: not a number is 0, and a number out of range gives the nearest limit
                let r = if f.is_nan() {
                    0
                } else if *s {
                    i128::from(f as i32)
                } else if f <= 0.0 {
                    0
                } else {
                    i128::from(f as u32)
                };
                return Some(self.cv(to.clone(), r));
            }
            let (name, rt) = if *s {
                ("__ftol", CTy::Int(32, true, Kind::Std))
            } else {
                ("__ftoul", CTy::Int(32, false, Kind::Std))
            };
            let r = self.fcall(name, vec![v.ex], rt, span)?;
            let ex = conv(r.ex, *w, *s);
            return Some(self.mk(to.clone(), ex));
        }
        // an integer to a float
        let (w, s) = (v.ty.width(), v.ty.signed());
        if !v.ty.is_integer() || w > 32 {
            return match &v.ty {
                CTy::Void => {
                    self.err("E-TYPE", span, "a value of type void is used here");
                    None
                }
                _ => bad(self),
            };
        }
        if let Some(k) = v.k {
            return Some(self.cv(to.clone(), i128::from(flush(k as f32).to_bits())));
        }
        let ex = conv(self.full(&v), 32, s);
        let r = self.fcall(
            if s { "__itof" } else { "__utof" },
            vec![ex],
            to.clone(),
            span,
        )?;
        Some(r)
    }

    /// `+ - * /` and the comparisons on two numbers of which one is floating.
    pub(crate) fn float_arith_pub(&mut self, op: BinOp, a: Val, b: Val, span: Span) -> Option<Val> {
        self.float_arith(op, a, b, span)
    }

    fn float_arith(&mut self, op: BinOp, a: Val, b: Val, span: Span) -> Option<Val> {
        let cmp = matches!(
            op,
            BinOp::Lt | BinOp::Gt | BinOp::Le | BinOp::Ge | BinOp::Eq | BinOp::Ne
        );
        if !cmp && !matches!(op, BinOp::Add | BinOp::Sub | BinOp::Mul | BinOp::Div) {
            self.err(
                "E-TYPE",
                span,
                format!("'{}' needs integers, not 'float'", opname(op)),
            );
            return None;
        }
        let ty = common(&a.ty, &b.ty);
        let a = self.convert(a, &ty, span, false)?;
        let b = self.convert(b, &ty, span, false)?;
        if let (Some(x), Some(y)) = (a.k, b.k) {
            let (x, y) = (f32::from_bits(x as u32), f32::from_bits(y as u32));
            let normal = |f: f32| f == 0.0 || f.is_normal() || f.is_infinite() || f.is_nan();
            if normal(x) && normal(y) {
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
                    BinOp::Add => x + y,
                    BinOp::Sub => x - y,
                    BinOp::Mul => x * y,
                    _ => x / y,
                };
                if !r.is_nan() {
                    return Some(self.cv(ty, i128::from(flush(r).to_bits())));
                }
                // `0.0f / 0.0f` and the like from numbers: the NaN the library's routines give, so that it is a constant
                if !x.is_nan() && !y.is_nan() {
                    return Some(self.cv(ty, i128::from(0x7FC0_0000_u32)));
                }
            }
        }
        let (x, y) = (a.ex, b.ex);
        let u = CTy::Int(8, false, Kind::Std);
        let call = |l: &mut Self, n: &str, p: Vec<Ex>| l.fcall(n, p, u.clone(), span);
        if cmp {
            let r = match op {
                BinOp::Eq => call(self, "__feq", vec![x, y])?.ex,
                BinOp::Ne => not_b(call(self, "__feq", vec![x, y])?.ex),
                BinOp::Lt => call(self, "__flt", vec![x, y])?.ex,
                BinOp::Gt => call(self, "__flt", vec![y, x])?.ex,
                BinOp::Le => call(self, "__fle", vec![x, y])?.ex,
                _ => call(self, "__fle", vec![y, x])?.ex,
            };
            return Some(self.bool_val(r));
        }
        let n = match op {
            BinOp::Add => "__fadd",
            BinOp::Sub => "__fsub",
            BinOp::Mul => "__fmul",
            _ => "__fdiv",
        };
        self.fcall(n, vec![x, y], ty, span)
    }

    // A string literal has type `char[]` in C, so a program may give it to a `char *`. A literal is in program memory,
    // which a data pointer does not reach: one used that way gets a copy in RAM.

    /// The address a generic pointer value was made from, following pointer arithmetic on its pointer side only (the
    /// left one: `ptr_arith` puts a literal there). The offsets are not looked into: a difference with another literal
    /// is a number.
    fn pointer_base(ex: &Ex) -> &Ex {
        match &ex.k {
            ExK::Conv(x) if ex.w >= 24 && (x.w == 24 || matches!(x.k, ExK::FlashAddr(..))) => Self::pointer_base(x),
            ExK::Bin(BinKind::Add | BinKind::Sub, a, _) if ex.w == 24 => Self::pointer_base(a),
            _ => ex,
        }
    }

    /// The literal or `__func__` a program-memory address is written as (`"ab"`, `"ab" + n`), as an index into `flash`.
    fn literal_of(&self, ex: &Ex) -> Option<usize> {
        match Self::pointer_base(ex).k {
            ExK::FlashAddr(f, _) => self.str_lits.values().chain(self.func_names.values()).any(|&x| x == f).then_some(f),
            _ => None,
        }
    }

    /// The literals a `?:` may have chosen from, when the value is that of one, moved along or not.
    fn literals_chosen(&self, ex: &Ex) -> Option<std::collections::BTreeSet<usize>> {
        match &Self::pointer_base(ex).k {
            ExK::Load(Place { base: Base::Var(t), idx: None, .. }) => self.lit_temps.get(t).cloned(),
            _ => None,
        }
    }

    /// Whether `ex` is a string literal, moved along or not, or a `?:` of literals. `__func__` is not one.
    fn is_literal_value(&self, ex: &Ex) -> bool {
        let named = |f: &usize| self.func_names.values().any(|x| x == f);
        match (self.literal_of(ex), self.literals_chosen(ex)) {
            (Some(f), _) => !named(&f),
            (None, Some(chosen)) => !chosen.iter().any(named),
            (None, None) => false,
        }
    }

    /// Whether `ex` is a literal, or a choice of literals, that no arithmetic has moved.
    fn unmoved_literal(ex: &Ex) -> bool {
        match &ex.k {
            ExK::Conv(x) => Self::unmoved_literal(x),
            ExK::FlashAddr(_, n) => *n == 0,
            ExK::Load(_) => true,
            _ => false,
        }
    }

    /// `ex` with its pointer base replaced by the data address `base`: the same offsets, in 16 bits.
    fn rebased(ex: &Ex, base: &Ex) -> Ex {
        if std::ptr::eq(ex, Self::pointer_base(ex)) {
            return base.clone();
        }
        match &ex.k {
            ExK::Conv(x) => Self::rebased(x, base),
            ExK::Bin(op, a, b) => Ex::new(ExK::Bin(*op, Box::new(Self::rebased(a, base)), Box::new(conv((**b).clone(), 16, b.signed))), 16, false),
            _ => base.clone(),
        }
    }

    /// The RAM copy of literal `f`, made and filled at start-up when first asked for.
    fn literal_ram(&mut self, f: usize) -> VarId {
        if let Some(&v) = self.lit_ram.get(&f) {
            return v;
        }
        let data = self.flash[f].bytes.clone();
        let ty = CTy::Array(Box::new(CTy::Int(8, false, Kind::Std)), Len::Known(data.len() as u32));
        let v = self.new_var("C_STRRAM".to_string(), "(string literal copy)", &ty, VarKind::Global, None, false);
        // static storage starts as zeros
        for (i, &b) in data.iter().enumerate().filter(|(_, b)| **b != 0) {
            let at = Place { base: Base::Var(v), off: i as u32, bit: None, idx: None, dbit: None, ty: Ty::Int(8, false) };
            self.startup.push(S { st: St::Assign(at, konst(i128::from(b), 8, false)), span: self.span });
        }
        self.lit_ram.insert(f, v);
        v
    }

    fn literal_address(&mut self, f: usize, off: u32) -> Ex {
        let v = self.literal_ram(f);
        let at = Place { base: Base::Var(v), off, bit: None, idx: None, dbit: None, ty: Ty::Int(8, false) };
        Ex::new(ExK::Addr(at), 16, false)
    }

    /// The data address for an expression that `literal_of` accepts: the same arithmetic on the copy.
    fn in_ram(&mut self, ex: &Ex) -> Ex {
        let base = match Self::pointer_base(ex).k {
            ExK::FlashAddr(f, n) => self.literal_address(f, n),
            _ => return conv(ex.clone(), 16, false),
        };
        Self::rebased(ex, &base)
    }

    /// The same for an expression that `literals_chosen` accepts. Which literal it is, or whether it is data, is only
    /// known when the program runs: the start of a literal becomes the start of its copy, and any other base (a data
    /// address, or null) keeps its low 16 bits. The offsets are applied after.
    fn chosen_in_ram(&mut self, ex: &Ex, literals: std::collections::BTreeSet<usize>) -> Ex {
        let var = |t: VarId, w: u8| Place { base: Base::Var(t), off: 0, bit: None, idx: None, dbit: None, ty: Ty::Int(w, false) };
        let (from, to) = (self.temp(24, false), self.temp(16, false));
        let (from, to) = (var(from, 24), var(to, 16));
        let load = |p: &Place, w: u8| Ex::new(ExK::Load(p.clone()), w, false);
        self.emit(St::Assign(from.clone(), Self::pointer_base(ex).clone()));
        self.emit(St::Assign(to.clone(), conv(load(&from, 24), 16, false)));
        for f in literals {
            let start = conv(Ex::new(ExK::FlashAddr(f, 0), 32, false), 24, false);
            let this = Ex::boolean(ExK::Cmp(CmpKind::Eq, Box::new(load(&from, 24)), Box::new(start)));
            let copy = self.literal_address(f, 0);
            let st = S { st: St::Assign(to.clone(), copy), span: self.span };
            self.emit(St::If(vec![(this, vec![st])], Vec::new()));
        }
        Self::rebased(ex, &load(&to, 16))
    }

    /// Conversions with a pointer on either side (C99 6.5.16.1, 6.3.2.3). `implicit` is an assignment, argument or return;
    /// a cast may do all of these.
    fn convert_ptr(&mut self, v: Val, to: &CTy, span: Span, implicit: bool) -> Option<Val> {
        // `nullptr_t` converts to any pointer type, to `_Bool` and to itself, and nothing but `nullptr_t` converts to it
        // (C23 6.3.2.4)
        if v.ty.is_nullptr() {
            if to.is_pointer() || *to == CTy::Bool {
                return Some(self.cv(to.clone(), 0));
            }
            self.err("E-TYPE", span, format!("cannot convert 'nullptr_t' to '{}'", to.name()));
            return None;
        }
        if to.is_nullptr() {
            self.err("E-TYPE", span, format!("cannot convert '{}' to 'nullptr_t': only nullptr does", v.ty.name()));
            return None;
        }
        if v.ty.is_fnptr() || to.is_fnptr() {
            return self.convert_fnptr(v, to, span, implicit);
        }
        match (&v.ty, to) {
            (CTy::Ptr(a, aq), CTy::Ptr(b, bq)) => {
                // C23 6.2.7: the same tag defined again with the same members, in another scope, is the same type
                let same_tag = self.opts.std == crate::pp::Std::C23 && matches!((&**a, &**b), (CTy::Agg(_), CTy::Agg(_))) && crate::ctype::compatible(a, b);
                if a != b && !same_tag && **a != CTy::Void && **b != CTy::Void && implicit {
                    let same_size_ints =
                        matches!((&**a, &**b), (CTy::Int(x, _, _), CTy::Int(y, _, _)) if x == y);
                    if same_size_ints {
                        self.diags.warn(
                            "W-PTR-SIGN",
                            span,
                            format!("'{}' and '{}' differ in signedness", v.ty.name(), to.name()),
                        );
                    } else {
                        self.err("E-TYPE", span, format!("cannot convert '{}' to '{}': the pointers point to different types", v.ty.name(), to.name()));
                        return None;
                    }
                } else if implicit && distinct(a, b) {
                    self.warn_distinct(&v.ty, to, span);
                }
                // a string literal given to a `char *` is ordinary C: its copy in RAM is what the pointer gets
                let unqualified = v.ty.is_generic() && !to.is_generic();
                let literal = unqualified && self.literal_of(&v.ex).is_some();
                let chosen = if unqualified && !literal { self.literals_chosen(&v.ex) } else { None };
                // `__func__` gets one too, but it is a `const` array, so it is warned about as any other would be
                let is_name = |f: &usize| self.func_names.values().any(|x| x == f);
                let named = literal && self.literal_of(&v.ex).as_ref().is_some_and(is_name)
                    || chosen.as_ref().is_some_and(|c| c.iter().any(is_name));
                let from_literal = (literal || chosen.is_some()) && !named;
                if implicit
                    && ((aq.is_const && !bq.is_const && !from_literal) || (aq.is_volatile && !bq.is_volatile))
                {
                    self.diags.warn(
                        "W-PTR-QUAL",
                        span,
                        format!(
                            "converting '{}' to '{}' discards a qualifier",
                            v.ty.name(),
                            to.name()
                        ),
                    );
                }
                // from here on the pointer reaches data memory only (`Lower::tables_wanted_in_ram`)
                if v.ty.is_generic() && v.k != Some(0) && !literal && chosen.is_none() && (!to.is_generic() || bq.space == Space::Ram && aq.space != Space::Ram) {
                    self.const_lost.insert(self.fid);
                }
                // `__rom` and `__ram`: refuse a target that is certainly in the other memory (a `const T *` that says nothing
                // may hold either, and is taken at the programmer's word)
                if implicit && v.k != Some(0) && bq.space != Space::Any {
                    let wrong = match bq.space {
                        Space::Rom => aq.space == Space::Ram || !v.ty.is_generic(),
                        _ => aq.space == Space::Rom || is_flash_address(&v.ex) || self.literal_of(&v.ex).is_some(),
                    };
                    if wrong {
                        let (word, memory) = if bq.space == Space::Rom { ("__rom", "program") } else { ("__ram", "data") };
                        self.err("E-TYPE", span, format!("'{word}': the pointer may only point into {memory} memory, and this address is not known to be there"));
                        return None;
                    }
                }
                let ex = match (v.ty.is_generic(), to.is_generic()) {
                    _ if v.k == Some(0) => konst(0, to.width(), false),
                    (false, true) => {
                        // the address is used twice (itself, and whether it is null) unless it names an object: one that
                        // is read from a volatile object or made by a call is read once, into a temporary
                        let ex = if names_an_object(&v.ex) || pure(&v.ex, &self.vars) {
                            v.ex.clone()
                        } else {
                            let t = self.temp(16, false);
                            let place = Place {
                                base: Base::Var(t),
                                off: 0,
                                bit: None,
                                idx: None,
                                dbit: None,
                                ty: Ty::Int(16, false),
                            };
                            self.emit(St::Assign(place.clone(), v.ex.clone()));
                            Ex::new(ExK::Load(place), 16, false)
                        };
                        generic_of_data(ex)
                    }
                    (true, false) if literal => self.in_ram(&v.ex),
                    (true, false) if chosen.is_some() => self.chosen_in_ram(&v.ex, chosen.unwrap_or_default()),
                    (true, false) => {
                        if is_flash_address(&v.ex) {
                            self.err("E-TYPE", span, format!("cannot convert '{}' to '{}': the address is in program memory, which a data pointer cannot reach", v.ty.name(), to.name()));
                            return None;
                        }
                        conv(v.ex.clone(), 16, false)
                    }
                    _ => v.ex.clone(),
                };
                Some(Val {
                    ty: to.clone(),
                    ex,
                    ..v
                })
            }
            (t, CTy::Ptr(..)) if t.is_integer() => {
                if v.k == Some(0) {
                    return Some(Val {
                        ty: to.clone(),
                        ex: Ex::konst(0, to.width(), false),
                        k: Some(0),
                        boolean: false,
                    });
                }
                if implicit {
                    self.diags.warn(
                        "W-PTR-INT",
                        span,
                        format!("an integer is converted to '{}' without a cast", to.name()),
                    );
                }
                // an integer made into a pointer is a data address, whatever the pointer's kind (as before generic pointers existed)
                let ex = conv(self.full(&v), 16, false);
                self.core_pointers |= const_value(&ex).is_none_or(|a| a & 0xFFFF < 0x2000);
                let ex = if to.is_generic() {
                    generic_of_data(ex)
                } else {
                    ex
                };
                Some(Val {
                    ty: to.clone(),
                    k: const_value(&ex),
                    ex,
                    boolean: false,
                })
            }
            (CTy::Ptr(..), t) if t.is_integer() => {
                if *t == CTy::Bool {
                    return Some(Val {
                        ty: CTy::Bool,
                        ex: self.truth(&v),
                        k: None,
                        boolean: false,
                    });
                }
                if implicit {
                    self.diags.warn(
                        "W-PTR-INT",
                        span,
                        format!("a pointer is converted to '{}' without a cast", to.name()),
                    );
                }
                if v.ty.is_generic() {
                    self.const_lost.insert(self.fid);
                }
                let ex = conv(v.ex, to.width(), to.signed());
                Some(Val {
                    ty: to.clone(),
                    k: const_value(&ex),
                    ex,
                    boolean: false,
                })
            }
            _ => {
                self.err(
                    "E-TYPE",
                    span,
                    format!("cannot convert '{}' to '{}'", v.ty.name(), to.name()),
                );
                None
            }
        }
    }

    /// Two pointer types that are used as one, because their targets share a representation, though C has them as two
    /// (6.2.7): it asks for a diagnostic, and the program is built as it is.
    fn warn_distinct(&mut self, a: &CTy, b: &CTy, span: Span) {
        let message = if a.name() == b.name() {
            let (x, y) = names_of_difference(a, b);
            format!("the pointed-to types have '{x}' in one and '{y}' in the other")
        } else {
            format!("'{}' and '{}' point to different types", a.name(), b.name())
        };
        self.diags.warn("W-PTR-TYPE", span, message);
    }

    /// Conversions of function pointers: between pointers of one type, by a cast to a pointer of any other function type
    /// (C99 6.3.2.3p8), from the constant 0 (null), to `_Bool`. A pointer holds a number that names a function, so it
    /// cannot be turned into an address or an integer. A cast keeps the number: the call that finds the function again is
    /// one through its own type, and through one whose result or parameters do not match it calls nothing (`dispatcher_for`).
    fn convert_fnptr(&mut self, v: Val, to: &CTy, span: Span, implicit: bool) -> Option<Val> {
        match (&v.ty, to) {
            (CTy::Ptr(a, _), CTy::Ptr(b, _)) if v.ty.is_fnptr() && to.is_fnptr() => {
                let same = matches!((&**a, &**b), (CTy::Func(x), CTy::Func(y))
                    if x.ret == y.ret && x.params == y.params && x.variadic == y.variadic);
                if !same && implicit {
                    self.err(
                        "E-TYPE",
                        span,
                        format!(
                            "cannot convert '{}' to '{}' without a cast: the functions have different types",
                            v.ty.name(),
                            to.name()
                        ),
                    );
                    return None;
                }
                if implicit && distinct(a, b) {
                    self.warn_distinct(&v.ty, to, span);
                }
                Some(Val {
                    ty: to.clone(),
                    ..v
                })
            }
            (t, CTy::Ptr(..)) if t.is_integer() && v.k == Some(0) => Some(self.cv(to.clone(), 0)),
            // `(void *)0`, as `NULL` and C23's `nullptr` are, is a null pointer constant too (6.3.2.3p3)
            (CTy::Ptr(a, _), CTy::Ptr(..)) if matches!(**a, CTy::Void) && !v.ty.is_fnptr() && v.k == Some(0) => {
                Some(self.cv(to.clone(), 0))
            }
            (CTy::Ptr(..), CTy::Bool) => Some(Val {
                ty: CTy::Bool,
                ex: self.truth(&v),
                k: None,
                boolean: false,
            }),
            _ => {
                self.err("E-TYPE", span, format!("cannot convert '{}' to '{}' (a function pointer is only a null or a pointer to a function)", v.ty.name(), to.name()));
                None
            }
        }
    }

    /// Assignment conversion (C99 6.5.16.1): the value of `v` for an object of type `to`.
    pub(crate) fn assign_conv(&mut self, v: Val, to: &CTy, span: Span) -> Option<Val> {
        self.convert(v, to, span, true)
    }

    // ---- constants ------------------------------------------------------------------------------

    /// An integer constant expression (C99 6.6): nothing may be emitted and the value must be known.
    pub(crate) fn const_expr(&mut self, e: &Expr) -> Option<Val> {
        self.const_val(e, false)
    }

    /// A constant expression for an initialiser, which may be floating.
    pub(crate) fn const_arith(&mut self, e: &Expr) -> Option<Val> {
        self.const_val(e, true)
    }

    fn const_val(&mut self, e: &Expr, floats: bool) -> Option<Val> {
        // C99 6.6p3; an assignment, `++`, `--` or a call is caught below by what it emits
        if has_comma(e)
            && let Some(sp) = self.evaluated_comma(e)
        {
            self.err(
                "E-CONST",
                sp,
                "a comma operator is not allowed in a constant expression",
            );
            return None;
        }
        let mark = self.cur.len();
        let v = self.rv(e)?;
        if self.cur.len() != mark {
            self.cur.truncate(mark);
            self.err(
                "E-CONST",
                e.span,
                "this expression has side effects, so it is not a constant",
            );
            return None;
        }
        if v.k.is_none() || !(v.ty.is_integer() || v.ty.is_bitint() || v.ty.is_ll() || floats && (v.ty.is_float() || v.ty.is_complex())) {
            let d = self
                .diags
                .error_with("E-CONST", e.span, "this expression is not a constant");
            d.help("a constant expression uses only literals, sizeof and operators");
            return None;
        }
        Some(v)
    }

    /// Whether `e` is no constant expression only because of a comma operator it evaluates.
    pub(crate) fn not_constant_for_comma(&mut self, e: &Expr) -> bool {
        has_comma(e) && self.evaluated_comma(e).is_some()
    }

    /// A comma operator `e` would evaluate (C99 6.6p3 allows one only where it is not evaluated: in the operand of `sizeof`,
    /// the arm of a constant `?:` not taken, the right of `&&` or `||` decided by the left, an association `_Generic` does not
    /// select).
    fn evaluated_comma(&mut self, e: &Expr) -> Option<Span> {
        let known = |l: &mut Self, c: &Expr| l.quietly(|l| l.const_expr(c)).and_then(|v| v.k);
        match &e.k {
            ExprK::Comma(..) => Some(e.span),
            ExprK::Int(..)
            | ExprK::Float(..)
            | ExprK::Char(_)
            | ExprK::WChar(..)
            | ExprK::Char8(_)
            | ExprK::Nullptr
            | ExprK::BitIntLit(..)
            | ExprK::Str(_)
            | ExprK::Str8(_)
            | ExprK::FuncName(_)
            | ExprK::WStr(..)
            | ExprK::Ident(_)
            | ExprK::SizeofExpr(_)
            | ExprK::SizeofType(_)
            | ExprK::AlignofType(_)
            | ExprK::CompoundLit(..) => None,
            ExprK::Generic(c, assocs) => {
                let pick = self.quietly(|l| l.generic_pick(c, assocs, e.span))?;
                self.evaluated_comma(pick)
            }
            ExprK::Cond(c, a, b) => {
                if let Some(s) = self.evaluated_comma(c) {
                    return Some(s);
                }
                match known(self, c) {
                    Some(0) => self.evaluated_comma(b),
                    Some(_) => self.evaluated_comma(a),
                    None => self.evaluated_comma(a).or_else(|| self.evaluated_comma(b)),
                }
            }
            ExprK::Binary(op @ (BinOp::LogAnd | BinOp::LogOr), a, b) => {
                if let Some(s) = self.evaluated_comma(a) {
                    return Some(s);
                }
                match known(self, a) {
                    Some(0) if *op == BinOp::LogAnd => None,
                    Some(k) if k != 0 && *op == BinOp::LogOr => None,
                    _ => self.evaluated_comma(b),
                }
            }
            ExprK::Unary(_, x)
            | ExprK::PreInc(x)
            | ExprK::PreDec(x)
            | ExprK::PostInc(x)
            | ExprK::PostDec(x)
            | ExprK::Member(x, ..)
            | ExprK::Cast(_, x) => self.evaluated_comma(x),
            ExprK::Binary(_, a, b) | ExprK::Assign(_, a, b) | ExprK::Index(a, b) => {
                self.evaluated_comma(a).or_else(|| self.evaluated_comma(b))
            }
            ExprK::Call(f, args) => std::iter::once(&**f)
                .chain(args)
                .find_map(|x| self.evaluated_comma(x)),
        }
    }

    /// The type an expression has, without keeping anything it emitted.
    pub(crate) fn type_of(&mut self, e: &Expr) -> Option<CTy> {
        match &e.k {
            ExprK::Generic(c, assocs) => {
                let pick = self.generic_pick(c, assocs, e.span)?;
                return self.type_of(pick);
            }
            ExprK::CompoundLit(t, init) => {
                let (ty, _) = self.resolve(&t.spec, &t.decl)?;
                return match ty {
                    CTy::Array(el, Len::Unknown) => {
                        let n = self.infer_len(&el, init)?;
                        Some(CTy::Array(el, Len::Known(n)))
                    }
                    t => Some(t),
                };
            }
            _ => {}
        }
        if let ExprK::Str(b) | ExprK::Str8(b) | ExprK::FuncName(b) = &e.k {
            return Some(CTy::Array(
                Box::new(CTy::string_elem(self.opts.unsigned_char, matches!(e.k, ExprK::Str8(_)))),
                Len::Known(b.len() as u32 + 1),
            ));
        }
        if let ExprK::WStr(u, k) = &e.k {
            return Some(CTy::Array(Box::new(wide_ty(*k)), Len::Known(u.len() as u32 + 1)));
        }
        let mark = self.cur.len();
        // sizeof does not evaluate its operand, so it must not count as a call either
        let called: Vec<bool> = self.fsyms.iter().map(|f| f.called).collect();
        let edges = self.call_edges.len();
        let va_marks = self.va_ptrs.len();
        // an object is looked at as an lvalue (an array stays an array); an enumeration constant is an `int` value
        let enum_const = matches!(&e.k, ExprK::Ident(n) if matches!(self.lookup(n), Some(Sym::EnumConst(..))));
        let t = if !enum_const
            && matches!(
                e.k,
                ExprK::Ident(_) | ExprK::Index(..) | ExprK::Member(..) | ExprK::Unary(UnOp::Deref, _)
            )
        {
            self.lval(e).and_then(|l| {
                if l.bits.is_some() {
                    self.err(
                        "E-TYPE",
                        e.span,
                        format!("'sizeof' of the bit-field '{}'", l.name),
                    );
                    None
                } else {
                    Some(l.ty)
                }
            })
        } else {
            self.rv(e).map(|v| v.ty)
        };
        self.cur.truncate(mark);
        for (f, c) in self.fsyms.iter_mut().zip(called) {
            f.called = c;
        }
        self.call_edges.truncate(edges);
        self.va_ptrs.truncate(va_marks);
        t
    }

    // ---- ordering -------------------------------------------------------------------------------

    /// Lowers the expressions in order. When a later one emits statements, the earlier values are copied first,
    /// so they are read before those statements run (a side effect on the right never changes what the left reads).
    pub(crate) fn ordered(&mut self, es: &[&Expr]) -> Option<Vec<Val>> {
        let mut vals: Vec<Val> = Vec::new();
        for e in es {
            let mark = self.cur.len();
            let v = self.rv(e)?;
            if self.cur.len() > mark {
                let mut at = mark;
                for pv in vals.iter_mut() {
                    self.freeze_val(pv, &mut at);
                }
            }
            vals.push(v);
        }
        Some(vals)
    }

    /// Computes the arguments of a `printf` or `sprintf` now, in order. A value that reads nothing and calls nothing (a
    /// constant, the address of an object or of a literal) is left as it is, and so is one already in a temporary.
    fn freeze_args(&mut self, vals: &mut [Val]) {
        let mut taken: Vec<VarId> = Vec::new();
        for v in vals {
            if v.k.is_some() || v.ty == CTy::Void {
                continue;
            }
            if v.ty.is_wide() {
                let src = self.ll_place(v, self.span);
                if !self.is_temporary(&src) {
                    let lv = LVal {
                        loc: Loc::Var(self.pf_temp(64, false, &mut taken)),
                        off: 0,
                        idx: None,
                        ty: v.ty.clone(),
                        q: Quals::default(),
                        name: "(printf argument)".into(),
                        bits: None,
                    };
                    let dst = self.ll_place_pub(&lv);
                    self.emit(St::Copy { dst, src, bytes: 8 });
                    *v = self.ll_val(&lv);
                }
            } else if !fixed(&v.ex) && !matches!(&v.ex.k, ExK::Load(p) if self.is_temporary(p)) {
                let (w, s) = (v.ex.w, v.ex.signed);
                let t = self.pf_temp(w, s, &mut taken);
                let place = Place { base: Base::Var(t), off: 0, bit: None, idx: None, dbit: None, ty: Ty::Int(w, s) };
                self.emit(St::Assign(place.clone(), v.ex.clone()));
                v.ex = Ex::new(ExK::Load(place), w, s);
            }
        }
    }

    /// A temporary of `w` bits for a `printf` argument that this call does not use yet.
    fn pf_temp(&mut self, w: u8, signed: bool, taken: &mut Vec<VarId>) -> VarId {
        let free = self.pf_temps.iter().find(|t| (t.0, t.1, t.2) == (self.fid, w, signed) && !taken.contains(&t.3));
        let t = match free {
            Some(t) => t.3,
            None => {
                let t = if w == 64 { self.temp_agg(&CTy::ll(signed)) } else { self.temp(w, signed) };
                // not "(temporary)", which is written once
                self.vars[t].name = "(printf argument)".into();
                self.pf_temps.push((self.fid, w, signed, t));
                t
            }
        };
        taken.push(t);
        t
    }

    /// Copies a value computed earlier into a temporary, before the statement at `at`, which moves past the copy.
    pub(crate) fn freeze_val(&mut self, v: &mut Val, at: &mut usize) {
        if v.k.is_some() || v.ty == CTy::Void {
            return;
        }
        if v.ty.is_wide() {
            let place = self.ll_place(v, self.span);
            if self.is_temporary(&place) {
                return;
            }
            let held = v.clone();
            let (copy, st) = self.capture(|l| {
                let t = l.ll_temp(&held.ty);
                let (dst, src) = (l.ll_place_pub(&t), l.ll_place(&held, l.span));
                l.emit(St::Copy { dst, src, bytes: 8 });
                l.ll_val(&t)
            });
            for s in st {
                self.cur.insert(*at, s);
                *at += 1;
            }
            *v = copy;
        } else {
            self.freeze_ex(&mut v.ex, at);
        }
    }

    /// A whole compiler temporary: written once, where it was made, so nothing after that changes it.
    fn is_temporary(&self, p: &Place) -> bool {
        p.idx.is_none() && matches!(p.base, Base::Var(v) if self.vars[v].name == "(temporary)")
    }

    fn freeze_ex(&mut self, ex: &mut Ex, at: &mut usize) {
        if matches!(ex.k, ExK::Const(_)) || matches!(&ex.k, ExK::Load(p) if self.is_temporary(p)) {
            return;
        }
        let (w, s) = (ex.w, ex.signed);
        let t = self.temp(w, s);
        let place = Place {
            base: Base::Var(t),
            off: 0,
            bit: None,
            idx: None,
            dbit: None,
            ty: Ty::Int(w, s),
        };
        let st = S {
            st: St::Assign(place.clone(), ex.clone()),
            span: self.span,
        };
        self.cur.insert(*at, st);
        *at += 1;
        *ex = Ex::new(ExK::Load(place), w, s);
    }

    /// Copies the run-time part of an lvalue's address into a temporary, before the statement at `at`.
    pub(crate) fn freeze_lval(&mut self, lv: &mut LVal, at: usize) {
        if let Some(i) = &lv.idx
            && const_value(i).is_none()
        {
            let t = self.temp(16, false);
            let place = Place {
                base: Base::Var(t),
                off: 0,
                bit: None,
                idx: None,
                dbit: None,
                ty: Ty::Int(16, false),
            };
            let st = S {
                st: St::Assign(place.clone(), i.clone()),
                span: self.span,
            };
            self.cur.insert(at, st);
            lv.idx = Some(Ex::new(ExK::Load(place), 16, false));
        }
    }

    /// For an lvalue that is read and then written (`a[i] += x`, `a[i]++`, a bit-field): C works its address out once, so an
    /// index that may differ the second time (a volatile one) is read into a temporary here.
    fn settle_index(&mut self, lv: &mut LVal) {
        if lv.idx.as_ref().is_some_and(|i| !backend::ir::reread_safe(&self.vars, i)) {
            self.freeze_lval(lv, self.cur.len());
        }
    }

    // ---- lvalues --------------------------------------------------------------------------------

    pub(crate) fn place_of(&self, lv: &LVal) -> Place {
        let base = match &lv.loc {
            Loc::Var(v) => Base::Var(*v),
            Loc::Flash(f) => Base::Flash(*f),
            Loc::Abs(a, n) => Base::Abs {
                addr: *a,
                name: n.clone(),
            },
            Loc::Deref(v) => Base::Ptr(*v),
            // reads of these go through `read`; they are const, so nothing is stored through them
            Loc::DerefGen(_) => {
                unreachable!("a place through a generic pointer is only read, by `read`")
            }
            Loc::Rom(_) => unreachable!("a use of an object in program memory is a place through a generic pointer"),
            // reads and writes of these go through `read`, `assign` and `incdec`: anything else is not supported
            Loc::Eeprom(_) => {
                self.ee_misuse.set(Some(self.span));
                Base::Abs { addr: 0, name: "__eeprom".into() }
            }
        };
        Place {
            base,
            off: lv.off,
            bit: None,
            idx: lv.idx.clone().map(Box::new),
            dbit: None,
            ty: lv.ty.ir(),
        }
    }

    pub(crate) fn read(&mut self, lv: &LVal, span: Span) -> Option<Val> {
        if matches!(lv.loc, Loc::Eeprom(_)) && !matches!(lv.ty, CTy::Array(..)) {
            let (ram, _) = self.ee_begin(lv, true, span)?;
            return self.read(&ram, span);
        }
        if let CTy::Array(el, _) = &lv.ty {
            // C99 6.3.2.1p3: an array used as a value is the address of its first element
            let ex = self.addr_of(lv, span)?;
            return Some(Val {
                ty: CTy::Ptr(
                    el.clone(),
                    Quals {
                        is_restrict: false,
                        ..lv.q
                    },
                ),
                ex,
                k: None,
                boolean: false,
            });
        }
        if lv.ty.is_wide() && lv.bits.is_none() {
            if let Loc::DerefGen(v) = lv.loc {
                return self.read_generic(v, lv, span);
            }
            return self.ll_load(lv, span);
        }
        if matches!(lv.ty, CTy::Agg(_)) {
            self.err("E-TYPE", span, format!("'{}' is not a number or a pointer, so it cannot be used here: a structure or union can be assigned, passed, returned and given to '?:', and its members read with '.' or '->'", lv.ty.name()));
            return None;
        }
        if let Loc::DerefGen(v) = lv.loc {
            let Some((shift, width)) = lv.bits else {
                return self.read_generic(v, lv, span);
            };
            // a bit-field of a structure in either kind of memory: its bytes are read whole, then cut
            let mut val = self.read_generic(
                v,
                &LVal {
                    bits: None,
                    ty: CTy::Int(field_storage(shift, width), false, Kind::Std),
                    ..lv.clone()
                },
                span,
            )?;
            val.ex = cut_bits(val.ex, shift, width, lv.ty.signed());
            return Some(self.field_value(lv, width, val.ex));
        }
        if let Some((shift, width)) = lv.bits {
            let ex = self.load_bits(lv, shift, width);
            return Some(self.field_value(lv, width, ex));
        }
        let place = self.place_of(lv);
        let ex = Ex::new(ExK::Load(place), lv.ty.width(), lv.ty.signed());
        Some(Val {
            ty: lv.ty.clone(),
            ex,
            k: None,
            boolean: false,
        })
    }

    /// A single bit of a byte the back end addresses directly (`bsf`, `bcf`, `btfsc`): not one reached through a pointer or
    /// a run-time index.
    fn bit_place(&self, lv: &LVal, shift: u8, width: u8) -> Option<Place> {
        if width != 1 {
            return None;
        }
        let p = self.place_of(lv);
        if p.indirect() {
            return None;
        }
        Some(Place {
            bit: Some(shift),
            ty: Ty::Int(8, false),
            ..p
        })
    }

    /// The value read from a bit-field, `ex` (as `cut_bits` gives it), in the type such a value has.
    fn field_value(&self, lv: &LVal, width: u8, ex: Ex) -> Val {
        let ty = field_value_ty(&lv.ty, width);
        let ex = if ty == CTy::Bool { ex } else { conv(ex, ty.width(), ty.signed()) };
        Val {
            ty,
            ex,
            k: None,
            boolean: false,
        }
    }

    /// The bits of a bit-field: its bytes shifted down, cut to the width and, for a signed field, extended.
    fn load_bits(&self, lv: &LVal, shift: u8, width: u8) -> Ex {
        if !lv.ty.signed()
            && let Some(p) = self.bit_place(lv, shift, width)
        {
            return Ex::new(ExK::Load(p), 8, false);
        }
        let sw = field_storage(shift, width);
        let mut p = self.place_of(lv);
        p.ty = Ty::Int(sw, false);
        cut_bits(Ex::new(ExK::Load(p), sw, false), shift, width, lv.ty.signed())
    }

    /// Stores `val` (any width; the low bits are kept) into a bit-field, leaving its neighbours in its bytes as they were.
    pub(crate) fn store_bits(&mut self, lv: &LVal, shift: u8, width: u8, val: Ex) {
        if let Some(p) = self.bit_place(lv, shift, width) {
            let val = conv(val, 8, false);
            let v = if const_value(&val).is_some() {
                val
            } else {
                Ex::new(ExK::Bin(BinKind::And, Box::new(val), Box::new(konst(1, 8, false))), 8, false)
            };
            self.emit(St::Assign(p, v));
            return;
        }
        let sw = field_storage(shift, width);
        let all = (1i128 << sw) - 1;
        let m = (1i128 << width) - 1;
        let val = conv(val, sw, false);
        let bin = |op, a: Ex, b: Ex| Ex::new(ExK::Bin(op, Box::new(a), Box::new(b)), sw, false);
        let mut p = self.place_of(lv);
        p.ty = Ty::Int(sw, false);
        if width == sw {
            self.emit(St::Assign(p, val));
            return;
        }
        let old = Ex::new(ExK::Load(p.clone()), sw, false);
        let keep = bin(BinKind::And, old, konst(!(m << shift) & all, sw, false));
        let put = match const_value(&val) {
            Some(k) => konst((k & m) << shift, sw, false),
            None => {
                let v = bin(BinKind::And, val, konst(m, sw, false));
                if shift > 0 {
                    bin(BinKind::Shl, v, konst(i128::from(shift), 8, false))
                } else {
                    v
                }
            }
        };
        self.emit(St::Assign(p, bin(BinKind::Or, keep, put)));
    }

    /// A read through a generic pointer: bit 23 set is data memory (read through the pointer as for a `T *`), clear is
    /// program memory (TBLPTR is pointed at the address and the bytes are read one by one).
    fn read_generic(&mut self, v: VarId, lv: &LVal, span: Span) -> Option<Val> {
        let n = lv.ty.size()?;
        let (w, s) = (lv.ty.width(), lv.ty.signed());
        self.span = span;
        let addr = self.addr_of(lv, span)?;
        let at = self.temp(24, false);
        let at_place = Place {
            base: Base::Var(at),
            off: 0,
            bit: None,
            idx: None,
            dbit: None,
            ty: Ty::Int(24, false),
        };
        self.emit(St::Assign(at_place.clone(), addr));
        let at_ex = Ex::new(ExK::Load(at_place), 24, false);
        let ll = lv.ty.is_wide();
        let out = if ll {
            let Loc::Var(t) = self.ll_temp(&lv.ty).loc else {
                unreachable!()
            };
            t
        } else {
            self.temp(w, s)
        };
        let out_place = |off: u32, ty: Ty| Place {
            base: Base::Var(out),
            off,
            bit: None,
            idx: None,
            dbit: None,
            ty,
        };
        // data memory: the low 16 bits are the address
        let lo = self.temp(16, false);
        let lo_place = Place {
            base: Base::Var(lo),
            off: 0,
            bit: None,
            idx: None,
            dbit: None,
            ty: Ty::Int(16, false),
        };
        let from = Place {
            base: Base::Ptr(lo),
            off: 0,
            bit: None,
            idx: None,
            dbit: None,
            ty: lv.ty.ir(),
        };
        let data = vec![
            S {
                st: St::Assign(lo_place.clone(), conv(at_ex.clone(), 16, false)),
                span,
            },
            S {
                st: if ll {
                    St::Copy {
                        dst: out_place(0, lv.ty.ir()),
                        src: from,
                        bytes: 8,
                    }
                } else {
                    St::Assign(out_place(0, lv.ty.ir()), Ex::new(ExK::Load(from), w, s))
                },
                span,
            },
        ];
        // program memory
        let mut flash = vec![S {
            st: St::FlashSeekAt(at_ex.clone()),
            span,
        }];
        for i in 0..n {
            let byte = Ex::new(
                ExK::Load(Place {
                    base: Base::FlashNext(0),
                    off: 0,
                    bit: None,
                    idx: None,
                    dbit: None,
                    ty: Ty::Int(8, false),
                }),
                8,
                false,
            );
            flash.push(S {
                st: St::Assign(out_place(i, Ty::Int(8, false)), byte),
                span,
            });
        }
        if self.rom_ptrs.contains(&v) {
            // an object placed in program memory with `__at`: the address is known to be there
            for s in flash {
                self.emit(s.st);
            }
        } else {
            let is_data = Ex::boolean(ExK::Cmp(
                CmpKind::Ge,
                Box::new(at_ex),
                Box::new(konst(0x80_0000, 24, false)),
            ));
            self.emit(St::If(vec![(is_data, data)], flash));
        }
        if ll {
            let p = out_place(0, Ty::Int(8, false));
            return Some(Val {
                ty: lv.ty.clone(),
                ex: Ex::new(ExK::Addr(p), 16, false),
                k: None,
                boolean: false,
            });
        }
        let ex = Ex::new(ExK::Load(out_place(0, lv.ty.ir())), w, s);
        Some(Val {
            ty: lv.ty.clone(),
            ex,
            k: None,
            boolean: false,
        })
    }

    /// The address of an object named from a constant pointer, as `offsetof` writes it: `((T *)0)->member`, with further
    /// members and constant indexes. It is a constant, and no code makes it. `None` for anything else. The last value says
    /// that the address came from a pointer to `const`, so it is in the 24-bit form already.
    fn constant_address(&mut self, e: &Expr) -> Option<(i128, CTy, Quals, bool)> {
        let literal = |p: &Expr| matches!(&p.k, ExprK::Cast(_, x) if matches!(x.k, ExprK::Int(..)));
        let pointer = |l: &mut Self, p: &Expr| {
            let v = l.quietly(|l| l.rv(p))?;
            match v.ty {
                CTy::Ptr(t, q) => Some((v.k?, *t, q, q.is_const)),
                _ => None,
            }
        };
        match &e.k {
            ExprK::Member(b, name, arrow) => {
                let (at, ty, q, generic) = if !*arrow {
                    self.constant_address(b)?
                } else if literal(b) {
                    pointer(self, b)?
                } else {
                    return None;
                };
                let CTy::Agg(a) = ty else { return None };
                let (off, mty, mq, bits) = a.find(name)?;
                if bits.is_some() {
                    return None;
                }
                let q = Quals { is_const: q.is_const || mq.is_const, is_volatile: q.is_volatile || mq.is_volatile, ..q };
                Some((at + i128::from(off), mty, q, generic))
            }
            ExprK::Index(a, i) => {
                let (at, ty, q, generic) = self.constant_address(a)?;
                let CTy::Array(el, _) = ty else { return None };
                let k = self.quietly(|l| l.const_expr(i))?.k?;
                let size = i128::from(el.size()?);
                Some((at + k * size, *el, q, generic))
            }
            ExprK::Unary(UnOp::Deref, p) if literal(p) => pointer(self, p),
            // a `const` object placed with `__at` in program memory: its address is already a generic one (bit 23 clear)
            ExprK::Ident(n) => match self.lookup(n) {
                Some(Sym::Obj(Obj { loc: Loc::Rom(a), ty, q, .. })) => Some((i128::from(self.rom_address(*a)), ty.clone(), *q, true)),
                _ => None,
            },
            _ => None,
        }
    }

    /// The address of an lvalue as a 16-bit value. The object becomes volatile for every pass: any pointer may reach it
    /// from now on, so no value of it can be kept in a register or a copy (the conservative answer to the aliasing
    /// problem).
    pub(crate) fn addr_of(&mut self, lv: &LVal, span: Span) -> Option<Ex> {
        if matches!(lv.loc, Loc::Eeprom(_)) {
            self.err("E-UNSUPPORTED", span, format!("'{}' is in EEPROM: its address cannot be taken, and an array of it is used an element at a time", lv.name));
            return None;
        }
        if lv.bits.is_some() {
            self.err(
                "E-LVALUE",
                span,
                format!(
                    "the address of the bit-field '{}' is not defined (it is not a whole byte)",
                    lv.name
                ),
            );
            return None;
        }
        // an object with a const type is pointed at by a `const T *`, which is 24 bits wide
        let generic = lv.q.is_const;
        let add = |a: Ex, b: Ex, w: u8| {
            Ex::new(ExK::Bin(BinKind::Add, Box::new(a), Box::new(b)), w, false)
        };
        let base = match &lv.loc {
            Loc::Eeprom(_) => unreachable!("refused above"),
            Loc::Var(v) => {
                self.vars[*v].volatile = true;
                let place = Place {
                    base: Base::Var(*v),
                    off: lv.off,
                    bit: None,
                    idx: None,
                    dbit: None,
                    ty: Ty::Int(8, false),
                };
                Ex::new(ExK::Addr(place), 16, false)
            }
            Loc::Deref(v) => {
                let place = Place {
                    base: Base::Var(*v),
                    off: 0,
                    bit: None,
                    idx: None,
                    dbit: None,
                    ty: Ty::Int(16, false),
                };
                let p = Ex::new(ExK::Load(place), 16, false);
                if lv.off == 0 {
                    p
                } else {
                    add(p, konst(i128::from(lv.off), 16, false), 16)
                }
            }
            Loc::DerefGen(v) => {
                // already a generic address: the pointer plus the offsets
                let place = Place {
                    base: Base::Var(*v),
                    off: 0,
                    bit: None,
                    idx: None,
                    dbit: None,
                    ty: Ty::Int(24, false),
                };
                let mut p = Ex::new(ExK::Load(place), 24, false);
                if lv.off != 0 {
                    p = add(p, konst(i128::from(lv.off), 24, false), 24);
                }
                return Some(match &lv.idx {
                    None => p,
                    Some(i) => add(p, conv(i.clone(), 24, false), 24),
                });
            }
            // a register or an object placed with `__at`: its address is a constant of data memory
            Loc::Rom(_) => unreachable!("a use of an object in program memory is a place through a generic pointer"),
            Loc::Abs(a, _) => {
                self.core_pointers |= backend::ir::core_register(*a + lv.off, lv.ty.size().unwrap_or(1));
                konst(i128::from(*a + lv.off), 16, false)
            }
            Loc::Flash(f) => {
                // a constant table: its address in program memory has bit 23 clear
                let p = conv(Ex::new(ExK::FlashAddr(*f, lv.off), 32, false), 24, false);
                return Some(match &lv.idx {
                    None => p,
                    Some(i) => add(p, conv(i.clone(), 24, false), 24),
                });
            }
        };
        let sum = match &lv.idx {
            None => base,
            Some(i) => add(base, i.clone(), 16),
        };
        Some(if generic { generic_of_data(sum) } else { sum })
    }

    /// A dereference of a constant data address: warns when the part has no memory there. The mid-range parts map more
    /// than the banked memory above 0x2000, and the dsPIC33 maps program memory into data addresses: only what is
    /// certain to be missing is named.
    fn check_constant_target(&mut self, k: i128, pointee: &CTy, q: Quals, span: Span) {
        // a pointer to `const` holds a data address with bit 23 set, and without it an address of program memory
        let addr = if !q.is_const {
            k
        } else if k & 0x80_0000 != 0 {
            k & 0x3F_FFFF
        } else {
            return;
        };
        let known = match self.dev.device.family.as_str() {
            "pic18" => true,
            "pic16e" => addr < 0x2000,
            _ => false,
        };
        let (Ok(addr), Some(size)) = (u32::try_from(addr), pointee.size()) else { return };
        if known && q.space != Space::Rom && !self.in_data_memory(addr, size.max(1)) {
            self.diags.warn(
                "W-AT",
                span,
                format!("address {addr:#X} is used, where the {} has no RAM or register", self.dev.device.name),
            );
        }
    }

    /// The object a pointer value points to. A pointer variable is used in place; any other value goes through a temporary.
    fn deref_lval(&mut self, v: Val, span: Span) -> Option<LVal> {
        let CTy::Ptr(pointee, q) = v.ty.clone() else {
            self.err(
                "E-TYPE",
                span,
                format!("cannot dereference '{}': it is not a pointer", v.ty.name()),
            );
            return None;
        };
        if *pointee == CTy::Void {
            self.err("E-TYPE", span, "cannot dereference a 'void *'");
            return None;
        }
        if matches!(*pointee, CTy::Func(_)) {
            self.unsupported(span, "a pointer to a function");
            return None;
        }
        if let Some(k) = v.k {
            self.check_constant_target(k, &pointee, q, span);
        }
        self.note_number_address(&v);
        let direct = match &v.ex.k {
            ExK::Load(p)
                if p.off == 0 && p.idx.is_none() && p.bit.is_none() && p.dbit.is_none() =>
            {
                match p.base {
                    // only a variable that nothing else can change while the access is being made: not a global, not address-taken
                    Base::Var(x)
                        if !self.vars[x].volatile
                            && !self.vars[x].by_ref
                            && !matches!(self.vars[x].kind, VarKind::Global) =>
                    {
                        Some(x)
                    }
                    _ => None,
                }
            }
            _ => None,
        };
        let var = match direct {
            Some(x) => x,
            None => {
                let w = v.ty.width();
                let t = self.temp(w, false);
                let place = Place {
                    base: Base::Var(t),
                    off: 0,
                    bit: None,
                    idx: None,
                    dbit: None,
                    ty: Ty::Int(w, false),
                };
                self.span = span;
                self.emit(St::Assign(place, v.ex.clone()));
                t
            }
        };
        let loc = if v.ty.is_generic() {
            Loc::DerefGen(var)
        } else {
            Loc::Deref(var)
        };
        Some(LVal {
            loc,
            off: 0,
            idx: None,
            ty: *pointee,
            q,
            name: "*".into(),
            bits: None,
        })
    }

    /// A pointer that is moved, indexed or read through while its value is a number, `((volatile uint8_t *)0)[x]`: it names no
    /// object, so it may reach any register of the banked memory (`core_pointers`).
    fn note_number_address(&mut self, p: &Val) {
        if p.ty.is_pointer() && p.k.or_else(|| const_value(&p.ex)).is_some_and(|a| a & 0xFFFF < 0x2000) {
            self.core_pointers = true;
        }
    }

    /// The generic pointer value of program memory address `a`. The PIC16 reads program memory through its FSRs at the
    /// word address with bit 15 set.
    fn rom_address(&self, a: u32) -> u32 {
        if self.dev.device.family == "pic16e" { a | 0x8000 } else { a }
    }

    fn ident_lval(&mut self, name: &str, span: Span) -> Option<LVal> {
        match self.lookup(name).cloned() {
            Some(Sym::Obj(Obj { loc: Loc::Rom(a), ty, q, .. })) => {
                // `*(const T *)a`: a generic address with bit 23 clear is one of program memory
                let t = self.temp(24, false);
                let place = Place { base: Base::Var(t), off: 0, bit: None, idx: None, dbit: None, ty: Ty::Int(24, false) };
                self.span = span;
                self.emit(St::Assign(place, konst(i128::from(self.rom_address(a)), 24, false)));
                self.rom_ptrs.insert(t);
                Some(LVal { loc: Loc::DerefGen(t), off: 0, idx: None, ty, q, name: name.to_string(), bits: None })
            }
            Some(Sym::Obj(o)) => {
                self.use_of_obj(&o, name, span);
                Some(LVal {
                loc: o.loc,
                off: 0,
                idx: None,
                ty: o.ty,
                q: o.q,
                name: name.to_string(),
                bits: o.bits,
                })
            }
            Some(Sym::Func(_)) => {
                self.unsupported(
                    span,
                    &format!("using the function '{name}' as a value")
                );
                None
            }
            Some(Sym::Typedef(..)) => {
                self.err(
                    "E-DECL",
                    span,
                    format!("'{name}' is a type, not a variable"),
                );
                None
            }
            Some(Sym::EnumConst(..)) => {
                self.err(
                    "E-LVALUE",
                    span,
                    format!("'{name}' is an enumeration constant, not a variable"),
                );
                None
            }
            Some(Sym::Tag(_)) => None,
            // no name has this symbol: it is kept under a key of its own
            Some(Sym::Refused) | None => {
                if self.opts.sfr_fallback {
                    if let Some(s) = self.dev.sfr.iter().find(|s| s.name == name && (s.width == 8 || s.width == 16)) {
                        // the dsPIC33's registers are 16 bits wide
                        return Some(LVal {
                            loc: Loc::Abs(s.addr, s.name.clone()),
                            off: 0,
                            idx: None,
                            ty: CTy::Int(s.width as u8, false, Kind::Std),
                            q: Quals {
                                is_volatile: true,
                                ..Quals::default()
                            },
                            name: name.to_string(),
                            bits: None,
                        });
                    }
                    if let Some(j) = self
                        .dev
                        .joined
                        .iter()
                        .find(|j| j.name == name && j.bytes == 2)
                    {
                        return Some(LVal {
                            loc: Loc::Abs(j.addr, j.name.clone()),
                            off: 0,
                            idx: None,
                            ty: CTy::Int(16, false, Kind::Std),
                            q: Quals {
                                is_volatile: true,
                                ..Quals::default()
                            },
                            name: name.to_string(),
                            bits: None,
                        });
                    }
                }
                if let Some(a) = self.off_data.get(name).copied() {
                    let d = self.diags.error_with(
                        "E-UNSUPPORTED",
                        span,
                        format!("reading '{name}' (address {a:#X}, outside data memory) when it is not 'const'"),
                    );
                    d.help("declare it 'const', as Microchip's device headers do: a 'const' object placed with __at is read from program memory");
                    self.failed = true;
                    return None;
                }
                if self.refused(name) {
                    return None;
                }
                let near = self.nearest(name);
                let d = self
                    .diags
                    .error_with("E-DECL", span, format!("'{name}' is not declared"));
                if let Some(near) = near {
                    d.help(format!("did you mean '{near}'?"));
                }
                self.fail();
                None
            }
        }
    }

    /// The register `REG` when `base` is `REGbits`, a name nothing declares, and registers are found by name (the
    /// dsPIC33, whose device headers are not read): XC-DSC's `IFS0bits.T1IF` without the header.
    fn sfr_bits(&self, base: &Expr) -> Option<devdesc::Sfr> {
        let ExprK::Ident(n) = &base.k else { return None };
        if !self.opts.sfr_fallback || self.lookup(n).is_some() {
            return None;
        }
        let reg = n.strip_suffix("bits")?;
        self.dev.sfr.iter().find(|s| s.name == reg && (s.width == 8 || s.width == 16)).cloned()
    }

    /// `REGbits.FIELD`: the field of the device description, as a bit-field of the byte of the register it lies in (the
    /// layout the device headers give it). A field wider than a byte, or across two, has no such place: the register is
    /// written whole then.
    fn sfr_field_lval(&mut self, reg: &devdesc::Sfr, field: &str, span: Span) -> Option<LVal> {
        let Some(f) = reg.fields.iter().find(|f| f.name == field) else {
            let near = reg.fields.iter().map(|f| (edit_distance(field, &f.name), &f.name)).filter(|(d, _)| *d <= 2 && *d < field.len()).min();
            let d = self.diags.error_with("E-TYPE", span, format!("the register '{}' has no bit or field '{field}'", reg.name));
            if let Some((_, n)) = near {
                d.help(format!("did you mean '{n}'?"));
            }
            self.fail();
            return None;
        };
        if f.width > 8 || f.pos / 8 != (f.pos + f.width - 1) / 8 {
            self.unsupported(span, &format!("'{}bits.{field}' ({} bits from bit {}, not inside one byte): write the register, '{}'", reg.name, f.width, f.pos, reg.name));
            return None;
        }
        Some(LVal {
            loc: Loc::Abs(reg.addr, reg.name.clone()),
            off: u32::from(f.pos / 8),
            idx: None,
            ty: CTy::Int(8, false, Kind::Std),
            q: Quals {
                is_volatile: true,
                ..Quals::default()
            },
            name: format!("{}bits.{field}", reg.name),
            bits: Some((f.pos % 8, f.width)),
        })
    }

    fn nearest(&self, name: &str) -> Option<String> {
        let mut best: Option<(usize, String)> = None;
        for s in self.scopes.iter().rev() {
            for k in s.keys() {
                let d = edit_distance(name, k);
                if d <= 2 && d < name.len() && best.as_ref().is_none_or(|b| d < b.0) {
                    best = Some((d, k.clone()));
                }
            }
        }
        best.map(|b| b.1)
    }

    /// The type of an lvalue expression, or None when it is not one (nothing is reported).
    /// The type of the object `e` names, worked out the way a use would (nothing is emitted).
    pub(crate) fn lvalue_type_of(&mut self, e: &Expr) -> Option<CTy> {
        match &e.k {
            ExprK::CompoundLit(..) | ExprK::Generic(..) => self.type_of(e),
            _ => self.lvalue_type(e),
        }
    }

    fn lvalue_type(&self, e: &Expr) -> Option<CTy> {
        match &e.k {
            ExprK::Ident(n) => match self.lookup(n) {
                Some(Sym::Obj(o)) => Some(o.ty.clone()),
                _ => None,
            },
            ExprK::Member(b, n, arrow) => {
                if !*arrow && let Some(reg) = self.sfr_bits(b) {
                    return reg.fields.iter().any(|f| f.name == *n).then_some(CTy::Int(8, false, Kind::Std));
                }
                let t = if *arrow {
                    match self.lvalue_type(b)? {
                        CTy::Ptr(t, _) => *t,
                        _ => return None,
                    }
                } else {
                    self.lvalue_type(b)?
                };
                match t {
                    CTy::Agg(a) => a.find(n).map(|m| m.1),
                    _ => None,
                }
            }
            ExprK::Index(a, i) => {
                let t = self.lvalue_type(a).or_else(|| self.lvalue_type(i))?;
                match t {
                    CTy::Array(el, _) | CTy::Ptr(el, _) => Some(*el),
                    _ => None,
                }
            }
            _ => None,
        }
    }

    pub(crate) fn lval(&mut self, e: &Expr) -> Option<LVal> {
        match &e.k {
            ExprK::Ident(n) => self.ident_lval(n, e.span),
            ExprK::Index(a, i) => {
                let indexable = |t: Option<CTy>| matches!(t, Some(CTy::Array(..) | CTy::Ptr(..)));
                // `i[a]` is `a[i]`: the operand of pointer or array type is the one indexed, whatever kind of expression it is
                let kind_of = |s: &mut Self, x: &Expr| s.lvalue_type(x).or_else(|| s.type_of(x));
                // working a type out reports what is wrong with the operand; using it again would report it again
                let errors = self.diags.error_count();
                let first = kind_of(self, a);
                let second = if indexable(first.clone()) { None } else { kind_of(self, i) };
                if self.diags.error_count() > errors {
                    return None;
                }
                let (arr, idx) = if !indexable(first) && indexable(second) {
                    (&**i, &**a)
                } else {
                    (&**a, &**i)
                };
                let arr_is_array = matches!(self.lvalue_type(arr), Some(CTy::Array(..)))
                    || matches!(arr.k, ExprK::CompoundLit(..) | ExprK::Generic(..))
                        && matches!(self.type_of(arr), Some(CTy::Array(..)));
                let (mut base, elem, n) = if arr_is_array {
                    let base = self.lval(arr)?;
                    let CTy::Array(elem, n) = base.ty.clone() else {
                        unreachable!()
                    };
                    (base, elem, n)
                } else {
                    // a pointer: `p[i]` is `*(p + i)`; the element count is not known
                    let pv = self.rv(arr)?;
                    let CTy::Ptr(elem, _) = pv.ty.clone() else {
                        self.err(
                            "E-TYPE",
                            e.span,
                            format!(
                                "'{}' is not an array or a pointer and cannot be indexed",
                                pv.ty.name()
                            ),
                        );
                        return None;
                    };
                    if matches!(*elem, CTy::Void | CTy::Func(_)) {
                        self.err(
                            "E-TYPE",
                            e.span,
                            format!("cannot index a pointer to '{}'", elem.name()),
                        );
                        return None;
                    }
                    (self.deref_lval(pv, arr.span)?, elem, Len::Unknown)
                };
                let through_ptr = matches!(base.loc, Loc::Deref(_) | Loc::DerefGen(_));
                let esz = elem.bytes()?;
                // a size found at run time: no offset is folded, and the index is scaled by the variable
                let fixed = match esz {
                    Bytes::Const(n) => Some(n),
                    Bytes::Var(_) => None,
                };
                let mark = self.cur.len();
                let iv = self.rv(idx)?;
                let iv = self.narrow_ll(iv, idx.span)?;
                if self.cur.len() > mark {
                    self.freeze_lval(&mut base, mark);
                }
                if !iv.ty.is_integer() {
                    self.err(
                        "E-TYPE",
                        idx.span,
                        format!("an array index must be an integer, not '{}'", iv.ty.name()),
                    );
                    return None;
                }
                if let Some((k, step)) = iv
                    .k
                    .zip(fixed)
                    .filter(|&(k, step)| !through_ptr || (0..=0x7FFF / i128::from(step.max(1))).contains(&k))
                {
                    if k < 0 {
                        self.err("E-INDEX", idx.span, format!("the index {k} is negative"));
                        return None;
                    }
                    let n = match n {
                        Len::Known(n) => Some(n),
                        _ => None,
                    };
                    if n.is_some_and(|n| k >= i128::from(n)) {
                        self.diags.warn(
                            "W-BOUNDS",
                            e.span,
                            format!(
                                "the index {k} is outside the array '{}'{}",
                                base.name,
                                n.map_or(String::new(), |n| format!(" of {n}"))
                            ),
                        );
                    }
                    let off = k * i128::from(step) + i128::from(base.off);
                    if off > 0xFFFF {
                        self.err(
                            "E-INDEX",
                            idx.span,
                            format!("the index {k} is far outside the array '{}'", base.name),
                        );
                        return None;
                    }
                    base.off = off as u32;
                } else {
                    let i16 = conv(self.full(&iv), 16, false);
                    let scaled = crate::vla::scaled(i16, esz, 16);
                    base.idx = Some(match base.idx.take() {
                        None => scaled,
                        Some(prev) => Ex::new(
                            ExK::Bin(BinKind::Add, Box::new(prev), Box::new(scaled)),
                            16,
                            false,
                        ),
                    });
                }
                base.ty = *elem;
                // an index that calls a routine is evaluated once, here, and not again at each use of the place
                if base.idx.as_ref().is_some_and(|i| i.has_call()) {
                    let ix = base.idx.take().unwrap();
                    let t = self.temp(16, false);
                    let place = Place {
                        base: Base::Var(t),
                        off: 0,
                        bit: None,
                        idx: None,
                        dbit: None,
                        ty: Ty::Int(16, false),
                    };
                    self.emit(St::Assign(place.clone(), ix));
                    base.idx = Some(Ex::new(ExK::Load(place), 16, false));
                }
                Some(base)
            }
            ExprK::Member(base, name, arrow) => {
                if !*arrow && let Some(reg) = self.sfr_bits(base) {
                    return self.sfr_field_lval(&reg, name, e.span);
                }
                let mut lv = if *arrow {
                    if let Some(t @ CTy::Agg(_)) = self.lvalue_type(base) {
                        self.err(
                            "E-TYPE",
                            e.span,
                            format!(
                                "'->' needs a pointer to a structure or union, not '{}' (use '.')",
                                t.name()
                            ),
                        );
                        return None;
                    }
                    let pv = self.rv(base)?;
                    if !matches!(&pv.ty, CTy::Ptr(t, _) if matches!(**t, CTy::Agg(_))) {
                        self.err(
                            "E-TYPE",
                            e.span,
                            format!(
                                "'->' needs a pointer to a structure or union, not '{}'",
                                pv.ty.name()
                            ),
                        );
                        return None;
                    }
                    self.deref_lval(pv, e.span)?
                } else {
                    self.lval(base)?
                };
                let CTy::Agg(agg) = lv.ty.clone() else {
                    self.err(
                        "E-TYPE",
                        e.span,
                        format!(
                            "'.{name}': '{}' is not a structure or union (use '->' for a pointer)",
                            lv.ty.name()
                        ),
                    );
                    return None;
                };
                if agg.def.borrow().is_none() {
                    self.err(
                        "E-TYPE",
                        e.span,
                        format!(
                            "'{}' is incomplete, so it has no member '{name}'",
                            lv.ty.name()
                        ),
                    );
                    return None;
                }
                let Some((off, mty, mq, mbits)) = agg.find(name) else {
                    if self.broken_aggs.contains(&agg.id) {
                        self.fail();
                        return None;
                    }
                    self.err(
                        "E-TYPE",
                        e.span,
                        format!("'{}' has no member '{name}'", lv.ty.name()),
                    );
                    return None;
                };
                // a member inherits the qualifiers of the object it is in
                lv.q = Quals {
                    is_const: lv.q.is_const || mq.is_const,
                    is_volatile: lv.q.is_volatile || mq.is_volatile,
                    is_restrict: false,
                    space: Space::Any,
                };
                lv.off += off;
                lv.ty = mty;
                lv.bits = mbits;
                lv.name = format!("{}.{name}", lv.name);
                Some(lv)
            }
            ExprK::Unary(UnOp::Deref, x) => {
                let pv = self.rv(x)?;
                self.deref_lval(pv, e.span)
            }
            // a call of a function that returns a structure: the result is in a temporary
            ExprK::Call(f, args) => self.call_lval(f, args, e.span),
            ExprK::Generic(c, assocs) => {
                let pick = self.generic_pick(c, assocs, e.span)?;
                self.lval(pick)
            }
            ExprK::CompoundLit(t, init) => self.compound_lval(t, init, e.span),
            // a structure that is the value of `?:`, `=` or `,`
            ExprK::Cond(c, a, b) => self.agg_cond(c, a, b, e.span),
            ExprK::Assign(None, l, r) => {
                let dst = self.assign_target(l)?;
                if !matches!(dst.ty, CTy::Agg(_)) || dst.ty.is_wide() {
                    self.err("E-LVALUE", e.span, "this expression is not an lvalue");
                    return None;
                }
                if !self.modifiable(&dst, l.span) {
                    return None;
                }
                // the right side is copied aside and from there into the left: the left's index is evaluated once
                let (dst, src) = self.agg_operands(dst, r)?;
                let value = self.agg_snapshot(&src, e.span)?;
                self.copy_object(&dst, &value, e.span)?;
                Some(value)
            }
            ExprK::Comma(a, b) => {
                self.effect(a);
                let src = self.lval(b)?;
                if !matches!(src.ty, CTy::Agg(_)) || src.ty.is_wide() {
                    self.err("E-LVALUE", e.span, "this expression is not an lvalue");
                    return None;
                }
                self.agg_snapshot(&src, e.span)
            }
            _ => {
                self.err("E-LVALUE", e.span, "this expression is not an lvalue");
                None
            }
        }
    }

    // ---- expressions ----------------------------------------------------------------------------

    /// An expression as a value. Trees deeper than `MAX_EXPR_DEPTH` (a chain of thousands of terms) are refused: the
    /// back end walks them recursively.
    pub(crate) fn rv(&mut self, e: &Expr) -> Option<Val> {
        self.rdepth += 1;
        let r = if self.rdepth > MAX_EXPR_DEPTH {
            self.err(
                "E-DEPTH",
                e.span,
                format!("this expression is nested more than {MAX_EXPR_DEPTH} levels deep"),
            );
            None
        } else {
            self.rv_inner(e)
        };
        self.rdepth -= 1;
        r
    }

    fn rv_inner(&mut self, e: &Expr) -> Option<Val> {
        let span = e.span;
        match &e.k {
            ExprK::BitIntLit(v, n, s) => Some(self.cv(CTy::BitInt(*n, *s), i128::from(*v))),
            ExprK::Int(v, unsigned, longs, decimal) => {
                self.int_literal(*v, *unsigned, *longs, *decimal, span)
            }
            ExprK::Float(v, kind) => Some(self.cv(CTy::Float(*kind), i128::from(flush(*v).to_bits()))),
            ExprK::Char(v) => {
                // a one-character constant has the value of that character as a `char`, which then has type int (C99 6.4.4.4p10)
                let k = if (0..=255).contains(v) && *v < 256 {
                    if self.opts.unsigned_char {
                        *v as i128
                    } else {
                        wrap(*v as i128, 8, true)
                    }
                } else {
                    i128::from(*v)
                };
                Some(self.cv(INT, k))
            }
            ExprK::Str(bytes) | ExprK::Str8(bytes) => {
                // a string literal is an array of `char` in program memory; used as a value it is a pointer to its first byte.
                // `u8"..."` is one of `char8_t`, which is `unsigned char` (C23)
                let mut data = bytes.clone();
                data.push(0);
                let ch = CTy::string_elem(self.opts.unsigned_char, matches!(e.k, ExprK::Str8(_)));
                Some(self.flash_string(data, ch))
            }
            ExprK::FuncName(name) => Some(self.func_name_value(name)),
            ExprK::WChar(v, k) => Some(self.cv(wide_ty(*k), i128::from(*v))),
            ExprK::Nullptr => Some(self.cv(CTy::nullptr_t(), 0)),
            ExprK::Char8(v) => Some(self.cv(CTy::Int(8, false, Kind::Std), i128::from(*v))),
            ExprK::WStr(units, k) => {
                // the same, with elements of 16 or 32 bits, least significant byte first
                let el = wide_ty(*k);
                let w = usize::from(el.width() / 8);
                let mut data = Vec::with_capacity((units.len() + 1) * w);
                for u in units.iter().chain(std::iter::once(&0)) {
                    data.extend_from_slice(&u.to_le_bytes()[..w]);
                }
                Some(self.flash_string(data, el))
            }
            ExprK::Ident(n) if matches!(self.lookup(n), Some(Sym::EnumConst(..))) => {
                let Some(Sym::EnumConst(k, ty)) = self.lookup(n).cloned() else {
                    unreachable!()
                };
                Some(self.cv(ty, k))
            }
            // a `constexpr` object (C23) read as a value is its constant
            ExprK::Ident(n) if matches!(self.lookup(n), Some(Sym::Obj(o)) if self.constexprs.contains_key(&o.span)) => {
                let Some(Sym::Obj(o)) = self.lookup(n) else {
                    unreachable!()
                };
                let (ty, k) = self.constexprs[&o.span].clone();
                Some(self.cv(ty, k))
            }
            // `s.m` of a `constexpr` structure (C23 6.6) is the constant it holds
            ExprK::Member(_, _, false) if self.constexpr_member(e).is_some() => {
                let (ty, k) = self.constexpr_member(e)?;
                Some(self.cv(ty, k))
            }
            ExprK::Ident(n) if matches!(self.lookup(n), Some(Sym::Func(_))) => {
                let Some(Sym::Func(id)) = self.lookup(n) else {
                    unreachable!()
                };
                let id = *id;
                self.use_of_func(id, n, e.span, false);
                Some(self.fn_value(id))
            }
            // a `const` array placed with `__at` in program memory, used as a value: the constant address of its first element,
            // already a generic one (bit 23 clear), so that it may initialise a static pointer
            ExprK::Ident(n) if matches!(self.lookup(n), Some(Sym::Obj(Obj { loc: Loc::Rom(_), ty: CTy::Array(..), .. }))) => {
                let Some(Sym::Obj(Obj { loc: Loc::Rom(a), ty: CTy::Array(el, _), q, .. })) = self.lookup(n).cloned() else {
                    unreachable!()
                };
                Some(Val {
                    ty: CTy::Ptr(el, Quals { is_restrict: false, ..q }),
                    ex: konst(i128::from(self.rom_address(a)), 24, false),
                    k: Some(i128::from(self.rom_address(a))),
                    boolean: false,
                })
            }
            ExprK::Ident(_) | ExprK::Index(..) | ExprK::Member(..) => {
                let lv = self.lval(e)?;
                self.read(&lv, span)
            }
            ExprK::Generic(c, assocs) => {
                let pick = self.generic_pick(c, assocs, span)?;
                self.rv(pick)
            }
            ExprK::CompoundLit(t, init) => {
                let lv = self.compound_lval(t, init, span)?;
                self.read(&lv, span)
            }
            ExprK::Unary(op, x) => self.unary(*op, x, span),
            ExprK::Binary(BinOp::LogAnd, a, b) => self.logical(true, a, b, span),
            ExprK::Binary(BinOp::LogOr, a, b) => self.logical(false, a, b, span),
            ExprK::Binary(op, a, b) => {
                let vs = self.ordered(&[a, b])?;
                let mut it = vs.into_iter();
                let (x, y) = (it.next()?, it.next()?);
                self.arith(*op, x, y, span)
            }
            ExprK::Assign(op, l, r) => self.assign(span, *op, l, r, true),
            ExprK::PreInc(x) => self.incdec(span, x, 1, false, true),
            ExprK::PreDec(x) => self.incdec(span, x, -1, false, true),
            ExprK::PostInc(x) => self.incdec(span, x, 1, true, true),
            ExprK::PostDec(x) => self.incdec(span, x, -1, true, true),
            ExprK::Cond(c, a, b) => self.conditional(c, a, b, span),
            ExprK::Comma(a, b) => {
                self.effect(a);
                self.rv(b)
            }
            ExprK::Call(f, args) => self.call(f, args, span, true),
            ExprK::Cast(t, x) => {
                // a cast may name a variably modified type: `(int (*)[n])p`
                let was = std::mem::replace(&mut self.vla_allowed, self.fid.is_some());
                let to = self.type_name(t);
                self.vla_allowed = was;
                let to = to?;
                let v = self.rv(x)?;
                if to == CTy::Void {
                    return Some(self.void_val());
                }
                self.convert(v, &to, span, false)
            }
            ExprK::SizeofExpr(x) => {
                let mut t = self.type_of(x)?;
                // C99 6.5.3.4p2: the operand of a variable length array type is evaluated, and its size is the one
                // that evaluation finds
                if t.is_vla() {
                    t = self.lval(x)?.ty;
                }
                self.size_of(&t, span)
            }
            ExprK::SizeofType(t) => {
                let was = std::mem::replace(&mut self.vla_allowed, self.fid.is_some());
                let r = self.type_name(t);
                self.vla_allowed = was;
                self.size_of(&r?, span)
            }
            ExprK::AlignofType(t) => {
                let ty = self.type_name(t)?;
                // an 8-bit core has no alignment requirements; the dsPIC33 aligns what is two bytes or more to a word
                let a = ty.align(self.dev.device.family == "dspic33");
                Some(self.cv(UINT, i128::from(a)))
            }
        }
    }

    /// The type a `_Generic` controlling expression has after lvalue conversion (C11 6.5.1.1p3): qualifiers dropped, an array
    /// or a function become a pointer. The expression is not evaluated.
    fn generic_ctrl_type(&mut self, e: &Expr) -> Option<CTy> {
        if let ExprK::Generic(c, assocs) = &e.k {
            let pick = self.generic_pick(c, assocs, e.span)?;
            return self.generic_ctrl_type(pick);
        }
        let (ty, q) = self.unevaluated(e)?;
        Some(match ty {
            CTy::Array(el, _) => CTy::Ptr(el, Quals { is_restrict: false, ..q }),
            CTy::Func(_) => CTy::Ptr(Box::new(ty), Quals::default()),
            t => t,
        })
    }

    /// The type and qualifiers of an expression that is not evaluated: no code is kept, no call counted. An array or a
    /// function keeps its own type.
    fn unevaluated(&mut self, e: &Expr) -> Option<(CTy, Quals)> {
        let mark = self.cur.len();
        let called: Vec<bool> = self.fsyms.iter().map(|f| f.called).collect();
        let edges = self.call_edges.len();
        let va_marks = self.va_ptrs.len();
        let is_obj = match &e.k {
            ExprK::Ident(n) => matches!(self.lookup(n), Some(Sym::Obj(_))),
            ExprK::Index(..) | ExprK::Member(..) | ExprK::Unary(UnOp::Deref, _) => true,
            _ => false,
        };
        let r = if is_obj {
            self.lval(e).map(|l| (l.ty, l.q))
        } else if let ExprK::Str(b) | ExprK::Str8(b) | ExprK::FuncName(b) = &e.k {
            // a literal is a `char` array, `__func__` a `const char` one
            Some((
                CTy::Array(
                    Box::new(CTy::string_elem(self.opts.unsigned_char, matches!(e.k, ExprK::Str8(_)))),
                    Len::Known(b.len() as u32 + 1),
                ),
                Quals { is_const: matches!(e.k, ExprK::FuncName(_)), ..Quals::default() },
            ))
        } else if let ExprK::WStr(u, k) = &e.k {
            Some((
                CTy::Array(Box::new(wide_ty(*k)), Len::Known(u.len() as u32 + 1)),
                Quals::default(),
            ))
        } else if let ExprK::CompoundLit(..) = &e.k {
            self.type_of(e).map(|t| (t, Quals::default()))
        } else if matches!(&e.k, ExprK::Ident(n) if matches!(self.lookup(n), Some(Sym::Func(_)))) {
            // a function designator has the function's own type, which `rv` has already turned into a pointer
            self.rv(e).map(|v| match v.ty {
                CTy::Ptr(f, _) if matches!(*f, CTy::Func(_)) => (*f, Quals::default()),
                t => (t, Quals::default()),
            })
        } else {
            self.rv(e).map(|v| (v.ty, Quals::default()))
        };
        self.cur.truncate(mark);
        for (f, c) in self.fsyms.iter_mut().zip(called) {
            f.called = c;
        }
        self.call_edges.truncate(edges);
        self.va_ptrs.truncate(va_marks);
        r
    }

    /// The type `typeof` and `typeof_unqual` name (C23 6.7.3.6): that of a type name, or of an expression, which is not
    /// evaluated. `typeof_unqual` drops the qualifiers.
    pub(crate) fn typeof_type(&mut self, arg: &TypeofArg, unqual: bool, span: Span) -> Option<(CTy, Quals)> {
        let (ty, q) = match arg {
            TypeofArg::Type(t) => self.resolve(&t.spec, &t.decl)?,
            // the type of an rvalue has no qualifiers, and an lvalue's are those of the object
            TypeofArg::Expr(e) => self.unevaluated(e)?,
            // an array or a function becomes a pointer, and the qualifiers of the top level are dropped (6.7.10p4)
            TypeofArg::Auto(e) => (self.generic_ctrl_type(e)?, Quals::default()),
        };
        if ty.is_vla() {
            self.err("E-UNSUPPORTED", span, "'typeof' of a variable length array type is not supported");
            return None;
        }
        Some((ty, if unqual { Quals::default() } else { Quals { is_restrict: false, ..q } }))
    }

    /// The expression a `_Generic` selects (C11 6.5.1.1). Types that share a representation, such as `short` and `int`, are
    /// told apart (`distinct`).
    fn generic_pick<'a>(
        &mut self,
        ctl: &Expr,
        assocs: &'a [GenericAssoc],
        span: Span,
    ) -> Option<&'a Expr> {
        fn norm(t: CTy) -> CTy {
            match t {
                CTy::Ptr(p, q) => CTy::Ptr(p, Quals { is_restrict: false, ..q }),
                t => t,
            }
        }
        let ctl_ty = norm(self.generic_ctrl_type(ctl)?);
        let mut seen: Vec<(CTy, Span, String)> = Vec::new();
        let mut default: Option<&'a Expr> = None;
        let mut chosen: Option<&'a Expr> = None;
        let mut ok = true;
        for a in assocs {
            let Some(tn) = &a.ty else {
                if default.is_some() {
                    self.err("E-GENERIC", a.span, "_Generic has more than one 'default'");
                    ok = false;
                }
                default = Some(&a.expr);
                continue;
            };
            let Some((ty, q)) = self.resolve(&tn.spec, &tn.decl) else {
                ok = false;
                continue;
            };
            if matches!(ty, CTy::Func(_)) || ty.size().is_none() && !ty.is_array() || ty.is_vm() {
                self.err(
                    "E-GENERIC",
                    a.span,
                    format!("an association of _Generic needs a complete object type, not '{}'", ty.name()),
                );
                ok = false;
                continue;
            }
            // the controlling type has no qualifiers, so a qualified association can never be chosen
            if q.is_const || q.is_volatile {
                continue;
            }
            let ty = norm(ty);
            if let Some((_, first, _)) = seen.iter().find(|(t, _, _)| *t == ty && !distinct(t, &ty)) {
                let d = self.diags.error_with(
                    "E-GENERIC",
                    a.span,
                    format!("two associations of _Generic name the same type '{}'", ty.name()),
                );
                d.note(*first, "the first one is here");
                self.failed = true;
                ok = false;
                continue;
            }
            seen.push((ty.clone(), a.span, ty.name()));
            if ty == ctl_ty && !distinct(&ty, &ctl_ty) {
                chosen = Some(&a.expr);
            }
        }
        if !ok {
            return None;
        }
        match chosen.or(default) {
            Some(e) => Some(e),
            None => {
                self.err(
                    "E-GENERIC",
                    span,
                    format!("no association of _Generic matches '{}' and there is no 'default'", ctl_ty.name()),
                );
                None
            }
        }
    }

    /// `(T){ ... }`: an unnamed object, declared under a name no program can write, initialised where the expression is
    /// evaluated (automatic) or at start-up (file scope), and used as the lvalue it is.
    fn compound_lval(&mut self, t: &TypeName, init: &Init, span: Span) -> Option<LVal> {
        let (ty, q) = self.resolve(&t.spec, &t.decl)?;
        if matches!(ty, CTy::Void | CTy::Func(_)) {
            self.err(
                "E-TYPE",
                span,
                format!("a compound literal cannot have type '{}'", ty.name()),
            );
            return None;
        }
        if self.is_broken(&ty) {
            self.fail();
            return None;
        }
        let name = self.unique("__cl".to_string());
        let errors = self.diags.error_count();
        let storage = match t.spec.storage {
            Storage::Static => Storage::Static,
            Storage::Register => Storage::Register,
            _ => Storage::None,
        };
        // `(constexpr T){...}` (C23 6.5.3.6): `const`, and every scalar in it a constant that its type holds exactly
        let mut constant = None;
        if t.spec.constexpr {
            if matches!(ty, CTy::Array(..) | CTy::Agg(_)) {
                constant = Some((None, self.constexpr_aggregate("a compound literal", span, &ty, q, Some(init))?));
            } else {
                let v = self.constexpr_value("a compound literal", span, &ty, q, Some(match init {
                    Init::List(items, _) if items.len() == 1 => &items[0].init,
                    i => i,
                }))?;
                constant = Some((Some((ty.clone(), v)), Vec::new()));
            }
        }
        self.declare_object(&name, span, ty, q, storage, Some(init));
        if self.diags.error_count() > errors {
            return None;
        }
        if let Some((scalar, leaves)) = constant
            && let Some(Sym::Obj(o)) = self.lookup(&name)
        {
            let at = o.span;
            match scalar {
                Some(c) => {
                    self.constexprs.insert(at, c);
                }
                None => {
                    self.constexpr_aggs.insert(at, leaves);
                }
            }
        }
        let mut lv = self.ident_lval(&name, span)?;
        lv.name = "a compound literal".to_string();
        Some(lv)
    }

    /// A string literal's bytes in program memory (one copy of equal literals) and the `const` pointer to them.
    fn flash_string(&mut self, data: Vec<u8>, elem: CTy) -> Val {
        let f = match self.str_lits.get(&data) {
            Some(f) => *f,
            None => {
                let f = self.flash_object(data.clone());
                self.str_lits.insert(data, f);
                f
            }
        };
        self.flash_pointer(f, elem)
    }

    fn flash_object(&mut self, bytes: Vec<u8>) -> usize {
        let asm = self.unique("C_STR".to_string());
        self.literals.insert(self.flash.len());
        self.flash.push(FlashObj {
            asm,
            bytes,
            alias: None,
            relocs: Vec::new(),
            held: Vec::new(),
            packed: false,
        });
        self.flash.len() - 1
    }

    /// The pointer to `const` that program-memory object `f` is used as.
    fn flash_pointer(&mut self, f: usize, elem: CTy) -> Val {
        let ex = conv(Ex::new(ExK::FlashAddr(f, 0), 32, false), 24, false);
        Val {
            ty: CTy::Ptr(
                Box::new(elem),
                Quals {
                    is_const: true,
                    ..Quals::default()
                },
            ),
            ex,
            k: None,
            boolean: false,
        }
    }

    /// `__func__`: a `static const char` array of its own (C99 6.4.2.2), apart from a literal of the same text, so that
    /// giving it to a `char *` can be told from giving one a literal.
    fn func_name_value(&mut self, name: &[u8]) -> Val {
        let mut data = name.to_vec();
        data.push(0);
        let f = match self.func_names.get(&data) {
            Some(f) => *f,
            None => {
                let f = self.flash_object(data.clone());
                self.func_names.insert(data, f);
                f
            }
        };
        self.flash_pointer(f, CTy::plain_char(!self.opts.unsigned_char))
    }

    fn size_of(&mut self, t: &CTy, span: Span) -> Option<Val> {
        match t.bytes() {
            Some(Bytes::Const(n)) => Some(self.cv(UINT, i128::from(n))),
            Some(Bytes::Var(v)) => {
                let place = Place {
                    base: Base::Var(v),
                    off: 0,
                    bit: None,
                    idx: None,
                    dbit: None,
                    ty: Ty::Int(16, false),
                };
                let ex = Ex::new(ExK::Load(place), 16, false);
                Some(self.mk(UINT, ex))
            }
            None => {
                self.err(
                    "E-TYPE",
                    span,
                    format!(
                        "sizeof applied to the incomplete or function type '{}'",
                        t.name()
                    ),
                );
                None
            }
        }
    }

    fn int_literal(
        &mut self,
        v: u64,
        unsigned: bool,
        longs: u8,
        decimal: bool,
        span: Span,
    ) -> Option<Val> {
        // C99 6.4.4.1: the first type in the list that holds the value
        let (ll, ull) = (CTy::ll(true), CTy::ll(false));
        let list: Vec<CTy> = match (unsigned, longs, decimal) {
            (false, 0, true) => vec![INT, LONG, ll],
            (false, 0, false) => vec![INT, UINT, LONG, ULONG, ll, ull],
            (true, 0, _) => vec![UINT, ULONG, ull],
            (false, 1, true) => vec![LONG, ll],
            (false, 1, false) => vec![LONG, ULONG, ll, ull],
            (true, 1, _) => vec![ULONG, ull],
            (false, _, true) => vec![ll],
            (false, _, false) => vec![ll, ull],
            (true, _, _) => vec![ull],
        };
        for t in &list {
            let (lo, hi) = range_of(t.width(), t.signed());
            if (v as i128) >= lo && (v as i128) <= hi {
                return Some(self.cv(t.clone(), v as i128));
            }
        }
        self.err("E-CONST", span, format!("the constant {v} is too large"));
        None
    }

    /// The value of a function's name: the pointer to it. Taking the address numbers the function (C99 6.3.2.1p4); the
    /// number is what the pointer holds, 0 being null.
    /// `[[deprecated]]` and `[[nodiscard]]` (C23 6.7.13.3, 6.7.13.4): a use of a deprecated function, and a call of a
    /// `nodiscard` one whose result is not used, are warned about.
    fn use_of_func(&mut self, id: FuncId, name: &str, span: Span, discarded: bool) {
        let Some(a) = self.attr_funcs.get(&id).cloned() else { return };
        if let Some(m) = &a.deprecated {
            self.diags.warn("W-DEPRECATED", span, deprecated_text(name, m));
        }
        if discarded && let Some(m) = &a.nodiscard {
            self.diags.warn("W-NODISCARD", span, nodiscard_text(name, m));
        }
    }

    fn use_of_obj(&mut self, o: &Obj, name: &str, span: Span) {
        if let Some(m) = self.attr_objs.get(&o.span).and_then(|a| a.deprecated.clone()) {
            self.diags.warn("W-DEPRECATED", span, deprecated_text(name, &m));
        }
    }

    pub(crate) fn fn_value(&mut self, id: FuncId) -> Val {
        let k = match self.fn_ids.iter().position(|&f| f == id) {
            Some(k) => k,
            None => {
                self.fn_ids.push(id);
                self.fn_ids.len() - 1
            }
        } + 1;
        if k > 255 {
            // the pointer is one byte holding the number: a 256th number would be 0, a null pointer
            self.unsupported(self.span, "taking the address of more than 255 functions (a function pointer is one byte)");
        }
        self.fsyms[id].called = true;
        if self.fsyms[id].ty.ret_or_param_is_agg() {
            self.unsupported(
                self.span,
                "the address of a function that takes or returns a structure"
            );
        }
        let ty = CTy::Ptr(
            Box::new(CTy::Func(self.fsyms[id].ty.clone())),
            Quals::default(),
        );
        self.cv(ty, k as i128)
    }

    fn unary(&mut self, op: UnOp, x: &Expr, span: Span) -> Option<Val> {
        match op {
            UnOp::Deref => {
                let pv = self.rv(x)?;
                // `*f` is the function designator again, which becomes the pointer (C99 6.3.2.1p4)
                if pv.ty.is_fnptr() {
                    return Some(pv);
                }
                let lv = self.deref_lval(pv, span)?;
                self.read(&lv, span)
            }
            UnOp::AddrOf if matches!(&x.k, ExprK::Ident(n) if matches!(self.lookup(n), Some(Sym::Func(_)))) => {
                self.rv(x)
            }
            UnOp::AddrOf if matches!(x.k, ExprK::Str(_) | ExprK::Str8(_) | ExprK::FuncName(_) | ExprK::WStr(..)) => {
                // `&"ab"`, and so `&__func__`: a pointer to the whole array
                let n = match &x.k {
                    ExprK::Str(b) | ExprK::Str8(b) | ExprK::FuncName(b) => b.len(),
                    ExprK::WStr(u, _) => u.len(),
                    _ => unreachable!(),
                } as u32 + 1;
                let v = self.rv(x)?;
                let CTy::Ptr(el, q) = v.ty.clone() else { unreachable!() };
                Some(Val { ty: CTy::Ptr(Box::new(CTy::Array(el, Len::Known(n))), q), ..v })
            }
            UnOp::AddrOf => {
                if let Some((at, ty, q, generic)) = self.constant_address(x) {
                    // a pointer to `const` is 24 bits wide; a data address in that form has bit 23 set, and null stays null
                    let at = if q.is_const && !generic && at != 0 { at | 0x80_0000 } else { at };
                    return Some(Val {
                        ty: CTy::Ptr(Box::new(ty), q),
                        ex: konst(at, if q.is_const { 24 } else { 16 }, false),
                        k: Some(at),
                        boolean: false,
                    });
                }
                // `&*p` is `p`, and `&a[i]` and `&x` are the addresses of those lvalues
                let lv = self.assign_target(x)?;
                if matches!(lv.loc, Loc::Var(v) if self.register_vars.contains(&v)) {
                    self.err("E-LVALUE", span, format!("the address of '{}' cannot be taken: it is declared register", lv.name));
                    return None;
                }
                let ex = self.addr_of(&lv, span)?;
                Some(Val {
                    ty: CTy::Ptr(Box::new(lv.ty.clone()), lv.q),
                    ex,
                    k: None,
                    boolean: false,
                })
            }
            UnOp::Not => {
                let v = self.rv(x)?;
                if !v.ty.is_scalar() {
                    self.err(
                        "E-TYPE",
                        span,
                        format!("'!' needs a number, not '{}'", v.ty.name()),
                    );
                    return None;
                }
                let t = self.truth(&v);
                Some(self.bool_val(not_b(t)))
            }
            UnOp::Neg | UnOp::Plus | UnOp::BitNot => {
                let v = self.rv(x)?;
                if v.ty.is_float() && op != UnOp::BitNot {
                    if op == UnOp::Plus {
                        return Some(v);
                    }
                    if let Some(k) = v.k {
                        return Some(self.cv(v.ty, i128::from(k as u32 ^ 0x8000_0000)));
                    }
                    let ex = Ex::new(
                        ExK::Bin(
                            BinKind::Xor,
                            Box::new(v.ex),
                            Box::new(konst(0x8000_0000, 32, false)),
                        ),
                        32,
                        false,
                    );
                    return Some(self.mk(v.ty, ex));
                }
                if v.ty.is_complex() && op != UnOp::BitNot {
                    return if op == UnOp::Plus { Some(v) } else { self.cx_neg(v, span) };
                }
                if v.ty.is_bitint() {
                    return if op == UnOp::Plus { Some(v) } else { self.bitint_unary(op == UnOp::Neg, v, span) };
                }
                if v.ty.is_ll() {
                    if op == UnOp::Plus {
                        return Some(v);
                    }
                    return self.ll_unary(op == UnOp::Neg, v, span);
                }
                if !v.ty.is_integer() {
                    self.err(
                        "E-TYPE",
                        span,
                        format!("this operator needs a number, not '{}'", v.ty.name()),
                    );
                    return None;
                }
                let pt = promote(&v.ty);
                let v = self.convert(v, &pt, span, false)?;
                if op == UnOp::Plus {
                    return Some(v);
                }
                if let Some(k) = v.k {
                    return Some(self.cv(pt, if op == UnOp::Neg { -k } else { !k }));
                }
                let e = Box::new(v.ex);
                let ex = Ex::new(
                    if op == UnOp::Neg {
                        ExK::Neg(e)
                    } else {
                        ExK::Com(e)
                    },
                    pt.width(),
                    pt.signed(),
                );
                Some(self.mk(pt, ex))
            }
        }
    }

    /// A 64-bit integer used to count objects (an index, a pointer offset): no object is further than 32 bits can say.
    fn narrow_ll(&mut self, v: Val, span: Span) -> Option<Val> {
        if v.ty.is_bitint() {
            return Some(self.demote(v));
        }
        if v.ty.is_ll() {
            let to = if v.ty.signed() { LONG } else { ULONG };
            self.convert(v, &to, span, false)
        } else {
            Some(v)
        }
    }

    /// The binary operators other than `&&` and `||`, on two values already computed.
    pub(crate) fn arith(&mut self, op: BinOp, a: Val, b: Val, span: Span) -> Option<Val> {
        if a.ty.is_bitint() || b.ty.is_bitint() {
            return self.bitint_arith(op, a, b, span);
        }
        if a.ty.is_pointer() || b.ty.is_pointer() {
            let a = self.narrow_ll(a, span)?;
            let b = self.narrow_ll(b, span)?;
            return self.ptr_arith(op, a, b, span);
        }
        if (a.ty.is_complex() || b.ty.is_complex()) && a.ty.is_arithmetic() && b.ty.is_arithmetic() {
            return self.cx_arith(op, a, b, span);
        }
        if (a.ty.is_float() || b.ty.is_float()) && a.ty.is_arithmetic() && b.ty.is_arithmetic() {
            return self.float_arith(op, a, b, span);
        }
        if (a.ty.is_ll() || b.ty.is_ll()) && a.ty.is_arithmetic() && b.ty.is_arithmetic() {
            return self.ll_arith(op, a, b, span);
        }
        if !a.ty.is_integer() || !b.ty.is_integer() {
            let t = if a.ty.is_integer() { &b.ty } else { &a.ty };
            self.err(
                "E-TYPE",
                span,
                format!(
                    "the operands of '{}' must be numbers, not '{}'",
                    opname(op),
                    t.name()
                ),
            );
            return None;
        }
        match op {
            BinOp::Shl | BinOp::Shr => self.shift(op, a, b, span),
            BinOp::Lt | BinOp::Gt | BinOp::Le | BinOp::Ge | BinOp::Eq | BinOp::Ne => {
                let ct = common(&a.ty, &b.ty);
                let (a, b) = (
                    self.convert(a, &ct, span, false)?,
                    self.convert(b, &ct, span, false)?,
                );
                if let (Some(x), Some(y)) = (a.k, b.k) {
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
                let ex = compare(cmpkind(op), a.ex, b.ex);
                Some(self.bool_val(ex))
            }
            _ => {
                let ct = common(&a.ty, &b.ty);
                let (a, b) = (
                    self.convert(a, &ct, span, false)?,
                    self.convert(b, &ct, span, false)?,
                );
                if let (Some(x), Some(y)) = (a.k, b.k) {
                    let r = match op {
                        BinOp::Add => Some(x + y),
                        BinOp::Sub => Some(x - y),
                        BinOp::Mul => Some(x * y),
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
                let ex = Ex::new(
                    ExK::Bin(binkind(op), Box::new(a.ex), Box::new(b.ex)),
                    ct.width(),
                    ct.signed(),
                );
                Some(Val {
                    ty: ct,
                    ex,
                    k: None,
                    boolean: false,
                })
            }
        }
    }

    /// `+`, `-` and the comparisons with a pointer operand (C99 6.5.6, 6.5.8, 6.5.9). Arithmetic is done in units of the
    /// pointee, in 16 bits; addresses compare as unsigned numbers.
    fn ptr_arith(&mut self, op: BinOp, a: Val, b: Val, span: Span) -> Option<Val> {
        let bad = |l: &mut Self, a: &Val, b: &Val| {
            l.err(
                "E-TYPE",
                span,
                format!(
                    "invalid operands to '{}': '{}' and '{}'",
                    opname(op),
                    a.ty.name(),
                    b.ty.name()
                ),
            );
            None
        };
        let elem_size = |l: &mut Self, t: &CTy| -> Option<Bytes> {
            let CTy::Ptr(e, _) = t else { return None };
            match e.bytes() {
                Some(n) => Some(n),
                None => {
                    l.err(
                        "E-TYPE",
                        span,
                        format!(
                            "arithmetic on a pointer to the incomplete or function type '{}'",
                            e.name()
                        ),
                    );
                    None
                }
            }
        };
        // the width of the address arithmetic: 16 bits, or 24 for a generic pointer
        let pw = if a.ty.is_pointer() {
            a.ty.width()
        } else {
            b.ty.width()
        };
        let scaled = |l: &mut Self, n: &Val, size: Bytes| -> Ex {
            if let (Some(k), Bytes::Const(size)) = (n.k, size) {
                // a constant count is folded: `p + 1` over `int`s is `p + 2`
                return konst(k * i128::from(size), pw, false);
            }
            let nw = conv(l.full(n), pw, false);
            crate::vla::scaled(nw, size, pw)
        };
        for p in [&a, &b] {
            self.note_number_address(p);
        }
        match op {
            BinOp::Add | BinOp::Sub => {
                if a.ty.is_pointer() && b.ty.is_integer() {
                    let size = elem_size(self, &a.ty)?;
                    let d = scaled(self, &b, size);
                    let ex = Ex::new(
                        ExK::Bin(
                            if op == BinOp::Add {
                                BinKind::Add
                            } else {
                                BinKind::Sub
                            },
                            Box::new(a.ex),
                            Box::new(d),
                        ),
                        pw,
                        false,
                    );
                    return Some(Val {
                        ty: a.ty,
                        ex,
                        k: None,
                        boolean: false,
                    });
                }
                if op == BinOp::Add && a.ty.is_integer() && b.ty.is_pointer() {
                    let size = elem_size(self, &b.ty)?;
                    let d = scaled(self, &a, size);
                    // `n + "abc"`: the pointer goes on the left, where `pointer_base` looks (a literal has no effects)
                    let (l, r) = if self.literal_of(&b.ex).is_some() || self.literals_chosen(&b.ex).is_some() { (b.ex, d) } else { (d, b.ex) };
                    let ex = Ex::new(
                        ExK::Bin(BinKind::Add, Box::new(l), Box::new(r)),
                        pw,
                        false,
                    );
                    return Some(Val {
                        ty: b.ty,
                        ex,
                        k: None,
                        boolean: false,
                    });
                }
                if op == BinOp::Sub && a.ty.is_pointer() && b.ty.is_pointer() {
                    if a.ty != b.ty
                        && !matches!((&a.ty, &b.ty), (CTy::Ptr(x, _), CTy::Ptr(y, _)) if x == y)
                    {
                        return bad(self, &a, &b);
                    }
                    if distinct(&a.ty, &b.ty) {
                        self.warn_distinct(&a.ty, &b.ty, span);
                    }
                    let size = elem_size(self, &a.ty)?;
                    let diff = conv(
                        Ex::new(
                            ExK::Bin(BinKind::Sub, Box::new(a.ex), Box::new(b.ex)),
                            pw,
                            false,
                        ),
                        16,
                        true,
                    );
                    let ex = if size == Bytes::Const(1) {
                        diff
                    } else {
                        let by = match size {
                            Bytes::Const(n) => konst(i128::from(n), 16, true),
                            Bytes::Var(v) => {
                                let place = Place { base: Base::Var(v), off: 0, bit: None, idx: None, dbit: None, ty: Ty::Int(16, true) };
                                Ex::new(ExK::Load(place), 16, true)
                            }
                        };
                        Ex::new(ExK::Bin(BinKind::Div, Box::new(diff), Box::new(by)), 16, true)
                    };
                    return Some(self.mk(INT, ex));
                }
                bad(self, &a, &b)
            }
            BinOp::Lt | BinOp::Gt | BinOp::Le | BinOp::Ge | BinOp::Eq | BinOp::Ne => {
                // two pointers of one type (or `void *`), or a pointer and a null pointer constant
                let (a, b) = match (a.ty.is_pointer(), b.ty.is_pointer()) {
                    (true, true) => {
                        let (CTy::Ptr(x, _), CTy::Ptr(y, _)) = (&a.ty, &b.ty) else {
                            unreachable!()
                        };
                        if (x != y || distinct(x, y)) && **x != CTy::Void && **y != CTy::Void && !a.ty.is_nullptr() && !b.ty.is_nullptr() {
                            self.diags.warn(
                                "W-PTR-CMP",
                                span,
                                format!(
                                    "comparison of distinct pointer types '{}' and '{}'",
                                    a.ty.name(),
                                    b.ty.name()
                                ),
                            );
                        }
                        (a, b)
                    }
                    (true, false) if b.k == Some(0) && b.ty.is_integer() => {
                        let t = a.ty.clone();
                        (a, self.convert(b, &t, span, false)?)
                    }
                    (false, true) if a.k == Some(0) && a.ty.is_integer() => {
                        let t = b.ty.clone();
                        (self.convert(a, &t, span, false)?, b)
                    }
                    _ => {
                        if !matches!(op, BinOp::Eq | BinOp::Ne) {
                            return bad(self, &a, &b);
                        }
                        self.diags.warn(
                            "W-PTR-INT",
                            span,
                            "a pointer is compared with an integer other than 0",
                        );
                        if a.ty.is_pointer() {
                            let t = a.ty.clone();
                            let o = self.convert(b, &t, span, false)?;
                            (a, o)
                        } else {
                            let t = b.ty.clone();
                            let o = self.convert(a, &t, span, false)?;
                            (o, b)
                        }
                    }
                };
                // a generic pointer (24 bits, bit 23 set for data memory) against a data pointer (16 bits): compare both as
                // generic, or the data pointer would lack the bit and always be the smaller
                let widen = |from: &Val, other: &Val| from.ty.is_pointer() && !from.ty.is_generic() && !from.ty.is_fnptr() && other.ty.is_generic();
                let (ea, eb) = match (widen(&a, &b), widen(&b, &a)) {
                    (true, _) => (generic_of_data(a.ex.clone()), b.ex.clone()),
                    (_, true) => (a.ex.clone(), generic_of_data(b.ex.clone())),
                    _ => (a.ex.clone(), b.ex.clone()),
                };
                let ex = Ex::boolean(ExK::Cmp(cmpkind(op), Box::new(ea), Box::new(eb)));
                Some(self.bool_val(ex))
            }
            _ => bad(self, &a, &b),
        }
    }

    fn shift(&mut self, op: BinOp, a: Val, b: Val, span: Span) -> Option<Val> {
        let pt = promote(&a.ty);
        let a = self.convert(a, &pt, span, false)?;
        if let Some(c) = b.k
            && (c < 0 || c >= i128::from(pt.width()))
        {
            self.diags.warn(
                "W-SHIFT",
                span,
                format!(
                    "the shift count {c} is outside 0..{} for '{}'",
                    pt.width() - 1,
                    pt.name()
                ),
            );
        }
        if let (Some(x), Some(c)) = (a.k, b.k) {
            // the same result the generated code gives: counts are taken as 8-bit unsigned values; shifting everything out gives 0 (or the sign)
            let c = c.rem_euclid(256);
            let r = if c >= i128::from(pt.width()) {
                if op == BinOp::Shr && x < 0 { -1 } else { 0 }
            } else if op == BinOp::Shl {
                x << c
            } else {
                x >> c
            };
            return Some(self.cv(pt, r));
        }
        let count = conv(self.full(&b), 8, false);
        let ex = Ex::new(
            ExK::Bin(binkind(op), Box::new(a.ex), Box::new(count)),
            pt.width(),
            pt.signed(),
        );
        Some(Val {
            ty: pt,
            ex,
            k: None,
            boolean: false,
        })
    }

    /// `&&` (`and`) and `||`: the right operand runs only when the left does not decide.
    fn logical(&mut self, and: bool, a: &Expr, b: &Expr, span: Span) -> Option<Val> {
        let av = self.rv(a)?;
        if !av.ty.is_scalar() {
            self.err(
                "E-TYPE",
                a.span,
                format!(
                    "'{}' needs numbers, not '{}'",
                    if and { "&&" } else { "||" },
                    av.ty.name()
                ),
            );
            return None;
        }
        let ac = self.truth(&av);
        let (bv, bpre) = self.capture(|l| l.rv(b));
        let bv = bv?;
        if !bv.ty.is_scalar() {
            self.err(
                "E-TYPE",
                b.span,
                format!(
                    "'{}' needs numbers, not '{}'",
                    if and { "&&" } else { "||" },
                    bv.ty.name()
                ),
            );
            return None;
        }
        let bc = self.truth(&bv);
        if let Some(k) = const_value(&ac) {
            // the left operand decides, or the result is the right one
            let decided = (k == 0) == and;
            if decided {
                return Some(self.cv(INT, i128::from(!and)));
            }
            self.cur.extend(bpre);
            return Some(self.bool_val(bc));
        }
        if bpre.is_empty() {
            let ex = if and {
                ExK::AndAlso(Box::new(ac), Box::new(bc))
            } else {
                ExK::OrElse(Box::new(ac), Box::new(bc))
            };
            return Some(self.bool_val(Ex::boolean(ex)));
        }
        // the right operand has side effects: it runs inside an `If`
        let t = self.temp(8, false);
        let place = Place {
            base: Base::Var(t),
            off: 0,
            bit: None,
            idx: None,
            dbit: None,
            ty: Ty::Int(8, false),
        };
        self.span = span;
        self.emit(St::Assign(place.clone(), ac.clone()));
        let mut run = bpre;
        run.push(S {
            st: St::Assign(place.clone(), bc),
            span,
        });
        let guard = if and {
            Ex::new(ExK::Load(place.clone()), 8, false)
        } else {
            not_b(Ex::new(ExK::Load(place.clone()), 8, false))
        };
        self.emit(St::If(vec![(guard, run)], vec![]));
        Some(self.bool_val(Ex::new(ExK::Load(place), 8, false)))
    }

    fn conditional(&mut self, c: &Expr, a: &Expr, b: &Expr, span: Span) -> Option<Val> {
        let cv = self.rv(c)?;
        if !cv.ty.is_scalar() {
            self.err(
                "E-TYPE",
                c.span,
                format!(
                    "the condition of '?:' must be a number, not '{}'",
                    cv.ty.name()
                ),
            );
            return None;
        }
        let cond = self.truth(&cv);
        let (va, sa) = self.capture(|l| l.rv(a));
        let (vb, sb) = self.capture(|l| l.rv(b));
        let (va, vb) = (va?, vb?);
        let rt = if va.ty == CTy::Void && vb.ty == CTy::Void {
            CTy::Void
        } else if va.ty.is_arithmetic() && vb.ty.is_arithmetic() {
            common(&va.ty, &vb.ty)
        } else if va.ty.is_pointer() && vb.ty.is_pointer() {
            // C99 6.5.15p6: `void *` with an object pointer gives `void *`; otherwise the pointees must match, and the result carries both sets of qualifiers
            match (&va.ty, &vb.ty) {
                // `nullptr_t` with a pointer type gives that pointer type (6.5.16)
                (a, b) if a.is_nullptr() && !b.is_nullptr() => b.clone(),
                (a, b) if b.is_nullptr() && !a.is_nullptr() => a.clone(),
                (CTy::Ptr(x, xq), CTy::Ptr(y, yq))
                    if x == y || **x == CTy::Void || **y == CTy::Void =>
                {
                    if distinct(x, y) {
                        self.warn_distinct(&va.ty, &vb.ty, span);
                    }
                    let q = Quals {
                        is_const: xq.is_const || yq.is_const,
                        is_volatile: xq.is_volatile || yq.is_volatile,
                        is_restrict: false,
                        space: Space::Any,
                    };
                    CTy::Ptr(
                        if **x == CTy::Void {
                            x.clone()
                        } else if **y == CTy::Void {
                            y.clone()
                        } else {
                            x.clone()
                        },
                        q,
                    )
                }
                _ => {
                    self.err(
                        "E-TYPE",
                        span,
                        format!(
                            "the arms of '?:' have types '{}' and '{}'",
                            va.ty.name(),
                            vb.ty.name()
                        ),
                    );
                    return None;
                }
            }
        } else if va.ty.is_pointer() && vb.k == Some(0) {
            va.ty.clone()
        } else if vb.ty.is_pointer() && va.k == Some(0) {
            vb.ty.clone()
        } else {
            self.err(
                "E-TYPE",
                span,
                format!(
                    "the arms of '?:' have types '{}' and '{}'",
                    va.ty.name(),
                    vb.ty.name()
                ),
            );
            return None;
        };
        // a variably sized level of the result takes its size from the arm that is taken
        let (mut sa, mut sb) = (sa, sb);
        let rt = match (&rt, &va.ty, &vb.ty) {
            (CTy::Ptr(_, q), CTy::Ptr(x, _), CTy::Ptr(y, _)) if x.is_vm() || y.is_vm() => {
                CTy::Ptr(Box::new(self.composite(x, y, &mut sa, &mut sb)), *q)
            }
            _ => rt,
        };
        self.span = span;
        if let Some(k) = const_value(&cond) {
            let (v, s) = if k != 0 { (va, sa) } else { (vb, sb) };
            self.cur.extend(s);
            return if rt == CTy::Void {
                Some(v)
            } else {
                self.convert(v, &rt, span, false)
            };
        }
        if rt == CTy::Void {
            self.emit(St::If(vec![(cond, sa)], sb));
            return Some(self.void_val());
        }
        if rt.is_wide() {
            // each arm converts and copies its value into the result in its own statements
            let t = self.ll_temp(&rt);
            let tp = self.ll_place_pub(&t);
            let (mut sa, mut sb) = (sa, sb);
            for (v, arm) in [(va, &mut sa), (vb, &mut sb)] {
                let (done, st) = self.capture(|l| {
                    let v = l.convert(v, &rt, span, false)?;
                    let src = l.ll_place(&v, span);
                    l.emit(St::Copy {
                        dst: tp.clone(),
                        src,
                        bytes: 8,
                    });
                    Some(())
                });
                done?;
                arm.extend(st);
            }
            self.emit(St::If(vec![(cond, sa)], sb));
            return Some(self.ll_val(&t));
        }
        // a pointer to const chosen from literals and data (or null) can still become a `char *` later: not so when an
        // arm may be another address in program memory
        let mut literals = std::collections::BTreeSet::new();
        let mut only_literals = rt.is_generic();
        for v in [&va, &vb] {
            if let Some(f) = self.literal_of(&v.ex) {
                literals.insert(f);
                only_literals &= Self::unmoved_literal(&v.ex);
            } else if let Some(more) = self.literals_chosen(&v.ex) {
                literals.extend(more);
                only_literals &= Self::unmoved_literal(&v.ex);
            } else {
                only_literals &= v.k == Some(0) || !v.ty.is_generic();
            }
        }
        let (va, vb) = (
            self.convert(va, &rt, span, false)?,
            self.convert(vb, &rt, span, false)?,
        );
        let t = self.temp(rt.width(), rt.signed());
        if only_literals && !literals.is_empty() {
            self.lit_temps.insert(t, literals);
        }
        let place = Place {
            base: Base::Var(t),
            off: 0,
            bit: None,
            idx: None,
            dbit: None,
            ty: Ty::Int(rt.width(), rt.signed()),
        };
        let (mut sa, mut sb) = (sa, sb);
        sa.push(S {
            st: St::Assign(place.clone(), va.ex),
            span,
        });
        sb.push(S {
            st: St::Assign(place.clone(), vb.ex),
            span,
        });
        self.emit(St::If(vec![(cond, sa)], sb));
        let ex = Ex::new(ExK::Load(place), rt.width(), rt.signed());
        Some(Val {
            ty: rt,
            ex,
            k: None,
            boolean: false,
        })
    }

    // ---- assignment and increment ---------------------------------------------------------------

    pub(crate) fn modifiable(&mut self, lv: &LVal, span: Span) -> bool {
        if lv.ty.is_array() {
            self.err(
                "E-LVALUE",
                span,
                format!("cannot assign to the array '{}'", lv.name),
            );
            return false;
        }
        if lv.q.is_const || matches!(lv.loc, Loc::Flash(_)) {
            self.err(
                "E-LVALUE",
                span,
                format!("cannot assign to '{}': it is const", lv.name),
            );
            return false;
        }
        true
    }

    /// `a = b` for structures and unions of one type: a block copy. Its value is not given here: where one is wanted, as in
    /// `x = (a = b)`, `lval` reaches the assignment and gives a copy of the value assigned.
    fn assign_agg(
        &mut self,
        span: Span,
        dst: LVal,
        l: &Expr,
        r: &Expr,
        want: bool,
    ) -> Option<Val> {
        if !self.modifiable(&dst, l.span) {
            return None;
        }
        if want {
            self.unsupported(span, "using the value of a structure assignment");
            return None;
        }
        let (dst, src) = self.agg_operands(dst, r)?;
        self.copy_object(&dst, &src, span)?;
        Some(self.void_val())
    }

    /// The object on the left of an assignment: the value of `?:`, `=` or `,` is not one, although `lval` yields an object
    /// for such a value of structure type.
    fn assign_target(&mut self, e: &Expr) -> Option<LVal> {
        if matches!(e.k, ExprK::Cond(..) | ExprK::Assign(..) | ExprK::Comma(..)) {
            self.err("E-LVALUE", e.span, "this expression is not an lvalue");
            return None;
        }
        self.lval(e)
    }

    /// The two objects of a structure assignment: `r` lowered and checked, `dst` still usable after what that emitted.
    fn agg_operands(&mut self, mut dst: LVal, r: &Expr) -> Option<(LVal, LVal)> {
        let mark = self.cur.len();
        let src = self.lval(r)?;
        if src.ty != dst.ty {
            self.err(
                "E-TYPE",
                r.span,
                format!("cannot assign '{}' to '{}'", src.ty.name(), dst.ty.name()),
            );
            return None;
        }
        if self.cur.len() > mark {
            self.freeze_lval(&mut dst, mark);
        }
        Some((dst, src))
    }

    /// Copies the structure `src` into the structure `dst` of the same type.
    pub(crate) fn copy_object(&mut self, dst: &LVal, src: &LVal, span: Span) -> Option<()> {
        let bytes = dst.ty.size()?;
        if bytes > 255 {
            self.unsupported(span, "assigning a structure larger than 255 bytes");
            return None;
        }
        if let Loc::DerefGen(v) = src.loc {
            return self.copy_generic(v, dst, src, bytes, span);
        }
        let (dp, sp) = (self.place_of(dst), self.place_of(src));
        self.span = span;
        self.emit(St::Copy { dst: dp, src: sp, bytes });
        Some(())
    }

    /// `copy_object` from a structure reached through a generic pointer, `v`: in data memory it is a block copy, in program
    /// memory its bytes are read one by one.
    fn copy_generic(&mut self, v: VarId, dst: &LVal, src: &LVal, bytes: u32, span: Span) -> Option<()> {
        // the bytes from program memory are stored one by one, so only an object named directly takes them: anything else
        // is filled from a temporary
        if !matches!(dst.loc, Loc::Var(_) | Loc::Abs(..)) || dst.idx.is_some() {
            let t = self.agg_temp(&dst.ty);
            self.copy_generic(v, &t, src, bytes, span)?;
            return self.copy_object(dst, &t, span);
        }
        self.span = span;
        let addr = self.addr_of(src, span)?;
        let at = self.temp(24, false);
        let at_place = Place { base: Base::Var(at), off: 0, bit: None, idx: None, dbit: None, ty: Ty::Int(24, false) };
        self.emit(St::Assign(at_place.clone(), addr));
        let at_ex = Ex::new(ExK::Load(at_place), 24, false);
        let to = self.place_of(dst);
        let lo = self.temp(16, false);
        let lo_place = Place { base: Base::Var(lo), off: 0, bit: None, idx: None, dbit: None, ty: Ty::Int(16, false) };
        let from = Place { base: Base::Ptr(lo), off: 0, bit: None, idx: None, dbit: None, ty: src.ty.ir() };
        let data = vec![
            S { st: St::Assign(lo_place, conv(at_ex.clone(), 16, false)), span },
            S { st: St::Copy { dst: to.clone(), src: from, bytes }, span },
        ];
        let mut flash = vec![S { st: St::FlashSeekAt(at_ex.clone()), span }];
        for i in 0..bytes {
            let next = Place { base: Base::FlashNext(0), off: 0, bit: None, idx: None, dbit: None, ty: Ty::Int(8, false) };
            let byte = Place { off: to.off + i, ty: Ty::Int(8, false), ..to.clone() };
            flash.push(S { st: St::Assign(byte, Ex::new(ExK::Load(next), 8, false)), span });
        }
        if self.rom_ptrs.contains(&v) {
            for s in flash {
                self.emit(s.st);
            }
        } else {
            let is_data = Ex::boolean(ExK::Cmp(CmpKind::Ge, Box::new(at_ex), Box::new(konst(0x80_0000, 24, false))));
            self.emit(St::If(vec![(is_data, data)], flash));
        }
        Some(())
    }

    /// A temporary holding a structure value. It is `const`: a value cannot be assigned to.
    fn agg_temp(&mut self, ty: &CTy) -> LVal {
        let t = self.temp_agg(ty);
        LVal {
            loc: Loc::Var(t),
            off: 0,
            idx: None,
            ty: ty.clone(),
            q: Quals { is_const: true, ..Quals::default() },
            name: "(value)".into(),
            bits: None,
        }
    }

    pub(crate) fn agg_snapshot(&mut self, src: &LVal, span: Span) -> Option<LVal> {
        let t = self.agg_temp(&src.ty);
        self.copy_object(&t, src, span)?;
        Some(t)
    }

    /// `c ? a : b` with structure arms: each arm copies its object into one temporary.
    fn agg_cond(&mut self, c: &Expr, a: &Expr, b: &Expr, span: Span) -> Option<LVal> {
        let cv = self.rv(c)?;
        if !cv.ty.is_scalar() {
            self.err("E-TYPE", c.span, format!("the condition of '?:' must be a number, not '{}'", cv.ty.name()));
            return None;
        }
        let cond = self.truth(&cv);
        let (va, mut sa) = self.capture(|l| l.lval(a));
        let (vb, mut sb) = self.capture(|l| l.lval(b));
        let (va, vb) = (va?, vb?);
        if !matches!(va.ty, CTy::Agg(_)) || va.ty.is_wide() {
            self.err("E-LVALUE", span, "this expression is not an lvalue");
            return None;
        }
        if va.ty != vb.ty {
            self.err("E-TYPE", span, format!("the arms of '?:' have types '{}' and '{}'", va.ty.name(), vb.ty.name()));
            return None;
        }
        let t = self.agg_temp(&va.ty);
        for (src, arm) in [(va, &mut sa), (vb, &mut sb)] {
            let (done, st) = self.capture(|l| l.copy_object(&t, &src, span));
            done?;
            arm.extend(st);
        }
        self.span = span;
        self.emit(St::If(vec![(cond, sa)], sb));
        Some(t)
    }

    pub(crate) fn assign(
        &mut self,
        span: Span,
        op: Option<BinOp>,
        l: &Expr,
        r: &Expr,
        want: bool,
    ) -> Option<Val> {
        let lv = self.assign_target(l)?;
        if matches!(lv.loc, Loc::Eeprom(_)) {
            // the new value is made in RAM, then written
            let (ram, at) = self.ee_begin(&lv, op.is_some(), span)?;
            let v = self.assign_lv(span, op, ram.clone(), l, r, want)?;
            self.ee_end(&ram, at, span)?;
            return Some(v);
        }
        self.assign_lv(span, op, lv, l, r, want)
    }

    fn assign_lv(&mut self, span: Span, op: Option<BinOp>, mut lv: LVal, l: &Expr, r: &Expr, want: bool) -> Option<Val> {
        if lv.ty.is_wide() && lv.bits.is_none() {
            if op.is_some() {
                self.settle_index(&mut lv);
            }
            return self.assign_ll(span, op, lv, l, r, want);
        }
        if matches!(lv.ty, CTy::Agg(_)) && op.is_none() {
            return self.assign_agg(span, lv, l, r, want);
        }
        if !self.modifiable(&lv, l.span) {
            return None;
        }
        let mark = self.cur.len();
        let rhs = self.rv(r)?;
        // When the right side emitted statements, what is read from the left side must be read before them
        // (the address of an element, and for `op=` the old value): DIALECT.md, evaluation order.
        let emitted = self.cur.len() > mark;
        let mut at = mark;
        if emitted {
            let before = self.cur.len();
            self.freeze_lval(&mut lv, mark);
            at += self.cur.len() - before;
        } else if op.is_some() || lv.bits.is_some() {
            self.settle_index(&mut lv);
        }
        if let Some((shift, width)) = lv.bits {
            return self.assign_bits(
                span,
                op,
                lv,
                (shift, width),
                rhs,
                (emitted, at),
                want,
                r.span,
            );
        }
        let place = self.place_of(&lv);
        let (w, s) = (lv.ty.width(), lv.ty.signed());
        self.span = span;
        // `x += k` and `x -= k` with a constant k are an add of a constant
        // (the back end adds a constant only to a place it can address directly, not through FSR0)
        if let (Some(bop @ (BinOp::Add | BinOp::Sub)), Some(k)) = (op, rhs.k)
            && matches!(lv.ty, CTy::Int(..))
            && rhs.ty.is_integer()
            && !place.indirect()
            // a right side that stored something first (`x += (x = 5, 3)`) needs the old value read before that
            && !emitted
        {
            let delta = if bop == BinOp::Add { k } else { -k };
            self.emit(St::Add(place, (delta as u32) & mask(w)));
            return self.after_update(&lv, want, span);
        }
        let new = match op {
            None => self.assign_conv(rhs, &lv.ty, r.span)?,
            Some(bop) => {
                let mut old = self.read(&lv, span)?;
                if emitted && old.k.is_none() {
                    let t = self.temp(w, s);
                    let tp = Place {
                        base: Base::Var(t),
                        off: 0,
                        bit: None,
                        idx: None,
                        dbit: None,
                        ty: Ty::Int(w, s),
                    };
                    let st = S {
                        st: St::Assign(tp.clone(), old.ex.clone()),
                        span,
                    };
                    self.cur.insert(at, st);
                    old.ex = Ex::new(ExK::Load(tp), w, s);
                }
                let res = self.arith(bop, old, rhs, span)?;
                self.convert(res, &lv.ty, span, false)?
            }
        };
        if let (true, Some(k)) = (want, new.k) {
            self.emit(St::Assign(place, konst(k, w, s)));
            return Some(self.cv(lv.ty.clone(), k));
        }
        let ex = self.full(&new);
        // The value is in a temporary already (`*d++ = *s++`): the value of the expression is read from there.
        if want && (ex.w, ex.signed) == (w, s) && matches!(&ex.k, ExK::Load(p) if self.is_temporary(p)) {
            self.emit(St::Assign(place, ex.clone()));
            return Some(Val { ty: lv.ty.clone(), ex, k: None, boolean: false });
        }
        // `*p++ = x`: reading the object back would keep the copy of the pointer from before its step. Not `*p++ += x`,
        // which is worked out in its place.
        let stepped = op.is_none() && matches!(place.base, Base::Ptr(v) if self.vars[v].kind == VarKind::Hidden);
        if want && (lv.idx.is_some() || lv.q.is_volatile || stepped) {
            // the value of the expression is what was stored, so keep it in a temporary
            let t = self.temp(w, s);
            let tp = Place {
                base: Base::Var(t),
                off: 0,
                bit: None,
                idx: None,
                dbit: None,
                ty: Ty::Int(w, s),
            };
            self.emit(St::Assign(tp.clone(), ex));
            let tl = Ex::new(ExK::Load(tp), w, s);
            self.emit(St::Assign(place, tl.clone()));
            return Some(Val {
                ty: lv.ty.clone(),
                ex: tl,
                k: None,
                boolean: false,
            });
        }
        self.emit(St::Assign(place, ex));
        self.after_update(&lv, want, span)
    }

    /// `=` and `op=` on a bit-field: the new value is worked out at the width of the field's type and its low bits are stored.
    /// The value of the expression is the field read back.
    #[allow(clippy::too_many_arguments)]
    fn assign_bits(
        &mut self,
        span: Span,
        op: Option<BinOp>,
        lv: LVal,
        (shift, width): (u8, u8),
        rhs: Val,
        (emitted, at): (bool, usize),
        want: bool,
        rspan: Span,
    ) -> Option<Val> {
        self.span = span;
        if let (None, Some(k)) = (op, rhs.k)
            && lv.ty != CTy::Bool
            && (rhs.ty.is_integer() || rhs.ty.is_ll())
            && !fits_field(k, width, lv.ty.signed())
        {
            self.diags.warn(
                "W-OVERFLOW",
                rspan,
                format!(
                    "the constant {k} does not fit the {width}-bit field '{}' and is cut to {}",
                    lv.name,
                    wrap(k, width, lv.ty.signed())
                ),
            );
        }
        let new = match op {
            None => self.assign_conv(rhs, &lv.ty, rspan)?,
            Some(bop) => {
                let mut old = self.read(&lv, span)?;
                if emitted && old.k.is_none() {
                    let (w, s) = (old.ex.w, old.ex.signed);
                    let t = self.temp(w, s);
                    let tp = Place {
                        base: Base::Var(t),
                        off: 0,
                        bit: None,
                        idx: None,
                        dbit: None,
                        ty: Ty::Int(w, s),
                    };
                    let st = S {
                        st: St::Assign(tp.clone(), old.ex.clone()),
                        span,
                    };
                    self.cur.insert(at, st);
                    old.ex = Ex::new(ExK::Load(tp), w, s);
                }
                let res = self.arith(bop, old, rhs, span)?;
                self.convert(res, &lv.ty, span, false)?
            }
        };
        let ex = self.full(&new);
        self.store_bits(&lv, shift, width, ex);
        self.after_update(&lv, want, span)
    }

    /// The value of an assignment expression whose store is done: the object read back (a volatile or indexed
    /// object never gets here when the value is wanted, see `assign`).
    fn after_update(&mut self, lv: &LVal, want: bool, span: Span) -> Option<Val> {
        if !want {
            return Some(self.void_val());
        }
        self.read(lv, span)
    }

    /// `++` and `--` on a bit-field: read, add one, store (the field wraps within its width).
    fn incdec_bits(
        &mut self,
        span: Span,
        lv: LVal,
        (shift, width): (u8, u8),
        delta: i32,
        post: bool,
        want: bool,
    ) -> Option<Val> {
        self.span = span;
        let old = if post && want {
            let v = self.read(&lv, span)?;
            let (w, s) = (v.ex.w, v.ex.signed);
            let t = self.temp(w, s);
            let tp = Place {
                base: Base::Var(t),
                off: 0,
                bit: None,
                idx: None,
                dbit: None,
                ty: Ty::Int(w, s),
            };
            self.emit(St::Assign(tp.clone(), v.ex));
            Some(Val {
                ex: Ex::new(ExK::Load(tp), w, s),
                ..v
            })
        } else {
            None
        };
        let cur = self.read(&lv, span)?;
        let one = self.cv(INT, i128::from(delta));
        let res = self.arith(BinOp::Add, cur, one, span)?;
        let res = self.convert(res, &lv.ty, span, false)?;
        let ex = self.full(&res);
        self.store_bits(&lv, shift, width, ex);
        if !want {
            return Some(self.void_val());
        }
        match old {
            Some(v) => Some(v),
            None => self.read(&lv, span),
        }
    }

    pub(crate) fn incdec(
        &mut self,
        span: Span,
        x: &Expr,
        delta: i32,
        post: bool,
        want: bool,
    ) -> Option<Val> {
        let lv = self.lval(x)?;
        if matches!(lv.loc, Loc::Eeprom(_)) {
            let (ram, at) = self.ee_begin(&lv, true, span)?;
            let v = self.incdec_lv(span, x, ram.clone(), delta, post, want)?;
            self.ee_end(&ram, at, span)?;
            return Some(v);
        }
        self.incdec_lv(span, x, lv, delta, post, want)
    }

    fn incdec_lv(&mut self, span: Span, x: &Expr, mut lv: LVal, delta: i32, post: bool, want: bool) -> Option<Val> {
        if !self.modifiable(&lv, x.span) {
            return None;
        }
        if !lv.ty.is_scalar()
            || lv.ty.is_pointer() && matches!(&lv.ty, CTy::Ptr(e, _) if e.bytes().is_none())
        {
            self.err(
                "E-TYPE",
                span,
                format!("'++' and '--' need a number, not '{}'", lv.ty.name()),
            );
            return None;
        }
        if lv.ty.is_complex() {
            self.err("E-TYPE", span, format!("'++' and '--' need a real number or a pointer, not '{}'", lv.ty.name()));
            return None;
        }
        self.settle_index(&mut lv);
        if lv.ty.is_ll() {
            let old = self.read(&lv, span)?;
            let one = self.cv(INT, i128::from(delta));
            let new = self.arith(BinOp::Add, old.clone(), one, span)?;
            self.ll_store(&lv, &new, span);
            return Some(if !want {
                self.void_val()
            } else if post {
                old
            } else {
                new
            });
        }
        if let Some((shift, width)) = lv.bits {
            return self.incdec_bits(span, lv, (shift, width), delta, post, want);
        }
        let place = self.place_of(&lv);
        let (w, s) = (lv.ty.width(), lv.ty.signed());
        self.span = span;
        let old = if post && want {
            let t = self.temp(w, s);
            let tp = Place {
                base: Base::Var(t),
                off: 0,
                bit: None,
                idx: None,
                dbit: None,
                ty: Ty::Int(w, s),
            };
            self.emit(St::Assign(
                tp.clone(),
                Ex::new(ExK::Load(place.clone()), w, s),
            ));
            Some(Val {
                ty: lv.ty.clone(),
                ex: Ex::new(ExK::Load(tp), w, s),
                k: None,
                boolean: false,
            })
        } else {
            None
        };
        if lv.ty == CTy::Bool || lv.ty.is_bitint() || lv.ty.is_pointer() || lv.ty.is_float() || place.indirect() {
            let cur = self.read(&lv, span)?;
            let one = self.cv(INT, i128::from(delta));
            let res = self.arith(BinOp::Add, cur, one, span)?;
            let res = self.convert(res, &lv.ty, span, false)?;
            let ex = self.full(&res);
            self.emit(St::Assign(place, ex));
        } else {
            self.emit(St::Add(place, (delta as u32) & mask(w)));
        }
        if !want {
            return Some(self.void_val());
        }
        match old {
            Some(v) => Some(v),
            None => self.read(&lv, span),
        }
    }

    // ---- calls ----------------------------------------------------------------------------------

    pub(crate) fn call(&mut self, f: &Expr, args: &[Expr], span: Span, value: bool) -> Option<Val> {
        // a function chosen by `_Generic` is called as if it were written there, not through a pointer to it
        if let ExprK::Generic(c, assocs) = &f.k {
            let pick = self.generic_pick(c, assocs, f.span)?;
            return self.call(pick, args, span, value);
        }
        if let ExprK::Ident(n) = &f.k
            && (n == "__builtin_delay_ms" || n == "__builtin_delay_us")
            && self.lookup(n).is_none()
        {
            return self.call_delay(n == "__builtin_delay_ms", args, span);
        }
        if let ExprK::Ident(n) = &f.k
            && n == "__builtin_complex"
            && self.lookup(n).is_none()
        {
            return self.cx_builtin(args, span);
        }
        if let ExprK::Ident(n) = &f.k
            && n == "__builtin_delay_cycles"
            && self.lookup(n).is_none()
        {
            return self.call_delay_cycles(args, span);
        }
        if let ExprK::Ident(n) = &f.k
            && (n == "__builtin_va_start" || n == "__builtin_va_arg")
            && self.lookup(n).is_none()
        {
            return if n == "__builtin_va_start" {
                self.va_start(args, span)
            } else {
                self.va_arg(args, span)
            };
        }
        if let ExprK::Ident(n) = &f.k
            && (n == "printf" || n == "sprintf" || n == "snprintf")
            && self.lookup(n).is_none()
            && matches!(self.lookup("__pf_begin"), Some(Sym::Func(_)))
        {
            return self.call_printf(n != "printf", n == "snprintf", args, span, value);
        }
        let direct =
            matches!(&f.k, ExprK::Ident(n) if matches!(self.lookup(n), Some(Sym::Func(_)) | None));
        if !direct {
            return self.call_indirect(f, args, span, value);
        }
        let ExprK::Ident(name) = &f.k else {
            unreachable!()
        };
        let id = match self.lookup(name) {
            Some(Sym::Func(id)) => *id,
            Some(_) => {
                self.err("E-TYPE", f.span, format!("'{name}' is not a function"));
                return None;
            }
            None => {
                if self.refused(name) {
                    return None;
                }
                let d = self.diags.error_with(
                    "E-DECL",
                    f.span,
                    format!(
                        "the function '{name}' is not declared (C99 has no implicit declaration)"
                    ),
                );
                d.help("declare it with a prototype before the call");
                self.fail();
                return None;
            }
        };
        self.fsyms[id].called = true;
        let deliberate = std::mem::take(&mut self.deliberate);
        self.use_of_func(id, name, f.span, !value && !deliberate);
        let (fty, params) = (self.fsyms[id].ty.clone(), self.fsyms[id].params.clone());
        if fty.unspecified && !args.is_empty() {
            let d = self.diags.error_with(
                "E-ARGS",
                span,
                format!("'{name}' is declared with `()`, so its parameters are not known here"),
            );
            d.note(self.fsyms[id].span, format!("'{name}' is declared here"));
            d.help("give the function a prototype before the call");
            self.fail();
            return None;
        }
        if args.len() != fty.params.len() && !(fty.variadic && args.len() > fty.params.len()) {
            let d = self.diags.error_with(
                "E-ARGS",
                span,
                format!(
                    "'{name}' takes {}{} argument{}, but {} {} given",
                    if fty.variadic { "at least " } else { "" },
                    fty.params.len(),
                    if fty.params.len() == 1 { "" } else { "s" },
                    args.len(),
                    if args.len() == 1 { "was" } else { "were" }
                ),
            );
            d.note(self.fsyms[id].span, format!("'{name}' is declared here"));
            self.fail();
            return None;
        }
        // Arguments are lowered in the order written. A structure or union passed by value goes into the parameter in pieces
        // of up to four bytes and a 64-bit value in two words (values, like every other argument, so they are safe in a
        // recursive call). When a later argument emits statements, what the earlier ones read is copied first.
        let mut pieces: Vec<Vec<(Place, Ex)>> = Vec::new();
        let mut vals: Vec<Option<Val>> = Vec::new();
        for (i, pt) in fty.params.iter().enumerate() {
            let mark = self.cur.len();
            let mut own = Vec::new();
            let mut val = None;
            if pt.is_wide() {
                self.ll_arg(&args[i], pt, params[i], &mut own)?;
            } else if matches!(pt, CTy::Agg(_)) {
                self.agg_arg(&args[i], pt, params[i], &mut own)?;
            } else {
                val = Some(self.rv(&args[i])?);
            }
            if self.cur.len() > mark {
                let mut at = mark;
                for (_, ex) in pieces.iter_mut().flatten() {
                    self.freeze_ex(ex, &mut at);
                }
                for v in vals.iter_mut().flatten() {
                    self.freeze_val(v, &mut at);
                }
            }
            pieces.push(own);
            vals.push(val);
        }
        // the variable arguments, promoted (C99 6.5.2.2p7), one after the other in the callee's area
        let mut va_vals: Vec<(u32, Val, Span)> = Vec::new();
        if let Some(va) = self.fsyms[id].va {
            let mut at = 0u32;
            for a in &args[fty.params.len()..] {
                let mark = self.cur.len();
                let mut own = Vec::new();
                let before = self.diags.items.len();
                // a bit-field has no type `sizeof` can take; its value is a small integer, so it goes the scalar way
                let mut ty = self.quietly(|l| l.type_of(a)).unwrap_or(INT);
                // the look at the type is not the evaluation: its warnings come again below
                let mut i = 0;
                self.diags.items.retain(|d| {
                    i += 1;
                    i <= before || d.severity == Severity::Error
                });
                let mut val = None;
                if ty.is_wide() {
                    self.ll_arg(a, &ty, va, &mut own)?;
                } else if matches!(ty, CTy::Agg(_)) {
                    self.agg_arg(a, &ty, va, &mut own)?;
                } else {
                    // a value as an operand has it: arrays and functions are pointers, small integers `int`
                    let mut v = self.rv(a)?;
                    if v.ty == CTy::Void {
                        self.err("E-TYPE", a.span, "a void expression is no argument");
                        return None;
                    }
                    // a literal that may be taken as a data pointer gets its copy in RAM, as one given to a `char *` does
                    if self.va_copy.contains(&id)
                        && self.is_literal_value(&v.ex)
                        && let CTy::Ptr(p, q) = v.ty.clone()
                    {
                        v = self.convert(v, &CTy::Ptr(p, Quals { is_const: false, ..q }), a.span, false)?;
                    }
                    ty = promote(&v.ty);
                    self.va_float |= ty.is_float();
                    // an object pointer goes as a generic pointer, which holds any address, so that `va_arg` reads it the
                    // same way whatever the qualifiers on either side (ADR 0006); see `check_va_pointers`
                    if let CTy::Ptr(p, q) = ty.clone() {
                        if !ty.is_fnptr() {
                            if q.is_const {
                                let literal = self.is_literal_value(&v.ex);
                                self.va_ptrs.push((id, a.span, VaPtr::Passed { flash: is_flash_address(&v.ex), literal }));
                            } else {
                                ty = CTy::Ptr(p, Quals { is_const: true, ..q });
                            }
                        }
                    }
                    val = Some(v);
                }
                for (p, _) in &mut own {
                    p.off += at;
                }
                if self.cur.len() > mark {
                    let mut m = mark;
                    for (_, ex) in pieces.iter_mut().flatten() {
                        self.freeze_ex(ex, &mut m);
                    }
                    for v in vals.iter_mut().flatten() {
                        self.freeze_val(v, &mut m);
                    }
                    for (_, v, _) in &mut va_vals {
                        self.freeze_val(v, &mut m);
                    }
                }
                pieces.push(own);
                let size = ty.size()?;
                if let Some(v) = val {
                    let v = self.convert(v, &ty, a.span, false)?;
                    va_vals.push((at, v, a.span));
                }
                at += self.va_slot(size);
            }
            self.va_need(va, at.max(1));
        }
        if let Some(fid) = self.fid {
            self.call_edges.push((fid, id, span));
        }
        let mut out: Vec<(Place, Ex)> = pieces.into_iter().flatten().collect();
        for (i, v) in vals.into_iter().enumerate() {
            let Some(v) = v else { continue };
            let pt = fty.params[i].clone();
            let v = self.assign_conv(v, &pt, args[i].span)?;
            let place = Place {
                base: Base::Var(params[i]),
                off: 0,
                bit: None,
                idx: None,
                dbit: None,
                ty: pt.ir(),
            };
            out.push((place, self.full(&v)));
        }
        if let Some(va) = self.fsyms[id].va {
            for (off, v, _) in va_vals {
                let place = Place {
                    base: Base::Var(va),
                    off,
                    bit: None,
                    idx: None,
                    dbit: None,
                    ty: v.ty.ir(),
                };
                out.push((place, self.full(&v)));
            }
        }
        self.span = span;
        if let (CTy::Agg(_), Some(rp)) = (&fty.ret, self.fsyms[id].ret_ptr) {
            // the result is built in a temporary of the caller
            let t = self.temp_agg(&fty.ret);
            if fty.ret.size().is_some_and(|n| n > 255) {
                self.unsupported(span, "a result structure larger than 255 bytes");
                return None;
            }
            let lv = LVal {
                loc: Loc::Var(t),
                off: 0,
                idx: None,
                ty: fty.ret.clone(),
                q: Quals::default(),
                name: "(result)".into(),
                bits: None,
            };
            let a = self.addr_of(&lv, span)?;
            out.push((self.param_place(rp, &fty.ret), a));
            self.emit(St::Call(id, out));
            if fty.ret.is_wide()
                && let (Some(caller), Loc::Var(g)) = (self.fid, &lv.loc)
            {
                // registered even when the value is not used: the callee is given its address either way
                self.ll_results.push((caller, id, *g));
            }
            if value && fty.ret.is_wide() {
                // copy the result out of the callee's destination at once (see `ll_results`)
                let l = self.ll_temp(&fty.ret);
                let (dst, src) = (self.ll_place_pub(&l), self.place_of(&lv));
                self.emit(St::Copy { dst, src, bytes: 8 });
                return Some(self.ll_val(&l));
            }
            if value {
                self.err("E-TYPE", span, "the result of this call is a structure: it can be assigned, passed on, returned, or have a member selected, but not used as a number");
                return None;
            }
            self.agg_ret = Some(lv);
            return Some(self.void_val());
        }
        if !value {
            self.emit(St::Call(id, out));
            return Some(self.void_val());
        }
        if fty.ret == CTy::Void {
            self.emit(St::Call(id, out));
            return Some(self.void_val());
        }
        let rt = fty.ret.clone();
        let ex = Ex::new(ExK::Call(id, out), rt.width(), rt.signed());
        Some(Val {
            ty: rt,
            ex,
            k: None,
            boolean: false,
        })
    }

    /// A hidden variable holding a structure or union (the copy a by-value argument is made from, or a result).
    pub(crate) fn temp_agg(&mut self, ty: &CTy) -> VarId {
        self.ntemp += 1;
        let asm = format!("{}__T{}", self.fasm(), self.ntemp);
        self.new_var(asm, "(temporary)", ty, VarKind::Hidden, self.fid, true)
    }

    /// The place of the pointer parameter `v` that carries the address a result structure is copied to.
    fn param_place(&self, v: VarId, agg: &CTy) -> Place {
        Place {
            base: Base::Var(v),
            off: 0,
            bit: None,
            idx: None,
            dbit: None,
            ty: crate::lower::abi_ty(agg).ir(),
        }
    }

    /// The arguments for a parameter of structure or union type: the object `e` in pieces of four, two and one byte.
    fn agg_arg(
        &mut self,
        e: &Expr,
        pt: &CTy,
        param: VarId,
        out: &mut Vec<(Place, Ex)>,
    ) -> Option<()> {
        let src = self.lval(e)?;
        if src.ty != *pt {
            self.err(
                "E-TYPE",
                e.span,
                format!(
                    "cannot pass '{}' for a parameter of type '{}'",
                    src.ty.name(),
                    pt.name()
                ),
            );
            return None;
        }
        let bytes = pt.size()?;
        if bytes > 128 {
            self.unsupported(e.span, "passing a structure larger than 128 bytes");
            return None;
        }
        let src = match src.loc {
            Loc::DerefGen(_) => self.agg_snapshot(&src, e.span)?,
            _ => src,
        };
        let from = self.place_of(&src);
        let mut off = 0;
        while off < bytes {
            let n = match bytes - off {
                1 => 1,
                2 | 3 => 2,
                _ => 4,
            };
            let ty = Ty::Int(n as u8 * 8, false);
            let to = Place {
                base: Base::Var(param),
                off,
                bit: None,
                idx: None,
                dbit: None,
                ty: ty.clone(),
            };
            let piece = Place {
                off: from.off + off,
                ty,
                ..from.clone()
            };
            out.push((to, Ex::new(ExK::Load(piece), n as u8 * 8, false)));
            off += n;
        }
        Some(())
    }

    /// A call of a function that returns a structure or union, as the object holding the result.
    fn call_lval(&mut self, f: &Expr, args: &[Expr], span: Span) -> Option<LVal> {
        self.agg_ret = None;
        self.call(f, args, span, false)?;
        match self.agg_ret.take() {
            Some(lv) => Some(lv),
            None => {
                self.err("E-LVALUE", span, "this expression is not an lvalue");
                None
            }
        }
    }

    /// Calls the helper `name` (a function of `<stdio.h>`) with these values, converted to its parameter types.
    fn pf_call(&mut self, name: &str, vals: Vec<Val>, span: Span) -> Option<Option<Ex>> {
        let Some(Sym::Func(id)) = self.lookup(name).cloned() else {
            self.err(
                "E-DECL",
                span,
                format!("'{name}' is missing: include {}", if name.starts_with("__cpic_eeprom") { "<cpic.h>" } else { "<stdio.h>" }),
            );
            return None;
        };
        self.fsyms[id].called = true;
        if let Some(fid) = self.fid {
            self.call_edges.push((fid, id, span));
        }
        let (fty, params) = (self.fsyms[id].ty.clone(), self.fsyms[id].params.clone());
        let mut out = Vec::new();
        for (i, v) in vals.into_iter().enumerate() {
            let pt = fty.params[i].clone();
            let v = self.assign_conv(v, &pt, span)?;
            let place = Place {
                base: Base::Var(params[i]),
                off: 0,
                bit: None,
                idx: None,
                dbit: None,
                ty: pt.ir(),
            };
            out.push((place, self.full(&v)));
        }
        self.span = span;
        if fty.ret == CTy::Void {
            self.emit(St::Call(id, out));
            Some(None)
        } else {
            Some(Some(Ex::new(
                ExK::Call(id, out),
                fty.ret.width(),
                fty.ret.signed(),
            )))
        }
    }

    /// A RAM object that stands for the `__eeprom` object `lv` while it is used, filled from EEPROM when `load`, and the
    /// EEPROM address of its first byte (with the variable part of the address evaluated once, here).
    fn ee_begin(&mut self, lv: &LVal, load: bool, span: Span) -> Option<(LVal, Ex)> {
        let Loc::Eeprom(start) = lv.loc else { return None };
        self.ee_used.insert(start);
        if lv.bits.is_some() || !(lv.ty.is_scalar() || lv.ty.is_wide()) {
            self.err("E-UNSUPPORTED", span, format!("'{}' is in EEPROM: it is read and written a number at a time, not a bit-field or a whole structure", lv.name));
            return None;
        }
        let base = konst(i128::from(start + lv.off), 8, false);
        let at = match lv.idx.clone() {
            None => base,
            Some(i) => {
                let t = self.temp(8, false);
                let place = Place { base: Base::Var(t), off: 0, bit: None, idx: None, dbit: None, ty: Ty::Int(8, false) };
                self.span = span;
                let sum = Ex::new(ExK::Bin(BinKind::Add, Box::new(conv(i, 8, false)), Box::new(base)), 8, false);
                self.emit(St::Assign(place.clone(), sum));
                Ex::new(ExK::Load(place), 8, false)
            }
        };
        let asm = format!("{}__EE{}", self.fasm(), self.vars.len());
        let t = self.new_var(asm, "(temporary)", &lv.ty, VarKind::Hidden, self.fid, false);
        let ram = LVal { loc: Loc::Var(t), off: 0, idx: None, ty: lv.ty.clone(), q: lv.q, name: lv.name.clone(), bits: None };
        if load {
            for k in 0..lv.ty.size()? {
                let address = Self::ee_byte(&at, k);
                let value = self.pf_call("__cpic_eeprom_read", vec![address], span)??;
                let place = Place { base: Base::Var(t), off: k, bit: None, idx: None, dbit: None, ty: Ty::Int(8, false) };
                self.span = span;
                self.emit(St::Assign(place, value));
            }
        }
        Some((ram, at))
    }

    /// The address of byte `k` of the object that starts at `at`, as an argument.
    fn ee_byte(at: &Ex, k: u32) -> Val {
        let ex = Ex::new(ExK::Bin(BinKind::Add, Box::new(at.clone()), Box::new(konst(i128::from(k), 8, false))), 8, false);
        let ex = match at.as_const() {
            Some(a) => konst(i128::from(a) + i128::from(k), 8, false),
            None => ex,
        };
        Val { ty: CTy::Int(8, false, Kind::Std), k: None, ex, boolean: false }
    }

    /// Writes the RAM object `ram` back to EEPROM at `at`.
    fn ee_end(&mut self, ram: &LVal, at: Ex, span: Span) -> Option<()> {
        let Loc::Var(t) = ram.loc else { return None };
        for k in 0..ram.ty.size()? {
            let place = Place { base: Base::Var(t), off: k, bit: None, idx: None, dbit: None, ty: Ty::Int(8, false) };
            let byte = Val { ty: CTy::Int(8, false, Kind::Std), k: None, ex: Ex::new(ExK::Load(place), 8, false), boolean: false };
            let address = Self::ee_byte(&at, k);
            self.pf_call("__cpic_eeprom_write", vec![address, byte], span)?;
        }
        Some(())
    }

    /// `__delay_ms(x)` and `__delay_us(x)` (`<cpic.h>` makes them `__builtin_delay_*(x, _XTAL_FREQ)`): the back end counts the
    /// instruction cycles, four clocks each. `_XTAL_FREQ` must be an integer constant; it is the clock the program was written
    /// for and is not checked against the configuration bits, as in the target's own compiler.
    /// `va_start(ap, last)` of `<stdarg.h>` is `ap = __builtin_va_start(last)`: the address of the variable arguments of the
    /// function being compiled, as an `unsigned char *` (ADR 0006).
    fn va_start(&mut self, args: &[Expr], span: Span) -> Option<Val> {
        let Some(va) = self.fid.and_then(|f| self.fsyms[f].va) else {
            self.err("E-VA", span, "va_start is used only in a function whose parameters end in '...'");
            return None;
        };
        let fid = self.fid?;
        let last = self.fsyms[fid].params.last().map(|v| self.vars[*v].name.clone());
        // under C23 `va_start(ap)` has no second argument, and any it has is not used (7.16.1.4)
        match args {
            _ if self.opts.std == crate::pp::Std::C23 => {}
            [Expr { k: ExprK::Ident(n), .. }] if Some(n) == last.as_ref() => {}
            [a] => self.diags.warn(
                "W-VA",
                a.span,
                format!("the second argument of va_start is not the last named parameter, '{}'", last.unwrap_or_default()),
            ),
            _ => {
                self.err("E-ARGS", span, "va_start takes a va_list and the last named parameter");
                return None;
            }
        }
        let lv = LVal {
            loc: Loc::Var(va),
            off: 0,
            idx: None,
            ty: CTy::Int(8, false, Kind::Std),
            q: Quals::default(),
            name: "(variable arguments)".into(),
            bits: None,
        };
        let ex = self.addr_of(&lv, span)?;
        Some(Val {
            ty: CTy::Ptr(Box::new(CTy::Int(8, false, Kind::Std)), Quals::default()),
            ex,
            k: None,
            boolean: false,
        })
    }

    /// `va_arg(ap, T)` is `*__builtin_va_arg(&ap, (T *)0)`: the address of the next variable argument, as a `T *`, with `ap`
    /// moved past it. `T` is a type an argument has after the default promotions (C99 7.15.1.1p2).
    fn va_arg(&mut self, args: &[Expr], span: Span) -> Option<Val> {
        let [ap, tp] = args else {
            self.err("E-ARGS", span, "va_arg takes a va_list and a type");
            return None;
        };
        let CTy::Ptr(t, _) = self.type_of(tp)? else {
            self.err("E-ARGS", tp.span, "va_arg takes a type as its second argument");
            return None;
        };
        let t = *t;
        if matches!(t, CTy::Void | CTy::Func(_) | CTy::Array(..)) || t.size().is_none() || t.is_vm() {
            self.err("E-TYPE", tp.span, format!("va_arg cannot take '{}': no argument has that type", t.name()));
            return None;
        }
        if promote(&t) != t {
            let d = self.diags.error_with(
                "E-TYPE",
                tp.span,
                format!("va_arg cannot take '{}': an argument of that type is passed as 'int'", t.name()),
            );
            d.help("take an int and convert it");
            self.fail();
            return None;
        }
        // a pointer argument went as a generic pointer (see the call): a data pointer is converted from it
        let slot = match &t {
            CTy::Ptr(p, q) if !t.is_fnptr() => {
                if let Some(f) = self.fid {
                    let u = if q.is_const { VaPtr::ReadGeneric } else { VaPtr::ReadData(t.name()) };
                    self.va_ptrs.push((f, span, u));
                }
                CTy::Ptr(p.clone(), Quals { is_const: true, ..*q })
            }
            _ => t.clone(),
        };
        let pv = self.rv(ap)?;
        let list = CTy::Ptr(Box::new(CTy::Int(8, false, Kind::Std)), Quals::default());
        if !matches!(&pv.ty, CTy::Ptr(p, _) if **p == list) {
            self.err("E-TYPE", ap.span, "va_arg takes a va_list");
            return None;
        }
        let lv = self.deref_lval(pv, ap.span)?;
        if !self.modifiable(&lv, ap.span) {
            return None;
        }
        self.span = span;
        let old = self.read(&lv, span)?;
        let t16 = self.temp(16, false);
        let tplace = Place {
            base: Base::Var(t16),
            off: 0,
            bit: None,
            idx: None,
            dbit: None,
            ty: Ty::Int(16, false),
        };
        let at = self.full(&old);
        self.emit(St::Assign(tplace.clone(), at));
        let cur = Ex::new(ExK::Load(tplace), 16, false);
        let next = Ex::new(
            ExK::Bin(BinKind::Add, Box::new(cur.clone()), Box::new(konst(i128::from(self.va_slot(slot.size()?)), 16, false))),
            16,
            false,
        );
        let place = self.place_of(&lv);
        self.emit(St::Assign(place, next));
        if slot != t {
            // the data pointer, converted from the generic one, in a variable whose address is the result
            let at = Val {
                ty: CTy::Ptr(Box::new(slot), Quals::default()),
                ex: cur,
                k: None,
                boolean: false,
            };
            let g = self.deref_lval(at, span)?;
            let g = self.read(&g, span)?;
            let d = self.convert(g, &t, span, false)?;
            let held = self.temp_agg(&t);
            let place = Place {
                base: Base::Var(held),
                off: 0,
                bit: None,
                idx: None,
                dbit: None,
                ty: t.ir(),
            };
            let d = self.full(&d);
            self.emit(St::Assign(place, d));
            let lv = LVal {
                loc: Loc::Var(held),
                off: 0,
                idx: None,
                ty: t.clone(),
                q: Quals::default(),
                name: "(va_arg)".into(),
                bits: None,
            };
            let ex = self.addr_of(&lv, span)?;
            return Some(Val {
                ty: CTy::Ptr(Box::new(t), Quals::default()),
                ex,
                k: None,
                boolean: false,
            });
        }
        Some(Val {
            ty: CTy::Ptr(Box::new(t), Quals::default()),
            ex: cur,
            k: None,
            boolean: false,
        })
    }

    fn call_delay(&mut self, ms: bool, args: &[Expr], span: Span) -> Option<Val> {
        let [x, freq] = args else {
            self.err("E-ARGS", span, "a delay takes one argument");
            return None;
        };
        let before = self.diags.items.len();
        let unusable = match &freq.k {
            ExprK::Ident(n) if n == "_XTAL_FREQ" && self.lookup(n).is_none() => Some("_XTAL_FREQ is not defined"),
            _ if self.quietly(|l| l.type_of(freq)) == Some(CTy::Float(Kind::Std)) => Some("_XTAL_FREQ is a floating-point value"),
            _ => None,
        };
        // the look at the type is not the evaluation: its warnings come again below
        let mut i = 0;
        self.diags.items.retain(|d| {
            i += 1;
            i <= before || d.severity == Severity::Error
        });
        if let Some(what) = unusable {
            let d = self.diags.error_with("E-DELAY", freq.span, what);
            d.help("before the delay, #define _XTAL_FREQ as the clock in Hz, a whole number such as 64000000");
            self.fail();
            return None;
        }
        let hz = self.const_expr(freq)?.k?;
        if hz < 1_000_000 || hz > 100_000_000 {
            self.err(
                "E-DELAY",
                freq.span,
                format!(
                    "_XTAL_FREQ is {hz} Hz: it must be a whole number of Hz from 1 MHz to 100 MHz"
                ),
            );
            return None;
        }
        let hz = hz as u64;
        if self.clock_hz.is_some_and(|c| c != hz) {
            self.err(
                "E-DELAY",
                freq.span,
                "_XTAL_FREQ changes within the program",
            );
            return None;
        }
        self.clock_hz = Some(hz);
        let v = self.rv(x)?;
        if !v.ty.is_integer() {
            self.err("E-TYPE", x.span, "a delay needs an integer");
            return None;
        }
        if v.k.is_none() && v.ex.w > 16 {
            self.unsupported(x.span, "a variable delay wider than 16 bits");
            return None;
        }
        if v.k.is_some_and(|k| k < 0) {
            self.err("E-DELAY", x.span, "a delay cannot be negative");
            return None;
        }
        // a count known only at run time is a loop of a whole number of instruction cycles (four clocks) per unit
        let per_unit = if ms { 4_000 } else { 4_000_000 };
        if v.k.is_none() && hz % per_unit != 0 {
            let unit = if ms { "millisecond" } else { "microsecond" };
            let d = self.diags.error_with(
                "E-DELAY",
                x.span,
                format!(
                    "at _XTAL_FREQ = {hz} Hz one {unit} is {} instruction cycles; a delay by a variable count needs a whole number",
                    hz as f64 / per_unit as f64
                ),
            );
            d.help(format!("use a constant count, or a clock that is a multiple of {} Hz", per_unit));
            self.fail();
            return None;
        }
        self.span = span;
        self.emit(if ms {
            St::DelayMs(v.ex)
        } else {
            St::DelayUs(v.ex)
        });
        Some(self.void_val())
    }

    /// XC8's `_delay(n)` (DS-50002737L 9.2.9): a constant number of instruction cycles.
    fn call_delay_cycles(&mut self, args: &[Expr], span: Span) -> Option<Val> {
        let [x] = args else {
            self.err("E-ARGS", span, "a delay takes one argument");
            return None;
        };
        let k = self.const_expr(x)?.k;
        let Some(n) = k.and_then(|k| u64::try_from(k).ok()).filter(|&n| n <= 50_463_240) else {
            self.err("E-DELAY", x.span, "'_delay' needs a constant number of instruction cycles from 0 to 50463240");
            return None;
        };
        self.span = span;
        self.emit(St::DelayCycles(n));
        Some(self.void_val())
    }

    /// `printf(fmt, ...)` and `sprintf(buf, fmt, ...)` with a literal format (ADR 0006): a call of `__pf_begin`, then one call
    /// for each piece of the format and each conversion, then `__pf_end`, which gives the count. The routines are in `<stdio.h>`.
    fn call_printf(&mut self, to_buf: bool, bounded: bool, args: &[Expr], span: Span, value: bool) -> Option<Val> {
        let name = if bounded { "snprintf" } else if to_buf { "sprintf" } else { "printf" };
        self.printf_bounded |= bounded;
        if !to_buf {
            self.printf_to_putch = true;
        }
        // the output goes to a buffer, or is counted: without either, `__pf_out` is no more than `putch`
        self.printf_buffered |= to_buf || value;
        // what precedes the format: the buffer, and its size
        let fi = usize::from(to_buf) + usize::from(bounded);
        let Some(fe) = args.get(fi) else {
            self.err("E-ARGS", span, format!("'{name}' needs a format string"));
            return None;
        };
        let (ExprK::Str(fmt) | ExprK::Str8(fmt) | ExprK::FuncName(fmt)) = &fe.k else {
            let d = self.diags.error_with(
                "E-PRINTF",
                fe.span,
                format!("the format of '{name}' must be a string literal (ADR 0006)"),
            );
            d.help("print the pieces with several calls, or build the text with itoa and puts");
            self.fail();
            return None;
        };
        // the pieces of the format
        enum Piece {
            Lit(Vec<u8>),
            Conv {
                flags: u8,
                width: u8,
                prec: u8,
                long: bool,
                ll: bool,
                /// How many `h`s: with two (`hh`) the argument is converted to `char` before it is printed; with one, to
                /// `short`, which is `int` here (C99 7.19.6.1p7)
                hs: u8,
                conv: u8,
                /// `*` for the width, and for the precision: each takes an `int` argument before the value's
                stars: (bool, bool),
                span: Span,
            },
        }
        let mut pieces: Vec<Piece> = Vec::new();
        let mut lit: Vec<u8> = Vec::new();
        let mut i = 0;
        while i < fmt.len() {
            let c = fmt[i];
            i += 1;
            if c != b'%' {
                lit.push(c);
                continue;
            }
            let (mut flags, mut width, mut long) = (0u8, 0u32, false);
            loop {
                match fmt.get(i) {
                    Some(b'-') => flags |= 1,
                    Some(b'0') => flags |= 2,
                    Some(b'#') => flags |= 4,
                    Some(b'+') => flags |= 8,
                    Some(b' ') => flags |= 16,
                    _ => break,
                }
                i += 1;
            }
            let mut stars = (false, false);
            if fmt.get(i) == Some(&b'*') {
                stars.0 = true;
                i += 1;
            }
            while let Some(d) = fmt.get(i).filter(|d| d.is_ascii_digit() && !stars.0) {
                width = width.saturating_mul(10).saturating_add(u32::from(d - b'0'));
                i += 1;
            }
            if width > 255 {
                self.err(
                    "E-PRINTF",
                    fe.span,
                    "a field width over 255 is not supported",
                );
                return None;
            }
            let mut prec = None;
            if fmt.get(i) == Some(&b'.') {
                i += 1;
                let mut p = 0u32;
                if fmt.get(i) == Some(&b'*') {
                    stars.1 = true;
                    i += 1;
                }
                while let Some(d) = fmt.get(i).filter(|d| d.is_ascii_digit() && !stars.1) {
                    p = p.saturating_mul(10).saturating_add(u32::from(d - b'0'));
                    i += 1;
                }
                prec = Some(p);
            }
            let mut ll = false;
            let mut hs = 0u8;
            while let Some(m) = fmt.get(i).filter(|m| matches!(m, b'h' | b'l')) {
                if *m == b'h' {
                    hs += 1;
                    if hs > 2 {
                        self.unsupported(fe.span, "'hhh' in a printf format");
                        return None;
                    }
                } else {
                    if ll {
                        self.unsupported(fe.span, "'lll' in a printf format");
                        return None;
                    }
                    ll = long;
                    long = true;
                }
                i += 1;
            }
            // `j` is 64 bits here; `z` and `t` are the 16 of `int`
            if hs == 0 && !long {
                match fmt.get(i) {
                    Some(b'j') => (ll, i) = (true, i + 1),
                    Some(b'z' | b't') => i += 1,
                    _ => {}
                }
            }
            let long = long && !ll;
            if hs > 0 && (long || ll) {
                self.err("E-PRINTF", fe.span, "'h' and 'l' cannot both be given in one printf conversion");
                return None;
            }
            let Some(&conv) = fmt.get(i) else {
                self.err("E-PRINTF", fe.span, "the format ends inside a conversion");
                return None;
            };
            i += 1;
            let floating = matches!(conv, b'f' | b'F' | b'e' | b'E' | b'g' | b'G');
            if prec.is_some() && !floating {
                self.unsupported(
                    fe.span,
                    "a precision in a printf conversion other than %f, %e and %g"
                );
                return None;
            }
            if prec.is_some_and(|p| p > 9) {
                self.err(
                    "E-PRINTF",
                    fe.span,
                    "the precision of %f, %e and %g is at most 9 digits (a float holds about 7)",
                );
                return None;
            }
            match conv {
                b'%' if stars == (false, false) => lit.push(b'%'),
                b'%' => {
                    self.err("E-PRINTF", fe.span, "'%%' takes no width or precision from an argument");
                    return None;
                }
                b'f' | b'F' | b'e' | b'E' | b'g' | b'G' => {
                    if !lit.is_empty() {
                        pieces.push(Piece::Lit(std::mem::take(&mut lit)));
                    }
                    pieces.push(Piece::Conv {
                        flags,
                        width: width as u8,
                        prec: prec.unwrap_or(6) as u8,
                        long,
                        ll: false,
                        hs: 0,
                        conv: if conv == b'F' { b'f' } else { conv },
                        stars,
                        span: fe.span,
                    });
                }
                b'd' | b'i' | b'u' | b'o' | b'x' | b'X' | b'c' | b's' | b'p' => {
                    if !lit.is_empty() {
                        pieces.push(Piece::Lit(std::mem::take(&mut lit)));
                    }
                    pieces.push(Piece::Conv {
                        flags,
                        width: width as u8,
                        prec: 0,
                        long,
                        ll,
                        hs,
                        conv,
                        stars,
                        span: fe.span,
                    });
                }
                b'a' | b'A' => {
                    self.unsupported(
                        fe.span,
                        &format!("the conversion '%{}' in a printf format (%f, %e and %g are provided)", conv as char)
                    );
                    return None;
                }
                other => {
                    self.unsupported(
                        fe.span,
                        &format!("the conversion '%{}' in a printf format", other as char)
                    );
                    return None;
                }
            }
        }
        if !lit.is_empty() {
            pieces.push(Piece::Lit(lit));
        }
        let convs: usize = pieces
            .iter()
            .map(|p| match p {
                Piece::Conv { stars, .. } => 1 + usize::from(stars.0) + usize::from(stars.1),
                Piece::Lit(_) => 0,
            })
            .sum();
        let given = args.len() - fi - 1;
        if convs != given {
            self.err(
                "E-PRINTF",
                span,
                format!(
                    "the format has {convs} conversion{} but {given} argument{} {} given",
                    if convs == 1 { "" } else { "s" },
                    if given == 1 { "" } else { "s" },
                    if given == 1 { "was" } else { "were" }
                ),
            );
            return None;
        }
        // the destination and the arguments, evaluated in order
        let mut refs: Vec<&Expr> = Vec::new();
        refs.extend(args[..fi].iter());
        refs.extend(args[fi + 1..].iter());
        let mut vals = self.ordered(&refs)?;
        // C evaluates every argument before the function runs. A value still to be computed here would be computed between
        // pieces of the output: a call in it may print (and move the sink), and the output or `putch` may change what it reads.
        self.freeze_args(&mut vals);
        let mut vals = vals.into_iter();
        let chp = CTy::Ptr(
            Box::new(CTy::plain_char(!self.opts.unsigned_char)),
            Quals::default(),
        );
        let begin = if to_buf {
            vals.next()?
        } else {
            self.cv(chp.clone(), 0)
        };
        if bounded {
            let size = vals.next()?;
            self.pf_call("__pf_begin_n", vec![begin, size], span)?;
        } else {
            self.pf_call("__pf_begin", vec![begin], span)?;
        }
        let k8 = |l: &Self, k: u8| l.cv(CTy::Int(8, false, Kind::Std), i128::from(k));
        for piece in pieces {
            match piece {
                Piece::Lit(bytes) if bytes.len() <= 2 && !bytes.contains(&0) => {
                    // a character or two cost less written one at a time than as a string
                    for b in bytes {
                        let ct = CTy::plain_char(!self.opts.unsigned_char);
                        let c = self.cv(ct, i128::from(b));
                        self.pf_call("__pf_out", vec![c], span)?;
                    }
                }
                Piece::Lit(bytes) => {
                    let e = Expr {
                        k: ExprK::Str(bytes),
                        span: fe.span,
                    };
                    let s = self.rv(&e)?;
                    self.pf_call("__pf_lit", vec![s], span)?;
                }
                Piece::Conv {
                    flags,
                    width,
                    prec,
                    long,
                    ll,
                    hs,
                    conv,
                    stars,
                    span: cs,
                } => {
                    let hh = hs == 2;
                    let width_arg = if stars.0 { Some(vals.next()?) } else { None };
                    let prec_arg = if stars.1 { Some(vals.next()?) } else { None };
                    let v = vals.next()?;
                    if matches!(conv, b'd' | b'i' | b'u' | b'o' | b'x' | b'X') {
                        let takes = if ll { 64 } else if long { 32 } else { 16 };
                        let length = if ll { "ll" } else if long { "l" } else { ["", "h", "hh"][usize::from(hs)] };
                        // `%hh` takes an `int`, as every conversion narrower does, and prints its low 8 bits
                        let printed = if hh { 8 } else { takes };
                        let c = conv as char;
                        if v.ty.is_float() {
                            self.diags.warn(
                                "W-PRINTF",
                                cs,
                                format!("'%{length}{c}' needs an integer, but the argument is '{}': it is printed converted to an integer; use '%f'", v.ty.name()),
                            );
                        } else if let Some(w) = match v.ty {
                            CTy::Int(w, _, _) => Some(u32::from(w)),
                            ref t if t.is_ll() => Some(64),
                            _ => None,
                        } && w > takes
                        {
                            let fix = if w > 32 { "ll" } else { "l" };
                            self.diags.warn(
                                "W-PRINTF",
                                cs,
                                format!("'%{length}{c}' takes {takes} bits, but the argument is '{}': it is printed cut to {printed} bits; use '%{fix}{c}'", v.ty.name()),
                            );
                        }
                    }
                    // `%hhd` and `%hhu` print the value as converted to `char`; `%hd` to `short`, which is an `int` here
                    let v = if hh && matches!(conv, b'd' | b'i' | b'u' | b'o' | b'x' | b'X') && !ll && !long {
                        self.convert(v, &CTy::Int(8, matches!(conv, b'd' | b'i'), Kind::Std), cs, false)?
                    } else {
                        v
                    };
                    // The small routines (see `<stdio.h>`) serve a conversion with no flags and no width, or one padded with
                    // zeros alone to no more digits than its type can have. `%c` and `%s` take flags that need a width.
                    let bare = width_arg.is_none() && width == 0;
                    let zeros = width_arg.is_none() && flags == 2;
                    // (the dsPIC33's `<stdio.h>` has no routines for the numbers)
                    let small = self.lookup("__pf_pu").is_some();
                    let plain = match conv {
                        b'd' | b'i' => small && bare && flags == 0,
                        b'u' => small && ((bare && flags == 0) || (zeros && width <= if long { 10 } else { 5 })),
                        b'x' | b'X' => small && ((bare && flags == 0) || (zeros && width <= if long { 8 } else { 4 })),
                        b'c' | b's' => bare,
                        _ => false,
                    };
                    if plain && !ll {
                        let min = k8(self, width.max(1));
                        match conv {
                            b'c' => {
                                let v = self.convert(v, &CTy::plain_char(!self.opts.unsigned_char), cs, false)?;
                                self.pf_call("__pf_out", vec![v], span)?;
                            }
                            b's' => {
                                let v = self.pf_string(v, cs)?;
                                self.pf_call("__pf_lit", vec![v], span)?;
                            }
                            b'd' | b'i' => {
                                self.printf_decimal[usize::from(long)] = true;
                                let (t, h) = if long { (CTy::Int(32, true, Kind::Std), "__pf_pld") } else { (CTy::Int(16, true, Kind::Std), "__pf_pd") };
                                let v = self.convert(v, &t, cs, false)?;
                                self.pf_call(h, vec![v], span)?;
                            }
                            b'u' => {
                                self.printf_decimal[usize::from(long)] = true;
                                let (t, h) = if long { (CTy::Int(32, false, Kind::Std), "__pf_pul") } else { (CTy::Int(16, false, Kind::Std), "__pf_pu") };
                                let v = self.convert(v, &t, cs, false)?;
                                self.pf_call(h, vec![v, min], span)?;
                            }
                            _ => {
                                let (t, h) = if long { (CTy::Int(32, false, Kind::Std), "__pf_pxl") } else { (CTy::Int(16, false, Kind::Std), "__pf_px") };
                                let v = self.convert(v, &t, cs, false)?;
                                let a = k8(self, if conv == b'X' { b'A' - 10 } else { b'a' - 10 });
                                self.pf_call(h, vec![v, a, min], span)?;
                            }
                        }
                        continue;
                    }
                    let u8t = CTy::Int(8, false, Kind::Std);
                    let (w, f) = match width_arg {
                        None => (k8(self, width), k8(self, flags)),
                        Some(a) => {
                            // the width is read twice, so it is held first
                            let a = self.convert(a, &INT, cs, true)?;
                            let a = self.held(a, cs);
                            let f = k8(self, flags);
                            let f = self.pf_value("__pf_sflags", vec![a.clone(), f], &u8t, span)?;
                            let f = self.held(f, cs);
                            let w = self.pf_value("__pf_swidth", vec![a], &u8t, span)?;
                            (self.held(w, cs), f)
                        }
                    };
                    let precision = match prec_arg {
                        None => k8(self, prec),
                        Some(a) => {
                            let a = self.convert(a, &INT, cs, true)?;
                            let p = self.pf_value("__pf_sprec", vec![a], &u8t, span)?;
                            self.held(p, cs)
                        }
                    };
                    if ll && matches!(conv, b'd' | b'i' | b'u' | b'o' | b'x' | b'X') {
                        let signed = matches!(conv, b'd' | b'i');
                        let v = self.convert(v, &CTy::ll(signed), cs, false)?;
                        let p = self.ll_place(&v, cs);
                        let a = Ex::new(ExK::Addr(p), 16, false);
                        let (w, f) = (self.full(&w), self.full(&f));
                        if signed {
                            self.fcall("__pf_d64", vec![a, w, f], CTy::Void, span)?;
                        } else {
                            let base = match conv {
                                b'u' => 10,
                                b'o' => 8,
                                _ => 16,
                            };
                            let (neg, b, up) = (
                                k8(self, 0),
                                k8(self, base),
                                k8(self, u8::from(conv == b'X')),
                            );
                            let (neg, b, up) = (self.full(&neg), self.full(&b), self.full(&up));
                            self.fcall("__pf_u64", vec![a, neg, b, up, w, f], CTy::Void, span)?;
                        }
                        continue;
                    }
                    match conv {
                        b'f' | b'e' | b'E' | b'g' | b'G' => {
                            if !v.ty.is_float() {
                                self.err(
                                    "E-PRINTF",
                                    cs,
                                    format!("'%{}' needs a float or double argument, not '{}'", conv as char, v.ty.name()),
                                );
                                return None;
                            }
                            let bits = Val {
                                ty: CTy::Int(32, false, Kind::Std),
                                ..v
                            };
                            if conv == b'f' {
                                self.pf_call("__pf_f", vec![bits, precision, w, f], span)?;
                            } else {
                                let c = self.cv(CTy::plain_char(!self.opts.unsigned_char), i128::from(conv));
                                self.pf_call("__pf_eg", vec![bits, precision, w, f, c], span)?;
                            }
                        }
                        b'p' => {
                            if !matches!(&v.ty, CTy::Ptr(p, _) if !matches!(**p, CTy::Func(_))) {
                                self.err("E-PRINTF", cs, format!("'%p' needs a pointer to an object, not '{}'", v.ty.name()));
                                return None;
                            }
                            let v = self.convert(v, &CTy::Int(32, false, Kind::Std), cs, false)?;
                            self.pf_call("__pf_p", vec![v, w, f], span)?;
                        }
                        b'd' | b'i' => {
                            let (t, h) = if long {
                                (CTy::Int(32, true, Kind::Std), "__pf_d32")
                            } else {
                                (CTy::Int(16, true, Kind::Std), "__pf_d16")
                            };
                            let v = self.convert(v, &t, cs, false)?;
                            self.pf_call(h, vec![v, w, f], span)?;
                        }
                        b'u' | b'o' | b'x' | b'X' => {
                            let (t, h) = if long {
                                (CTy::Int(32, false, Kind::Std), "__pf_u32")
                            } else {
                                (CTy::Int(16, false, Kind::Std), "__pf_u16")
                            };
                            let base = match conv {
                                b'u' => 10,
                                b'o' => 8,
                                _ => 16,
                            };
                            let v = self.convert(v, &t, cs, false)?;
                            let (neg, b, up) = (
                                k8(self, 0),
                                k8(self, base),
                                k8(self, u8::from(conv == b'X')),
                            );
                            self.pf_call(h, vec![v, neg, b, up, w, f], span)?;
                        }
                        b'c' => {
                            let v = self.convert(v, &INT, cs, false)?;
                            self.pf_call("__pf_c", vec![v, w, f], span)?;
                        }
                        _ => {
                            let v = self.pf_string(v, cs)?;
                            self.pf_call("__pf_s", vec![v, w, f], span)?;
                        }
                    }
                }
            }
        }
        if !value && !to_buf {
            return Some(self.void_val());
        }
        let end = self.pf_call(if bounded { "__pf_end_n" } else { "__pf_end" }, vec![], span)?;
        match end {
            Some(ex) if value => Some(Val {
                ty: INT,
                ex,
                k: None,
                boolean: false,
            }),
            Some(ex) => {
                self.discard(ex, span, true);
                Some(self.void_val())
            }
            None => Some(self.void_val()),
        }
    }

    /// The argument of a `%s`, as the `const char *` the routines take.
    fn pf_string(&mut self, v: Val, span: Span) -> Option<Val> {
        if !v.ty.is_pointer() {
            self.err("E-PRINTF", span, "'%s' needs a string (a pointer to char)");
            return None;
        }
        let quals = Quals { is_const: true, ..Quals::default() };
        let cp = CTy::Ptr(Box::new(CTy::plain_char(!self.opts.unsigned_char)), quals);
        self.convert(v, &cp, span, false)
    }

    /// A call of one of the `<stdio.h>` routines that gives a value.
    fn pf_value(&mut self, name: &str, vals: Vec<Val>, ty: &CTy, span: Span) -> Option<Val> {
        let ex = self.pf_call(name, vals, span)??;
        Some(Val { ty: ty.clone(), ex, k: None, boolean: false })
    }

    /// The value, computed here and kept in a temporary, so that it may be used later and more than once.
    fn held(&mut self, mut v: Val, span: Span) -> Val {
        self.span = span;
        let mut at = self.cur.len();
        self.freeze_val(&mut v, &mut at);
        v
    }

    /// A call whose callee is a value: a function pointer. The call goes to the dispatcher of the pointer's signature with
    /// the number the pointer holds (`Lower::dispatcher_for`).
    fn call_indirect(&mut self, f: &Expr, args: &[Expr], span: Span, value: bool) -> Option<Val> {
        let fv = self.rv(f)?;
        let CTy::Ptr(pointee, _) = &fv.ty else {
            self.err(
                "E-TYPE",
                f.span,
                format!("'{}' is not a function or a function pointer", fv.ty.name()),
            );
            return None;
        };
        let CTy::Func(fty) = &**pointee else {
            self.err(
                "E-TYPE",
                f.span,
                format!("'{}' is not a function or a function pointer", fv.ty.name()),
            );
            return None;
        };
        let fty = fty.clone();
        if fty.variadic {
            self.unsupported(span, "a call through a pointer to a variadic function (call it by name)");
            return None;
        }
        if fty.ret_or_param_is_agg() {
            self.unsupported(
                span,
                "a call through a pointer to a function that takes or returns a structure"
            );
            return None;
        }
        if fty.unspecified && !args.is_empty() {
            let d = self.diags.error_with(
                "E-ARGS",
                span,
                "the function pointer is declared with `()`, so its parameters are not known here",
            );
            d.help("give the pointer's type a prototype");
            self.fail();
            return None;
        }
        if args.len() != fty.params.len() {
            self.err(
                "E-ARGS",
                span,
                format!(
                    "the function pointer takes {} argument{}, but {} {} given",
                    fty.params.len(),
                    if fty.params.len() == 1 { "" } else { "s" },
                    args.len(),
                    if args.len() == 1 { "was" } else { "were" }
                ),
            );
            return None;
        }
        let did = self.dispatcher_for(&fty, span);
        if let Some(fid) = self.fid {
            self.call_edges.push((fid, did, span));
        }
        let params = self.fsyms[did].params.clone();
        let refs: Vec<&Expr> = std::iter::once(f).chain(args.iter()).collect();
        let _ = refs;
        let argrefs: Vec<&Expr> = args.iter().collect();
        let vals = self.ordered(&argrefs)?;
        let mut out = vec![(
            Place {
                base: Base::Var(params[0]),
                off: 0,
                bit: None,
                idx: None,
                dbit: None,
                ty: Ty::Int(8, false),
            },
            fv.ex.clone(),
        )];
        for (i, v) in vals.into_iter().enumerate() {
            let pt = fty.params[i].clone();
            let v = self.assign_conv(v, &pt, args[i].span)?;
            let place = Place {
                base: Base::Var(params[i + 1]),
                off: 0,
                bit: None,
                idx: None,
                dbit: None,
                ty: pt.ir(),
            };
            out.push((place, self.full(&v)));
        }
        self.span = span;
        if !value || fty.ret == CTy::Void {
            self.emit(St::Call(did, out));
            return Some(self.void_val());
        }
        let rt = fty.ret.clone();
        let ex = Ex::new(ExK::Call(did, out), rt.width(), rt.signed());
        Some(Val {
            ty: rt,
            ex,
            k: None,
            boolean: false,
        })
    }

    // ---- expression statements ------------------------------------------------------------------

    /// Evaluates an expression for its side effects only.
    pub(crate) fn effect(&mut self, e: &Expr) {
        self.effect_of(e, true);
    }

    /// `effect`; with `warn` false (the operand of a `(void)` cast) a value that does nothing is silently dropped.
    fn effect_of(&mut self, e: &Expr, warn: bool) {
        let span = e.span;
        self.span = span;
        match &e.k {
            ExprK::Assign(op, l, r) => {
                self.assign(span, *op, l, r, false);
            }
            ExprK::PreInc(x) | ExprK::PostInc(x) => {
                self.incdec(span, x, 1, false, false);
            }
            ExprK::PreDec(x) | ExprK::PostDec(x) => {
                self.incdec(span, x, -1, false, false);
            }
            ExprK::Call(f, args) => {
                self.call(f, args, span, false);
            }
            ExprK::Comma(a, b) => {
                self.effect(a);
                self.effect_of(b, warn);
            }
            // `(void)x;` (decided from the syntax so a bad type is reported once, by the general path below)
            ExprK::Cast(t, x)
                if matches!(t.spec.base, BaseTy::Void) && t.decl.derive.is_empty() =>
            {
                // `(void)f();` says the result is thrown away on purpose, which `nodiscard` allows (6.7.13.4)
                self.deliberate = matches!(x.k, ExprK::Call(..));
                self.effect_of(x, false);
                self.deliberate = false;
            }
            ExprK::Cond(c, a, b) => {
                let Some(cv) = self.rv(c) else { return };
                let cond = self.truth(&cv);
                let ((), sa) = self.capture(|l| l.effect_of(a, warn));
                let ((), sb) = self.capture(|l| l.effect_of(b, warn));
                self.span = span;
                self.emit(St::If(vec![(cond, sa)], sb));
            }
            ExprK::Binary(op @ (BinOp::LogAnd | BinOp::LogOr), a, b) => {
                let Some(av) = self.rv(a) else { return };
                let c = self.truth(&av);
                let ((), run) = self.capture(|l| l.effect(b));
                self.span = span;
                if run.is_empty() {
                    // the right side does nothing, but the left one may (a call, a volatile read)
                    self.discard(c, span, warn);
                } else {
                    let guard = if *op == BinOp::LogAnd { c } else { not_b(c) };
                    self.emit(St::If(vec![(guard, run)], vec![]));
                }
            }
            _ => {
                // a structure has no value as such: naming one only evaluates how it is reached
                if matches!(e.k, ExprK::Ident(_) | ExprK::Index(..) | ExprK::Member(..))
                    && matches!(self.quietly(|l| l.lvalue_type_of(e)), Some(t @ CTy::Agg(_)) if !t.is_wide())
                {
                    self.lval(e);
                    return;
                }
                let Some(v) = self.rv(e) else { return };
                if v.k.is_some() || v.ty == CTy::Void {
                    return;
                }
                let ex = self.full(&v);
                self.discard(ex, span, warn);
            }
        }
    }

    /// A value computed only for its effects: kept (in a scratch temporary) when evaluating it does something, else dropped with a warning.
    fn discard(&mut self, ex: Ex, span: Span, warn: bool) {
        if const_value(&ex).is_some() {
            return;
        }
        if pure(&ex, &self.vars) {
            if warn {
                self.diags
                    .warn("W-UNUSED", span, "the value of this expression is not used");
            }
            return;
        }
        let t = self.temp(ex.w, ex.signed);
        let place = Place {
            base: Base::Var(t),
            off: 0,
            bit: None,
            idx: None,
            dbit: None,
            ty: Ty::Int(ex.w, ex.signed),
        };
        self.span = span;
        self.emit(St::Assign(place, ex));
    }
}

pub(crate) fn edit_distance(a: &str, b: &str) -> usize {
    let (a, b): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
    let mut prev: Vec<usize> = (0..=b.len()).collect();
    for i in 1..=a.len() {
        let mut cur = vec![i];
        for j in 1..=b.len() {
            let c = usize::from(a[i - 1] != b[j - 1]);
            cur.push((prev[j] + 1).min(cur[j - 1] + 1).min(prev[j - 1] + c));
        }
        prev = cur;
    }
    prev[b.len()]
}

fn deprecated_text(name: &str, msg: &str) -> String {
    if msg.is_empty() { format!("'{name}' is deprecated") } else { format!("'{name}' is deprecated: {msg}") }
}

fn nodiscard_text(name: &str, msg: &str) -> String {
    let base = format!("the result of '{name}' is not used, but it is declared 'nodiscard'");
    if msg.is_empty() { base } else { format!("{base}: {msg}") }
}
