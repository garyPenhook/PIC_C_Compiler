//! The assembly item list and its final form: branch relaxation and pic-as text.
//!
//! The code generator produces `Item`s with symbolic jump targets. Short forms (`bra`, `rcall`,
//! one-word conditional branches) are used wherever the target is in range; out-of-range ones
//! become `goto`/`call` (and an inverted skip for conditional branches). The sizes are exact, so
//! the relaxation reaches the smallest consistent assignment.

use crate::fxhash::HashMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cc {
    Always,
    Z,
    Nz,
    C,
    Nc,
    N,
    Nn,
    Ov,
    Nov,
}

impl Cc {
    pub fn invert(self) -> Cc {
        match self {
            Cc::Z => Cc::Nz,
            Cc::Nz => Cc::Z,
            Cc::C => Cc::Nc,
            Cc::Nc => Cc::C,
            Cc::N => Cc::Nn,
            Cc::Nn => Cc::N,
            Cc::Ov => Cc::Nov,
            Cc::Nov => Cc::Ov,
            Cc::Always => Cc::Always,
        }
    }
    fn mnemonic(self) -> &'static str {
        match self {
            Cc::Always => "bra",
            Cc::Z => "bz",
            Cc::Nz => "bnz",
            Cc::C => "bc",
            Cc::Nc => "bnc",
            Cc::N => "bn",
            Cc::Nn => "bnn",
            Cc::Ov => "bov",
            Cc::Nov => "bnov",
        }
    }
}

/// The text of an instruction (or of an `Asm` line), with where its mnemonic and operands lie in it, worked out once
/// when it is made: the peephole passes split every instruction many times over (see [`crate::peephole::Split`]).
/// The text cannot be changed in place, so the two always agree; a changed instruction is a new `Ins`. Reads as a
/// `str`.
#[derive(Clone)]
pub struct Ins {
    text: String,
    split: crate::peephole::Split,
}

impl Ins {
    pub fn new(text: String) -> Ins {
        let split = crate::peephole::Split::of(&text);
        Ins { text, split }
    }
    pub fn as_str(&self) -> &str {
        &self.text
    }
    pub fn into_string(self) -> String {
        self.text
    }
    pub(crate) fn split_info(&self) -> &crate::peephole::Split {
        &self.split
    }
}

impl From<String> for Ins {
    fn from(text: String) -> Ins {
        Ins::new(text)
    }
}

impl From<&str> for Ins {
    fn from(text: &str) -> Ins {
        Ins::new(text.to_string())
    }
}

impl From<&String> for Ins {
    fn from(text: &String) -> Ins {
        Ins::new(text.clone())
    }
}

impl From<Ins> for String {
    fn from(i: Ins) -> String {
        i.text
    }
}

impl std::ops::Deref for Ins {
    type Target = str;
    fn deref(&self) -> &str {
        &self.text
    }
}

impl AsRef<str> for Ins {
    fn as_ref(&self) -> &str {
        &self.text
    }
}

impl std::borrow::Borrow<str> for Ins {
    fn borrow(&self) -> &str {
        &self.text
    }
}

impl PartialEq for Ins {
    fn eq(&self, o: &Ins) -> bool {
        self.text == o.text
    }
}

impl Eq for Ins {}

impl std::hash::Hash for Ins {
    fn hash<H: std::hash::Hasher>(&self, h: &mut H) {
        self.text.hash(h)
    }
}

impl PartialEq<str> for Ins {
    fn eq(&self, o: &str) -> bool {
        self.text == o
    }
}

impl PartialEq<&str> for Ins {
    fn eq(&self, o: &&str) -> bool {
        self.text == *o
    }
}

impl PartialEq<String> for Ins {
    fn eq(&self, o: &String) -> bool {
        self.text == *o
    }
}

impl std::fmt::Debug for Ins {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        std::fmt::Debug::fmt(&self.text, f)
    }
}

impl std::fmt::Display for Ins {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // As a `String` formats: width, fill and precision apply.
        f.pad(&self.text)
    }
}

