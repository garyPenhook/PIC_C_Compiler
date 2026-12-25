//! Work on the bytes of a wider value, one byte after the other, as a call: a row.
//!
//! A copy of a `long` is the same instructions four times, on neighbouring bytes, and so is an addition or a comparison.
//! Rows that differ only in where their operands are become one routine that is given the address in a pointer.
//!
//! * PIC18: `lfsr 0, from`, `lfsr 1, to` and a call, five words, stand for four `movff` or four `movf` with another
//!   instruction each, eight words. A further four bytes of the same copy take one more.
//! * Both cores: when one side is a scratch register, `movlw address` and a call, two words, stand for two words a byte (and,
//!   on the enhanced mid-range core, the bank selection). The routine sets the high byte of the pointer: it has one entry for
//!   each that is needed.
//!
//! What is left in `WREG` and in the flags is the same: the last instruction of a row loads or works on the same byte
//! (`moviw` sets Z as `movf` does; an increment of a pointer, `lfsr` and `movff` set nothing), and `movlw` goes in front of a
//! row that begins by loading `WREG`, or where nothing wants it. What is free, `wanted` finds out for the whole program.
//! A handler that does not save the pointers itself has them wanted at its end, so nothing in it changes.
//!
//! This is done before equal runs are looked for, so that the calls and the pointer loads can be shared in turn. As a call
//! takes a level of the return stack, it is for programs with levels to spare, like the blocks that end in a `return`.

use super::{Core, is_skip};
use crate::asm::{Cc, Item, words_of};
use crate::flow::{BRANCHES, Flow, falls, nothing, over, split, table};
use crate::fxhash::HashSet;
use std::collections::{BTreeMap, BTreeSet};

/// How the labels of the rows begin.
pub(crate) const LABEL: &str = "__ROW";

/// The low and the high byte of FSR0, then of FSR1, and `WREG`.
const ALL: u8 = 0b11111;
const FSR0: u8 = 0b00011;
const FSR1: u8 = 0b01100;
const W: u8 = 0b10000;

/// Which of these an instruction reads, and which it sets without reading them.
fn uses(t: &str) -> (u8, u8) {
    let (m, rest) = split(t);
    let ops: Vec<String> = rest.split(',').map(|x| x.trim().to_ascii_uppercase()).collect();
    if matches!(m.as_str(), "lfsr" | "addfsr" | "subfsr") {
        let bits = match ops[0].trim_start_matches("FSR") {
            "0" => FSR0,
            "1" => FSR1,
            "2" => 0,
            _ => return (ALL, 0),
        };
        return if m == "lfsr" { (0, bits) } else { (bits, 0) };
    }
    let (mut reads, mut sets) = match m.as_str() {
        "movlw" | "retlw" | "moviw" => (0, W),
        // these work on their operand alone; the result goes to it or to `WREG`
        "movf" | "incf" | "decf" | "comf" | "swapf" | "rlcf" | "rlncf" | "rrcf" | "rrncf" | "rlf" | "rrf" | "lslf" | "lsrf" | "asrf"
        | "incfsz" | "decfsz" | "infsnz" | "dcfsnz" => (0, if ops.get(1).is_some_and(|d| d == "W") { W } else { 0 }),
        "movff" | "movffl" | "clrf" | "setf" | "negf" | "bcf" | "bsf" | "btg" | "btfsc" | "btfss" | "tstfsz" | "movlb" | "movlp"
        | "nop" | "clrwdt" | "sleep" | "return" | "goto" | "bra" | "bz" | "bnz" | "bc" | "bnc" | "bn" | "bnn" | "bov" | "bnov" => (0, 0),
        _ => (W, 0),
    };
    // What a skip passes over a `WREG` result with is not known here: only plain instructions set it for sure.
    for (k, o) in ops.iter().enumerate() {
        for name in crate::flow::tokens(o) {
            let bits = match name {
                "FSR0L" => 0b0001,
                "FSR0H" => 0b0010,
                "FSR1L" => 0b0100,
                "FSR1H" => 0b1000,
                "FSR0" | "INDF0" | "POSTINC0" | "POSTDEC0" | "PREINC0" | "PLUSW0" => FSR0 | if name == "PLUSW0" { W } else { 0 },
                "FSR1" | "INDF1" | "POSTINC1" | "POSTDEC1" | "PREINC1" | "PLUSW1" => FSR1 | if name == "PLUSW1" { W } else { 0 },
                "WREG" => W,
                _ => continue,
            };
            let plain = *o == name;
            if plain
                && bits.count_ones() == 1
                && (matches!(m.as_str(), "movff" | "movffl") && k == 1 || matches!(m.as_str(), "movwf" | "clrf" | "setf"))
            {
                sets |= bits;
            } else if !plain && bits.count_ones() == 1 {
                // `FSR0L+1` is another register
                reads |= ALL;
            } else {
                reads |= bits;
            }
        }
    }
    // an instruction that reads what it sets has it wanted in front
    sets &= !reads;
    (reads, sets)
}

