//! Data RAM placement for the enhanced mid-range core.
//!
//! Banked RAM is a run of 80-byte blocks, one per bank (data addresses `bank * 128 + 20h..70h`). They are
//! placed in a linear coordinate `bank * 80 + (offset - 20h)`, which is also how the linear data memory
//! (FSR 2000h up) numbers them, so a block-crossing array is one run of bytes there. An object of at most
//! 80 bytes stays inside one block (one `movlb` reaches all of it); a larger one may cross blocks.
//! Common RAM (visible from every bank) is a separate region, filled with the hottest objects first.

use crate::asm::Item;
use crate::codegen::{Layout, Obj, Pic16Mem};
use crate::fxhash::HashMap;
use std::collections::BTreeMap;

const BLOCK: u32 = 80;

/// Data address of linear byte `l`.
pub fn phys(l: u32) -> u32 {
    (l / BLOCK) * 128 + 0x20 + l % BLOCK
}

/// Linear coordinate of a banked GPR data address; None for common RAM and the SFR half of a bank.
pub fn lin(addr: u32) -> Option<u32> {
    let off = addr & 0x7F;
    (0x20..0x70).contains(&off).then(|| (addr >> 7) * BLOCK + off - 0x20)
}

/// Data address of byte `off` of an object that starts at `addr`.
pub fn phys_off(addr: u32, off: u32) -> u32 {
    match lin(addr) {
        Some(l) if off > 0 => phys(l + off),
        _ => addr + off,
    }
}

/// The data address ranges the objects occupy, banked ones split where they cross from one bank to the next (the gap
/// between 70h and A0h is not theirs), merged and sorted: what a linker must leave alone.
pub fn ram_ranges16(objs: &[Obj], layout: &Layout) -> Vec<(u32, u32)> {
    let mut r: Vec<(u32, u32)> = Vec::new();
    for (i, o) in objs.iter().enumerate() {
        let Some(Some(a)) = layout.addr.get(i).copied() else { continue };
        if o.bytes == 0 {
            continue;
        }
        match lin(a) {
            Some(l) => {
                let (mut k, end) = (l, l + o.bytes);
                while k < end {
                    let len = (BLOCK - k % BLOCK).min(end - k);
                    r.push((phys(k), phys(k) + len));
                    k += len;
                }
            }
            None => {
                r.push((a, a + o.bytes));
                // common RAM seen through another bank is the bytes at x70-x7F of bank 0 as well
                let (lo, hi) = (a & 0x7F, (a + o.bytes - 1) & 0x7F);
                if a >= 0x80 && a >> 7 == (a + o.bytes - 1) >> 7 && lo >= 0x70 && hi >= 0x70 {
                    r.push((lo, hi + 1));
                }
            }
        }
    }
    r.sort();
    let mut out: Vec<(u32, u32)> = Vec::new();
    for (s, e) in r {
        match out.last_mut() {
            Some(l) if s <= l.1 => l.1 = l.1.max(e),
            _ => out.push((s, e)),
        }
    }
    out
}

struct Region {
    /// Placed blocks: start, length, owner.
    placed: Vec<(u32, u32, Option<usize>)>,
}

impl Region {
    fn find(
        &self,
        n: u32,
        owner: Option<usize>,
        indep: &[Vec<bool>],
        fits: &dyn Fn(u32, u32) -> bool,
        cands: &[u32],
        score: &dyn Fn(u32) -> u64,
    ) -> Option<u32> {
        let mut c: Vec<u32> = cands.to_vec();
        for &(s, l, _) in &self.placed {
            c.push(s);
            c.push(s + l);
        }
        c.sort_unstable();
        c.dedup();
        c.into_iter()
            .filter(|&a| {
                fits(a, n)
                    && self
                        .placed
                        .iter()
                        .all(|&(s, l, o)| a + n <= s || s + l <= a || matches!((owner, o), (Some(x), Some(y)) if indep[x][y]))
            })
            .max_by_key(|&a| (score(a), std::cmp::Reverse(a)))
    }
}

