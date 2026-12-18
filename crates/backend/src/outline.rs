//! Outlining (procedural abstraction) of repeated instruction runs, PIC18.
//!
//! Generated code repeats itself: the argument set-up and call of `OledFillRect(x, y, w, h, 1)` differ only in
//! constants, but screens full of identical `movlw 1 / movwf P__ON / ...` runs, `clrf` of a high byte before every
//! call, and the same statement written in several places are common. This pass runs on the final items, after every
//! peephole pass, and moves a run that occurs often enough into one shared block (`__PLn`) that each occurrence
//! calls. The run executes the same instructions in the same order, so registers, flags and memory after the call
//! are exactly what they were after the inline run.
//!
//! What may be outlined: straight-line instructions with no label inside, no branch, no stack or program-counter
//! access, and not inside a `Keep` (cycle counted) or `Fit` (jump table) region. Two refinements:
//!
//! * A run that ends in a `call` becomes a block that ends in a jump to that routine. The routine then returns
//!   straight to the outlined site, so the hardware stack is no deeper than before.
//! * Any other run adds one stack level while it executes, so those are used only when the program has the headroom
//!   (the worst case is one extra level in the main chain and in each interrupt priority).
//!
//! A skip instruction may sit inside a run, but not last (it would skip past the `return`), and not just before a
//! jump-ending run's last item. A run may not start straight after a skip instruction, which would now skip the
//! whole call instead of one instruction.

use crate::asm::{assemble, assemble16, words_of, words_of16, Cc, Item};
use crate::fxhash::HashMap;

/// Longest run, in instructions, that is looked for.
const MAX_LEN: usize = 48;

const SKIPS: [&str; 10] = ["btfsc", "btfss", "cpfseq", "cpfsgt", "cpfslt", "tstfsz", "decfsz", "dcfsnz", "incfsz", "infsnz"];

/// Instructions that change the flow of control or the stack.
const FLOW: [&str; 25] = [
    "brw", "fcall", "ljmp", "movlp", "return", "retfie", "retlw", "reset", "sleep", "push", "pop", "call", "rcall", "callw", "goto", "bra", "bz", "bnz", "bc", "bnc", "bn", "bnn", "bov", "bnov", "clrwdt",
];

/// Registers whose use makes an instruction depend on where it runs or on the stack.
const SPECIAL: [&str; 9] = ["pcl", "pclath", "pclatu", "tosl", "tosh", "tosu", "stkptr", "$", ":"];

/// The instruction set the items are written for.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Core {
    Pic18,
    /// The enhanced mid-range core: a call is one word, and `movlp`, `brw`, `fcall` and `ljmp` cannot be in a block.
    Pic16,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Kind {
    Plain,
    Skip,
    /// A `call`: only as the last instruction of a run.
    Tail,
}

struct Tok {
    id: u32,
    item: usize,
    words: u32,
    kind: Kind,
    /// An instruction before this one skips it (a run cannot start here).
    after_skip: bool,
    run: usize,
}

fn mnemonic(t: &str) -> String {
    t.split_whitespace().next().unwrap_or("").to_ascii_lowercase()
}

fn is_skip(it: &Item) -> bool {
    match it {
        Item::Ins(t) => SKIPS.contains(&mnemonic(t).as_str()),
        // Raw text may end in anything.
        Item::Raw(_) => true,
        _ => false,
    }
}

/// `Some(kind, text)` for an item that may be part of a run.
fn classify(it: &Item) -> Option<(Kind, String)> {
    match it {
        Item::Ins(t) => {
            let t = t.split(';').next().unwrap_or("").trim();
            let m = mnemonic(t);
            if m.is_empty() || FLOW.contains(&m.as_str()) {
                return None;
            }
            let low = t.to_ascii_lowercase();
            if SPECIAL.iter().any(|s| low.contains(s)) {
                return None;
            }
            let kind = if SKIPS.contains(&m.as_str()) { Kind::Skip } else { Kind::Plain };
            Some((kind, t.split_whitespace().collect::<Vec<_>>().join(" ")))
        }
        Item::Call(t) => Some((Kind::Tail, format!("\0call {t}"))),
        _ => None,
    }
}

