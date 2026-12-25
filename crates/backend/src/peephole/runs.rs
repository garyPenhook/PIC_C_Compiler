//! Short runs in fewer words, on both 8-bit cores. As in `forms`, each does the same reads and writes of anything but compiler-placed
//! RAM, in the same order; where `WREG` or a flag is left different, nothing reads it.

use super::*;

/// The instructions from item `i` on, with the comments between them left out: the items' numbers. Stops at anything else.
fn run_at(items: &[Item], keep: &[bool], i: usize, n: usize) -> Option<Vec<usize>> {
    let mut out = Vec::with_capacity(n);
    let mut k = i;
    while out.len() < n {
        match items.get(k)? {
            Item::Comment(_) => {}
            Item::Ins(_) if !keep[k] => out.push(k),
            _ => return None,
        }
        k += 1;
    }
    Some(out)
}

fn text(items: &[Item], i: usize) -> &str {
    match &items[i] {
        Item::Ins(t) => t.trim(),
        _ => "",
    }
}

/// Puts `new` in place of the items `at` (in order; the rest of `at` goes).
fn replace(items: &mut Vec<Item>, at: &[usize], new: &[String]) {
    for (k, &i) in at.iter().enumerate().rev() {
        match new.get(k) {
            Some(t) => items[i] = Item::Ins(Ins::new(t.clone())),
            None => {
                items.remove(i);
            }
        }
    }
}

fn to_f(o: &[&str]) -> bool {
    o.get(1).is_some_and(|d| matches!(*d, "f" | "1"))
}

fn suffix(o: &[&str]) -> String {
    o.get(2).map(|a| format!(", {a}")).unwrap_or_default()
}

/// * `andlw A` / `andlw B` is `andlw A & B`, and `andlw 0xFF` goes where Z already tells about `WREG` or is not wanted.
/// * `movlw 1 << k` / `iorwf X, f` is `bsf X, k`, `movlw ~(1 << k)` / `andwf X, f` is `bcf X, k`, and on the PIC18 `movlw 1 << k` /
///   `xorwf X, f` is `btg X, k`: one read and one write of the whole byte, as before.
/// * `movlw 1` / `addwf X, f` / `movlw 0` / `addwfc Y, f` is an increment that carries into `Y`.
/// * PIC18: `movlw k` / `addwf FSR0L, f` / `movlw 0` / `addwfc FSR0H, f` / one access through `INDF0`, the last one FSR0 is wanted for,
///   is `movlw k` and that access through `PLUSW0`.
/// * PIC18: a product copied from PROD to `D` and then added to is added to in PROD, and stored once.
pub(super) fn pass_runs(items: &mut Vec<Item>, env: &Env) -> bool {
    let mut changed = false;
    // worked out again only after a change: it looks at the whole program
    let mut keep = protected(items);
    let mut i = 0;
    while i < items.len() {
        if matches!(&items[i], Item::Ins(t) if starts_run(t)) {
            let hit = masks(items, &keep, i)
                || one_bit(items, &keep, i)
                || step(items, &keep, i, env)
                || plus(items, &keep, i)
                || product(items, &keep, i, env);
            if hit {
                keep = protected(items);
                changed = true;
            }
        }
        i += 1;
    }
    changed
}

fn starts_run(t: &str) -> bool {
    let t = t.trim_start();
    t.starts_with("andlw") || t.starts_with("movlw") || t.starts_with("movff PRODL")
}

fn masks(items: &mut Vec<Item>, keep: &[bool], i: usize) -> bool {
    let lit = |i: usize| parse(text(items, i)).filter(|(m, o)| m == "andlw" && o.len() == 1).and_then(|(_, o)| parse_lit(o[0]));
    let Some(a) = lit(i).filter(|_| !keep[i]) else { return false };
    if a == 0xFF && (z_from_w(items, i) || dead_paths(items, i + 1, false, zflags())) {
        items.remove(i);
        return true;
    }
    let Some(at) = run_at(items, keep, i, 2) else { return false };
    let Some(b) = lit(at[1]) else { return false };
    replace(items, &at, &[format!("andlw 0x{:02X}", a & b)]);
    true
}