/// The linear coordinates of the banked RAM bytes the program placed with `__at`.
fn reserved_linear(mem: &Pic16Mem) -> Vec<u32> {
    let mut v: Vec<u32> = mem.reserved.iter().flat_map(|&(s, e)| s..e).filter_map(lin).collect();
    v.sort_unstable();
    v.dedup();
    v
}

pub fn plan_layout16(objs: &[Obj], mem: &Pic16Mem, indep: &[Vec<bool>]) -> Result<Layout, String> {
    plan(objs, mem, indep, &Affinity::default(), u32::MAX)
}

/// A placement trial using transitions between directly accessed objects, and between them and the special function
/// registers (`sfr`: their addresses), in the symbolic instruction stream.
pub(crate) fn plan_affinity(
    objs: &[Obj],
    mem: &Pic16Mem,
    indep: &[Vec<bool>],
    items: &[Item],
    sfr: &HashMap<String, u32>,
) -> Result<Layout, String> {
    plan(objs, mem, indep, &affinities(objs, items, sfr), u32::MAX)
}

/// The same for a program whose software stack (the object before the last) takes the RAM that is left free
/// (`grow_soft_stack`): the others stay in the part of RAM that `plan_layout16` gives them, so that the stack is not cut short.
pub(crate) fn plan_affinity_below_stack(
    objs: &mut [Obj],
    mem: &Pic16Mem,
    indep: &[Vec<bool>],
    items: &[Item],
    sfr: &HashMap<String, u32>,
) -> Result<Layout, String> {
    let k = objs.len() - 2;
    let least = std::mem::take(&mut objs[k].bytes);
    let layout = plan_layout16(objs, mem, indep).and_then(|plain| {
        let end = (0..objs.len()).filter_map(|i| Some(lin(plain.addr[i]?)? + objs[i].bytes)).max().unwrap_or(0);
        plan(objs, mem, indep, &affinities(objs, items, sfr), end)
    });
    objs[k].bytes = least;
    let mut layout = layout?;
    grow_soft_stack(&mut layout, objs, mem);
    if layout.size[k] < least {
        return Err(format!("out of data RAM placing `{}` ({least} bytes)", objs[k].name));
    }
    Ok(layout)
}

/// How often two things are reached one after the other, which costs a bank selection when they are in different banks.
#[derive(Default, Debug, PartialEq)]
struct Affinity {
    /// Two objects.
    pairs: Vec<(usize, usize, u64)>,
    /// An object and a register in this bank.
    banks: Vec<(usize, u32, u64)>,
}

