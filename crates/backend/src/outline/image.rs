//! The size of a PIC18 image without its text: `asm::assemble` with every item reduced to what its size and reach depend
//! on, so that hundreds of arrangements of the same code can be measured. It must give the words `assemble` gives.

use crate::asm::{Cc, FIT_BLOCK, Item, words_of};
use crate::fxhash::HashMap;

/// A label's number in [`Names`].
pub(super) type Name = u32;

/// The address of a label that is not in the image (a device symbol): out of reach of the one-word forms.
pub(super) const NOWHERE: u32 = u32::MAX;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Cell {
    /// Instructions or data of a fixed size.
    Words(u32),
    Label(Name),
    /// `bra` or `goto`.
    Jump(Name),
    /// A conditional branch: one word, two (an inverted skip over a `bra`) or three (over a `goto`).
    Cond(Name),
    /// `rcall` or `call`.
    Call(Name),
    Org(u32),
    /// The start (`true`) and end of a computed jump table, which must lie in one 256-byte block.
    Fit(bool),
}

/// Label names as numbers.
#[derive(Default)]
pub(super) struct Names {
    ids: HashMap<String, Name>,
}

impl Names {
    pub(super) fn id(&mut self, name: &str) -> Name {
        if let Some(&n) = self.ids.get(name) {
            return n;
        }
        let n = self.ids.len() as Name;
        self.ids.insert(name.to_string(), n);
        n
    }

    pub(super) fn len(&self) -> usize {
        self.ids.len()
    }
}

/// The cells of `items`, neighbouring instructions as one.
pub(super) fn cells(items: &[Item], names: &mut Names) -> Vec<Cell> {
    let mut out: Vec<Cell> = Vec::new();
    for it in items {
        let c = match it {
            Item::Label(l) => Cell::Label(names.id(l)),
            Item::Raw(t) if t.trim().ends_with(':') && !t.trim().contains(' ') => Cell::Label(names.id(t.trim().trim_end_matches(':'))),
            Item::Ins(t) | Item::Raw(t) => Cell::Words(words_of(t)),
            Item::Data(b) => Cell::Words(b.len().div_ceil(2) as u32),
            Item::Br(Cc::Always, t) => Cell::Jump(names.id(t)),
            Item::Br(_, t) => Cell::Cond(names.id(t)),
            Item::Call(t) => Cell::Call(names.id(t)),
            Item::Org(w) => Cell::Org(*w),
            Item::Fit(on) => Cell::Fit(*on),
            Item::Comment(_) | Item::Fence | Item::Keep(_) => continue,
            Item::SkipBr(..) => unreachable!("SkipBr is for the enhanced mid-range core"),
        };
        if let (Cell::Words(n), Some(Cell::Words(last))) = (c, out.last_mut()) {
            *last += n;
        } else {
            out.push(c);
        }
    }
    out
}

/// The words of the image made of `cells` in this order, and the address of every label, from address 0. An
/// arrangement that cannot be built is `u32::MAX` words.
pub(super) fn layout(cells: &[Cell], names: usize) -> (u32, Vec<u32>) {
    // The words of each cell now; branches and calls only grow, as do the pads in front of a table.
    let mut size: Vec<u32> = cells
        .iter()
        .map(|c| match c {
            Cell::Words(n) => *n,
            Cell::Jump(_) | Cell::Cond(_) | Cell::Call(_) => 1,
            Cell::Label(_) | Cell::Org(_) | Cell::Fit(_) => 0,
        })
        .collect();
    let mut at = vec![0u32; cells.len()];
    let mut labels = vec![NOWHERE; names];
    loop {
        let mut changed = false;
        let mut pc = 0;
        for (i, c) in cells.iter().enumerate() {
            match *c {
                // Code that runs past a fixed address: no image at all (`assemble` stops there).
                Cell::Org(w) if pc > w => return (u32::MAX, labels),
                Cell::Org(w) => pc = w,
                Cell::Fit(true) => {
                    let stop = cells[i + 1..].iter().position(|x| matches!(x, Cell::Fit(false))).map_or(cells.len(), |k| i + 1 + k);
                    let span: u32 = size[i + 1..stop].iter().sum();
                    let mut pad = size[i];
                    if span > FIT_BLOCK {
                        return (u32::MAX, labels);
                    }
                    while (pc + pad) % FIT_BLOCK + span > FIT_BLOCK {
                        pad += 1;
                    }
                    changed |= pad != size[i];
                    size[i] = pad;
                }
                _ => {}
            }
            at[i] = pc;
            if let Cell::Label(l) = *c {
                labels[l as usize] = pc;
            }
            pc += size[i];
        }
        for (i, c) in cells.iter().enumerate() {
            let (target, reach, from, longest) = match *c {
                Cell::Jump(t) | Cell::Call(t) => (t, 1023i64, at[i], 2),
                Cell::Cond(t) if size[i] == 1 => (t, 127, at[i], 3),
                Cell::Cond(t) => (t, 1023, at[i] + 1, 3),
                _ => continue,
            };
            if size[i] == longest {
                continue;
            }
            let to = labels[target as usize];
            let d = i64::from(to) - (i64::from(from) + 1);
            if to == NOWHERE || !(-reach - 1..=reach).contains(&d) {
                size[i] += 1;
                changed = true;
            }
        }
        if !changed {
            return (pc, labels);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::asm::assemble;

    /// Mixed code of about `n` items: runs of instructions, branches of all kinds near and far, calls, data and jump tables.
    fn code(seed: u32, n: usize) -> Vec<Item> {
        let mut x = seed.wrapping_mul(2_654_435_761) | 1;
        let mut next = |m: u32| {
            x ^= x << 13;
            x ^= x >> 17;
            x ^= x << 5;
            x % m
        };
        let labels = n as u32 / 8 + 2;
        let mut out = Vec::new();
        let mut placed = 0;
        for k in 0..n {
            if k % 8 == 0 && placed < labels {
                out.push(Item::Label(format!("L{placed}")));
                placed += 1;
            }
            let t = format!("L{}", next(labels));
            let item = match next(12) {
                0 => Item::Br(Cc::Always, t),
                1 | 2 => Item::Br(Cc::Z, t),
                3 => Item::Call(t),
                4 => Item::Ins("movff 0x100, 0x200".into()),
                5 => Item::Data(vec![1; next(9) as usize + 1]),
                6 => Item::Comment("a comment".into()),
                7 if next(6) == 0 => {
                    out.push(Item::Fit(true));
                    out.extend((0..next(40) + 1).map(|_| Item::Ins("retlw 0".into())));
                    Item::Fit(false)
                }
                _ => Item::Ins("movlw 1".into()),
            };
            out.push(item);
        }
        out.extend((placed..labels).map(|l| Item::Label(format!("L{l}"))));
        out
    }

    #[test]
    fn the_size_and_the_labels_are_those_of_the_assembler() {
        for (seed, n) in (1..60u32).flat_map(|s| [(s, 40), (s, 400), (s, 2500)]) {
            let items = code(seed, n);
            let mut names = Names::default();
            let c = cells(&items, &mut names);
            let (words, at) = layout(&c, names.len());
            let real = assemble(&items, 0);
            assert_eq!(words, real.words, "seed {seed}, {n} items");
            for (l, &a) in &real.labels {
                assert_eq!(at[names.id(l) as usize], a, "{l}, seed {seed}, {n} items");
            }
        }
    }
}
