//! Sums of bytes that a condition keeps in a byte. C works `i + 1` in an `int`, but inside `while (i < n)` with bytes `i`
//! and `n` the sum is at most 255: an index or a multiply operand made of it is worked out in one byte and widened, which
//! is an FSR add in place of a 16-bit sum, and one `mulwf` in place of a multiply routine. For the 8-bit targets.
//!
//! The same bounds tell when a signed `/` or `%` by a power of two has nothing to correct for a negative value, and a
//! remainder by a power of two becomes a mask of the low byte.
//!
//! The bounds come from the conditions of `if`, `while`, `&&` and `||`, and from the limits of a `For` loop, on the
//! routine's own unsigned bytes whose address is never taken. A bound holds until the variable is written.

use super::{all_bodies, as_i64, collect_asm, scan, w_block, w_ex, whole_var, Acc, Visit};
use crate::codegen16::low8;
use crate::ir::*;
use crate::types::Ty;
use std::collections::{HashMap, HashSet};

/// What is known where an expression is evaluated.
#[derive(Clone, Default)]
struct Env {
    /// The least and the greatest value of a variable; a variable not here is anything a byte holds.
    range: HashMap<VarId, (i64, i64)>,
    /// `(a, b, d)`: `b - a >= d`, `d` being 1 (`a < b`) or 0 (`a <= b`).
    below: Vec<(VarId, VarId, i64)>,
}

impl Env {
    fn get(&self, v: VarId) -> (i64, i64) {
        self.range.get(&v).copied().unwrap_or((0, 255))
    }
    fn set(&mut self, v: VarId, lo: i64, hi: i64) {
        let (l, h) = self.get(v);
        self.range.insert(v, (l.max(lo), h.min(hi)));
    }
    fn forget(&mut self, written: &HashSet<VarId>) {
        self.range.retain(|v, _| !written.contains(v));
        self.below.retain(|(a, b, _)| !written.contains(a) && !written.contains(b));
    }
}

enum Term {
    Var(VarId),
    Const(i64),
}

/// A sum being bounded: the variables added and taken away, and the range of the rest.
#[derive(Default)]
struct Sum {
    plus: Vec<VarId>,
    minus: Vec<VarId>,
    lo: i64,
    hi: i64,
}

fn limits(w: u8, signed: bool) -> (i64, i64) {
    if signed {
        (-(1i64 << (w - 1)), (1i64 << (w - 1)) - 1)
    } else {
        (0, (1i64 << w) - 1)
    }
}

/// Whether `Conv(x)` to `w`/`signed` has the value of `x`, whatever that value is.
fn keeps_value(x: &Ex, w: u8, signed: bool) -> bool {
    (x.w == w && x.signed == signed) || (w > x.w && (signed || !x.signed))
}

struct Pass<'a> {
    vars: &'a [Var],
    tracked: HashSet<VarId>,
}

