//! Addresses of array elements: constants in an index go into the address of the array, and an index kept while a value is worked
//! out is kept as the byte it is made of.

use super::{Cnt, S, all_bodies, blocks_mut, m_block, scan, stmt_places, w_block, whole_var};
use crate::ir::*;
use crate::types::Ty;
use std::collections::{HashMap, HashSet};

/// `e` as `x + k`, `x` made of unsigned bytes by additions, multiplications and shifts to the left, so that it is never negative.
/// (All in 16 bits, as addresses are.)
fn split(e: &Ex) -> Option<(Ex, u32)> {
    if e.w != 16 {
        return None;
    }
    match &e.k {
        ExK::Conv(x) if x.w == 8 && !x.signed => Some((e.clone(), 0)),
        ExK::Bin(BinKind::Add, a, b) if b.as_const().is_some() => split(a).map(|(x, k)| (x, k.wrapping_add(b.as_const().unwrap_or(0)))),
        ExK::Bin(BinKind::Add, a, b) if a.as_const().is_some() => split(b).map(|(x, k)| (x, k.wrapping_add(a.as_const().unwrap_or(0)))),
        ExK::Bin(BinKind::Sub, a, b) if b.as_const().is_some() => split(a).map(|(x, k)| (x, k.wrapping_sub(b.as_const().unwrap_or(0)))),
        ExK::Bin(op @ (BinKind::Mul | BinKind::Shl), a, b) => {
            let c = b.as_const().filter(|&c| *op == BinKind::Mul || c < 16)?;
            let (x, k) = split(a)?;
            let k = if *op == BinKind::Mul { k.wrapping_mul(c) } else { k << c };
            Some((Ex::new(ExK::Bin(*op, Box::new(x), b.clone()), 16, e.signed), k))
        }
        _ => None,
    }
}

/// `a[i + 1]` is `(a + 1)[i]`: the constant is added to the address when the program is built. Only where the new start still lies in
/// the object. After `narrow_bounded_sums`: a sum that fits a byte is best left, as `a[i]` and `a[i + 1]` then share the code of `a`.
pub fn index_constants(p: &mut Program) {
    let size: Vec<Option<u32>> = p.vars.iter().map(|v| (!v.by_ref).then_some(v.bytes)).collect();
    let mut fix = |pl: &mut Place| {
        let (Base::Var(v), Some(ix)) = (&pl.base, &pl.idx) else { return };
        let (Some(bytes), Some((x, k))) = (size[*v], split(ix)) else { return };
        let off = pl.off.wrapping_add(k) & 0xFFFF;
        if k & 0xFFFF != 0 && off < bytes {
            pl.off = off;
            pl.idx = Some(Box::new(x));
        }
    };
    for (_, body) in all_bodies(p) {
        m_block(body, &mut |e: &mut Ex| {
            if let ExK::Load(pl) | ExK::Addr(pl) = &mut e.k {
                fix(pl);
            }
        });
        stmt_places(body, &mut fix, &mut |_| {});
    }
}

/// The one thing `e` reads, when that is a byte widened as an unsigned value and the rest is arithmetic with constants.
fn only_byte(e: &Ex) -> Option<&Ex> {
    match &e.k {
        ExK::Conv(x)
            if x.w == 8
                && !x.signed
                && matches!(&x.k, ExK::Load(pl) if matches!(pl.base, Base::Var(_)) && pl.idx.is_none() && pl.bit.is_none() && pl.dbit.is_none()) =>
        {
            Some(x)
        }
        ExK::Bin(BinKind::Add | BinKind::Sub | BinKind::Mul | BinKind::Shl, a, b) if b.as_const().is_some() => only_byte(a),
        _ => None,
    }
}

/// `T = i * 3; ...; a[T] = v` with a 16-bit front-end temporary written once and read once keeps `i` instead, a byte, and the
/// arithmetic is done where `T` was read.
pub(super) fn narrow_kept_index(p: &mut Program) -> bool {
    let mut cnt = Cnt { reads: HashMap::new(), writes: HashMap::new() };
    let mut addr = HashSet::new();
    let mut made: HashMap<VarId, Ex> = HashMap::new();
    let vars = p.vars.clone();
    for (_, body) in all_bodies(p) {
        w_block(&mut cnt, body);
        addr.extend(scan(body).addr);
    }
    fn writes(b: &mut Vec<S>, good: &dyn Fn(VarId) -> bool, vars: &[Var], made: &mut HashMap<VarId, Ex>) {
        for s in b {
            if let St::Assign(d, e) = &mut s.st
                && let Some(t) = whole_var(d, vars)
                && good(t)
                && e.w == 16
                && !matches!(d.ty, Ty::Float)
                && let Some(x) = only_byte(e).cloned()
            {
                let byte = Place { ty: Ty::Int(8, false), ..d.clone() };
                let mut later = e.clone();
                put(&mut later, &byte);
                made.insert(t, later);
                *d = byte;
                *e = x;
            }
            for sub in blocks_mut(&mut s.st) {
                writes(sub, good, vars, made);
            }
        }
    }
    /// The byte read in `e` (see `only_byte`) replaced by a read of `from`.
    fn put(e: &mut Ex, from: &Place) {
        match &mut e.k {
            ExK::Conv(x) => **x = Ex::new(ExK::Load(from.clone()), 8, false),
            ExK::Bin(_, a, _) => put(a, from),
            _ => unreachable!(),
        }
    }
    // read as a whole, or left alone
    let mut whole: HashSet<VarId> = HashSet::new();
    for (_, body) in all_bodies(p) {
        m_block(body, &mut |e: &mut Ex| {
            if let ExK::Load(pl) = &e.k
                && let Some(t) = whole_var(pl, &vars)
                && e.w == 16
            {
                whole.insert(t);
            }
        });
    }
    let good = |t: VarId| {
        let v = &vars[t];
        v.name == "(temporary)"
            && v.kind == VarKind::Hidden
            && v.bytes == 2
            && !v.volatile
            && !v.by_ref
            && v.init.is_none()
            && !addr.contains(&t)
            && whole.contains(&t)
            && cnt.reads.get(&t) == Some(&1)
            && cnt.writes.get(&t) == Some(&1)
    };
    for (_, body) in all_bodies(p) {
        if !scan(body).asm {
            writes(body, &good, &vars, &mut made);
        }
    }
    if made.is_empty() {
        return false;
    }
    for t in made.keys() {
        p.vars[*t].bytes = 1;
        p.vars[*t].ty = Ty::Int(8, false);
    }
    for (_, body) in all_bodies(p) {
        m_block(body, &mut |e: &mut Ex| {
            if let ExK::Load(pl) = &e.k
                && e.w == 16
                && let Some(t) = whole_var(pl, &vars)
                && let Some(x) = made.get(&t)
            {
                *e = Ex::new(x.k.clone(), 16, e.signed);
            }
        });
    }
    true
}