fn one_bit(items: &mut Vec<Item>, keep: &[bool], i: usize) -> bool {
    let Some(at) = run_at(items, keep, i, 2) else { return false };
    let new = {
        let (Some((ma, oa)), Some((mb, ob))) = (parse(text(items, at[0])), parse(text(items, at[1]))) else { return false };
        let Some(k) = oa.first().and_then(|k| parse_lit(k)) else { return false };
        if ma != "movlw"
            || ob.len() < 2
            || !to_f(&ob)
            || ob[0].to_ascii_uppercase().starts_with("PLUSW")
            || ob[0].eq_ignore_ascii_case("WREG")
            || ob[0].eq_ignore_ascii_case("STATUS")
        {
            return false;
        }
        let (op, bit) = match mb.as_str() {
            "iorwf" => ("bsf", k),
            "andwf" => ("bcf", !k),
            "xorwf" if !core16() => ("btg", k),
            _ => return false,
        };
        if bit.count_ones() != 1 {
            return false;
        }
        format!("{op} {}, {}{}", ob[0], bit.trailing_zeros(), suffix(&ob))
    };
    if !dead_paths(items, at[1] + 1, true, zflags()) {
        return false;
    }
    replace(items, &at, &[new]);
    true
}

/// The low and high operands of `movlw k` / `addwf L, f` / `movlw 0` / `addwfc H, f`, with `k` and what follows each name.
fn add_const(items: &[Item], at: &[usize]) -> Option<(u8, String, String, String, String)> {
    let p = |k: usize| parse(text(items, at[k]));
    let ((m0, o0), (m1, o1), (m2, o2), (m3, o3)) = (p(0)?, p(1)?, p(2)?, p(3)?);
    let k = parse_lit(o0.first()?)?;
    let ok = m0 == "movlw" && m1 == "addwf" && m2 == "movlw" && m3 == "addwfc" && parse_lit(o2.first()?)? == 0 && to_f(&o1) && to_f(&o3);
    let direct = |s: &str| !is_indirect(s) && !s.eq_ignore_ascii_case("WREG") && !s.to_ascii_uppercase().starts_with("PC");
    (ok && direct(o1[0]) && direct(o3[0])).then(|| (k, o1[0].to_string(), suffix(&o1), o3[0].to_string(), suffix(&o3)))
}

fn step(items: &mut Vec<Item>, keep: &[bool], i: usize, env: &Env) -> bool {
    let Some(at) = run_at(items, keep, i, 4) else { return false };
    let Some((1, l, sl, h, sh)) = add_const(items, &at) else { return false };
    // (a device register or a `volatile` byte is written whether there is a carry or not)
    let ours = |s: &str| env.is_plain(s) || s.starts_with("FSR");
    if !ours(&l) || !ours(&h) || !dead_paths(items, at[3] + 1, true, ALL) {
        return false;
    }
    let new = if core16() {
        vec![format!("incf {l}, f"), "btfsc STATUS, 2".to_string(), format!("incf {h}, f")]
    } else {
        vec![format!("infsnz {l}, f{sl}"), format!("incf {h}, f{sh}")]
    };
    replace(items, &at, &new);
    true
}

/// Whether FSR0 is loaded again before anything uses it, on every path from item `from`. A routine that is called sets its own.
fn fsr0_free(items: &[Item], from: usize) -> bool {
    let label_at = |target: &str| items.iter().position(|x| matches!(x, Item::Label(l) if l == target));
    let mut work = vec![from];
    let mut seen = HashSet::default();
    while let Some(mut k) = work.pop() {
        while seen.insert(k) {
            if seen.len() > 200 {
                return false;
            }
            match items.get(k) {
                Some(Item::Comment(_) | Item::Fence | Item::Label(_)) => {}
                Some(Item::Call(_)) => break,
                Some(Item::Br(cc, l)) => {
                    let Some(p) = label_at(l) else { return false };
                    work.push(p);
                    if *cc == Cc::Always {
                        break;
                    }
                }
                Some(Item::Ins(t)) => {
                    let low = t.trim().to_ascii_lowercase();
                    if low.starts_with("lfsr 0") || low == "return" {
                        break;
                    }
                    // the two halves are loaded together, low first
                    if low.starts_with("movff") && low.ends_with(", fsr0l") || low.starts_with("movwf fsr0l") {
                        break;
                    }
                    if ["plusw0", "indf0", "inc0", "dec0", "fsr"].iter().any(|n| low.contains(n))
                        || low.starts_with("retfie")
                        || is_skip(&*low)
                        || parse(t).is_none()
                    {
                        return false;
                    }
                }
                _ => return false,
            }
            k += 1;
        }
    }
    true
}

