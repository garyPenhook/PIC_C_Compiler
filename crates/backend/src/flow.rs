//! Where control goes in the finished list of items, routines and their callers included.
//!
//! The program is complete, so a `return` goes back to one of the calls of the routines that can end in it. Where that cannot
//! be told (a label that an instruction or assembly text names, an interrupt entry, a routine that goes on in a way this does
//! not know) it says so, and a program that changes the return stack by itself (recursion on a software stack, `setjmp`) has
//! no known returns at all.

use crate::asm::{Cc, Item};
use crate::fxhash::HashMap;

pub(crate) struct Flow {
    pub(crate) label_at: HashMap<String, usize>,
    /// By item: a label that something else than a branch, or a call this knows, can reach.
    pub(crate) open: Vec<bool>,
    /// By the place of its label, for each routine that is called: the `return`s it ends in. `None`: not all are known.
    pub(crate) returns: HashMap<usize, Option<Vec<usize>>>,
    /// The reverse: the calls after which each `return` can go on. One that is not here can go anywhere.
    pub(crate) callers: HashMap<usize, Vec<usize>>,
}

/// The mnemonic, in lower case, and the operands of an instruction.
pub(crate) fn split(t: &str) -> (String, &str) {
    let t = t.trim();
    let (m, rest) = t.split_once(char::is_whitespace).unwrap_or((t, ""));
    (m.to_ascii_lowercase(), rest.trim())
}

pub(crate) fn tokens(t: &str) -> impl Iterator<Item = &str> {
    t.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_')).filter(|s| !s.is_empty())
}

/// Items that stand for nothing in the program.
pub(crate) fn nothing(it: &Item) -> bool {
    matches!(it, Item::Comment(_) | Item::Fence | Item::Keep(_) | Item::Fit(_))
}

/// The instructions that go to a label.
pub(crate) const BRANCHES: [&str; 10] = ["goto", "bra", "bz", "bnz", "bc", "bnc", "bn", "bnn", "bov", "bnov"];

const SKIPS: [&str; 10] = ["btfsc", "btfss", "cpfseq", "cpfsgt", "cpfslt", "tstfsz", "decfsz", "dcfsnz", "incfsz", "infsnz"];

/// Where control is when the instruction at `i` skips the next one; `None` when it is not a skip.
pub(crate) fn over(items: &[Item], i: usize) -> Option<usize> {
    let Item::Ins(t) = &items[i] else { return None };
    SKIPS
        .contains(&split(t).0.as_str())
        .then(|| (i + 1..items.len()).find(|&k| !nothing(&items[k]) && !matches!(items[k], Item::Label(_))).map_or(items.len(), |k| k + 1))
}

/// Whether control can go on from this item to the next.
pub(crate) fn falls(it: &Item) -> bool {
    match it {
        Item::Br(Cc::Always, _) => false,
        Item::Ins(t) => !matches!(split(t).0.as_str(), "return" | "retfie" | "retlw" | "goto" | "bra" | "reset"),
        _ => true,
    }
}

/// An assembly line that only does its work and goes on to the next.
fn goes_on(t: &str) -> bool {
    let (m, rest) = split(t);
    matches!(
        m.as_str(),
        "nop"
            | "clrwdt"
            | "movlw"
            | "movlb"
            | "movwf"
            | "movf"
            | "clrf"
            | "bsf"
            | "bcf"
            | "incf"
            | "decf"
            | "addwf"
            | "subwf"
            | "andwf"
            | "iorwf"
            | "xorwf"
    ) && !tokens(rest).any(|x| x.to_ascii_uppercase().starts_with("PC") || x.to_ascii_uppercase().starts_with("TOS"))
}

/// The branches a computed jump chooses from (`brw`, or `addwf PCL, f`), when it is one.
pub(crate) fn table(items: &[Item], i: usize) -> Option<Vec<usize>> {
    let Item::Ins(t) = &items[i] else { return None };
    let (m, rest) = split(t);
    let mut o = rest.split(',').map(str::trim);
    if m != "brw" && !(m == "addwf" && o.next().is_some_and(|r| r.eq_ignore_ascii_case("PCL")) && o.next().is_none_or(|d| d != "w")) {
        return None;
    }
    let entry = |k: &usize| matches!(&items[*k], Item::Ins(t) if split(t).0 == "bra");
    Some((i + 1..items.len()).filter(|&k| !matches!(items[k], Item::Comment(_) | Item::Fence)).take_while(entry).collect())
}

