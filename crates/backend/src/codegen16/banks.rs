//! Bank selections over the whole program: which bank is selected at each point, routines and their callers included, and
//! whether a selection is ever used.
//!
//! The program is complete, so what a routine leaves selected is what its `return`s are reached with, and what it is entered
//! with is what its callers have selected. Where that cannot be told (a label that assembly text names, an interrupt entry,
//! a routine that ends in assembly) the bank is unknown, and a program that changes the return stack by itself (recursion,
//! `setjmp`) gets nothing from its calls.

use crate::asm::{Cc, Item};
use crate::flow::{BRANCHES, Flow, falls, nothing, over, split, table, tokens};

/// What is known about BSR at a point of the code.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Bsr {
    /// Not reached yet by the walk.
    Bottom,
    Known(u32),
    Unknown,
}

fn meet(a: Bsr, b: Bsr) -> Bsr {
    match (a, b) {
        (Bsr::Bottom, x) | (x, Bsr::Bottom) => x,
        (Bsr::Known(x), Bsr::Known(y)) if x == y => Bsr::Known(x),
        _ => Bsr::Unknown,
    }
}

fn movlb_of(t: &str) -> Option<u32> {
    t.trim().strip_prefix("movlb")?.trim().parse::<u32>().ok()
}

/// The first operand names a register every bank can reach: a core register or a scratch byte (`__A0` to `__D3`, in common
/// RAM).
fn bank_free(op: &str) -> bool {
    let sym = op.split(['+', '-']).next().unwrap_or("").trim();
    if matches!(sym, "STATUS" | "WREG" | "INDF0" | "INDF1" | "FSR0L" | "FSR0H" | "FSR1L" | "FSR1H" | "PCL" | "PCLATH" | "INTCON") {
        return true;
    }
    let b = sym.as_bytes();
    b.len() == 4 && b[0] == b'_' && b[1] == b'_' && (b'A'..=b'D').contains(&b[2]) && (b'0'..=b'3').contains(&b[3])
}

fn is_skip(m: &str) -> bool {
    matches!(m, "btfsc" | "btfss" | "decfsz" | "incfsz")
}

/// The items without the bank selections they do not need. `outside`: code that is not in the list may call its routines.
pub(super) fn tidy(items: Vec<Item>, outside: bool) -> Vec<Item> {
    let items = drop_redundant_movlb(items, outside);
    drop_redundant_movlb(drop_unused_movlb(items, outside), outside)
}

/// Whether an instruction reads BSR, or may: its first operand is a register in the selected bank.
fn uses_bank(t: &str) -> bool {
    let (m, rest) = split(t);
    match m.as_str() {
        "movlw" | "addlw" | "andlw" | "iorlw" | "xorlw" | "sublw" | "nop" | "movlb" | "movlp" | "moviw" | "movwi" | "addfsr" | "clrw"
        | "clrwdt" | "sleep" | "goto" | "bra" | "return" | "retlw" => tokens(rest).any(|x| x == "BSR"),
        "addwf" | "addwfc" | "andwf" | "asrf" | "clrf" | "comf" | "decf" | "decfsz" | "incf" | "incfsz" | "iorwf" | "lslf" | "lsrf"
        | "movf" | "movwf" | "rlf" | "rrf" | "subwf" | "subwfb" | "swapf" | "xorwf" | "btfsc" | "btfss" | "bcf" | "bsf" => {
            !bank_free(rest.split(',').next().unwrap_or(""))
        }
        _ => true,
    }
}