fn plus(items: &mut Vec<Item>, keep: &[bool], i: usize) -> bool {
    if core16() {
        return false;
    }
    let Some(at) = run_at(items, keep, i, 5) else { return false };
    let Some((k, l, _, h, _)) = add_const(items, &at) else { return false };
    // `PLUSW0` takes W as a signed offset
    if l != "FSR0L" || h != "FSR0H" || k > 127 {
        return false;
    }
    let new = {
        let Some((m, o)) = parse(text(items, at[4])) else { return false };
        match m.as_str() {
            "movff"
                if o.len() == 2
                    && o[1] == "INDF0"
                    && !o[0].starts_with("FSR0")
                    && !is_indirect(o[0])
                    && !o[0].eq_ignore_ascii_case("WREG") =>
            {
                format!("movff {}, PLUSW0", o[0])
            }
            "movff"
                if o.len() == 2
                    && o[0] == "INDF0"
                    && !o[1].starts_with("FSR0")
                    && !is_indirect(o[1])
                    && !o[1].eq_ignore_ascii_case("WREG") =>
            {
                format!("movff PLUSW0, {}", o[1])
            }
            "movf" if o[0] == "INDF0" && o.get(1).is_some_and(|d| matches!(*d, "w" | "0")) => format!("movf PLUSW0, w{}", suffix(&o)),
            _ => return false,
        }
    };
    let loads_w = new.starts_with("movf ");
    if !fsr0_free(items, at[4] + 1) || !dead_paths(items, at[4] + 1, !loads_w, if loads_w { C | OV } else { ALL }) {
        return false;
    }
    replace(items, &at, &[format!("movlw 0x{k:02X}"), new]);
    true
}

fn product(items: &mut Vec<Item>, keep: &[bool], i: usize, env: &Env) -> bool {
    if core16() {
        return false;
    }
    let Some(at) = run_at(items, keep, i, 6) else { return false };
    let new = {
        let p = |k: usize| parse(text(items, at[k]));
        let (Some((m0, o0)), Some((m1, o1)), Some((m2, o2)), Some((m3, o3)), Some((m4, o4)), Some((m5, o5))) =
            (p(0), p(1), p(2), p(3), p(4), p(5))
        else {
            return false;
        };
        let copies = m0 == "movff" && m1 == "movff" && o0[0] == "PRODL" && o1[0] == "PRODH";
        // the two bytes added: plain RAM other than the product's copy, or a constant
        let from = |m: &str, o: &[&str]| {
            (m == "movlw")
                || m == "movf"
                    && o.get(1).is_some_and(|d| matches!(*d, "w" | "0"))
                    && env.is_plain(o[0])
                    && !may_alias(env, o[0], o0[1])
                    && !may_alias(env, o[0], o1[1])
        };
        if !copies || !from(m2.as_str(), &o2) || !from(m4.as_str(), &o4) || m3 != "addwf" || m5 != "addwfc" || !to_f(&o3) || !to_f(&o5) {
            return false;
        }
        if !same_byte(env, o3[0], o0[1]) || !same_byte(env, o5[0], o1[1]) || !env.is_plain(o3[0]) || !env.is_plain(o5[0]) {
            return false;
        }
        let bare = |k: usize| text(items, at[k]).to_string();
        vec![
            bare(2),
            "addwf PRODL, w, c".to_string(),
            format!("movwf {}{}", o3[0], suffix(&o3)),
            bare(4),
            "addwfc PRODH, w, c".to_string(),
            format!("movwf {}{}", o5[0], suffix(&o5)),
        ]
    };
    if !dead_paths(items, at[5] + 1, true, 0) {
        return false;
    }
    replace(items, &at, &new);
    true
}

