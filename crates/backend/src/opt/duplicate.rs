//! Function duplication (XC8 DS-50002737L 5.9.7). Every frame is at fixed addresses, so a routine that the main line and an
//! interrupt routine both run would have one frame in two uses at once. Each interrupt routine therefore gets a copy of its own
//! of every routine it reaches that the main line, or a handler before it, reaches too: the code, the frame and the labels. What
//! has static storage in the program stays one object, as C says. The formatting state of `printf` and `sprintf`, which is the
//! compiler's and not the program's, is copied with the routines that use it.

use super::{collect_asm, each_call, m_block, scan, stmt_places};
use crate::diag::Span;
use crate::ir::*;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

/// The name of a variable the front end keeps outside the frame of the one routine that uses it (the result of a recursive
/// 64-bit call): a copy of that routine takes a copy of the variable.
pub const OWN_RESULT: &str = "(result, own)";

/// Whether an `asm` line starts with a label (`name:`).
fn has_label(line: &str) -> bool {
    let first = line.trim_start();
    let end = first.find(|c: char| !(word(c) || c == '$' || c == '?')).unwrap_or(first.len());
    end > 0 && first[end..].trim_start().starts_with(':')
}

/// A routine a handler reaches (or a handler) whose assembly names one of `labels`: its place, its name and the label.
pub fn asm_name_from_interrupt(p: &Program, labels: &std::collections::HashSet<String>) -> Option<(Span, String, String)> {
    if labels.is_empty() {
        return None;
    }
    for &(h, _) in &p.isrs {
        let mut run = reach(p, &p.funcs[h].body);
        run.insert(h);
        for f in run {
            let func = &p.funcs[f];
            let mut lines = Vec::new();
            collect_asm(&func.body, &mut lines);
            for l in lines {
                let code = l.split(';').next().unwrap_or("");
                // `GLOBAL name` only declares
                if code.trim_start().to_ascii_uppercase().starts_with("GLOBAL") {
                    continue;
                }
                if let Some(t) = code.split(|c: char| !(word(c) || c == '$' || c == '?')).find(|t| labels.contains(*t)) {
                    return Some((func.span, func.name.clone(), t.to_string()));
                }
            }
        }
    }
    None
}

fn word(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_'
}

/// The routines a body calls, or names in an `Asm` line.
fn callees(p: &Program, body: &[S]) -> BTreeSet<FuncId> {
    let mut out: BTreeSet<FuncId> = scan(body).sites.keys().copied().collect();
    let mut lines = Vec::new();
    collect_asm(body, &mut lines);
    for l in lines {
        for t in l.split(|c: char| !word(c)) {
            if let Some(f) = p.funcs.iter().position(|f| f.asm == t) {
                out.insert(f);
            }
        }
    }
    out
}

fn reach(p: &Program, body: &[S]) -> BTreeSet<FuncId> {
    let mut seen = BTreeSet::new();
    let mut work: Vec<FuncId> = callees(p, body).into_iter().collect();
    while let Some(f) = work.pop() {
        if seen.insert(f) {
            work.extend(callees(p, &p.funcs[f].body));
        }
    }
    seen
}

/// `base` with the number of handler `k`, made unlike every name in `used`.
fn fresh(used: &mut HashSet<String>, base: &str, k: usize) -> String {
    let mut name = format!("{base}_I{k}");
    while !used.insert(name.clone()) {
        name.push('_');
    }
    name
}

/// `line` with each whole identifier that `names` has replaced.
fn rename_words(line: &str, names: &HashMap<String, String>) -> String {
    let mut out = String::new();
    let mut at = 0;
    let mut start = None;
    for (i, c) in line.char_indices().chain(std::iter::once((line.len(), ' '))) {
        match (word(c), start) {
            (true, None) => start = Some(i),
            (false, Some(s)) => {
                if let Some(to) = names.get(&line[s..i]) {
                    out.push_str(&line[at..s]);
                    out.push_str(to);
                    at = i;
                }
                start = None;
            }
            _ => {}
        }
    }
    out.push_str(&line[at..]);
    out
}

fn each_asm(b: &mut [S], g: &mut dyn FnMut(&mut String)) {
    for s in b {
        match &mut s.st {
            St::Asm(lines) => lines.iter_mut().for_each(&mut *g),
            St::If(arms, other) => {
                for (_, b) in arms {
                    each_asm(b, g);
                }
                each_asm(other, g);
            }
            St::While(_, b) | St::Repeat(b, _) | St::For { body: b, .. } | St::Count { body: b, .. } | St::Save { body: b, .. } => {
                each_asm(b, g)
            }
            _ => {}
        }
    }
}

/// What the code of one handler is to name instead of what it names now.
#[derive(Default)]
struct Renames {
    funcs: BTreeMap<FuncId, FuncId>,
    vars: HashMap<VarId, VarId>,
    labels: HashMap<LabelId, LabelId>,
    names: HashMap<String, String>,
}

