//! PIC18: a byte kept in a temporary only until it is copied to where it is wanted is stored there at once.

use super::*;

/// What must not be touched between a store moved up and the place it was at: the special registers whose use sees the new
/// value of `x`.
fn group(x: &str) -> Option<&'static [&'static str]> {
    match x {
        "FSR0L" | "FSR0H" => Some(&["FSR0", "INDF0", "POSTINC0", "POSTDEC0", "PREINC0", "PLUSW0"]),
        "FSR1L" | "FSR1H" => Some(&["FSR1", "INDF1", "POSTINC1", "POSTDEC1", "PREINC1", "PLUSW1"]),
        "TBLPTRL" | "TBLPTRH" | "TBLPTRU" => Some(&["TBLPTR"]),
        _ => None,
    }
}

/// `movwf T` (or `movff S, T`), then further on `movff T, X`, with nothing else naming `T`: the first writes `X`, and the second goes.
/// `X` is half of a pointer register or a variable no interrupt handler sees; nothing between the two uses it, and nothing
/// but straight code is between them.
pub(super) fn pass_store_through(items: &mut Vec<Item>, env: &Env) -> bool {
    let mut named: HashMap<String, u32> = HashMap::default();
    for it in items.iter() {
        let ops = match it {
            Item::Ins(t) => parse(t),
            Item::SkipBr(t, _) => parse(t),
            _ => continue,
        };
        let Some((_, o)) = ops else { return false };
        o.iter().for_each(|x| *named.entry(x.to_string()).or_default() += 1);
    }
    let taken = addr_taken(items, env);
    let keep = protected(items);
    let mut gone = vec![false; items.len()];
    for j in 0..items.len() {
        let Item::Ins(t) = &items[j] else { continue };
        if keep[j] {
            continue;
        }
        let Some((m, o)) = parse(t) else { continue };
        if m != "movff" || o.len() != 2 {
            continue;
        }
        let (from, to) = (o[0].to_string(), o[1].to_string());
        let Some((base, _)) = split_off(&from) else { continue };
        if !base.contains("__T")
            || !env.is_plain(&from)
            || scratch(&from).is_some()
            || taken.contains(base)
            || env.shared.contains(base)
            || named.get(&from) != Some(&2)
        {
            continue;
        }
        let regs = group(&to);
        let variable = regs.is_none()
            && env.is_access(&to)
            && scratch(&to).is_none()
            && split_off(&to).is_some_and(|(b, _)| !env.shared.contains(b) && !taken.contains(b));
        if regs.is_none() && !variable {
            continue;
        }
        let mut k = j;
        let at = loop {
            if k == 0 {
                break None;
            }
            k -= 1;
            let u = match &items[k] {
                // (the end of a statement: `T` is no scratch register, and `X` takes its place)
                Item::Comment(_) | Item::Fence => continue,
                Item::Ins(_) if gone[k] => continue,
                Item::Ins(u) if !keep[k] => u,
                _ => break None,
            };
            let Some((m, o)) = parse(u) else { break None };
            let store = match (m.as_str(), o.len()) {
                ("movwf", 1..=2) if o[0] == from => Some(format!("movwf {to}, c")),
                ("movff", 2) if o[1] == from => Some(format!("movff {}, {to}", o[0])),
                _ => None,
            };
            if store.is_some() {
                // a skipped store is not one that always happens
                break store.map(|s| (k, s));
            }
            let clash = match regs {
                // a table read moves the pointer
                Some(r) => {
                    o.iter().any(|x| r.iter().any(|p| x.to_ascii_uppercase().starts_with(p)))
                        || m == "lfsr"
                        || r[0] == "TBLPTR" && m.starts_with("tbl")
                }
                None => o.iter().any(|x| env.is_plain(x) && same_byte(env, x, &to)),
            };
            if clash || is_skip(u) || effect(u).is_none() {
                break None;
            }
        };
        let Some((k, store)) = at else { continue };
        items[k] = Item::Ins(Ins::new(store));
        gone[j] = true;
    }
    let changed = gone.iter().any(|&g| g);
    if changed {
        let mut k = 0;
        items.retain(|_| {
            k += 1;
            !gone[k - 1]
        });
    }
    changed
}

