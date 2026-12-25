//! Constant tables that hold addresses (`FlashObj::relocs`, `St::Held`): what is known of an address read from one.
use super::*;

/// The largest step that every value of a byte offset is a multiple of (0: always 0).
fn step_of(e: &Ex) -> u32 {
    fn gcd(a: u32, b: u32) -> u32 {
        if b == 0 { a } else { gcd(b, a % b) }
    }
    match &e.k {
        ExK::Const(c) => *c,
        ExK::Conv(x) if e.w >= x.w && !x.signed => step_of(x),
        ExK::Bin(BinKind::Mul, a, b) => match (a.as_const(), b.as_const()) {
            (_, Some(k)) | (Some(k), _) => k,
            _ => 1,
        },
        ExK::Bin(BinKind::Shl, a, k) => k.as_const().filter(|k| *k < 16).map_or(1, |k| step_of(a).max(1) << k),
        ExK::Bin(BinKind::Add | BinKind::Sub, a, b) => gcd(step_of(a), step_of(b)),
        _ => 1,
    }
}

/// Which memory the generic pointer (24 bits) read at `pl` from a constant table points into, from the entries the read can
/// reach: those a whole number of steps of its index away. A zero entry is null, which is not read through.
pub(super) fn entry_space(pl: &Place, flash: &[FlashObj]) -> Space {
    let Base::Flash(t) = pl.base else { return Space::Either };
    let table = &flash[t];
    if table.alias.is_some() || pl.bit.is_some() || pl.dbit.is_some() || pl.width() != 24 {
        return Space::Either;
    }
    let len = table.bytes.len() as u32;
    let step = match &pl.idx {
        None => len.max(1),
        // a table of pointers alone
        Some(_) if !table.packed => 3,
        Some(i) => match step_of(i) {
            0 => len.max(1),
            n => n,
        },
    };
    if step < 3 {
        return Space::Either;
    }
    let mut found: Option<Space> = None;
    let mut at = pl.off % step;
    if pl.idx.is_none() {
        at = pl.off;
    }
    while at + 3 <= len {
        let here = if table.relocs.iter().any(|r| r.0 == at) {
            Space::Flash
        } else if table.held.contains(&at) && table.bytes[at as usize + 2] == 0x80 {
            Space::Data
        } else if !table.address_in(at, 3) && table.bytes[at as usize..at as usize + 3] == [0, 0, 0] {
            at += step;
            continue;
        } else {
            return Space::Either;
        };
        if found.is_some_and(|f| f != here) {
            return Space::Either;
        }
        found = Some(here);
        at += step;
    }
    found.unwrap_or(Space::Either)
}

/// An address read from a fixed place of a constant table is that address. Returns whether a read was replaced.
pub(super) fn fold_address_reads(p: &mut Program) -> bool {
    if !p.flash.iter().any(FlashObj::has_addresses) {
        return false;
    }
    let mut held: HashMap<(usize, u32), Ex> = HashMap::new();
    for s in &p.main.body {
        if let St::Held(t, at) = &s.st {
            held.extend(at.iter().map(|(off, e)| ((*t, *off), e.clone())));
        }
    }
    let flash = std::mem::take(&mut p.flash);
    let mut changed = false;
    for (_, body) in all_bodies(p) {
        m_block(body, &mut |e: &mut Ex| {
            let ExK::Load(pl) = &e.k else { return };
            let Base::Flash(t) = pl.base else { return };
            if pl.idx.is_some() || pl.bit.is_some() || pl.dbit.is_some() || pl.width() != e.w || flash[t].alias.is_some() {
                return;
            }
            let new = match e.w {
                16 => held.get(&(t, pl.off)).cloned(),
                24 => match flash[t].relocs.iter().find(|r| r.0 == pl.off) {
                    Some(&(_, u, off)) => Some(Ex::new(ExK::FlashAddr(u, off), 24, false)),
                    None if flash[t].bytes.get(pl.off as usize + 2) == Some(&0x80) => held.get(&(t, pl.off)).map(|a| {
                        let wide = Ex::new(ExK::Conv(Box::new(a.clone())), 24, false);
                        Ex::new(ExK::Bin(BinKind::Or, Box::new(wide), Box::new(Ex::konst(0x80_0000, 24, false))), 24, false)
                    }),
                    None => None,
                },
                _ => None,
            };
            if let Some(new) = new {
                *e = Ex { signed: e.signed, ..new };
                changed = true;
            }
        });
    }
    p.flash = flash;
    changed
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::Ty;

    fn var(v: usize) -> Ex {
        Ex::new(
            ExK::Conv(Box::new(Ex::new(
                ExK::Load(Place { base: Base::Var(v), off: 0, bit: None, idx: None, dbit: None, ty: Ty::Int(8, false) }),
                8,
                false,
            ))),
            16,
            false,
        )
    }

    fn times(k: u32) -> Ex {
        Ex::new(ExK::Bin(BinKind::Mul, Box::new(var(0)), Box::new(Ex::konst(k, 16, false))), 16, false)
    }

    fn read(off: u32, idx: Option<Ex>) -> Place {
        Place { base: Base::Flash(0), off, bit: None, idx: idx.map(Box::new), dbit: None, ty: Ty::Int(24, false) }
    }

    /// Three structures of 7 bytes: a flash address at 0, the generic address of a variable at 3, a number at 6.
    fn table() -> Vec<FlashObj> {
        let mut bytes = vec![0; 21];
        for k in 0..3 {
            bytes[7 * k + 5] = 0x80;
            bytes[7 * k + 6] = 9;
        }
        vec![FlashObj {
            asm: "T".into(),
            bytes,
            alias: None,
            relocs: vec![(0, 1, 0), (7, 1, 4), (14, 1, 8)],
            held: vec![3, 10, 17],
            packed: true,
        }]
    }

    #[test]
    fn a_column_of_a_structure_table_points_into_one_memory() {
        let t = table();
        assert!(entry_space(&read(0, Some(times(7))), &t) == Space::Flash);
        assert!(entry_space(&read(3, Some(times(7))), &t) == Space::Data);
        // `table[i + 1]`, the offset folded in
        assert!(entry_space(&read(10, Some(times(7))), &t) == Space::Data);
        // An index the pass cannot follow, or one that lands on other members, may reach anything.
        assert!(entry_space(&read(0, Some(var(0))), &t) == Space::Either);
        assert!(entry_space(&read(0, Some(times(3))), &t) == Space::Either);
        assert!(entry_space(&read(3, None), &t) == Space::Data);
    }

    #[test]
    fn null_entries_do_not_count_and_numbers_do() {
        let mut t = table();
        t[0].held.retain(|h| *h != 10);
        t[0].bytes[12] = 0;
        assert!(entry_space(&read(3, Some(times(7))), &t) == Space::Data);
        t[0].bytes[10] = 5;
        assert!(entry_space(&read(3, Some(times(7))), &t) == Space::Either);
    }
}