/// Which of the pointer bytes and `WREG` may still be wanted in front of each item, and after the last.
fn wanted(items: &[Item], outside: bool) -> Vec<u8> {
    let n = items.len();
    let flow = Flow::new(items, outside);
    let uses: Vec<(u8, u8)> = items
        .iter()
        .map(|it| match it {
            Item::Ins(t) => self::uses(t),
            Item::SkipBr(t, _) => self::uses(t),
            _ => (0, 0),
        })
        .collect();
    let mut live = vec![0u8; n + 1];
    live[n] = ALL;
    loop {
        let mut changed = false;
        for i in (0..n).rev() {
            let at = |l: &str| flow.label_at.get(l).map_or(ALL, |&j| live[j]);
            let next = live[i + 1];
            let after = match &items[i] {
                Item::Br(cc, t) => at(t) | if *cc == Cc::Always { 0 } else { next },
                Item::SkipBr(_, t) => at(t) | next,
                // what the routine reads, and what is wanted after it, which its `return`s hand on
                Item::Call(t) => match flow.label_at.get(t) {
                    Some(j) if flow.returns[j].is_some() => live[*j],
                    _ => ALL,
                },
                Item::Raw(_) | Item::Org(_) | Item::Data(_) => ALL,
                Item::Ins(t) => {
                    let (m, rest) = split(t);
                    let on = match m.as_str() {
                        "return" | "retlw" => flow.callers.get(&i).map_or(ALL, |c| c.iter().fold(0, |v, &c| v | live[c + 1])),
                        "goto" | "bra" => at(rest),
                        "call" | "rcall" | "callw" => ALL,
                        m if BRANCHES.contains(&m) => at(rest) | next,
                        _ => match table(items, i) {
                            Some(e) => e.iter().fold(if e.is_empty() { ALL } else { 0 }, |v, &k| v | live[k]),
                            None if falls(&items[i]) => next,
                            None => ALL,
                        },
                    };
                    on | over(items, i).map_or(0, |k| live[k])
                }
                _ => next,
            };
            // (`incfsz x, w` sets `WREG` on both ways on)
            let v = uses[i].0 | after & !uses[i].1;
            if v & !live[i] != 0 {
                live[i] |= v;
                changed = true;
            }
        }
        if !changed {
            return live;
        }
    }
}

/// Where a row can be replaced.
struct Site {
    /// Its first item and the one after its last.
    from: usize,
    to: usize,
    /// The instructions of the routine that does it.
    body: Vec<String>,
    /// How many times the routine does it: a copy of eight bytes is two of four.
    times: usize,
    give: Give,
    /// What must not be wanted after it.
    free: u8,
    /// Words it takes now, and as a call.
    now: u32,
    then: u32,
}

/// How the routine is told where the operands are.
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord)]
enum Give {
    /// PIC18: FSR0 and FSR1 are loaded with the addresses of these.
    Pointers(String, String),
    /// The low byte of this address goes in `WREG`; the routine has an entry for each high byte.
    Low(u32),
}

/// The device, as far as this needs to know it.
pub(crate) struct Ram<'a> {
    pub(crate) core: Core,
    /// The address of the byte an operand names, when that is RAM the compiler gives out.
    pub(crate) addr: &'a (dyn Fn(&str) -> Option<u32> + Sync),
    /// PIC18: `movff` or `movffl`, whichever reaches the pointer registers.
    pub(crate) copy: &'static str,
    /// Modules linked to the program may call its routines.
    pub(crate) outside: bool,
}