#[derive(Clone, Debug)]
pub enum Item {
    Label(String),
    /// One instruction, fully written (`movwf X, c`).
    Ins(Ins),
    /// A branch to a label: `bra`/`bcc`, or the long form when out of range.
    Br(Cc, String),
    /// `rcall` or `call`.
    Call(String),
    /// Enhanced mid-range: a skip instruction (`btfsc f,b`, `decfsz f,f` ...) and a branch to the label taken when
    /// the instruction does not skip. Written as one item because the branch can be one word (`bra`) or several.
    SkipBr(String, String),
    /// Lines from an `Asm` block, passed through.
    Raw(Ins),
    Comment(String),
    /// End of a statement: no value is carried in `WREG` or the scratch registers past it. Emits
    /// nothing; the peephole pass reads it.
    Fence,
    /// `Keep(true)` starts, and `Keep(false)` ends, code whose exact instructions matter (cycle
    /// counted delays): the peephole pass leaves it untouched. Emits nothing.
    Keep(bool),
    /// Constant bytes in program memory (an even number of them).
    Data(Vec<u8>),
    /// Continue at this word address (the interrupt vectors sit at fixed places). It must not be
    /// behind the current position.
    Org(u32),
    /// PIC18 only: `Fit(true)` starts and `Fit(false)` ends a run of items that must lie inside one 256-byte block of
    /// program memory; `nop`s are put at the start when the run would cross a block end. A computed jump
    /// (`addwf PCL`) adds to the low byte of the program counter only, so the instruction that reads PCL and the
    /// table it jumps into must share a block. Whatever lies between the markers counts, with the size it has at
    /// assembly time.
    Fit(bool),
}

/// Words in a 256-byte block of PIC18 program memory.
pub(crate) const FIT_BLOCK: u32 = 128;

/// Words an instruction occupies, from its mnemonic.
pub fn words_of(text: &str) -> u32 {
    let t = text.trim();
    let m = t.split(|c: char| c.is_whitespace()).next().unwrap_or("").to_ascii_lowercase();
    match m.as_str() {
        "goto" | "call" | "movff" | "lfsr" | "movsf" | "movss" => 2,
        "movffl" | "movsfl" => 3,
        "" => 0,
        // Byte data in a raw block: two bytes to a word (a lone byte is padded).
        "db" => (t[2..].split(',').count() as u32).div_ceil(2),
        // what a line holds after its label
        _ if m.ends_with(':') => words_of(&t[m.len()..]),
        _ if m.starts_with(';') || m.starts_with('#') => 0,
        // directives that only name symbols
        "global" | "extrn" | "signat" => 0,
        // Other directives and data defined in raw blocks; counted as one word each when unknown.
        _ => 1,
    }
}