impl Flow {
    /// `outside`: modules linked to the program may call its routines.
    pub(crate) fn new(items: &[Item], outside: bool) -> Flow {
        let mut label_at: HashMap<String, usize> = HashMap::default();
        for (i, it) in items.iter().enumerate() {
            if let Item::Label(l) = it {
                label_at.insert(l.clone(), i);
            }
        }
        let own_stack = items.iter().any(|it| {
            matches!(it, Item::Ins(t) | Item::Raw(t) if matches!(split(t).0.as_str(), "push" | "pop") || tokens(t).any(|x| x.starts_with("STKPTR") || x.starts_with("TOS")))
        });
        let mut open = vec![false; items.len()];
        for it in items {
            match it {
                // a branch written as an instruction (of a jump table) is one all the same
                Item::Ins(t) if BRANCHES.contains(&split(t).0.as_str()) => {}
                Item::Ins(t) | Item::Raw(t) => tokens(t).filter_map(|x| label_at.get(x)).for_each(|&i| open[i] = true),
                Item::Call(t) if own_stack => label_at.get(t).iter().for_each(|&&i| open[i] = true),
                _ => {}
            }
        }
        for (l, &i) in &label_at {
            open[i] |= outside && !l.starts_with("_L") || l.starts_with("__ISR") || l.starts_with("__v") || l == "__reset";
        }
        let mut f = Flow { label_at, open, returns: HashMap::default(), callers: HashMap::default() };
        // The `return`s of a routine that something unknown can enter, or that is not known to end in them alone.
        let mut unsure: Vec<usize> = Vec::new();
        for it in items {
            if let Item::Call(t) = it
                && let Some(&at) = f.label_at.get(t)
                && !f.returns.contains_key(&at)
            {
                let (r, known) = f.returns_of(items, at);
                f.returns.insert(at, (known && !own_stack).then_some(r));
            }
        }
        for (i, it) in items.iter().enumerate() {
            let Item::Call(t) = it else { continue };
            let Some(&at) = f.label_at.get(t) else { continue };
            match &f.returns[&at] {
                Some(rs) => rs.iter().for_each(|&r| f.callers.entry(r).or_default().push(i)),
                None => unsure.push(at),
            }
        }
        unsure.extend((0..items.len()).filter(|&i| f.open[i]));
        unsure.sort_unstable();
        unsure.dedup();
        for at in unsure {
            for r in f.returns_of(items, at).0 {
                f.callers.remove(&r);
            }
        }
        f
    }

