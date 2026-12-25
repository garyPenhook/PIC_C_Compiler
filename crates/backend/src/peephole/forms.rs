//! Shorter forms of short runs, common in code that drives registers: each does the same reads and writes in the same order and
//! leaves the same `WREG`, Z and N (or they are shown to be dead).

use super::*;

fn is_w(d: Option<&&str>) -> bool {
    d.is_some_and(|d| matches!(*d, "w" | "0"))
}

fn is_f(d: Option<&&str>) -> bool {
    d.is_some_and(|d| matches!(*d, "f" | "1"))
}

/// * `movf X, w` / `xorlw 0xFF` is `comf X, w`.
/// * `movlw 0xFF` / `andwf X, w` is `movf X, w`.
/// * `movf X, w` / `op WREG, w` is `op X, w` for an `op` of one operand (Z and N of the `movf` dead); on the enhanced mid-range core
///   `addwf WREG, w` is `lslf`.
/// * `clrf X` / `movf Y, w` / `iorwf X, f` is `movf Y, w` / `movwf X`: the low byte of two joined bytes
///   (enhanced mid-range only: on the PIC18 it hides the pair from the passes that make a `movff`, and saved nothing).
/// * `movlw J` / `xorwf X, w` / a branch / `movlw K` / `xorwf X, w`: the second pair is `xorlw J ^ K` (the cases of a `switch`).
pub(super) fn pass_forms(items: &mut Vec<Item>, env: &Env) -> bool {
    let keep = protected(items);
    let real: Vec<usize> = (0..items.len()).filter(|&i| !matches!(items[i], Item::Comment(_))).collect();
    let mut edits: Vec<(usize, Option<String>)> = Vec::new();
    // `X` and `J` while WREG holds `X ^ J`
    let mut held: Option<(String, u8)> = None;
    let mut n = 0;
    while n < real.len() {
        let i = real[n];
        let Item::Ins(a) = &items[i] else {
            if !matches!(items[i], Item::Br(cc, _) if cc != Cc::Always) {
                held = None;
            }
            n += 1;
            continue;
        };
        let was = held.take();
        let next = |k: usize| match real.get(n + k) {
            Some(&j) if !keep[j] => match &items[j] {
                Item::Ins(t) => parse(t).map(|(m, o)| (j, m, o)),
                _ => None,
            },
            _ => None,
        };
        let (Some((ma, oa)), Some((j, mb, ob))) = (parse(a), next(1)) else {
            n += 1;
            continue;
        };
        if keep[i] || oa.is_empty() || ob.is_empty() {
            n += 1;
            continue;
        }
        let load = ma == "movf" && is_w(oa.get(1)) && !oa[0].eq_ignore_ascii_case("WREG");
        if load && mb == "xorlw" && parse_lit(ob[0]) == Some(0xFF) {
            edits.push((i, Some(format!("comf {}", oa.join(", ")))));
            edits.push((j, None));
            n += 2;
            continue;
        }
        if load && ob[0].eq_ignore_ascii_case("WREG") && is_w(ob.get(1)) {
            let op = match mb.as_str() {
                "swapf" | "comf" | "incf" | "decf" | "rrncf" | "rlncf" | "lslf" | "lsrf" | "asrf" => Some(mb.as_str()),
                "addwf" if core16() => Some("lslf"),
                _ => None,
            };
            // (an operation that sets them itself leaves those of the value it makes, as before)
            let own = matches!(mb.as_str(), "comf" | "incf" | "decf" | "rrncf" | "rlncf" | "lslf" | "lsrf" | "asrf" | "addwf");
            if let Some(op) = op
                && (own || dead_paths(items, j + 1, false, Z | N))
            {
                edits.push((i, Some(format!("{op} {}", oa.join(", ")))));
                edits.push((j, None));
                n += 2;
                continue;
            }
        }
        if ma == "movlw" && is_w(ob.get(1)) && matches!(mb.as_str(), "andwf" | "xorwf") && !ob[0].eq_ignore_ascii_case("WREG") {
            let k = parse_lit(oa[0]);
            if mb == "andwf" && k == Some(0xFF) {
                edits.push((i, Some(format!("movf {}", ob.join(", ")))));
                edits.push((j, None));
                n += 2;
                continue;
            }
            if let Some(k) = k
                && mb == "xorwf"
                && env.is_plain(ob[0])
            {
                if let Some((x, was)) = was
                    && x == ob[0]
                {
                    edits.push((i, Some(format!("xorlw 0x{:02X}", was ^ k))));
                    edits.push((j, None));
                }
                held = Some((ob[0].to_string(), k));
                n += 2;
                continue;
            }
        }
        if core16()
            && ma == "clrf"
            && env.is_plain(oa[0])
            && mb == "movf"
            && is_w(ob.get(1))
            && !ob[0].eq_ignore_ascii_case("WREG")
            && !is_indirect(ob[0])
            && !may_alias(env, ob[0], oa[0])
            && let Some((k, mc, oc)) = next(2)
            && mc == "iorwf"
            && is_f(oc.get(1))
            && oc[0] == oa[0]
            && oc.get(2) == oa.get(1)
        {
            edits.push((i, None));
            edits.push((k, Some(format!("movwf {}", oa.join(", ")))));
            n += 3;
            continue;
        }
        n += 1;
    }
    let changed = !edits.is_empty();
    edits.sort_by_key(|e| e.0);
    for (i, t) in edits.into_iter().rev() {
        match t {
            Some(t) => items[i] = Item::Ins(Ins::new(t)),
            None => {
                items.remove(i);
            }
        }
    }
    changed
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(mid_range: bool, code: &[&str]) -> Vec<String> {
        let mut plain = HashMap::default();
        plain.insert("X".to_string(), (0x10, 2));
        plain.insert("Y".to_string(), (0x12, 2));
        let env = Env {
            plain,
            access: (0x00, 0x60),
            access_sfr: (0x60, 0x100),
            keep_writes: false,
            reg_calls: vec![],
            byte_results: vec![],
            shared: Default::default(),
            zero_abs: false,
            speed: false,
            closed_entries: None,
            volatile: Default::default(),
            held: Default::default(),
            results: Default::default(),
        };
        let mut items: Vec<Item> = code
            .iter()
            .map(|t| match (t.strip_suffix(':'), t.strip_prefix("bnz ")) {
                (Some(l), _) => Item::Label(l.to_string()),
                (_, Some(l)) => Item::Br(Cc::Nz, l.to_string()),
                _ => Item::Ins(Ins::new(t.to_string())),
            })
            .collect();
        CORE16.with(|c| c.set(mid_range));
        pass_forms(&mut items, &env);
        CORE16.with(|c| c.set(false));
        items
            .iter()
            .map(|it| match it {
                Item::Ins(t) => t.to_string(),
                Item::Label(l) => format!("{l}:"),
                Item::Br(_, l) => format!("bnz {l}"),
                _ => String::new(),
            })
            .collect()
    }

    #[test]
    fn a_complement_and_a_full_mask_are_one_instruction() {
        assert_eq!(run(false, &["movf X, w, c", "xorlw 0xFF"]), ["comf X, w, c"]);
        assert_eq!(run(false, &["movf X, w, c", "xorlw 0xFE"]), ["movf X, w, c", "xorlw 0xFE"]);
        assert_eq!(run(true, &["movlw 0xFF", "andwf X, w"]), ["movf X, w"]);
        assert_eq!(run(true, &["movlw 0xFF", "andwf X, f"]), ["movlw 0xFF", "andwf X, f"]);
    }

    #[test]
    fn an_operation_on_a_loaded_byte_reads_it_itself() {
        assert_eq!(run(true, &["movf X, w", "lsrf WREG, w"]), ["lsrf X, w"]);
        assert_eq!(run(true, &["movf X, w", "addwf WREG, w"]), ["lslf X, w"]);
        // `swapf` sets no flags, so those of the load must not be wanted
        assert_eq!(run(true, &["movf X, w", "swapf WREG, w", "bnz L", "L:"]), ["movf X, w", "swapf WREG, w", "bnz L", "L:"]);
        assert_eq!(run(true, &["movf X, w", "swapf WREG, w", "andlw 0x0F", "return"]), ["swapf X, w", "andlw 0x0F", "return"]);
    }

    #[test]
    fn the_low_byte_of_a_join_is_stored_not_merged() {
        assert_eq!(run(true, &["clrf X", "movf Y, w", "iorwf X, f"]), ["movf Y, w", "movwf X"]);
        // the byte read is the one cleared, or another is merged into
        for c in [["clrf X", "movf X, w", "iorwf X, f"], ["clrf X", "movf Y, w", "iorwf X+1, f"]] {
            assert_eq!(run(true, &c), c);
        }
    }

    #[test]
    fn the_next_case_of_a_switch_is_told_from_the_last() {
        assert_eq!(
            run(false, &["movlw 0x05", "xorwf X, w, c", "bnz L", "movlw 0x06", "xorwf X, w, c"]),
            ["movlw 0x05", "xorwf X, w, c", "bnz L", "xorlw 0x03"]
        );
        // reached from elsewhere, of another byte, or after WREG or the byte changed
        for mid in ["L:", "incf X, f, c", "movlw 0x01"] {
            let c = ["movlw 0x05", "xorwf X, w, c", mid, "movlw 0x06", "xorwf X, w, c"];
            assert_eq!(run(false, &c), c);
        }
        let c = ["movlw 0x05", "xorwf X, w, c", "bnz L", "movlw 0x06", "xorwf Y, w, c"];
        assert_eq!(run(false, &c), c);
    }
}
