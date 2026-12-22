//! The enhanced mid-range core reads data and program memory through the same register: an FSR value with bit 15 set is a program
//! word, one without it is data (DS40002325C, 9.6, PDF p. 57). A read through a generic pointer (24 bits, bit 23 set for data)
//! therefore needs no choice between the two arms the front end writes (`expr::read_generic`): both would load the same 16 bits
//! into an FSR. Nor does a test for null look at the third byte: an address in program memory has bit 15 set, and null is zero.

use super::{all_bodies, blocks_mut, conv16, generic_var, m_block};
use crate::ir::*;

/// Keeps the data arm of each such choice and compares pointers with null in 16 bits. Returns whether anything changed.
pub(super) fn one_space(p: &mut Program) -> bool {
    let vars = p.vars.clone();
    // (a 24-bit value is a generic pointer only when the program has no 24-bit integer)
    let pointers = !p.has_int24;
    let mut changed = false;
    for (_, body) in all_bodies(p) {
        changed |= block(body);
    }
    if changed && pointers {
        for (_, body) in all_bodies(p) {
            m_block(body, &mut |e| {
                if let ExK::Cmp(CmpKind::Eq | CmpKind::Ne, a, z) = &mut e.k
                    && z.as_const() == Some(0)
                    && a.w == 24
                    && matches!(&a.k, ExK::Load(pl) if generic_var(pl, &vars).is_some())
                {
                    **a = conv16((**a).clone());
                    **z = Ex::konst(0, 16, false);
                }
            });
        }
    }
    changed
}

fn block(b: &mut Vec<S>) -> bool {
    let mut changed = false;
    for mut s in std::mem::take(b) {
        for sub in blocks_mut(&mut s.st) {
            changed |= block(sub);
        }
        match s.st {
            St::If(mut arms, other) if chooses_space(&arms, &other) => {
                b.extend(arms.remove(0).1);
                changed = true;
            }
            st => b.push(S { st, span: s.span }),
        }
    }
    changed
}

/// `if (p >= 0x800000) { data } else { seek p; ... }`
fn chooses_space(arms: &[(Ex, Vec<S>)], other: &[S]) -> bool {
    let [(Ex { k: ExK::Cmp(CmpKind::Ge, l, r), .. }, _)] = arms else { return false };
    let Some(S { st: St::FlashSeekAt(at), .. }) = other.first() else { return false };
    l.w == 24 && r.as_const() == Some(0x80_0000) && **l == *at
}
