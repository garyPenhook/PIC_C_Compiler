//! Data nothing reads: local and `static` variables that are only written, and `const` tables that nothing names. Run once, after the other
//! passes, in an optimised build: by then a value that was folded into the code no longer names what it came from.
use super::*;

/// Removes the stores to local and `static` variables whose value is never used, then empties the tables nothing reads. What a removed store
/// would have read with an effect (a `volatile` object, a register, a call) is still read, into a temporary. `keep` holds
/// the symbols the assembly modules name.
pub fn drop_unused_data(p: &mut Program, keep: &HashSet<String>) {
    fold_table_reads(p);
    let mut temps = HashMap::new();
    while drop_write_only(p, keep, &mut temps) {}
    drop_tables(p, keep);
}

/// A read of a fixed place of a `const` table is the value that is there.
fn fold_table_reads(p: &mut Program) {
    let Program { funcs, main, flash, .. } = p;
    for body in funcs.iter_mut().map(|f| &mut f.body).chain(std::iter::once(&mut main.body)) {
        m_block(body, &mut |e: &mut Ex| {
            if let ExK::Load(pl) = &e.k
                && let Base::Flash(t) = pl.base
                && pl.idx.is_none()
                && pl.bit.is_none()
                && pl.dbit.is_none()
                && let n = e.w.div_ceil(8) as usize
                // an address is not known until everything has its place
                && !flash[t].address_in(pl.off, n as u32)
                && n <= 4
                && pl.bytes() as usize == n
                && let Some(bytes) = flash[t].bytes.get(pl.off as usize..pl.off as usize + n)
            {
                e.k = ExK::Const(bytes.iter().rev().fold(0, |v, &b| v << 8 | u32::from(b)));
            }
            fold(e);
        });
    }
}

/// Whether evaluating `e` can be left out altogether.
pub(super) fn quiet(e: &Ex, vars: &[Var]) -> bool {
    match &e.k {
        ExK::Const(_) | ExK::FuncAddr(_) | ExK::FlashAddr(..) => true,
        ExK::Load(p) => quiet_place(p, vars),
        // an address reads nothing but the pointer it is worked out from, if any
        ExK::Addr(p) => {
            !matches!(p.base, Base::Ptr(v) if vars[v].volatile) && p.idx.as_deref().is_none_or(|i| quiet(i, vars)) && p.dbit.is_none()
        }
        ExK::Neg(x) | ExK::Com(x) | ExK::Conv(x) | ExK::NotB(x) | ExK::Abs(x) => quiet(x, vars),
        ExK::Bin(_, a, b) | ExK::Cmp(_, a, b) | ExK::AndAlso(a, b) | ExK::OrElse(a, b) => quiet(a, vars) && quiet(b, vars),
        ExK::Call(..) | ExK::StrEq(..) => false,
    }
}

/// Reading `p` has no effect. What a pointer reaches may be `volatile`, and a register is.
fn quiet_place(p: &Place, vars: &[Var]) -> bool {
    let base = match p.base {
        Base::Var(v) => !vars[v].volatile,
        Base::Flash(_) => true,
        _ => false,
    };
    base && p.idx.as_deref().is_none_or(|i| quiet(i, vars)) && p.dbit.as_deref().is_none_or(|i| quiet(i, vars))
}

/// The variable a statement does nothing but store into, when it can be taken away.
fn stored(s: &S, vars: &[Var]) -> Option<VarId> {
    let (pl, removable) = match &s.st {
        St::Assign(pl, _) | St::Add(pl, _) | St::SetBit(pl, _) | St::ToggleBit(pl) | St::Clear(pl) | St::ClearMem(pl, _) => (pl, true),
        St::Copy { dst, src, .. } => (dst, quiet_place(src, vars)),
        St::StrSet { dst, parts, .. } => (dst, parts.iter().all(|p| matches!(p, StrSrc::Lit(_)))),
        _ => return None,
    };
    let Base::Var(v) = pl.base else { return None };
    // a temporary that takes a value with an effect is already what would be left in its place
    (removable && (vars[v].kind != VarKind::Hidden || effects(s, vars).is_empty())).then_some(v)
}

/// The parts of `e` that have an effect, in order: the reads and calls, without the arithmetic done with them. The right
/// side of `&&` and `||` runs only sometimes, so those are kept whole.
fn acting<'a>(e: &'a Ex, vars: &[Var], out: &mut Vec<&'a Ex>) {
    if quiet(e, vars) {
        return;
    }
    match &e.k {
        ExK::Neg(x) | ExK::Com(x) | ExK::Conv(x) | ExK::NotB(x) | ExK::Abs(x) => acting(x, vars, out),
        ExK::Bin(_, a, b) | ExK::Cmp(_, a, b) => {
            acting(a, vars, out);
            acting(b, vars, out);
        }
        _ => out.push(e),
    }
}