/// The scratch registers, which stand where they are in a row.
fn scratch(op: &str) -> bool {
    let b = op.as_bytes();
    b.len() >= 4 && op.starts_with("__") && (b'A'..=b'D').contains(&b[2]) && b[3].is_ascii_digit() && (b.len() == 4 || b[4] == b'+')
}

/// What is done for one byte: `movff from, to`, or `movf from, w` and another instruction on `to`.
struct Step<'a> {
    from: &'a str,
    to: &'a str,
    /// The other instruction and what follows its operand (`, f, c`).
    does: Option<(String, &'a str)>,
    /// The item after it.
    end: usize,
    words: u32,
}

/// The steps that begin at item `i`, at most eight; bank selections between them are left out (they stay in front).
fn steps_at<'a>(items: &'a [Item], i: usize, core: Core, exact: &[bool]) -> Vec<Step<'a>> {
    let mut out: Vec<Step> = Vec::new();
    // the byte `WREG` was loaded with
    let mut loaded: Option<&str> = None;
    for (k, it) in items.iter().enumerate().skip(i) {
        let t = match it {
            Item::Comment(_) | Item::Fence => continue,
            Item::Ins(t) if !exact[k] => t,
            _ => break,
        };
        let (m, rest) = split(t);
        let (op, more) = rest.split_once(',').map_or((rest, ""), |(o, _)| (o.trim(), &rest[o.len()..]));
        match (m.as_str(), loaded) {
            ("movlb", _) if core == Core::Pic16 && k > i => {}
            ("movff" | "movffl", None) => {
                out.push(Step { from: op, to: more[1..].trim(), does: None, end: k + 1, words: if m == "movff" { 2 } else { 3 } })
            }
            ("movf", None) if more.trim_start_matches([',', ' ']).to_ascii_lowercase().starts_with('w') => loaded = Some(op),
            ("movwf" | "addwf" | "addwfc" | "subwf" | "subwfb" | "subfwb" | "andwf" | "iorwf" | "xorwf", Some(from)) => {
                out.push(Step { from, to: op, does: Some((m, more)), end: k + 1, words: 2 });
                loaded = None;
            }
            _ => break,
        }
        if out.len() == 8 {
            break;
        }
    }
    out
}

/// The rows that begin at item `i`, those that save the most first.
fn sites_at(items: &[Item], i: usize, ram: &Ram, exact: &[bool]) -> Vec<Site> {
    let steps = steps_at(items, i, ram.core, exact);
    let Some(first) = steps.first() else { return Vec::new() };
    let (Some(a), Some(b)) = ((ram.addr)(first.from), (ram.addr)(first.to)) else { return Vec::new() };
    let n = (0u32..)
        .zip(&steps)
        .take_while(|(k, s)| {
            s.does.is_some() == first.does.is_some() && (ram.addr)(s.from) == Some(a + k) && (ram.addr)(s.to) == Some(b + k)
        })
        .count();
    let words = |n: usize| steps[..n].iter().map(|s| s.words).sum::<u32>();
    let mut out = Vec::new();
    let pic18 = ram.core == Core::Pic18;
    // One side stays where it is and the pointer goes along the other.
    let along = if scratch(first.to) {
        Some((a, true))
    } else if scratch(first.from) {
        Some((b, false))
    } else {
        None
    };
    if let Some((at, load)) = along {
        // (without the pointer registers in reach of `movff` the rows are no shorter)
        for n in (2..=n.min(4)).rev().filter(|_| !pic18 || ram.copy == "movff") {
            // inside one bank, where the addresses go up as the bytes do
            if !pic18 && (at >> 7 != (at + n as u32 - 1) >> 7 || !(0x20..0x80).contains(&(at & 0x7F))) {
                continue;
            }
            let body: Option<Vec<String>> = steps[..n]
                .iter()
                .map(|s| {
                    Some(match (&s.does, load) {
                        (None, true) => vec![format!("movff POSTINC0, {}", s.to)],
                        (None, false) => vec![format!("movff {}, POSTINC0", s.from)],
                        (Some((m, more)), true) => {
                            vec![if pic18 { "movf POSTINC0, w, c" } else { "moviw FSR0++" }.to_string(), format!("{m} {}{more}", s.to)]
                        }
                        (Some((m, more)), false) if pic18 => vec![
                            format!("movf {}, w, c", s.from),
                            format!("{m} POSTINC0{}, c", more.trim_end_matches(['b', 'c', ' ', ','])),
                        ],
                        (Some((m, _)), false) if m == "movwf" => vec![format!("movf {}, w", s.from), "movwi FSR0++".to_string()],
                        _ => return None,
                    })
                })
                .collect::<Option<Vec<_>>>()
                .map(|v| v.concat());
            if let Some(body) = body {
                // a `movff` leaves `WREG` alone, the call does not
                let free = FSR0 | if first.does.is_none() { W } else { 0 };
                out.push(Site { from: i, to: steps[n - 1].end, body, times: 1, give: Give::Low(at), free, now: words(n), then: 2 });
            }
        }
    }
    if pic18 {
        let give = Give::Pointers(first.from.into(), first.to.into());
        let mut two = |each: usize, times: usize, body: Vec<String>| {
            let n = each * times;
            out.push(Site {
                from: i,
                to: steps[n - 1].end,
                body,
                times,
                give: give.clone(),
                free: FSR0 | FSR1,
                now: words(n),
                then: 4 + times as u32,
            });
        };
        if first.does.is_none() {
            for each in [4, 3] {
                (1..=n / each).for_each(|times| two(each, times, vec![format!("{} POSTINC0, POSTINC1", ram.copy); each]));
            }
        } else if n >= 4 {
            let body = steps[..4]
                .iter()
                .filter_map(|s| s.does.as_ref())
                .flat_map(|(m, more)| {
                    ["movf POSTINC0, w, c".to_string(), format!("{m} POSTINC1{}, c", more.trim_end_matches(['b', 'c', ' ', ',']))]
                })
                .collect();
            two(4, 1, body);
        }
    }
    out.sort_by_key(|s| s.then as i64 - s.now as i64);
    out
}