/// `end`: the linear coordinate that no object in banked RAM may reach past.
fn plan(objs: &[Obj], mem: &Pic16Mem, indep: &[Vec<bool>], near: &Affinity, end: u32) -> Result<Layout, String> {
    let mut addr: Vec<Option<u32>> = vec![None; objs.len()];
    // Length of each bank's block (0 when the part has none).
    let top_bank = mem.gpr.iter().map(|g| g.0 >> 7).max().unwrap_or(0);
    let mut blen = vec![0u32; top_bank as usize + 1];
    for &(s, e) in &mem.gpr {
        blen[(s >> 7) as usize] = e - s;
    }
    let lin_end = (top_bank + 1) * BLOCK;
    let fits_banked = |a: u32, n: u32| -> bool {
        if a + n > lin_end.min(end) {
            return false;
        }
        if n <= BLOCK && a / BLOCK != (a + n - 1) / BLOCK {
            return false;
        }
        (a..a + n).all(|l| l % BLOCK < blen[(l / BLOCK) as usize])
    };
    let starts: Vec<u32> = (0..=top_bank).map(|b| b * BLOCK).collect();
    let mut banked = Region { placed: Vec::new() };
    let mut common = Region { placed: Vec::new() };
    let (clo, chi) = mem.common;
    // What the program placed itself with `__at` is taken before anything else (no owner: nothing may share it).
    for l in reserved_linear(mem) {
        banked.placed.push((l, 1, None));
    }
    for a in mem.reserved.iter().flat_map(|&(s, e)| s..e).filter(|a| (clo..chi).contains(a)) {
        common.placed.push((a, 1, None));
    }
    let fits_common = |a: u32, n: u32| a >= clo && a + n <= chi;
    for (i, o) in objs.iter().enumerate() {
        if o.force_access && o.bytes > 0 {
            let Some(a) = common.find(o.bytes, None, indep, &fits_common, &[clo], &|_| 0) else {
                return Err("out of common RAM for compiler scratch registers".into());
            };
            addr[i] = Some(a);
            common.placed.push((a, o.bytes, None));
        }
    }
    let mut order: Vec<usize> = (0..objs.len()).filter(|&i| !objs[i].force_access && objs[i].bytes > 0).collect();
    order.sort_by(|&x, &y| objs[y].weight.cmp(&objs[x].weight).then(x.cmp(&y)));
    let mut remaining = Vec::new();
    for &i in &order {
        let o = &objs[i];
        if let Some(a) = common.find(o.bytes, o.owner, indep, &fits_common, &[clo], &|_| 0) {
            addr[i] = Some(a);
            common.placed.push((a, o.bytes, o.owner));
            continue;
        }
        remaining.push(i);
    }
    let mut links = vec![Vec::new(); objs.len()];
    for &(a, b, w) in &near.pairs {
        links[a].push((b, w));
        links[b].push((a, w));
    }
    let mut pull: Vec<HashMap<u32, u64>> = vec![HashMap::default(); objs.len()];
    for &(a, bank, w) in &near.banks {
        *pull[a].entry(bank).or_default() += w;
    }
    let trial = !near.pairs.is_empty() || !near.banks.is_empty();
    // What object `i` gains by standing at linear coordinate `l`, the others being where `addr` says.
    let gain = |i: usize, l: u32, addr: &[Option<u32>]| -> u64 {
        if objs[i].bytes > BLOCK {
            return 0;
        }
        let near: u64 = links[i]
            .iter()
            .filter(|&&(j, _)| addr[j].is_some_and(|a| lin(a).is_some() && a >> 7 == l / BLOCK) && objs[j].bytes <= BLOCK)
            .map(|&(_, w)| w)
            .sum();
        near + pull[i].get(&(l / BLOCK)).copied().unwrap_or(0)
    };
    while !remaining.is_empty() {
        // Grow a cluster from the hottest unplaced object, preferring its strongest neighbours.
        let next = if !trial {
            0
        } else {
            (0..remaining.len())
                .max_by_key(|&k| {
                    let i = remaining[k];
                    let connected: u64 =
                        links[i].iter().filter(|&&(j, _)| addr[j].is_some_and(|a| lin(a).is_some())).map(|&(_, w)| w).sum();
                    (connected, objs[i].weight, std::cmp::Reverse(i))
                })
                .unwrap()
        };
        let i = remaining.remove(next);
        let o = &objs[i];
        let score = |l: u32| gain(i, l, &addr);
        let Some(l) = banked.find(o.bytes, o.owner, indep, &fits_banked, &starts, &score) else {
            return Err(format!("out of data RAM placing `{}` ({} bytes)", o.name, o.bytes));
        };
        addr[i] = Some(phys(l));
        banked.placed.push((l, o.bytes, o.owner));
    }
    // With all of them placed, each goes where it is best now, until nothing moves (the sum of the gains grows each time).
    for _ in 0..if trial { 8 } else { 0 } {
        let mut moved = false;
        for &i in &order {
            let o = &objs[i];
            let Some(l) = addr[i].and_then(lin).filter(|_| o.bytes <= BLOCK && !(links[i].is_empty() && pull[i].is_empty())) else {
                continue;
            };
            let k = banked.placed.iter().position(|&p| p == (l, o.bytes, o.owner)).expect("a banked object is placed");
            banked.placed.swap_remove(k);
            let here = gain(i, l, &addr);
            let to = banked
                .find(o.bytes, o.owner, indep, &fits_banked, &starts, &|l| gain(i, l, &addr))
                .filter(|&to| gain(i, to, &addr) > here)
                .unwrap_or(l);
            moved |= to != l;
            addr[i] = Some(phys(to));
            banked.placed.push((to, o.bytes, o.owner));
        }
        if !moved {
            break;
        }
    }
    Ok(Layout { addr, size: objs.iter().map(|o| o.bytes).collect() })
}