/// The expressions of a store that have to be evaluated even when nothing is stored.
fn effects<'a>(s: &'a S, vars: &[Var]) -> Vec<&'a Ex> {
    let (pl, value) = match &s.st {
        St::Assign(pl, e) => (pl, Some(e)),
        St::Add(pl, _) | St::SetBit(pl, _) | St::ToggleBit(pl) | St::Clear(pl) | St::ClearMem(pl, _) => (pl, None),
        St::Copy { dst, .. } | St::StrSet { dst, .. } => (dst, None),
        _ => return Vec::new(),
    };
    let mut out = Vec::new();
    for e in pl.idx.as_deref().into_iter().chain(pl.dbit.as_deref()).chain(value) {
        acting(e, vars, &mut out);
    }
    out
}

fn sub_blocks_mut(st: &mut St) -> Vec<&mut Vec<S>> {
    match st {
        St::If(arms, other) => arms.iter_mut().map(|(_, b)| b).chain(std::iter::once(other)).collect(),
        St::While(_, b) | St::Repeat(b, _) | St::For { body: b, .. } | St::Count { body: b, .. } | St::Save { body: b, .. } => vec![b],
        _ => Vec::new(),
    }
}

/// What the program reads: `read` outright, and `from[v]` only to work out what is stored in `v`.
#[derive(Default)]
struct Reads {
    read: HashSet<VarId>,
    taken: HashSet<VarId>,
    from: HashMap<VarId, HashSet<VarId>>,
}

impl Reads {
    /// `may`: the variables that can be removed. A store into any other counts as a use of all it reads.
    fn block(&mut self, b: &[S], vars: &[Var], may: &HashSet<VarId>) {
        for s in b {
            if let Some(v) = stored(s, vars).filter(|v| may.contains(v)) {
                let f = scan(std::slice::from_ref(s));
                self.taken.extend(f.addr);
                self.from.entry(v).or_default().extend(f.read);
                // what stays of the store, a call or a read with an effect, still needs all it works with
                let mut kept = Facts::default();
                for e in effects(s, vars) {
                    w_ex(&mut kept, e);
                }
                self.taken.extend(kept.addr);
                self.read.extend(kept.read);
            } else {
                // the statement without what is inside it, which is looked at on its own
                let mut shell = s.clone();
                sub_blocks_mut(&mut shell.st).into_iter().for_each(Vec::clear);
                let f = scan(std::slice::from_ref(&shell));
                self.taken.extend(f.addr);
                self.read.extend(f.read);
                for sub in sub_blocks_of(&s.st) {
                    self.block(sub, vars, may);
                }
            }
        }
    }

    fn live(&self) -> HashSet<VarId> {
        let mut live = self.read.clone();
        live.extend(self.taken.iter().copied());
        let mut todo: Vec<VarId> = live.iter().copied().collect();
        while let Some(v) = todo.pop() {
            for &u in self.from.get(&v).into_iter().flatten() {
                if u != v && live.insert(u) {
                    todo.push(u);
                }
            }
        }
        live
    }
}

