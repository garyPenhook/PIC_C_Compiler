//! A value stored in one bit (a bit-field of one bit, a register bit such as `LATB0`): `LATB0 = RB4`, `EN = x > 5`,
//! `LATB1 ^= 1`. The value is a truth, so it is never made as a 0 or 1 and tested again: the statement becomes a branch on what
//! decides it, with a set in one arm and a clear in the other, or a toggle when the bit takes its own opposite. The bit is
//! written once either way, as a `volatile` one must be.

use super::{all_bodies, blocks_mut};
use crate::ir::*;
use crate::types::Ty;

/// What matters here of a variable.
struct Seen {
    by_ref: bool,
    volatile: bool,
}

/// Run last, before code generation: the other passes know the plain assignment better.
pub fn direct_bits(p: &mut Program) {
    let vars: Vec<Seen> = p.vars.iter().map(|v| Seen { by_ref: v.by_ref, volatile: v.volatile }).collect();
    for (_, body) in all_bodies(p) {
        block(body, &vars);
    }
}

fn block(b: &mut [S], vars: &[Seen]) {
    for s in b {
        if let St::Assign(p, e) = &s.st
            && p.bit.is_some()
            && direct(p, vars)
            && e.as_const().is_none()
            && let Some(c) = low_bit(e, vars)
        {
            let own = matches!(&c.k, ExK::NotB(x) if matches!(&x.k, ExK::Load(q) if q == p));
            let set = |v| vec![S { st: St::SetBit(p.clone(), v), span: s.span }];
            s.st = if own { St::ToggleBit(p.clone()) } else { St::If(vec![(c, set(true))], set(false)) };
        }
        for sub in blocks_mut(&mut s.st) {
            block(sub, vars);
        }
    }
}

/// A place at a fixed address.
fn direct(p: &Place, vars: &[Seen]) -> bool {
    p.idx.is_none()
        && p.dbit.is_none()
        && match p.base {
            Base::Var(v) => !vars[v].by_ref,
            Base::Abs { .. } => true,
            _ => false,
        }
}

/// The condition that holds when bit 0 of `e` is set; each operand of `e` is read once in it, as in `e`.
fn low_bit(e: &Ex, vars: &[Seen]) -> Option<Ex> {
    let not = |x: Ex| match x.k {
        ExK::NotB(inner) => *inner,
        _ => Ex::new(ExK::NotB(Box::new(x)), 8, false),
    };
    match &e.k {
        ExK::Cmp(..) | ExK::NotB(_) | ExK::AndAlso(..) | ExK::OrElse(..) => {
            // `!bit` in the form a toggle is known by
            if let ExK::NotB(x) = &e.k
                && matches!(&x.k, ExK::Load(q) if q.bit.is_some())
            {
                return Some(not((**x).clone()));
            }
            if let ExK::Cmp(k @ (CmpKind::Eq | CmpKind::Ne), a, b) = &e.k
                && let Some(bit) = bit_load(a)
                && let Some(c @ (0 | 1)) = b.as_const()
            {
                return Some(if (*k == CmpKind::Eq) == (c == 1) { bit } else { not(bit) });
            }
            Some(e.clone())
        }
        ExK::Conv(x) => low_bit(x, vars),
        ExK::Com(x) => low_bit(x, vars).map(not),
        ExK::Bin(BinKind::And, x, k) | ExK::Bin(BinKind::And, k, x) if k.as_const().is_some_and(|k| k & 1 == 1) => low_bit(x, vars),
        ExK::Bin(BinKind::Or, x, k) | ExK::Bin(BinKind::Or, k, x) if k.as_const().is_some_and(|k| k & 1 == 0) => low_bit(x, vars),
        ExK::Bin(BinKind::Xor, x, k) | ExK::Bin(BinKind::Xor, k, x) if k.as_const().is_some() => {
            let c = low_bit(x, vars)?;
            Some(if k.as_const()? & 1 == 1 { not(c) } else { c })
        }
        ExK::Bin(BinKind::Shr, x, k) => {
            let k = k.as_const()?;
            bit_of(x, k, vars)
        }
        ExK::Load(q) if q.bit.is_some() => Some(e.clone()),
        ExK::Load(_) => bit_of(e, 0, vars),
        _ => None,
    }
}

/// `Load` of a one-bit place, under the conversions that widen it.
fn bit_load(e: &Ex) -> Option<Ex> {
    match &e.k {
        ExK::Load(q) if q.bit.is_some() => Some(e.clone()),
        ExK::Conv(x) if !x.signed => bit_load(x),
        _ => None,
    }
}

/// Whether one byte of `q` may be read for the whole. Not of a register of more bytes: reading the low byte of a 16-bit
/// timer is what loads the high one (DS40001799F, 26.1, PDF p. 257). Nor of such a `volatile` variable.
fn in_part(q: &Place, vars: &[Seen]) -> bool {
    q.width() <= 8 || matches!(q.base, Base::Var(v) if !vars[v].volatile)
}

/// Bit `k` of a variable or register, perhaps widened, as a one-bit load.
fn bit_of(e: &Ex, k: u32, vars: &[Seen]) -> Option<Ex> {
    match &e.k {
        ExK::Conv(x) if k < u32::from(x.w) => bit_of(x, k, vars),
        ExK::Load(q)
            if q.bit.is_none()
                && direct(q, vars)
                && in_part(q, vars)
                && matches!(q.ty, Ty::Int(..) | Ty::Bool)
                && k < u32::from(q.width()) =>
        {
            let bit = Place { off: q.off + k / 8, bit: Some((k % 8) as u8), ty: Ty::Int(8, false), ..q.clone() };
            Some(Ex::new(ExK::Load(bit), 8, false))
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_wide_register_or_volatile_is_read_whole() {
        let load = |base, w: u16| {
            Ex::new(ExK::Load(Place { base, off: 0, bit: None, idx: None, dbit: None, ty: Ty::Int(w as _, false) }), w as _, false)
        };
        let vars = [Seen { by_ref: false, volatile: false }, Seen { by_ref: false, volatile: true }];
        assert!(bit_of(&load(Base::Var(0), 16), 15, &vars).is_some());
        assert!(bit_of(&load(Base::Var(1), 8), 7, &vars).is_some());
        assert!(bit_of(&load(Base::Var(1), 16), 15, &vars).is_none());
    }
}