impl Renames {
    fn apply(&self, body: &mut [S]) {
        let var = |pl: &mut Place| {
            if let Base::Var(v) | Base::Ptr(v) = &mut pl.base
                && let Some(&to) = self.vars.get(v)
            {
                *v = to;
            }
        };
        stmt_places(body, &mut |pl| var(pl), &mut |l| {
            if let Some(&to) = self.labels.get(l) {
                *l = to;
            }
        });
        m_block(body, &mut |e| {
            if let ExK::Load(pl) | ExK::Addr(pl) = &mut e.k {
                var(pl);
            }
            if let ExK::FuncAddr(f) = &mut e.k
                && let Some(&to) = self.funcs.get(f)
            {
                *f = to;
            }
        });
        each_call(body, &mut |f, args| {
            if let Some(&to) = self.funcs.get(f) {
                *f = to;
            }
            args.iter_mut().for_each(|(pl, _)| var(pl));
        });
        each_asm(body, &mut |line| *line = rename_words(line, &self.names));
    }
}

fn labels_of(b: &[S], out: &mut BTreeSet<LabelId>) {
    for s in b {
        if let St::Label(l) = s.st {
            out.insert(l);
        }
        for inner in crate::ir::sub_blocks(&s.st) {
            labels_of(inner, out);
        }
    }
}

/// Copies what handlers share with the main line and with each other. `Err` names a routine that cannot be copied.
pub fn duplicate_for_interrupts(p: &mut Program) -> Result<(), (Span, String)> {
    if p.isrs.is_empty() || !p.isr_callees {
        return Ok(());
    }
    // The program as written: what each handler reaches is found in it, and the copies are made from it. A routine only one
    // handler has reached so far is changed in place to call that handler's copies, which a later handler must not inherit.
    let written = p.funcs.clone();
    // what runs outside the handlers handled so far
    let mut taken = reach(p, &p.main.body);
    let reached: Vec<BTreeSet<FuncId>> = p.isrs.iter().map(|&(h, _)| reach(p, &p.funcs[h].body)).collect();
    let original_vars = p.vars.len();
    let mut used: HashSet<String> =
        p.funcs.iter().map(|f| f.asm.clone()).chain(p.vars.iter().map(|v| v.asm.clone())).chain(p.label_names.iter().cloned()).collect();
    let isrs: Vec<FuncId> = p.isrs.iter().map(|i| i.0).collect();
    for (k, &h) in isrs.iter().enumerate() {
        let mine = &reached[k];
        let shared: Vec<FuncId> = mine.iter().copied().filter(|f| taken.contains(f)).collect();
        taken.extend(mine.iter().copied());
        if shared.is_empty() {
            continue;
        }
        let mut r = Renames::default();
        for (n, &f) in shared.iter().enumerate() {
            let mut lines = Vec::new();
            collect_asm(&written[f].body, &mut lines);
            if lines.iter().any(|l| has_label(l)) {
                let func = &written[f];
                return Err((
                    func.span,
                    format!(
                        "'{}' is run by an interrupt routine and elsewhere, so it is copied, but the label in its assembly cannot be written twice",
                        func.name
                    ),
                ));
            }
            r.funcs.insert(f, p.funcs.len() + n);
            r.names.insert(p.funcs[f].asm.clone(), fresh(&mut used, &p.funcs[f].asm, k));
        }
        let formats = shared.iter().any(|&f| p.funcs[f].name.starts_with("__pf_"));
        let mut theirs = BTreeSet::new();
        for &f in &shared {
            let mut body = written[f].body.clone();
            stmt_places(
                &mut body,
                &mut |pl| {
                    if let Base::Var(v) = pl.base {
                        theirs.insert(v);
                    }
                },
                &mut |_| {},
            );
            m_block(&mut body, &mut |e| {
                if let ExK::Load(pl) | ExK::Addr(pl) = &e.k
                    && let Base::Var(v) = pl.base
                {
                    theirs.insert(v);
                }
            });
        }
        for i in 0..original_vars {
            let v = &p.vars[i];
            let to = match v.owner {
                Some(o) => r.funcs.get(&o).copied().map(Some),
                None => (formats && v.name.starts_with("__pf_") || v.name == OWN_RESULT && theirs.contains(&i)).then_some(None),
            };
            let Some(owner) = to else { continue };
            let mut copy = v.clone();
            copy.asm = fresh(&mut used, &v.asm, k);
            copy.owner = owner;
            r.names.insert(v.asm.clone(), copy.asm.clone());
            r.vars.insert(i, p.vars.len());
            p.vars.push(copy);
        }
        let mut labels = BTreeSet::new();
        for &f in &shared {
            labels_of(&written[f].body, &mut labels);
        }
        for l in labels {
            r.labels.insert(l, p.label_names.len());
            let name = fresh(&mut used, &p.label_names[l], k);
            p.label_names.push(name);
        }
        for &f in &shared {
            let mut func = written[f].clone();
            func.asm = r.names[&func.asm].clone();
            for v in func.params.iter_mut().chain(func.result.iter_mut()) {
                if let Some(&to) = r.vars.get(v) {
                    *v = to;
                }
            }
            p.funcs.push(func);
        }
        // the handler, the routines only it runs, and its copies
        let own: Vec<FuncId> =
            std::iter::once(h).chain(mine.iter().copied().filter(|f| !r.funcs.contains_key(f))).chain(r.funcs.values().copied()).collect();
        for f in own {
            r.apply(&mut p.funcs[f].body);
        }
    }
    Ok(())
}