/// The names in `lines` of assembly.
fn names<'a>(lines: impl IntoIterator<Item = &'a String>, out: &mut HashSet<String>) {
    for l in lines {
        out.extend(l.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_')).filter(|w| !w.is_empty()).map(str::to_string));
    }
}

fn drop_write_only(p: &mut Program, keep: &HashSet<String>, temps: &mut HashMap<(Option<FuncId>, u8, bool), VarId>) -> bool {
    let reach = reachable_funcs(p);
    let bodies = || p.funcs.iter().enumerate().map(|(i, f)| (Some(i), f)).chain(std::iter::once((None, &p.main)));
    let mut named = keep.clone();
    let mut with_asm: HashSet<FuncId> = HashSet::new();
    for (i, f) in bodies() {
        let mut lines = Vec::new();
        collect_asm(&f.body, &mut lines);
        if !lines.is_empty() {
            with_asm.extend(i);
        }
        names(lines, &mut named);
    }
    let saved = saved_funcs(p);
    let may: HashSet<VarId> = (0..p.vars.len())
        .filter(|&v| {
            let var = &p.vars[v];
            matches!(var.kind, VarKind::Global | VarKind::Local | VarKind::Hidden)
                && !var.volatile
                && !var.persistent
                && !var.by_ref
                && !p.exported.contains(&v)
                && !named.contains(&var.asm)
                && var.owner.is_none_or(|o| !with_asm.contains(&o) && !saved.contains(&o))
        })
        .collect();
    let mut reads = Reads::default();
    // results are read through the call, and the parameters of a register routine in its assembly
    reads.read.extend(p.funcs.iter().filter_map(|f| f.result));
    reads.read.extend(p.funcs.iter().filter(|f| f.reg).flat_map(|f| f.params.iter().copied()));
    for (i, f) in bodies() {
        if i.is_none_or(|i| reach.contains(&i)) {
            reads.block(&f.body, &p.vars, &may);
        }
    }
    let live = reads.live();
    let dead: HashSet<VarId> = may.into_iter().filter(|v| !live.contains(v)).collect();
    let mut changed = false;
    let Program { funcs, main, vars, .. } = p;
    for (i, f) in funcs.iter_mut().enumerate().map(|(i, f)| (Some(i), f)).chain(std::iter::once((None, main))) {
        changed |= rewrite(&mut f.body, &dead, vars, (i, &f.asm), temps);
    }
    for &v in &dead {
        p.vars[v].init = None;
    }
    changed
}

fn rewrite(
    b: &mut Vec<S>,
    dead: &HashSet<VarId>,
    vars: &mut Vec<Var>,
    at: (Option<FuncId>, &str),
    temps: &mut HashMap<(Option<FuncId>, u8, bool), VarId>,
) -> bool {
    let mut changed = false;
    for mut s in std::mem::take(b) {
        if stored(&s, vars).is_some_and(|v| dead.contains(&v)) {
            changed = true;
            let kept: Vec<Ex> = effects(&s, vars).into_iter().cloned().collect();
            for e in kept {
                let (w, signed) = (e.w, e.signed);
                let t = *temps.entry((at.0, w, signed)).or_insert_with(|| {
                    vars.push(Var {
                        asm: format!("{}__unused{}", at.1, vars.len()),
                        name: "(temporary)".into(),
                        ty: Ty::Int(w, signed),
                        bytes: u32::from(w.div_ceil(8)),
                        kind: VarKind::Hidden,
                        owner: at.0,
                        init: None,
                        by_ref: false,
                        volatile: false,
                        persistent: false,
                        even: false,
                        static_in: None,
                        ctype: None,
                    });
                    vars.len() - 1
                });
                let place = Place { base: Base::Var(t), off: 0, bit: None, idx: None, dbit: None, ty: Ty::Int(w, signed) };
                b.push(S { st: St::Assign(place, e), span: s.span });
            }
            continue;
        }
        for sub in sub_blocks_mut(&mut s.st) {
            changed |= rewrite(sub, dead, vars, at, temps);
        }
        b.push(s);
    }
    changed
}

/// Empties the tables that nothing the program can run reads or takes the address of.
fn drop_tables(p: &mut Program, keep: &HashSet<String>) {
    let reach = reachable_funcs(p);
    let mut named = keep.clone();
    for f in p.funcs.iter().chain(std::iter::once(&p.main)) {
        let mut lines = Vec::new();
        collect_asm(&f.body, &mut lines);
        names(lines, &mut named);
    }
    let mut used = tables_of(&p.main.body);
    for &f in &reach {
        used.extend(tables_of(&p.funcs[f].body));
    }
    used.extend((0..p.flash.len()).filter(|&t| named.contains(&p.flash[t].asm)));
    // a table keeps the tables it holds addresses of, and the one it has been merged into
    let mut todo: Vec<usize> = used.iter().copied().collect();
    while let Some(t) = todo.pop() {
        let held = p.flash[t].relocs.iter().map(|r| r.1).chain(p.flash[t].alias.map(|a| a.0));
        for u in held {
            if used.insert(u) {
                todo.push(u);
            }
        }
    }
    let dead: HashSet<usize> = (0..p.flash.len()).filter(|t| !used.contains(t)).collect();
    for &t in &dead {
        p.flash[t].bytes.clear();
        p.flash[t].relocs.clear();
        p.flash[t].held.clear();
    }
    p.main.body.retain(|s| !matches!(&s.st, St::Held(t, _) if dead.contains(t)));
    // a routine that cannot run still names its tables: its body goes with them
    for (i, f) in p.funcs.iter_mut().enumerate() {
        if !reach.contains(&i) && !tables_of(&f.body).is_disjoint(&dead) {
            f.body = vec![S { st: St::Return, span: f.span }];
        }
    }
}