impl Pass<'_> {
    fn var(&self, p: &Place) -> Option<VarId> {
        whole_var(p, self.vars).filter(|v| self.tracked.contains(v))
    }

    fn term(&self, e: &Ex) -> Option<Term> {
        match &e.k {
            ExK::Const(c) => Some(Term::Const(as_i64(*c, e.w, e.signed))),
            ExK::Load(p) if e.w == 8 && !e.signed => self.var(p).map(Term::Var),
            ExK::Conv(x) if keeps_value(x, e.w, e.signed) => self.term(x),
            _ => None,
        }
    }

    /// Records what `c` being `truth` says.
    fn assume(&self, env: &mut Env, c: &Ex, truth: bool) {
        match &c.k {
            ExK::NotB(x) => self.assume(env, x, !truth),
            ExK::AndAlso(a, b) if truth => {
                self.assume(env, a, true);
                self.assume(env, b, true);
            }
            ExK::OrElse(a, b) if !truth => {
                self.assume(env, a, false);
                self.assume(env, b, false);
            }
            ExK::Cmp(k, a, b) => {
                let k = if truth { *k } else { k.negate() };
                // `(x < y) != 0`, as a test of a test
                if matches!(a.k, ExK::Cmp(..) | ExK::AndAlso(..) | ExK::OrElse(..) | ExK::NotB(..)) && b.as_const() == Some(0) && matches!(k, CmpKind::Eq | CmpKind::Ne) {
                    self.assume(env, a, k == CmpKind::Ne);
                    return;
                }
                match (self.term(a), self.term(b)) {
                    (Some(Term::Var(v)), Some(Term::Const(c))) => bound(env, v, k, c),
                    (Some(Term::Const(c)), Some(Term::Var(v))) => bound(env, v, k.swap(), c),
                    (Some(Term::Var(x)), Some(Term::Var(y))) => {
                        let (x, y, d) = match k {
                            CmpKind::Lt => (x, y, 1),
                            CmpKind::Le => (x, y, 0),
                            CmpKind::Gt => (y, x, 1),
                            CmpKind::Ge => (y, x, 0),
                            _ => return,
                        };
                        let (xl, _) = env.get(x);
                        let (_, yh) = env.get(y);
                        env.set(x, 0, yh - d);
                        env.set(y, xl + d, 255);
                        env.below.push((x, y, d));
                    }
                    _ => {}
                }
            }
            _ => {}
        }
    }

    /// Adds `e`, times `sign`, to the sum. None where its value is not known to stay inside its type's range.
    fn add(&self, env: &Env, e: &Ex, sign: i64, s: &mut Sum) -> Option<()> {
        let interval = |s: &mut Sum, lo: i64, hi: i64| {
            s.lo += if sign > 0 { lo } else { -hi };
            s.hi += if sign > 0 { hi } else { -lo };
        };
        match &e.k {
            ExK::Const(c) => {
                let c = as_i64(*c, e.w, e.signed);
                interval(s, c, c);
            }
            ExK::Load(p) if e.w == 8 && !e.signed => match self.var(p) {
                Some(v) if sign > 0 => s.plus.push(v),
                Some(v) => s.minus.push(v),
                None => interval(s, 0, 255),
            },
            // the same width: the sum is modular either way, so the parts add up whatever the signs
            ExK::Conv(x) if x.w == e.w => self.add(env, x, sign, s)?,
            ExK::Conv(x) if keeps_value(x, e.w, e.signed) => {
                let (lo, hi) = self.range(env, x)?;
                interval(s, lo, hi);
            }
            ExK::Bin(op @ (BinKind::Add | BinKind::Sub), a, b) if a.w == e.w && b.w == e.w => {
                self.add(env, a, sign, s)?;
                self.add(env, b, if *op == BinKind::Add { sign } else { -sign }, s)?;
            }
            _ => return None,
        }
        Some(())
    }

    /// The least and greatest value of `e`, when it is sure to be that and not wrapped.
    fn range(&self, env: &Env, e: &Ex) -> Option<(i64, i64)> {
        let mut s = Sum::default();
        self.add(env, e, 1, &mut s)?;
        let (mut lo, mut hi) = (s.lo, s.hi);
        let mut minus = s.minus;
        for y in s.plus {
            let (yl, yh) = env.get(y);
            // `y - x` with `x < y`: at least 1, however the two ranges overlap
            let paired = env.below.iter().find_map(|&(x, b, d)| if b == y { minus.iter().position(|&m| m == x).map(|i| (i, d)) } else { None });
            if let Some((i, d)) = paired {
                let x = minus.swap_remove(i);
                let (xl, xh) = env.get(x);
                lo += (yl - xh).max(d);
                hi += yh - xl;
            } else {
                lo += yl;
                hi += yh;
            }
        }
        for x in minus {
            let (xl, xh) = env.get(x);
            lo -= xh;
            hi -= xl;
        }
        let (min, max) = limits(e.w, e.signed);
        (lo >= min && hi <= max && lo <= hi).then_some((lo, hi))
    }

    /// The least and greatest value `e` can have, read by its own signedness. Unlike `range` it always answers: what is
    /// not known, or could wrap, is anything its type holds.
    fn bounds(&self, env: &Env, e: &Ex) -> (i64, i64) {
        let all = limits(e.w, e.signed);
        let (lo, hi) = match &e.k {
            ExK::Const(c) => (as_i64(*c, e.w, e.signed), as_i64(*c, e.w, e.signed)),
            ExK::Load(p) if e.w == 8 && !e.signed => self.var(p).map_or(all, |v| env.get(v)),
            ExK::Conv(x) => self.bounds(env, x),
            ExK::Bin(op, a, b) if a.w == e.w => {
                let ((al, ah), (bl, bh)) = (self.bounds(env, a), self.bounds(env, b));
                let k = b.as_const().map(|c| as_i64(c, b.w, b.signed));
                match op {
                    BinKind::Add if b.w == e.w => (al + bl, ah + bh),
                    BinKind::Sub if b.w == e.w => (al - bh, ah - bl),
                    BinKind::Mul if b.w == e.w && al >= 0 && bl >= 0 => (al.saturating_mul(bl), ah.saturating_mul(bh)),
                    BinKind::And if al >= 0 && bl >= 0 => (0, ah.min(bh)),
                    BinKind::And if al >= 0 => (0, ah),
                    BinKind::And if bl >= 0 => (0, bh),
                    BinKind::Shl if al >= 0 => match k {
                        Some(k) if (0..16).contains(&k) => (al.saturating_mul(1 << k), ah.saturating_mul(1 << k)),
                        _ => all,
                    },
                    BinKind::Shr if al >= 0 => match k {
                        Some(k) if (0..32).contains(&k) => (al >> k, ah >> k),
                        _ => (0, ah),
                    },
                    BinKind::Div if al >= 0 => match k {
                        Some(k) if k > 0 => (al / k, ah / k),
                        _ => all,
                    },
                    BinKind::Mod if al >= 0 => match k {
                        Some(k) if k > 0 => (0, ah.min(k - 1)),
                        _ => all,
                    },
                    _ => all,
                }
            }
            ExK::Cmp(..) | ExK::AndAlso(..) | ExK::OrElse(..) | ExK::NotB(..) => (0, 1),
            _ => all,
        };
        if lo >= all.0 && hi <= all.1 { (lo, hi) } else { all }
    }

    /// Signed `/` and `%` by a constant power of two, of a value that cannot be negative (`(i + 1) % 8` for a byte `i`,
    /// an `int` in C): the unsigned operation, which needs no sign correction. A remainder by up to 256, signed or not,
    /// is a mask of the low byte.
    fn reduce_pow2(&self, env: &Env, e: &mut Ex) {
        let ExK::Bin(op @ (BinKind::Div | BinKind::Mod), a, b) = &e.k else { return };
        let Some(c) = b.as_const() else { return };
        let (w, signed, op) = (e.w, e.signed, *op);
        if w <= 8 && !signed || a.w != w || b.w != w || !c.is_power_of_two() || c < 2 {
            return;
        }
        if signed && (as_i64(c, b.w, b.signed) < 0 || self.bounds(env, a).0 < 0) {
            return;
        }
        let new = if op == BinKind::Mod && c <= 256 && self.low_byte_suffices(a) {
            // the `And` also keeps a low byte that was read as signed from being sign-extended
            Ex::new(ExK::Bin(BinKind::And, Box::new(low8(a, self.vars)), Box::new(Ex::konst(c - 1, 8, false))), 8, false)
        } else if signed {
            let x = Ex::new(ExK::Conv(a.clone()), w, false);
            Ex::new(ExK::Bin(op, Box::new(x), Box::new(Ex::konst(c, w, false))), w, false)
        } else {
            return;
        };
        *e = Ex::new(ExK::Conv(Box::new(new)), w, signed);
    }

    /// Whether `e` may be cut to its low byte: every wider object it reads is a variable that is not `volatile`. One that
    /// is, or one reached through a pointer (which may point to a `volatile` object), is read whole, as written.
    fn low_byte_suffices(&self, e: &Ex) -> bool {
        struct R<'a>(&'a [Var], bool);
        impl Visit for R<'_> {
            fn ex(&mut self, e: &Ex) {
                if let ExK::Load(p) = &e.k
                    && p.width() > 8
                {
                    self.1 &= matches!(p.base, Base::Var(v) if !self.0[v].volatile);
                }
            }
        }
        let mut r = R(self.vars, true);
        w_ex(&mut r, e);
        r.1
    }

    /// The low byte of a sum, worked in bytes.
    fn low(&self, e: &Ex) -> Option<Ex> {
        let byte = |k| Some(Ex::new(k, 8, false));
        match &e.k {
            ExK::Const(c) => Some(Ex::konst(*c, 8, false)),
            ExK::Load(_) if e.w == 8 && !e.signed => Some(e.clone()),
            ExK::Conv(x) if x.w == 8 && !x.signed => self.low(x),
            ExK::Conv(x) if x.w == e.w => self.low(x),
            ExK::Bin(op @ (BinKind::Add | BinKind::Sub), a, b) => byte(ExK::Bin(*op, Box::new(self.low(a)?), Box::new(self.low(b)?))),
            _ => None,
        }
    }

    /// A sum wider than a byte that stays in one, as the byte sum widened.
    fn narrowed(&self, env: &Env, e: &Ex) -> Option<Ex> {
        // Widening on the way to `e` leaves a value of 0 to 255 as it is.
        let mut x = e;
        while let ExK::Conv(i) = &x.k
            && i.w <= x.w
            && i.w > 8
        {
            x = i;
        }
        if x.w <= 8 || !matches!(x.k, ExK::Bin(BinKind::Add | BinKind::Sub, ..)) {
            return None;
        }
        let (lo, hi) = self.range(env, x)?;
        if lo < 0 || hi > 255 {
            return None;
        }
        Some(Ex::new(ExK::Conv(Box::new(self.low(x)?)), e.w, e.signed))
    }

    /// An index: the element number itself, or one scaled by the element size.
    fn index(&self, env: &Env, e: &mut Ex) {
        if let ExK::Bin(BinKind::Shl | BinKind::Mul, x, k) = &mut e.k
            && k.as_const().is_some()
        {
            if let Some(n) = self.narrowed(env, x) {
                **x = n;
            }
            self.scale_in_byte(env, e);
        } else if let Some(n) = self.narrowed(env, e) {
            *e = n;
        }
    }

    /// An element number scaled by the element size where the product fits a byte (`((i + 3) & 15) * 5`): one byte is
    /// multiplied or shifted and widened, instead of 16 bits.
    fn scale_in_byte(&self, env: &Env, e: &mut Ex) {
        let ExK::Bin(op @ (BinKind::Mul | BinKind::Shl), x, k) = &e.k else { return };
        let Some(c) = k.as_const() else { return };
        let (lo, hi) = self.bounds(env, e);
        if e.w <= 8 || c > 255 || lo < 0 || hi > 255 || !self.low_byte_suffices(x) {
            return;
        }
        let byte = Ex::new(ExK::Bin(*op, Box::new(low8(x, self.vars)), Box::new(Ex::konst(c, 8, false))), 8, false);
        *e = Ex::new(ExK::Conv(Box::new(byte)), e.w, e.signed);
    }

    fn place(&self, env: &Env, p: &mut Place) {
        if let Some(i) = &mut p.idx {
            self.ex(env, i);
            self.index(env, i);
        }
        if let Some(i) = &mut p.dbit {
            self.ex(env, i);
        }
    }

    fn ex(&self, env: &Env, e: &mut Ex) {
        match &mut e.k {
            ExK::Const(_) | ExK::FuncAddr(_) | ExK::FlashAddr(..) | ExK::StrEq(..) => {}
            ExK::Load(p) | ExK::Addr(p) => self.place(env, p),
            ExK::Neg(x) | ExK::Com(x) | ExK::Conv(x) | ExK::NotB(x) | ExK::Abs(x) => self.ex(env, x),
            ExK::Bin(_, a, b) | ExK::Cmp(_, a, b) => {
                self.ex(env, a);
                self.ex(env, b);
            }
            ExK::AndAlso(a, b) => {
                self.ex(env, a);
                let mut then = env.clone();
                self.assume(&mut then, a, true);
                self.ex(&then, b);
            }
            ExK::OrElse(a, b) => {
                self.ex(env, a);
                let mut other = env.clone();
                self.assume(&mut other, a, false);
                self.ex(&other, b);
            }
            ExK::Call(_, args) => {
                for (p, a) in args {
                    self.place(env, p);
                    self.ex(env, a);
                }
            }
        }
        self.reduce_pow2(env, e);
        // also the product of a pointer's arithmetic (`&records[i]`), which is no index
        self.scale_in_byte(env, e);
        // A product is one hardware multiply where both factors are bytes.
        if e.w >= 16
            && let ExK::Bin(BinKind::Mul, a, b) = &mut e.k
        {
            let is_byte = |x: &Ex| match &x.k {
                ExK::Conv(i) => i.w == 8 && !i.signed,
                ExK::Const(v) => *v <= 0xFF,
                _ => false,
            };
            let (na, nb) = (self.narrowed(env, a), self.narrowed(env, b));
            if (na.is_some() || is_byte(a)) && (nb.is_some() || is_byte(b)) {
                if let Some(n) = na {
                    **a = n;
                }
                if let Some(n) = nb {
                    **b = n;
                }
            }
        }
    }

    /// The tracked variables these statements write.
    fn written(&self, b: &[S]) -> HashSet<VarId> {
        struct W<'a>(&'a HashSet<VarId>, HashSet<VarId>);
        impl W<'_> {
            fn put(&mut self, p: &Place) {
                if let Base::Var(v) = p.base
                    && self.0.contains(&v)
                {
                    self.1.insert(v);
                }
            }
        }
        impl Visit for W<'_> {
            fn place(&mut self, p: &Place, a: Acc) {
                if a != Acc::Read {
                    self.put(p);
                }
            }
            // a recursive call stores the parameters
            fn call(&mut self, _: FuncId, args: &[(Place, Ex)]) {
                for (p, _) in args {
                    self.put(p);
                }
            }
        }
        let mut w = W(&self.tracked, HashSet::new());
        w_block(&mut w, b);
        w.1
    }

    fn block(&self, mut env: Env, b: &mut [S]) {
        for s in b {
            let written = self.written(std::slice::from_ref(s));
            // inside a loop, what the loop writes may have been written by an earlier pass
            let mut inner = env.clone();
            inner.forget(&written);
            match &mut s.st {
                St::Assign(p, e) => {
                    self.place(&env, p);
                    self.ex(&env, e);
                }
                St::Add(p, _) | St::SetBit(p, _) | St::ToggleBit(p) | St::Clear(p) => self.place(&env, p),
                St::Call(_, args) => {
                    for (p, a) in args {
                        self.place(&env, p);
                        self.ex(&env, a);
                    }
                }
                St::If(arms, other) => {
                    let mut rest = env.clone();
                    for (c, body) in arms {
                        self.ex(&rest, c);
                        let mut then = rest.clone();
                        self.assume(&mut then, c, true);
                        self.block(then, body);
                        self.assume(&mut rest, c, false);
                    }
                    self.block(rest, other);
                }
                St::While(c, body) => {
                    self.ex(&inner, c);
                    self.assume(&mut inner, c, true);
                    self.block(inner, body);
                }
                St::Repeat(body, c) => {
                    self.block(inner.clone(), body);
                    self.ex(&inner, c);
                }
                St::For { var, from, limit, step, body, .. } => {
                    self.ex(&env, from);
                    self.ex(&env, limit);
                    if let Some(v) = self.var(var)
                        && !self.written(body).contains(&v)
                    {
                        let (first, last) = (self.term(from), self.term(limit));
                        let (low, high) = if *step > 0 { (first, last) } else { (last, first) };
                        match low {
                            Some(Term::Const(c)) => inner.set(v, c, 255),
                            Some(Term::Var(x)) if !written.contains(&x) => {
                                let (xl, _) = inner.get(x);
                                inner.set(v, xl, 255);
                                inner.below.push((x, v, 0));
                            }
                            _ => {}
                        }
                        match high {
                            Some(Term::Const(c)) => inner.set(v, 0, c),
                            Some(Term::Var(x)) if !written.contains(&x) => {
                                let (_, xh) = inner.get(x);
                                inner.set(v, 0, xh);
                                inner.below.push((v, x, 0));
                            }
                            _ => {}
                        }
                    }
                    self.block(inner, body);
                }
                St::Count { body, .. } | St::Save { body, .. } => self.block(inner, body),
                _ => {}
            }
            env.forget(&written);
        }
    }
}