/// Removes every `movlb` that selects the bank BSR already holds on all paths that reach it.
fn drop_redundant_movlb(items: Vec<Item>, outside: bool) -> Vec<Item> {
    let n = items.len();
    let flow = Flow::new(&items, outside);
    let mut at_label: Vec<Bsr> = flow.open.iter().map(|&o| if o { Bsr::Unknown } else { Bsr::Bottom }).collect();
    // What each `return` is reached with.
    let mut at_return: Vec<Bsr> = vec![Bsr::Bottom; n];
    let mut gone = vec![false; n];
    // One walk over the items; in the last one, when nothing changes any more, the redundant ones are noted.
    let walk = |at_label: &mut Vec<Bsr>, at_return: &mut Vec<Bsr>, gone: Option<&mut Vec<bool>>| -> bool {
        let mut gone = gone;
        let mut changed = false;
        let mut cur = Bsr::Bottom;
        // What BSR holds when the instruction at hand is skipped.
        let mut skipped: Option<Bsr> = None;
        let mut join = |v: &mut Bsr, x: Bsr| {
            let m = meet(*v, x);
            changed |= m != *v;
            *v = m;
        };
        for (i, it) in items.iter().enumerate() {
            let other = if nothing(it) || matches!(it, Item::Label(_)) { None } else { skipped.take() };
            match it {
                Item::Label(_) => {
                    // Fall-through joins whatever else reaches the label.
                    join(&mut at_label[i], cur);
                    cur = at_label[i];
                }
                Item::Br(_, t) | Item::SkipBr(_, t) => {
                    if let Some(&j) = flow.label_at.get(t) {
                        join(&mut at_label[j], cur);
                    }
                }
                Item::Call(t) => {
                    cur = match flow.label_at.get(t) {
                        Some(&j) => {
                            join(&mut at_label[j], cur);
                            flow.returns[&j].as_ref().map_or(Bsr::Unknown, |r| r.iter().fold(Bsr::Bottom, |m, &r| meet(m, at_return[r])))
                        }
                        None => Bsr::Unknown,
                    };
                }
                Item::Raw(_) => cur = Bsr::Unknown,
                Item::Ins(t) => {
                    let (m, _) = split(t);
                    // a computed jump goes to where one of the branches after it goes
                    for &k in table(&items, i).iter().flatten().chain(BRANCHES.contains(&m.as_str()).then_some(&i)) {
                        if let Item::Ins(t) = &items[k]
                            && let Some(&j) = flow.label_at.get(split(t).1)
                        {
                            join(&mut at_label[j], cur);
                        }
                    }
                    if let Some(b) = movlb_of(t) {
                        if let Some(gone) = &mut gone {
                            gone[i] = cur == Bsr::Known(b) && other.is_none();
                        }
                        cur = Bsr::Known(b);
                    } else if m == "return" || m == "retlw" {
                        join(&mut at_return[i], cur);
                    } else if matches!(m.as_str(), "call" | "callw") || tokens(t).any(|x| x == "BSR") {
                        cur = Bsr::Unknown;
                    } else if is_skip(&m) {
                        skipped = Some(cur);
                    }
                }
                _ => {}
            }
            if !falls(it) {
                cur = Bsr::Bottom;
            }
            if let Some(o) = other {
                cur = meet(cur, o);
            }
        }
        changed
    };
    while walk(&mut at_label, &mut at_return, None) {}
    walk(&mut at_label, &mut at_return, Some(&mut gone));
    keep_others(items, &gone)
}

fn keep_others(items: Vec<Item>, gone: &[bool]) -> Vec<Item> {
    items.into_iter().zip(gone).filter(|(_, g)| !**g).map(|(it, _)| it).collect()
}