/// Counts consecutive direct operands. Common RAM, the scratch in it and the core registers do not change the selected bank;
/// calls, jumps and raw assembly end a run, and across a label or a branch that may be taken a pair counts half. This is a
/// heuristic, never an alias proof.
fn affinities(objs: &[Obj], items: &[Item], sfr: &HashMap<String, u32>) -> Affinity {
    let ids: HashMap<&str, usize> = objs
        .iter()
        .enumerate()
        .filter(|(_, o)| !o.force_access && o.bytes > 0 && o.bytes <= BLOCK)
        .map(|(i, o)| (o.name.as_str(), i))
        .collect();
    let mut pairs = BTreeMap::new();
    let mut banks = BTreeMap::new();
    #[derive(Clone, Copy, PartialEq)]
    enum At {
        Obj(usize),
        Bank(u32),
    }
    let mut previous: Option<At> = None;
    let mut weight = 2u64;
    for item in items {
        let (t, branch) = match item {
            Item::Ins(t) => (t.as_str(), false),
            Item::SkipBr(t, _) => (t.as_str(), true),
            Item::Label(_) | Item::Br(_, _) => {
                if matches!(item, Item::Br(crate::asm::Cc::Always, _)) {
                    previous = None;
                }
                weight = 1;
                continue;
            }
            Item::Comment(_) | Item::Fence => continue,
            _ => {
                previous = None;
                continue;
            }
        };
        if let Some((op, rest)) = t.split_once(' ')
            && matches!(
                op,
                "movf"
                    | "movwf"
                    | "clrf"
                    | "addwf"
                    | "addwfc"
                    | "subwf"
                    | "subwfb"
                    | "andwf"
                    | "iorwf"
                    | "xorwf"
                    | "comf"
                    | "incf"
                    | "decf"
                    | "incfsz"
                    | "decfsz"
                    | "rlf"
                    | "rrf"
                    | "lslf"
                    | "lsrf"
                    | "asrf"
                    | "swapf"
                    | "btfsc"
                    | "btfss"
                    | "bsf"
                    | "bcf"
            )
        {
            let name = rest.split([',', '+', ' ']).next().unwrap_or("");
            let now = match ids.get(name) {
                Some(&i) => Some(At::Obj(i)),
                // the first twelve addresses of a bank are the core registers, the same in every bank
                None => sfr.get(name).filter(|&&a| (0x0C..0x20).contains(&(a & 0x7F))).map(|a| At::Bank(a >> 7)),
            };
            if let Some(now) = now {
                match (previous, now) {
                    (Some(At::Obj(i)), At::Obj(j)) if i != j => *pairs.entry((i.min(j), i.max(j))).or_insert(0u64) += weight,
                    (Some(At::Obj(i)), At::Bank(b)) | (Some(At::Bank(b)), At::Obj(i)) => *banks.entry((i, b)).or_insert(0u64) += weight,
                    _ => {}
                }
                previous = Some(now);
                weight = 2;
            } else if !name.starts_with("__") && !sfr.get(name).is_some_and(|a| a & 0x7F < 0x0C) && !matches!(name, "WREG" | "STATUS") {
                previous = None;
            }
        }
        if branch {
            weight = 1;
        }
    }
    Affinity {
        pairs: pairs.into_iter().map(|((a, b), w)| (a, b, w)).collect(),
        banks: banks.into_iter().map(|((a, b), w)| (a, b, w)).collect(),
    }
}