#[cfg(test)]
mod tests {
    use super::*;

    fn env() -> Env {
        let mut plain = HashMap::default();
        for (i, n) in ["C_f__T1", "x", "far", "seen"].into_iter().enumerate() {
            plain.insert(n.to_string(), (if n == "far" { 0x120 } else { 0x10 + 2 * i as u32 }, 2));
        }
        Env {
            plain,
            access: (0x00, 0x60),
            access_sfr: (0x60, 0x100),
            keep_writes: false,
            reg_calls: vec![],
            byte_results: vec![],
            shared: ["seen".to_string()].into_iter().collect(),
            zero_abs: false,
            speed: false,
            closed_entries: None,
            volatile: Default::default(),
            held: Default::default(),
            results: Default::default(),
        }
    }

    fn run(code: &[&str]) -> Vec<String> {
        let mut items: Vec<Item> = code
            .iter()
            .map(|t| if let Some(l) = t.strip_suffix(':') { Item::Label(l.into()) } else { Item::Ins(Ins::new(t.to_string())) })
            .collect();
        pass_store_through(&mut items, &env());
        items
            .iter()
            .map(|i| match i {
                Item::Ins(t) => t.trim().to_string(),
                Item::Label(l) => format!("{l}:"),
                _ => String::new(),
            })
            .collect()
    }

    #[test]
    fn a_pointer_read_from_a_table_goes_straight_into_fsr0() {
        let r = run(&[
            "movf TABLAT, w, c",
            "movwf C_f__T1, c",
            "tblrd*+",
            "movff TABLAT, C_f__T1+1",
            "movff C_f__T1, FSR0L",
            "movff C_f__T1+1, FSR0H",
            "movf INDF0, w, c",
        ]);
        assert_eq!(r, ["movf TABLAT, w, c", "movwf FSR0L, c", "tblrd*+", "movff TABLAT, FSR0H", "movf INDF0, w, c"]);
    }

    #[test]
    fn a_store_stays_where_its_target_is_used_in_between() {
        for code in [
            // the register is in use, by name or through the pointer
            &["movwf C_f__T1, c", "movf INDF0, w, c", "movff C_f__T1, FSR0L"][..],
            &["movwf C_f__T1, c", "lfsr 0, 0x100", "movff C_f__T1, FSR0L"],
            &["movwf C_f__T1, c", "tblrd*+", "movff C_f__T1, TBLPTRL"],
            &["movwf C_f__T1, c", "movf x, w, c", "movff C_f__T1, x"],
            // the store may be skipped, or reached another way
            &["btfss x, 0, c", "movwf C_f__T1, c", "movff C_f__T1, FSR0L"],
            &["movwf C_f__T1, c", "L:", "movff C_f__T1, FSR0L"],
            // read again, seen by an interrupt handler, out of reach of the access bit
            &["movwf C_f__T1, c", "movff C_f__T1, FSR0L", "movf C_f__T1, w, c"],
            &["movwf C_f__T1, c", "movff C_f__T1, seen"],
            // reached through a pointer
            &["lfsr 0, x", "movwf C_f__T1, c", "movf INDF0, w, c", "movff C_f__T1, x"],
            &["movwf C_f__T1, c", "movff C_f__T1, far"],
        ] {
            assert_eq!(run(code), code);
        }
    }

    #[test]
    fn a_variable_is_stored_at_once() {
        assert_eq!(run(&["movwf C_f__T1, c", "movf far, w, b", "movff C_f__T1, x"]), ["movwf x, c", "movf far, w, b"]);
    }
}