/// What [`tokenise`] needs of one item, worked out once: the kind, the id of its text and its size in words for
/// an item that may be part of a run.
type Class = Option<(Kind, u32, u32)>;

fn class_of(it: &Item, ids: &mut HashMap<String, u32>, core: Core) -> Class {
    let (kind, text) = classify(it)?;
    let next = ids.len() as u32;
    let id = *ids.entry(text).or_insert(next);
    let words = match it {
        Item::Ins(t) if core == Core::Pic16 => words_of16(t),
        Item::Ins(t) => words_of(t),
        _ if core == Core::Pic16 => 1,
        _ => 2,
    };
    Some((kind, id, words))
}

fn tokenise(items: &[Item], cls: &[Class]) -> Vec<Tok> {
    let mut toks: Vec<Tok> = Vec::new();
    let mut run = 0usize;
    let mut guarded = 0u32;
    for (i, it) in items.iter().enumerate() {
        match it {
            Item::Keep(true) | Item::Fit(true) => {
                guarded += 1;
                run += 1;
                continue;
            }
            Item::Keep(false) | Item::Fit(false) => {
                guarded = guarded.saturating_sub(1);
                run += 1;
                continue;
            }
            Item::Comment(_) | Item::Fence => continue,
            _ => {}
        }
        if guarded > 0 {
            run += 1;
            continue;
        }
        match cls[i] {
            Some((kind, id, words)) => {
                let after_skip = items[..i].iter().rev().find(|x| !matches!(x, Item::Comment(_) | Item::Fence | Item::Label(_))).is_some_and(is_skip);
                toks.push(Tok { id, item: i, words, kind, after_skip, run });
                // A tail call ends the run: nothing after it may join a run that includes it.
                if kind == Kind::Tail {
                    run += 1;
                }
            }
            None => run += 1,
        }
    }
    toks
}

/// Every run of 2 to [`MAX_LEN`] tokens that may become a block and occurs at two or more starts: its length and
/// its starts, in order. A run cannot start after a skip or with a tail call, stays inside one straight run of
/// tokens and ends at a tail call; a run ending in a skip is not one, nor (without `allow_plain`) one that does not
/// end in a call. Found by extending only the groups of starts that still agree, token by token, instead of
/// recording every run at every start.
fn repeated_runs(toks: &[Tok], allow_plain: bool) -> Vec<(usize, Vec<usize>)> {
    let n = toks.len();
    let mut out = Vec::new();
    // (length so far, starts whose first `length` tokens are the same), only groups of two or more.
    let mut work: Vec<(usize, Vec<usize>)> = Vec::new();
    {
        let mut first: Vec<(u32, usize)> = (0..n).filter(|&s| !toks[s].after_skip && toks[s].kind != Kind::Tail).map(|s| (toks[s].id, s)).collect();
        first.sort_unstable();
        for g in first.chunk_by(|a, b| a.0 == b.0) {
            if g.len() >= 2 {
                work.push((1, g.iter().map(|&(_, s)| s).collect()));
            }
        }
    }
    let mut next: Vec<(u32, usize)> = Vec::new();
    while let Some((len, starts)) = work.pop() {
        // The token before is the same in every start of the group: a tail call ends the run.
        if len >= MAX_LEN || toks[starts[0] + len - 1].kind == Kind::Tail {
            continue;
        }
        next.clear();
        next.extend(starts.iter().filter(|&&s| s + len < n && toks[s + len].run == toks[s].run).map(|&s| (toks[s + len].id, s)));
        next.sort_unstable();
        for g in next.chunk_by(|a, b| a.0 == b.0) {
            if g.len() < 2 {
                continue;
            }
            let group: Vec<usize> = g.iter().map(|&(_, s)| s).collect();
            let s = group[0];
            let t = &toks[s + len];
            let valid = if t.kind == Kind::Tail { toks[s + len - 1].kind != Kind::Skip } else { t.kind != Kind::Skip && allow_plain };
            if valid {
                out.push((len + 1, group.clone()));
            }
            work.push((len + 1, group));
        }
    }
    out
}

/// Replaces repeated runs by calls to shared blocks. `allow_plain` lets runs that do not end in a call cost a
/// hardware-stack level. Never returns a larger program than it was given.
pub fn outline(items: Vec<Item>, allow_plain: bool) -> Vec<Item> {
    outline_priced(items, allow_plain, 2)
}