pub struct Assembled {
    pub lines: Vec<String>,
    /// Word address (from the start of the code) of every label.
    pub labels: HashMap<String, u32>,
    pub words: u32,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Form {
    Short,
    /// A conditional branch out of reach of `bcc` but within reach of `bra`: the inverted test skips a `bra` (two words).
    Medium,
    Long,
}

fn size_of(it: &Item, f: Form) -> u32 {
    match it {
        Item::Label(_) | Item::Comment(_) | Item::Fence | Item::Keep(_) => 0,
        Item::Ins(t) => words_of(t),
        Item::Raw(t) => words_of(t),
        Item::Br(Cc::Always, _) => {
            if f == Form::Short {
                1
            } else {
                2
            }
        }
        Item::Br(_, _) => match f {
            Form::Short => 1,
            Form::Medium => 2,
            Form::Long => 3,
        },
        Item::Call(_) => {
            if f == Form::Short {
                1
            } else {
                2
            }
        }
        Item::SkipBr(..) => unreachable!("SkipBr is for the enhanced mid-range core"),
        Item::Data(b) => b.len().div_ceil(2) as u32,
        Item::Org(_) | Item::Fit(_) => 0,
    }
}

/// Resolves branch forms and produces the text. `start` is the word address of the first item.
pub fn assemble(items: &[Item], start: u32) -> Assembled {
    let mut forms = vec![Form::Short; items.len()];
    // `nop`s each `Fit` puts in front of its items. They only grow, so the layout settles.
    let mut pads = vec![0u32; items.len()];
    let mut labels: HashMap<String, u32> = HashMap::default();
    loop {
        labels.clear();
        let mut pc = start;
        let mut at = vec![0u32; items.len()];
        let mut pad_grew = false;
        for (i, it) in items.iter().enumerate() {
            if let Item::Org(w) = it {
                assert!(pc <= *w, "code runs past the fixed address 0x{:04X}", w * 2);
                pc = *w;
            }
            if let Item::Fit(true) = it {
                let stop = items[i + 1..].iter().position(|x| matches!(x, Item::Fit(false))).map_or(items.len(), |k| i + 1 + k);
                let span: u32 = (i + 1..stop).map(|k| size_of(&items[k], forms[k])).sum();
                assert!(span <= FIT_BLOCK, "a computed jump table of {span} words does not fit a 256-byte block");
                let mut p = pads[i];
                while (pc + p) % FIT_BLOCK + span > FIT_BLOCK {
                    p += 1;
                }
                if p != pads[i] {
                    pads[i] = p;
                    pad_grew = true;
                }
                pc += p;
            }
            at[i] = pc;
            match it {
                Item::Label(l) => {
                    labels.insert(l.clone(), pc);
                }
                // A label written in an `Asm` block (benchmark markers, entry points).
                Item::Raw(t) if t.trim().ends_with(':') && !t.trim().contains(' ') => {
                    labels.insert(t.trim().trim_end_matches(':').to_string(), pc);
                }
                _ => {}
            }
            pc += size_of(it, forms[i]);
        }
        let mut changed = pad_grew;
        for (i, it) in items.iter().enumerate() {
            if forms[i] == Form::Long {
                continue;
            }
            // `reach` is how far the one-word instruction can go; `from` the address it sits at. A conditional
            // branch gets a middle form (inverted skip over a `bra`) before the three-word one with a `goto`.
            let (target, reach, from, next) = match it {
                Item::Br(Cc::Always, t) | Item::Call(t) => (t, 1023i64, at[i], Form::Long),
                Item::Br(_, t) if forms[i] == Form::Short => (t, 127i64, at[i], Form::Medium),
                Item::Br(_, t) => (t, 1023i64, at[i] + 1, Form::Long),
                _ => continue,
            };
            // Targets outside the generated code (device symbols) are assumed far away.
            let ok = labels.get(target).is_some_and(|&t| {
                let d = t as i64 - (from as i64 + 1);
                (-reach - 1..=reach).contains(&d)
            });
            if !ok {
                forms[i] = next;
                changed = true;
            }
        }
        if !changed {
            let words = pc - start;
            let mut lines = Vec::new();
            let mut skip_n = 0;
            // pic-as counts source lines after a `#line`, so each instruction repeats the current one.
            let mut cur: Option<&str> = None;
            for (i, it) in items.iter().enumerate() {
                match it {
                    Item::Label(l) => lines.push(format!("{l}:")),
                    Item::Ins(t) | Item::Raw(t) => {
                        lines.extend(cur.map(str::to_string));
                        lines.push(format!("    {t}"));
                    }
                    Item::Comment(t) if t.starts_with("#line ") => cur = Some(t),
                    Item::Comment(t) => lines.push(format!("    ; {t}")),
                    Item::Fence | Item::Keep(_) => {}
                    Item::Org(w) => lines.push(format!("    ORG 0x{:04X}", w * 2)),
                    Item::Fit(_) => {
                        if pads[i] > 0 {
                            lines.extend(cur.map(str::to_string));
                        }
                        for _ in 0..pads[i] {
                            lines.push("    nop".to_string());
                        }
                    }
                    Item::Data(b) => {
                        lines.extend(cur.map(str::to_string));
                        let text: Vec<String> = b.iter().map(|x| format!("0x{x:02X}")).collect();
                        lines.push(format!("    db {}", text.join(", ")));
                    }
                    Item::Br(cc, t) => match (forms[i], cc) {
                        (Form::Short, _) => {
                            lines.extend(cur.map(str::to_string));
                            lines.push(format!("    {} {t}", cc.mnemonic()));
                        }
                        (Form::Long, Cc::Always) => {
                            lines.extend(cur.map(str::to_string));
                            lines.push(format!("    goto {t}"));
                        }
                        (form, cc) => {
                            skip_n += 1;
                            let l = format!("__skip{skip_n}");
                            lines.extend(cur.map(str::to_string));
                            lines.push(format!("    {} {l}", cc.invert().mnemonic()));
                            lines.extend(cur.map(str::to_string));
                            lines.push(format!("    {} {t}", if form == Form::Medium { "bra" } else { "goto" }));
                            lines.push(format!("{l}:"));
                        }
                    },
                    Item::Call(t) => {
                        lines.extend(cur.map(str::to_string));
                        lines.push(format!("    {} {t}", if forms[i] == Form::Short { "rcall" } else { "call" }));
                    }
                    Item::SkipBr(..) => unreachable!("SkipBr is for the enhanced mid-range core"),
                }
            }
            return Assembled { lines, labels, words };
        }
    }
}

// ---- enhanced mid-range (PIC16F1xxxx) -----------------------------------------------------------------

/// Words an instruction of the enhanced mid-range core occupies, from its mnemonic. `fcall` and `ljmp` are the
/// assembler's two-word forms (`movlp` plus `call`/`goto`).
pub fn words_of16(text: &str) -> u32 {
    let t = text.trim();
    let m = t.split(|c: char| c.is_whitespace()).next().unwrap_or("").to_ascii_lowercase();
    match m.as_str() {
        "fcall" | "ljmp" => 2,
        "" => 0,
        "db" | "dw" => t[2..].split(',').count() as u32,
        _ if m.ends_with(':') => words_of16(&t[m.len()..]),
        _ if m.starts_with(';') || m.starts_with('#') => 0,
        "global" | "extrn" | "signat" => 0,
        _ => 1,
    }
}

/// STATUS bit tested for a condition, and whether the condition is "bit set".
fn flag16(cc: Cc) -> (u8, bool) {
    match cc {
        Cc::Z => (2, true),
        Cc::Nz => (2, false),
        Cc::C => (0, true),
        Cc::Nc => (0, false),
        _ => panic!("the enhanced mid-range core has no {cc:?} condition"),
    }
}

fn size16(it: &Item, long: bool, multipage: bool) -> u32 {
    match it {
        Item::Label(_) | Item::Comment(_) | Item::Fence | Item::Keep(_) | Item::Org(_) | Item::Fit(_) => 0,
        Item::Ins(t) | Item::Raw(t) => words_of16(t),
        Item::Br(Cc::Always, _) => match (long, multipage) {
            (false, _) | (true, false) => 1,
            (true, true) => 2,
        },
        Item::Br(_, _) => match (long, multipage) {
            (false, _) | (true, false) => 2,
            (true, true) => 4,
        },
        Item::SkipBr(..) => match (long, multipage) {
            (false, _) | (true, false) => 2,
            (true, true) => 5,
        },
        Item::Call(_) => {
            if multipage {
                2
            } else {
                1
            }
        }
        Item::Data(b) => b.len() as u32,
    }
}

/// Whether the compact, unpaged layout keeps all executable items and symbolic transfer targets
/// in the reset page. Tables can follow it in higher pages. The caller must separately prove
/// that typed source and raw instructions cannot change or observe PCLATH (including aliases,
/// pointers and macros). Raw directives with unknown size must also be excluded by the caller.
pub(crate) fn code_in_first_page16(items: &[Item], start: u32, assembled: &Assembled) -> bool {
    if start != 0 {
        return false;
    }
    let mut pc = start;
    for it in items {
        match it {
            Item::Org(at) => {
                pc = *at;
                continue;
            }
            Item::Data(bytes) => {
                pc += bytes.len() as u32;
                continue;
            }
            Item::Label(_) | Item::Comment(_) | Item::Fence | Item::Keep(_) | Item::Fit(_) => continue,
            _ => {}
        }
        let n = size16(it, false, false);
        if n == 0 {
            continue;
        }
        if pc + n > 2048 {
            return false;
        }
        let target = match it {
            Item::Call(t) | Item::Br(_, t) | Item::SkipBr(_, t) => Some(t.as_str()),
            Item::Ins(t) | Item::Raw(t) => {
                let text = t.split(';').next().unwrap_or("").trim();
                let mut words = text.split_whitespace();
                let op = words.next().unwrap_or("").to_ascii_lowercase();
                if matches!(op.as_str(), "callw" | "movlp" | "fcall" | "ljmp")
                    || text
                        .split(|c: char| !c.is_ascii_alphanumeric() && c != '_')
                        .any(|w| w.eq_ignore_ascii_case("PCL") || w.eq_ignore_ascii_case("PCLATH") || w.eq_ignore_ascii_case("PCLATH_SHAD"))
                {
                    return false;
                }
                if matches!(op.as_str(), "call" | "goto" | "bra") { words.next() } else { None }
            }
            _ => None,
        };
        if target.is_some_and(|t| assembled.labels.get(t).is_none_or(|&a| a >= 2048)) {
            return false;
        }
        pc += n;
    }
    // This proof is for the unpaged layout, where short and long branches have equal size.
    pc - start == assembled.words
}

/// Like `assemble` for the enhanced mid-range core. `bra` reaches -256..255 words; farther jumps are `goto`, with
/// `movlp` first when the program spans more than one 2K-word page (`multipage`), because `call` and `goto` carry
/// only 11 address bits and take the rest from PCLATH. A conditional branch is a flag test that skips a `bra`.
/// Constant tables are one `retlw` per byte, so they can be read through an FSR (low 8 bits of the word) or called.
mod page16;

pub fn assemble16(items: &[Item], start: u32, multipage: bool) -> Assembled {
    assemble16_inner(items, start, multipage, false)
}

pub(crate) fn assemble16_tracked(items: &[Item], start: u32) -> Assembled {
    let baseline = assemble16_inner(items, start, true, false);
    let trial = assemble16_inner(items, start, true, true);
    if trial.words <= baseline.words { trial } else { baseline }
}

fn assemble16_inner(items: &[Item], start: u32, multipage: bool, tracking: bool) -> Assembled {
    let mut pages = vec![multipage; items.len()];
    let mut rounds = 0;
    let mut long = vec![false; items.len()];
    let mut labels: HashMap<String, u32> = HashMap::default();
    loop {
        rounds += 1;
        if tracking && rounds > 256 {
            return assemble16_inner(items, start, multipage, false);
        }
        labels.clear();
        let mut pc = start;
        let mut at = vec![0u32; items.len()];
        for (i, it) in items.iter().enumerate() {
            if let Item::Org(w) = it {
                assert!(pc <= *w, "code runs past the fixed address 0x{:04X}", w);
                pc = *w;
            }
            at[i] = pc;
            match it {
                Item::Label(l) => {
                    labels.insert(l.clone(), pc);
                }
                Item::Raw(t) if t.trim().ends_with(':') && !t.trim().contains(' ') => {
                    labels.insert(t.trim().trim_end_matches(':').to_string(), pc);
                }
                _ => {}
            }
            pc += size16(it, long[i], pages[i]);
        }
        let mut changed = false;
        for (i, it) in items.iter().enumerate() {
            if long[i] {
                continue;
            }
            let (target, from) = match it {
                Item::Br(Cc::Always, t) => (t, at[i]),
                Item::Br(_, t) | Item::SkipBr(_, t) => (t, at[i] + 1),
                _ => continue,
            };
            let ok = labels.get(target).is_some_and(|&t| (-256..=255).contains(&(t as i64 - (from as i64 + 1))));
            if !ok {
                long[i] = true;
                changed = true;
            }
        }
        if changed {
            continue;
        }
        if tracking {
            // a far branch after a skip would be two words, of which the skip passes over one
            if (0..items.len()).any(|i| long[i] && matches!(&items[i], Item::Br(Cc::Always, _)) && page16::after_skip(items, i)) {
                return assemble16_inner(items, start, multipage, false);
            }
            let mut next = page16::selections(items, &long, &labels);
            // Leaving out a selection moves the code, which can put a routine on another page and make the selection needed
            // again, for ever. After some rounds one that is made is kept (it selects the page the call needs, so it is
            // never wrong): the layout then only grows, and settles.
            if rounds > 16 {
                next.iter_mut().zip(&pages).for_each(|(n, p)| *n |= *p);
            }
            if next != pages {
                pages = next;
                continue;
            }
        }
        let words = pc - start;
        let mut lines = Vec::new();
        let mut cur: Option<&str> = None;
        let mut skip_n = 0;
        let hi = |t: &str| labels.get(t).map_or(0, |a| (a >> 8) & 0x7F);
        for (i, it) in items.iter().enumerate() {
            match it {
                Item::Label(l) => lines.push(format!("{l}:")),
                Item::Ins(t) | Item::Raw(t) => {
                    lines.extend(cur.map(str::to_string));
                    lines.push(format!("    {t}"));
                }
                Item::Comment(t) if t.starts_with("#line ") => cur = Some(t),
                Item::Comment(t) => lines.push(format!("    ; {t}")),
                Item::Fence | Item::Keep(_) | Item::Fit(_) => {}
                Item::Org(w) => lines.push(format!("    ORG 0x{w:04X}")),
                Item::Data(b) => {
                    lines.extend(cur.map(str::to_string));
                    for x in b {
                        lines.push(format!("    retlw 0x{x:02X}"));
                    }
                }
                Item::Br(Cc::Always, t) => {
                    lines.extend(cur.map(str::to_string));
                    match (long[i], pages[i]) {
                        (false, _) => lines.push(format!("    bra {t}")),
                        (true, false) => lines.push(format!("    goto {t}")),
                        (true, true) => {
                            lines.push(format!("    movlp 0x{:02X}", hi(t)));
                            lines.push(format!("    goto {t}"));
                        }
                    }
                }
                Item::Br(cc, t) => {
                    lines.extend(cur.map(str::to_string));
                    let (bit, set) = flag16(*cc);
                    // Skip the jump when the condition is false.
                    let skip_false = if set { "btfsc" } else { "btfss" };
                    match (long[i], pages[i]) {
                        (false, _) => {
                            lines.push(format!("    {skip_false} STATUS, {bit}"));
                            lines.push(format!("    bra {t}"));
                        }
                        (true, false) => {
                            lines.push(format!("    {skip_false} STATUS, {bit}"));
                            lines.push(format!("    goto {t}"));
                        }
                        (true, true) => {
                            skip_n += 1;
                            let l = format!("__skip{skip_n}");
                            let skip_true = if set { "btfss" } else { "btfsc" };
                            lines.push(format!("    {skip_true} STATUS, {bit}"));
                            lines.push(format!("    bra {l}"));
                            lines.push(format!("    movlp 0x{:02X}", hi(t)));
                            lines.push(format!("    goto {t}"));
                            lines.push(format!("{l}:"));
                        }
                    }
                }
                Item::SkipBr(ins, t) => {
                    lines.extend(cur.map(str::to_string));
                    lines.push(format!("    {ins}"));
                    match (long[i], pages[i]) {
                        (false, _) => lines.push(format!("    bra {t}")),
                        (true, false) => lines.push(format!("    goto {t}")),
                        (true, true) => {
                            skip_n += 1;
                            let (go, over) = (format!("__skipg{skip_n}"), format!("__skipo{skip_n}"));
                            lines.push(format!("    bra {go}"));
                            lines.push(format!("    bra {over}"));
                            lines.push(format!("{go}:"));
                            lines.push(format!("    movlp 0x{:02X}", hi(t)));
                            lines.push(format!("    goto {t}"));
                            lines.push(format!("{over}:"));
                        }
                    }
                }
                Item::Call(t) => {
                    lines.extend(cur.map(str::to_string));
                    if pages[i] {
                        lines.push(format!("    movlp 0x{:02X}", hi(t)));
                    }
                    lines.push(format!("    call {t}"));
                }
            }
        }
        return Assembled { lines, labels, words };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pic16_data_in_later_pages_does_not_make_executable_code_multipage() {
        let items = vec![
            Item::Call("FUNC".into()),
            Item::Br(Cc::Always, "HALT".into()),
            Item::Label("FUNC".into()),
            Item::Ins("return".into()),
            Item::Label("HALT".into()),
            Item::Br(Cc::Always, "HALT".into()),
            Item::Label("TABLE".into()),
            Item::Data(vec![42; 3000]),
        ];
        let a = assemble16(&items, 0, false);
        assert!(a.words > 2048 && code_in_first_page16(&items, 0, &a));
        assert_eq!(a.words, 3004);
        let mut after = items.clone();
        after.push(Item::Ins("return".into()));
        assert!(!code_in_first_page16(&after, 0, &assemble16(&after, 0, false)));
    }
    #[test]
    fn pic16_code_page_boundary_and_table_calls_are_checked_at_actual_addresses() {
        let mut items = vec![Item::Ins("nop".into()); 2047];
        items.push(Item::Ins("return".into()));
        items.push(Item::Data(vec![0; 64]));
        assert!(code_in_first_page16(&items, 0, &assemble16(&items, 0, false)));
        items.insert(0, Item::Ins("nop".into()));
        assert!(!code_in_first_page16(&items, 0, &assemble16(&items, 0, false)));
        let table_call = vec![Item::Call("TABLE".into()), Item::Org(2048), Item::Label("TABLE".into()), Item::Data(vec![1])];
        assert!(!code_in_first_page16(&table_call, 0, &assemble16(&table_call, 0, false)));
        let unknown = vec![Item::Call("EXTERNAL".into())];
        assert!(!code_in_first_page16(&unknown, 0, &assemble16(&unknown, 0, false)));
    }
    #[test]
    fn pic16_unpaged_proof_includes_raw_labels_and_relative_branch_relaxation() {
        let mut items = vec![Item::Br(Cc::Z, "FAR".into()), Item::Raw("call FAR".into())];
        items.extend((0..300).map(|_| Item::Ins("nop".into())));
        items.push(Item::Raw("FAR:".into()));
        items.push(Item::Raw("return".into()));
        items.push(Item::Data(vec![0; 3000]));
        let a = assemble16(&items, 0, false);
        assert!(a.lines.iter().any(|l| l.contains("goto FAR")));
        assert!(code_in_first_page16(&items, 0, &a));
        assert!(!code_in_first_page16(&items, 1, &a));
        for unsafe_ins in ["movlp 0", "callw", "movwf PCL", "movf PCLATH,w"] {
            let items = vec![Item::Ins(unsafe_ins.into()), Item::Data(vec![0; 3000])];
            assert!(!code_in_first_page16(&items, 0, &assemble16(&items, 0, false)));
        }
    }

    fn branch_over(n: usize, back: bool) -> Vec<String> {
        let mut items = Vec::new();
        let nops = (0..n).map(|_| Item::Ins("nop".into()));
        if back {
            items.push(Item::Label("far".into()));
            items.extend(nops);
            items.push(Item::Br(Cc::Z, "far".into()));
        } else {
            items.push(Item::Br(Cc::Z, "far".into()));
            items.extend(nops);
            items.push(Item::Label("far".into()));
        }
        assemble(&items, 0).lines.into_iter().filter(|l| !l.contains("nop")).map(|l| l.trim().to_string()).collect()
    }

    #[test]
    fn a_conditional_branch_has_three_sizes() {
        // Within 127 words: one word.
        assert_eq!(branch_over(100, false), ["bz far", "far:"]);
        // Past `bcc`, within `bra`: the inverted test skips a `bra` (two words, not three).
        assert_eq!(branch_over(200, false), ["bnz __skip1", "bra far", "__skip1:", "far:"]);
        assert_eq!(branch_over(200, true), ["far:", "bnz __skip1", "bra far", "__skip1:"]);
        assert_eq!(branch_over(100, true), ["far:", "bz far"]);
        // Past `bra`: the inverted test skips a `goto`.
        assert_eq!(branch_over(1100, false), ["bnz __skip1", "goto far", "__skip1:", "far:"]);
    }

    #[test]
    fn the_middle_form_costs_two_words() {
        let mut items = vec![Item::Br(Cc::Z, "far".into())];
        items.extend((0..200).map(|_| Item::Ins("nop".into())));
        items.push(Item::Label("far".into()));
        assert_eq!(assemble(&items, 0).words, 202);
    }

    /// `before` words of code, then a jump table run of `span` words between `Fit` markers (with a label at its start).
    fn fitted(before: usize, span: usize, far: bool) -> Assembled {
        let mut items: Vec<Item> = (0..before).map(|_| Item::Ins("nop".into())).collect();
        items.push(Item::Fit(true));
        items.push(Item::Label("tbl".into()));
        // A branch whose size depends on the layout lies inside the run.
        items.push(Item::Br(Cc::Nc, "away".into()));
        items.extend((0..span - 1).map(|_| Item::Ins("nop".into())));
        items.push(Item::Fit(false));
        if far {
            items.extend((0..300).map(|_| Item::Ins("nop".into())));
        }
        items.push(Item::Label("away".into()));
        assemble(&items, 0)
    }

    #[test]
    fn a_fitted_run_stays_inside_one_256_byte_block() {
        // Fits where it is: no padding.
        let a = fitted(10, 20, false);
        assert_eq!(a.labels["tbl"], 10);
        // 125 words in, 6 words long: it would end 3 words into the next block, so it starts at the next one.
        let a = fitted(125, 6, false);
        assert_eq!(a.labels["tbl"], 128);
        assert_eq!(a.lines.iter().filter(|l| l.trim() == "nop").count(), 125 + 3 + 5);
        // Ends exactly on the block end: no padding.
        let a = fitted(122, 6, false);
        assert_eq!(a.labels["tbl"], 122);
    }

    #[test]
    fn a_branch_inside_a_fitted_run_may_grow_and_the_padding_follows() {
        // With `away` near, the one-word `bnc` makes the run six words and it ends on the block end where it is. With
        // `away` past `bcc` range the branch is two words, the run is seven and no longer fits there.
        assert_eq!(fitted(122, 6, false).labels["tbl"], 122);
        let a = fitted(122, 6, true);
        assert_eq!(a.labels["tbl"], 128);
    }

    #[test]
    fn the_bra_of_the_middle_form_is_measured_from_its_own_address() {
        // The `bra` sits one word after the item, so a target exactly 1023 words past the `bra` still fits and one
        // more does not.
        let words = |n: usize| {
            let mut items = vec![Item::Br(Cc::Z, "far".into())];
            items.extend((0..n).map(|_| Item::Ins("nop".into())));
            items.push(Item::Label("far".into()));
            let a = assemble(&items, 0);
            (a.words, a.lines.iter().any(|l| l.contains("goto")))
        };
        // bra at word 1; its target is word 2 + n; the offset (target - (bra + 1)) is n.
        assert_eq!(words(1023), (1025, false));
        assert_eq!(words(1024), (1027, true));
    }
}
