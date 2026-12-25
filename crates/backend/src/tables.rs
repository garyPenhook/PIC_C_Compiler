//! Shorter ways to point TBLPTR at a constant table (PIC18), decided on the finished instructions, when addresses are known.
//!
//! * An image below 64 KB in which nothing sets `TBLPTRU` to anything but zero clears it once, at start-up, and not at each table read.
//! * `T[i]` of a table of at most 256 bytes adds the index to the low byte of the address and the carry to `TBLPTRH`. A table
//!   that lies in one 256-byte page has no carry (an index past the end of the table has no meaning in C), so the two instructions
//!   go; `in_page` then puts a table that would cross a page at the start of the next one.

use crate::asm::{Ins, Item, assemble};
use crate::peephole::w_overwritten;

fn text(it: Option<&Item>) -> Option<&str> {
    match it {
        Some(Item::Ins(t)) => Some(t.trim()),
        _ => None,
    }
}

/// `clrf TBLPTRU` at start-up only, when every other use of the register is a clear, or the save and restore of a handler (which go
/// too). `items` is the whole program, below 64 KB, with no other module linked to it. Every address must be that of a named table:
/// `tblrd*+` at 0xFFFF steps to 0x10000, and only a constant placed there with `__at`, or a pointer, can be at 0xFFFF.
pub fn clear_upper_once(items: Vec<Item>) -> Vec<Item> {
    const CLEAR: &str = "clrf TBLPTRU, c";
    let saves = |t: &str| t.starts_with("movff") && t.contains("TBLPTRU") && t.contains("__ISV");
    let mut clears = 0;
    for (i, it) in items.iter().enumerate() {
        match it {
            Item::Ins(t) if t.to_ascii_uppercase().contains("TBLPTRU") => {
                let t = t.trim();
                if t == CLEAR {
                    // an instruction that a skip passes over has to stay one
                    if i > 0 && text(items.get(i - 1)).is_some_and(skips) {
                        return items;
                    }
                    clears += 1;
                } else if !saves(t) {
                    return items;
                }
            }
            Item::Ins(t) if sets_high(t) => {
                let from = items[..i].iter().rev().filter_map(|it| text(Some(it))).take(3).any(|t| t.starts_with("movlw high("));
                if !(from || t.contains("__ISV")) {
                    return items;
                }
            }
            // an `asm` line may reach the register by its address, or step it
            Item::Raw(t) if !t.lines().all(harmless) => return items,
            _ => {}
        }
    }
    let Some(at) = items.iter().position(|it| matches!(it, Item::Label(l) if l == "__reset")) else { return items };
    if clears < 2 {
        return items;
    }
    let mut out = Vec::with_capacity(items.len());
    for (i, it) in items.into_iter().enumerate() {
        match &it {
            Item::Ins(t) if t.trim() == CLEAR || saves(t.trim()) => continue,
            _ => out.push(it),
        }
        if i == at {
            out.push(Item::Ins(Ins::new(CLEAR.into())));
        }
    }
    out
}

/// Whether `t` writes `TBLPTRH`, other than by the carry of an index.
fn sets_high(t: &str) -> bool {
    let t = t.trim().to_ascii_uppercase();
    t.contains("TBLPTRH") && !t.starts_with("ADDWFC TBLPTRH") && !t.starts_with("MOVFF TBLPTRH")
}

/// An `asm` line that does nothing to the table pointer.
fn harmless(l: &str) -> bool {
    let l = l.split(';').next().unwrap_or("").trim();
    l.is_empty() || ["nop", "clrwdt", "sleep", "reset"].iter().any(|k| l.eq_ignore_ascii_case(k))
}

fn skips(t: &str) -> bool {
    let m = t.split_whitespace().next().unwrap_or("").to_ascii_lowercase();
    matches!(m.as_str(), "btfsc" | "btfss" | "decfsz" | "incfsz" | "dcfsnz" | "infsnz" | "tstfsz" | "cpfseq" | "cpfsgt" | "cpfslt")
}

/// The number of bytes stored at `label`, a run of data right after it.
fn data_len(items: &[Item], label: &str) -> Option<usize> {
    let at = items.iter().position(|it| matches!(it, Item::Label(l) if l == label))?;
    let n = items[at + 1..].iter().map_while(|it| if let Item::Data(b) = it { Some(b.len()) } else { None }).sum();
    (n > 0).then_some(n)
}