    /// The `return`s that control can reach from item `at`, calls coming back, and whether those are all the ways it ends.
    fn returns_of(&self, items: &[Item], at: usize) -> (Vec<usize>, bool) {
        let mut seen = vec![false; items.len()];
        let mut todo = vec![at];
        let mut out = Vec::new();
        let mut known = true;
        while let Some(i) = todo.pop() {
            if i >= items.len() {
                known = false;
                continue;
            }
            if std::mem::replace(&mut seen[i], true) {
                continue;
            }
            let mut to = |l: &str| match self.label_at.get(l) {
                Some(&k) => todo.push(k),
                None => known = false,
            };
            match &items[i] {
                Item::Br(_, t) | Item::SkipBr(_, t) => to(t),
                Item::Call(t) => known &= self.label_at.contains_key(t),
                Item::Raw(t) => known &= goes_on(t),
                Item::Ins(t) => {
                    let (m, rest) = split(t);
                    match m.as_str() {
                        "return" | "retlw" => out.push(i),
                        m if BRANCHES.contains(&m) => to(rest),
                        "call" | "rcall" | "callw" | "retfie" | "reset" | "fcall" | "ljmp" => known = false,
                        // reading the low byte sets the latches for a jump table
                        "movf" if rest.to_ascii_uppercase().starts_with("PCL,") && rest.contains('w') => {}
                        _ => match table(items, i) {
                            Some(entries) => {
                                known &= !entries.is_empty();
                                todo.extend(entries);
                            }
                            None => known &= !tokens(rest).any(|x| matches!(x.to_ascii_uppercase().as_str(), "PCL" | "PCLATH" | "PCLATU")),
                        },
                    }
                }
                Item::Data(_) | Item::Org(_) => known = false,
                _ => {}
            }
            if falls(&items[i]) {
                todo.push(i + 1);
            }
            todo.extend(over(items, i));
        }
        out.sort_unstable();
        (out, known)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ins(t: &str) -> Item {
        Item::Ins(t.into())
    }

    fn call(t: &str) -> Item {
        Item::Call(t.into())
    }

    fn label(t: &str) -> Item {
        Item::Label(t.into())
    }

    /// The items at which a routine ends, and the calls after which each of them goes on.
    fn ends(items: &[Item], name: &str) -> (Option<Vec<usize>>, Vec<Option<Vec<usize>>>) {
        let f = Flow::new(items, false);
        let r = f.returns[&f.label_at[name]].clone();
        let c = r.iter().flatten().map(|r| f.callers.get(r).cloned()).collect();
        (r, c)
    }

    #[test]
    fn a_skipped_return_is_not_the_only_end() {
        let items = [
            call("F"),
            ins("bra _L0"),
            label("_L0"),
            ins("reset"),
            label("F"),
            ins("btfsc x, 0"),
            ins("return"),
            ins("movwf x"),
            ins("return"),
        ];
        assert_eq!(ends(&items, "F"), (Some(vec![6, 8]), vec![Some(vec![0]), Some(vec![0])]));
        // a skipped branch, with a label between the skip and it
        let items = [call("F"), label("F"), ins("btfss x, 0"), label("_L1"), Item::Br(Cc::Always, "_L1".into()), ins("return")];
        assert_eq!(ends(&items, "F").0, Some(vec![5]));
    }

    #[test]
    fn a_jump_to_another_routine_ends_in_its_returns() {
        let items = [call("F"), call("G"), ins("reset"), label("F"), Item::Br(Cc::Always, "G".into()), label("G"), ins("return")];
        assert_eq!(ends(&items, "F"), (Some(vec![6]), vec![Some(vec![0, 1])]));
    }

    #[test]
    fn a_routine_that_goes_on_unknown_makes_the_returns_it_reaches_unknown() {
        // `F` may leave through the assembly, so it is not known where; `G`'s return can be reached from it.
        let items = [
            call("F"),
            call("G"),
            ins("reset"),
            label("F"),
            Item::Raw("rcall away".into()),
            Item::Br(Cc::Always, "G".into()),
            label("G"),
            ins("return"),
        ];
        assert_eq!(ends(&items, "F").0, None);
        assert_eq!(ends(&items, "G"), (Some(vec![7]), vec![None]));
    }

    #[test]
    fn named_labels_and_other_modules_come_in_from_outside() {
        let items = [call("F"), ins("movlw low(F)"), ins("reset"), label("F"), ins("return")];
        assert_eq!(ends(&items, "F").1, vec![None]);
        let items = [call("F"), ins("reset"), label("F"), ins("return")];
        assert_eq!(ends(&items, "F").1, vec![Some(vec![0])]);
        assert!(Flow::new(&items, true).callers.is_empty());
    }

    #[test]
    fn a_program_that_moves_the_return_stack_has_no_known_returns() {
        let items = [call("F"), ins("incf STKPTR, f"), ins("reset"), label("F"), ins("return")];
        assert_eq!(ends(&items, "F").0, None);
    }

    #[test]
    fn a_jump_table_goes_to_each_of_its_branches() {
        let items = [
            call("F"),
            ins("reset"),
            label("F"),
            ins("brw"),
            ins("bra _L1"),
            ins("bra _L2"),
            label("_L1"),
            ins("return"),
            label("_L2"),
            ins("retlw 0x01"),
        ];
        assert_eq!(ends(&items, "F"), (Some(vec![7, 9]), vec![Some(vec![0]), Some(vec![0])]));
    }
}
