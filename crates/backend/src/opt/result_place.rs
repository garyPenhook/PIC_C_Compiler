//! `x = f(..)` at every call of `f`: the routine builds its result in `x` itself, and no call is followed by a copy.
use super::*;

/// Every call of each routine, and the variable that takes its value where the call is all of an assignment to a whole one.
#[derive(Default)]
struct Sites {
    /// Variables a `Save` block copies.
    saved: HashSet<VarId>,
    calls: HashMap<FuncId, usize>,
    /// By routine: (the body the call is in, the variable).
    into: HashMap<FuncId, Vec<(usize, VarId)>>,
}

/// How often a routine names its result.
struct Uses(VarId, usize);

impl Visit for Uses {
    fn ex(&mut self, e: &Ex) {
        self.1 += usize::from(matches!(&e.k, ExK::Load(p) if p.base == Base::Var(self.0)));
    }
    fn place(&mut self, p: &Place, _: Acc) {
        self.1 += usize::from(p.base == Base::Var(self.0));
    }
}

struct Find<'a> {
    vars: &'a [Var],
    body: usize,
    sites: &'a mut Sites,
}

impl Visit for Find<'_> {
    fn call(&mut self, f: FuncId, _: &[(Place, Ex)]) {
        *self.sites.calls.entry(f).or_default() += 1;
    }
    fn stmt(&mut self, s: &S) {
        if let St::Save { items, .. } = &s.st {
            self.sites.saved.extend(items.iter().filter_map(|i| if let SaveIt::Var(v) = i { Some(*v) } else { None }));
        }
        if let St::Assign(d, e) = &s.st
            && let ExK::Call(f, _) = &e.k
            && e.w == d.width()
            && let Some(v) = whole_var(d, self.vars)
        {
            self.sites.into.entry(*f).or_default().push((self.body, v));
        }
    }
}

/// Values of two bytes or more: one byte comes back in `WREG`. The variable is one no interrupt handler and nothing below `f` knows, so
/// that nobody can see it change early, and it is a static object or belongs to the routine that makes the calls: its
/// place in RAM is then its own for as long as `f` runs. Last of all, since the passes take a local to be written by its own routine only.
pub fn results_in_place(p: &mut Program) {
    let main = p.funcs.len();
    let bodies = |p: &Program, i: usize| -> Vec<S> { if i == main { p.main.body.clone() } else { p.funcs[i].body.clone() } };
    let mut sites = Sites::default();
    let mut below: Vec<HashSet<FuncId>> = Vec::new();
    let mut names: Vec<HashSet<VarId>> = Vec::new();
    // Assembly may read a variable this pass does not see it name.
    let mut asm: HashSet<usize> = HashSet::new();
    for i in 0..=main {
        let body = bodies(p, i);
        below.push(scan(&body).sites.into_keys().collect());
        names.push(referenced(std::iter::once(body.as_slice())).0);
        if scan(&body).asm {
            asm.insert(i);
        }
        w_block(&mut Find { vars: &p.vars, body: i, sites: &mut sites }, &body);
    }
    let reach = |from: usize| -> HashSet<FuncId> {
        let mut seen = HashSet::new();
        let mut todo = vec![from];
        while let Some(f) = todo.pop() {
            for &g in &below[f] {
                if seen.insert(g) {
                    todo.push(g);
                }
            }
        }
        seen
    };
    let taken = address_taken_vars((0..main).map(|i| p.funcs[i].body.as_slice()).chain(std::iter::once(p.main.body.as_slice())));
    // Entered other than by a call this pass sees, or while the main line is somewhere else.
    let mut other: HashSet<FuncId> = reachable_otherwise(p);
    other.extend(saved_funcs(p));
    for f in other.clone() {
        other.extend(reach(f));
    }
    let mut handlers: HashSet<FuncId> = HashSet::new();
    for &(h, _) in &p.isrs {
        handlers.insert(h);
        handlers.extend(reach(h));
    }
    let mut lines: Vec<&String> = Vec::new();
    for i in 0..=main {
        collect_asm(if i == main { &p.main.body } else { &p.funcs[i].body }, &mut lines);
    }
    let words: HashSet<String> =
        lines.iter().flat_map(|l| l.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))).map(str::to_string).collect();
    for f in 0..main {
        let Some(rv) = p.funcs[f].result else { continue };
        let Some(into) = sites.into.get(&f) else { continue };
        let (caller, x) = into[0];
        let (r, v) = (&p.vars[rv], &p.vars[x]);
        let plain = |w: &Var| !w.volatile && !w.by_ref && w.init.is_none() && matches!(w.ty, Ty::Int(..)) && !words.contains(&w.asm);
        let sound = !p.funcs[f].reg
            && !other.contains(&f)
            && !handlers.contains(&f)
            && sites.calls.get(&f) == Some(&into.len())
            && into.iter().all(|s| s.1 == x)
            && r.kind == VarKind::Result
            && r.owner == Some(f)
            && r.bytes >= 2
            && r.bytes == v.bytes
            && plain(r)
            && plain(v)
            && ![rv, x].iter().any(|v| taken.contains(v) || sites.saved.contains(v))
            && p.funcs.iter().filter(|g| g.result == Some(rv)).count() == 1
            && !p.funcs.iter().any(|g| g.result == Some(x))
            && names.iter().enumerate().all(|(i, n)| i == f || !n.contains(&rv));
        if !sound {
            continue;
        }
        let under = reach(f);
        // `x` belongs to the caller, or to nobody
        let own = match v.kind {
            VarKind::Global => v.owner.is_none(),
            VarKind::Local | VarKind::Hidden | VarKind::Param => v.owner == Some(caller) && into.iter().all(|s| s.0 == caller),
            VarKind::Result => false,
        };
        // The PIC16 reaches `x` through a bank selection of its own: a routine that works in its result keeps it beside its
        // locals. (`seek_sum`: that part.)
        let mut uses = Uses(rv, 0);
        w_block(&mut uses, &p.funcs[f].body);
        if p.seek_sum && uses.1 > 4 {
            continue;
        }
        if !own
            || under.contains(&f)
            || into.iter().any(|s| under.contains(&s.0) || s.0 != main && other.contains(&s.0))
            || under.iter().chain([&f]).any(|&g| names[g].contains(&x) || asm.contains(&g))
            || handlers.iter().any(|&h| names[h].contains(&x))
        {
            continue;
        }
        let to = |pl: &mut Place| match &mut pl.base {
            Base::Var(w) | Base::Ptr(w) if *w == rv => *w = x,
            _ => {}
        };
        let body = &mut p.funcs[f].body;
        m_block(body, &mut |e: &mut Ex| {
            if let ExK::Load(pl) | ExK::Addr(pl) = &mut e.k {
                to(pl);
            }
        });
        stmt_places(body, &mut |pl: &mut Place| to(pl), &mut |_| {});
        p.funcs[f].result = Some(x);
        names[f].remove(&rv);
        names[f].insert(x);
        for (_, body) in all_bodies(p) {
            calls_alone(body, f);
        }
    }
}

/// `x = f(..)` is `f(..)`.
fn calls_alone(b: &mut [S], f: FuncId) {
    for s in b {
        if matches!(&s.st, St::Assign(_, Ex { k: ExK::Call(g, _), .. }) if *g == f)
            && let St::Assign(_, Ex { k: ExK::Call(_, args), .. }) = std::mem::replace(&mut s.st, St::Break)
        {
            s.st = St::Call(f, args);
        }
        for sub in blocks_mut(&mut s.st) {
            calls_alone(sub, f);
        }
    }
}