/// `bcc L` / `movlw A` / `bra M` / `L:` `movlw B` / `M:` is `movlw B`, the flag's skip and `movlw A`: `movlw` leaves the flags alone.
/// Once the rest has settled, as other passes look for the branches.
pub(super) fn pass_choice(items: &mut Vec<Item>) -> bool {
    let mut changed = false;
    let mut keep = protected(items);
    let mut i = 0;
    'next: while i < items.len() {
        let at = i;
        i += 1;
        let (skip, l) = match &items[at] {
            // the test that skips (over `movlw A`) when the branch would be taken
            Item::Br(cc, l) => {
                let t = match cc {
                    Cc::Z => "btfss STATUS, 2",
                    Cc::Nz => "btfsc STATUS, 2",
                    Cc::C => "btfss STATUS, 0",
                    Cc::Nc => "btfsc STATUS, 0",
                    _ => continue,
                };
                (if core16() { t.to_string() } else { format!("{t}, c") }, l.clone())
            }
            // the branch is taken when the test does not skip
            Item::SkipBr(t, l) => match parse(t.as_str()) {
                Some((m, o)) if m == "btfsc" && !o[0].eq_ignore_ascii_case("WREG") => (format!("btfss {}", o.join(", ")), l.clone()),
                Some((m, o)) if m == "btfss" && !o[0].eq_ignore_ascii_case("WREG") => (format!("btfsc {}", o.join(", ")), l.clone()),
                _ => continue,
            },
            _ => continue,
        };
        let mut parts = Vec::new();
        let mut k = at + 1;
        while parts.len() < 5 {
            match items.get(k) {
                Some(Item::Comment(_) | Item::Fence) => {}
                Some(_) if !keep[k] => parts.push(k),
                _ => continue 'next,
            }
            k += 1;
        }
        let lit = |k: usize| matches!(parse(text(items, k)), Some((m, _)) if m == "movlw");
        let (Item::Br(Cc::Always, end), Item::Label(l2), Item::Label(m2)) = (&items[parts[1]], &items[parts[2]], &items[parts[4]]) else {
            continue;
        };
        if keep[at] || !lit(parts[0]) || !lit(parts[3]) || *l2 != l || end != m2 || !local_label(l2) || label_referenced(items, &l, at) {
            continue;
        }
        let (a, b) = (items[parts[0]].clone(), items[parts[3]].clone());
        items.splice(at..=parts[3], [b, Item::Ins(Ins::new(skip)), a]);
        keep = protected(items);
        changed = true;
    }
    changed
}

/// Branches to one of several labels at the same place all name the last of them, so that `pass_tail_merge` sees that they go to the
/// same place (the ends of the arms of an `else if` chain).
pub(super) fn pass_one_label(items: &mut [Item]) -> bool {
    let mut last: HashMap<String, String> = HashMap::default();
    let mut group: Vec<String> = Vec::new();
    for it in items.iter() {
        match it {
            Item::Label(l) if local_label(l) => group.push(l.clone()),
            Item::Comment(_) | Item::Fence => {}
            _ => {
                if let Some(end) = group.pop() {
                    last.extend(group.drain(..).map(|l| (l, end.clone())));
                }
            }
        }
    }
    let mut changed = false;
    let mut inside = false;
    for it in items.iter_mut() {
        match it {
            Item::Keep(on) => inside = *on,
            Item::Br(_, t) | Item::SkipBr(_, t) if !inside => {
                if let Some(l) = last.get(t.as_str()) {
                    *t = l.clone();
                    changed = true;
                }
            }
            _ => {}
        }
    }
    changed
}