/// `items` without the carry into `TBLPTRH` of each index into a table of at most 256 bytes, and the tables that must then lie
/// in one page. `None` when there is no such index. The caller must finish with `in_page`.
pub fn drop_index_carry(items: &[Item]) -> Option<(Vec<Item>, Vec<String>)> {
    let mut need: Vec<String> = Vec::new();
    let mut gone = vec![false; items.len()];
    for i in 0..items.len() {
        let Some(sym) = text(items.get(i)).and_then(|t| t.strip_prefix("movlw high(")).and_then(|t| t.strip_suffix(')')) else { continue };
        if text(items.get(i + 1)) != Some("movwf TBLPTRH, c")
            || text(items.get(i + 2)) != Some("movlw 0")
            || text(items.get(i + 3)) != Some("addwfc TBLPTRH, f, c")
        {
            continue;
        }
        // The upper byte takes no carry either, and the zero left in W is not used.
        let next = text(items.get(i + 4));
        if !next.is_some_and(|t| t == "clrf TBLPTRU, c" || t == "tblrd*+") || !w_overwritten(&items[i + 4..]) {
            continue;
        }
        let (label, off) = sym.split_once('+').unwrap_or((sym, "0"));
        let Some(len) = data_len(items, label) else { continue };
        // (an offset before the table is a large number here)
        if len > 256 || off.parse::<usize>().ok().is_none_or(|o| o >= len) {
            continue;
        }
        gone[i + 2] = true;
        gone[i + 3] = true;
        if !need.iter().any(|n| n == label) {
            need.push(label.to_string());
        }
    }
    if need.is_empty() {
        return None;
    }
    Some((items.iter().zip(&gone).filter(|(_, g)| !**g).map(|(it, _)| it.clone()).collect(), need))
}

/// [`drop_index_carry`] for the enhanced mid-range core, where an address counts words and a table has a word for each byte:
/// `movlw H` / `btfsc STATUS, 0` / `movlw H + 1` is `movlw H` when the table lies in one 256-word page.
pub fn drop_index_carry16(items: &[Item]) -> Option<(Vec<Item>, Vec<String>)> {
    let mut need: Vec<String> = Vec::new();
    let mut gone = vec![false; items.len()];
    for i in 0..items.len() {
        let bare = |t: &str| t.chars().filter(|c| !matches!(c, '(' | ')' | ' ')).collect::<String>();
        let Some(low) = text(items.get(i)).map(bare).and_then(|t| t.strip_prefix("addlwlow").map(str::to_string)) else { continue };
        let is = |k: usize, want: &str| text(items.get(i + k)).is_some_and(|t| bare(t) == want);
        if !is(1, "movwfFSR0L")
            || !is(2, &format!("movlwhigh{low}|0x80"))
            || !is(3, "btfscSTATUS,0")
            || !is(4, &format!("movlwhigh{low}+1|0x80"))
            || !is(5, "movwfFSR0H")
        {
            continue;
        }
        let (label, off) = low.split_once('+').unwrap_or((&low, "0"));
        let Some(len) = data_len(items, label) else { continue };
        if len > 256 || off.parse::<usize>().ok().is_none_or(|o| o >= len) {
            continue;
        }
        gone[i + 3] = true;
        gone[i + 4] = true;
        if !need.iter().any(|n| n == label) {
            need.push(label.to_string());
        }
    }
    if need.is_empty() {
        return None;
    }
    Some((items.iter().zip(&gone).filter(|(_, g)| !**g).map(|(it, _)| it.clone()).collect(), need))
}

/// [`in_page`] for the enhanced mid-range core; `labels` gives the word addresses of an image as it is really built (with its paging).
pub fn in_page16(
    mut items: Vec<Item>,
    need: &[String],
    labels: &dyn Fn(&[Item]) -> crate::fxhash::HashMap<String, u32>,
) -> Option<Vec<Item>> {
    for _ in 0..=need.len() {
        let at = labels(&items);
        let mut crossing: Option<(usize, usize)> = None;
        for l in need {
            let start = *at.get(l)? as usize;
            if (start & 0xFF) + data_len(&items, l)? > 256 && crossing.is_none_or(|(s, _)| start < s) {
                crossing = Some((start, items.iter().position(|it| matches!(it, Item::Label(n) if n == l))?));
            }
        }
        let Some((start, k)) = crossing else { return Some(items) };
        items.insert(k, Item::Data(vec![0; 256 - (start & 0xFF)]));
    }
    None
}