/// `outline` with a call counted as `call_words` words (1 when every call will be an `rcall`, 2 for a `call`).
pub fn outline_priced(items: Vec<Item>, allow_plain: bool, call_words: i64) -> Vec<Item> {
    outline_core(items, allow_plain, call_words, Core::Pic18)
}

fn size_of(items: &[Item], core: Core) -> u32 {
    match core {
        Core::Pic18 => assemble(items, 0).words,
        Core::Pic16 => assemble16(items, 0, false).words,
    }
}

/// [`outline_priced`] for either core.
pub fn outline_core(items: Vec<Item>, allow_plain: bool, call_words: i64, core: Core) -> Vec<Item> {
    let before = size_of(&items, core);
    let mut cur = items.clone();
    let mut ids: HashMap<String, u32> = HashMap::default();
    let mut bodies: Vec<(String, Vec<Item>)> = Vec::new();
    let mut cls: Vec<Class> = cur.iter().map(|it| class_of(it, &mut ids, core)).collect();
    loop {
        let toks = tokenise(&cur, &cls);
        let cands = repeated_runs(&toks, allow_plain);
        // The best run: most words saved, counting a call as two words and a `return` as one.
        let mut best: Option<(i64, usize, Vec<usize>)> = None;
        for (len, starts) in &cands {
            let len = *len;
            let first = starts[0];
            let w: i64 = toks[first..first + len].iter().map(|t| t.words as i64).sum();
            let tail = toks[first + len - 1].kind == Kind::Tail;
            // Greedy and non-overlapping (the starts of a group are equal runs).
            let mut picked: Vec<usize> = Vec::new();
            for &s in starts {
                if picked.last().is_none_or(|&p| s >= p + len) {
                    picked.push(s);
                }
            }
            let n = picked.len() as i64;
            let gain = n * (w - call_words) - (w + if tail { 0 } else { 1 });
            // Ties go to the longer run, then to the one that starts first, so the output does not depend on the
            // order the map is walked in.
            if gain > 0 && best.as_ref().is_none_or(|b| (gain, len, std::cmp::Reverse(picked[0])) > (b.0, b.1, std::cmp::Reverse(b.2[0]))) {
                best = Some((gain, len, picked));
            }
        }
        let Some((_, len, picked)) = best else { break };
        let name = format!("__PL{}", bodies.len());
        // The body from the first occurrence.
        let first = picked[0];
        let mut body: Vec<Item> = Vec::new();
        for k in 0..len {
            match &cur[toks[first + k].item] {
                Item::Call(t) => body.push(Item::Br(Cc::Always, t.clone())),
                it => body.push(it.clone()),
            }
        }
        if !matches!(body.last(), Some(Item::Br(..))) {
            body.push(Item::Ins("return".into()));
        }
        bodies.push((name.clone(), body));
        // Rebuild: each occurrence becomes `call name`, keeping its line markers. The occurrences (first and last
        // item) are in order and do not overlap; the items are moved, not copied.
        let occ: Vec<(usize, usize)> = picked.iter().map(|&s| (toks[s].item, toks[s + len - 1].item)).collect();
        debug_assert!(occ.iter().all(|o| o.0 <= o.1) && occ.windows(2).all(|w| w[0].1 < w[1].0), "occurrences out of order: {occ:?}");
        let mut out: Vec<Item> = Vec::with_capacity(cur.len());
        let mut out_cls: Vec<Class> = Vec::with_capacity(cur.len());
        let call = Item::Call(name.clone());
        let call_cls = class_of(&call, &mut ids, core);
        let mut next_occ = occ.iter().peekable();
        // The last item of the occurrence being replaced.
        let mut inside: Option<usize> = None;
        for (i, it) in std::mem::take(&mut cur).into_iter().enumerate() {
            if inside.is_none()
                && let Some(&&(start, end)) = next_occ.peek()
                && start == i
            {
                next_occ.next();
                inside = Some(end);
            }
            let Some(end) = inside else {
                out.push(it);
                out_cls.push(cls[i]);
                continue;
            };
            if matches!(&it, Item::Comment(t) if t.starts_with("#line ")) {
                out.push(it);
                out_cls.push(None);
            }
            if i == end {
                out.push(call.clone());
                out_cls.push(call_cls);
                inside = None;
            }
        }
        debug_assert!(next_occ.peek().is_none() && inside.is_none(), "an occurrence was not replaced");
        cur = out;
        cls = out_cls;
    }
    if bodies.is_empty() {
        return items;
    }
    if cur.iter().any(|i| matches!(i, Item::Comment(t) if t.starts_with("#line "))) {
        cur.push(Item::Comment(crate::codegen::RUNTIME_LINE.into()));
    }
    for (name, body) in bodies {
        cur.push(Item::Label(name));
        cur.extend(body);
    }
    if size_of(&cur, core) < before { cur } else { items }
}

