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

use crate::asm::{Cc, Item, assemble, assemble16, words_of, words_of16};
use crate::fxhash::HashMap;
use image::{Cell, Names};

pub(crate) mod endings;
mod image;
pub(crate) mod rows;

/// Longest run, in instructions, that is looked for.
const MAX_LEN: usize = 48;

const SKIPS: [&str; 10] = ["btfsc", "btfss", "cpfseq", "cpfsgt", "cpfslt", "tstfsz", "decfsz", "dcfsnz", "incfsz", "infsnz"];

/// Instructions that change the flow of control or the stack.
const FLOW: [&str; 25] = [
    "brw", "fcall", "ljmp", "movlp", "return", "retfie", "retlw", "reset", "sleep", "push", "pop", "call", "rcall", "callw", "goto", "bra",
    "bz", "bnz", "bc", "bnc", "bn", "bnn", "bov", "bnov", "clrwdt",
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

/// `skips` says of each item whether it [`is_skip`].
fn tokenise(items: &[Item], cls: &[Class], skips: &[bool]) -> Vec<Tok> {
    let mut toks: Vec<Tok> = Vec::new();
    let mut run = 0usize;
    let mut guarded = 0u32;
    // Whether the last instruction skips the next one.
    let mut skipping = false;
    for (i, it) in items.iter().enumerate() {
        let after_skip = skipping;
        if !matches!(it, Item::Comment(_) | Item::Fence | Item::Label(_)) {
            skipping = skips[i];
        }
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

/// Every run of 2 to [`MAX_LEN`] tokens that may become a block and occurs at two or more of `starts`, which begin with the
/// same token: its length and its starts, in order. A run cannot start after a skip or with a tail call, stays inside one straight run of
/// tokens and ends at a tail call; a run ending in a skip is not one, nor (without `allow_plain`) one that does not
/// end in a call. Found by extending only the groups of starts that still agree, token by token, instead of
/// recording every run at every start.
fn repeated_runs(toks: &[Tok], starts: Vec<usize>, allow_plain: bool) -> Vec<(usize, Vec<usize>)> {
    let n = toks.len();
    let mut out = Vec::new();
    // (length so far, starts whose first `length` tokens are the same), only groups of two or more.
    let mut work: Vec<(usize, Vec<usize>)> = vec![(1, starts)];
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

/// The run to make a block of: its score, its length and its places, as token numbers or (in [`outline_core`]) item numbers.
type Best = (i64, usize, Vec<usize>);

/// The best run among those that begin at `starts` (as for [`repeated_runs`]), counting a call as `call_words` words and a
/// `return` as one.
fn best_run(toks: &[Tok], starts: Vec<usize>, allow_plain: bool, call_words: i64, first_pick: FirstPick) -> Option<Best> {
    let mut best: Option<Best> = None;
    for (len, starts) in repeated_runs(toks, starts, allow_plain) {
        let first = starts[0];
        let w: i64 = toks[first..first + len].iter().map(|t| t.words as i64).sum();
        let tail = toks[first + len - 1].kind == Kind::Tail;
        // Greedy and non-overlapping (the starts of a group are equal runs).
        let mut picked: Vec<usize> = Vec::new();
        for &s in &starts {
            if picked.last().is_none_or(|&p| s >= p + len) {
                picked.push(s);
            }
        }
        let n = picked.len() as i64;
        let gain = n * (w - call_words) - (w + if tail { 0 } else { 1 });
        // Ties go to the longer run, then to the one that starts first, so the output does not depend on the order the runs
        // are looked at.
        let score = match first_pick {
            FirstPick::Saves => gain,
            FirstPick::SavesForItsSize => gain * 1000 / (w + 2),
        };
        if gain > 0 && best.as_ref().is_none_or(|b| (score, len, std::cmp::Reverse(picked[0])) > (b.0, b.1, std::cmp::Reverse(b.2[0]))) {
            best = Some((score, len, picked));
        }
    }
    best
}

/// Replaces repeated runs by calls to shared blocks. `allow_plain` lets runs that do not end in a call cost a
/// hardware-stack level. Never returns a larger program than it was given.
pub fn outline(items: Vec<Item>, allow_plain: bool) -> Vec<Item> {
    outline_priced(items, allow_plain, 2, FirstPick::Saves)
}

/// `outline` with a call counted as `call_words` words (1 when every call will be an `rcall`, 2 for a `call`).
pub fn outline_priced(items: Vec<Item>, allow_plain: bool, call_words: i64, first_pick: FirstPick) -> Vec<Item> {
    outline_core(items, allow_plain, call_words, first_pick, Core::Pic18)
}

fn size_of(items: &[Item], core: Core) -> u32 {
    match core {
        Core::Pic18 => assemble(items, 0).words,
        Core::Pic16 => assemble16(items, 0, false).words,
    }
}

/// Which run becomes a block first. A run taken breaks up the ones that overlap it, so the order decides what is left to
/// share; neither order gives the smaller program every time.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum FirstPick {
    /// The one that saves the most words.
    Saves,
    /// The one that saves the most for the length of its block (short runs with many places).
    SavesForItsSize,
}

/// The ways to share blocks worth trying: what a call is taken to cost, and which run is taken first.
pub const WAYS: [(i64, FirstPick); 4] =
    [(2, FirstPick::Saves), (1, FirstPick::Saves), (2, FirstPick::SavesForItsSize), (1, FirstPick::SavesForItsSize)];

/// The smallest image of one of `programs` (the same one, written in different ways), the first of equals. `share` makes the
/// blocks in one of the [`WAYS`] and `finish` the image, from the size so far and the items to the same of the image. The program that is smallest after the first way is
/// the one the others are tried on, and the two smallest of those are finished.
pub fn smallest_way(
    programs: Vec<Vec<Item>>,
    size: impl Fn(&[Item]) -> u32 + Sync,
    share: impl Fn(&[Item], i64, FirstPick) -> Vec<Item> + Sync,
    finish: impl Fn((u32, Vec<Item>)) -> (u32, Vec<Item>) + Sync,
) -> (u32, Vec<Item>) {
    let way = |p: &[Item], k: usize| {
        let shared = share(p, WAYS[k].0, WAYS[k].1);
        (size(&shared), shared)
    };
    let first = programs.into_iter().map(|p| (way(&p, 0), p));
    let (one, program) = first.min_by_key(|(shared, _)| shared.0).expect("there is a program");
    let (two, (three, four)) = crate::opt::both(|| way(&program, 1), || (way(&program, 2), way(&program, 3)));
    let mut ways = [one, two, three, four];
    ways.sort_by_key(|w| w.0);
    let [a, b, ..] = ways;
    let (a, b) = crate::opt::both(|| finish(a.clone()), || finish(b.clone()));
    if b.0 < a.0 { b } else { a }
}

/// [`outline_priced`] for either core.
pub fn outline_core(items: Vec<Item>, allow_plain: bool, call_words: i64, first_pick: FirstPick, core: Core) -> Vec<Item> {
    share_runs(items, allow_plain, call_words, first_pick, core, true)
}

/// [`outline_core`]. The runs are looked at in groups that begin with the same two tokens, and with `remember` the best run
/// of a group is kept from one block to the next: making a block changes only the runs that reach a place where it is called.
/// The result is the same without, which takes many times as long.
fn share_runs(items: Vec<Item>, allow_plain: bool, call_words: i64, first_pick: FirstPick, core: Core, remember: bool) -> Vec<Item> {
    let before = size_of(&items, core);
    let mut cur = items.clone();
    let mut ids: HashMap<String, u32> = HashMap::default();
    let mut bodies: Vec<(String, Vec<Item>)> = Vec::new();
    let mut cls: Vec<Class> = cur.iter().map(|it| class_of(it, &mut ids, core)).collect();
    let mut skips: Vec<bool> = cur.iter().map(is_skip).collect();
    // A number for each item, which it keeps while others are replaced (so they are in the order of the program only among
    // the items that were there from the start), and the first number the calls of the last block made got.
    let mut nums: Vec<usize> = (0..cur.len()).collect();
    let mut next_num = cur.len();
    let mut last_calls = 0;
    // By the first two tokens: how many places begin with them, and the best run there, its places as item numbers.
    let mut known: HashMap<(u32, u32), (usize, Option<Best>)> = HashMap::default();
    loop {
        let toks = tokenise(&cur, &cls, &skips);
        // Whether a run from here can reach a call of the last block.
        let mut changed = vec![!remember; toks.len()];
        let mut call_at: Option<usize> = None;
        for s in (0..toks.len()).rev() {
            if nums[toks[s].item] >= last_calls {
                call_at = Some(s);
            }
            changed[s] |= call_at.is_some_and(|c| c - s < MAX_LEN && toks[c].run == toks[s].run);
        }
        let mut pairs: Vec<((u32, u32), usize)> = (1..toks.len())
            .map(|k| k - 1)
            .filter(|&s| !toks[s].after_skip && toks[s].kind != Kind::Tail && toks[s + 1].run == toks[s].run)
            .map(|s| ((toks[s].id, toks[s + 1].id), s))
            .collect();
        pairs.sort_unstable();
        // The token of each item, by its number.
        let mut tok_of = vec![usize::MAX; next_num];
        for (k, t) in toks.iter().enumerate() {
            tok_of[nums[t.item]] = k;
        }
        // the best candidate so far: its rank, then the pair
        type Rank = (i64, usize, std::cmp::Reverse<usize>);
        let mut best: Option<(Rank, (u32, u32))> = None;
        for g in pairs.chunk_by(|a, b| a.0 == b.0) {
            let key = g[0].0;
            if g.len() < 2 {
                known.remove(&key);
                continue;
            }
            if g.iter().any(|&(_, s)| changed[s]) || known.get(&key).is_none_or(|k| k.0 != g.len()) {
                let run = best_run(&toks, g.iter().map(|&(_, s)| s).collect(), allow_plain, call_words, first_pick);
                let run = run.map(|(score, len, at)| (score, len, at.into_iter().map(|s| nums[toks[s].item]).collect()));
                known.insert(key, (g.len(), run));
            }
            if let Some((score, len, at)) = &known[&key].1 {
                let rank = (*score, *len, std::cmp::Reverse(tok_of[at[0]]));
                if best.as_ref().is_none_or(|b| rank > b.0) {
                    best = Some((rank, key));
                }
            }
        }
        let best = best
            .and_then(|(_, key)| known[&key].1.as_ref())
            .map(|(_, len, at)| (*len, at.iter().map(|&n| tok_of[n]).collect::<Vec<usize>>()));
        let Some((len, picked)) = best else { break };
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
        let mut out_skips: Vec<bool> = Vec::with_capacity(cur.len());
        let mut out_nums: Vec<usize> = Vec::with_capacity(cur.len());
        last_calls = next_num;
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
                out_skips.push(skips[i]);
                out_nums.push(nums[i]);
                continue;
            };
            if matches!(&it, Item::Comment(t) if t.starts_with("#line ")) {
                out.push(it);
                out_cls.push(None);
                out_skips.push(false);
                out_nums.push(nums[i]);
            }
            if i == end {
                out.push(call.clone());
                out_cls.push(call_cls);
                out_skips.push(false);
                out_nums.push(next_num);
                next_num += 1;
                inside = None;
            }
        }
        debug_assert!(next_occ.peek().is_none() && inside.is_none(), "an occurrence was not replaced");
        cur = out;
        cls = out_cls;
        skips = out_skips;
        nums = out_nums;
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

/// Puts a shared block back into the places that call it when the image gets smaller: the calls were priced before the
/// code had its places, and a block that saves words with one-word calls can cost some with two-word ones. Sizes are of
/// the whole PIC18 image, one block at a time, the least useful first.
pub fn undo_dear_blocks(mut items: Vec<Item>) -> Vec<Item> {
    let mut names = Names::default();
    // The cell of each item (`None`: it takes no place).
    let cell_of = |it: &Item, names: &mut Names| image::cells(std::slice::from_ref(it), names).first().copied();
    let mut cells: Vec<Option<Cell>> = items.iter().map(|it| cell_of(it, &mut names)).collect();
    let words = |cells: &[Option<Cell>], n: usize| image::layout(&cells.iter().flatten().copied().collect::<Vec<Cell>>(), n).0;
    let mut best = words(&cells, names.len());
    // (block, its calls, the words of its body), what each saves with calls of two words
    let mut blocks: Vec<(i64, String)> = Vec::new();
    for (at, it) in items.iter().enumerate() {
        let Item::Label(l) = it else { continue };
        if !l.starts_with("__PL") {
            continue;
        }
        let Some(body) = block_body(&items, at) else { continue };
        let w: i64 = body.iter().map(|b| if let Item::Call(_) = b { 1 } else { cells_words(b) }).sum();
        let n = items.iter().filter(|x| matches!(x, Item::Call(t) if t == l)).count() as i64;
        blocks.push((n * (w - 2) - w, l.clone()));
    }
    blocks.sort();
    for (saves, l) in blocks {
        if saves > 2 {
            break;
        }
        let Some(at) = items.iter().position(|x| matches!(x, Item::Label(n) if *n == l)) else { continue };
        let Some(body) = block_body(&items, at) else { continue };
        // Any other mention of the block (a jump to it) keeps it.
        if items.iter().any(|x| matches!(x, Item::Br(_, t) | Item::SkipBr(_, t) if *t == l)) {
            continue;
        }
        let end = (at + 1..items.len()).find(|&k| ends_flow(&items[k])).expect("a block ends the flow");
        let here = |k: usize, it: &Item| match it {
            _ if (at..=end).contains(&k) => Some(false),
            Item::Call(t) if *t == l => Some(true),
            _ => None,
        };
        let body_cells: Vec<Option<Cell>> = body.iter().map(|it| cell_of(it, &mut names)).collect();
        let mut trial: Vec<Option<Cell>> = Vec::with_capacity(cells.len() + 8);
        for (k, it) in items.iter().enumerate() {
            match here(k, it) {
                None => trial.push(cells[k]),
                Some(true) => trial.extend(&body_cells),
                Some(false) => {}
            }
        }
        let w = words(&trial, names.len());
        if w < best {
            best = w;
            cells = trial;
            items = items
                .iter()
                .enumerate()
                .flat_map(|(k, it)| match here(k, it) {
                    None => vec![it.clone()],
                    Some(true) => body.clone(),
                    Some(false) => vec![],
                })
                .collect();
        }
    }
    items
}

fn cells_words(it: &Item) -> i64 {
    if let Item::Ins(t) = it { i64::from(words_of(t)) } else { 0 }
}

/// What a call of the shared block at the label `at` stands for: its instructions, the closing jump as the call it was.
fn block_body(items: &[Item], at: usize) -> Option<Vec<Item>> {
    let mut body = Vec::new();
    for it in &items[at + 1..] {
        match it {
            Item::Comment(_) | Item::Fence => {}
            Item::Ins(t) if mnemonic(t) == "return" => return Some(body),
            Item::Br(Cc::Always, t) => {
                body.push(Item::Call(t.clone()));
                return Some(body);
            }
            Item::Ins(_) | Item::Call(_) => body.push(it.clone()),
            _ => return None,
        }
    }
    None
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
            let boundary = guarded == 0
                && ends_flow(it)
                && !skip_before
                && list[i + 1..n]
                    .iter()
                    .find(|x| !matches!(x, Item::Comment(_) | Item::Fence))
                    .is_some_and(|x| matches!(x, Item::Label(_)));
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
    let mut names = Names::default();
    let cells: Vec<Vec<Cell>> = ps.iter().map(|p| image::cells(&p.items, &mut names)).collect();
    let measure =
        |order: &[usize]| image::layout(&order.iter().flat_map(|&k| cells[k].iter().copied()).collect::<Vec<Cell>>(), names.len());
    // A piece is known by its first label.
    let first_label = |k: usize| cells[k].iter().find_map(|c| if let Cell::Label(l) = c { Some(*l) } else { None });
    let mut owner: Vec<Option<usize>> = vec![None; names.len()];
    for (k, c) in cells.iter().enumerate() {
        for c in c {
            if let Cell::Label(l) = c {
                owner[*l as usize] = Some(k);
            }
        }
    }
    // The pieces that call or branch to each piece, one entry for each call.
    let mut callers: Vec<Vec<usize>> = vec![Vec::new(); ps.len()];
    for (k, c) in cells.iter().enumerate() {
        if first_label(k).is_none() {
            continue;
        }
        for c in c {
            if let Cell::Jump(t) | Cell::Cond(t) | Cell::Call(t) = c
                && let Some(o) = owner[*t as usize]
                && o != k
            {
                callers[o].push(k);
            }
        }
    }
    let mut order: Vec<usize> = (0..ps.len()).collect();
    let (mut best, mut labels) = measure(&order);
    // Each trial sizes the whole image, so the number of them shrinks as the image grows (the busiest callees first).
    let mut budget = 12_000_000 / best.max(1) as usize;
    let mut busiest: Vec<usize> = (0..ps.len()).filter(|&k| !ps[k].pinned && callers[k].len() >= 2 && first_label(k).is_some()).collect();
    busiest.sort_by_key(|&k| std::cmp::Reverse(callers[k].len()));
    for _round in 0..4 {
        let mut improved = false;
        for &k in &busiest {
            // Every caller already within an `rcall`'s reach (with room for the length of the pieces): nothing to gain.
            let addr = |k: usize, labels: &[u32]| first_label(k).map_or(0, |l| i64::from(labels[l as usize]));
            let here = addr(k, &labels);
            if callers[k].iter().all(|&c| (addr(c, &labels) - here).abs() < 700) {
                continue;
            }
            let cur_at = order.iter().position(|&x| x == k).expect("every piece is in the order");
            // Where the callers stand now: after the middle one, and after the ones a quarter and three quarters along.
            let mut at: Vec<usize> = callers[k].iter().filter_map(|c| order.iter().position(|x| x == c)).collect();
            at.sort_unstable();
            at.dedup();
            let mut tries: Vec<usize> = vec![at[at.len() / 2], at[at.len() / 4], at[at.len() * 3 / 4]];
            tries.dedup();
            let mut win: Option<(u32, Vec<usize>, Vec<u32>)> = None;
            for &t in &tries {
                if t == cur_at || t + 1 == cur_at || budget == 0 {
                    continue;
                }
                budget -= 1;
                let mut trial = order.clone();
                trial.remove(cur_at);
                trial.insert(if t > cur_at { t } else { t + 1 }, k);
                let (w, l) = measure(&trial);
                if w < best && win.as_ref().is_none_or(|(b, _, _)| w < *b) {
                    win = Some((w, trial, l));
                }
            }
            if let Some((w, o, l)) = win {
                (best, order, labels) = (w, o, l);
                improved = true;
            }
        }
        if !improved {
            break;
        }
    }
    let mut taken: Vec<Option<Piece>> = ps.drain(..).map(Some).collect();
    order.into_iter().flat_map(|k| taken[k].take().expect("each piece once").items).collect()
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
    fn remembering_the_best_runs_changes_nothing() {
        let mut shared = 0;
        for seed in 1..200u32 {
            let mut x = seed.wrapping_mul(2_654_435_761) | 1;
            let mut below = |n: u32| {
                x ^= x << 13;
                x ^= x >> 17;
                x ^= x << 5;
                x % n
            };
            let mut items = vec![Item::Label("main".into())];
            let kinds = 3 + below(7);
            while items.len() < 30 + 4 * seed as usize {
                match below(40) {
                    0 => items.push(Item::Label(format!("L{}", items.len()))),
                    1 | 2 => items.push(Item::Call(format!("F{}", below(2)))),
                    3 => items.extend([ins("btfsc A, 0, c"), ins("incf B, f, c")]),
                    4 => items.push(Item::Fence),
                    5 => items.push(Item::Comment("#line 1".into())),
                    // a copy of earlier code: long runs that overlap each other
                    6..9 => {
                        let from = below(items.len() as u32) as usize;
                        let to = (from + 2 + below(60) as usize).min(items.len());
                        let copy: Vec<Item> = items[from..to].iter().filter(|i| !matches!(i, Item::Label(_))).cloned().collect();
                        items.extend(copy);
                    }
                    k if k % 2 == 0 => items.push(ins(&format!("movlw 0x{:02X}", below(kinds)))),
                    _ => items.push(ins(&format!("movwf V{}, c", below(kinds)))),
                }
            }
            items.extend([ins("return"), Item::Label("F0".into()), ins("return"), Item::Label("F1".into()), ins("return")]);
            for (words, first) in WAYS {
                let plain = seed % 5 != 0;
                let quick = share_runs(items.clone(), plain, words, first, Core::Pic18, true);
                let slow = share_runs(items.clone(), plain, words, first, Core::Pic18, false);
                assert_eq!(format!("{quick:?}"), format!("{slow:?}"), "seed {seed}, {words} words, {first:?}");
                shared += quick.iter().filter(|i| matches!(i, Item::Label(l) if l.starts_with("__PL"))).count();
            }
        }
        assert!(shared > 5000, "only {shared} blocks");
    }

    /// Six calls of a block of two instructions: worth a word each where the calls take one word, a loss where they take two.
    #[test]
    fn a_block_out_of_reach_goes_back_into_its_callers() {
        let program = |gap: usize| {
            let mut items = vec![Item::Label("main".into())];
            for _ in 0..6 {
                items.push(Item::Call("__PL0".into()));
                items.extend((0..gap).map(|_| ins("nop")));
            }
            items.push(ins("return"));
            items.extend([Item::Label("__PL0".into()), ins("incf A, f, c"), ins("incf B, f, c"), ins("return")]);
            items
        };
        let near = program(3);
        assert_eq!(format!("{:?}", undo_dear_blocks(near.clone())), format!("{near:?}"));
        let far = program(1500);
        let out = undo_dear_blocks(far.clone());
        assert!(words(&out) < words(&far));
        assert!(!out.iter().any(|i| matches!(i, Item::Call(_) | Item::Label(_)) && !matches!(i, Item::Label(l) if l == "main")));
        assert_eq!(out.iter().filter(|i| matches!(i, Item::Ins(t) if t == "incf B, f, c")).count(), 6);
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