/// Removes every `movlb` after which, on every path, another bank is selected before a register in the selected bank is
/// reached. One right after a skip stays: it is what the skip jumps over.
fn drop_unused_movlb(items: Vec<Item>, outside: bool) -> Vec<Item> {
    let n = items.len();
    let flow = Flow::new(&items, outside);
    // Whether the bank selected in front of each item may be used; past the end it is.
    let mut used = vec![false; n + 1];
    used[n] = true;
    loop {
        let mut changed = false;
        for i in (0..n).rev() {
            let at = |l: &str| flow.label_at.get(l).is_none_or(|&j| used[j]);
            let u = match &items[i] {
                Item::Br(cc, t) => at(t) || *cc != Cc::Always && used[i + 1],
                Item::SkipBr(ins, t) => uses_bank(ins) || at(t) || used[i + 1],
                Item::Call(t) => flow.label_at.get(t).is_none_or(|j| used[*j] || flow.returns[j].is_none()),
                Item::Raw(_) | Item::Org(_) | Item::Data(_) => true,
                Item::Ins(t) => {
                    let (m, rest) = split(t);
                    match m.as_str() {
                        "movlb" => false,
                        "return" | "retlw" => flow.callers.get(&i).is_none_or(|c| c.iter().any(|&c| used[c + 1])),
                        "goto" | "bra" => at(rest),
                        _ => uses_bank(t) || used[i + 1] || over(&items, i).is_some_and(|k| used[k]),
                    }
                }
                _ => used[i + 1],
            };
            if u && !used[i] {
                used[i] = true;
                changed = true;
            }
        }
        if !changed {
            break;
        }
    }
    let mut gone = vec![false; n];
    let mut after_skip = false;
    let mut exact = 0;
    for (i, it) in items.iter().enumerate() {
        match it {
            Item::Keep(on) => exact += if *on { 1 } else { -1 },
            Item::Ins(t) if movlb_of(t).is_some() => gone[i] = !after_skip && exact == 0 && !used[i + 1],
            _ => {}
        }
        if !nothing(it) && !matches!(it, Item::Label(_)) {
            after_skip = matches!(it, Item::Ins(t) | Item::Raw(t) if is_skip(&split(t).0));
        }
    }
    keep_others(items, &gone)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The program with its bank selections tidied; one item a line: `name:`, `call`, `bra` or another instruction.
    fn tidied(text: &str) -> String {
        let items = text
            .split('/')
            .map(str::trim)
            .map(|t| match t.split_once(' ') {
                _ if t.ends_with(':') => Item::Label(t[..t.len() - 1].into()),
                Some(("call", f)) => Item::Call(f.into()),
                // (those of a jump table are instructions)
                Some(("bra", l)) if !text.contains("brw") => Item::Br(Cc::Always, l.into()),
                Some(("bz", l)) => Item::Br(Cc::Z, l.into()),
                Some(("asm", l)) => Item::Raw(l.into()),
                _ => Item::Ins(t.into()),
            })
            .collect();
        tidy(items, false)
            .iter()
            .map(|it| match it {
                Item::Label(l) => format!("{l}:"),
                Item::Call(f) => format!("call {f}"),
                Item::Br(Cc::Always, l) => format!("bra {l}"),
                Item::Br(_, l) => format!("bz {l}"),
                Item::Raw(t) => format!("asm {t}"),
                Item::Ins(t) => t.to_string(),
                _ => String::new(),
            })
            .collect::<Vec<_>>()
            .join(" / ")
    }

    #[test]
    fn a_routine_hands_its_bank_to_the_caller() {
        let f = "F: / movlb 2 / movwf x / return";
        assert_eq!(
            tidied(&format!("__reset: / call F / movlb 2 / movwf y / reset / {f}")),
            format!("__reset: / call F / movwf y / reset / {f}")
        );
        // not when it can end with another one
        let f = "F: / movlb 2 / movwf x / btfsc x, 0 / return / movlb 3 / movwf z / return";
        let all = format!("__reset: / call F / movlb 2 / movwf y / reset / {f}");
        assert_eq!(tidied(&all), all);
    }

    #[test]
    fn every_caller_hands_its_bank_to_the_routine() {
        let main = "__reset: / movlb 1 / clrf a / call F / clrf b / call F / reset";
        assert_eq!(tidied(&format!("{main} / F: / movlb 1 / movwf x / return")), format!("{main} / F: / movwf x / return"));
        let main = "__reset: / movlb 1 / clrf a / call F / movlb 4 / clrf b / call F / reset";
        let all = format!("{main} / F: / movlb 1 / movwf x / return");
        assert_eq!(tidied(&all), all);
    }

    #[test]
    fn a_selection_nothing_uses_goes() {
        assert_eq!(
            tidied("__reset: / movlb 5 / call F / reset / F: / movlb 1 / movwf x / return"),
            "__reset: / call F / reset / F: / movlb 1 / movwf x / return"
        );
        assert_eq!(
            tidied("__reset: / clrf x / movlb 5 / bz _L1 / movlb 1 / clrf y / _L1: / movlb 2 / clrf z / reset"),
            "__reset: / clrf x / bz _L1 / movlb 1 / clrf y / _L1: / movlb 2 / clrf z / reset"
        );
        // assembly may use it, and so may what a skip leads past the next selection to
        for all in ["__reset: / movlb 5 / asm movwf 0x20 / reset", "__reset: / movlb 5 / btfsc __A0, 0 / movlb 1 / clrf y / reset"] {
            assert_eq!(tidied(all), all);
        }
    }

    #[test]
    fn a_jump_table_hands_the_bank_on() {
        let two = "__reset: / movlb 1 / call F / reset / F: / clrf x / brw / bra _L1 / bra _L2 / _L1: / movlb 1 / clrf y / return / _L2: / movlb 1 / clrf z / return";
        assert_eq!(tidied(two), two.replace("_L1: / movlb 1", "_L1:").replace("_L2: / movlb 1", "_L2:"));
    }

    #[test]
    fn a_skipped_selection_stays() {
        for all in [
            "__reset: / movlb 1 / clrf x / btfsc x, 0 / movlb 1 / clrf y / reset",
            "__reset: / movlb 1 / clrf x / btfsc x, 0 / _L1: / movlb 2 / movlb 2 / clrf y / reset",
        ] {
            assert_eq!(tidied(all), all);
        }
    }
}