/// The enhanced mid-range form of [`pass_w_return`]: a routine that stores its one-byte result from `WREG` just before each `return`
/// still has it there, so the `movf F__RESULT, w` after a call goes (and any `movlb` between them stays for what follows). After
/// every pass that takes `WREG` to be dead at a `return`.
pub(super) fn pass_w_return16(items: &mut Vec<Item>, env: &Env) -> bool {
    let mut changed = false;
    let mut keep = protected(items);
    for (rt, sym) in &env.byte_results {
        let Some(r) = items.iter().position(|it| matches!(it, Item::Label(l) if l == rt)) else { continue };
        let end = (r + 1..items.len()).find(|&k| matches!(&items[k], Item::Label(l) if !local_label(l))).unwrap_or(items.len());
        let mut returns = Vec::new();
        let leaves = |k: usize| match &items[k] {
            Item::Raw(_) | Item::Data(_) | Item::Org(_) => true,
            Item::Br(_, l) | Item::SkipBr(_, l) => !local_label(l),
            Item::Ins(t) => {
                parse(t).is_some_and(|(m, _)| matches!(m.as_str(), "retfie" | "retlw" | "goto" | "reset" | "bra" | "brw" | "callw"))
                    || (t.trim() == "return" && keep[k])
            }
            _ => false,
        };
        let other = (r + 1..end).any(leaves);
        returns.extend((r + 1..end).filter(|&k| text(items, k) == "return"));
        // the routine ends in an exit of its own, not one that a skip can pass over
        let closed = match (r + 1..end).rev().find(|&k| !matches!(items[k], Item::Comment(_) | Item::Fence)) {
            Some(k) => matches!(&items[k], Item::Br(Cc::Always, _)) && !keep[k] || text(items, k) == "return",
            None => false,
        };
        if other || !closed || returns.is_empty() || crosses(items, r + 1..end) || !returns.iter().all(|&k| w_holds(items, k, sym)) {
            continue;
        }
        let z = returns.iter().all(|&k| z_from_w(items, k));
        let mut gone = Vec::new();
        for c in 0..items.len() {
            if !matches!(&items[c], Item::Call(l) if l == rt) || keep[c] {
                continue;
            }
            let mut d = c + 1;
            while matches!(items.get(d), Some(Item::Comment(_)))
                || matches!(items.get(d), Some(Item::Ins(t)) if t.trim_start().starts_with("movlb"))
            {
                d += 1;
            }
            if let Some(Item::Ins(t)) = items.get(d)
                && !keep[d]
                && let Some((m, o)) = parse(t)
                && m == "movf"
                && o[0] == sym
                && o.get(1).is_some_and(|w| matches!(*w, "w" | "0"))
                && (z || dead_paths(items, d + 1, false, Z))
            {
                gone.push(d);
            }
        }
        if gone.is_empty() {
            continue;
        }
        changed = true;
        for d in gone.into_iter().rev() {
            items.remove(d);
        }
        keep = protected(items);
    }
    changed
}

#[cfg(test)]
mod tests {
    use super::*;

    fn items(code: &[&str]) -> Vec<Item> {
        code.iter()
            .map(|t| match (t.strip_suffix(':'), t.split_once(' ')) {
                (Some(l), _) => Item::Label(l.to_string()),
                (_, Some(("bnz", l))) => Item::Br(Cc::Nz, l.to_string()),
                (_, Some(("bz", l))) => Item::Br(Cc::Z, l.to_string()),
                (_, Some(("jump", l))) => Item::Br(Cc::Always, l.to_string()),
                (_, Some(("call", l))) => Item::Call(l.to_string()),
                _ => Item::Ins(Ins::new(t.to_string())),
            })
            .collect()
    }

    fn texts(items: &[Item]) -> Vec<String> {
        items
            .iter()
            .map(|it| match it {
                Item::Ins(t) => t.to_string(),
                Item::Label(l) => format!("{l}:"),
                Item::Br(Cc::Nz, l) => format!("bnz {l}"),
                Item::Br(Cc::Z, l) => format!("bz {l}"),
                Item::Br(_, l) => format!("jump {l}"),
                Item::Call(l) => format!("call {l}"),
                _ => String::new(),
            })
            .collect()
    }

    fn with(mid_range: bool, code: &[&str], pass: &dyn Fn(&mut Vec<Item>, &Env) -> bool) -> Vec<String> {
        let mut plain = HashMap::default();
        for (name, at) in [("X", 0x10), ("Y", 0x12), ("T", 0x14), ("F__RESULT", 0x16)] {
            plain.insert(name.to_string(), (at, 2));
        }
        let env = Env {
            plain,
            access: (0x00, 0x60),
            access_sfr: (0x60, 0x100),
            keep_writes: false,
            reg_calls: vec![],
            byte_results: vec![("F".into(), "F__RESULT".into())],
            shared: Default::default(),
            zero_abs: false,
            speed: false,
            closed_entries: None,
            volatile: Default::default(),
            held: Default::default(),
            results: Default::default(),
        };
        let mut code = items(code);
        CORE16.with(|c| c.set(mid_range));
        pass(&mut code, &env);
        CORE16.with(|c| c.set(false));
        texts(&code)
    }

