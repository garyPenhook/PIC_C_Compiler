//! Equal endings anywhere in the program, after the shared blocks are made: where two runs of instructions are the same up to
//! a `return` or a jump to the same place, one of them becomes a jump into the other.
//!
//! The peephole pass does this inside a routine (`pass_tail_merge`), where later passes still work routine by routine. At this
//! point nothing does any more, and the text of an instruction says all it does, so the two may be in different routines. A
//! jump needs no return stack, so this also serves a program that has no level to spare for a shared block.

use super::{Core, classify, ends_flow, is_skip, mnemonic};
use crate::asm::{Cc, Item, words_of, words_of16};
use crate::fxhash::HashMap;

/// Longest ending, in instructions, that is looked for.
const LONGEST: usize = 48;

fn nothing(it: &Item) -> bool {
    matches!(it, Item::Comment(_) | Item::Fence)
}

/// A number for the text of an item that an ending can hold, or for the item that closes one.
fn number(it: &Item, ids: &mut HashMap<String, u32>) -> Option<u32> {
    let text = match it {
        Item::Br(Cc::Always, t) => format!("\0bra {t}"),
        Item::Br(cc, t) => format!("\0{cc:?} {t}"),
        Item::SkipBr(ins, t) => format!("\0{} \0{t}", ins.split_whitespace().collect::<Vec<_>>().join(" ")),
        Item::Ins(t) if mnemonic(t) == "return" => t.trim().to_string(),
        it => classify(it)?.1,
    };
    let next = ids.len() as u32;
    Some(*ids.entry(text).or_insert(next))
}

fn words(it: &Item, core: Core) -> u32 {
    match it {
        Item::Ins(t) if core == Core::Pic16 => words_of16(t),
        Item::Ins(t) => words_of(t),
        Item::SkipBr(..) => 2,
        Item::Br(cc, _) if core == Core::Pic16 && *cc != Cc::Always => 2,
        _ => 1,
    }
}

/// One place where control ends, and what comes before it.
struct End {
    /// The numbers of the instructions, the last one first.
    back: Vec<u32>,
    /// Where they are.
    at: Vec<usize>,
    /// How many of them can go: none after a label, and not one that a skip passes over as the first.
    free: usize,
}

/// The items, of this size, with their equal endings merged when that is smaller, and the size of what it returns.
pub(crate) fn merge_when_smaller((before, items): (u32, Vec<Item>), core: Core, size: &dyn Fn(&[Item]) -> u32) -> (u32, Vec<Item>) {
    let merged = merge_endings(items.clone(), core);
    let after = size(&merged);
    if after < before { (after, merged) } else { (before, items) }
}

