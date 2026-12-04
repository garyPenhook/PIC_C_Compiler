//! IR-to-IR expansions the code generators use (`Abs` and `Min`/`Max` as mask arithmetic).

use crate::ir::*;

/// `ex` converted to `w`/`signed`. Only ever applied to a comparison (an 8-bit Boolean that is never a constant, a load or a shift), for which
/// `lower::conv` reduces to exactly this.
fn conv(ex: Ex, w: u8, signed: bool) -> Ex {
    if ex.w == w && ex.signed == signed {
        return ex;
    }
    Ex::new(ExK::Conv(Box::new(ex)), w, signed)
}

/// |x| = x + ((-2x) & mask), mask = all ones when x < 0. `x` is signed.
pub fn abs_expand(x: Ex) -> Ex {
    let (w, s) = (x.w, x.signed);
    let neg = Ex::boolean(ExK::Cmp(CmpKind::Lt, Box::new(x.clone()), Box::new(Ex::konst(0, w, s))));
    let mask = Ex::new(ExK::Neg(Box::new(conv(neg, w, s))), w, s);
    let twice = Ex::new(ExK::Bin(BinKind::Add, Box::new(x.clone()), Box::new(x.clone())), w, s);
    let minus_twice = Ex::new(ExK::Neg(Box::new(twice)), w, s);
    let pick = Ex::new(ExK::Bin(BinKind::And, Box::new(minus_twice), Box::new(mask)), w, s);
    Ex::new(ExK::Bin(BinKind::Add, Box::new(x), Box::new(pick)), w, s)
}

/// Min = b + ((a - b) & mask) with mask all ones when a < b; Max the same with a > b. `a` and `b` have the result's width.
pub fn minmax_expand(max: bool, a: Ex, b: Ex) -> Ex {
    let (w, s) = (a.w, a.signed);
    let kind = if max { CmpKind::Gt } else { CmpKind::Lt };
    let pick_a = Ex::boolean(ExK::Cmp(kind, Box::new(a.clone()), Box::new(b.clone())));
    let mask = Ex::new(ExK::Neg(Box::new(conv(pick_a, w, false))), w, s);
    let diff = Ex::new(ExK::Bin(BinKind::Sub, Box::new(a), Box::new(b.clone())), w, s);
    let pick = Ex::new(ExK::Bin(BinKind::And, Box::new(diff), Box::new(mask)), w, s);
    Ex::new(ExK::Bin(BinKind::Add, Box::new(b), Box::new(pick)), w, s)
}