/// The program with its rows as calls, when that may make it smaller: with only the routines that have a pointer for each
/// side, which are few and serve many places, and with those that are given one address as well. The caller measures.
pub(crate) fn share_rows(items: &[Item], ram: &Ram) -> Vec<Vec<Item>> {
    let mut exact = vec![false; items.len()];
    let mut guarded = 0u32;
    for (i, it) in items.iter().enumerate() {
        match it {
            Item::Keep(true) | Item::Fit(true) => guarded += 1,
            Item::Keep(false) | Item::Fit(false) => guarded = guarded.saturating_sub(1),
            _ => {}
        }
        exact[i] = guarded > 0;
    }
    let live = wanted(items, ram.outside);
    let mut after_skip = false;
    let mut found: Vec<Vec<Site>> = Vec::with_capacity(items.len());
    for (i, it) in items.iter().enumerate() {
        let mut sites = Vec::new();
        if !after_skip && matches!(it, Item::Ins(_)) && !exact[i] {
            sites = sites_at(items, i, ram, &exact);
            sites.retain(|s| live[s.to] & s.free == 0);
        }
        found.push(sites);
        if !nothing(it) && !matches!(it, Item::Label(_)) {
            after_skip = is_skip(it);
        }
    }
    let mut out = Vec::new();
    if ram.core == Core::Pic18 {
        out.extend(with_calls(items, ram, &found, false));
    }
    out.extend(with_calls(items, ram, &found, true));
    out
}