/// `v k c` holds.
fn bound(env: &mut Env, v: VarId, k: CmpKind, c: i64) {
    let (lo, hi) = env.get(v);
    match k {
        CmpKind::Lt => env.set(v, 0, c - 1),
        CmpKind::Le => env.set(v, 0, c),
        CmpKind::Gt => env.set(v, c + 1, 255),
        CmpKind::Ge => env.set(v, c, 255),
        CmpKind::Eq => env.set(v, c, c),
        CmpKind::Ne if c == lo => env.set(v, c + 1, 255),
        CmpKind::Ne if c == hi => env.set(v, 0, c - 1),
        CmpKind::Ne => {}
    }
}

/// Whether every `goto` goes forward to a label of a block it is inside (a `continue`, or a `break` of a `switch`). Then
/// what holds on the way down the text holds however a label is reached.
fn jumps_stay(body: &[S]) -> bool {
    /// The labels that are still to come in this block and the ones around it may be jumped to.
    fn walk(b: &[S], open: &mut Vec<LabelId>) -> bool {
        let depth = open.len();
        open.extend(b.iter().filter_map(|s| if let St::Label(l) = s.st { Some(l) } else { None }));
        let ok = b.iter().all(|s| match &s.st {
            St::Label(l) => {
                if let Some(i) = open.iter().rposition(|x| x == l) {
                    open.remove(i);
                }
                true
            }
            St::Goto(l) => open.contains(l),
            St::GoSub(_) | St::SubRet => false,
            St::If(arms, other) => arms.iter().all(|(_, b)| walk(b, open)) && walk(other, open),
            St::While(_, b) | St::Repeat(b, _) | St::For { body: b, .. } | St::Count { body: b, .. } | St::Save { body: b, .. } => walk(b, open),
            _ => true,
        });
        open.truncate(depth);
        ok
    }
    walk(body, &mut Vec::new())
}

pub fn narrow_bounded_sums(p: &mut Program) {
    let mut taken: HashSet<VarId> = HashSet::new();
    let mut asm: Vec<&String> = Vec::new();
    let mut bodies: Vec<&[S]> = p.funcs.iter().map(|f| &f.body[..]).collect();
    bodies.push(&p.main.body);
    for body in bodies {
        taken.extend(scan(body).addr);
        collect_asm(body, &mut asm);
    }
    let tracked = p
        .vars
        .iter()
        .enumerate()
        .filter(|(v, var)| {
            matches!(var.kind, VarKind::Local | VarKind::Param | VarKind::Hidden)
                && var.bytes == 1
                && matches!(var.ty, Ty::Int(8, false))
                && !var.volatile
                && !var.by_ref
                && !var.persistent
                && !taken.contains(v)
                && !asm.iter().any(|a| a.contains(var.asm.as_str()))
        })
        .map(|(v, _)| v)
        .collect();
    let vars = p.vars.clone();
    let pass = Pass { vars: &vars, tracked };
    for (_, body) in all_bodies(p) {
        if jumps_stay(body) {
            pass.block(Env::default(), body);
        }
    }
}