/// Merges equal endings, the longest first.
fn merge_endings(mut items: Vec<Item>, core: Core) -> Vec<Item> {
    let mut serial = 0;
    let mut ids: HashMap<String, u32> = HashMap::default();
    let mut nums: Vec<Option<u32>> = items.iter().map(|it| number(it, &mut ids)).collect();
    loop {
        // Timed code and jump tables are left alone.
        let mut guarded = 0u32;
        let mut inside = vec![false; items.len()];
        for (i, it) in items.iter().enumerate() {
            match it {
                Item::Keep(true) | Item::Fit(true) => guarded += 1,
                Item::Keep(false) | Item::Fit(false) => guarded = guarded.saturating_sub(1),
                _ => {}
            }
            inside[i] = guarded > 0 || matches!(it, Item::Keep(_) | Item::Fit(_));
        }
        let before = |i: usize| (0..i).rev().find(|&k| !nothing(&items[k]) && !matches!(items[k], Item::Label(_)));
        let skipped = |i: usize| before(i).is_some_and(|k| is_skip(&items[k]));
        let mut ends: HashMap<u32, Vec<End>> = HashMap::default();
        for e in (0..items.len()).filter(|&e| !inside[e] && ends_flow(&items[e])) {
            let Some(key) = nums[e].filter(|_| !skipped(e)) else { continue };
            let mut end = End { back: Vec::new(), at: Vec::new(), free: 0 };
            let mut whole = true;
            for k in (0..e).rev() {
                if nothing(&items[k]) {
                    continue;
                }
                if matches!(items[k], Item::Label(_)) {
                    whole = false;
                    continue;
                }
                let Some(n) = nums[k].filter(|_| !inside[k] && !(ends_flow(&items[k]) && !skipped(k))) else { break };
                end.back.push(n);
                end.at.push(k);
                if whole && !skipped(k) {
                    end.free = end.back.len();
                }
                if end.back.len() == LONGEST {
                    break;
                }
            }
            if !end.back.is_empty() {
                ends.entry(key).or_default().push(end);
            }
        }
        // (words, first item of the run that goes, first item of the one that stays)
        let mut best: Option<(u32, usize, usize, usize)> = None;
        for group in ends.values_mut() {
            group.sort_by(|a, b| a.back.cmp(&b.back));
            for (x, a) in group.iter().enumerate() {
                for b in group[..x].iter().rev().take(1).chain(group[x + 1..].iter().take(1)) {
                    let same = a.back.iter().zip(&b.back).take_while(|(x, y)| x == y).count();
                    // the longest start both allow: the one that goes at a place it can be cut
                    let Some(n) = (1..=same.min(a.free)).rev().find(|&n| !skipped(a.at[n - 1]) && !skipped(b.at[n - 1])) else { continue };
                    let w: u32 = a.at[..n].iter().map(|&k| words(&items[k], core)).sum();
                    let (fa, fb) = (a.at[n - 1], b.at[n - 1]);
                    let close = (a.at[0] + 1..).find(|&k| ends_flow(&items[k])).expect("an ending ends");
                    let rank = |w: u32, fa: usize, fb: usize| (w, std::cmp::Reverse(fa.abs_diff(fb)), std::cmp::Reverse(fa));
                    if w > 0 && (fa > b.at[0] || fb > close) && best.is_none_or(|(bw, ba, _, bb)| rank(w, fa, fb) > rank(bw, ba, bb)) {
                        best = Some((w, fa, close, fb));
                    }
                }
            }
        }
        let Some((_, from, to, into)) = best else { return items };
        let label = loop {
            let l = format!("_Le{serial}");
            serial += 1;
            if !items.iter().any(|it| matches!(it, Item::Label(x) if *x == l)) {
                break l;
            }
        };
        let jump = Item::Br(Cc::Always, label.clone());
        let jump_num = number(&jump, &mut ids);
        let put = |items: &mut Vec<Item>, nums: &mut Vec<Option<u32>>| {
            items.insert(into, Item::Label(label.clone()));
            nums.insert(into, None);
        };
        let cut = |items: &mut Vec<Item>, nums: &mut Vec<Option<u32>>| {
            items.splice(from..=to, [jump.clone()]);
            nums.splice(from..=to, [jump_num]);
        };
        if into > to {
            put(&mut items, &mut nums);
            cut(&mut items, &mut nums);
        } else {
            cut(&mut items, &mut nums);
            put(&mut items, &mut nums);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn items(text: &str) -> Vec<Item> {
        text.split('/')
            .map(str::trim)
            .map(|t| match t.split_once(' ') {
                _ if t.ends_with(':') => Item::Label(t[..t.len() - 1].into()),
                Some(("call", f)) => Item::Call(f.into()),
                Some(("bra", l)) => Item::Br(Cc::Always, l.into()),
                Some(("bz", l)) => Item::Br(Cc::Z, l.into()),
                Some(("keep", on)) => Item::Keep(on == "on"),
                Some(("fit", on)) => Item::Fit(on == "on"),
                _ => Item::Ins(t.into()),
            })
            .collect()
    }

    fn merged(text: &str) -> String {
        let line = |it: &Item| match it {
            Item::Label(l) => format!("{l}:"),
            Item::Call(f) => format!("call {f}"),
            Item::Br(Cc::Always, l) => format!("bra {l}"),
            Item::Br(_, l) => format!("bz {l}"),
            Item::Keep(on) => format!("keep {}", if *on { "on" } else { "off" }),
            Item::Fit(on) => format!("fit {}", if *on { "on" } else { "off" }),
            Item::Ins(t) => t.to_string(),
            _ => "-".into(),
        };
        merge_endings(items(text), Core::Pic18).iter().map(line).collect::<Vec<_>>().join(" / ")
    }

    #[test]
    fn two_routines_share_an_ending() {
        assert_eq!(
            merged("F: / clrf a / movwf b / call G / incf c / return / H: / clrf d / movwf b / call G / incf c / return"),
            "F: / clrf a / bra _Le0 / H: / clrf d / _Le0: / movwf b / call G / incf c / return"
        );
        // the one that stays may be entered in the middle
        assert_eq!(
            merged("F: / clrf a / _L1: / clrf b / return / H: / clrf d / clrf a / clrf b / return"),
            "F: / _Le0: / clrf a / _L1: / clrf b / return / H: / clrf d / bra _Le0"
        );
    }

    #[test]
    fn a_jump_to_the_same_place_ends_like_a_return() {
        assert_eq!(
            merged("F: / clrf a / clrf b / bra _L1 / H: / clrf c / clrf b / bra _L1"),
            "F: / clrf a / bra _Le0 / H: / clrf c / _Le0: / clrf b / bra _L1"
        );
        for all in ["F: / clrf b / bra _L1 / H: / clrf b / bra _L2", "F: / clrf b / return / H: / clrf b / retfie"] {
            assert_eq!(merged(all), all);
        }
    }

    #[test]
    fn what_a_skip_passes_over_is_not_an_ending() {
        for all in [
            // the first item of the run, and the closing one
            "F: / clrf a / btfsc x, 0 / clrf b / return / H: / clrf c / btfss x, 0 / clrf b / return",
            "F: / clrf a / btfsc x, 0 / return / H: / clrf a / btfsc x, 0 / return / clrf b",
            // timed code and a jump table
            "F: / keep on / clrf a / clrf b / return / keep off / H: / clrf a / clrf b / return",
            "F: / fit on / addwf PCL, f / bra _L1 / fit off / H: / fit on / addwf PCL, f / bra _L1 / fit off",
        ] {
            assert_eq!(merged(all), all);
        }
    }
}