    fn run(mid_range: bool, code: &[&str]) -> Vec<String> {
        with(mid_range, code, &|i, e| pass_runs(i, e))
    }

    #[test]
    fn masks_are_joined_and_an_idle_one_goes() {
        assert_eq!(run(true, &["andlw 0x3C", "andlw 0x0F", "movwf X", "return"]), ["andlw 0x0C", "movwf X", "return"]);
        assert_eq!(run(true, &["movf X, w", "andlw 0xFF", "bz _L1", "movwf Y", "_L1:", "return"])[1], "bz _L1");
        // Z is wanted and does not tell about WREG
        assert_eq!(
            run(true, &["moviw 0[FSR0]", "movwf X", "incf Y, f", "andlw 0xFF", "bz _L1", "movwf Y", "_L1:", "return"])[3],
            "andlw 0xFF"
        );
    }

    #[test]
    fn one_bit_changes_are_bit_instructions() {
        let end = ["movlw 3", "movf Y, f, c", "return"];
        let one = |mid: bool, k: &str, op: &str| run(mid, &[&[k, op][..], &end[..]].concat())[0].clone();
        assert_eq!(one(false, "movlw 0x10", "iorwf X, f, c"), "bsf X, 4, c");
        assert_eq!(one(false, "movlw 0xFE", "andwf X, f, c"), "bcf X, 0, c");
        assert_eq!(one(false, "movlw 0x80", "xorwf X, f, c"), "btg X, 7, c");
        // the mid-range core has no toggle, and two bits are two bits
        assert_eq!(one(true, "movlw 0x80", "xorwf X, f"), "movlw 0x80");
        assert_eq!(one(false, "movlw 0x30", "iorwf X, f, c"), "movlw 0x30");
        // the zero flag, or WREG, is used
        assert_eq!(run(false, &["movlw 0x10", "iorwf X, f, c", "bz _L1", "clrf Y, c", "_L1:", "return"])[0], "movlw 0x10");
        assert_eq!(run(false, &["movlw 0x10", "iorwf X, f, c", "movwf Y, c", "return"])[0], "movlw 0x10");
    }

    #[test]
    fn a_step_carries_with_a_skip() {
        let code = ["movlw 0x01", "addwf X, f, c", "movlw 0x00", "addwfc X+1, f, c", "movlw 3", "addwf T, f, c", "return"];
        assert_eq!(run(false, &code), ["infsnz X, f, c", "incf X+1, f, c", "movlw 3", "addwf T, f, c", "return"]);
        let code = ["movlw 0x01", "addwf X, f", "movlw 0x00", "addwfc X+1, f", "movlw 3", "addwf T, f", "return"];
        assert_eq!(run(true, &code), ["incf X, f", "btfsc STATUS, 2", "incf X+1, f", "movlw 3", "addwf T, f", "return"]);
        // the carry goes on to a third byte; a register would be written only at times
        let more = ["movlw 0x01", "addwf X, f", "movlw 0x00", "addwfc X+1, f", "addwfc Y, f", "movlw 3", "addwf T, f", "return"];
        assert_eq!(run(true, &more), more);
        let port = ["movlw 0x01", "addwf X, f, c", "movlw 0x00", "addwfc LATB, f, c", "movlw 3", "addwf T, f, c", "return"];
        assert_eq!(run(false, &port), port);
    }

