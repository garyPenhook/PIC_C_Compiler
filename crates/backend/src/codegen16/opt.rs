//! Clean-up passes over the generated item list.

use crate::asm::{Cc, Item};
use crate::fxhash::HashMap;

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

fn tokens(t: &str) -> impl Iterator<Item = &str> {
    t.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_')).filter(|s| !s.is_empty())
}

fn movlb_of(t: &str) -> Option<u32> {
    let t = t.trim();
    let rest = t.strip_prefix("movlb")?.trim();
    rest.parse::<u32>().ok()
}

/// Removes every `movlb` that selects the bank BSR already holds on all paths that reach it. A path is followed
/// from the reset vector through fall-through, jumps and the item after a call (a callee may leave any bank
/// selected); a label that assembly text or a call can reach, and every handler, starts with BSR unknown.
pub fn drop_redundant_movlb(items: Vec<Item>) -> Vec<Item> {
    let n = items.len();
    let mut label_at: HashMap<&str, usize> = HashMap::default();
    for (i, it) in items.iter().enumerate() {
        if let Item::Label(l) = it {
            label_at.insert(l.as_str(), i);
        }
    }
    // Labels some other kind of jump can reach: calls, assembly text (branches written as instructions, addresses
    // taken with `low`/`high`), and the interrupt entry.
    let mut open: Vec<bool> = vec![false; n];
    for it in &items {
        match it {
            Item::Call(t) => {
                if let Some(&i) = label_at.get(t.as_str()) {
                    open[i] = true;
                }
            }
            Item::Ins(t) | Item::Raw(t) => {
                for tok in tokens(t) {
                    if let Some(&i) = label_at.get(tok) {
                        open[i] = true;
                    }
                }
            }
            _ => {}
        }
    }
    for (l, &i) in &label_at {
        if l.starts_with("__ISR") || *l == "__reset" {
            open[i] = true;
        }
    }
    let mut at_label: Vec<Bsr> = (0..n).map(|i| if open[i] { Bsr::Unknown } else { Bsr::Bottom }).collect();
    // Does control fall from item `i` to item `i + 1`?
    let falls = |it: &Item| -> bool {
        match it {
            Item::Br(Cc::Always, _) => false,
            Item::Ins(t) => !matches!(t.split_whitespace().next(), Some("return" | "retfie" | "retlw" | "goto" | "bra")),
            _ => true,
        }
    };
    loop {
        let mut changed = false;
        let mut cur = Bsr::Bottom;
        for i in 0..n {
            match &items[i] {
                Item::Label(_) => {
                    // Fall-through joins whatever else reaches the label.
                    let m = meet(at_label[i], cur);
                    if m != at_label[i] {
                        at_label[i] = m;
                        changed = true;
                    }
                    cur = m;
                }
                Item::Br(_, t) | Item::SkipBr(_, t) => {
                    if let Some(&j) = label_at.get(t.as_str()) {
                        let m = meet(at_label[j], cur);
                        if m != at_label[j] {
                            at_label[j] = m;
                            changed = true;
                        }
                    }
                }
                Item::Call(_) | Item::Raw(_) => cur = Bsr::Unknown,
                Item::Ins(t) => {
                    if let Some(b) = movlb_of(t) {
                        cur = Bsr::Known(b);
                    } else if tokens(t).any(|x| x == "BSR") {
                        cur = Bsr::Unknown;
                    }
                }
                _ => {}
            }
            if !falls(&items[i]) {
                cur = Bsr::Bottom;
            }
        }
        if !changed {
            break;
        }
    }
    // Second walk: drop what is redundant.
    let mut out = Vec::with_capacity(n);
    let mut cur = Bsr::Bottom;
    for (i, it) in items.into_iter().enumerate() {
        let mut keep = true;
        match &it {
            Item::Label(_) => cur = meet(at_label[i], cur),
            Item::Call(_) | Item::Raw(_) => cur = Bsr::Unknown,
            Item::Ins(t) => {
                if let Some(b) = movlb_of(t) {
                    if cur == Bsr::Known(b) {
                        keep = false;
                    }
                    cur = Bsr::Known(b);
                } else if tokens(t).any(|x| x == "BSR") {
                    cur = Bsr::Unknown;
                }
            }
            _ => {}
        }
        if !falls(&it) {
            cur = Bsr::Bottom;
        }
        if keep {
            out.push(it);
        }
    }
    out
}

/// The first operand names a register every bank can reach: the core registers and the scratch bytes `__A0` to `__D3`
/// (the 16 bytes of common RAM).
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

/// Removes a `movlb` when what follows it, up to the next `movlb`, reaches no banked register: it selects a bank
/// nothing uses (the scratch bytes and the core registers are the same in every bank). Straight-line code only, so no
/// label, branch or call lies between the two. A `movlb` right after a skip stays, and so does one that ends a run
/// right after a skip: removing either would change what the skip jumps over or leave the bank unset on one path.
pub fn drop_idle_movlb(items: Vec<Item>) -> Vec<Item> {
    let n = items.len();
    let mut gone = vec![false; n];
    let mnem = |it: &Item| -> Option<(String, String)> {
        let Item::Ins(t) = it else { return None };
        let t = t.trim();
        let (m, rest) = t.split_once(char::is_whitespace).unwrap_or((t, ""));
        Some((m.to_ascii_lowercase(), rest.trim().to_string()))
    };
    for i in 0..n {
        if !matches!(mnem(&items[i]), Some((m, _)) if m == "movlb") {
            continue;
        }
        // the instruction before it must not be a skip
        let mut k = i;
        let mut after_skip = false;
        while k > 0 {
            k -= 1;
            match &items[k] {
                Item::Comment(_) => continue,
                it => {
                    after_skip = matches!(it, Item::SkipBr(..)) || matches!(mnem(it), Some((m, _)) if is_skip(&m));
                    break;
                }
            }
        }
        if after_skip {
            continue;
        }
        let mut prev_skip = false;
        let mut ok = false;
        for it in &items[i + 1..] {
            if matches!(it, Item::Comment(_)) {
                continue;
            }
            let Some((m, rest)) = mnem(it) else { break };
            if m == "movlb" {
                ok = !prev_skip;
                break;
            }
            let first = rest.split(',').next().unwrap_or("");
            let safe = match m.as_str() {
                "addwf" | "addwfc" | "andwf" | "asrf" | "clrf" | "comf" | "decf" | "decfsz" | "incf" | "incfsz" | "iorwf" | "lslf" | "lsrf" | "movf"
                | "movwf" | "rlf" | "rrf" | "subwf" | "subwfb" | "swapf" | "xorwf" | "btfsc" | "btfss" | "bcf" | "bsf" => bank_free(first),
                "movlw" | "addlw" | "andlw" | "iorlw" | "xorlw" | "sublw" | "nop" => true,
                _ => false,
            };
            if !safe {
                break;
            }
            prev_skip = is_skip(&m);
        }
        gone[i] = ok;
    }
    let mut i = 0;
    items
        .into_iter()
        .filter(|_| {
            let keep = !gone[i];
            i += 1;
            keep
        })
        .collect()
}