/// One piece of the program that can stand anywhere: it starts at a label, ends in an instruction after which control
/// does not continue, and nothing falls into it.
struct Piece {
    items: Vec<Item>,
    /// Pieces that hold fixed data or fixed places (and the first one) stay where they are.
    pinned: bool,
}

fn ends_flow(it: &Item) -> bool {
    match it {
        Item::Br(Cc::Always, _) => true,
        Item::Ins(t) => matches!(mnemonic(t).as_str(), "return" | "retfie" | "goto"),
        _ => false,
    }
}

fn pieces_of(items: Vec<Item>) -> Vec<Piece> {
    // The last `Org`: nothing before it moves, nothing moves in front of it (the assembler stops when code runs past one).
    let last_org = items.iter().rposition(|i| matches!(i, Item::Org(_)));
    let mut out: Vec<Piece> = Vec::new();
    let mut cur: Vec<Item> = Vec::new();
    let mut guarded = 0i32;
    let mut pin = true;
    let mut prev: Option<usize> = None;
    let n = items.len();
    let list: Vec<Item> = items;
    for (i, it) in list.iter().enumerate() {
        match it {
            Item::Keep(true) | Item::Fit(true) => guarded += 1,
            Item::Keep(false) | Item::Fit(false) => guarded -= 1,
            _ => {}
        }
        if matches!(it, Item::Data(_) | Item::Org(_) | Item::Raw(_) | Item::Keep(_) | Item::Fit(_)) || last_org.is_some_and(|o| i <= o) {
            pin = true;
        }
        cur.push(it.clone());
        let meaningful = !matches!(it, Item::Comment(_) | Item::Fence);
        let skip_before = prev.is_some_and(|p| matches!(&list[p], Item::SkipBr(..)) || is_skip(&list[p]));
        if meaningful {
            let boundary = guarded == 0 && ends_flow(it) && !skip_before && list[i + 1..n].iter().find(|x| !matches!(x, Item::Comment(_) | Item::Fence)).is_some_and(|x| matches!(x, Item::Label(_)));
            prev = Some(i);
            if boundary {
                out.push(Piece { items: std::mem::take(&mut cur), pinned: pin });
                pin = false;
            }
        }
    }
    if !cur.is_empty() {
        out.push(Piece { items: cur, pinned: true });
    }
    // The first piece (the reset code) stays first.
    if let Some(f) = out.first_mut() {
        f.pinned = true;
    }
    out
}

fn flatten(ps: &[Piece]) -> Vec<Item> {
    ps.iter().flat_map(|p| p.items.iter().cloned()).collect()
}