    #[test]
    fn a_member_is_reached_by_plusw() {
        let code = |k: &'static str| {
            ["movff X, FSR0L", "movff X+1, FSR0H", k, "addwf FSR0L, f, c", "movlw 0x00", "addwfc FSR0H, f, c", "movff Y, INDF0"]
        };
        let end = ["movlw 3", "addwf T, f, c", "return"];
        assert_eq!(
            run(false, &[&code("movlw 0x03")[..], &end[..]].concat())[2..],
            ["movlw 0x03", "movff Y, PLUSW0", "movlw 3", "addwf T, f, c", "return"]
        );
        // out of the reach of a signed byte
        assert_eq!(run(false, &[&code("movlw 0x80")[..], &end[..]].concat()).len(), 10);
        // FSR0 is used again, here or where a branch goes
        assert_eq!(run(false, &[&code("movlw 0x03")[..], &["movf INDF0, w, c", "movlw 3", "addwf T, f, c", "return"]].concat()).len(), 11);
        assert_eq!(
            run(false, &[&["_L1:"], &code("movlw 0x03")[2..], &["movlw 3", "addwf T, f, c", "bnz _L1", "return"]].concat()).len(),
            10
        );
    }

    #[test]
    fn a_product_is_added_to_in_prod() {
        let code = [
            "movff PRODL, X",
            "movff PRODH, X+1",
            "movf Y, w, c",
            "addwf X, f, c",
            "movlw 0x00",
            "addwfc X+1, f, c",
            "movlw 3",
            "addwf T, f, c",
            "return",
        ];
        assert_eq!(
            run(false, &code),
            [
                "movf Y, w, c",
                "addwf PRODL, w, c",
                "movwf X, c",
                "movlw 0x00",
                "addwfc PRODH, w, c",
                "movwf X+1, c",
                "movlw 3",
                "addwf T, f, c",
                "return"
            ]
        );
        // what is added is the product itself
        let own = [
            "movff PRODL, X",
            "movff PRODH, X+1",
            "movf X+1, w, c",
            "addwf X, f, c",
            "movlw 0x00",
            "addwfc X+1, f, c",
            "movlw 3",
            "addwf T, f, c",
            "return",
        ];
        assert_eq!(run(false, &own), own);
    }

    #[test]
    fn a_choice_of_two_constants_is_a_skip() {
        let choice = |i: &mut Vec<Item>, _: &Env| pass_choice(i);
        let code = ["movf X, f", "bnz _L1", "movlw 1", "jump _L2", "_L1:", "movlw 0", "_L2:", "movwf Y"];
        assert_eq!(with(true, &code, &choice), ["movf X, f", "movlw 0", "btfsc STATUS, 2", "movlw 1", "_L2:", "movwf Y"]);
        let code = ["movf X, f, c", "bz _L1", "movlw 1", "jump _L2", "_L1:", "movlw 0", "_L2:", "movwf Y, c"];
        assert_eq!(with(false, &code, &choice)[1..4], ["movlw 0", "btfss STATUS, 2, c", "movlw 1"]);
        // the second arm is entered from elsewhere too
        let code = ["bz _L1", "movf X, f", "bnz _L1", "movlw 1", "jump _L2", "_L1:", "movlw 0", "_L2:", "movwf Y"];
        assert_eq!(with(true, &code, &choice), code);
    }

    #[test]
    fn a_result_is_taken_from_wreg_on_the_mid_range_core() {
        let last = |i: &mut Vec<Item>, e: &Env| pass_w_return16(i, e);
        let caller = ["M:", "call F", "movlb 1", "movf F__RESULT, w", "movwf Y", "return"];
        let good = ["F:", "movf X, w", "movwf F__RESULT", "return"];
        assert_eq!(with(true, &[&caller[..], &good[..]].concat(), &last)[1..4], ["call F", "movlb 1", "movwf Y"]);
        // WREG is something else at one of the returns, or the routine goes on into the next
        for bad in
            [&["F:", "movf X, w", "movwf F__RESULT", "movlw 3", "return"][..], &["F:", "movf X, w", "movwf F__RESULT", "G:", "return"]]
        {
            assert_eq!(with(true, &[&caller[..], bad].concat(), &last)[3], "movf F__RESULT, w", "{bad:?}");
        }
        // the load's Z is read, and the routine's last flags are of something else
        let tests = ["M:", "call F", "movf F__RESULT, w", "bz _L1", "movwf Y", "_L1:", "return"];
        let flags = ["F:", "movf X, w", "movwf F__RESULT", "incf Y, f", "return"];
        assert_eq!(with(true, &[&tests[..], &flags[..]].concat(), &last)[2], "movf F__RESULT, w");
    }

    #[test]
    fn a_bank_select_after_sleep_stays() {
        let bank = |i: &mut Vec<Item>, _: &Env| pass_redundant_movlb_flow(i);
        // the loop comes back with bank 2 selected
        let code = ["M:", "movlb 1", "_L1:", "movlb 1", "clrf X, b", "sleep", "movlb 2", "clrf Y, b", "jump _L1"];
        assert_eq!(with(false, &code, &bank), code);
    }
}