/// Moves the software stack (`__SWSTK`, the object before `__SSP`, which is last) to the longest run of banked RAM no
/// other object uses, when that is longer than its place. The run is in the linear coordinate, which is how FSR0 sees
/// it, so it may cross blocks; a recursion is then bounded by the RAM the program leaves free.
pub fn grow_soft_stack(layout: &mut Layout, objs: &mut [Obj], mem: &Pic16Mem) {
    let k = objs.len() - 2;
    let top_bank = mem.gpr.iter().map(|g| g.0 >> 7).max().unwrap_or(0);
    let mut blen = vec![0u32; top_bank as usize + 1];
    for &(s, e) in &mem.gpr {
        blen[(s >> 7) as usize] = e - s;
    }
    let lin_end = (top_bank + 1) * BLOCK;
    let mut free: Vec<bool> = (0..lin_end).map(|l| l % BLOCK < blen[(l / BLOCK) as usize]).collect();
    for l in reserved_linear(mem).into_iter().filter(|&l| l < lin_end) {
        free[l as usize] = false;
    }
    for i in (0..objs.len()).filter(|&i| i != k) {
        if let (Some(a), n) = (layout.addr[i], layout.size[i])
            && let Some(l) = lin(a)
        {
            for x in l..(l + n).min(lin_end) {
                free[x as usize] = false;
            }
        }
    }
    let (mut best, mut run) = ((0u32, 0u32), None);
    for l in 0..=lin_end {
        if l < lin_end && free[l as usize] {
            run.get_or_insert(l);
        } else if let Some(s) = run.take()
            && l - s > best.1
        {
            best = (s, l - s);
        }
    }
    if best.1 > layout.size[k] {
        layout.addr[k] = Some(phys(best.0));
        layout.size[k] = best.1;
        objs[k].bytes = best.1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn obj(name: &str, bytes: u32, weight: u64, owner: Option<usize>) -> Obj {
        Obj { name: name.into(), bytes, weight, force_access: false, zero: true, owner, addressed: false }
    }
    fn memory() -> Pic16Mem {
        Pic16Mem { gpr: vec![(0x20, 0x70), (0xa0, 0xf0), (0x120, 0x170)], common: (0x70, 0x80), prog_words: 8192, reserved: Vec::new() }
    }
    fn accesses() -> Vec<Item> {
        ["movf A, w", "movwf __A0", "movlw 1", "movwf C+1"].map(|s| Item::Ins(s.into())).to_vec()
    }
    fn check(objs: &[Obj], layout: &Layout, mem: &Pic16Mem, indep: &[Vec<bool>]) {
        let mut occupied: HashMap<u32, usize> = HashMap::default();
        for (i, o) in objs.iter().enumerate() {
            let Some(start) = layout.addr[i] else { continue };
            for off in 0..o.bytes {
                let a = phys_off(start, off);
                assert!(mem.gpr.iter().any(|&(s, e)| (s..e).contains(&a)) || (mem.common.0..mem.common.1).contains(&a));
                if let Some(j) = occupied.insert(a, i) {
                    assert!(matches!((o.owner, objs[j].owner), (Some(x), Some(y)) if indep[x][y]));
                }
            }
        }
    }
    #[test]
    fn related_objects_share_a_bank_without_changing_common_ram() {
        let mut scratch = obj("__A", 4, u64::MAX, None);
        scratch.force_access = true;
        let objs = vec![scratch, obj("HOT", 4, 1000, None), obj("A", 30, 100, None), obj("B", 30, 90, None), obj("C", 30, 80, None)];
        let mem = memory();
        let old = plan_layout16(&objs, &mem, &[]).unwrap();
        let new = plan_affinity(&objs, &mem, &[], &accesses(), &HashMap::default()).unwrap();
        assert_ne!(old.addr[2].unwrap() >> 7, old.addr[4].unwrap() >> 7);
        assert_eq!(new.addr[2].unwrap() >> 7, new.addr[4].unwrap() >> 7);
        assert_eq!(&old.addr[..2], &new.addr[..2]);
        check(&objs, &new, &mem, &[]);
    }
    #[test]
    fn affinity_respects_partial_banks_large_arrays_and_frame_conflicts() {
        let mut mem = memory();
        mem.gpr[0].1 = 0x40;
        let indep = vec![vec![false, true, false], vec![true, false, false], vec![false, false, false]];
        let objs = vec![obj("A", 24, 30, Some(0)), obj("B", 24, 20, Some(1)), obj("C", 24, 10, Some(2)), obj("ARRAY", 81, 1, None)];
        let new = plan_affinity(&objs, &mem, &indep, &accesses(), &HashMap::default()).unwrap();
        check(&objs, &new, &mem, &indep);
        assert_eq!(new.addr[0], new.addr[1]);
        assert_ne!(new.addr[0], new.addr[2]);
        assert_eq!(new.addr, plan_affinity(&objs, &mem, &indep, &accesses(), &HashMap::default()).unwrap().addr);
    }
    #[test]
    fn access_edges_stop_at_control_flow_and_ignore_common_scratch() {
        let objs = vec![obj("A", 1, 1, None), obj("C", 1, 1, None)];
        assert_eq!(affinities(&objs, &accesses(), &HashMap::default()).pairs, vec![(0, 1, 2)]);
        let mut items = accesses();
        items.insert(3, Item::Label("_L1".into()));
        assert_eq!(affinities(&objs, &items, &HashMap::default()).pairs, vec![(0, 1, 1)]);
        items.insert(3, Item::Call("F".into()));
        assert_eq!(affinities(&objs, &items, &HashMap::default()), Affinity::default());
    }
    #[test]
    fn a_stack_that_grows_is_not_cut_short() {
        // two bytes that would go to the middle of free RAM, next to a register there
        let stack = || {
            vec![
                obj("A", 2, 9, None),
                obj("B", 20, 5, None),
                obj("__SWSTK", 6, 0, None),
                Obj { force_access: true, ..obj("__SSP", 2, u64::MAX, None) },
            ]
        };
        let mem = Pic16Mem { gpr: (0..8).map(|b| (b * 0x80 + 0x20, b * 0x80 + 0x70)).collect(), common: (0x70, 0x72), ..memory() };
        let items = ["movf A, w", "movwf R", "movf A+1, w", "movwf R"].map(|s| Item::Ins(s.into()));
        let sfr: HashMap<String, u32> = [("R".to_string(), 0x211)].into_iter().collect();
        let mut plain = stack();
        let mut l = plan_layout16(&plain, &mem, &[]).unwrap();
        grow_soft_stack(&mut l, &mut plain, &mem);
        assert_eq!(l.size[2], 8 * 80 - 22);
        let mut objs = stack();
        assert_eq!(plan_affinity(&objs, &mem, &[], &items, &sfr).unwrap().addr[0], Some(0x220));
        let l = plan_affinity_below_stack(&mut objs, &mem, &[], &items, &sfr).unwrap();
        assert_eq!((l.size[2], objs[2].bytes), (8 * 80 - 22, 8 * 80 - 22));
        check(&objs[..2], &Layout { addr: l.addr[..2].to_vec(), size: l.size[..2].to_vec() }, &mem, &[]);
    }
    #[test]
    fn an_object_goes_to_the_bank_of_the_register_it_is_used_with() {
        let objs = vec![obj("A", 20, 2, None), obj("B", 20, 1, None)];
        let sfr: HashMap<String, u32> =
            [("SSP1BUF".to_string(), 0x11), ("ADRESL".to_string(), 0x9b), ("STATUS".to_string(), 0x03)].into_iter().collect();
        let items = ["movf ADRESL, w", "movwf A", "movf STATUS, w", "movwf B", "movf SSP1BUF, w", "movwf B"].map(|s| Item::Ins(s.into()));
        let near = affinities(&objs, &items, &sfr);
        assert_eq!((near.pairs, near.banks), (vec![(0, 1, 2)], vec![(0, 1, 2), (1, 0, 4)]));
        let items = &items[..2];
        let l = plan_affinity(&objs, &memory(), &[], items, &sfr).unwrap();
        assert_eq!((l.addr[0].unwrap() >> 7, l.addr[1].unwrap() >> 7), (1, 0));
        check(&objs, &l, &memory(), &[]);
    }
}