/// The program with calls in some of the places `found`; `low`: also of routines that are given an address in `WREG`.
fn with_calls(items: &[Item], ram: &Ram, found: &[Vec<Site>], low: bool) -> Option<Vec<Item>> {
    // Which routines to make: one that does not save its own words is left out, and the places that would have used it look
    // for another. The same row in several places is counted once: that much is shared without this.
    let mut dear: HashSet<Vec<String>> = HashSet::default();
    let chosen = loop {
        let mut chosen: Vec<&Site> = Vec::new();
        let mut end = 0;
        for sites in found {
            if let Some(s) =
                sites.iter().find(|s| s.from >= end && (low || matches!(s.give, Give::Pointers(..))) && !dear.contains(&s.body))
            {
                chosen.push(s);
                end = s.to;
            }
        }
        let mut routines: BTreeMap<&[String], (u32, BTreeSet<&Give>)> = BTreeMap::new();
        for s in &chosen {
            let e = routines.entry(&s.body).or_default();
            if e.1.insert(&s.give) {
                e.0 += s.now - s.then;
            }
        }
        let cost = |body: &[String], gives: &BTreeSet<&Give>| -> u32 {
            let highs: BTreeSet<u32> = gives.iter().filter_map(|g| if let Give::Low(a) = g { Some(a >> 8) } else { None }).collect();
            body.iter().map(|t| words_of(t)).sum::<u32>() + 1 + 3 * highs.len() as u32
        };
        let n = dear.len();
        dear.extend(routines.iter().filter(|(b, (saves, gives))| *saves <= cost(b, gives)).map(|(b, _)| b.to_vec()));
        if dear.len() == n {
            break chosen;
        }
    };
    // (without a routine that is given an address this is the program with pointers only)
    if chosen.is_empty() || low && !chosen.iter().any(|s| matches!(s.give, Give::Low(_))) {
        return None;
    }
    // The entries of each routine: the high bytes of the addresses it is given, or none.
    let mut routines: BTreeMap<&[String], (usize, BTreeSet<u32>)> = BTreeMap::new();
    for s in &chosen {
        let n = routines.len();
        let e = routines.entry(&s.body).or_insert((n, BTreeSet::new()));
        if let Give::Low(a) = s.give {
            e.1.insert(a >> 8);
        }
    }
    let bank = if ram.core == Core::Pic18 { ", c" } else { "" };
    let mut out: Vec<Item> = Vec::with_capacity(items.len());
    let mut i = 0;
    let mut sites = chosen.iter().peekable();
    // The code ends where the tables begin (a table of interrupt vectors has a fixed place in front of it).
    let code = items.iter().rposition(|it| matches!(it, Item::Org(_))).unwrap_or(0);
    let tables = items
        .iter()
        .enumerate()
        .position(|(i, it)| i > code && matches!(it, Item::Data(_)))
        .map(|d| (0..d).rev().take_while(|&k| nothing(&items[k]) || matches!(items[k], Item::Label(_))).last().unwrap_or(d));
    let rows = |out: &mut Vec<Item>| {
        for (body, (n, highs)) in &routines {
            let ins = |out: &mut Vec<Item>, t: &str| out.push(Item::Ins(t.into()));
            for (k, h) in highs.iter().enumerate() {
                out.push(Item::Label(format!("{LABEL}{n}_{h}")));
                ins(out, &format!("movwf FSR0L{bank}"));
                ins(out, &format!("movlw 0x{h:02X}"));
                if k + 1 < highs.len() {
                    out.push(Item::Br(Cc::Always, format!("{LABEL}{n}")));
                }
            }
            out.push(Item::Label(format!("{LABEL}{n}")));
            if !highs.is_empty() {
                ins(out, &format!("movwf FSR0H{bank}"));
            }
            body.iter().for_each(|t| ins(out, t));
            ins(out, "return");
        }
    };
    while i < items.len() {
        if tables == Some(i) {
            rows(&mut out);
        }
        let Some(s) = sites.next_if(|s| s.from == i) else {
            out.push(items[i].clone());
            i += 1;
            continue;
        };
        out.extend(items[s.from..s.to].iter().filter(|it| matches!(it, Item::Ins(t) if split(t).0 == "movlb")).cloned());
        let (n, _) = routines[s.body.as_slice()];
        match &s.give {
            Give::Pointers(from, to) => {
                out.push(Item::Ins(format!("lfsr 0, {from}").into()));
                out.push(Item::Ins(format!("lfsr 1, {to}").into()));
                out.extend((0..s.times).map(|_| Item::Call(format!("{LABEL}{n}"))));
            }
            Give::Low(a) => {
                out.push(Item::Ins(format!("movlw 0x{:02X}", a & 0xFF).into()));
                out.push(Item::Call(format!("{LABEL}{n}_{}", a >> 8)));
            }
        }
        // the lines the rest of the row came from, for what follows
        out.extend(items[s.from..s.to].iter().filter(|it| matches!(it, Item::Comment(t) if t.starts_with("#line "))).cloned());
        i = s.to;
    }
    if tables.is_none() {
        rows(&mut out);
    }
    Some(out)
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
                Some(("keep", on)) => Item::Keep(on == "on"),
                _ => Item::Ins(t.into()),
            })
            .collect()
    }

    /// The bytes of `movff` from one name to another, or of a load and another instruction.
    fn copy(from: &str, to: &str, n: usize) -> String {
        (0..n).map(|k| format!("movff {from}+{k}, {to}+{k}")).collect::<Vec<_>>().join(" / ")
    }

    fn op(m: &str, from: &str, to: &str, more: &str) -> String {
        (0..4).map(|k| format!("movf {from}+{k}, w / {m} {to}+{k}{more}")).collect::<Vec<_>>().join(" / ")
    }

    /// `v0` to `v9` lie at 0x20, 0x28 ..., `far` at 0x120, `__A0` at 0x70.
    fn address(o: &str) -> Option<u32> {
        let (name, off) = o.split_once('+').map_or((o, 0), |(n, k)| (n, k.parse().unwrap()));
        let at = match name {
            "__A0" => 0x70,
            "far" => 0x120,
            n => 0x20 + 8 * n.strip_prefix('v')?.parse::<u32>().ok()?,
        };
        Some(at + off)
    }

    fn rows(text: &str, core: Core) -> Vec<String> {
        let ram = Ram { core, addr: &address, copy: "movff", outside: false };
        share_rows(&items(text), &ram)
            .iter()
            .map(|p| {
                let line = |it: &Item| match it {
                    Item::Label(l) => format!("{l}:"),
                    Item::Call(f) => format!("call {f}"),
                    Item::Ins(t) => t.to_string(),
                    Item::Br(_, l) => format!("bra {l}"),
                    _ => "-".into(),
                };
                p.iter().map(line).collect::<Vec<_>>().join(" / ")
            })
            .collect()
    }

    #[test]
    fn copies_become_calls_with_the_addresses_in_the_pointers() {
        let text = [copy("v0", "v1", 4), copy("v2", "v3", 4), copy("v4", "v5", 8), "lfsr 0, v1 / lfsr 1, v2 / reset".into()].join(" / ");
        let got = rows(&text, Core::Pic18);
        assert_eq!(got.len(), 1);
        assert_eq!(
            got[0],
            format!(
                "lfsr 0, v0+0 / lfsr 1, v1+0 / call __ROW0 / lfsr 0, v2+0 / lfsr 1, v3+0 / call __ROW0 / lfsr 0, v4+0 / lfsr 1, v5+0 / call __ROW0 / call __ROW0 / \
                 lfsr 0, v1 / lfsr 1, v2 / reset / __ROW0: / {}return",
                "movff POSTINC0, POSTINC1 / ".repeat(4)
            )
        );
        // too few of them to pay for the routine
        assert!(rows(&[copy("v0", "v1", 4), "lfsr 0, v1 / lfsr 1, v2 / reset".into()].join(" / "), Core::Pic18).is_empty());
    }

    #[test]
    fn a_pointer_in_use_is_left_alone() {
        let copies =
            |then: &str| [copy("v0", "v1", 4), copy("v2", "v3", 4), copy("v4", "v5", 4), copy("v6", "v7", 4), then.into()].join(" / ");
        let calls = |t: &str| rows(t, Core::Pic18).first().map_or(0, |p| p.matches("call __ROW").count());
        assert_eq!(calls(&copies("lfsr 0, v1 / lfsr 1, v2 / reset")), 4);
        // read after them, also behind a jump, a skip, a call, or where a routine comes back
        assert_eq!(calls(&copies("movf INDF0, w / lfsr 0, v1 / lfsr 1, v2 / reset")), 0);
        assert_eq!(calls(&copies("btfsc x, 0 / movf POSTINC1, w / lfsr 0, v1 / lfsr 1, v2 / reset")), 0);
        assert_eq!(calls(&copies("call F / lfsr 0, v1 / lfsr 1, v2 / reset / F: / movf PLUSW0, w / return")), 0);
        assert_eq!(calls(&["call F / movf INDF1, w / reset / F:".into(), copies("return")].join(" / ")), 0);
        assert_eq!(calls(&["call F / lfsr 0, v1 / lfsr 1, v2 / reset / F:".into(), copies("return")].join(" / ")), 4);
        // a handler has them wanted at its end
        assert_eq!(calls(&["lfsr 0, v1 / lfsr 1, v2 / reset / __ISR_H:".into(), copies("retfie")].join(" / ")), 0);
        // one half loaded is not enough
        assert_eq!(calls(&copies("movff v1, FSR0L / movf INDF0, w / lfsr 0, v1 / lfsr 1, v2 / reset")), 0);
        assert_eq!(calls(&copies("movff v1, FSR0L / movff v2, FSR0H / movf INDF0, w / lfsr 1, v2 / reset")), 4);
    }

    #[test]
    fn a_value_in_w_is_kept() {
        let copies =
            |then: &str| (0..8).map(|k| copy(&format!("v{k}"), "__A0", 4)).chain([then.to_string()]).collect::<Vec<_>>().join(" / ");
        let low = |t: &str| rows(t, Core::Pic18).last().is_some_and(|p| p.contains("movlw 0x20 / call __ROW0_0"));
        assert!(low(&copies("movlw 1 / lfsr 0, v1 / lfsr 1, v2 / reset")));
        assert!(!low(&copies("movwf v0 / lfsr 0, v1 / lfsr 1, v2 / reset")));
        assert!(!low(&copies("movf PLUSW1, w / lfsr 0, v1 / lfsr 1, v2 / reset")));
    }

    #[test]
    fn a_row_on_the_scratch_bytes_has_an_entry_for_each_page() {
        let text = [
            op("movwf", "v0", "__A0", ""),
            op("movwf", "v1", "__A0", ""),
            op("movwf", "v2", "__A0", ""),
            op("movwf", "far", "__A0", ""),
            "movlw 0 / movwf FSR0L / movwf FSR0H / reset".into(),
        ]
        .join(" / ");
        let got = rows(&text, Core::Pic16);
        assert_eq!(got.len(), 1);
        let body: String = (0..4).map(|k| format!("moviw FSR0++ / movwf __A0+{k} / ")).collect();
        assert_eq!(
            got[0],
            format!(
                "movlw 0x20 / call __ROW0_0 / movlw 0x28 / call __ROW0_0 / movlw 0x30 / call __ROW0_0 / movlw 0x20 / call __ROW0_1 / movlw 0 / movwf FSR0L / movwf FSR0H / reset / \
                 __ROW0_0: / movwf FSR0L / movlw 0x00 / bra __ROW0 / __ROW0_1: / movwf FSR0L / movlw 0x01 / __ROW0: / movwf FSR0H / {body}return"
            )
        );
    }

    #[test]
    fn carries_go_along_and_the_sides_must_match() {
        let add = |from: &str, to: &str| {
            let (a, more) = (op("addwfc", from, to, ", f"), ", f");
            a.replacen(&format!("addwfc {to}+0{more}"), &format!("addwf {to}+0{more}"), 1)
        };
        let end = "movlw 0 / movwf FSR0L / movwf FSR0H / reset";
        let got = rows(&[add("v0", "__A0"), add("v1", "__A0"), add("v2", "__A0"), end.into()].join(" / "), Core::Pic16);
        assert!(got[0].contains("moviw FSR0++ / addwf __A0+0, f / moviw FSR0++ / addwfc __A0+1, f"));
        // the first of these adds a carry in: another routine, and one place does not pay for it
        let got = rows(
            &[add("v0", "__A0"), add("v1", "__A0"), op("addwfc", "v2", "__A0", ", f"), add("v3", "__A0"), end.into()].join(" / "),
            Core::Pic16,
        );
        assert_eq!(got[0].matches("call __ROW0_0").count(), 3);
        // bytes that go down, or a side that does not move
        let down = (0..4).map(|k| format!("movf v0+{}, w / movwf __A0+{k}", 3 - k)).collect::<Vec<_>>().join(" / ");
        assert!(rows(&[down.clone(), down.clone(), down, end.into()].join(" / "), Core::Pic16).is_empty());
    }

    #[test]
    fn timed_code_and_skipped_instructions_stay() {
        let end = "lfsr 0, v1 / lfsr 1, v2 / reset";
        let some = [copy("v0", "v1", 4), copy("v2", "v3", 4), copy("v4", "v5", 4), copy("v6", "v7", 4)].join(" / ");
        assert!(rows(&format!("keep on / {some} / keep off / {end}"), Core::Pic18).is_empty());
        let skipped = [copy("v0", "v1", 4), copy("v2", "v3", 4), copy("v4", "v5", 4), copy("v6", "v7", 4)]
            .map(|c| format!("btfsc v9, 0 / {c}"))
            .join(" / ");
        // what a skip passes over is not the start of a row: three bytes are left of each
        assert!(rows(&format!("{skipped} / {end}"), Core::Pic18).iter().all(|p| p.contains("btfsc v9, 0 / movff v0+0, v1+0")));
    }
}