/// `items` with zeros in front of each table of `need` that would cross a 256-byte page. `None` if that does not settle.
pub fn in_page(mut items: Vec<Item>, need: &[String]) -> Option<Vec<Item>> {
    // a pad moves only what comes after it, so the lowest table that crosses is put right first
    for _ in 0..=need.len() {
        let labels = assemble(&items, 0).labels;
        let mut crossing: Option<(usize, usize)> = None;
        for l in need {
            let start = *labels.get(l)? as usize * 2;
            if (start & 0xFF) + data_len(&items, l)? > 256 && crossing.is_none_or(|(s, _)| start < s) {
                crossing = Some((start, items.iter().position(|it| matches!(it, Item::Label(n) if n == l))?));
            }
        }
        let Some((start, at)) = crossing else { return Some(items) };
        items.insert(at, Item::Data(vec![0; 256 - (start & 0xFF)]));
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ins(t: &str) -> Item {
        Item::Ins(Ins::new(t.into()))
    }
    fn seek(sym: &str) -> Vec<Item> {
        [
            format!("addlw low({sym})"),
            "movwf TBLPTRL, c".into(),
            format!("movlw high({sym})"),
            "movwf TBLPTRH, c".into(),
            "movlw 0".into(),
            "addwfc TBLPTRH, f, c".into(),
            "clrf TBLPTRU, c".into(),
            "tblrd*+".into(),
            "movf TABLAT, w, c".into(),
        ]
        .iter()
        .map(|t| ins(t))
        .collect()
    }
    fn count(v: &[Item], what: &str) -> usize {
        v.iter().filter(|it| text(Some(it)).is_some_and(|t| t.contains(what))).count()
    }

    #[test]
    fn an_index_has_no_carry_when_the_table_is_moved_into_one_page() {
        let mut v = vec![Item::Label("__reset".into())];
        v.extend(seek("T"));
        v.extend((0..110).map(|_| ins("nop")));
        v.push(ins("return"));
        v.extend([Item::Label("T".into()), Item::Data(vec![7; 100])]);
        let (alt, need) = drop_index_carry(&v).expect("one index");
        assert_eq!((count(&alt, "addwfc"), need.clone()), (0, vec!["T".to_string()]));
        let done = in_page(alt, &need).expect("settles");
        let at = assemble(&done, 0).labels["T"] * 2;
        assert!((at & 0xFF) + 100 <= 256, "{at:#x}");
    }

    #[test]
    fn an_offset_outside_the_table_or_a_large_table_keeps_the_carry() {
        for (sym, len) in [("T+4294967295", 10), ("T+10", 10), ("T", 258)] {
            let mut v = seek(sym);
            v.extend([Item::Label("T".into()), Item::Data(vec![0; len])]);
            assert!(drop_index_carry(&v).is_none(), "{sym} {len}");
        }
    }

    #[test]
    fn the_upper_byte_is_cleared_once_unless_something_else_sets_it() {
        let mut v = vec![Item::Label("__reset".into())];
        v.extend(seek("T"));
        v.extend(seek("T"));
        v.push(ins("movff TBLPTRU, __ISV0+2"));
        v.push(ins("movff __ISV0+1, TBLPTRH"));
        v.push(Item::Raw("nop".into()));
        assert_eq!(count(&clear_upper_once(v.clone()), "TBLPTRU"), 1);
        for other in [
            ins("movwf TBLPTRU, c"),
            ins("movff C_x, TBLPTRU"),
            Item::Raw("movwf TBLPTRU, c".into()),
            Item::Raw("movwf 0xF8, c".into()),
            Item::Raw("tblrd*+".into()),
            ins("movff C_p+1, TBLPTRH"),
        ] {
            let mut w = v.clone();
            w.push(other);
            assert_eq!(count(&clear_upper_once(w), "clrf TBLPTRU"), 2);
        }
    }
}