/// PIC18: moves routines and shared blocks next to the code that calls them, so that more calls and branches fit a
/// one-word `rcall` or `bra`. A move is kept only when the assembled image gets smaller. Pieces are cut where control
/// cannot continue, so no move can change what a program does.
pub fn place_near_callers(items: Vec<Item>) -> Vec<Item> {
    let mut ps = pieces_of(items);
    if ps.len() < 8 {
        return flatten(&ps);
    }
    let first = assemble(&flatten(&ps), 0);
    let mut best = first.words;
    let mut labels = first.labels;
    // Each trial assembles the whole image, so the number of them shrinks as the image grows (the busiest callees first).
    let mut budget = 2_000_000 / best.max(1) as usize;
    for _round in 0..3 {
        let mut improved = false;
        // Label -> piece index, and for each piece the pieces that call or branch to it.
        let mut order: Vec<usize> = (0..ps.len()).collect();
        let mut owner: HashMap<String, usize> = HashMap::default();
        for (k, p) in ps.iter().enumerate() {
            for it in &p.items {
                if let Item::Label(l) = it {
                    owner.insert(l.clone(), k);
                }
            }
        }
        // Identify pieces by the first label so the order survives moves.
        let ids: Vec<Option<String>> = ps.iter().map(|p| p.items.iter().find_map(|i| if let Item::Label(l) = i { Some(l.clone()) } else { None })).collect();
        let mut refs: Vec<Vec<String>> = vec![Vec::new(); ps.len()]; // callers (by id) of each piece
        for p in &ps {
            let Some(me) = p.items.iter().find_map(|i| if let Item::Label(l) = i { Some(l.clone()) } else { None }) else { continue };
            for it in &p.items {
                let t = match it {
                    Item::Call(t) | Item::Br(_, t) | Item::SkipBr(_, t) => t,
                    _ => continue,
                };
                if let Some(&o) = owner.get(t)
                    && ids[o].as_deref() != Some(me.as_str())
                {
                    refs[o].push(me.clone());
                }
            }
        }
        order.sort_by_key(|&k| std::cmp::Reverse(refs[k].len()));
        for k in order {
            let Some(id) = ids[k].clone() else { continue };
            if ps[k].pinned || refs[k].len() < 2 {
                continue;
            }
            // Every caller already within an `rcall`'s reach (with room for the length of the pieces): nothing to gain.
            let here = labels.get(&id).copied().unwrap_or(0) as i64;
            if refs[k].iter().all(|c| labels.get(c).is_some_and(|&a| (a as i64 - here).abs() < 700)) {
                continue;
            }
            let Some(cur_at) = ps.iter().position(|p| p.items.iter().any(|i| matches!(i, Item::Label(l) if *l == id))) else { continue };
            // Where the callers stand now.
            let mut at: Vec<usize> = refs[k].iter().filter_map(|c| ps.iter().position(|p| p.items.iter().any(|i| matches!(i, Item::Label(l) if l == c)))).collect();
            at.sort_unstable();
            at.dedup();
            let mut tries: Vec<usize> = vec![at[at.len() / 2], at[at.len() / 4]];
            tries.dedup();
            let mut win: Option<(u32, usize, HashMap<String, u32>)> = None;
            for &t in &tries {
                if t == cur_at || t + 1 == cur_at || budget == 0 {
                    continue;
                }
                budget -= 1;
                let mut trial: Vec<Piece> = Vec::with_capacity(ps.len());
                let moved = Piece { items: ps[cur_at].items.clone(), pinned: false };
                let mut moved = Some(moved);
                for (j, p) in ps.iter().enumerate() {
                    if j == cur_at {
                        continue;
                    }
                    trial.push(Piece { items: p.items.clone(), pinned: p.pinned });
                    if j == t {
                        trial.push(moved.take().expect("once"));
                    }
                }
                let a = assemble(&flatten(&trial), 0);
                if a.words < best && win.as_ref().is_none_or(|(b, _, _)| a.words < *b) {
                    win = Some((a.words, t, a.labels));
                }
            }
            if let Some((w, t, l)) = win {
                labels = l;
                let moved = ps.remove(cur_at);
                let t = if t > cur_at { t - 1 } else { t };
                ps.insert(t + 1, moved);
                best = w;
                improved = true;
            }
        }
        if !improved {
            break;
        }
    }
    flatten(&ps)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ins(s: &str) -> Item {
        Item::Ins(s.into())
    }

    fn site(v: u8) -> Vec<Item> {
        vec![ins(&format!("movlw 0x{v:02X}")), ins("movwf A, c"), ins("clrf A+1, c"), ins("movlw 0x01"), ins("movwf B, c")]
    }

    fn words(items: &[Item]) -> u32 {
        assemble(items, 0).words
    }

    #[test]
    fn repeated_run_becomes_a_call() {
        let mut items = vec![Item::Label("main".into())];
        for _ in 0..6 {
            items.extend(site(5));
            items.push(Item::Call("F".into()));
        }
        items.push(Item::Label("F".into()));
        items.push(ins("return"));
        let before = words(&items);
        let out = outline(items, true);
        assert!(words(&out) < before, "{} !< {}", words(&out), before);
        assert!(out.iter().any(|i| matches!(i, Item::Label(l) if l == "__PL0")));
        // The run ends in the call to F, so the block jumps to it and needs no `return` of its own.
        assert!(out.iter().any(|i| matches!(i, Item::Br(Cc::Always, t) if t == "F")));
    }

    #[test]
    fn runs_that_differ_stay_inline() {
        let mut items = vec![Item::Label("main".into())];
        for v in 0..6 {
            items.extend(site(v));
            items.push(Item::Call("F".into()));
        }
        items.push(Item::Label("F".into()));
        items.push(ins("return"));
        // The common tail (everything after the first `movlw`) is still shared.
        let out = outline(items.clone(), true);
        assert!(words(&out) < words(&items));
        assert!(out.iter().filter(|i| matches!(i, Item::Call(t) if t == "__PL0")).count() >= 6);
    }

    #[test]
    fn plain_runs_need_stack_headroom() {
        let mut items = vec![Item::Label("main".into())];
        for _ in 0..6 {
            items.extend(site(5));
            items.push(ins("nop"));
            items.push(Item::Label("x".into()));
            items.push(Item::Br(Cc::Always, "x".into()));
        }
        let none = outline(items.clone(), false);
        assert_eq!(words(&none), words(&items));
        let some = outline(items.clone(), true);
        assert!(words(&some) < words(&items));
    }

    #[test]
    fn labels_branches_and_guards_split_runs() {
        let mut items = vec![Item::Label("main".into())];
        for k in 0..6 {
            items.extend(site(5));
            items.push(Item::Label(format!("l{k}")));
            items.extend(site(5));
            items.push(Item::Br(Cc::Always, "main".into()));
        }
        let out = outline(items, true);
        // No block contains a label or a branch from the middle of a site.
        let at = out.iter().position(|i| matches!(i, Item::Label(l) if l == "__PL0")).unwrap();
        assert!(out[at + 1..].iter().all(|i| !matches!(i, Item::Label(l) if l.starts_with('l'))));
        let mut keep = vec![Item::Keep(true)];
        for _ in 0..6 {
            keep.extend(site(5));
        }
        keep.push(Item::Keep(false));
        assert_eq!(words(&outline(keep.clone(), true)), words(&keep));
    }

    #[test]
    fn skip_rules() {
        // A skip is never the last instruction of a block, and a program counter access is never outlined.
        let mut items = vec![Item::Label("main".into())];
        for _ in 0..6 {
            items.extend(site(5));
            items.push(ins("btfsc PORTA, 0, c"));
            items.push(Item::Label("y".into()));
        }
        let out = outline(items, true);
        if let Some(at) = out.iter().position(|i| matches!(i, Item::Label(l) if l == "__PL0")) {
            let body: Vec<&Item> = out[at + 1..].iter().take_while(|i| !matches!(i, Item::Label(_))).collect();
            assert!(!matches!(body.iter().rev().nth(1), Some(Item::Ins(t)) if t.starts_with("btfsc")));
        }
        let mut pc = vec![Item::Label("main".into())];
        for _ in 0..6 {
            pc.extend(site(5));
            pc.push(ins("addwf PCL, f, c"));
            pc.push(Item::Label("z".into()));
        }
        let o = outline(pc, true);
        let at = o.iter().position(|i| matches!(i, Item::Label(l) if l == "__PL0")).unwrap();
        assert!(o[at..].iter().all(|i| !matches!(i, Item::Ins(t) if t.contains("PCL"))));
        // A run straight after a skip stays where it is (the skip would now jump over the whole call).
        let mut after = vec![Item::Label("main".into())];
        for _ in 0..6 {
            after.push(ins("btfsc PORTA, 0, c"));
            after.extend(site(5));
            after.push(Item::Label("w".into()));
        }
        let o = outline(after, true);
        for w in o.windows(2) {
            if matches!(&w[0], Item::Ins(t) if t.starts_with("btfsc")) {
                assert!(!matches!(&w[1], Item::Call(_)), "a call straight after a skip");
            }
        }
    }
}
