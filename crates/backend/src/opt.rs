//! IR optimisation, run between lowering and code generation.
//!
//! * Constant folding of integer expressions.
//! * A `ByVal` parameter that every caller passes the same constant, and the routine never
//!   writes, becomes that constant inside the routine.
//! * Straight-line propagation of constants held in a routine's own locals.
//! * Removal of stores to locals and parameters nothing reads, and of the matching arguments.
//! * A call of a routine that only returns a constant is replaced by the constant.
//! * `specialize_best`: calls that pass constants get a private copy of the routine (so `PinOk(18)` and
//!   `PinOk(17)` each fold to a constant); a copy is kept only when the generated program is smaller.
//! * `global_value_sets`: a global every reachable store sets to a constant holds one of a few known values, so a
//!   comparison that is the same for all of them is a constant (a bus mode that only an uncalled `Init` sets costs
//!   nothing).
//! * `pool_literals`: the RAM copies of string literals share one block, filled by one table copy at start-up.
//!
//! Together these turn `SerialInit(115200)` into a handful of register writes instead of a
//! run-time 32-bit divide.

use crate::ir::*;
use crate::types::{Ty, WORD};
use std::collections::{BTreeSet, HashMap, HashSet, VecDeque};

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Acc {
    Read,
    Write,
    Both,
}

/// A place where the address of an automatic object of a recursive routine may get to another level of the recursion.
/// The frame of a recursive routine is at one address (ADR 0004): the next level uses that object for its own, so the
/// pointer would read and write the wrong one. Found: a call that can come back and is given the address, and a store of
/// it outside the routine's own variables (a global, a `static`, anything reached through a pointer), by the routine or
/// by a function it gives the address to, or gives a pointer to an object holding the address. `returns_pointer` says
/// whether a routine's result may be one of its pointer arguments, or what is behind one. An address is followed behind
/// any number of pointers. The order of statements is not followed: a variable that ever holds the address counts.
/// Gives (the calling routine, the statement, the object).
pub fn frame_addresses_into_recursion(
    funcs: &[Option<Func>],
    vars: &[Var],
    returns_pointer: &dyn Fn(FuncId) -> bool,
) -> Vec<(FuncId, crate::diag::Span, VarId)> {
    struct Calls(HashSet<FuncId>);
    impl Visit for Calls {
        fn call(&mut self, f: FuncId, _: &[(Place, Ex)]) {
            self.0.insert(f);
        }
    }
    let calls: Vec<HashSet<FuncId>> = funcs
        .iter()
        .map(|f| {
            let mut c = Calls(HashSet::new());
            if let Some(f) = f {
                w_block(&mut c, &f.body);
            }
            c.0
        })
        .collect();
    let reaches = |from: FuncId, to: FuncId| {
        let mut seen = HashSet::from([from]);
        let mut todo = vec![from];
        while let Some(f) = todo.pop() {
            if f == to {
                return true;
            }
            todo.extend(calls.get(f).into_iter().flatten().copied().filter(|&g| seen.insert(g)));
        }
        false
    };

    /// (variable, byte offset) to the objects whose addresses may be held there; `None` as offset: somewhere in the variable.
    type Objects = BTreeSet<VarId>;
    type Held = HashMap<(VarId, Option<u32>), Objects>;
    struct Flow<'a> {
        f: FuncId,
        vars: &'a [Var],
        returns_pointer: &'a dyn Fn(FuncId) -> bool,
        held: Held,
        /// Set while asking what a routine does with one of its parameters: only that (`GIVEN`) is reported.
        summing: bool,
        /// Compiler temporaries that only ever hold the address of one place of the routine (`va_arg` writes `ap` so).
        aliases: HashMap<VarId, Option<Place>>,
    }
    /// What such a run follows, in `held` in place of an object: what was given, a pointer to it, and a pointer that
    /// reaches it through two or more pointers (however many). They are no variable's number.
    const GIVEN: VarId = VarId::MAX;
    const BEHIND: VarId = VarId::MAX - 1;
    const DEEPER: VarId = VarId::MAX - 2;
    impl Flow<'_> {
        fn automatic(&self, v: VarId) -> bool {
            self.vars[v].owner == Some(self.f) && self.vars[v].kind != VarKind::Global
        }
        /// The addresses held in the `bytes` bytes at `p`: (offset from `p` when known, object). A small structure is
        /// loaded whole, so every member in the range counts.
        fn within(&self, p: &Place, bytes: u32) -> Vec<(Option<u32>, Objects)> {
            let Base::Var(v) = p.base else { return Vec::new() };
            let indexed = p.idx.is_some();
            self.held
                .iter()
                .filter(|((x, at), _)| *x == v && at.is_none_or(|a| indexed || (a >= p.off && a < p.off + bytes)))
                .map(|((_, at), o)| (at.filter(|_| !indexed).map(|a| a - p.off), o.clone()))
                .collect()
        }
        fn at(&self, p: &Place, bytes: u32) -> Objects {
            self.within(p, bytes).into_iter().flat_map(|(_, o)| o).collect()
        }
        fn add(&mut self, key: (VarId, Option<u32>), objects: Objects) -> bool {
            if objects.is_empty() {
                return false;
            }
            let held = self.held.entry(key).or_default();
            let before = held.len();
            held.extend(objects);
            held.len() > before
        }
        /// The `bytes` bytes at `src` are copied to `dst`, members keeping their places.
        fn copy(&mut self, dst: &Place, src: &Place, bytes: u32) -> bool {
            let dst = &self.direct(dst);
            let Base::Var(to) = dst.base else { return false };
            if !self.automatic(to) {
                return false;
            }
            let src = &self.direct(src);
            if let Base::Ptr(_) = src.base {
                // from behind a pointer: where in the bytes each address is, is not known
                let o = self.read(src, bytes);
                return self.add((to, None), o);
            }
            let mut grew = false;
            for (at, o) in self.within(src, bytes) {
                let at = at.filter(|_| dst.idx.is_none()).map(|a| a + dst.off);
                grew |= self.add((to, at), o);
            }
            grew
        }
        fn find_aliases(&mut self, b: &[S]) {
            for s in b {
                if let St::Assign(Place { base: Base::Var(t), .. }, e) = &s.st
                    && self.vars[*t].kind == VarKind::Hidden
                {
                    let to = match &e.k {
                        ExK::Addr(q) if q.idx.is_none() && matches!(q.base, Base::Var(v) if self.automatic(v)) => Some(q.clone()),
                        _ => None,
                    };
                    let known = self.aliases.entry(*t).or_insert_with(|| to.clone());
                    if *known != to {
                        *known = None;
                    }
                }
                for inner in sub_blocks_of(&s.st) {
                    self.find_aliases(inner);
                }
            }
        }
        /// `p`, as the variable it is when it is reached through such a temporary.
        fn direct(&self, p: &Place) -> Place {
            let mut p = p.clone();
            if let Base::Ptr(t) = p.base
                && let Some(Some(q)) = self.aliases.get(&t)
            {
                p.base = q.base.clone();
                p.off += q.off;
            }
            p
        }
        /// What is held behind a pointer to any of `objects`.
        fn behind(&self, objects: &Objects) -> Objects {
            let mut out = Objects::new();
            for &o in objects {
                match o {
                    GIVEN => {}
                    BEHIND => {
                        out.insert(GIVEN);
                    }
                    DEEPER => out.extend([BEHIND, DEEPER]),
                    _ => out.extend(self.held.iter().filter(|((x, _), _)| *x == o).flat_map(|(_, h)| h.iter().copied())),
                }
            }
            out
        }
        /// `objects` and all that is behind them, however far.
        fn closure(&self, mut objects: Objects) -> Objects {
            loop {
                let more = self.behind(&objects);
                if more.is_subset(&objects) {
                    return objects;
                }
                objects.extend(more);
            }
        }
        /// What is held in the bytes of `src`, reached directly or through a pointer.
        fn read(&self, src: &Place, bytes: u32) -> Objects {
            match self.direct(src).base {
                Base::Ptr(t) => self.behind(&self.at_var(t)),
                _ => self.at(&self.direct(src), bytes),
            }
        }
        /// The objects whose addresses the value of `e` may be.
        fn carries(&self, e: &Ex) -> Objects {
            let both = |a: &Ex, b: &Ex| {
                let mut o = self.carries(a);
                o.extend(self.carries(b));
                o
            };
            match &e.k {
                ExK::Addr(p) => match p.base {
                    Base::Var(v) if self.automatic(v) => Objects::from([v]),
                    Base::Ptr(t) => self.at_var(t),
                    _ => Objects::new(),
                },
                ExK::Load(p) => self.read(p, p.bytes()),
                ExK::Conv(x) => self.carries(x),
                ExK::Bin(BinKind::Add | BinKind::Or | BinKind::And, a, b) => both(a, b),
                // the difference of two pointers is a number
                ExK::Bin(BinKind::Sub, a, b) if self.carries(b).is_empty() => self.carries(a),
                // `return p;` or `return *pp;`
                ExK::Call(g, args) if (self.returns_pointer)(*g) => self.closure(args.iter().flat_map(|(_, a)| self.carries(a)).collect()),
                _ => Objects::new(),
            }
        }
        /// What the pointer variable `t` holds.
        fn at_var(&self, t: VarId) -> Objects {
            let mut o = self.held.get(&(t, Some(0))).cloned().unwrap_or_default();
            o.extend(self.held.get(&(t, None)).into_iter().flatten());
            o
        }
        fn store(&mut self, p: &Place, objects: Objects) -> bool {
            let p = &self.direct(p);
            let Base::Var(v) = p.base else { return false };
            if !self.automatic(v) {
                return false;
            }
            self.add((v, p.idx.is_none().then_some(p.off)), objects)
        }
        /// One round of the assignments; true when something new is held.
        fn spread(&mut self, b: &[S]) -> bool {
            let mut grew = false;
            for s in b {
                match &s.st {
                    St::Assign(p, Ex { k: ExK::Load(q), .. }) if matches!(q.base, Base::Var(_)) => grew |= self.copy(p, q, q.bytes()),
                    St::Assign(p, e) => {
                        let o = self.carries(e);
                        grew |= self.store(p, o);
                    }
                    St::Copy { dst, src, bytes } => grew |= self.copy(dst, src, *bytes),
                    _ => {}
                }
                for inner in sub_blocks_of(&s.st) {
                    grew |= self.spread(inner);
                }
            }
            grew
        }
    }

    /// (parameter, depth) that a routine may keep beyond its own variables: what the parameter holds (0), what it points
    /// to (1), or what is behind two or more pointers (2).
    type Kept = HashSet<(VarId, u8)>;
    struct Find<'a, 'b> {
        flow: Flow<'a>,
        again: &'b dyn Fn(FuncId) -> bool,
        kept: &'b Kept,
        params: &'b [VarId],
        span: crate::diag::Span,
        found: Vec<(FuncId, crate::diag::Span, VarId)>,
    }
    impl Find<'_, '_> {
        fn report(&mut self, objects: &Objects) {
            // summing up a routine, only what it was given counts: its own objects are gone when it returns
            let summing = self.flow.summing;
            if let Some(&o) = objects.iter().find(|&&o| if summing { o == GIVEN } else { o < DEEPER }) {
                self.found.push((self.flow.f, self.span, o));
            }
        }
        /// `objects`, the addresses that go into the parameter `v` (of any routine).
        fn given(&mut self, v: VarId, objects: &Objects) {
            if self.kept.contains(&(v, 0)) {
                self.report(objects);
            }
            let behind = self.flow.behind(objects);
            if self.kept.contains(&(v, 1)) {
                self.report(&behind);
            }
            if self.kept.contains(&(v, 2)) {
                self.report(&self.flow.closure(self.flow.behind(&behind)));
            }
        }
        /// `object` is written to `dst` by a statement.
        fn written(&mut self, dst: &Place, object: &Objects) {
            let Base::Var(v) = self.flow.direct(dst).base else {
                // through a pointer, or to a fixed address
                return self.report(object);
            };
            let var = &self.flow.vars[v];
            // this routine's own named parameters are ordinary variables of it
            let own =
                var.owner == Some(self.flow.f) && var.kind != VarKind::Global && (var.kind != VarKind::Param || self.params.contains(&v));
            if var.kind == VarKind::Param && !own {
                // the argument area of a call, written outside its argument list
                if var.owner.is_some_and(|g| (self.again)(g)) {
                    self.report(object);
                }
                self.given(v, object);
            } else if !own || (self.flow.summing && var.kind == VarKind::Result && !(self.flow.returns_pointer)(self.flow.f)) {
                // (a result that is not a pointer is not followed by the caller: a structure, say)
                self.report(object);
            }
        }
    }
    impl Visit for Find<'_, '_> {
        fn stmt(&mut self, s: &S) {
            self.span = s.span;
            match &s.st {
                St::Assign(p, e) => {
                    let o = self.flow.carries(e);
                    self.written(p, &o);
                }
                St::Copy { dst, src, bytes } => {
                    let o = self.flow.read(src, *bytes);
                    self.written(dst, &o);
                }
                _ => {}
            }
        }
        fn call(&mut self, g: FuncId, args: &[(Place, Ex)]) {
            for (p, a) in args {
                let o = self.flow.carries(a);
                if (self.again)(g) {
                    self.report(&o);
                }
                if let Base::Var(v) = p.base {
                    self.given(v, &o);
                }
            }
        }
    }

    // only a routine that is part of a recursion has levels
    let recursive: Vec<bool> = (0..funcs.len()).map(|f| calls[f].iter().any(|&g| reaches(g, f))).collect();
    if !recursive.contains(&true) {
        return Vec::new();
    }
    let run = |f: FuncId, func: &Func, seed: Option<(VarId, u8)>, kept: &Kept| {
        let mut held = HashMap::new();
        if let Some((v, depth)) = seed {
            held.insert((v, None), Objects::from([[GIVEN, BEHIND, DEEPER][usize::from(depth)]]));
        }
        let mut flow = Flow { f, vars, returns_pointer, held, summing: seed.is_some(), aliases: HashMap::new() };
        flow.find_aliases(&func.body);
        // each round holds at least one new place, and there are only so many places
        while flow.spread(&func.body) {}
        // while summing up a routine, its calls are judged by `kept` alone
        let again = |g: FuncId| seed.is_none() && reaches(g, f);
        let mut find = Find { flow, again: &again, kept, params: &func.params, span: func.span, found: Vec::new() };
        w_block(&mut find, &func.body);
        find.found
    };
    // what each routine does with its parameters, until the routines it calls add nothing more
    let mut kept = Kept::new();
    loop {
        let before = kept.len();
        for (f, func) in funcs.iter().enumerate() {
            let Some(func) = func else { continue };
            // routines of the compiler's own headers (reserved names) that have what they are given only while they run:
            // `__atol` passes a null `end`, and `sprintf` is done with its buffer when it returns
            if matches!(func.name.as_str(), "__atol" | "__pf_begin") {
                continue;
            }
            // every parameter object of the routine, the one of its variable arguments included
            for v in (0..vars.len()).filter(|&v| vars[v].owner == Some(f) && vars[v].kind == VarKind::Param) {
                for depth in 0..3 {
                    if !kept.contains(&(v, depth)) && !run(f, func, Some((v, depth)), &kept).is_empty() {
                        kept.insert((v, depth));
                    }
                }
            }
        }
        if kept.len() == before {
            break;
        }
    }
    let mut found = Vec::new();
    for (f, func) in funcs.iter().enumerate() {
        if let Some(func) = func.as_ref().filter(|_| recursive[f]) {
            found.extend(run(f, func, None, &kept));
        }
    }
    found
}

/// The variables and flash tables (`Program::flash` indices) that these statements refer to in any way.
pub fn referenced<'a>(blocks: impl IntoIterator<Item = &'a [S]>) -> (HashSet<VarId>, HashSet<usize>) {
    struct Refs(HashSet<VarId>, HashSet<usize>);
    impl Visit for Refs {
        fn ex(&mut self, e: &Ex) {
            match &e.k {
                ExK::Load(p) | ExK::Addr(p) => self.place(p, Acc::Read),
                ExK::FlashAddr(t, _) => {
                    self.1.insert(*t);
                }
                _ => {}
            }
        }
        fn place(&mut self, p: &Place, _: Acc) {
            match p.base {
                Base::Var(v) | Base::Ptr(v) => {
                    self.0.insert(v);
                }
                Base::Flash(t) | Base::FlashNext(t) => {
                    self.1.insert(t);
                }
                Base::Abs { .. } => {}
            }
        }
        fn stmt(&mut self, s: &S) {
            if let St::FlashSeek(t, ..) = s.st {
                self.1.insert(t);
            }
        }
    }
    let mut r = Refs(HashSet::new(), HashSet::new());
    for b in blocks {
        w_block(&mut r, b);
    }
    (r.0, r.1)
}

/// The variables whose address the program takes (`ExK::Addr`), in these statements: such an object must not be placed at
/// data address 0, where its address would equal the null pointer.
pub fn address_taken_vars<'a>(blocks: impl IntoIterator<Item = &'a [S]>) -> HashSet<VarId> {
    struct Taken(HashSet<VarId>);
    impl Visit for Taken {
        fn ex(&mut self, e: &Ex) {
            if let ExK::Addr(p) = &e.k
                && let Base::Var(v) = p.base
            {
                self.0.insert(v);
            }
        }
    }
    let mut r = Taken(HashSet::new());
    for b in blocks {
        w_block(&mut r, b);
    }
    r.0
}

/// The tables of `Program::flash` that `b` reads or takes the address of.
fn tables_of(b: &[S]) -> HashSet<usize> {
    struct Used(HashSet<usize>);
    impl Used {
        fn base(&mut self, b: &Base) {
            if let Base::Flash(t) = b {
                self.0.insert(*t);
            }
        }
    }
    impl Visit for Used {
        fn ex(&mut self, e: &Ex) {
            match &e.k {
                ExK::Load(pl) | ExK::Addr(pl) => self.base(&pl.base),
                ExK::FlashAddr(t, _) => {
                    self.0.insert(*t);
                }
                _ => {}
            }
        }
        fn place(&mut self, pl: &Place, _: Acc) {
            self.base(&pl.base);
        }
        fn stmt(&mut self, s: &S) {
            if let St::FlashSeek(t, ..) = s.st {
                self.0.insert(t);
            }
        }
    }
    let mut used = Used(HashSet::new());
    w_block(&mut used, b);
    used.0
}

/// Empties the string literals (`literals`, indexes into `Program::flash`) that nothing the program can run reads: those
/// of a function it never calls, as of the headers' functions. The code generators emit nothing for them.
pub fn drop_unused_literals(p: &mut Program, literals: &HashSet<usize>) {
    let reach = reachable_funcs(p);
    let mut used = tables_of(&p.main.body);
    for &f in &reach {
        used.extend(tables_of(&p.funcs[f].body));
    }
    // a table of addresses keeps the tables it points to
    let held: Vec<usize> = p.flash.iter().flat_map(|t| t.relocs.iter().map(|r| r.1)).collect();
    used.extend(held);
    let dead: HashSet<usize> = literals.difference(&used).copied().collect();
    if dead.is_empty() {
        return;
    }
    for &t in &dead {
        p.flash[t].bytes.clear();
    }
    // a routine that cannot run still names its literals: its body goes with them
    for (i, f) in p.funcs.iter_mut().enumerate() {
        if !reach.contains(&i) && !tables_of(&f.body).is_disjoint(&dead) {
            f.body = vec![S { st: St::Return, span: f.span }];
        }
    }
}

/// The variables of routines that cannot run (`reach`: those that can), which need no RAM. One that code which does run
/// names is not among them: inlining leaves a routine's `static` objects to its caller.
pub(crate) fn dead_vars(p: &Program, reach: &HashSet<FuncId>) -> HashSet<VarId> {
    struct Named(HashSet<VarId>);
    impl Named {
        fn base(&mut self, b: &Base) {
            if let Base::Var(v) | Base::Ptr(v) = *b {
                self.0.insert(v);
            }
        }
    }
    impl Visit for Named {
        fn ex(&mut self, e: &Ex) {
            if let ExK::Load(pl) | ExK::Addr(pl) = &e.k {
                self.base(&pl.base);
            }
        }
        fn place(&mut self, pl: &Place, _: Acc) {
            self.base(&pl.base);
        }
    }
    let mut named = Named(HashSet::new());
    w_block(&mut named, &p.main.body);
    for &f in reach {
        w_block(&mut named, &p.funcs[f].body);
    }
    p.vars
        .iter()
        .enumerate()
        .filter(|(i, v)| v.owner.or(v.static_in).is_some_and(|f| f < p.funcs.len() && !reach.contains(&f)) && !named.0.contains(i))
        .map(|(i, _)| i)
        .collect()
}

/// Read-only walk over statements and expressions.
pub(crate) trait Visit {
    fn ex(&mut self, _: &Ex) {}
    fn place(&mut self, _: &Place, _: Acc) {}
    fn call(&mut self, _: FuncId, _: &[(Place, Ex)]) {}
    fn stmt(&mut self, _: &S) {}
}

fn w_idx<V: Visit>(v: &mut V, p: &Place) {
    if let Some(i) = &p.idx {
        w_ex(v, i);
    }
    if let Some(i) = &p.dbit {
        w_ex(v, i);
    }
}

fn w_place<V: Visit>(v: &mut V, p: &Place, a: Acc) {
    v.place(p, a);
    w_idx(v, p);
}

fn w_src<V: Visit>(v: &mut V, s: &StrSrc) {
    match s {
        StrSrc::Ram(p) => w_place(v, p, Acc::Read),
        StrSrc::Lit(_) => {}
        StrSrc::Char(e) => w_ex(v, e),
        StrSrc::Cat { tmp, parts } => {
            w_place(v, tmp, Acc::Write);
            for p in parts {
                w_src(v, p);
            }
            w_place(v, tmp, Acc::Read);
        }
    }
}

pub(crate) fn w_ex<V: Visit>(v: &mut V, e: &Ex) {
    v.ex(e);
    match &e.k {
        ExK::Const(_) | ExK::FuncAddr(_) | ExK::FlashAddr(..) => {}
        ExK::Load(p) | ExK::Addr(p) => w_idx(v, p),
        ExK::Neg(x) | ExK::Com(x) | ExK::Conv(x) | ExK::NotB(x) | ExK::Abs(x) => w_ex(v, x),
        ExK::Bin(_, a, b) | ExK::Cmp(_, a, b) | ExK::AndAlso(a, b) | ExK::OrElse(a, b) => {
            w_ex(v, a);
            w_ex(v, b);
        }
        ExK::Call(f, args) => {
            v.call(*f, args);
            for (p, a) in args {
                w_idx(v, p);
                w_ex(v, a);
            }
        }
        ExK::StrEq(a, b) => {
            w_src(v, a);
            w_src(v, b);
        }
    }
}

fn w_block<V: Visit>(v: &mut V, b: &[S]) {
    for s in b {
        v.stmt(s);
        match &s.st {
            St::Assign(p, e) => {
                w_place(v, p, Acc::Write);
                w_ex(v, e);
            }
            St::Add(p, _) | St::SetBit(p, _) | St::ToggleBit(p) | St::Clear(p) | St::ClearMem(p, _) | St::Direction { place: p, .. } => {
                w_place(v, p, Acc::Write)
            }
            St::Copy { dst, src, .. } => {
                w_place(v, dst, Acc::Write);
                w_place(v, src, Acc::Read);
            }
            St::StrSet { dst, parts, .. } => {
                w_place(v, dst, Acc::Write);
                for p in parts {
                    w_src(v, p);
                }
            }
            St::Call(f, args) => {
                v.call(*f, args);
                for (p, a) in args {
                    w_idx(v, p);
                    w_ex(v, a);
                }
            }
            St::If(arms, other) => {
                for (c, b) in arms {
                    w_ex(v, c);
                    w_block(v, b);
                }
                w_block(v, other);
            }
            St::While(c, b) | St::Repeat(b, c) => {
                w_ex(v, c);
                w_block(v, b);
            }
            St::For { var, from, limit, body, .. } => {
                w_place(v, var, Acc::Both);
                w_ex(v, from);
                w_ex(v, limit);
                w_block(v, body);
            }
            St::Count { counter, body, step, .. } => {
                w_place(v, counter, Acc::Both);
                if let Some((p, _)) = step {
                    w_place(v, p, Acc::Both);
                }
                w_block(v, body);
            }
            St::Save { body, .. } => w_block(v, body),
            St::DelayUs(e) | St::DelayMs(e) => w_ex(v, e),
            St::Break
            | St::Continue
            | St::Return
            | St::Goto(_)
            | St::GoSub(_)
            | St::SubRet
            | St::Label(_)
            | St::Asm(_)
            | St::Inert(_)
            | St::DelayCycles(_)
            | St::Halt
            | St::Int { .. } => {}
            St::FlashSeek(_, _, e) => {
                if let Some(e) = e {
                    w_ex(v, e);
                }
            }
            St::FlashSeekAt(e) => w_ex(v, e),
            St::Held(_, at) => at.iter().for_each(|(_, e)| w_ex(v, e)),
        }
    }
}

/// Post-order walk handing every expression (also those inside places) to `f` for rewriting.
fn m_idx(p: &mut Place, f: &mut dyn FnMut(&mut Ex)) {
    if let Some(i) = &mut p.idx {
        m_ex(i, f);
    }
    if let Some(i) = &mut p.dbit {
        m_ex(i, f);
    }
}

fn m_src(s: &mut StrSrc, f: &mut dyn FnMut(&mut Ex)) {
    match s {
        StrSrc::Ram(p) => m_idx(p, f),
        StrSrc::Lit(_) => {}
        StrSrc::Char(e) => m_ex(e, f),
        StrSrc::Cat { tmp, parts } => {
            m_idx(tmp, f);
            for p in parts {
                m_src(p, f);
            }
        }
    }
}

fn m_ex(e: &mut Ex, f: &mut dyn FnMut(&mut Ex)) {
    match &mut e.k {
        ExK::Const(_) | ExK::FuncAddr(_) | ExK::FlashAddr(..) => {}
        ExK::Load(p) | ExK::Addr(p) => m_idx(p, f),
        ExK::Neg(x) | ExK::Com(x) | ExK::Conv(x) | ExK::NotB(x) | ExK::Abs(x) => m_ex(x, f),
        ExK::Bin(_, a, b) | ExK::Cmp(_, a, b) | ExK::AndAlso(a, b) | ExK::OrElse(a, b) => {
            m_ex(a, f);
            m_ex(b, f);
        }
        ExK::Call(_, args) => {
            for (p, a) in args {
                m_idx(p, f);
                m_ex(a, f);
            }
        }
        ExK::StrEq(a, b) => {
            m_src(a, f);
            m_src(b, f);
        }
    }
    f(e);
}

fn m_block(b: &mut [S], f: &mut dyn FnMut(&mut Ex)) {
    for s in b {
        m_stmt(s, f);
    }
}

fn m_stmt(s: &mut S, f: &mut dyn FnMut(&mut Ex)) {
    match &mut s.st {
        St::Assign(p, e) => {
            m_idx(p, f);
            m_ex(e, f);
        }
        St::Add(p, _) | St::SetBit(p, _) | St::ToggleBit(p) | St::Clear(p) | St::ClearMem(p, _) | St::Direction { place: p, .. } => {
            m_idx(p, f)
        }
        St::Copy { dst, src, .. } => {
            m_idx(dst, f);
            m_idx(src, f);
        }
        St::StrSet { dst, parts, .. } => {
            m_idx(dst, f);
            for p in parts {
                m_src(p, f);
            }
        }
        St::Call(_, args) => {
            for (p, a) in args {
                m_idx(p, f);
                m_ex(a, f);
            }
        }
        St::If(arms, other) => {
            for (c, b) in arms {
                m_ex(c, f);
                m_block(b, f);
            }
            m_block(other, f);
        }
        St::While(c, b) | St::Repeat(b, c) => {
            m_ex(c, f);
            m_block(b, f);
        }
        St::For { var, from, limit, body, .. } => {
            m_idx(var, f);
            m_ex(from, f);
            m_ex(limit, f);
            m_block(body, f);
        }
        St::Count { counter, body, step, .. } => {
            m_idx(counter, f);
            if let Some((p, _)) = step {
                m_idx(p, f);
            }
            m_block(body, f);
        }
        St::Save { body, .. } => m_block(body, f),
        St::DelayUs(e) | St::DelayMs(e) => m_ex(e, f),
        St::Break
        | St::Continue
        | St::Return
        | St::Goto(_)
        | St::GoSub(_)
        | St::SubRet
        | St::Label(_)
        | St::Asm(_)
        | St::Inert(_)
        | St::DelayCycles(_)
        | St::Halt
        | St::Int { .. } => {}
        St::FlashSeek(_, _, e) => {
            if let Some(e) = e {
                m_ex(e, f);
            }
        }
        St::FlashSeekAt(e) => m_ex(e, f),
        St::Held(_, at) => at.iter_mut().for_each(|(_, e)| m_ex(e, f)),
    }
}

/// Removes every statement `keep` rejects, at any depth.
fn retain_stmts(b: &mut Vec<S>, keep: &mut dyn FnMut(&mut S) -> bool) {
    b.retain_mut(|s| keep(s));
    for s in b.iter_mut() {
        match &mut s.st {
            St::If(arms, other) => {
                for (_, blk) in arms {
                    retain_stmts(blk, keep);
                }
                retain_stmts(other, keep);
            }
            St::While(_, blk)
            | St::Repeat(blk, _)
            | St::For { body: blk, .. }
            | St::Count { body: blk, .. }
            | St::Save { body: blk, .. } => retain_stmts(blk, keep),
            _ => {}
        }
    }
}

// ---- constant folding -------------------------------------------------------------------------

fn as_i64(v: u32, w: u8, signed: bool) -> i64 {
    if signed && w < 32 && v & (1 << (w - 1)) != 0 {
        (v | !mask(w)) as i32 as i64
    } else if signed && w == 32 {
        v as i32 as i64
    } else {
        v as i64
    }
}

/// Folds one node whose operands are already folded.
fn fold(e: &mut Ex) {
    let (w, signed) = (e.w, e.signed);
    let new = match &e.k {
        ExK::Conv(x) => x.as_const().map(|v| as_i64(v, x.w, x.signed) as u32),
        ExK::Neg(x) if x.w == w => x.as_const().map(|v| 0u32.wrapping_sub(v)),
        ExK::Abs(x) if x.w == w => x.as_const().map(|v| (as_i64(v, x.w, true).unsigned_abs() as u32) & mask(w)),
        ExK::Com(x) if x.w == w => x.as_const().map(|v| !v),
        ExK::NotB(x) => x.as_const().map(|v| (v == 0) as u32),
        // A byte widened without a sign compared with a constant of 0 to 255, or with another such byte: the compare is made
        // on the bytes (the widening cannot change the order, whether the wide compare is signed or not).
        ExK::Cmp(k, a, b)
            if a.w == b.w && a.w > 8 && {
                let byte = |x: &Ex| matches!(&x.k, ExK::Conv(i) if i.w == 8 && !i.signed);
                let small = |x: &Ex| x.as_const().is_some_and(|c| (0..=255).contains(&as_i64(c, x.w, x.signed)));
                (byte(a) && (byte(b) || small(b))) || (small(a) && byte(b))
            } =>
        {
            let narrow = |x: &Ex| match &x.k {
                ExK::Conv(i) => (**i).clone(),
                _ => Ex::konst(x.as_const().unwrap_or(0), 8, false),
            };
            *e = Ex::new(ExK::Cmp(*k, Box::new(narrow(a)), Box::new(narrow(b))), w, signed);
            return;
        }
        // The address of an object is not null, wherever it lies.
        ExK::Cmp(k @ (CmpKind::Eq | CmpKind::Ne), a, b) if a.w == 16 && b.as_const() == Some(0) && known_ptr::address_of(a).is_some() => {
            Some(u32::from(*k == CmpKind::Ne))
        }
        ExK::Cmp(k, a, b) if a.w == b.w => match (a.as_const(), b.as_const()) {
            (Some(x), Some(y)) => {
                let s = a.signed || b.signed;
                let (x, y) = (as_i64(x, a.w, s), as_i64(y, b.w, s));
                Some(match k {
                    CmpKind::Eq => x == y,
                    CmpKind::Ne => x != y,
                    CmpKind::Lt => x < y,
                    CmpKind::Gt => x > y,
                    CmpKind::Le => x <= y,
                    CmpKind::Ge => x >= y,
                } as u32)
            }
            _ => None,
        },
        ExK::Bin(BinKind::Add, a, b)
            if a.w == w
                && b.w == w
                && (a.as_const() == Some(0) || b.as_const() == Some(0))
                && !(a.as_const().is_some() && b.as_const().is_some()) =>
        {
            let keep = if a.as_const() == Some(0) { (**b).clone() } else { (**a).clone() };
            *e = keep;
            return;
        }
        // `x | 0` and `x ^ 0` (the tag bits of a pointer that is known to point to data memory, once the tag is no longer kept)
        ExK::Bin(BinKind::Or | BinKind::Xor, a, b)
            if a.w == w
                && b.w == w
                && (a.as_const() == Some(0) || b.as_const() == Some(0))
                && !(a.as_const().is_some() && b.as_const().is_some()) =>
        {
            let keep = if a.as_const() == Some(0) { (**b).clone() } else { (**a).clone() };
            *e = keep;
            return;
        }
        // `(x - c) - v` is `x - (v + c)` in wrap-around arithmetic at one width, and `v + 1` is one instruction where the
        // difference of two variables minus one takes a negate (`tmp(n - 1 - i)`: 2 words instead of 3).
        ExK::Bin(BinKind::Sub, a, b)
            if b.w == w
                && b.as_const().is_none()
                && matches!(&b.k, ExK::Load(p) if !p.indirect() && p.idx.is_none() && p.dbit.is_none())
                && matches!(&a.k, ExK::Bin(BinKind::Sub, x, c) if a.w == w && x.w == w && c.w == w && x.as_const().is_none() && c.as_const().is_some()) =>
        {
            let ExK::Bin(_, x, c) = &a.k else { return };
            let (x, c) = ((**x).clone(), c.as_const().unwrap_or(0));
            let plus = Ex::new(ExK::Bin(BinKind::Add, b.clone(), Box::new(Ex::konst(c, w, signed))), w, b.signed);
            *e = Ex::new(ExK::Bin(BinKind::Sub, Box::new(x), Box::new(plus)), w, signed);
            return;
        }
        // A byte widened without a sign (`int` arithmetic on an `unsigned char`) divided by a constant of 1 to 255: the
        // quotient and the remainder are bytes, so the division is made on bytes (`mullw` by the reciprocal for most
        // divisors, `__div1` otherwise), not by the 16-bit signed helper that takes some 50 words.
        ExK::Bin(op @ (BinKind::Div | BinKind::Mod), a, b)
            if w > 8
                && a.w == w
                && b.w == w
                && matches!(&a.k, ExK::Conv(x) if x.w == 8 && !x.signed)
                && b.as_const().is_some_and(|c| (1..=255).contains(&c)) =>
        {
            let ExK::Conv(x) = &a.k else { return };
            let c = b.as_const().unwrap_or(1);
            let q = Ex::new(ExK::Bin(*op, x.clone(), Box::new(Ex::konst(c, 8, false))), 8, false);
            *e = Ex::new(ExK::Conv(Box::new(q)), w, signed);
            return;
        }
        ExK::Bin(k, a, b) => match (a.as_const(), b.as_const()) {
            (Some(x), Some(y)) if a.w == w => {
                let shift = matches!(k, BinKind::Shl | BinKind::Shr);
                if !shift && b.w != w {
                    None
                } else {
                    let (x, y) = (x & mask(w), y & mask(b.w));
                    match k {
                        BinKind::Add => Some(x.wrapping_add(y)),
                        BinKind::Sub => Some(x.wrapping_sub(y)),
                        BinKind::Mul => Some(x.wrapping_mul(y)),
                        BinKind::And => Some(x & y),
                        BinKind::Or => Some(x | y),
                        BinKind::Xor => Some(x ^ y),
                        BinKind::Min | BinKind::Max if signed => {
                            let (sx, sy) = (as_i64(x, w, true), as_i64(y, w, true));
                            Some((if *k == BinKind::Min { sx.min(sy) } else { sx.max(sy) }) as u32 & mask(w))
                        }
                        BinKind::Min => Some(x.min(y)),
                        BinKind::Max => Some(x.max(y)),
                        BinKind::Div if !signed && y != 0 => Some(x / y),
                        BinKind::Mod if !signed && y != 0 => Some(x % y),
                        BinKind::Shl if y < w as u32 => Some(x << y),
                        BinKind::Shr if !signed && y < w as u32 => Some(x >> y),
                        _ => None,
                    }
                }
            }
            _ => None,
        },
        // Short-circuit logic with a known left side.
        ExK::AndAlso(a, b) => match a.as_const() {
            Some(0) => Some(0),
            Some(_) => {
                let b = (**b).clone();
                *e = b;
                return;
            }
            None => None,
        },
        ExK::OrElse(a, b) => match a.as_const() {
            Some(0) => {
                let b = (**b).clone();
                *e = b;
                return;
            }
            Some(_) => Some(1),
            None => None,
        },
        _ => None,
    };
    if let Some(v) = new {
        *e = Ex::konst(v, w, signed);
    }
}

// ---- facts about the whole program ------------------------------------------------------------

#[derive(Default)]
struct Facts {
    read: HashSet<VarId>,
    written: HashSet<VarId>,
    addr: HashSet<VarId>,
    faddr: HashSet<FuncId>,
    sites: HashMap<FuncId, Vec<Vec<(Place, Ex)>>>,
    asm: bool,
    save_func: bool,
    /// Pointer parameters stored through at statement level (or read there).
    ptr_stmt: HashSet<VarId>,
    ptr_written: HashSet<VarId>,
    /// Variables named as a plain `Base::Var` place (a pointer parameter's own value).
    raw: HashSet<VarId>,
}

fn base_var(p: &Place) -> Option<VarId> {
    match p.base {
        Base::Var(v) | Base::Ptr(v) => Some(v),
        _ => None,
    }
}

impl Visit for Facts {
    fn ex(&mut self, e: &Ex) {
        match &e.k {
            ExK::Load(p) => {
                if let Some(v) = base_var(p) {
                    self.read.insert(v);
                    if matches!(p.base, Base::Var(_)) {
                        self.raw.insert(v);
                    }
                }
            }
            ExK::Addr(p) => {
                if let Some(v) = base_var(p) {
                    self.read.insert(v);
                    self.addr.insert(v);
                }
            }
            ExK::FuncAddr(f) => {
                self.faddr.insert(*f);
            }
            _ => {}
        }
    }
    fn place(&mut self, p: &Place, a: Acc) {
        if let Some(v) = base_var(p) {
            match p.base {
                Base::Ptr(_) => {
                    self.ptr_stmt.insert(v);
                    if a != Acc::Read {
                        self.ptr_written.insert(v);
                    }
                }
                _ => {
                    self.raw.insert(v);
                }
            }
            if a != Acc::Write || matches!(p.base, Base::Ptr(_)) {
                self.read.insert(v);
            }
            if a != Acc::Read {
                self.written.insert(v);
            }
        }
    }
    fn call(&mut self, f: FuncId, args: &[(Place, Ex)]) {
        self.sites.entry(f).or_default().push(args.to_vec());
    }
    fn stmt(&mut self, s: &S) {
        match &s.st {
            St::Asm(_) => self.asm = true,
            St::Save { items, .. } => {
                for i in items {
                    match i {
                        SaveIt::Var(v) => {
                            self.read.insert(*v);
                            self.written.insert(*v);
                        }
                        SaveIt::Func(_) => self.save_func = true,
                        SaveIt::Regs => {}
                    }
                }
            }
            _ => {}
        }
    }
}

fn scan(b: &[S]) -> Facts {
    let mut f = Facts::default();
    w_block(&mut f, b);
    f
}

fn whole_var(p: &Place, vars: &[Var]) -> Option<VarId> {
    match p.base {
        Base::Var(v)
            if p.off == 0 && p.bit.is_none() && p.idx.is_none() && p.dbit.is_none() && p.bytes() == vars[v].bytes && !vars[v].by_ref =>
        {
            Some(v)
        }
        _ => None,
    }
}

/// One byte of a multi-byte variable (`Byte(w >> 8)` reads byte 1 of `w` in place): the variable and the bit
/// position of the byte, so a known value of the whole variable gives the byte's value.
fn byte_part(p: &Place, vars: &[Var]) -> Option<(VarId, u32)> {
    match p.base {
        Base::Var(v)
            if p.bit.is_none()
                && p.idx.is_none()
                && p.dbit.is_none()
                && !vars[v].by_ref
                && p.width() == 8
                && p.bytes() == 1
                && p.off < vars[v].bytes
                && vars[v].bytes > 1 =>
        {
            Some((v, p.off * 8))
        }
        _ => None,
    }
}

fn all_bodies(p: &mut Program) -> impl Iterator<Item = (Option<FuncId>, &mut Vec<S>)> {
    p.funcs.iter_mut().enumerate().map(|(i, f)| (Some(i), &mut f.body)).chain(std::iter::once((None, &mut p.main.body)))
}

// ---- passes -----------------------------------------------------------------------------------

/// Folds the constant parts of `e`, bottom up (the lowering pass uses it for constants it lowers as expressions).
pub fn fold_ex(e: &mut Ex) {
    m_ex(e, &mut fold);
}

fn fold_all(p: &mut Program) {
    for (_, body) in all_bodies(p) {
        m_block(body, &mut fold);
    }
}

/// Routines whose frames a `Save` copies: the routines it names and those called inside its block, with everything
/// they call. The passes that propagate into parameters leave these alone (a saved frame is copied as it stands).
fn saved_funcs(p: &Program) -> HashSet<FuncId> {
    struct Saves(HashSet<FuncId>);
    impl Visit for Saves {
        fn stmt(&mut self, s: &S) {
            if let St::Save { items, body, .. } = &s.st {
                for i in items {
                    if let SaveIt::Func(f) = i {
                        self.0.insert(*f);
                    }
                }
                self.0.extend(scan(body).sites.into_keys());
            }
        }
    }
    let mut sv = Saves(HashSet::new());
    for b in p.funcs.iter().map(|f| &f.body).chain(std::iter::once(&p.main.body)) {
        w_block(&mut sv, b);
    }
    let mut seen = sv.0;
    let mut todo: Vec<FuncId> = seen.iter().copied().collect();
    while let Some(f) = todo.pop() {
        for g in scan(&p.funcs[f].body).sites.into_keys() {
            if seen.insert(g) {
                todo.push(g);
            }
        }
    }
    seen
}

/// Parameters every caller sets to one constant, and the routine only reads, become constants.
fn propagate_params(p: &mut Program) -> bool {
    let mut all = Facts::default();
    let mut per: Vec<Facts> = Vec::new();
    for f in &p.funcs {
        per.push(scan(&f.body));
    }
    for (_, body) in all_bodies(p) {
        w_block(&mut all, body);
    }
    for f in &per {
        all.addr.extend(f.addr.iter());
    }
    // Entered from outside the call graph the pass sees: handlers, routines C calls, and routines raw assembly
    // calls (`reachable_otherwise`) with arguments this pass does not see.
    let isr: HashSet<FuncId> = p.isrs.iter().map(|(f, _)| *f).chain(reachable_otherwise(p)).collect();
    let saved = saved_funcs(p);
    let mut changed = false;
    for fi in 0..p.funcs.len() {
        if isr.contains(&fi) || all.faddr.contains(&fi) || per[fi].asm || saved.contains(&fi) {
            continue;
        }
        let Some(sites) = all.sites.get(&fi) else { continue };
        for &pv in &p.funcs[fi].params.clone() {
            let var = &p.vars[pv];
            if var.kind != VarKind::Param
                || var.by_ref
                || all.addr.contains(&pv)
                || per[fi].written.contains(&pv)
                || p.funcs[fi].result == Some(pv)
            {
                continue;
            }
            let mut value: Option<Ex> = None;
            let mut ok = true;
            for site in sites {
                let arg = site
                    .iter()
                    .find(|(pl, _)| matches!(pl.base, Base::Var(v) if v == pv) && pl.off == 0 && pl.bit.is_none() && pl.idx.is_none());
                match arg {
                    Some((_, e)) if e.as_const().is_some() && e.w as u32 == var.bytes * 8 => match &value {
                        None => value = Some(e.clone()),
                        Some(v) if v.as_const() == e.as_const() => {}
                        _ => ok = false,
                    },
                    _ => ok = false,
                }
                if !ok {
                    break;
                }
            }
            let Some(value) = value.filter(|_| ok) else { continue };
            let k = value.as_const().unwrap();
            let vars = &p.vars;
            let mut hit = false;
            m_block(&mut p.funcs[fi].body, &mut |e: &mut Ex| {
                if let ExK::Load(pl) = &e.k
                    && whole_var(pl, vars) == Some(pv)
                    && e.w == value.w
                {
                    *e = Ex::konst(k, e.w, e.signed);
                    hit = true;
                } else if let ExK::Load(pl) = &e.k
                    && let Some((v, sh)) = byte_part(pl, vars)
                    && v == pv
                    && e.w == 8
                {
                    *e = Ex::konst((k >> sh) & 0xFF, 8, e.signed);
                    hit = true;
                }
            });
            changed |= hit;
        }
    }
    changed
}

/// What a 24-bit generic pointer (bit 23 set: data memory, clear: program memory) can point to.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Space {
    /// Nothing is known to be stored yet.
    Bot,
    Data,
    Flash,
    Either,
}

impl Space {
    fn join(self, o: Space) -> Space {
        match (self, o) {
            (Space::Bot, x) | (x, Space::Bot) => x,
            (a, b) if a == b => a,
            _ => Space::Either,
        }
    }
}

/// The 24-bit variable a place names whole, if it does.
fn generic_var(p: &Place, vars: &[Var]) -> Option<VarId> {
    match whole_var(p, vars) {
        Some(v) if vars[v].bytes == 3 && !vars[v].volatile && p.width() == 24 => Some(v),
        _ => None,
    }
}

/// Whether a value added to or taken from a pointer is an integer and not a pointer.
fn offset_like(e: &Ex) -> bool {
    match &e.k {
        ExK::Const(_) => true,
        ExK::Conv(x) => x.w < 24,
        _ => e.w < 24,
    }
}

/// The space a 24-bit expression points into, given what each variable holds so far. A null pointer converted from a
/// 16-bit data pointer counts as data (dereferencing null is undefined), but the constant 0 is not either space.
fn space_of(e: &Ex, vars: &[Var], funcs: &[Func], flash: &[FlashObj], sp: &HashMap<VarId, Space>) -> Space {
    if e.w != 24 {
        return Space::Either;
    }
    match &e.k {
        // null is neither: it may be tested but not read through
        ExK::Const(0) => Space::Either,
        ExK::Const(c) => {
            if c & 0x80_0000 != 0 {
                Space::Data
            } else {
                Space::Flash
            }
        }
        ExK::Load(p) if matches!(p.base, Base::Flash(_)) => held_addresses::entry_space(p, flash),
        ExK::Load(p) => match generic_var(p, vars) {
            Some(v) => sp.get(&v).copied().unwrap_or(Space::Either),
            None => Space::Either,
        },
        ExK::Conv(x) => match &x.k {
            ExK::FlashAddr(..) => Space::Flash,
            _ if x.w == 24 => space_of(x, vars, funcs, flash, sp),
            _ => Space::Either,
        },
        ExK::Bin(BinKind::Or, a, b) => {
            // the generic form of a data address (`expr::generic_of_data`): bit 23 set from a constant, or from the
            // address not being null
            let tag = |t: &Ex| match &t.k {
                ExK::Const(0x80_0000) => true,
                // `(address != 0) << 23`
                ExK::Bin(BinKind::Shl, n, k) => {
                    k.as_const() == Some(23)
                        && matches!(&n.k, ExK::Conv(c) if matches!(c.k, ExK::Cmp(CmpKind::Ne, _, ref z) if z.as_const() == Some(0)))
                }
                _ => false,
            };
            if tag(b) || tag(a) { Space::Data } else { Space::Either }
        }
        ExK::Bin(BinKind::Add, a, b) => {
            if offset_like(b) {
                space_of(a, vars, funcs, flash, sp)
            } else if offset_like(a) {
                space_of(b, vars, funcs, flash, sp)
            } else {
                Space::Either
            }
        }
        ExK::Bin(BinKind::Sub, a, b) if offset_like(b) => space_of(a, vars, funcs, flash, sp),
        ExK::Call(f, _) => match funcs[*f].result {
            Some(r) if !funcs[*f].reg && vars[r].bytes == 3 => sp.get(&r).copied().unwrap_or(Space::Either),
            _ => Space::Either,
        },
        _ => Space::Either,
    }
}

/// A dereference of a generic pointer tests bit 23 to choose between a data read and a table read. When the only values
/// that ever reach the pointer variable are data addresses, or are all program-memory addresses, the test has one
/// answer and the other arm goes.
///
/// The variables looked at are scalar 24-bit locals, parameters and results (a global starts as null, which is neither).
/// A variable counts only when every write to it is a whole assignment, an increment, or the argument of a call to a
/// routine that is entered from its call sites alone, so the join of those values is what it can hold.
fn pointer_spaces(p: &mut Program) -> bool {
    // a 24-bit value is a generic pointer only when the language has no 24-bit integer of its own
    if p.has_int24 || !p.vars.iter().any(|v| v.bytes == 3 && !v.by_ref && !v.volatile) {
        return false;
    }
    struct W<'a> {
        vars: &'a [Var],
        plain: HashMap<VarId, u32>,
        writes: HashMap<VarId, u32>,
        assigns: HashMap<VarId, Vec<Ex>>,
        bad: HashSet<VarId>,
    }
    impl Visit for W<'_> {
        fn ex(&mut self, e: &Ex) {
            if let ExK::Addr(pl) = &e.k
                && let Some(v) = base_var(pl)
            {
                self.bad.insert(v);
            }
        }
        fn place(&mut self, pl: &Place, a: Acc) {
            if a != Acc::Read
                && let Some(v) = base_var(pl)
            {
                *self.writes.entry(v).or_default() += 1;
            }
            // a pointer parameter used as the base of a place is a different, 16-bit, use; nothing to record
        }
        fn stmt(&mut self, s: &S) {
            match &s.st {
                St::Assign(pl, e) => {
                    if let Some(v) = generic_var(pl, self.vars) {
                        *self.plain.entry(v).or_default() += 1;
                        self.assigns.entry(v).or_default().push(e.clone());
                    }
                }
                St::Add(pl, _) => {
                    if let Some(v) = generic_var(pl, self.vars) {
                        *self.plain.entry(v).or_default() += 1;
                    }
                }
                St::Save { items, .. } => {
                    for i in items {
                        if let SaveIt::Var(v) = i {
                            self.bad.insert(*v);
                        }
                    }
                }
                _ => {}
            }
        }
    }
    let mut w = W { vars: &p.vars, plain: HashMap::new(), writes: HashMap::new(), assigns: HashMap::new(), bad: HashSet::new() };
    let mut all = Facts::default();
    for f in p.funcs.iter().map(|f| &f.body).chain(std::iter::once(&p.main.body)) {
        w_block(&mut w, f);
        w_block(&mut all, f);
    }
    let per: Vec<Facts> = p.funcs.iter().map(|f| scan(&f.body)).collect();
    let outside: HashSet<FuncId> = p.isrs.iter().map(|(f, _)| *f).chain(reachable_otherwise(p)).collect();
    let saved = saved_funcs(p);
    // the arguments of every call are assignments to the parameters; a routine entered any other way, or called
    // without one of them, takes anything
    for fi in 0..p.funcs.len() {
        let f = &p.funcs[fi];
        let sites = all.sites.get(&fi);
        let closed = !(outside.contains(&fi) || all.faddr.contains(&fi) || per[fi].asm || saved.contains(&fi) || f.reg);
        for &pv in &f.params {
            if p.vars[pv].bytes != 3 {
                continue;
            }
            let mut n = 0;
            for site in sites.into_iter().flatten() {
                for (pl, e) in site {
                    if matches!(pl.base, Base::Var(v) if v == pv) {
                        if generic_var(pl, &p.vars) == Some(pv) {
                            w.assigns.entry(pv).or_default().push(e.clone());
                            n += 1;
                        } else {
                            w.bad.insert(pv);
                        }
                    }
                }
            }
            if !closed || n != sites.map_or(0, |s| s.len()) {
                w.bad.insert(pv);
            }
        }
    }
    // raw assembly may store to any variable it names
    let mut in_asm: HashSet<&str> = HashSet::new();
    for f in p.funcs.iter().map(|f| &f.body).chain(std::iter::once(&p.main.body)) {
        fn lines<'a>(b: &'a [S], out: &mut Vec<&'a str>) {
            for s in b {
                match &s.st {
                    St::Asm(l) => out.extend(l.iter().map(String::as_str)),
                    St::If(arms, other) => {
                        for (_, b) in arms {
                            lines(b, out);
                        }
                        lines(other, out);
                    }
                    St::While(_, b) | St::Repeat(b, _) | St::For { body: b, .. } | St::Count { body: b, .. } | St::Save { body: b, .. } => {
                        lines(b, out)
                    }
                    _ => {}
                }
            }
        }
        let mut text = Vec::new();
        lines(f, &mut text);
        for l in text {
            in_asm.extend(l.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_')));
        }
    }
    let candidate = |v: VarId, w: &W| {
        let var = &p.vars[v];
        matches!(var.kind, VarKind::Local | VarKind::Param | VarKind::Result | VarKind::Hidden)
            && var.bytes == 3
            && !var.by_ref
            && !var.volatile
            && !in_asm.contains(var.asm.as_str())
            && !w.bad.contains(&v)
            && !all.addr.contains(&v)
            && var.init.is_none()
            // every write is a whole assignment or an increment (a parameter's call arguments are counted above)
            && w.writes.get(&v).copied().unwrap_or(0) == w.plain.get(&v).copied().unwrap_or(0)
    };
    let cands: Vec<VarId> = (0..p.vars.len()).filter(|&v| candidate(v, &w)).collect();
    let mut sp: HashMap<VarId, Space> = cands.iter().map(|&v| (v, Space::Bot)).collect();
    let mut grew = true;
    let mut rounds = 0;
    while grew && rounds < 64 {
        grew = false;
        rounds += 1;
        for &v in &cands {
            let mut now = Space::Bot;
            for e in w.assigns.get(&v).into_iter().flatten() {
                now = now.join(space_of(e, &p.vars, &p.funcs, &p.flash, &sp));
            }
            let old = sp[&v];
            let joined = old.join(now);
            if joined != old {
                sp.insert(v, joined);
                grew = true;
            }
        }
    }
    if grew {
        return false;
    }
    // each choice of arm
    fn rewrite(b: &mut Vec<S>, vars: &[Var], sp: &HashMap<VarId, Space>) -> bool {
        let mut changed = false;
        let old = std::mem::take(b);
        for mut s in old {
            if let St::If(arms, other) = &s.st
                && arms.len() == 1
                && let ExK::Cmp(CmpKind::Ge, l, r) = &arms[0].0.k
                && r.as_const() == Some(0x80_0000)
                && let ExK::Load(pl) = &l.k
                && let Some(v) = generic_var(pl, vars)
                && let Some(&space @ (Space::Data | Space::Flash)) = sp.get(&v)
            {
                let mut chosen = if space == Space::Data { arms[0].1.clone() } else { other.clone() };
                rewrite(&mut chosen, vars, sp);
                b.extend(chosen);
                changed = true;
                continue;
            }
            for sub in blocks_mut(&mut s.st) {
                changed |= rewrite(sub, vars, sp);
            }
            b.push(s);
        }
        changed
    }
    struct High(bool);
    impl Visit for High {
        fn ex(&mut self, e: &Ex) {
            // (bit 23 marks a data address, and is set in a negative offset)
            self.0 |= e.as_const().is_some_and(|k| k > 0xFFFF && k < 0x80_0000);
        }
    }
    let mut h = High(false);
    for e in w.assigns.values().flatten() {
        w_ex(&mut h, e);
    }
    let high = h.0;
    let vars = p.vars.clone();
    let mut changed = false;
    for (_, body) in all_bodies(p) {
        changed |= rewrite(body, &vars, &sp);
    }
    // Program memory of at most 64 KB: a pointer that only ever holds program-memory addresses keeps two bytes.
    // An address above 0xFFFF (ID locations, configuration words, placed with `__at`) does not fit, however little
    // program memory the part has: no pointer is narrowed in a program that gives one such an address.
    if p.flash_small && !high {
        // read or written other than as the whole 24-bit value (a byte of it, a shifted part), once the arms that went are gone
        struct Partial<'a>(&'a [Var], HashSet<VarId>);
        impl Visit for Partial<'_> {
            fn ex(&mut self, e: &Ex) {
                if let ExK::Load(pl) = &e.k
                    && let Some(v) = base_var(pl)
                    && generic_var(pl, self.0) != Some(v)
                {
                    self.1.insert(v);
                }
            }
            fn place(&mut self, pl: &Place, _: Acc) {
                if let Some(v) = base_var(pl)
                    && generic_var(pl, self.0) != Some(v)
                {
                    self.1.insert(v);
                }
            }
        }
        let mut pt = Partial(&vars, HashSet::new());
        for f in p.funcs.iter().map(|f| &f.body).chain(std::iter::once(&p.main.body)) {
            w_block(&mut pt, f);
        }
        let partial = pt.1;
        let narrow: HashSet<VarId> = sp
            .iter()
            .filter(|&(&v, &s)| {
                s == Space::Flash && !partial.contains(&v) && matches!(vars[v].kind, VarKind::Local | VarKind::Param | VarKind::Hidden)
            })
            .map(|(&v, _)| v)
            .collect();
        if !narrow.is_empty() {
            narrow_pointers(p, &narrow, true);
            changed = true;
        }
    }
    // A pointer that only ever holds data addresses keeps the two bytes of the address: its third byte, the tag that
    // told the data from the program-memory ones, has gone with the arm that tested it. Only where no use needs the
    // tag: a comparison, a difference, a store in a wide variable keep the three bytes (`keep_pointers`). On the enhanced
    // mid-range core the two bytes tell the spaces apart (`one_space`), so there it holds for a pointer to either.
    let data: HashSet<VarId> = sp
        .iter()
        .filter(|&(&v, &s)| {
            (s == Space::Data || p.seek_sum && s == Space::Either)
                && p.vars[v].bytes == 3
                && matches!(p.vars[v].kind, VarKind::Local | VarKind::Param | VarKind::Hidden)
        })
        .map(|(&v, _)| v)
        .collect();
    if !data.is_empty() {
        let keep = keep_pointers(p, &data, 24, true);
        if !keep.is_empty() {
            narrow_pointers(p, &keep, false);
            changed = true;
        }
    }
    changed
}

// ---- one-byte pointers ------------------------------------------------------------------------

/// The pointers `narrow_pointers` made two bytes, kept in one: the low byte of an address, when every constant table and
/// string of the program lies in one 256-byte page (the code generator places them together, padding when they would cross
/// a page) and TBLPTRH is loaded with that page on each seek. XC8 does the same with the pointers it can prove to be of
/// program memory.
///
/// A pointer is kept in one byte when (a) every value it is given is an address of the tables, or another such pointer,
/// moved by an integer (`opt::pointer_spaces` has shown it is program memory; an address not of a table does not count), and
/// (b) it is used only as the address of a seek, or to give a value to another such pointer, or to a parameter of one. A
/// comparison, a difference, a store in a wide variable, any other use needs the whole address and keeps two bytes.
/// Returns whether any pointer changed.
pub fn narrow_bytes(p: &mut Program) -> bool {
    if !p.flash_small || p.narrowed.is_empty() {
        return false;
    }
    let size: usize =
        p.flash.iter().filter(|f| f.alias.is_none() && !f.bytes.is_empty()).map(|f| f.bytes.len() + (f.bytes.len() & 1)).sum();
    // one byte of slack: a pointer one past the end of the last table stays in the page
    if size == 0 || size > 254 {
        return false;
    }
    let nar: HashSet<VarId> = p
        .narrowed
        .iter()
        .copied()
        .filter(|&v| p.vars[v].bytes == 2 && matches!(p.vars[v].kind, VarKind::Local | VarKind::Param | VarKind::Hidden))
        .collect();
    let keep = keep_pointers(p, &nar, 16, false);
    if keep.is_empty() {
        return false;
    }
    let whole = |pl: &Place| {
        matches!(pl.base, Base::Var(v) if keep.contains(&v))
            && pl.idx.is_none()
            && pl.bit.is_none()
            && pl.dbit.is_none()
            && pl.off == 0
            && pl.width() == 16
    };
    fn to8(e: &Ex) -> Ex {
        match &e.k {
            ExK::Conv(x) if x.w == 8 && !x.signed => (**x).clone(),
            ExK::Const(c) => Ex::konst(c & 0xFF, 8, false),
            ExK::Bin(op @ (BinKind::Add | BinKind::Sub | BinKind::And | BinKind::Or | BinKind::Xor), a, b) if e.w == 16 && !e.signed => {
                Ex::new(ExK::Bin(*op, Box::new(to8(a)), Box::new(to8(b))), 8, false)
            }
            _ => Ex::new(ExK::Conv(Box::new(e.clone())), 8, false),
        }
    }
    fn stmts(b: &mut [S], whole: &dyn Fn(&Place) -> bool) {
        for s in b {
            match &mut s.st {
                St::Assign(pl, e) if whole(pl) => {
                    pl.ty = Ty::Int(8, false);
                    *e = to8(e);
                }
                St::Add(pl, k) if whole(pl) => {
                    pl.ty = Ty::Int(8, false);
                    *k &= 0xFF;
                }
                St::Call(_, args) => {
                    for (pl, e) in args {
                        if whole(pl) {
                            pl.ty = Ty::Int(8, false);
                            *e = to8(e);
                        }
                    }
                }
                _ => {}
            }
            for sub in blocks_mut(&mut s.st) {
                stmts(sub, whole);
            }
        }
    }
    for (_, body) in all_bodies(p) {
        m_block(body, &mut |e: &mut Ex| match &mut e.k {
            ExK::Load(pl) if e.w == 16 && whole(pl) => {
                let mut inner = pl.clone();
                inner.ty = Ty::Int(8, false);
                *e = Ex::new(ExK::Conv(Box::new(Ex::new(ExK::Load(inner), 8, false))), 16, false);
            }
            ExK::Call(_, args) => {
                for (pl, a) in args {
                    if whole(pl) {
                        pl.ty = Ty::Int(8, false);
                        *a = to8(a);
                    }
                }
            }
            _ => {}
        });
        stmts(body, &whole);
    }
    for &v in &keep {
        p.vars[v].bytes = 1;
        p.vars[v].ty = Ty::Int(8, false);
    }
    p.narrowed.retain(|v| !keep.contains(v));
    p.flash_pool = true;
    fold_all(p);
    true
}

struct ByteScan<'a> {
    nar: &'a HashSet<VarId>,
    c: &'a HashSet<VarId>,
    vars: &'a [Var],
    remove: HashSet<VarId>,
    /// Width in bits of the variables looked at: 16 for the pointers `narrow_bytes` keeps in a byte, 24 for the data
    /// pointers `narrow_data` keeps in two (`data`: the value is a data address, so the origin does not matter, only that
    /// no use needs the tag in bit 23).
    width: u32,
    data: bool,
    /// How many loads and writes of each variable the scan found fit the rule; the rest, counted by `Uses`, are uses
    /// the scan does not know and disqualify the variable.
    loads: HashMap<VarId, u32>,
    dests: HashMap<VarId, u32>,
}

/// Every load of, and every place naming, one of the variables of a set, wherever it is.
struct Uses<'a> {
    set: &'a HashSet<VarId>,
    loads: HashMap<VarId, u32>,
    places: HashMap<VarId, u32>,
}

impl Visit for Uses<'_> {
    fn ex(&mut self, e: &Ex) {
        match &e.k {
            ExK::Load(pl) => {
                if let Base::Var(v) = pl.base
                    && self.set.contains(&v)
                {
                    *self.loads.entry(v).or_default() += 1;
                }
            }
            ExK::Addr(pl) => {
                if let Base::Var(v) = pl.base
                    && self.set.contains(&v)
                {
                    *self.places.entry(v).or_default() += 1_000_000;
                }
            }
            _ => {}
        }
    }
    fn place(&mut self, pl: &Place, _: Acc) {
        if let Base::Var(v) = pl.base
            && self.set.contains(&v)
        {
            *self.places.entry(v).or_default() += 1;
        }
    }
}

/// The variables of `nar` that stay after every use is looked at: the scan of `ByteScan` repeated until no variable more
/// is given up, then the variables with a use it did not account for removed too.
fn keep_pointers(p: &Program, nar: &HashSet<VarId>, width: u32, data: bool) -> HashSet<VarId> {
    let vars = p.vars.clone();
    let mut keep = nar.clone();
    loop {
        let mut sc =
            ByteScan { nar, c: &keep, vars: &vars, remove: HashSet::new(), width, data, loads: HashMap::new(), dests: HashMap::new() };
        for f in p.funcs.iter().map(|f| &f.body).chain(std::iter::once(&p.main.body)) {
            sc.block(f);
        }
        let mut u = Uses { set: nar, loads: HashMap::new(), places: HashMap::new() };
        for f in p.funcs.iter().map(|f| &f.body).chain(std::iter::once(&p.main.body)) {
            w_block(&mut u, f);
        }
        let mut remove: HashSet<VarId> = sc.remove;
        for &v in &keep {
            if u.loads.get(&v).copied().unwrap_or(0) != sc.loads.get(&v).copied().unwrap_or(0)
                || u.places.get(&v).copied().unwrap_or(0) != sc.dests.get(&v).copied().unwrap_or(0)
            {
                remove.insert(v);
            }
        }
        // only a pointer still kept counts: a use of one already given up marks it again
        let remove: Vec<VarId> = remove.into_iter().filter(|v| keep.contains(v)).collect();
        if remove.is_empty() {
            return keep;
        }
        for v in remove {
            keep.remove(&v);
        }
    }
}

impl ByteScan<'_> {
    /// The two-byte pointer a place names whole.
    fn pl(&self, pl: &Place) -> Option<VarId> {
        match pl.base {
            Base::Var(v)
                if self.nar.contains(&v)
                    && pl.idx.is_none()
                    && pl.bit.is_none()
                    && pl.dbit.is_none()
                    && pl.off == 0
                    && u32::from(pl.width()) == self.width
                    && self.vars[v].bytes == self.width / 8 =>
            {
                Some(v)
            }
            _ => None,
        }
    }
    /// The low two bytes of a data pointer, which hold the address (the third is the tag).
    fn low16(&self, pl: &Place) -> Option<VarId> {
        match pl.base {
            Base::Var(v)
                if self.data
                    && self.nar.contains(&v)
                    && pl.idx.is_none()
                    && pl.bit.is_none()
                    && pl.dbit.is_none()
                    && pl.off == 0
                    && pl.width() == 16
                    && self.vars[v].bytes == 3 =>
            {
                Some(v)
            }
            _ => None,
        }
    }
    fn pointerish(&self, e: &Ex) -> bool {
        match &e.k {
            ExK::Load(pl) => self.pl(pl).is_some(),
            ExK::Const(_) | ExK::FuncAddr(_) | ExK::FlashAddr(..) | ExK::Call(..) | ExK::StrEq(..) | ExK::Addr(_) => false,
            ExK::Neg(x) | ExK::Com(x) | ExK::Conv(x) | ExK::NotB(x) | ExK::Abs(x) => self.pointerish(x),
            ExK::Bin(_, a, b) | ExK::Cmp(_, a, b) | ExK::AndAlso(a, b) | ExK::OrElse(a, b) => self.pointerish(a) || self.pointerish(b),
        }
    }
    /// Where the value of `e` is an address of the tables.
    fn origin(&self, e: &Ex) -> bool {
        match &e.k {
            ExK::FlashAddr(..) => true,
            ExK::Load(pl) => self.pl(pl).is_some_and(|u| self.c.contains(&u)),
            ExK::Conv(x) => self.origin(x),
            ExK::Bin(op @ (BinKind::Add | BinKind::Sub), a, b) => {
                (self.origin(a) && !self.pointerish(b)) || (*op == BinKind::Add && self.origin(b) && !self.pointerish(a))
            }
            _ => false,
        }
    }
    /// A use that needs the whole address.
    fn wide(&mut self, e: &Ex) {
        match &e.k {
            ExK::Load(pl) => {
                if let Some(v) = self.low16(pl) {
                    *self.loads.entry(v).or_default() += 1;
                } else if let Some(v) = self.pl(pl) {
                    self.remove.insert(v);
                }
                if let Some(i) = &pl.idx {
                    self.wide(i);
                }
            }
            // the address of a data pointer, without the tag
            ExK::Conv(x) if self.data && e.w <= 16 && matches!(&x.k, ExK::Load(pl) if self.pl(pl).is_some()) => {
                if let ExK::Load(pl) = &x.k
                    && let Some(v) = self.pl(pl)
                {
                    *self.loads.entry(v).or_default() += 1;
                }
            }
            ExK::Const(_) | ExK::FuncAddr(_) | ExK::FlashAddr(..) | ExK::StrEq(..) => {}
            ExK::Addr(pl) => {
                if let Some(v) = self.pl(pl) {
                    self.remove.insert(v);
                }
            }
            ExK::Neg(x) | ExK::Com(x) | ExK::Conv(x) | ExK::NotB(x) | ExK::Abs(x) => self.wide(x),
            ExK::Bin(_, a, b) | ExK::Cmp(_, a, b) | ExK::AndAlso(a, b) | ExK::OrElse(a, b) => {
                self.wide(a);
                self.wide(b);
            }
            ExK::Call(_, args) => self.args(args),
        }
    }
    /// `e` gives a value to `dest` (a pointer of the kept set) or is the address of a seek (`None`).
    fn ptr(&mut self, e: &Ex, dest: Option<VarId>) {
        match &e.k {
            ExK::Load(pl) => match self.pl(pl) {
                Some(v) => {
                    if dest.is_some_and(|d| !self.c.contains(&d)) {
                        self.remove.insert(v);
                    } else {
                        *self.loads.entry(v).or_default() += 1;
                    }
                }
                None => self.wide(e),
            },
            ExK::Conv(x) if self.pointerish(x) => self.ptr(x, dest),
            // the seek of a one-byte pointer reads the pointer itself: a sum, whose carry has nowhere to go, is not one
            ExK::Bin(..) if dest.is_none() && !self.data => self.wide(e),
            ExK::Bin(op @ (BinKind::Add | BinKind::Sub), a, b) => match (self.pointerish(a), self.pointerish(b)) {
                (true, false) => {
                    self.ptr(a, dest);
                    self.wide(b);
                }
                (false, true) if *op == BinKind::Add => {
                    self.wide(a);
                    self.ptr(b, dest);
                }
                _ => self.wide(e),
            },
            _ => self.wide(e),
        }
    }
    fn args(&mut self, args: &[(Place, Ex)]) {
        for (pl, a) in args {
            if let Some(i) = &pl.idx {
                self.wide(i);
            }
            match self.pl(pl) {
                Some(d) => {
                    self.ptr(a, Some(d));
                    if !self.data && !self.origin(a) {
                        self.remove.insert(d);
                    }
                }
                None => self.wide(a),
            }
        }
    }
    fn block(&mut self, b: &[S]) {
        for s in b {
            match &s.st {
                St::Assign(pl, e) => match self.pl(pl) {
                    Some(d) => {
                        *self.dests.entry(d).or_default() += 1;
                        self.ptr(e, Some(d));
                        if !self.data && !self.origin(e) {
                            self.remove.insert(d);
                        }
                    }
                    None => {
                        self.wide(e);
                        if let Some(i) = &pl.idx {
                            self.wide(i);
                        }
                    }
                },
                St::FlashSeekAt(e) => self.ptr(e, None),
                St::Held(_, at) => at.iter().for_each(|(_, e)| self.wide(e)),
                St::Add(pl, _) => {
                    if let Some(d) = self.pl(pl) {
                        *self.dests.entry(d).or_default() += 1;
                    }
                }
                St::Call(_, args) => self.args(args),
                St::FlashSeek(_, _, Some(e)) | St::DelayUs(e) | St::DelayMs(e) => self.wide(e),
                St::If(arms, other) => {
                    for (c, b) in arms {
                        self.wide(c);
                        self.block(b);
                    }
                    self.block(other);
                }
                St::While(c, b) | St::Repeat(b, c) => {
                    self.wide(c);
                    self.block(b);
                }
                St::For { from, limit, body, .. } => {
                    self.wide(from);
                    self.wide(limit);
                    self.block(body);
                }
                St::Count { body, .. } | St::Save { body, .. } => self.block(body),
                _ => {}
            }
        }
    }
}

/// A 24-bit value as the 16 bits it narrows to (and back: the loads of a narrowed variable are zero-extended). The low 16
/// bits of a sum, a difference or a bit operation depend only on the low 16 bits of the operands, so the narrowing goes
/// inside them (`p = p + 1` stays an increment of two bytes).
fn to16(e: &Ex) -> Ex {
    match &e.k {
        ExK::Conv(x) if x.w == 16 && !x.signed => (**x).clone(),
        ExK::Const(c) => Ex::konst(c & 0xFFFF, 16, false),
        ExK::Bin(op @ (BinKind::Add | BinKind::Sub | BinKind::And | BinKind::Or | BinKind::Xor), a, b) if e.w == 24 && !e.signed => {
            Ex::new(ExK::Bin(*op, Box::new(to16(a)), Box::new(to16(b))), 16, false)
        }
        _ => conv16(e.clone()),
    }
}

/// Keeps each variable of `set` (24-bit pointers into program memory below 64 KB, loaded whole or assigned whole) in two
/// bytes: a load reads the 16 bits and zero-extends, an assignment, an increment and a call argument keep the low 16 bits.
fn narrow_pointers(p: &mut Program, set: &HashSet<VarId>, flash: bool) {
    let whole = |pl: &Place| {
        matches!(pl.base, Base::Var(v) if set.contains(&v))
            && pl.idx.is_none()
            && pl.bit.is_none()
            && pl.dbit.is_none()
            && pl.off == 0
            && pl.width() == 24
    };
    fn stmts(b: &mut [S], whole: &dyn Fn(&Place) -> bool) {
        for s in b {
            match &mut s.st {
                St::Assign(pl, e) if whole(pl) => {
                    pl.ty = Ty::Int(16, false);
                    *e = to16(e);
                }
                St::Add(pl, k) if whole(pl) => {
                    pl.ty = Ty::Int(16, false);
                    *k &= 0xFFFF;
                }
                St::Call(_, args) => {
                    for (pl, e) in args {
                        if whole(pl) {
                            pl.ty = Ty::Int(16, false);
                            *e = to16(e);
                        }
                    }
                }
                _ => {}
            }
            for sub in blocks_mut(&mut s.st) {
                stmts(sub, whole);
            }
        }
    }
    for (_, body) in all_bodies(p) {
        m_block(body, &mut |e: &mut Ex| match &mut e.k {
            ExK::Load(pl) if e.w == 24 && whole(pl) => {
                let mut inner = pl.clone();
                inner.ty = Ty::Int(16, false);
                *e = Ex::new(ExK::Conv(Box::new(Ex::new(ExK::Load(inner), 16, false))), 24, false);
            }
            ExK::Call(_, args) => {
                for (pl, a) in args {
                    if whole(pl) {
                        pl.ty = Ty::Int(16, false);
                        *a = to16(a);
                    }
                }
            }
            _ => {}
        });
        stmts(body, &whole);
    }
    if flash {
        p.narrowed.extend(set.iter().copied());
        p.narrowed.sort_unstable();
        p.narrowed.dedup();
    }
    for &v in set {
        p.vars[v].bytes = 2;
        if matches!(p.vars[v].ty, Ty::Int(24, _)) {
            p.vars[v].ty = Ty::Int(16, false);
        }
    }
}

/// Whether the statements read or write anything through the pointer in `pv`.
fn through(body: &[S], pv: VarId) -> bool {
    struct T(VarId, bool);
    impl Visit for T {
        fn place(&mut self, p: &Place, _: Acc) {
            self.1 |= p.base == Base::Ptr(self.0);
        }
        fn ex(&mut self, e: &Ex) {
            if let ExK::Load(p) | ExK::Addr(p) = &e.k {
                self.1 |= p.base == Base::Ptr(self.0);
            }
        }
    }
    let mut t = T(pv, false);
    w_block(&mut t, body);
    t.1
}

/// A `ByRef` parameter that every call sets to the address of the same global (`Aht30Measure(t, rh)`, or a routine
/// that passes its own `ByRef` parameter on once that one is settled) names the global directly: the pointer and its
/// copies go, and accesses through FSR0 become direct ones. Only a global: other passes take a routine's own locals
/// to change only in that routine or through an address they can see. The rewrite is kept only when nothing in the
/// routine mentions the parameter afterwards (`drop_dead` then removes the arguments).
///
/// A C pointer parameter (a 16-bit value, not `by_ref`) is treated the same when every call passes the start of one
/// object: an offset into it would let a negative index leave the part of the object a direct access can reach. The
/// object is `volatile` already (the C front end makes every object whose address is taken so), so a direct access
/// keeps whatever the access through the pointer promised.
fn propagate_ref_params(p: &mut Program) -> bool {
    let mut all = Facts::default();
    let mut per: Vec<Facts> = Vec::new();
    for f in &p.funcs {
        per.push(scan(&f.body));
    }
    for (_, body) in all_bodies(p) {
        w_block(&mut all, body);
    }
    for f in &per {
        all.addr.extend(f.addr.iter());
    }
    // Handlers, C and raw assembly (`reachable_otherwise`) call routines with arguments this pass does not see.
    let isr: HashSet<FuncId> = p.isrs.iter().map(|(f, _)| *f).chain(reachable_otherwise(p)).collect();
    let saved = saved_funcs(p);
    let mut changed = false;
    for fi in 0..p.funcs.len() {
        let func = &p.funcs[fi];
        if isr.contains(&fi) || all.faddr.contains(&fi) || per[fi].asm || saved.contains(&fi) || func.reg {
            continue;
        }
        let Some(sites) = all.sites.get(&fi) else { continue };
        if sites.is_empty() {
            continue;
        }
        for &pv in &p.funcs[fi].params.clone() {
            let var = &p.vars[pv];
            // (Stores through the pointer, and its address passed on as `Addr(Ptr(pv))`, are what the rewrite turns
            // into the global; a store to the pointer itself or its own address is still there afterwards.)
            let c_pointer = !var.by_ref && var.bytes == 2 && matches!(var.ty, Ty::Int(16, _));
            if var.kind != VarKind::Param || !(var.by_ref || c_pointer) || var.volatile || matches!(var.ty, Ty::Str(_)) {
                continue;
            }
            // The one address every call passes.
            let mut target: Option<Ex> = None;
            let mut ok = true;
            for site in sites {
                let arg = site
                    .iter()
                    .find(|(pl, _)| matches!(pl.base, Base::Var(v) if v == pv) && pl.off == 0 && pl.bit.is_none() && pl.idx.is_none());
                match arg {
                    Some((_, e @ Ex { k: ExK::Addr(a), .. }))
                        if a.idx.is_none()
                            && a.bit.is_none()
                            && a.dbit.is_none()
                            && matches!(a.base, Base::Var(g) if p.vars[g].kind == VarKind::Global && !p.vars[g].by_ref) =>
                    {
                        match &target {
                            None => target = Some(e.clone()),
                            Some(t) if t == e => {}
                            _ => ok = false,
                        }
                    }
                    _ => ok = false,
                }
                if !ok {
                    break;
                }
            }
            let Some(target) = target.filter(|_| ok) else { continue };
            let ExK::Addr(tp) = &target.k else { continue };
            let (Base::Var(g), base_off) = (tp.base.clone(), tp.off) else { continue };
            // A plain 16-bit parameter is a pointer only if something is reached through it.
            if c_pointer && (base_off != 0 || !p.vars[g].volatile || !through(&p.funcs[fi].body, pv)) {
                continue;
            }
            let mut body = p.funcs[fi].body.clone();
            let retarget = |pl: &mut Place| {
                if pl.base == Base::Ptr(pv) {
                    pl.base = Base::Var(g);
                    pl.off += base_off;
                }
            };
            m_block(&mut body, &mut |e: &mut Ex| match &mut e.k {
                ExK::Load(pl)
                    if pl.base == Base::Var(pv)
                        && pl.off == 0
                        && pl.bit.is_none()
                        && pl.idx.is_none()
                        && pl.dbit.is_none()
                        && e.w == target.w =>
                {
                    *e = target.clone();
                }
                ExK::Load(pl) | ExK::Addr(pl) => retarget(pl),
                _ => {}
            });
            stmt_places(&mut body, &mut |pl: &mut Place| retarget(pl), &mut |_| {});
            let after = scan(&body);
            if after.read.contains(&pv)
                || after.written.contains(&pv)
                || after.addr.contains(&pv)
                || after.raw.contains(&pv)
                || after.ptr_stmt.contains(&pv)
                || after.ptr_written.contains(&pv)
            {
                continue;
            }
            p.funcs[fi].body = body;
            changed = true;
        }
    }
    changed
}

/// A `ByRef` string parameter that every caller sets to a string literal (and the routine only
/// reads) becomes a Word offset into one table of those literals in program memory: no RAM
/// copies, and the routine reads the text with `TBLRD`.
fn specialize_literals(p: &mut Program) -> bool {
    let mut all = Facts::default();
    let mut per: Vec<Facts> = Vec::new();
    for f in &p.funcs {
        per.push(scan(&f.body));
    }
    for (_, body) in all_bodies(p) {
        w_block(&mut all, body);
    }
    // The text of each literal is the argument of its start-up copy; one with no copy is empty.
    let mut text: HashMap<VarId, Vec<u8>> = HashMap::new();
    for s in &p.main.body {
        if let St::StrSet { dst, parts, .. } = &s.st
            && let Base::Var(v) = dst.base
            && let [StrSrc::Lit(b)] = parts.as_slice()
            && p.vars[v].name == "(string literal)"
        {
            text.insert(v, b.clone());
        }
    }
    // Entered from outside the call graph the pass sees: handlers, routines C calls, and routines raw assembly
    // calls (`reachable_otherwise`) with arguments this pass does not see.
    let isr: HashSet<FuncId> = p.isrs.iter().map(|(f, _)| *f).chain(reachable_otherwise(p)).collect();
    let saved = saved_funcs(p);
    let mut changed = false;
    for fi in 0..p.funcs.len() {
        if isr.contains(&fi) || all.faddr.contains(&fi) || per[fi].asm || saved.contains(&fi) {
            continue;
        }
        let Some(sites) = all.sites.get(&fi) else { continue };
        for &pv in &p.funcs[fi].params.clone() {
            let var = &p.vars[pv];
            if !var.by_ref
                || !matches!(var.ty, Ty::Str(_))
                || !per[fi].read.contains(&pv)
                || per[fi].ptr_stmt.contains(&pv)
                || per[fi].raw.contains(&pv)
                || per[fi].addr.contains(&pv)
            {
                continue;
            }
            let mut lits: Vec<VarId> = Vec::new();
            let mut ok = true;
            for site in sites {
                let arg = site.iter().find(|(pl, _)| matches!(pl.base, Base::Var(v) if v == pv));
                match arg {
                    Some((_, Ex { k: ExK::Addr(a), .. })) if a.off == 0 && a.idx.is_none() => match a.base {
                        Base::Var(l) if p.vars[l].name == "(string literal)" => {
                            if !lits.contains(&l) {
                                lits.push(l);
                            }
                        }
                        _ => ok = false,
                    },
                    _ => ok = false,
                }
            }
            // The offsets must fit the Word the parameter becomes.
            let mut table: Vec<u8> = Vec::new();
            let mut offset: HashMap<VarId, u32> = HashMap::new();
            for &l in &lits {
                offset.insert(l, table.len() as u32);
                table.extend(text.get(&l).cloned().unwrap_or_default());
                table.push(0);
            }
            if !ok || lits.is_empty() || table.len() > 0xFFFF {
                continue;
            }
            let f = p.flash.len();
            // The first `__SLIT` name not taken yet.
            let asm = (0..).map(|n| format!("__SLIT{n}")).find(|a| p.flash.iter().all(|t| &t.asm != a)).unwrap();
            p.flash.push(FlashObj { asm, bytes: table, alias: None, relocs: Vec::new(), held: Vec::new(), packed: false });
            m_block(&mut p.funcs[fi].body, &mut |e: &mut Ex| {
                if let ExK::Load(pl) = &mut e.k
                    && matches!(pl.base, Base::Ptr(v) if v == pv)
                {
                    pl.base = Base::Flash(f);
                    let at = Place { base: Base::Var(pv), off: 0, bit: None, idx: None, dbit: None, ty: WORD };
                    let at = Ex::new(ExK::Load(at), 16, false);
                    let sum = match pl.idx.take() {
                        Some(i) => Ex::new(ExK::Bin(BinKind::Add, Box::new(at), Box::new(conv16(*i))), 16, false),
                        None => at,
                    };
                    pl.idx = Some(Box::new(sum));
                }
            });
            // Callers pass the literal's offset in the table.
            let vars = &p.vars;
            let _ = vars;
            for (_, body) in all_bodies(p) {
                m_block(body, &mut |e: &mut Ex| {
                    if let ExK::Call(g, args) = &mut e.k
                        && *g == fi
                    {
                        set_offsets(args, pv, &offset);
                    }
                });
                retain_stmts(body, &mut |s: &mut S| {
                    if let St::Call(g, args) = &mut s.st
                        && *g == fi
                    {
                        set_offsets(args, pv, &offset);
                    }
                    true
                });
            }
            let var = &mut p.vars[pv];
            var.by_ref = false;
            var.ty = WORD;
            var.bytes = 2;
            changed = true;
        }
    }
    changed
}

/// A `ByRefConst` array parameter that every caller sets to a whole constant array (`Draw(Font)`) reads the table
/// in program memory with `TBLRD` instead of its RAM copy: the parameter becomes a Word offset into the table,
/// and the start-up copy goes once nothing else passes that array by reference. When the callers pass different
/// tables, they are copied into one (at most 64 KB) and become views of it (`FlashObj::alias`), so their other reads
/// stay as they are.
/// Only a parameter the routine reads in expressions: one passed on, stored through, used at statement level or
/// whose address is taken keeps its RAM copy. Its `Bound` length (offset 2) stays as it is.
fn specialize_const_arrays(p: &mut Program) -> bool {
    let mut all = Facts::default();
    let mut per: Vec<Facts> = Vec::new();
    for f in &p.funcs {
        per.push(scan(&f.body));
    }
    for (_, body) in all_bodies(p) {
        w_block(&mut all, body);
    }
    // The table behind each RAM copy, as (table, offset): the source of its start-up copy (`flash_copy`). A table
    // merged before (on an earlier round) is a view: it is taken as its place in the merged table, so a later merge
    // takes in that whole table instead of a second copy of its bytes.
    let mut table_of: HashMap<VarId, (usize, u32)> = HashMap::new();
    for s in &p.main.body {
        if let St::Copy { dst, src, bytes } = &s.st
            && let (Base::Var(v), Base::Flash(f)) = (&dst.base, &src.base)
            && dst.off == 0
            && dst.idx.is_none()
            && src.idx.is_none()
            && dst.bit.is_none()
            && src.bit.is_none()
            && p.vars[*v].name == "(constant array)"
            && p.vars[*v].bytes == *bytes
        {
            let (f, off) = p.flash[*f].alias.map_or((*f, src.off), |(m, o)| (m, o + src.off));
            table_of.insert(*v, (f, off));
        }
    }
    if table_of.is_empty() {
        return false;
    }
    // Entered from outside the call graph the pass sees, as in `specialize_literals`.
    let isr: HashSet<FuncId> = p.isrs.iter().map(|(f, _)| *f).chain(reachable_otherwise(p)).collect();
    let saved = saved_funcs(p);
    let mut changed = false;
    for fi in 0..p.funcs.len() {
        if isr.contains(&fi) || all.faddr.contains(&fi) || per[fi].asm || saved.contains(&fi) {
            continue;
        }
        let Some(sites) = all.sites.get(&fi) else { continue };
        if sites.is_empty() {
            continue;
        }
        for &pv in &p.funcs[fi].params.clone() {
            let var = &p.vars[pv];
            let f = &per[fi];
            if var.kind != VarKind::Param
                || !var.by_ref
                || var.volatile
                || !matches!(var.ty, Ty::Array(..))
                || !f.read.contains(&pv)
                || f.ptr_stmt.contains(&pv)
                || f.ptr_written.contains(&pv)
                || f.addr.contains(&pv)
                || f.written.contains(&pv)
            {
                continue;
            }
            // The tables every call passes (through their RAM copies), in the order first seen.
            let mut slices: Vec<(usize, u32)> = Vec::new();
            let mut ok = true;
            for site in sites {
                let arg = site.iter().find(|(pl, _)| matches!(pl.base, Base::Var(v) if v == pv) && pl.off == 0);
                match arg {
                    Some((_, Ex { k: ExK::Addr(a), .. })) if a.off == 0 && a.idx.is_none() && a.bit.is_none() && a.dbit.is_none() => {
                        match a.base {
                            Base::Var(l) if table_of.contains_key(&l) => {
                                let t = table_of[&l];
                                if !slices.contains(&t) {
                                    slices.push(t);
                                }
                            }
                            _ => ok = false,
                        }
                    }
                    _ => ok = false,
                }
                if !ok {
                    break;
                }
            }
            if !ok || slices.is_empty() {
                continue;
            }
            let mut tables: Vec<usize> = Vec::new();
            for &(t, _) in &slices {
                if !tables.contains(&t) {
                    tables.push(t);
                }
            }
            // The parameter's own value may be read only for its length (`Bound`, offset 2).
            let mut body = p.funcs[fi].body.clone();
            let mut bad = false;
            let mut check = |pl: &Place| {
                if pl.base == Base::Var(pv) && pl.off != 2 {
                    bad = true;
                }
            };
            m_block(&mut body, &mut |e: &mut Ex| {
                if let ExK::Load(pl) | ExK::Addr(pl) = &e.k {
                    check(pl);
                }
            });
            stmt_places(&mut body, &mut |pl: &mut Place| check(pl), &mut |_| {});
            if bad {
                continue;
            }
            // A routine that reads the parameter only for `Bound` needs no table: its callers pass 0 and nothing merges.
            let mut reads = false;
            m_block(&mut body, &mut |e: &mut Ex| reads |= matches!(&e.k, ExK::Load(pl) if pl.base == Base::Ptr(pv)));
            if !reads {
                tables.truncate(1);
            }
            let total: usize = tables.iter().map(|&t| p.flash[t].bytes.len()).sum();
            if total > 0xFFFF {
                continue;
            }
            // Reads through the pointer read the table at the offset the parameter now holds.
            let target = if tables.len() == 1 { tables[0] } else { p.flash.len() };
            let mut left = false;
            m_block(&mut body, &mut |e: &mut Ex| {
                if let ExK::Load(pl) = &mut e.k
                    && pl.base == Base::Ptr(pv)
                {
                    pl.base = Base::Flash(target);
                    let at =
                        Ex::new(ExK::Load(Place { base: Base::Var(pv), off: 0, bit: None, idx: None, dbit: None, ty: WORD }), 16, false);
                    let sum = match pl.idx.take() {
                        Some(i) => Ex::new(ExK::Bin(BinKind::Add, Box::new(at), Box::new(conv16(*i))), 16, false),
                        None => at,
                    };
                    pl.idx = Some(Box::new(sum));
                }
            });
            m_block(&mut body, &mut |e: &mut Ex| {
                if let ExK::Load(pl) | ExK::Addr(pl) = &e.k
                    && pl.base == Base::Ptr(pv)
                {
                    left = true;
                }
            });
            stmt_places(&mut body, &mut |pl: &mut Place| left |= pl.base == Base::Ptr(pv), &mut |_| {});
            if left {
                continue;
            }
            p.funcs[fi].body = body;
            if tables.len() > 1 {
                // The tables become views of the merged one: their own reads (direct ones, or through another
                // routine's offset into a table merged before) stay as they are, with their own sizes.
                let mut data: Vec<u8> = Vec::new();
                let mut at: HashMap<usize, u32> = HashMap::new();
                for &t in &tables {
                    at.insert(t, data.len() as u32);
                    data.extend_from_slice(&p.flash[t].bytes);
                }
                let asm = (0..).map(|n| format!("__CAT{n}")).find(|a| p.flash.iter().all(|f| &f.asm != a)).unwrap();
                for f in &mut p.flash {
                    // A view of a table merged now (a merged table merged again) moves on to the new one.
                    let o = match f.alias {
                        Some((u, s)) => at.get(&u).map(|&o| o + s),
                        None => None,
                    };
                    if let Some(o) = o {
                        f.alias = Some((target, o));
                        f.asm = format!("{asm}+{o}");
                    }
                }
                for (&t, &o) in &at {
                    p.flash[t].alias = Some((target, o));
                    p.flash[t].asm = if o == 0 { asm.clone() } else { format!("{asm}+{o}") };
                }
                p.flash.push(FlashObj { asm, bytes: data, alias: None, relocs: Vec::new(), held: Vec::new(), packed: false });
                for t in table_of.values_mut() {
                    if let Some(&o) = at.get(&t.0) {
                        *t = (target, t.1 + o);
                    }
                }
            }
            // Callers pass the offset of their table instead of the address of its RAM copy.
            let set = |args: &mut [(Place, Ex)]| {
                for (pl, e) in args {
                    if matches!(pl.base, Base::Var(v) if v == pv)
                        && pl.off == 0
                        && let ExK::Addr(a) = &e.k
                        && let Base::Var(l) = a.base
                        && let Some(&(_, o)) = table_of.get(&l)
                    {
                        let o = if reads { o } else { 0 };
                        pl.ty = WORD;
                        *e = Ex::konst(o, 16, false);
                    }
                }
            };
            for (_, body) in all_bodies(p) {
                each_call(body, &mut |g, args| {
                    if *g == fi {
                        set(args);
                    }
                });
                m_block(body, &mut |e: &mut Ex| {
                    if let ExK::Call(g, args) = &mut e.k
                        && *g == fi
                    {
                        set(args);
                    }
                });
            }
            let var = &mut p.vars[pv];
            var.by_ref = false;
            var.ty = if var.bytes == 4 { Ty::Array(Box::new(WORD), 2) } else { WORD };
            changed = true;
        }
    }
    if changed {
        // A RAM copy nothing reads any more loses its start-up copy, and with it its RAM.
        let copy_of = |s: &S| match &s.st {
            St::Copy { dst, .. } => match dst.base {
                Base::Var(v) if table_of.contains_key(&v) && dst.off == 0 => Some(v),
                _ => None,
            },
            _ => None,
        };
        let mut rest = Facts::default();
        for f in &p.funcs {
            w_block(&mut rest, &f.body);
        }
        for s in &p.main.body {
            if copy_of(s).is_none() {
                w_block(&mut rest, std::slice::from_ref(s));
            }
        }
        p.main.body.retain(|s| copy_of(s).is_none_or(|v| rest.read.contains(&v) || rest.addr.contains(&v) || rest.written.contains(&v)));
    }
    changed
}

fn conv16(e: Ex) -> Ex {
    if e.w == 16 && !e.signed { e } else { Ex::new(ExK::Conv(Box::new(e)), 16, false) }
}

fn set_offsets(args: &mut [(Place, Ex)], pv: VarId, offset: &HashMap<VarId, u32>) {
    for (pl, e) in args {
        if matches!(pl.base, Base::Var(v) if v == pv)
            && let ExK::Addr(a) = &e.k
            && let Base::Var(l) = a.base
            && let Some(&o) = offset.get(&l)
        {
            pl.ty = WORD;
            *e = Ex::konst(o, 16, false);
        }
    }
}

// ---- range checks --------------------------------------------------------------------------------

/// Whether evaluating `e` twice gives the same value and has no effect: loads of ordinary variables
/// (also with an index), no call, no device register, nothing `Volatile`.
fn repeatable(e: &Ex, vars: &[Var]) -> bool {
    match &e.k {
        ExK::Const(_) => true,
        ExK::Load(p) => {
            let base_ok = match p.base {
                Base::Var(v) | Base::Ptr(v) => !vars[v].volatile,
                Base::Flash(_) => true,
                Base::Abs { .. } | Base::FlashNext(_) => false,
            };
            base_ok && p.dbit.is_none() && p.idx.as_ref().is_none_or(|i| repeatable(i, vars))
        }
        ExK::Neg(x) | ExK::Com(x) | ExK::Conv(x) => repeatable(x, vars),
        ExK::Bin(_, a, b) => repeatable(a, vars) && repeatable(b, vars),
        _ => false,
    }
}

/// `x <relation> constant` as (x, relation with x on the left, constant as a number, signed, width).
fn cmp_const(e: &Ex) -> Option<(&Ex, CmpKind, i64, bool, u8)> {
    let ExK::Cmp(k, a, b) = &e.k else { return None };
    if a.w != b.w {
        return None;
    }
    if a.signed != b.signed {
        return None;
    }
    let s = a.signed;
    match (a.as_const(), b.as_const()) {
        (None, Some(c)) => Some((a, *k, as_i64(c, b.w, s), s, a.w)),
        (Some(c), None) => Some((b, k.swap(), as_i64(c, a.w, s), s, a.w)),
        _ => None,
    }
}

/// `lo <= x` and `x <= hi` from two comparisons of the same `x`, in either order, as the range (lo, hi).
fn range_of(l: &Ex, r: &Ex, vars: &[Var]) -> Option<(Ex, i64, i64, bool)> {
    let (x1, k1, c1, s1, w1) = cmp_const(l)?;
    let (x2, k2, c2, s2, w2) = cmp_const(r)?;
    if x1 != x2 || s1 != s2 || w1 != w2 || w1 > 32 || !repeatable(x1, vars) {
        return None;
    }
    let low = |k: CmpKind, c: i64| match k {
        CmpKind::Ge => Some(c),
        CmpKind::Gt => Some(c + 1),
        _ => None,
    };
    let high = |k: CmpKind, c: i64| match k {
        CmpKind::Le => Some(c),
        CmpKind::Lt => Some(c - 1),
        _ => None,
    };
    let (lo, hi) = match (low(k1, c1), high(k2, c2)) {
        (Some(lo), Some(hi)) => (lo, hi),
        _ => (low(k2, c2)?, high(k1, c1)?),
    };
    let (min, max) = if s1 { (-(1i64 << (w1 - 1)), (1i64 << (w1 - 1)) - 1) } else { (0, (1i64 << w1) - 1) };
    if lo > hi || lo < min || hi > max {
        return None;
    }
    Some((x1.clone(), lo, hi, s1))
}

/// `x >= lo And x <= hi` is `x - lo <= hi - lo` compared unsigned, and `x < lo Or x > hi` its opposite: one
/// load of `x` and one comparison instead of two of each (`cmd(i) < 48 Or cmd(i) > 57`).
fn range_check(e: &mut Ex, vars: &[Var]) -> bool {
    let (inside, l, r) = match &e.k {
        ExK::AndAlso(l, r) => (true, l, r),
        ExK::OrElse(l, r) => (false, l, r),
        _ => return false,
    };
    let (negate_l, negate_r);
    let (l2, r2);
    if inside {
        (l2, r2) = ((**l).clone(), (**r).clone());
    } else {
        // Not(Not a And Not b): turn each outside test into its opposite.
        let neg = |x: &Ex| -> Option<Ex> {
            let ExK::Cmp(k, a, b) = &x.k else { return None };
            Some(Ex::new(ExK::Cmp(k.negate(), a.clone(), b.clone()), x.w, x.signed))
        };
        negate_l = neg(l);
        negate_r = neg(r);
        let (Some(a), Some(b)) = (negate_l, negate_r) else { return false };
        (l2, r2) = (a, b);
    }
    let Some((x, lo, hi, s)) = range_of(&l2, &r2, vars) else { return false };
    let w = x.w;
    let rel = |k: CmpKind, a: Ex, b: Ex| Ex::boolean(ExK::Cmp(k, Box::new(a), Box::new(b)));
    *e = if lo == hi {
        rel(if inside { CmpKind::Eq } else { CmpKind::Ne }, x, Ex::konst(lo as u32, w, s))
    } else {
        let shifted = if lo == 0 && !s {
            x
        } else {
            Ex::new(ExK::Bin(BinKind::Sub, Box::new(x), Box::new(Ex::konst(lo as u32, w, false))), w, false)
        };
        rel(if inside { CmpKind::Le } else { CmpKind::Gt }, shifted, Ex::konst((hi - lo) as u32, w, false))
    };
    true
}

fn range_checks(p: &mut Program) -> bool {
    let vars = p.vars.clone();
    let mut changed = false;
    for (_, body) in all_bodies(p) {
        m_block(body, &mut |e: &mut Ex| changed |= range_check(e, &vars));
    }
    changed
}

/// Replaces the loads of the variables in `env` by their values and folds.
fn subst_known(e: &mut Ex, env: &HashMap<VarId, u32>, vars: &[Var]) -> bool {
    let mut hit = false;
    m_ex(e, &mut |x: &mut Ex| {
        if let ExK::Load(pl) = &x.k
            && let Some(v) = whole_var(pl, vars)
            && let Some(&k) = env.get(&v)
            && x.w == pl.width()
        {
            *x = Ex::konst(k, x.w, x.signed);
            hit = true;
        } else if let ExK::Load(pl) = &x.k
            && let Some((v, sh)) = byte_part(pl, vars)
            && let Some(&k) = env.get(&v)
            && x.w == 8
        {
            *x = Ex::konst((k >> sh) & 0xFF, 8, x.signed);
            hit = true;
        }
        fold(x);
    });
    hit
}

/// The value of `e` when every variable it loads is in `env`.
fn eval_known(e: &Ex, env: &HashMap<VarId, u32>, vars: &[Var]) -> Option<u32> {
    if e.has_call() {
        return None;
    }
    let mut c = e.clone();
    subst_known(&mut c, env, vars);
    c.as_const()
}

/// How a statement list ended when run at compile time.
#[derive(PartialEq)]
enum Flow {
    Next,
    Break,
    Continue,
    /// `Return` (`Exit` in a routine), when the run is of a whole routine body.
    Ret,
}

/// Compile-time run of a statement list over constant locals (see [`fold_loop`]).
struct Sim<'a> {
    env: HashMap<VarId, u32>,
    written: Vec<VarId>,
    vars: &'a [Var],
    tracked: &'a dyn Fn(VarId) -> bool,
    fuel: u32,
    /// The statements are a whole routine body, so a `Return` ends the run.
    ret_ok: bool,
}

impl Sim<'_> {
    fn set(&mut self, pl: &Place, val: u32) -> Option<()> {
        let v = whole_var(pl, self.vars)?;
        if !(self.tracked)(v) {
            return None;
        }
        self.env.insert(v, val & mask(pl.width()));
        if !self.written.contains(&v) {
            self.written.push(v);
        }
        Some(())
    }

    fn block(&mut self, b: &[S]) -> Option<Flow> {
        for s in b {
            self.fuel = self.fuel.checked_sub(1)?;
            match &s.st {
                St::Assign(pl, e) if e.w == pl.width() => {
                    let k = eval_known(e, &self.env, self.vars)?;
                    self.set(pl, k)?;
                }
                St::Add(pl, k) => {
                    let v = whole_var(pl, self.vars)?;
                    let old = *self.env.get(&v)?;
                    self.set(pl, old.wrapping_add(*k))?;
                }
                St::Clear(pl) => self.set(pl, 0)?,
                St::If(arms, other) => {
                    let mut chosen: &[S] = other;
                    for (c, blk) in arms {
                        if eval_known(c, &self.env, self.vars)? != 0 {
                            chosen = blk;
                            break;
                        }
                    }
                    let f = self.block(chosen)?;
                    if f != Flow::Next {
                        return Some(f);
                    }
                }
                St::While(c, body) => {
                    if self.looping(c, body)? == Flow::Ret {
                        return Some(Flow::Ret);
                    }
                }
                St::Return if self.ret_ok => return Some(Flow::Ret),
                St::Break => return Some(Flow::Break),
                St::Continue => return Some(Flow::Continue),
                _ => return None,
            }
        }
        Some(Flow::Next)
    }

    /// Runs a `While`: `Flow::Ret` when its body returned, else `Flow::Next`.
    fn looping(&mut self, c: &Ex, body: &[S]) -> Option<Flow> {
        loop {
            self.fuel = self.fuel.checked_sub(1)?;
            if eval_known(c, &self.env, self.vars)? == 0 {
                return Some(Flow::Next);
            }
            match self.block(body)? {
                Flow::Break => return Some(Flow::Next),
                Flow::Ret => return Some(Flow::Ret),
                Flow::Next | Flow::Continue => {}
            }
        }
    }
}

/// A `While` whose condition and body only read and write constant locals is run by the compiler: it
/// becomes an assignment of the final value of every variable it wrote (and nothing at all when it
/// runs no pass), so `I2cInit` finds its baud divider at compile time instead of adding in a loop.
/// Gives up (None) for anything it cannot follow, or for a loop that needs more than a few thousand steps.
fn fold_loop(
    c: &Ex,
    body: &[S],
    known: &HashMap<VarId, u32>,
    vars: &[Var],
    tracked: &dyn Fn(VarId) -> bool,
    span: crate::diag::Span,
) -> Option<Vec<S>> {
    let mut sim = Sim { env: known.clone(), written: Vec::new(), vars, tracked, fuel: 20_000, ret_ok: false };
    if sim.looping(c, body)? != Flow::Next {
        return None;
    }
    let out = sim
        .written
        .iter()
        .map(|&v| {
            let pl = Place { base: Base::Var(v), off: 0, bit: None, idx: None, dbit: None, ty: vars[v].ty.clone() };
            let e = Ex::konst(sim.env[&v], pl.width(), pl.signed());
            S { st: St::Assign(pl, e), span }
        })
        .collect();
    Some(out)
}

/// A call with constant arguments of a routine that only computes (its body reads and writes nothing but its own
/// parameters, locals and `Result`, with `If`, `While` and `Exit`) is run by the compiler and becomes its value:
/// `PinOk(19)` in `I2cInit` is `True`, so the pin check folds away and the stores after it are no longer behind an
/// `Exit`. Anything the run cannot follow (another call, a device register, a global, a loop of more than a few
/// thousand steps), or a `NoInline` routine, leaves the call as it is.
fn eval_pure_calls(p: &mut Program) -> bool {
    let vars = p.vars.clone();
    let mut bodies: HashMap<FuncId, Vec<S>> = HashMap::new();
    for (i, f) in p.funcs.iter().enumerate() {
        let Some(r) = f.result else { continue };
        // `NoInline` keeps the call as written (as in `const_result_calls`).
        if f.reg || f.no_inline || p.isrs.iter().any(|(h, _)| *h == i) {
            continue;
        }
        let own = |v: VarId| vars[v].owner == Some(i) && !vars[v].volatile && !vars[v].by_ref;
        if !own(r)
            || !f.params.iter().all(|&v| own(v) && vars[v].kind == VarKind::Param)
            || crate::ir::has_jump_target(&f.body)
            || scan(&f.body).asm
        {
            continue;
        }
        bodies.insert(i, f.body.clone());
    }
    if bodies.is_empty() {
        return false;
    }
    let params: HashMap<FuncId, (Vec<VarId>, VarId)> =
        bodies.keys().map(|&f| (f, (p.funcs[f].params.clone(), p.funcs[f].result.unwrap()))).collect();
    let mut memo: HashMap<(FuncId, Vec<u32>), Option<u32>> = HashMap::new();
    let mut changed = false;
    let mut run = |f: FuncId, args: &[(Place, Ex)]| -> Option<u32> {
        let (ps, r) = &params[&f];
        let mut env: HashMap<VarId, u32> = HashMap::new();
        for (pl, e) in args {
            let v = whole_var(pl, &vars)?;
            if !ps.contains(&v) || e.w != pl.width() {
                return None;
            }
            env.insert(v, e.as_const()? & mask(pl.width()));
        }
        if ps.iter().any(|v| !env.contains_key(v)) {
            return None;
        }
        let key = (f, ps.iter().map(|v| env[v]).collect::<Vec<_>>());
        if let Some(v) = memo.get(&key) {
            return *v;
        }
        for (v, var) in vars.iter().enumerate() {
            if var.owner == Some(f)
                && var.kind == VarKind::Local
                && let Some(k) = var.init
            {
                env.insert(v, k & mask((var.bytes * 8).min(32) as u8));
            }
        }
        let tracked = |v: VarId| {
            vars[v].owner == Some(f)
                && !vars[v].volatile
                && !vars[v].by_ref
                && matches!(vars[v].kind, VarKind::Local | VarKind::Param | VarKind::Result | VarKind::Hidden)
        };
        let mut sim = Sim { env, written: Vec::new(), vars: &vars, tracked: &tracked, fuel: 20_000, ret_ok: true };
        let out = match sim.block(&bodies[&f]) {
            Some(Flow::Next | Flow::Ret) => sim.env.get(r).copied(),
            _ => None,
        };
        memo.insert(key, out);
        out
    };
    for (_, body) in all_bodies(p) {
        m_block(body, &mut |e: &mut Ex| {
            if let ExK::Call(f, args) = &e.k
                && params.contains_key(f)
                && e.w as u32 == vars[params[f].1].bytes * 8
                && let Some(v) = run(*f, args)
            {
                *e = Ex::konst(v, e.w, e.signed);
                changed = true;
            }
        });
    }
    changed
}

/// How often each variable is read and written, over the whole program.
struct Cnt {
    reads: HashMap<VarId, u32>,
    writes: HashMap<VarId, u32>,
}

impl Visit for Cnt {
    fn ex(&mut self, e: &Ex) {
        if let ExK::Load(pl) | ExK::Addr(pl) = &e.k {
            let n = if matches!(e.k, ExK::Addr(_)) { 100 } else { 1 };
            if let Base::Var(v) | Base::Ptr(v) = pl.base {
                *self.reads.entry(v).or_default() += n;
            }
        }
    }
    fn place(&mut self, pl: &Place, a: Acc) {
        match pl.base {
            Base::Var(v) => {
                if a != Acc::Read {
                    *self.writes.entry(v).or_default() += 1;
                }
                if a != Acc::Write {
                    *self.reads.entry(v).or_default() += 1;
                }
            }
            Base::Ptr(v) => *self.reads.entry(v).or_default() += 1,
            _ => {}
        }
    }
}

/// The front end lowers `a && b`, where `b` needs statements before it (a pointer dereference), to a flag: `T = a;
/// if (T) { ...; T = b; }` and then a test of `T`. When `T` is only that, the tests nest instead:
/// `if (a) { ...; if (b) { Y } }`, or with the negated test `if (a) { ...; if (!b) { Y } } else { Y }` for a short `Y`
/// (a `break`, a `return`, a jump).
fn thread_flags(p: &mut Program) -> bool {
    let vars = p.vars.clone();
    let mut cnt = Cnt { reads: HashMap::new(), writes: HashMap::new() };
    let mut addr = HashSet::new();
    for (_, body) in all_bodies(p) {
        w_block(&mut cnt, body);
        addr.extend(scan(body).addr);
    }
    let flag = |v: VarId| {
        vars[v].name == "(temporary)"
            && vars[v].kind == VarKind::Hidden
            && !vars[v].volatile
            && !vars[v].by_ref
            && !addr.contains(&v)
            && vars[v].bytes == 1
            && cnt.reads.get(&v) == Some(&2)
            && cnt.writes.get(&v) == Some(&2)
    };
    fn is(e: &Ex, t: VarId) -> bool {
        matches!(&e.k, ExK::Load(pl) if pl.base == Base::Var(t) && pl.idx.is_none() && pl.off == 0 && pl.dbit.is_none() && pl.bit.is_none())
    }
    fn short(y: &[S]) -> bool {
        y.len() <= 2
            && y.iter().all(|s| {
                matches!(s.st, St::Break | St::Continue | St::Return | St::Goto(_))
                    || matches!(&s.st, St::Assign(p, e) if p.idx.is_none() && matches!(e.k, ExK::Const(_) | ExK::Load(_)))
            })
    }
    fn block(b: &mut Vec<S>, flag: &dyn Fn(VarId) -> bool) -> bool {
        let mut changed = false;
        let mut i = 0;
        while i + 2 < b.len() {
            let t = match &b[i].st {
                St::Assign(Place { base: Base::Var(v), idx: None, off: 0, .. }, _) if flag(*v) => *v,
                _ => {
                    i += 1;
                    continue;
                }
            };
            // `T = c1`, `if (T) { blk; T = c2 }`, `if (T) { Y }` or `if (!T) { Y }`
            let shape = match (&b[i + 1].st, &b[i + 2].st) {
                (St::If(a1, o1), St::If(a2, o2)) if a1.len() == 1 && a2.len() == 1 && o1.is_empty() && o2.is_empty() && is(&a1[0].0, t) => {
                    let neg = match &a2[0].0.k {
                        ExK::NotB(x) if is(x, t) => Some(true),
                        _ if is(&a2[0].0, t) => Some(false),
                        _ => None,
                    };
                    match (neg, a1[0].1.last()) {
                        (Some(neg), Some(S { st: St::Assign(pl, _), .. }))
                            if pl.base == Base::Var(t)
                                && !has_jump_target(&a1[0].1)
                                && !has_jump_target(&a2[0].1)
                                && (!neg || short(&a2[0].1)) =>
                        {
                            Some(neg)
                        }
                        _ => None,
                    }
                }
                _ => None,
            };
            let Some(neg) = shape else {
                i += 1;
                continue;
            };
            let (St::Assign(_, c1), St::If(mut a1, _), St::If(mut a2, _)) = (b[i].st.clone(), b[i + 1].st.clone(), b[i + 2].st.clone())
            else {
                unreachable!()
            };
            let (_, mut blk) = a1.remove(0);
            let Some(S { st: St::Assign(_, c2), span: sp2 }) = blk.pop() else { unreachable!() };
            // the flag is a byte: a wider value is cut to it, and its test is not the test of the whole value
            if c1.w != 8 || c2.w != 8 {
                i += 1;
                continue;
            }
            let (_, y) = a2.remove(0);
            let sp = b[i + 2].span;
            let test = if neg { not_ex(c2) } else { c2 };
            blk.push(S { st: St::If(vec![(test, y.clone())], Vec::new()), span: sp2 });
            let other = if neg { y } else { Vec::new() };
            let new = S { st: St::If(vec![(c1, blk)], other), span: sp };
            b.splice(i..i + 3, [new]);
            changed = true;
        }
        for s in b.iter_mut() {
            for sub in blocks_mut(&mut s.st) {
                changed |= block(sub, flag);
            }
        }
        changed
    }
    let mut changed = false;
    for (_, body) in all_bodies(p) {
        if body.iter().any(|s| matches!(s.st, St::Asm(_))) {
            continue;
        }
        changed |= block(body, &flag);
    }
    changed
}

/// The negation of a Boolean expression.
fn not_ex(e: Ex) -> Ex {
    match e.k {
        ExK::Cmp(k, a, b) => Ex::new(ExK::Cmp(k.negate(), a, b), 8, false),
        ExK::NotB(x) => *x,
        k => Ex::new(ExK::NotB(Box::new(Ex { k, ..e })), 8, false),
    }
}

/// PIC18: a table seek takes the sum of a pointer and an offset itself, where the front end's temporary for it is read by
/// nothing else. Once the width of every pointer is settled (`narrow_bytes` looks for the sums in variables of their own).
pub fn fold_seek_sums(p: &mut Program) {
    p.seek_sum = true;
    while forward_temps(p) {}
    p.seek_sum = false;
}

/// A temporary the front end made for a value (`(temporary)`, written once and read once, the read in the statement
/// right after the write) is replaced by the value there: the write goes. A pointer to program or data memory that is
/// a base plus an index, `T = P + k; ... *T`, is read as the place `*(P + k)` instead.
///
/// The statement after the write may only be an assignment to a variable, a seek of the table pointer or a call with that
/// one argument, with no other call in it, and the value may read only variables whose address is not taken and that are not volatile: nothing between the
/// write and the read can change what it reads.
fn forward_temps(p: &mut Program) -> bool {
    // an expression that reads variables only, so that it can be evaluated later
    fn movable(e: &Ex, vars: &[Var], addr: &HashSet<VarId>) -> bool {
        match &e.k {
            ExK::Const(_) | ExK::FuncAddr(_) | ExK::FlashAddr(..) => true,
            ExK::Load(pl) => {
                matches!(pl.base, Base::Var(v) if !vars[v].volatile && !vars[v].by_ref && !addr.contains(&v))
                    && pl.idx.is_none()
                    && pl.dbit.is_none()
            }
            ExK::Neg(x) | ExK::Com(x) | ExK::Conv(x) | ExK::NotB(x) | ExK::Abs(x) => movable(x, vars, addr),
            ExK::Bin(_, a, b) | ExK::Cmp(_, a, b) => movable(a, vars, addr) && movable(b, vars, addr),
            _ => false,
        }
    }
    fn has_call(e: &Ex) -> bool {
        let mut c = false;
        m_ex(&mut e.clone(), &mut |x: &mut Ex| {
            c |= matches!(x.k, ExK::Call(..) | ExK::StrEq(..) | ExK::AndAlso(..) | ExK::OrElse(..))
                || matches!(&x.k, ExK::Load(pl) if matches!(pl.base, Base::FlashNext(_)))
        });
        c
    }
    /// An `If` that only assigns to variables other than `inputs`, with no call in it (`x = c ? a : b`).
    fn quiet_if(st: &St, inputs: &HashSet<VarId>) -> bool {
        let quiet = |b: &[S]| {
            b.iter().all(|s| match &s.st {
                St::Assign(d, r) => matches!(d.base, Base::Var(x) if !inputs.contains(&x)) && !has_call(r) && d.sel().all(|x| !has_call(x)),
                St::Clear(d) | St::Add(d, _) => matches!(d.base, Base::Var(x) if !inputs.contains(&x)) && d.sel().all(|x| !has_call(x)),
                st @ St::If(..) => quiet_if(st, inputs),
                _ => false,
            })
        };
        matches!(st, St::If(arms, other) if arms.iter().all(|(c, b)| !has_call(c) && quiet(b)) && quiet(other))
    }
    let vars = p.vars.clone();
    let seek_sum = p.seek_sum;
    let mut cnt = Cnt { reads: HashMap::new(), writes: HashMap::new() };
    let mut addr = HashSet::new();
    for (_, body) in all_bodies(p) {
        w_block(&mut cnt, body);
        addr.extend(scan(body).addr);
    }
    // (the result of a routine that was copied into its one caller is another)
    let results: HashSet<VarId> = p.funcs.iter().filter_map(|f| f.result).collect();
    let temp = |v: VarId| {
        (vars[v].name == "(temporary)" && vars[v].kind == VarKind::Hidden || vars[v].kind == VarKind::Result && !results.contains(&v))
            && !vars[v].volatile
            && !vars[v].by_ref
            && !addr.contains(&v)
            && cnt.reads.get(&v) == Some(&1)
            && cnt.writes.get(&v) == Some(&1)
    };
    fn whole(pl: &Place, v: VarId, vars: &[Var]) -> bool {
        pl.base == Base::Var(v)
            && pl.idx.is_none()
            && pl.bit.is_none()
            && pl.dbit.is_none()
            && pl.off == 0
            && u32::from(pl.width()) == vars[v].bytes * 8
    }
    fn block(b: &mut Vec<S>, vars: &[Var], addr: &HashSet<VarId>, seek_sum: bool, temp: &dyn Fn(VarId) -> bool) -> bool {
        let mut changed = false;
        let mut i = 0;
        while i + 1 < b.len() {
            let (cur, rest) = (&b[i], &b[i + 1..]);
            let St::Assign(dst, e) = &cur.st else {
                i += 1;
                continue;
            };
            let Base::Var(t) = dst.base else {
                i += 1;
                continue;
            };
            // A value read through a pointer or an index is moved only into the statement right after it, when that
            // statement is the plain store of it: nothing lies between, so what it reads cannot change.
            let plain_load = |ex: &Ex| match &ex.k {
                ExK::Load(pl) => {
                    !matches!(pl.base, Base::FlashNext(_))
                        && pl.bit.is_none()
                        && pl.dbit.is_none()
                        && match &pl.base {
                            Base::Var(v) | Base::Ptr(v) => !vars[*v].volatile,
                            _ => false,
                        }
                        && pl.idx.as_ref().is_none_or(|ix| movable(ix, vars, addr))
                }
                _ => false,
            };
            // the only argument of a call, which is stored into the parameter as an assignment would be
            let sole_arg =
                |st: &St| matches!(st, St::Call(_, args) if args.len() == 1 && matches!(&args[0].1.k, ExK::Load(rp) if whole(rp, t, vars)));
            // a byte the table pointer is at, likewise
            let next_byte = matches!(&e.k, ExK::Load(pl) if matches!(pl.base, Base::FlashNext(_)) && pl.idx.is_none() && pl.bit.is_none() && pl.dbit.is_none())
                && matches!(b.get(i + 1).map(|n| &n.st), Some(St::Assign(d, r)) if matches!(&r.k, ExK::Load(rp) if whole(rp, t, vars)) && matches!(d.base, Base::Var(_)) && d.sel().next().is_none() && d.bit.is_none());
            let stored_next = matches!(b.get(i + 1).map(|n| &n.st), Some(St::Assign(d, r))
                if matches!(&r.k, ExK::Load(rp) if whole(rp, t, vars)) && matches!(d.base, Base::Var(_)) && d.dbit.is_none() && !has_call(r) && d.idx.as_ref().is_none_or(|ix| !has_call(ix)))
                || b.get(i + 1).is_some_and(|n| sole_arg(&n.st));
            if !temp(t)
                || !whole(dst, t, vars)
                || u32::from(e.w) != vars[t].bytes * 8
                || !(movable(e, vars, addr) || next_byte || (stored_next && plain_load(e)))
            {
                i += 1;
                continue;
            }
            // The variables the value reads: a statement between the write and the read must not change them.
            let e_val = e.clone();
            let mut inputs: HashSet<VarId> = HashSet::new();
            m_ex(&mut e_val.clone(), &mut |x: &mut Ex| {
                if let ExK::Load(pl) = &x.k
                    && let Base::Var(v) = pl.base
                {
                    inputs.insert(v);
                }
            });
            // The reader is the first statement that mentions the temporary; up to two plain assignments may lie between,
            // none calling a routine, reading the temporary or writing an input of the value; an `If` made of such assignments is one.
            let mut at = None;
            for (g, st) in rest.iter().enumerate().take(3) {
                if mentions(std::slice::from_ref(st), t) {
                    at = Some(i + 1 + g);
                    break;
                }
                let gap_ok = matches!(&st.st, St::Assign(d, r) if matches!(d.base, Base::Var(x) if !inputs.contains(&x)) && !has_call(r) && d.idx.as_ref().is_none_or(|ix| !has_call(ix)))
                    || matches!(&st.st, St::Add(d, _) if d.idx.is_none() && matches!(d.base, Base::Var(x) if !inputs.contains(&x)));
                if !(gap_ok || quiet_if(&st.st, &inputs)) {
                    break;
                }
            }
            let Some(j) = at else {
                i += 1;
                continue;
            };
            let next = &mut b[j];
            // the statement that reads it
            let ok_next = match &next.st {
                St::Assign(d, r) => {
                    matches!(d.base, Base::Var(_)) && d.dbit.is_none() && !has_call(r) && d.idx.as_ref().is_none_or(|ix| !has_call(ix))
                }
                // a table seek only where no pointer is kept in one byte: those (`narrow_bytes`) need the sum in a variable of its own
                St::FlashSeekAt(r) => seek_sum && !has_call(r),
                // the first condition of an `If` is worked out before anything else in it
                St::If(arms, _) => arms.first().is_some_and(|(c, _)| !has_call(c)),
                st => sole_arg(st),
            };
            if !ok_next {
                i += 1;
                continue;
            }
            let value = e_val;
            let mut done = false;
            let (dplace, rhs): (Option<&mut Place>, &mut Ex) = match &mut next.st {
                St::Assign(d, r) => (Some(d), r),
                St::FlashSeekAt(r) => (None, r),
                St::If(arms, _) => (None, &mut arms[0].0),
                St::Call(_, args) => (None, &mut args[0].1),
                _ => unreachable!(),
            };
            let mut visit = |x: &mut Ex| {
                if done {
                    return;
                }
                match &mut x.k {
                    ExK::Load(pl) if whole(pl, t, vars) && x.w == value.w && x.signed == value.signed => {
                        *x = value.clone();
                        done = true;
                    }
                    ExK::Load(pl) if pl.base == Base::Ptr(t) && pl.idx.is_none() && pl.dbit.is_none() => {
                        // `*(P + k)`: the place reads P and takes k as its index
                        let (base, idx) = match &value.k {
                            ExK::Load(q) if q.idx.is_none() && q.off == 0 && q.width() == 16 => (q.base.clone(), None),
                            ExK::Bin(BinKind::Add, a, k) => match &a.k {
                                ExK::Load(q) if q.idx.is_none() && q.off == 0 && q.width() == 16 && value.w == 16 && a.w == 16 => {
                                    (q.base.clone(), Some((**k).clone()))
                                }
                                _ => return,
                            },
                            _ => return,
                        };
                        let Base::Var(pv) = base else { return };
                        if pv == t || vars[pv].bytes != 2 || value.w != 16 {
                            return;
                        }
                        pl.base = Base::Ptr(pv);
                        pl.idx = idx.map(Box::new);
                        done = true;
                    }
                    _ => {}
                }
            };
            m_ex(rhs, &mut visit);
            if let Some(d) = dplace {
                m_idx(d, &mut visit);
            }
            if done {
                b.remove(i);
                changed = true;
            } else {
                i += 1;
            }
        }
        for s in b.iter_mut() {
            for sub in blocks_mut(&mut s.st) {
                changed |= block(sub, vars, addr, seek_sum, temp);
            }
        }
        changed
    }
    let mut changed = false;
    for (_, body) in all_bodies(p) {
        if body.iter().any(|s| matches!(s.st, St::Asm(_))) {
            continue;
        }
        changed |= block(body, &vars, &addr, seek_sum, &temp);
    }
    changed
}

/// `T = c ? a : b` followed by `x = T`: a front-end temporary written by every arm of an `If` (or of the `If`s nested
/// in its arms, as `a ? b : c ? d : e` makes) and read once, by the statement right after it. The arms write `x`
/// instead, and the copy goes. Each arm must end in the assignment (its value is worked out before `x` changes, and no
/// condition is evaluated after an arm ran; an arm that leaves early writes neither), and every `If` must have an `else` so that every path writes `T`. `x` is a
/// whole, non-volatile variable of the width of `T`, or narrower: each arm's value is then cut to that width.
fn merge_branch_temps(p: &mut Program) -> bool {
    let vars = p.vars.clone();
    let mut cnt = Cnt { reads: HashMap::new(), writes: HashMap::new() };
    let mut addr = HashSet::new();
    for (_, body) in all_bodies(p) {
        w_block(&mut cnt, body);
        addr.extend(scan(body).addr);
    }
    /// The number of assignments to `t` that end `b`: its last statement is one, or an `If` whose every arm ends in them.
    fn leaves(b: &[S], t: VarId, vars: &[Var]) -> Option<u32> {
        match b {
            [.., S { st: St::Assign(d, e), .. }] => (d.base == Base::Var(t)
                && d.idx.is_none()
                && d.bit.is_none()
                && d.dbit.is_none()
                && d.off == 0
                && matches!(d.ty, Ty::Int(..))
                && u32::from(d.width()) == vars[t].bytes * 8
                && u32::from(e.w) == vars[t].bytes * 8)
                .then_some(1),
            [.., S { st: St::If(arms, other), .. }] => if_leaves(arms, other, t, vars),
            _ => None,
        }
    }
    fn if_leaves(arms: &[(Ex, Vec<S>)], other: &[S], t: VarId, vars: &[Var]) -> Option<u32> {
        arms.iter().map(|(_, a)| leaves(a, t, vars)).chain(std::iter::once(leaves(other, t, vars))).sum()
    }
    /// Each assignment of such a block writes `x`, its value cut to the width of `x` where that is narrower.
    fn retarget(b: &mut [S], x: &Place, signed: bool) {
        if let Some(s) = b.last_mut() {
            match &mut s.st {
                St::Assign(d, e) => {
                    *d = x.clone();
                    if e.w != x.width() {
                        let value = std::mem::replace(e, Ex::konst(0, x.width(), signed));
                        *e = Ex::new(ExK::Conv(Box::new(value)), x.width(), signed);
                    }
                }
                St::If(arms, other) => {
                    for (_, a) in arms {
                        retarget(a, x, signed);
                    }
                    retarget(other, x, signed);
                }
                _ => unreachable!(),
            }
        }
    }
    fn go(b: &mut Vec<S>, vars: &[Var], addr: &HashSet<VarId>, cnt: &Cnt) -> bool {
        let mut changed = false;
        // from the inside out: merging the outer `If` first would cut an inner temporary's copy to the width of `x`, and
        // that copy is then no plain read any more
        for s in b.iter_mut() {
            for sub in blocks_mut(&mut s.st) {
                changed |= go(sub, vars, addr, cnt);
            }
        }
        let mut i = 0;
        while i + 1 < b.len() {
            let hit = (|| {
                let St::If(arms, other) = &b[i].st else { return None };
                let St::Assign(x, r) = &b[i + 1].st else { return None };
                let ExK::Load(rp) = &r.k else { return None };
                let (Base::Var(t), Base::Var(xv)) = (rp.base.clone(), x.base.clone()) else { return None };
                let low = |pl: &Place| pl.idx.is_none() && pl.bit.is_none() && pl.dbit.is_none() && pl.off == 0;
                let ok = t != xv
                    && low(rp)
                    && low(x)
                    && matches!(rp.ty, Ty::Int(..))
                    && matches!(x.ty, Ty::Int(..))
                    && rp.width() == x.width()
                    && r.w == x.width()
                    && u32::from(x.width()) == vars[xv].bytes * 8
                    && vars[xv].bytes <= vars[t].bytes
                    && vars[t].name == "(temporary)"
                    && vars[t].kind == VarKind::Hidden
                    && !vars[t].volatile
                    && !vars[t].by_ref
                    && !addr.contains(&t)
                    && cnt.reads.get(&t) == Some(&1)
                    && !vars[xv].volatile
                    && !vars[xv].by_ref
                    && !addr.contains(&xv)
                    && if_leaves(arms, other, t, vars).is_some_and(|n| cnt.writes.get(&t) == Some(&n));
                ok.then(|| (x.clone(), r.signed))
            })();
            if let Some((x, signed)) = hit {
                if let St::If(arms, other) = &mut b[i].st {
                    for (_, a) in arms {
                        retarget(a, &x, signed);
                    }
                    retarget(other, &x, signed);
                }
                b.remove(i + 1);
                changed = true;
                continue;
            }
            i += 1;
        }
        changed
    }
    let mut changed = false;
    for (_, body) in all_bodies(p) {
        if body.iter().any(|s| matches!(s.st, St::Asm(_))) {
            continue;
        }
        changed |= go(body, &vars, &addr, &cnt);
    }
    changed
}

/// Constants held in a routine's own locals flow forward through the routine's top-level statements:
/// into the straight-line ones, into the conditions of an `If` (one whose condition is known is
/// replaced by the arm it takes) and through a loop run at compile time. Any other compound statement
/// only forgets the variables it mentions.
fn propagate_locals(p: &mut Program) -> bool {
    let mut addr = HashSet::new();
    for (_, body) in all_bodies(p) {
        let f = scan(body);
        addr.extend(f.addr);
    }
    let mut changed = false;
    let vars = p.vars.clone();
    for (owner, body) in all_bodies(p) {
        let Some(owner) = owner else { continue };
        // Hidden variables too: a loop limit that is a constant by now (`For i = 0 To n - 1` with `n` known).
        let tracked = |v: VarId| {
            matches!(vars[v].kind, VarKind::Local | VarKind::Hidden)
                && vars[v].owner == Some(owner)
                && !vars[v].by_ref
                && !vars[v].volatile
                && !addr.contains(&v)
        };
        let mut known: HashMap<VarId, u32> = HashMap::new();
        let mut todo: std::collections::VecDeque<S> = std::mem::take(body).into();
        let mut out: Vec<S> = Vec::with_capacity(todo.len());
        while let Some(mut s) = todo.pop_front() {
            let straight = matches!(
                s.st,
                St::Assign(..)
                    | St::Add(..)
                    | St::SetBit(..)
                    | St::ToggleBit(..)
                    | St::Clear(..)
                    | St::ClearMem(..)
                    | St::Copy { .. }
                    | St::StrSet { .. }
                    | St::Call(..)
                    | St::DelayUs(_)
                    | St::DelayMs(_)
                    | St::Direction { .. }
            );
            // A `For` works out its start and limit once, before the loop: what is known then applies to them.
            if let St::For { from, limit, .. } = &mut s.st
                && !known.is_empty()
            {
                changed |= subst_known(from, &known, &vars);
                changed |= subst_known(limit, &known, &vars);
            }
            if !straight {
                let compound =
                    matches!(s.st, St::If(..) | St::While(..)) && !known.is_empty() && !has_jump_target(std::slice::from_ref(&s));
                if !compound {
                    known.clear();
                    out.push(s);
                    continue;
                }
                match &mut s.st {
                    St::If(arms, other) => {
                        for (c, _) in arms.iter_mut() {
                            changed |= subst_known(c, &known, &vars);
                        }
                        // Arms whose condition is false go; the first one that is true ends the chain.
                        let before = arms.len();
                        let mut taken = None;
                        let mut kept = Vec::new();
                        for (c, blk) in std::mem::take(arms) {
                            match c.as_const() {
                                Some(0) => {}
                                Some(_) if kept.is_empty() => {
                                    taken = Some(blk);
                                    break;
                                }
                                Some(_) => {
                                    // Always true after earlier arms that may be: it is the `Else`.
                                    *other = blk;
                                    break;
                                }
                                None => kept.push((c, blk)),
                            }
                        }
                        *arms = kept;
                        if let Some(blk) = taken {
                            changed = true;
                            for st in blk.into_iter().rev() {
                                todo.push_front(st);
                            }
                            continue;
                        }
                        if arms.is_empty() {
                            changed = true;
                            for st in std::mem::take(other).into_iter().rev() {
                                todo.push_front(st);
                            }
                            continue;
                        }
                        changed |= arms.len() != before;
                    }
                    St::While(c, body) => {
                        if let Some(rep) = fold_loop(c, body, &known, &vars, &tracked, s.span) {
                            changed = true;
                            for st in rep.into_iter().rev() {
                                todo.push_front(st);
                            }
                            continue;
                        }
                    }
                    _ => {}
                }
                let one = std::slice::from_ref(&s);
                known.retain(|&v, _| !mentions(one, v));
                out.push(s);
                continue;
            }
            if !known.is_empty() {
                let mut hit = false;
                m_stmt(&mut s, &mut |e: &mut Ex| {
                    if let ExK::Load(pl) = &e.k
                        && let Some(v) = whole_var(pl, &vars)
                        && let Some(&k) = known.get(&v)
                        && e.w == pl.width()
                    {
                        *e = Ex::konst(k, e.w, e.signed);
                        hit = true;
                    } else if let ExK::Load(pl) = &e.k
                        && let Some((v, sh)) = byte_part(pl, &vars)
                        && let Some(&k) = known.get(&v)
                        && e.w == 8
                    {
                        *e = Ex::konst((k >> sh) & 0xFF, 8, e.signed);
                        hit = true;
                    }
                    fold(e);
                });
                changed |= hit;
            }
            match &s.st {
                St::Assign(pl, e) => match (whole_var(pl, &vars), e.as_const()) {
                    (Some(v), Some(k)) if tracked(v) && e.w == pl.width() => {
                        known.insert(v, k);
                    }
                    _ => {
                        if let Some(v) = base_var(pl) {
                            known.remove(&v);
                        }
                    }
                },
                St::Clear(pl) => match whole_var(pl, &vars) {
                    Some(v) if tracked(v) => {
                        known.insert(v, 0);
                    }
                    _ => {
                        if let Some(v) = base_var(pl) {
                            known.remove(&v);
                        }
                    }
                },
                St::Add(pl, k) => match whole_var(pl, &vars).and_then(|v| known.get(&v).map(|&old| (v, old))) {
                    Some((v, old)) => {
                        known.insert(v, old.wrapping_add(*k) & mask(pl.width()));
                    }
                    None => {
                        if let Some(v) = base_var(pl) {
                            known.remove(&v);
                        }
                    }
                },
                St::SetBit(pl, _) | St::ToggleBit(pl) | St::ClearMem(pl, _) => {
                    if let Some(v) = base_var(pl) {
                        known.remove(&v);
                    }
                }
                St::Copy { dst, .. } | St::StrSet { dst, .. } => {
                    if let Some(v) = base_var(dst) {
                        known.remove(&v);
                    }
                }
                _ => {}
            }
            out.push(s);
        }
        *body = out;
    }
    changed
}

/// The routines the program can run: those the main program, or an interrupt handler
/// calls, those whose address is taken or that an `Asm` block names, and everything they call in turn.
pub(crate) fn reachable_funcs(p: &Program) -> HashSet<FuncId> {
    let mut seen: HashSet<FuncId> = reachable_otherwise(p);
    seen.extend(p.isrs.iter().map(|(f, _)| *f));
    for g in scan(&p.main.body).sites.into_keys() {
        seen.insert(g);
    }
    let mut todo: Vec<FuncId> = seen.iter().copied().collect();
    while let Some(f) = todo.pop() {
        for g in scan(&p.funcs[f].body).sites.into_keys() {
            if seen.insert(g) {
                todo.push(g);
            }
        }
    }
    seen
}

/// Records, for each variable in `vals`, the constant stored by every write in `b`; a write that is not a
/// constant store of the whole variable removes the variable (its values are then unknown).
fn value_writes(b: &[S], vars: &[Var], vals: &mut HashMap<VarId, HashSet<u32>>) {
    let lose = |pl: &Place, vals: &mut HashMap<VarId, HashSet<u32>>| {
        if let Base::Var(v) | Base::Ptr(v) = pl.base {
            vals.remove(&v);
        }
    };
    for s in b {
        match &s.st {
            St::Assign(pl, e) => match (whole_var(pl, vars), e.as_const()) {
                (Some(v), Some(k)) if e.w == pl.width() => {
                    if let Some(set) = vals.get_mut(&v) {
                        set.insert(k & mask(pl.width()));
                    }
                }
                _ => lose(pl, vals),
            },
            St::Clear(pl) => match whole_var(pl, vars) {
                Some(v) => {
                    if let Some(set) = vals.get_mut(&v) {
                        set.insert(0);
                    }
                }
                None => lose(pl, vals),
            },
            St::Add(pl, _) | St::SetBit(pl, _) | St::ToggleBit(pl) | St::ClearMem(pl, _) | St::Direction { place: pl, .. } => {
                lose(pl, vals)
            }
            St::Copy { dst, .. } | St::StrSet { dst, .. } => lose(dst, vals),
            St::For { var, .. } => lose(var, vals),
            St::Count { counter, step, .. } => {
                lose(counter, vals);
                if let Some((pl, _)) = step {
                    lose(pl, vals);
                }
            }
            St::Save { items, .. } => {
                for i in items {
                    if let SaveIt::Var(v) = i {
                        vals.remove(v);
                    }
                }
            }
            // Argument places are the callee's parameters, but a global there must not be missed either.
            St::Call(_, args) => {
                for (pl, _) in args {
                    lose(pl, vals);
                }
            }
            // Every other kind writes no variable. Listed one by one, so a new kind of statement has to be decided here.
            St::FlashSeek(..)
            | St::FlashSeekAt(_)
            | St::Held(..)
            | St::If(..)
            | St::While(..)
            | St::Repeat(..)
            | St::Break
            | St::Continue
            | St::Return
            | St::Goto(_)
            | St::GoSub(_)
            | St::SubRet
            | St::Label(_)
            | St::Asm(_)
            | St::DelayUs(_)
            | St::DelayMs(_)
            | St::DelayCycles(_)
            | St::Inert(_)
            | St::Halt
            | St::Int { .. } => {}
        }
        for sub in sub_blocks_of(&s.st) {
            value_writes(sub, vars, vals);
        }
    }
}

/// Drops, at any depth, the arms of an `If` whose condition is a constant false, and makes a constant true one the
/// `Else` (later arms go). An arm that holds a label, `Goto` or `GoSub` is kept with everything around it. An `If`
/// left with no arm is replaced by its `Else` block.
fn prune_const_ifs(b: &mut Vec<S>) -> bool {
    let mut changed = false;
    let mut out: Vec<S> = Vec::with_capacity(b.len());
    for mut s in std::mem::take(b) {
        for sub in blocks_mut(&mut s.st) {
            changed |= prune_const_ifs(sub);
        }
        let decided = matches!(&s.st, St::If(arms, _) if arms.iter().any(|(c, _)| c.as_const().is_some()));
        if decided
            && !has_jump_target(std::slice::from_ref(&s))
            && let St::If(arms, other) = &mut s.st
        {
            let mut kept = Vec::new();
            for (c, blk) in std::mem::take(arms) {
                match c.as_const() {
                    Some(0) => {}
                    Some(_) => {
                        *other = blk;
                        break;
                    }
                    None => kept.push((c, blk)),
                }
            }
            changed = true;
            if kept.is_empty() {
                out.append(other);
                continue;
            }
            *arms = kept;
        }
        out.push(s);
    }
    *b = out;
    changed
}

/// A global that every reachable store sets to a constant holds one of a few known values: those constants and its
/// start-up value (its `init`, or 0, since start-up clears the globals). A comparison of the variable with a constant
/// that comes out the same for every one of them is that constant, and the `If` arms it decides go. So a module that
/// picks its bus at run time (`If mode = 1 … ElseIf mode = 2`) loses the code for the bus the program never starts:
/// `oled` over I2C drops its SPI path when `OledInitSpi`, the only store of 2, is never called.
/// Only scalar globals (not `Volatile`, address never taken, not named in an `Asm` block), and nothing for a program
/// that links with C (calls it or is called by it), which could write any global.
fn global_value_sets(p: &mut Program) -> bool {
    let reach = reachable_funcs(p);
    let mut vals: HashMap<VarId, HashSet<u32>> = HashMap::new();
    for (i, v) in p.vars.iter().enumerate() {
        let scalar = matches!(v.ty, Ty::Int(8 | 16 | 32, _) | Ty::Bool)
            && v.bytes * 8
                == match v.ty {
                    Ty::Int(w, _) => w as u32,
                    _ => 8,
                };
        if v.kind == VarKind::Global && v.owner.is_none() && scalar && !v.volatile && !v.by_ref {
            vals.insert(i, HashSet::from([v.init.unwrap_or(0) & mask((v.bytes * 8) as u8)]));
        }
    }
    let mut all = Facts::default();
    let mut lines: Vec<&String> = Vec::new();
    let bodies: Vec<&Vec<S>> =
        p.funcs.iter().enumerate().filter(|(i, _)| reach.contains(i)).map(|(_, f)| &f.body).chain(std::iter::once(&p.main.body)).collect();
    for b in &bodies {
        w_block(&mut all, b);
        collect_asm(b, &mut lines);
        value_writes(b, &p.vars, &mut vals);
    }
    // An address taken anywhere, also in code not reached, keeps the variable out.
    for f in &p.funcs {
        let fx = scan(&f.body);
        all.addr.extend(fx.addr);
    }
    let in_asm: HashSet<&str> = lines.iter().flat_map(|l| l.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))).collect();
    vals.retain(|v, set| !all.addr.contains(v) && set.len() <= 16 && !in_asm.contains(p.vars[*v].asm.as_str()));
    if vals.is_empty() {
        return false;
    }
    let vars = &p.vars;
    let mut changed = false;
    let mut decide = |e: &mut Ex| {
        let ExK::Cmp(k, a, b) = &e.k else { return };
        let (x, c, k) = match (&a.k, b.as_const()) {
            (ExK::Load(_), Some(c)) => (a, c, *k),
            _ => match (&b.k, a.as_const()) {
                (ExK::Load(_), Some(c)) => (b, c, k.swap()),
                _ => return,
            },
        };
        let ExK::Load(pl) = &x.k else { return };
        let Some(v) = whole_var(pl, vars) else { return };
        let Some(set) = vals.get(&v) else { return };
        if x.w != pl.width() || a.w != b.w {
            return;
        }
        // Each value in place of the variable, compared by `fold` itself.
        let signed = a.signed || b.signed;
        let mut res = set.iter().map(|&val| {
            let mut t = Ex::new(ExK::Cmp(k, Box::new(Ex::konst(val, x.w, signed)), Box::new(Ex::konst(c, x.w, signed))), e.w, e.signed);
            fold(&mut t);
            t.as_const()
        });
        let first = res.next().unwrap();
        if let Some(k) = first
            && res.all(|r| r == first)
        {
            *e = Ex::konst(k, e.w, e.signed);
            changed = true;
        }
    };
    for (fi, body) in p.funcs.iter_mut().enumerate().map(|(i, f)| (Some(i), &mut f.body)).chain(std::iter::once((None, &mut p.main.body))) {
        if fi.is_some_and(|i| !reach.contains(&i)) {
            continue;
        }
        m_block(body, &mut decide);
    }
    if changed {
        for (_, body) in all_bodies(p) {
            m_block(body, &mut fold);
            prune_const_ifs(body);
        }
    }
    changed
}

/// A statement that may leave its routine (`Return`, also inside a block).
fn may_return(s: &S) -> bool {
    matches!(s.st, St::Return) || sub_blocks_of(&s.st).into_iter().any(|b| b.iter().any(may_return))
}

/// [`global_value_sets`] after the variable is first set. Start-up gives a global its `init` (or 0), and a module's
/// own state often keeps it there only until its set-up routine runs: `mode = 1` in `OledInitI2c`, `ready = True` in
/// `I2cInit`. Code that runs only after that store cannot see the start-up value, so its `If mode = 0 Then Exit`
/// checks (in every `oled` routine) are decided by the values stores write.
///
/// The settling point is the first top-level statement of the main program that stores a constant into the variable,
/// itself or in a routine it calls (a top-level store of that routine with nothing before it that can return). Code
/// after it runs later: the main program's later statements, the routine's statements after the store, and every
/// routine all of whose calls are in such code (not a handler, not one C, raw assembly or an address can reach). In
/// that code a variable only ever set to one constant reads as that constant, and a comparison that comes out the same
/// for every stored value is decided. Same limits as `global_value_sets`, and nothing when the main program or the
/// routine has labels a `Goto` could jump to (statement order would not be the order they run in).
fn global_values_after_init(p: &mut Program) -> bool {
    if crate::ir::has_jump_target(&p.main.body) {
        return false;
    }
    let reach = reachable_funcs(p);
    let other = reachable_otherwise(p);
    let isr: HashSet<FuncId> = p.isrs.iter().map(|(f, _)| *f).collect();
    // The values each store writes (the start-up value is not one of them).
    let mut written: HashMap<VarId, HashSet<u32>> = HashMap::new();
    for (i, v) in p.vars.iter().enumerate() {
        let scalar = matches!(v.ty, Ty::Int(8 | 16 | 32, _) | Ty::Bool)
            && v.bytes * 8
                == match v.ty {
                    Ty::Int(w, _) => w as u32,
                    _ => 8,
                };
        if v.kind == VarKind::Global && v.owner.is_none() && scalar && !v.volatile && !v.by_ref {
            written.insert(i, HashSet::new());
        }
    }
    let mut all = Facts::default();
    let mut lines: Vec<&String> = Vec::new();
    for b in p.funcs.iter().enumerate().filter(|(i, _)| reach.contains(i)).map(|(_, f)| &f.body).chain(std::iter::once(&p.main.body)) {
        w_block(&mut all, b);
        collect_asm(b, &mut lines);
        value_writes(b, &p.vars, &mut written);
    }
    for f in &p.funcs {
        all.addr.extend(scan(&f.body).addr);
    }
    let in_asm: HashSet<&str> = lines.iter().flat_map(|l| l.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))).collect();
    written.retain(|v, set| !set.is_empty() && set.len() <= 16 && !all.addr.contains(v) && !in_asm.contains(p.vars[*v].asm.as_str()));
    // (A `Save` of a routine's frame restores that routine's locals, never a global; a saved global is dropped by
    // `value_writes`.)
    if written.is_empty() {
        return false;
    }
    let store_of = |st: &S, v: VarId, vars: &[Var]| match &st.st {
        St::Assign(pl, e) => whole_var(pl, vars) == Some(v) && e.as_const().is_some() && e.w == pl.width(),
        St::Clear(pl) => whole_var(pl, vars) == Some(v),
        _ => false,
    };
    let mut changed = false;
    let mut vars_sorted: Vec<VarId> = written.keys().copied().collect();
    vars_sorted.sort_unstable();
    for v in vars_sorted {
        let set = written[&v].clone();
        // The settling point: (main statement, and the routine with its store when the store is in one).
        let mut settle: Option<(usize, Option<(FuncId, usize)>)> = None;
        for (s, st) in p.main.body.iter().enumerate() {
            if store_of(st, v, &p.vars) {
                settle = Some((s, None));
                break;
            }
            // The routines the statement always calls: itself a call, or a call in the value it stores or in the
            // first condition it tests (not on the right of `AndAlso` / `OrElse`, which may be skipped).
            fn always(e: &Ex, out: &mut Vec<FuncId>) {
                match &e.k {
                    ExK::Call(f, args) => {
                        for (_, a) in args {
                            always(a, out);
                        }
                        out.push(*f);
                    }
                    ExK::AndAlso(a, _) | ExK::OrElse(a, _) => always(a, out),
                    ExK::Bin(_, a, b) | ExK::Cmp(_, a, b) => {
                        always(a, out);
                        always(b, out);
                    }
                    ExK::Neg(x) | ExK::Com(x) | ExK::Conv(x) | ExK::NotB(x) | ExK::Abs(x) => always(x, out),
                    _ => {}
                }
            }
            let mut callees: Vec<FuncId> = Vec::new();
            match &st.st {
                St::Call(f, args) => {
                    for (_, a) in args {
                        always(a, &mut callees);
                    }
                    callees.push(*f);
                }
                St::Assign(_, e) => always(e, &mut callees),
                St::If(arms, _) => {
                    if let Some((c, _)) = arms.first() {
                        always(c, &mut callees);
                    }
                }
                St::While(c, _) => always(c, &mut callees),
                _ => {}
            }
            let mut hit: Option<(FuncId, usize)> = None;
            for &f in &callees {
                let body = &p.funcs[f].body;
                if isr.contains(&f) || p.funcs[f].reg || crate::ir::has_jump_target(body) {
                    continue;
                }
                if let Some(w) = body.iter().position(|x| store_of(x, v, &p.vars))
                    && !body[..w].iter().any(may_return)
                {
                    hit = Some((f, w));
                    break;
                }
            }
            if let Some(h) = hit {
                settle = Some((s, Some(h)));
                break;
            }
        }
        let Some((s, inner)) = settle else { continue };
        // Routines whose every call is in code that runs after the settling point: the largest such set.
        let init_f = inner.map(|x| x.0);
        let mut late: HashSet<FuncId> = (0..p.funcs.len())
            .filter(|f| reach.contains(f) && !isr.contains(f) && !other.contains(f) && Some(*f) != init_f && !p.funcs[*f].reg)
            .collect();
        loop {
            let mut ok: HashSet<FuncId> = late.clone();
            // Each call site and whether it is in late code.
            let note = |b: &[S], is_late: bool, ok: &mut HashSet<FuncId>| {
                let calls = scan(b).sites;
                if !is_late {
                    for f in calls.keys() {
                        ok.remove(f);
                    }
                }
            };
            for (i, st) in p.main.body.iter().enumerate() {
                note(std::slice::from_ref(st), i > s, &mut ok);
            }
            for (f, func) in p.funcs.iter().enumerate() {
                if !reach.contains(&f) {
                    continue;
                }
                if Some(f) == init_f {
                    let w = inner.unwrap().1;
                    for (j, st) in func.body.iter().enumerate() {
                        note(std::slice::from_ref(st), j > w, &mut ok);
                    }
                } else {
                    let l = late.contains(&f);
                    note(&func.body, l, &mut ok);
                }
            }
            if ok == late {
                break;
            }
            late = ok;
        }
        let vars = p.vars.clone();
        let single = (set.len() == 1).then(|| *set.iter().next().unwrap());
        let mut hit = false;
        let mut decide = |e: &mut Ex| {
            if let (Some(k), ExK::Load(pl)) = (single, &e.k)
                && whole_var(pl, &vars) == Some(v)
                && e.w == pl.width()
            {
                *e = Ex::konst(k, e.w, e.signed);
                hit = true;
                return;
            }
            let ExK::Cmp(op, a, b) = &e.k else { return };
            let (x, c, op) = match (&a.k, b.as_const()) {
                (ExK::Load(_), Some(c)) => (a, c, *op),
                _ => match (&b.k, a.as_const()) {
                    (ExK::Load(_), Some(c)) => (b, c, op.swap()),
                    _ => return,
                },
            };
            let ExK::Load(pl) = &x.k else { return };
            if whole_var(pl, &vars) != Some(v) || x.w != pl.width() || a.w != b.w {
                return;
            }
            let signed = a.signed || b.signed;
            let mut res = set.iter().map(|&val| {
                let mut t =
                    Ex::new(ExK::Cmp(op, Box::new(Ex::konst(val, x.w, signed)), Box::new(Ex::konst(c, x.w, signed))), e.w, e.signed);
                fold(&mut t);
                t.as_const()
            });
            let first = res.next().unwrap();
            if let Some(k) = first
                && res.all(|r| r == first)
            {
                *e = Ex::konst(k, e.w, e.signed);
                hit = true;
            }
        };
        if p.main.body.len() > s + 1 {
            m_block(&mut p.main.body[s + 1..], &mut decide);
        }
        if let Some((f, w)) = inner
            && p.funcs[f].body.len() > w + 1
        {
            m_block(&mut p.funcs[f].body[w + 1..], &mut decide);
        }
        for f in &late {
            m_block(&mut p.funcs[*f].body, &mut decide);
        }
        changed |= hit;
    }
    if changed {
        for (_, body) in all_bodies(p) {
            m_block(body, &mut fold);
            prune_const_ifs(body);
        }
    }
    changed
}

/// An expression with no side effects whose value is not needed once its store is dropped.
fn pure(e: &Ex) -> bool {
    match &e.k {
        ExK::Const(_) | ExK::FuncAddr(_) | ExK::FlashAddr(..) => true,
        ExK::Load(p) => matches!(p.base, Base::Var(_)) && p.idx.is_none() && p.dbit.is_none(),
        ExK::Neg(x) | ExK::Com(x) | ExK::Conv(x) | ExK::NotB(x) | ExK::Abs(x) => pure(x),
        ExK::Bin(_, a, b) | ExK::Cmp(_, a, b) | ExK::AndAlso(a, b) | ExK::OrElse(a, b) => pure(a) && pure(b),
        ExK::Addr(p) => p.idx.is_none() && p.dbit.is_none(),
        ExK::Call(..) | ExK::StrEq(..) => false,
    }
}

/// Drops stores to locals and parameters that nothing reads, and arguments for parameters
/// nothing reads.
fn drop_dead(p: &mut Program) -> bool {
    let mut all = Facts::default();
    let mut pinned: HashSet<FuncId> = HashSet::new();
    let mut main_asm = false;
    for (owner, body) in all_bodies(p) {
        let f = scan(body);
        if f.asm {
            pinned.extend(owner);
            main_asm |= owner.is_none();
        }
        all.read.extend(f.read);
    }
    // A parameter that is also its routine's result (`coalesce_results`) is read by the callers, through the call.
    all.read.extend(p.funcs.iter().filter_map(|f| f.result));
    // A register-call routine reads its parameters in assembly: the arguments are what its caller loads.
    all.read.extend(p.funcs.iter().filter(|f| f.reg).flat_map(|f| f.params.iter().copied()));
    // A `Save` copies the frames of the routines it reaches as they stand: their variables stay.
    let saved = saved_funcs(p);
    let dead = |vars: &[Var], v: VarId| {
        let var = &vars[v];
        !var.volatile
            && matches!(var.kind, VarKind::Local | VarKind::Param | VarKind::Hidden)
            && var.owner.map_or(!main_asm, |o| !pinned.contains(&o) && !saved.contains(&o))
            && !all.read.contains(&v)
    };
    let vars = p.vars.clone();
    let mut changed = false;
    for (_, body) in all_bodies(p) {
        retain_stmts(body, &mut |s: &mut S| {
            let drop = match &mut s.st {
                St::Assign(pl, e) => {
                    matches!(pl.base, Base::Var(v) if dead(&vars, v))
                        && pl.idx.is_none()
                        && pl.dbit.is_none()
                        && pure(e)
                        && unused_data::quiet(e, &vars)
                }
                St::Add(pl, _) | St::SetBit(pl, _) | St::ToggleBit(pl) | St::Clear(pl) | St::ClearMem(pl, _) => {
                    matches!(pl.base, Base::Var(v) if dead(&vars, v)) && pl.idx.is_none() && pl.dbit.is_none()
                }
                St::StrSet { dst, parts, .. } => {
                    matches!(dst.base, Base::Var(v) if dead(&vars, v))
                        && dst.idx.is_none()
                        && parts.iter().all(|p| matches!(p, StrSrc::Lit(_)))
                }
                St::Call(_, args) => {
                    let n = args.len();
                    args.retain(|(pl, e)| {
                        !(matches!(pl.base, Base::Var(v) if dead(&vars, v)) && pl.idx.is_none() && pure(e) && unused_data::quiet(e, &vars))
                    });
                    changed |= args.len() != n;
                    false
                }
                _ => false,
            };
            changed |= drop;
            !drop
        });
        m_block(body, &mut |e: &mut Ex| {
            if let ExK::Call(_, args) = &mut e.k {
                let n = args.len();
                args.retain(|(pl, a)| {
                    !(matches!(pl.base, Base::Var(v) if dead(&vars, v)) && pl.idx.is_none() && pure(a) && unused_data::quiet(a, &vars))
                });
                changed |= args.len() != n;
            }
        });
    }
    changed
}

// ---- walking a constant table ------------------------------------------------------------------

/// Whether code reads or moves TBLPTR, which a table walk keeps between statements.
struct TblUse<'a> {
    users: &'a HashSet<FuncId>,
    hit: bool,
}

impl Visit for TblUse<'_> {
    fn ex(&mut self, e: &Ex) {
        match &e.k {
            ExK::Load(p) | ExK::Addr(p) if matches!(p.base, Base::Flash(_) | Base::FlashNext(_)) => self.hit = true,
            ExK::StrEq(..) => self.hit = true,
            _ => {}
        }
    }
    fn place(&mut self, p: &Place, _: Acc) {
        self.hit |= matches!(p.base, Base::Flash(_) | Base::FlashNext(_));
    }
    fn call(&mut self, f: FuncId, _: &[(Place, Ex)]) {
        self.hit |= self.users.contains(&f);
    }
    fn stmt(&mut self, s: &S) {
        self.hit |= matches!(s.st, St::StrSet { .. } | St::Copy { .. } | St::Asm(_) | St::FlashSeek(..) | St::FlashSeekAt(_));
    }
}

/// Routines whose code, or whose callees' code, may change TBLPTR.
fn tbl_users(p: &Program) -> HashSet<FuncId> {
    let mut users: HashSet<FuncId> = HashSet::new();
    loop {
        let mut grew = false;
        for (i, f) in p.funcs.iter().enumerate() {
            if users.contains(&i) {
                continue;
            }
            let mut v = TblUse { users: &users, hit: false };
            w_block(&mut v, &f.body);
            if v.hit {
                users.insert(i);
                grew = true;
            }
        }
        if !grew {
            return users;
        }
    }
}

/// `e` is `i + k` (plus, optionally, one unsigned Word parameter `x`) for the variable `i`:
/// returns `k` and `x`.
fn index_plus(e: &Ex, i: VarId, vars: &[Var], owner: FuncId) -> Option<(u32, Option<Ex>)> {
    fn go(e: &Ex, i: VarId, vars: &[Var], owner: FuncId, seen_i: &mut u32) -> Option<(u32, Option<Ex>)> {
        match &e.k {
            ExK::Const(c) => Some((*c, None)),
            ExK::Load(p)
                if matches!(p.base, Base::Var(v) if v == i)
                    && p.off == 0
                    && p.bit.is_none()
                    && p.idx.is_none()
                    && p.dbit.is_none()
                    && !e.signed =>
            {
                *seen_i += 1;
                Some((0, None))
            }
            ExK::Load(p) => match p.base {
                Base::Var(v)
                    if v != i
                        && vars[v].kind == VarKind::Param
                        && vars[v].owner == Some(owner)
                        && !vars[v].by_ref
                        && p.off == 0
                        && p.bit.is_none()
                        && p.idx.is_none()
                        && p.dbit.is_none()
                        && e.w == 16
                        && !e.signed
                        && p.width() == 16
                        && !p.signed() =>
                {
                    Some((0, Some(e.clone())))
                }
                _ => None,
            },
            ExK::Conv(x) if !x.signed => go(x, i, vars, owner, seen_i),
            ExK::Bin(BinKind::Add, a, b) => {
                let (ka, xa) = go(a, i, vars, owner, seen_i)?;
                let (kb, xb) = go(b, i, vars, owner, seen_i)?;
                let x = match (xa, xb) {
                    (Some(_), Some(_)) => return None,
                    (x, None) | (None, x) => x,
                };
                Some((ka.wrapping_add(kb), x))
            }
            _ => None,
        }
    }
    let mut seen = 0;
    let (k, x) = go(e, i, vars, owner, &mut seen)?;
    (seen == 1).then_some((k, x))
}

fn blocks_mut(st: &mut St) -> Vec<&mut Vec<S>> {
    match st {
        St::If(arms, other) => arms.iter_mut().map(|(_, b)| b).chain(std::iter::once(other)).collect(),
        St::While(_, b) | St::Repeat(b, _) | St::For { body: b, .. } | St::Count { body: b, .. } | St::Save { body: b, .. } => vec![b],
        _ => Vec::new(),
    }
}

/// Whether a statement of `b`, at any depth, is a label, a jump to one, a call of a subroutine of the routine or raw assembly:
/// code that can enter or leave the middle of a block.
fn has_jump_label(b: &[S]) -> bool {
    b.iter().any(|s| {
        matches!(s.st, St::Label(_) | St::Goto(_) | St::GoSub(_) | St::SubRet | St::Asm(_))
            || sub_blocks_of(&s.st).into_iter().any(has_jump_label)
    })
}

fn has_continue(s: &S) -> bool {
    matches!(s.st, St::Continue) || sub_blocks_of(&s.st).into_iter().any(|b| b.iter().any(has_continue))
}

fn sub_blocks_of(st: &St) -> Vec<&[S]> {
    match st {
        St::If(arms, other) => arms.iter().map(|(_, b)| b.as_slice()).chain(std::iter::once(other.as_slice())).collect(),
        St::While(_, b) | St::Repeat(b, _) | St::For { body: b, .. } | St::Count { body: b, .. } | St::Save { body: b, .. } => {
            vec![b.as_slice()]
        }
        _ => Vec::new(),
    }
}

/// Rewrites, in `blk` and the blocks inside it, loops of the form
///
/// ```text
/// i = k
/// While True            ' or any constant-true loop
///     c = table(i)      ' the only mention of i besides the step
///     ...
///     Inc(i)
/// Wend
/// ```
///
/// to read the table through TBLPTR, which `TBLRD*+` advances: the pointer is set once before the
/// loop and the index disappears. Returns the index variables that were replaced. (The index of a
/// Byte would wrap after 256 characters; a table walk does not, which only differs for a loop that
/// never meets the table's end.)
fn walk_tables(blk: &mut Vec<S>, vars: &[Var], users: &HashSet<FuncId>, owner: FuncId, facts: &Facts, done: &mut Vec<VarId>) {
    for s in blk.iter_mut() {
        for b in blocks_mut(&mut s.st) {
            walk_tables(b, vars, users, owner, facts, done);
        }
    }
    for k in 1..blk.len() {
        let St::While(cond, body) = &blk[k].st else { continue };
        if !cond.as_const().is_some_and(|v| v != 0) || has_jump_target(body) || body.iter().any(has_continue) {
            continue;
        }
        // The last statement steps a variable by one: the index.
        let i = match body.last() {
            Some(S { st: St::Add(p, 1), .. }) if p.off == 0 && p.bit.is_none() && p.idx.is_none() && p.dbit.is_none() => match p.base {
                Base::Var(i) => i,
                _ => continue,
            },
            _ => continue,
        };
        let var = &vars[i];
        if !matches!(var.kind, VarKind::Local | VarKind::Hidden)
            || var.owner != Some(owner)
            || var.by_ref
            || var.volatile
            || !matches!(var.ty, Ty::Int(_, false))
            || body.len() < 2
        {
            continue;
        }
        // It starts at a constant: the last statement before the loop that mentions it.
        let Some(j) = (0..k).rev().find(|&j| mentions(std::slice::from_ref(&blk[j]), i)) else { continue };
        let start = match &blk[j].st {
            St::Assign(p, e)
                if matches!(p.base, Base::Var(v) if v == i) && p.off == 0 && p.bit.is_none() && p.idx.is_none() && p.dbit.is_none() =>
            {
                match e.as_const() {
                    Some(c) => c,
                    None => continue,
                }
            }
            St::Clear(p)
                if matches!(p.base, Base::Var(v) if v == i) && p.off == 0 && p.bit.is_none() && p.idx.is_none() && p.dbit.is_none() =>
            {
                0
            }
            _ => continue,
        };
        // Statements in between run after the pointer is set only if they are moved; the pointer
        // is set right before the loop instead, so only jumps into that stretch matter.
        if blk[j + 1..k].iter().any(|s| has_jump_target(std::slice::from_ref(s))) {
            continue;
        }
        // One statement reads the table at `i + k`.
        let n = body.len() - 1;
        let Some((t, f, at, x)) = body[..n].iter().enumerate().find_map(|(t, s)| match &s.st {
            St::Assign(dst, Ex { k: ExK::Load(src), w: 8, .. })
                if dst.idx.is_none() && dst.dbit.is_none() && !matches!(dst.base, Base::Flash(_)) =>
            {
                match (&src.base, &src.idx) {
                    (Base::Flash(f), Some(ix)) if src.bit.is_none() && src.dbit.is_none() => {
                        index_plus(ix, i, vars, owner).map(|(o, x)| (t, *f, src.off.wrapping_add(o), x))
                    }
                    _ => None,
                }
            }
            _ => None,
        }) else {
            continue;
        };
        // A run-time start offset must not change while the loop runs.
        if let Some(Ex { k: ExK::Load(Place { base: Base::Var(xv), .. }), .. }) = &x
            && (facts.written.contains(xv) || facts.addr.contains(xv))
        {
            continue;
        }
        // Nothing else in the loop mentions the index or touches TBLPTR.
        let rest: Vec<S> = body[..n].iter().enumerate().filter(|(j, _)| *j != t).map(|(_, s)| s.clone()).collect();
        let mut v = TblUse { users, hit: false };
        w_block(&mut v, &rest);
        if v.hit || mentions(&rest, i) {
            continue;
        }
        let St::While(_, body) = &mut blk[k].st else { continue };
        body.pop();
        if let St::Assign(_, Ex { k: ExK::Load(src), .. }) = &mut body[t].st {
            src.base = Base::FlashNext(f);
            src.off = 0;
            src.idx = None;
        }
        let span = blk[j].span;
        blk.remove(j);
        blk.insert(k - 1, S { st: St::FlashSeek(f, at.wrapping_add(start), x), span });
        done.push(i);
    }
}

/// Applies [`walk_tables`] to every routine, keeping a change only when the index variable has no
/// other use left in the routine.
fn flash_walk(p: &mut Program) -> bool {
    let users = tbl_users(p);
    let vars = p.vars.clone();
    let mut changed = false;
    for (fi, f) in p.funcs.iter_mut().enumerate() {
        let before = f.body.clone();
        let mut done = Vec::new();
        let facts = scan(&f.body);
        walk_tables(&mut f.body, &vars, &users, fi, &facts, &mut done);
        if done.is_empty() {
            continue;
        }
        // The index may still be cleared on entry; that store dies with it.
        let mut probe = f.body.clone();
        probe.retain(|s| !matches!(&s.st, St::Clear(pl) if matches!(pl.base, Base::Var(v) if done.contains(&v))));
        if done.iter().any(|&i| mentions(&probe, i)) {
            f.body = before;
        } else {
            f.body = probe;
            changed = true;
        }
    }
    changed
}

/// `asm("clrwdt")` and the like as [`St::Inert`]: one such line would otherwise keep whole passes off the program.
fn plain_asm(p: &mut Program) {
    fn block(b: &mut Vec<S>) {
        for mut s in std::mem::take(b) {
            for sub in blocks_mut(&mut s.st) {
                block(sub);
            }
            match s.st {
                St::Asm(ref lines)
                    if !lines.is_empty()
                        && lines.iter().all(|l| ["nop", "clrwdt", "sleep"].iter().any(|k| l.trim().eq_ignore_ascii_case(k))) =>
                {
                    b.extend(lines.iter().map(|l| S { st: St::Inert(l.trim().to_ascii_lowercase()), span: s.span }));
                }
                _ => b.push(s),
            }
        }
    }
    for (_, body) in all_bodies(p) {
        block(body);
    }
}

/// The variables an interrupt handler, a routine C calls, or anything they call reads or writes: another flow of control
/// can see these between two instructions of the main program, so a pass must not park a half-computed value in one.
/// `None` when that is unknown for any of them (raw assembly, access through a pointer or `ByRef`, C or register-call
/// routines, see `ir::routine_effects`): then every variable counts.
pub fn interrupt_vars(p: &Program) -> Option<HashSet<VarId>> {
    let fx = crate::ir::routine_effects(p);
    let mut vars = HashSet::new();
    for f in p.isrs.iter().map(|(f, _)| *f) {
        let e = fx.get(f)?.as_ref()?;
        vars.extend(e.writes.iter().chain(e.reads.iter()).copied());
    }
    Some(vars)
}

/// The routines whose address the program takes (`AddressOf(Routine)`), in any routine, reached or not.
pub fn address_taken(p: &Program) -> HashSet<FuncId> {
    let mut all = Facts::default();
    for f in p.funcs.iter().map(|f| &f.body).chain(std::iter::once(&p.main.body)) {
        w_block(&mut all, f);
    }
    all.faddr
}

/// Routines something other than a plain call can reach: their address is taken, or an `Asm`
/// block names them. They keep the standard argument passing.
pub fn reachable_otherwise(p: &Program) -> HashSet<FuncId> {
    let mut out: HashSet<FuncId> = HashSet::new();
    let mut all = Facts::default();
    let mut lines: Vec<&String> = Vec::new();
    for f in p.funcs.iter().map(|f| &f.body).chain(std::iter::once(&p.main.body)) {
        w_block(&mut all, f);
        collect_asm(f, &mut lines);
    }
    out.extend(all.faddr.iter().copied());
    for (i, f) in p.funcs.iter().enumerate() {
        if lines.iter().any(|l| l.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_')).any(|t| t == f.asm)) {
            out.insert(i);
        }
    }
    out
}

pub(crate) fn collect_asm<'a>(b: &'a [S], out: &mut Vec<&'a String>) {
    for s in b {
        if let St::Asm(ls) = &s.st {
            out.extend(ls.iter());
        }
        for sub in sub_blocks_of(&s.st) {
            collect_asm(sub, out);
        }
    }
}

/// A copy of `p` without the stores to the globals in `names` (assembly symbols), for globals nothing in the
/// program reads, takes the address of or names in an `Asm` block. `None` when no store could be removed.
pub fn without_write_only(p: &Program, names: &HashSet<String>) -> Option<Program> {
    let mut q = p.clone();
    let mut all = Facts::default();
    let mut in_asm: HashSet<String> = HashSet::new();
    for (_, body) in all_bodies(&mut q) {
        let f = scan(body);
        all.read.extend(f.read);
        all.addr.extend(f.addr);
        let mut lines: Vec<&String> = Vec::new();
        collect_asm(body, &mut lines);
        for l in lines {
            in_asm.extend(l.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_')).map(str::to_string));
        }
    }
    // (Globals only: a `Save` of a routine copies that routine's frame, and a global it lists counts as read.)
    let vars = q.vars.clone();
    let dead = |v: VarId| {
        let var = &vars[v];
        var.kind == VarKind::Global
            && !var.volatile
            && !var.by_ref
            && names.contains(&var.asm)
            && !in_asm.contains(&var.asm)
            && !all.read.contains(&v)
            && !all.addr.contains(&v)
    };
    let mut changed = false;
    for (_, body) in all_bodies(&mut q) {
        retain_stmts(body, &mut |s: &mut S| {
            let drop = match &s.st {
                St::Assign(pl, e) => {
                    matches!(pl.base, Base::Var(v) if dead(v))
                        && pl.idx.is_none()
                        && pl.dbit.is_none()
                        && pure(e)
                        && unused_data::quiet(e, &vars)
                }
                St::Add(pl, _) | St::SetBit(pl, _) | St::ToggleBit(pl) | St::Clear(pl) | St::ClearMem(pl, _) => {
                    matches!(pl.base, Base::Var(v) if dead(v)) && pl.idx.is_none() && pl.dbit.is_none()
                }
                _ => false,
            };
            changed |= drop;
            !drop
        });
    }
    if !changed {
        return None;
    }
    for (i, v) in q.vars.iter_mut().enumerate() {
        if dead(i) {
            v.init = None;
        }
    }
    Some(q)
}

/// PIC16 typed-source guard: no operation can alter or observe the page latch, including
/// its interrupt shadow, indirect registers, pointer parameters and register aliases. The
/// emitted raw assembly must be checked separately by the code generator.
pub(crate) fn preserves_page_zero(p: &Program, tgt: &crate::codegen::Target) -> bool {
    struct Uses {
        bad: bool,
        pointers: bool,
        special: Vec<u32>,
    }
    impl Uses {
        fn access(&mut self, pl: &Place, bytes: u32) {
            match &pl.base {
                Base::Ptr(_) => self.bad |= self.pointers,
                Base::Abs { addr, name } => {
                    self.bad |= pl.idx.is_some()
                        || crate::ir::indirect_sfr(name)
                        || (0..bytes).any(|off| {
                            let a = addr.saturating_add(pl.off).saturating_add(off);
                            matches!(a & 0x7f, 0 | 1 | 2 | 10) || self.special.contains(&a)
                        });
                }
                _ => {}
            }
        }
    }
    impl Visit for Uses {
        fn place(&mut self, pl: &Place, _: Acc) {
            self.access(pl, pl.bytes());
        }
        fn ex(&mut self, e: &Ex) {
            if let ExK::Load(pl) | ExK::Addr(pl) = &e.k {
                self.access(pl, pl.bytes());
            }
        }
        fn stmt(&mut self, s: &S) {
            match &s.st {
                St::ClearMem(pl, bytes) => self.access(pl, *bytes),
                St::Copy { dst, src, bytes } => {
                    self.access(dst, *bytes);
                    self.access(src, *bytes);
                }
                _ => {}
            }
        }
    }
    let mut uses = Uses {
        bad: false,
        pointers: p.core_pointers,
        special: tgt.sfr.iter().filter(|(n, _)| n.to_ascii_uppercase().starts_with("PCL")).map(|(_, &a)| a).collect(),
    };
    w_block(&mut uses, &p.main.body);
    for f in &p.funcs {
        w_block(&mut uses, &f.body);
    }
    !uses.bad
}

mod array_init;
mod bit_store;
pub use bit_store::direct_bits;
pub(crate) mod byte_range;
pub use byte_range::narrow_bounded_sums;
mod address;
mod duplicate;
pub(crate) mod regvars;
pub use address::index_constants;
mod held_addresses;
mod known_ptr;
mod one_space;
mod result_place;
mod unused_data;
pub use duplicate::{OWN_RESULT, asm_name_from_interrupt, duplicate_for_interrupts};
pub use result_place::results_in_place;
pub use unused_data::drop_unused_data;

/// Where a routine is called: the caller, the statement and the arguments.
type CallSite = (FuncId, usize, Vec<(Place, Ex)>);

/// A routine called once, as a statement of its caller, that is handed one of the caller's own variables
/// (`Digits(n)` inside `FmtDec`, `OledGoto(line)` inside `OledTextGoto`) uses that variable as its parameter when the
/// caller does not read it again: the copy into the parameter goes, and so does the parameter's RAM. Run as a storage
/// trial after every pass that takes a routine's locals to be named only by that routine (the callee now reads and
/// writes one of its caller's). Not when the call is inside a loop, which would reach the read again.
pub fn coalesce_params(p: &Program, _tgt: &crate::codegen::Target) -> Option<Program> {
    let mut q = p.clone();
    let mut all = Facts::default();
    let mut per: Vec<Facts> = Vec::new();
    for f in &q.funcs {
        per.push(scan(&f.body));
    }
    for (_, body) in all_bodies(&mut q) {
        w_block(&mut all, body);
    }
    for f in &per {
        all.addr.extend(f.addr.iter());
    }
    let saved = saved_funcs(&q);
    // Entered from outside the calls this pass sees: handlers, C, raw assembly (`reachable_otherwise`), and the
    // routines a `Save` copies.
    let outside: HashSet<FuncId> = q.isrs.iter().map(|(f, _)| *f).chain(saved.iter().copied()).chain(reachable_otherwise(&q)).collect();
    // A variable another routine's parameter has become: renaming it in its own turn would leave that routine
    // naming a variable nothing sets any more (`Digits` reading `FmtDec`'s `n` after `n` became the caller's `w`).
    let mut targets: HashSet<VarId> = HashSet::new();
    let mut changed = false;
    for g in 0..q.funcs.len() {
        let gf = &q.funcs[g];
        if outside.contains(&g) || all.faddr.contains(&g) || per[g].asm || gf.reg {
            continue;
        }
        let Some(sites) = all.sites.get(&g) else { continue };
        if sites.len() != 1 {
            continue;
        }
        // The one caller and its top-level statement (one without blocks of its own) that makes the call, perhaps
        // as an argument of another call (`Close(Pad(Digits(n), width, fill))`).
        struct Find {
            g: FuncId,
            args: Option<Vec<(Place, Ex)>>,
        }
        impl Visit for Find {
            fn call(&mut self, f: FuncId, a: &[(Place, Ex)]) {
                if f == self.g {
                    self.args = Some(a.to_vec());
                }
            }
        }
        let mut found: Option<CallSite> = None;
        for (fi, func) in q.funcs.iter().enumerate() {
            if fi == g {
                continue;
            }
            for (k, st) in func.body.iter().enumerate() {
                if !sub_blocks_of(&st.st).is_empty() {
                    continue;
                }
                let mut fd = Find { g, args: None };
                w_block(&mut fd, std::slice::from_ref(st));
                if let Some(a) = fd.args {
                    found = Some((fi, k, a));
                }
            }
        }
        let Some((fi, k, args)) = found else { continue };
        let ff = &q.funcs[fi];
        if outside.contains(&fi) || per[fi].asm || ff.reg || crate::ir::has_jump_target(&ff.body) {
            continue;
        }
        // Reads of a variable in the calling statement: the argument must be the only one, so nothing in the
        // statement sees the variable after the callee has changed it.
        struct Reads(VarId, u32);
        impl Visit for Reads {
            fn ex(&mut self, e: &Ex) {
                if let ExK::Load(pl) | ExK::Addr(pl) = &e.k
                    && matches!(pl.base, Base::Var(v) | Base::Ptr(v) if v == self.0)
                {
                    self.1 += 1;
                }
            }
            fn place(&mut self, pl: &Place, a: Acc) {
                if a != Acc::Write && matches!(pl.base, Base::Var(v) | Base::Ptr(v) if v == self.0) {
                    self.1 += 1;
                }
            }
        }
        let after = scan(&ff.body[k + 1..]);
        let mut renames: Vec<(VarId, VarId)> = Vec::new();
        for (ai, (pl, e)) in args.iter().enumerate() {
            let Base::Var(pv) = pl.base else { continue };
            let ExK::Load(src) = &e.k else { continue };
            let Base::Var(qv) = src.base else { continue };
            let (pvar, qvar) = (&q.vars[pv], &q.vars[qv]);
            let whole = |x: &Place, n: u32| x.off == 0 && x.bit.is_none() && x.idx.is_none() && x.dbit.is_none() && x.bytes() == n;
            let _ = ai;
            let mut rd = Reads(qv, 0);
            w_block(&mut rd, std::slice::from_ref(&ff.body[k]));
            let other_args_read = rd.1 != 1;
            if pvar.kind != VarKind::Param
                || pvar.owner != Some(g)
                || pvar.by_ref
                || pvar.volatile
                || all.addr.contains(&pv)
                || q.funcs.iter().any(|x| x.result == Some(pv))
                || !matches!(qvar.kind, VarKind::Param | VarKind::Local)
                || qvar.owner != Some(fi)
                || qvar.by_ref
                || qvar.volatile
                || all.addr.contains(&qv)
                || ff.result == Some(qv)
                || pvar.ty != qvar.ty
                || pvar.bytes != qvar.bytes
                || !whole(pl, pvar.bytes)
                || !whole(src, qvar.bytes)
                || e.w as u32 != qvar.bytes * 8
                || after.read.contains(&qv)
                || after.written.contains(&qv)
                || other_args_read
                || renames.iter().any(|r| r.1 == qv)
                || targets.contains(&pv)
            {
                continue;
            }
            renames.push((pv, qv));
        }
        if renames.is_empty() {
            continue;
        }
        targets.extend(renames.iter().map(|r| r.1));
        for &(pv, qv) in &renames {
            let ren = |pl: &mut Place| {
                if pl.base == Base::Var(pv) {
                    pl.base = Base::Var(qv);
                } else if pl.base == Base::Ptr(pv) {
                    pl.base = Base::Ptr(qv);
                }
            };
            m_block(&mut q.funcs[g].body, &mut |e: &mut Ex| {
                if let ExK::Load(pl) | ExK::Addr(pl) = &mut e.k {
                    ren(pl);
                }
            });
            stmt_places(&mut q.funcs[g].body, &mut |pl: &mut Place| ren(pl), &mut |_| {});
            q.funcs[g].params.retain(|&x| x != pv);
        }
        each_call(&mut q.funcs[fi].body[k..k + 1], &mut |f: &mut FuncId, a: &mut Vec<(Place, Ex)>| {
            if *f == g {
                a.retain(|(pl, _)| !renames.iter().any(|r| pl.base == Base::Var(r.0)));
            }
        });
        // Statements of the callee were rescanned per routine above; recompute before the next routine.
        per[g] = scan(&q.funcs[g].body);
        changed = true;
    }
    changed.then_some(q)
}

/// A local that a top-level statement of its routine sets from a `ByVal` parameter (`code = Byte(ch)` at the top of
/// `PutCh`), where that is the parameter's only mention and nothing before it mentions the local, can live in the
/// parameter: the parameter's value is not needed after the copy, and the local's not before it. The copy goes (a
/// `movff` per byte, or a store and reload of `WREG`), and so does the local's RAM. Not in a routine with jump
/// targets (a `Goto` back would run the copy again) or raw assembly, nor for variables whose address is taken or
/// that a `Save` copies. Run as a storage trial, kept only when the program does not grow.
pub fn coalesce_copies(p: &Program, _tgt: &crate::codegen::Target) -> Option<Program> {
    let mut q = p.clone();
    let mut all = Facts::default();
    for (_, body) in all_bodies(&mut q) {
        w_block(&mut all, body);
    }
    let saved = saved_funcs(&q);
    // Mentions of `v` (reads, writes, address) in `b`.
    struct Count(VarId, u32);
    impl Visit for Count {
        fn ex(&mut self, e: &Ex) {
            if let ExK::Load(pl) | ExK::Addr(pl) = &e.k
                && matches!(pl.base, Base::Var(v) | Base::Ptr(v) if v == self.0)
            {
                self.1 += 1;
            }
        }
        fn place(&mut self, pl: &Place, _: Acc) {
            if matches!(pl.base, Base::Var(v) | Base::Ptr(v) if v == self.0) {
                self.1 += 1;
            }
        }
        fn stmt(&mut self, s: &S) {
            if let St::Save { items, .. } = &s.st
                && items.contains(&SaveIt::Var(self.0))
            {
                self.1 += 1;
            }
        }
    }
    let mentions = |b: &[S], v: VarId| {
        let mut c = Count(v, 0);
        w_block(&mut c, b);
        c.1
    };
    let whole = |x: &Place, n: u32| x.off == 0 && x.bit.is_none() && x.idx.is_none() && x.dbit.is_none() && x.bytes() == n;
    let same_kind = |a: &Ty, b: &Ty| a == b || matches!((a, b), (Ty::Char, Ty::Int(8, false)) | (Ty::Int(8, false), Ty::Char));
    let mut changed = false;
    for f in 0..q.funcs.len() {
        let ff = &q.funcs[f];
        if saved.contains(&f) || ff.reg || scan(&ff.body).asm || crate::ir::has_jump_target(&ff.body) {
            continue;
        }
        let mut t = 0;
        while t < q.funcs[f].body.len() {
            let body = &q.funcs[f].body;
            let found = (|| {
                let St::Assign(dst, e) = &body[t].st else { return None };
                let Base::Var(l) = dst.base else { return None };
                let inner = match &e.k {
                    ExK::Conv(x) if x.w == e.w => x.as_ref(),
                    _ => e,
                };
                let ExK::Load(src) = &inner.k else { return None };
                let Base::Var(pv) = src.base else { return None };
                let (lv, pvar) = (&q.vars[l], &q.vars[pv]);
                let ok = lv.kind == VarKind::Local && lv.owner == Some(f) && !lv.by_ref && !lv.volatile && lv.init.is_none()
                    && pvar.kind == VarKind::Param && pvar.owner == Some(f) && !pvar.by_ref && !pvar.volatile
                    // (a routine that is called may build its result in either: `results_in_place`)
                    && !q.funcs.iter().any(|g| g.result == Some(l) || g.result == Some(pv))
                    && !all.addr.contains(&l) && !all.addr.contains(&pv)
                    && lv.bytes == pvar.bytes && same_kind(&lv.ty, &pvar.ty) && e.w as u32 == lv.bytes * 8
                    && whole(dst, lv.bytes) && whole(src, pvar.bytes)
                    && mentions(body, pv) == 1 && mentions(&body[..t], l) == 0;
                ok.then_some((l, pv))
            })();
            let Some((l, pv)) = found else {
                t += 1;
                continue;
            };
            let ren = |pl: &mut Place| {
                if pl.base == Base::Var(l) {
                    pl.base = Base::Var(pv);
                } else if pl.base == Base::Ptr(l) {
                    // a pointer copy: what it points to is reached through the parameter now
                    pl.base = Base::Ptr(pv);
                }
            };
            let body = &mut q.funcs[f].body;
            body.remove(t);
            m_block(body, &mut |e: &mut Ex| {
                if let ExK::Load(pl) | ExK::Addr(pl) = &mut e.k {
                    ren(pl);
                }
            });
            stmt_places(body, &mut |pl: &mut Place| ren(pl), &mut |_| {});
            changed = true;
        }
    }
    changed.then_some(q)
}

/// A size-checked candidate without redundant entry clears of private local arrays.
pub fn without_array_clears(p: &Program, tgt: &crate::codegen::Target) -> Option<Program> {
    array_init::candidate(p, tgt)
}

/// Try phase-local storage reuse. Code generation accepts this candidate only when RAM and flash do not grow.
pub fn compact_storage(p: &Program, tgt: &crate::codegen::Target) -> Option<Program> {
    if opaque_ram(p, tgt) {
        return None;
    }
    let mut q = p.clone();
    reuse_locals(&mut q).then_some(q)
}

fn opaque_ram(p: &Program, tgt: &crate::codegen::Target) -> bool {
    opaque_ram_with(p, tgt, true)
}

/// `through_ptr` false ignores pointer-parameter accesses: a caller whose variable never has its address taken
/// (`scan(..).addr`) cannot be reached through one. A named special-function register is never frame RAM.
fn opaque_ram_with(p: &Program, tgt: &crate::codegen::Target, through_ptr: bool) -> bool {
    // Absolute RAM and indirect-register accesses may observe a local without naming it,
    // including from an interrupt handler while the leaf routine is running.
    struct Opaque<'a> {
        found: bool,
        tgt: &'a crate::codegen::Target,
        through_ptr: bool,
    }
    impl Visit for Opaque<'_> {
        fn place(&mut self, p: &Place, _: Acc) {
            match &p.base {
                Base::Ptr(_) => self.found |= self.through_ptr,
                Base::Abs { addr, name } => {
                    let sfr =
                        !crate::ir::indirect_sfr(name) && p.idx.is_none() && self.tgt.sfr.get(name.as_str()).is_some_and(|a| a == addr);
                    if !self.through_ptr && sfr {
                        return;
                    }
                    self.found |= p.idx.is_some()
                        || crate::ir::indirect_sfr(name)
                        || (0..p.bytes()).any(|off| {
                            let a = addr.saturating_add(p.off).saturating_add(off);
                            if let Some(mem) = &self.tgt.pic16 {
                                mem.gpr.iter().any(|&(s, e)| (s..e).contains(&a))
                                    || (mem.common.0..mem.common.1).contains(&(a & 0x7f))
                                    || a >= 0x2000
                            } else {
                                (self.tgt.access.0..self.tgt.access.1).contains(&a)
                                    || self.tgt.ram.iter().any(|&(s, e)| (s..e).contains(&a))
                            }
                        });
                }
                _ => {}
            }
        }
        fn ex(&mut self, e: &Ex) {
            if let ExK::Load(pl) | ExK::Addr(pl) = &e.k {
                self.place(pl, Acc::Read);
            }
        }
    }
    let mut opaque = Opaque { found: false, tgt, through_ptr };
    w_block(&mut opaque, &p.main.body);
    for f in &p.funcs {
        w_block(&mut opaque, &f.body);
    }
    opaque.found
}

/// Share equal-sized scalar locals with disjoint top-level statement intervals. Structured
/// statements are indivisible intervals, so loop backedges cannot invalidate the analysis.
/// Each local must start with a whole assignment that does not read its previous value.
fn reuse_locals(p: &mut Program) -> bool {
    if p.funcs.iter().any(|f| scan(&f.body).asm) || scan(&p.main.body).asm {
        return false;
    }
    struct Unsafe(bool);
    impl Visit for Unsafe {
        fn stmt(&mut self, s: &S) {
            self.0 |= matches!(s.st, St::Goto(_) | St::Label(_) | St::GoSub(_) | St::SubRet | St::Save { .. });
        }
        fn place(&mut self, p: &Place, _: Acc) {
            self.0 |= matches!(p.base, Base::Abs { .. } | Base::Ptr(_));
        }
        fn ex(&mut self, e: &Ex) {
            if let ExK::Load(pl) | ExK::Addr(pl) = &e.k {
                self.place(pl, Acc::Read);
            }
        }
    }
    // Known callees may use their own frames while this frame remains live. Unknown
    // effects and recursive entry retain the reference storage scheme.
    let effects = crate::ir::routine_effects(p);
    let mut changed = false;
    for fi in 0..p.funcs.len() {
        let f = &p.funcs[fi];
        if f.reg || effects[fi].is_none() {
            continue;
        }
        struct Calls(HashSet<FuncId>);
        impl Visit for Calls {
            fn call(&mut self, f: FuncId, _: &[(Place, Ex)]) {
                self.0.insert(f);
            }
        }
        let mut calls = Calls(HashSet::new());
        w_block(&mut calls, &f.body);
        if calls.0.iter().any(|&callee| {
            effects[callee]
                .as_ref()
                .is_none_or(|e| callee == fi || e.reads.iter().chain(e.writes.iter()).any(|&v| p.vars[v].owner == Some(fi)))
        }) {
            continue;
        }
        let mut unsafe_uses = Unsafe(false);
        w_block(&mut unsafe_uses, &f.body);
        if unsafe_uses.0 {
            continue;
        }
        let mut outside = scan(&p.main.body);
        for (j, other) in p.funcs.iter().enumerate() {
            if j != fi {
                let facts = scan(&other.body);
                outside.read.extend(facts.read);
                outside.written.extend(facts.written);
                outside.addr.extend(facts.addr);
            }
        }
        let facts = scan(&f.body);
        let statements: Vec<Facts> = f.body.iter().map(|s| scan(std::slice::from_ref(s))).collect();
        let mut intervals = Vec::new();
        for (v, var) in p.vars.iter().enumerate() {
            if var.kind != VarKind::Local
                || var.owner != Some(fi)
                || var.volatile
                || var.by_ref
                || var.init.is_some()
                || !matches!(var.ty, Ty::Int(..) | Ty::Bool)
                || facts.addr.contains(&v)
                || outside.read.contains(&v)
                || outside.written.contains(&v)
                || outside.addr.contains(&v)
            {
                continue;
            }
            // Entry clears may be dropped only after proving the first real use overwrites all bytes.
            let uses: Vec<usize> = f
                .body
                .iter()
                .enumerate()
                .filter_map(|(i, s)| {
                    if matches!(&s.st, St::Clear(pl) if whole_var(pl, &p.vars) == Some(v)) {
                        return None;
                    }
                    let u = &statements[i];
                    (u.read.contains(&v) || u.written.contains(&v)).then_some(i)
                })
                .collect();
            let (Some(&first), Some(&last)) = (uses.first(), uses.last()) else { continue };
            if !matches!(&f.body[first].st, St::Assign(pl, e)
                if whole_var(pl, &p.vars) == Some(v) && !e.touches(v, true))
            {
                continue;
            }
            // A later clear is a real write, not an entry initialization.
            if f.body[first..].iter().any(|s| matches!(&s.st, St::Clear(pl) if whole_var(pl, &p.vars) == Some(v))) {
                continue;
            }
            intervals.push((first, last, v));
        }
        intervals.sort_unstable();
        let mut slots: Vec<(usize, VarId)> = Vec::new();
        let mut rename = HashMap::new();
        for (first, last, v) in intervals {
            if let Some(slot) =
                slots.iter_mut().find(|(end, old)| *end < first && p.vars[*old].ty == p.vars[v].ty && p.vars[*old].bytes == p.vars[v].bytes)
            {
                rename.insert(v, slot.1);
                slot.0 = last;
            } else {
                slots.push((last, v));
            }
        }
        if rename.is_empty() {
            continue;
        }
        let body = &mut p.funcs[fi].body;
        body.retain(|s| !matches!(&s.st, St::Clear(pl) if matches!(pl.base, Base::Var(v) if rename.contains_key(&v))));
        let mut remap = |pl: &mut Place| {
            if let Base::Var(v) = &mut pl.base
                && let Some(&to) = rename.get(v)
            {
                *v = to;
            }
        };
        stmt_places(body, &mut remap, &mut |_| {});
        m_block(body, &mut |e| {
            if let ExK::Load(pl) | ExK::Addr(pl) = &mut e.k {
                remap(pl);
            }
        });
        changed = true;
    }
    changed
}

/// Remove scalar globals whose only uses are side-effect-free updates of themselves.
/// Check the remaining program after removing each candidate's stores: this also excludes
/// conditions, aliases, interrupt uses, and writes in forms we do not understand.
pub fn without_dead_updates(p: &Program, tgt: &crate::codegen::Target) -> Option<Program> {
    fn safe(e: &Ex, vars: &[Var]) -> bool {
        match &e.k {
            ExK::Const(_) | ExK::FuncAddr(_) | ExK::FlashAddr(..) => true,
            ExK::Load(pl) => {
                matches!(pl.base, Base::Var(v) if !vars[v].volatile && !vars[v].by_ref) && pl.idx.is_none() && pl.dbit.is_none()
            }
            ExK::Neg(x) | ExK::Com(x) | ExK::Conv(x) | ExK::NotB(x) | ExK::Abs(x) => safe(x, vars),
            ExK::Bin(_, a, b) | ExK::Cmp(_, a, b) | ExK::AndAlso(a, b) | ExK::OrElse(a, b) => safe(a, vars) && safe(b, vars),
            _ => false,
        }
    }
    let mut q = p.clone();
    // Raw assembly can access RAM through an address or an alias, not just a symbol name.
    struct Indirect<'a> {
        found: bool,
        tgt: &'a crate::codegen::Target,
    }
    impl Visit for Indirect<'_> {
        fn place(&mut self, p: &Place, _: Acc) {
            if let Base::Abs { addr, name } = &p.base {
                let ram = (0..p.bytes()).any(|off| {
                    let a = addr.saturating_add(p.off).saturating_add(off);
                    if let Some(mem) = &self.tgt.pic16 {
                        mem.gpr.iter().any(|&(s, e)| a >= s && a < e) || (mem.common.0..mem.common.1).contains(&(a & 0x7f)) || a >= 0x2000
                    } else {
                        (self.tgt.access.0..self.tgt.access.1).contains(&a) || self.tgt.ram.iter().any(|&(s, e)| a >= s && a < e)
                    }
                });
                self.found |= ram || p.idx.is_some() || crate::ir::indirect_sfr(name);
            }
        }
    }
    struct Candidates<'a> {
        vars: &'a [Var],
        ids: HashSet<VarId>,
    }
    impl Visit for Candidates<'_> {
        fn stmt(&mut self, s: &S) {
            match &s.st {
                St::Assign(pl, e) => {
                    if let Some(v) = whole_var(pl, self.vars)
                        && e.touches(v, true)
                    {
                        self.ids.insert(v);
                    }
                }
                St::Add(pl, _) => {
                    if let Some(v) = whole_var(pl, self.vars) {
                        self.ids.insert(v);
                    }
                }
                _ => {}
            }
        }
    }
    let mut candidates = Candidates { vars: &p.vars, ids: HashSet::new() };
    for (_, body) in all_bodies(&mut q) {
        let f = scan(body);
        let mut indirect = Indirect { found: false, tgt };
        w_block(&mut indirect, body);
        w_block(&mut candidates, body);
        if f.asm || f.save_func || indirect.found {
            return None;
        }
    }
    // Each candidate requires a whole-program check; bound compile time on large modules.
    if candidates.ids.iter().filter(|&&v| p.vars[v].kind == VarKind::Global).count() > 16 {
        return None;
    }
    let mut changed = false;
    for v in 0..q.vars.len() {
        if !candidates.ids.contains(&v) {
            continue;
        }
        let var = &q.vars[v];
        if var.kind != VarKind::Global || var.volatile || var.by_ref || !matches!(var.ty, Ty::Int(..) | Ty::Bool) {
            continue;
        }
        let mut trial = q.clone();
        let vars = trial.vars.clone();
        let mut removed = false;
        for (_, body) in all_bodies(&mut trial) {
            retain_stmts(body, &mut |s| {
                let drop = match &s.st {
                    St::Assign(pl, e) => whole_var(pl, &vars) == Some(v) && safe(e, &vars),
                    St::Add(pl, _) | St::Clear(pl) => whole_var(pl, &vars) == Some(v),
                    _ => false,
                };
                removed |= drop;
                !drop
            });
        }
        if !removed {
            continue;
        }
        let mut used = false;
        for (_, body) in all_bodies(&mut trial) {
            let f = scan(body);
            used |= f.read.contains(&v) || f.written.contains(&v) || f.addr.contains(&v);
        }
        if !used {
            trial.vars[v].init = None;
            q = trial;
            changed = true;
        }
    }
    changed.then_some(q)
}

/// A routine whose last statement is `Result = G(..)` and that uses its `Result` nowhere else (no early `Return`, no other
/// write) needs no copy of its own: it shares `G`'s `Result` object, and its callers read that. This removes a
/// `movff` pair per byte at every such hop (`ADin` -> `AdcRead` -> `Convert`), the entry clear of the `Result`, and its RAM.
/// Skipped for byte results (they travel in W), routines in a call cycle, routines a handler can reach (an interrupt
/// calling `G` would overwrite a result its caller has not read yet), and routines reachable other than by a plain call.
fn share_results(p: &mut Program) -> bool {
    struct Calls(HashSet<FuncId>);
    impl Visit for Calls {
        fn call(&mut self, f: FuncId, _: &[(Place, Ex)]) {
            self.0.insert(f);
        }
    }
    let n = p.funcs.len();
    let calls: Vec<HashSet<FuncId>> = p
        .funcs
        .iter()
        .map(|f| {
            let mut c = Calls(HashSet::new());
            w_block(&mut c, &f.body);
            c.0
        })
        .collect();
    let reach = |from: FuncId| -> HashSet<FuncId> {
        let mut seen = HashSet::new();
        let mut todo = vec![from];
        while let Some(f) = todo.pop() {
            for &g in &calls[f] {
                if seen.insert(g) {
                    todo.push(g);
                }
            }
        }
        seen
    };
    let mut hot: HashSet<FuncId> = reachable_otherwise(p);
    for &(h, _) in &p.isrs {
        hot.insert(h);
        hot.extend(reach(h));
    }
    for (f, _) in p.funcs.iter().enumerate() {
        if p.funcs[f].reg {
            hot.insert(f);
        }
    }
    let mut asm_lines: Vec<String> = Vec::new();
    {
        let mut refs: Vec<&String> = Vec::new();
        for b in p.funcs.iter().map(|f| &f.body).chain(std::iter::once(&p.main.body)) {
            collect_asm(b, &mut refs);
        }
        asm_lines.extend(refs.into_iter().cloned());
    }
    let mut changed = false;
    'next: for fi in 0..n {
        let Some(rv) = p.funcs[fi].result else { continue };
        if hot.contains(&fi) {
            continue;
        }
        let var = &p.vars[rv];
        if var.kind != VarKind::Result || var.owner != Some(fi) || var.by_ref || var.volatile || !matches!(var.ty, Ty::Int(w, _) if w >= 16)
        {
            continue;
        }
        // The body ends with the statement, then the routine's own closing `Return`.
        let blen = p.funcs[fi].body.len();
        let k = if matches!(p.funcs[fi].body.last().map(|s| &s.st), Some(St::Return)) { blen.wrapping_sub(2) } else { continue };
        let Some(last) = p.funcs[fi].body.get(k) else { continue };
        let St::Assign(pl, ex) = &last.st else { continue };
        let ExK::Call(g, _) = &ex.k else { continue };
        let g = *g;
        if !(matches!(pl.base, Base::Var(v) if v == rv)
            && pl.off == 0
            && pl.bit.is_none()
            && pl.idx.is_none()
            && pl.dbit.is_none()
            && pl.ty == var.ty)
        {
            continue;
        }
        let Some(gv) = p.funcs[g].result else { continue };
        let gvar = &p.vars[gv];
        if g == fi
            || hot.contains(&g)
            || gvar.kind != VarKind::Result
            || gvar.owner != Some(g)
            || gvar.by_ref
            || gvar.volatile
            || gvar.ty != var.ty
        {
            continue;
        }
        if reach(g).contains(&g) || reach(g).contains(&fi) {
            continue;
        }
        if asm_lines.iter().any(|l| l.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_')).any(|t| t == var.asm)) {
            continue;
        }
        // Every other mention of `rv`: only whole-object clears at the top level of the routine's own body, and loads.
        struct Uses {
            rv: VarId,
            bad: bool,
            places: usize,
            ret: bool,
        }
        impl Visit for Uses {
            fn place(&mut self, p: &Place, _: Acc) {
                if matches!(p.base, Base::Var(v) | Base::Ptr(v) if v == self.rv) {
                    self.places += 1;
                }
            }
            fn ex(&mut self, e: &Ex) {
                if let ExK::Addr(p) = &e.k
                    && matches!(p.base, Base::Var(v) | Base::Ptr(v) if v == self.rv)
                {
                    self.bad = true;
                }
            }
            fn stmt(&mut self, s: &S) {
                match &s.st {
                    St::Return | St::Goto(_) | St::GoSub(_) | St::SubRet | St::Label(_) => self.ret = true,
                    St::Save { items, .. } if items.contains(&SaveIt::Var(self.rv)) => self.bad = true,
                    _ => {}
                }
            }
        }
        let mut u = Uses { rv, bad: false, places: 0, ret: false };
        for b in p.funcs.iter().map(|f| &f.body).chain(std::iter::once(&p.main.body)) {
            w_block(&mut u, b);
        }
        // An early `Return`, a jump or a label in this routine could leave `Result` unset (it would read 0 before).
        let mut own = Uses { rv, bad: false, places: 0, ret: false };
        w_block(&mut own, &p.funcs[fi].body[..=k]);
        u.ret = own.ret;
        let body = &p.funcs[fi].body;
        let mut clears = 0;
        for s in &body[..k] {
            if let St::Clear(c) = &s.st
                && matches!(c.base, Base::Var(v) if v == rv)
                && c.off == 0
                && c.idx.is_none()
                && c.bit.is_none()
                && c.dbit.is_none()
            {
                clears += 1;
            }
        }
        // `places` counts the clears, the final target, and nothing else.
        if u.bad || u.ret || u.places != clears + 1 {
            continue 'next;
        }
        // Apply: the final assignment becomes a plain call, the clears go, and every read of `rv` reads `gv`.
        let body = &mut p.funcs[fi].body;
        let ret = body.pop().unwrap();
        let last = body.pop().unwrap();
        let St::Assign(_, Ex { k: ExK::Call(g, args), .. }) = last.st else { unreachable!() };
        body.retain(|s| !matches!(&s.st, St::Clear(c) if matches!(c.base, Base::Var(v) if v == rv)));
        body.push(S { st: St::Call(g, args), span: last.span });
        body.push(ret);
        for f in p.funcs.iter_mut() {
            if f.result == Some(rv) {
                f.result = Some(gv);
            }
        }
        let mut rename = |e: &mut Ex| {
            if let ExK::Load(pl) = &mut e.k
                && matches!(pl.base, Base::Var(v) if v == rv)
            {
                pl.base = Base::Var(gv);
            }
        };
        for f in p.funcs.iter_mut() {
            m_block(&mut f.body, &mut rename);
        }
        m_block(&mut p.main.body, &mut rename);
        changed = true;
        // The call graph and the hot set are unchanged by this rewrite; the next candidate may chain onto `gv`.
    }
    changed
}

/// True when the routine calls nothing (no call, `GoSub` or `Asm` block), so it cannot run again while one of its
/// own activations is still using its variables.
fn leaf(body: &[S]) -> bool {
    struct Calls(bool);
    impl Visit for Calls {
        fn ex(&mut self, e: &Ex) {
            if matches!(e.k, ExK::Call(..)) {
                self.0 = true;
            }
        }
        fn stmt(&mut self, s: &S) {
            if matches!(s.st, St::Call(..) | St::GoSub(_) | St::Asm(_)) {
                self.0 = true;
            }
        }
    }
    let mut c = Calls(false);
    w_block(&mut c, body);
    !c.0
}

/// A routine that ends with `Result = v`, `v` a scalar local of the same type, keeps its value in `v` itself:
/// `v` becomes the routine's result and the final copy goes (with it, a callee-side `movff` per byte). Only when
/// nothing else in the routine touches `Result` but whole-object clears at its top level (which go too: `v` holds the
/// value), and no `Return`, jump or label could leave the routine before the copy (it would have returned the old
/// `Result`, not `v`).
fn coalesce_results(p: &mut Program) -> bool {
    let mut asm_lines: Vec<String> = Vec::new();
    {
        let mut refs: Vec<&String> = Vec::new();
        for b in p.funcs.iter().map(|f| &f.body).chain(std::iter::once(&p.main.body)) {
            collect_asm(b, &mut refs);
        }
        asm_lines.extend(refs.into_iter().cloned());
    }
    let named = |asm: &str| asm_lines.iter().any(|l| l.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_')).any(|t| t == asm));
    let whole = |pl: &Place, v: VarId, ty: &Ty| {
        matches!(pl.base, Base::Var(x) if x == v)
            && pl.off == 0
            && pl.bit.is_none()
            && pl.idx.is_none()
            && pl.dbit.is_none()
            && pl.ty == *ty
    };
    struct Uses {
        v: VarId,
        loads: usize,
        writes: usize,
        bad: bool,
        jump: bool,
    }
    impl Visit for Uses {
        fn place(&mut self, p: &Place, _: Acc) {
            if matches!(p.base, Base::Var(x) | Base::Ptr(x) if x == self.v) {
                self.writes += 1;
            }
        }
        fn ex(&mut self, e: &Ex) {
            match &e.k {
                ExK::Load(p) if matches!(p.base, Base::Var(x) | Base::Ptr(x) if x == self.v) => self.loads += 1,
                ExK::Addr(p) if matches!(p.base, Base::Var(x) | Base::Ptr(x) if x == self.v) => self.bad = true,
                _ => {}
            }
        }
        fn stmt(&mut self, s: &S) {
            match &s.st {
                St::Return | St::Goto(_) | St::GoSub(_) | St::SubRet | St::Label(_) => self.jump = true,
                St::Save { items, .. } if items.contains(&SaveIt::Var(self.v)) => self.bad = true,
                St::StrSet { parts, .. }
                    if parts.iter().any(|q| matches!(q, StrSrc::Ram(pl) if matches!(pl.base, Base::Var(x) if x == self.v))) =>
                {
                    self.bad = true
                }
                St::Copy { src, .. } if matches!(src.base, Base::Var(x) if x == self.v) => self.bad = true,
                _ => {}
            }
        }
    }
    // A routine called through its address, from `Asm` or from C expects its `Result` where it always was.
    let other_callers = reachable_otherwise(p);
    let mut changed = false;
    for fi in 0..p.funcs.len() {
        if p.funcs[fi].reg || other_callers.contains(&fi) {
            continue;
        }
        let Some(rv) = p.funcs[fi].result else { continue };
        let rvar = &p.vars[rv];
        if rvar.kind != VarKind::Result
            || rvar.owner != Some(fi)
            || rvar.by_ref
            || rvar.volatile
            || rvar.init.is_some()
            || !matches!(rvar.ty, Ty::Int(..))
        {
            continue;
        }
        let rty = rvar.ty.clone();
        let body = &p.funcs[fi].body;
        if !matches!(body.last().map(|s| &s.st), Some(St::Return)) || body.len() < 2 {
            continue;
        }
        let k = body.len() - 2;
        let St::Assign(pl, ex) = &body[k].st else { continue };
        // `Result = r` with `r` wider than `Result` (`Isqrt`: LongWord into Word) also qualifies: the low bytes of `r`
        // are the result, and the callers read them through places of the narrower type. Only in a routine that calls
        // nothing (below), so `r` is not live in a second activation.
        let (q, narrow) = match &ex.k {
            ExK::Load(q) => (q, false),
            ExK::Conv(inner) => match &inner.k {
                ExK::Load(q) if inner.w > ex.w => (q, true),
                _ => continue,
            },
            _ => continue,
        };
        let Base::Var(v) = q.base else { continue };
        if !whole(pl, rv, &rty) || v == rv || ex.w != pl.width() {
            continue;
        }
        if narrow {
            if !matches!(q.ty, Ty::Int(..)) || !whole(q, v, &q.ty.clone()) || q.bytes() <= rvar.bytes {
                continue;
            }
        } else if !whole(q, v, &rty) || ex.w != q.width() {
            continue;
        }
        let vvar = &p.vars[v];
        // A `ByVal` parameter serves as well as a local (the caller stores the argument in it and reads the result
        // from it), in a routine that calls nothing: it cannot then be entered again while the value is in use.
        let is_param = vvar.kind == VarKind::Param && p.funcs[fi].params.contains(&v) && leaf(body);
        if !(vvar.kind == VarKind::Local || is_param) || vvar.owner != Some(fi) || vvar.by_ref || vvar.volatile || vvar.init.is_some() {
            continue;
        }
        if narrow {
            if vvar.bytes != q.bytes() || !leaf(&p.funcs[fi].body) {
                continue;
            }
        } else if vvar.bytes != rvar.bytes {
            continue;
        }
        if named(&rvar.asm) || named(&vvar.asm) {
            continue;
        }
        // In the routine, before the copy: no load of `Result`, only top-level whole clears of it, no way out.
        let mut own = Uses { v: rv, loads: 0, writes: 0, bad: false, jump: false };
        w_block(&mut own, &body[..k]);
        let clears = body[..k].iter().filter(|s| matches!(&s.st, St::Clear(c) if whole(c, rv, &rty))).count();
        if own.bad || own.jump || own.loads > 0 || own.writes != clears {
            continue;
        }
        let mut vu = Uses { v, loads: 0, writes: 0, bad: false, jump: false };
        w_block(&mut vu, &body[..k]);
        if vu.bad {
            continue;
        }
        // Elsewhere `Result` may only be read (those loads are renamed).
        let mut other = Uses { v: rv, loads: 0, writes: 0, bad: false, jump: false };
        for (g, f) in p.funcs.iter().enumerate() {
            if g != fi {
                w_block(&mut other, &f.body);
            }
        }
        w_block(&mut other, &p.main.body);
        if other.bad || other.writes > 0 {
            continue;
        }
        let body = &mut p.funcs[fi].body;
        body.remove(k);
        body.retain(|s| !matches!(&s.st, St::Clear(c) if whole(c, rv, &rty)));
        p.funcs[fi].result = Some(v);
        if !is_param {
            p.vars[v].kind = VarKind::Result;
        }
        let mut rename = |e: &mut Ex| {
            if let ExK::Load(pl) = &mut e.k
                && matches!(pl.base, Base::Var(x) if x == rv)
            {
                pl.base = Base::Var(v);
            }
        };
        for f in p.funcs.iter_mut() {
            m_block(&mut f.body, &mut rename);
        }
        m_block(&mut p.main.body, &mut rename);
        changed = true;
    }
    changed
}

/// A counted loop whose body never mentions its variable counts with that variable instead of a hidden byte
/// (`Count` followed by the store of the last value). The variable then holds the count while the loop runs,
/// so a global is used only when nothing outside the main program mentions it (an interrupt handler or a routine
/// it calls could otherwise see the count).
fn share_counters(p: &mut Program) -> bool {
    let vars = p.vars.clone();
    let mut outside: HashSet<VarId> = HashSet::new();
    let mut read: HashSet<VarId> = HashSet::new();
    for (owner, body) in all_bodies(p) {
        read.extend(scan(body).read);
        if owner.is_some() {
            let f = scan(body);
            outside.extend(f.read);
            outside.extend(f.written);
        }
    }
    fn walk(blk: &mut [S], vars: &[Var], outside: &HashSet<VarId>, read: &HashSet<VarId>) -> bool {
        let mut changed = false;
        for i in 0..blk.len() {
            for sub in blocks_mut(&mut blk[i].st) {
                changed |= walk(sub, vars, outside, read);
            }
            if i + 1 >= blk.len() {
                continue;
            }
            let target = match (&blk[i].st, &blk[i + 1].st) {
                (St::Count { counter, step: None, body, .. }, St::Assign(vp, e)) => match (&counter.base, whole_var(vp, vars)) {
                    (Base::Var(h), Some(v))
                        if vars[*h].kind == VarKind::Hidden
                            && *h != v
                            && vars[v].bytes == 1
                            && !vars[v].volatile
                            // A variable nothing reads is dropped with its stores, so a hidden counter is the cheaper one.
                            && read.contains(&v)
                            && e.as_const().is_some()
                            && (vars[v].kind != VarKind::Global || !outside.contains(&v))
                            && !blocks_count_loop(body, v, true, true) =>
                    {
                        Some(vp.clone())
                    }
                    _ => None,
                },
                _ => None,
            };
            if let Some(vp) = target
                && let St::Count { counter, .. } = &mut blk[i].st
            {
                *counter = vp;
                changed = true;
            }
        }
        changed
    }
    let mut changed = false;
    for (_, body) in all_bodies(p) {
        changed |= walk(body, &vars, &outside, &read);
    }
    changed
}

/// Whether these statements write variable `v` or take its address (a write through a pointer reaches `v` only by an
/// address taken somewhere, which the caller's "no mention outside the loops" test excludes).
fn writes_var(b: &[S], v: VarId) -> bool {
    struct W(VarId, bool);
    impl Visit for W {
        fn ex(&mut self, e: &Ex) {
            if let ExK::Addr(p) = &e.k {
                self.1 |= matches!(p.base, Base::Var(x) if x == self.0);
            }
        }
        fn place(&mut self, p: &Place, a: Acc) {
            self.1 |= a != Acc::Read && matches!(p.base, Base::Var(x) if x == self.0);
        }
        fn stmt(&mut self, s: &S) {
            self.1 |= matches!(s.st, St::Asm(_));
        }
    }
    let mut w = W(v, false);
    w_block(&mut w, b);
    w.1
}

/// A C `for` loop reaches the optimiser as `i = a; while (i < c) { body; i += s; }`. Written as a `St::For` it gets
/// everything the counted loops get: no entry test when it surely runs, the end test as an equality, the step before
/// the test, a walk through an array by FSR0 and a `decfsz` count. The two differ only after the loop (a `For` leaves the
/// last value taken, C one step past), so `free_loop_ends` calls this for a variable only to keep the change when
/// nothing reads the variable outside such loops.
///
/// The loop must be exactly that shape: the variable a whole scalar, the start not reading it, the test a comparison of
/// the variable with a constant, the last statement of the body the step by a constant of at most 127, nothing else in
/// the body writing the variable or taking its address, no raw assembly, `goto` or label (but for the `continue` label
/// just before the step, which becomes `St::Continue` when no loop lies between it and the jump), and the limit and
/// the steps never leave the type (C would wrap, a `For` stops). Returns whether a loop was changed.
fn recover_for(body: &mut Vec<S>, v: VarId, vars: &[Var]) -> bool {
    let root = body.clone();
    recover_in(body, v, vars, &root)
}

/// Whether some `while` of `body` tests `v`: the only loops `recover_for` can change (a cheap test before it clones).
fn while_on(body: &[S], v: VarId) -> bool {
    body.iter().any(|s| matches!(&s.st, St::While(c, _) if c.touches(v, true)) || sub_blocks_of(&s.st).into_iter().any(|b| while_on(b, v)))
}

fn recover_in(body: &mut Vec<S>, v: VarId, vars: &[Var], root: &[S]) -> bool {
    fn jumps_ok(b: &[S], lab: Option<crate::ir::LabelId>, in_loop: bool) -> bool {
        b.iter().all(|s| match &s.st {
            St::Goto(l) => Some(*l) == lab && !in_loop,
            // In a `while` a `continue` skips the step written at the end of the body, in a `For` it would run it (the
            // `continue` of a C `for` is a jump to the label before the step).
            St::Continue => in_loop,
            St::Label(_) | St::GoSub(_) | St::SubRet | St::Asm(_) | St::Save { .. } => false,
            St::While(..) | St::Repeat(..) | St::For { .. } | St::Count { .. } => {
                sub_blocks_of(&s.st).into_iter().all(|x| jumps_ok(x, lab, true))
            }
            _ => sub_blocks_of(&s.st).into_iter().all(|x| jumps_ok(x, lab, in_loop)),
        })
    }
    fn gotos(b: &[S], lab: crate::ir::LabelId) -> usize {
        b.iter()
            .map(|s| {
                usize::from(matches!(s.st, St::Goto(l) if l == lab))
                    + sub_blocks_of(&s.st).into_iter().map(|x| gotos(x, lab)).sum::<usize>()
            })
            .sum()
    }
    fn to_continue(b: &mut [S], lab: crate::ir::LabelId) {
        for s in b.iter_mut() {
            if matches!(s.st, St::Goto(l) if l == lab) {
                s.st = St::Continue;
            }
            for x in blocks_mut(&mut s.st) {
                to_continue(x, lab);
            }
        }
    }
    fn as_for(init: &S, lp: &S, v: VarId, vars: &[Var], root: &[S]) -> Option<S> {
        let St::Assign(vp, from) = &init.st else { return None };
        let St::While(cond, wb) = &lp.st else { return None };
        let ExK::Cmp(kind, a, b) = &cond.k else { return None };
        let ExK::Load(cp) = &a.k else { return None };
        let (w, sg) = (a.w, a.signed);
        if whole_var(vp, vars) != Some(v)
            || whole_var(cp, vars) != Some(v)
            || vp.width() != w
            || vp.signed() != sg
            || from.w != w
            || from.touches(v, true)
        {
            return None;
        }
        let c = b.as_const().filter(|_| b.w == w && b.signed == sg)?;
        let St::Add(sp, k) = &wb.last()?.st else { return None };
        if whole_var(sp, vars) != Some(v) {
            return None;
        }
        let step = as_i64(*k, w, true);
        if step == 0 || step.abs() > 127 || !(8..=32).contains(&w) {
            return None;
        }
        let (min, max) = if sg { (-(1i64 << (w - 1)), (1i64 << (w - 1)) - 1) } else { (0, (1i64 << w) - 1) };
        let c = as_i64(c, w, sg);
        let l = match (kind, step > 0) {
            (CmpKind::Lt, true) => c - 1,
            (CmpKind::Le, true) => c,
            (CmpKind::Gt, false) => c + 1,
            (CmpKind::Ge, false) => c,
            _ => return None,
        };
        if l < min || l > max || l + step < min || l + step > max {
            return None;
        }
        let mut inner = wb[..wb.len() - 1].to_vec();
        let lab = match inner.last().map(|s| &s.st) {
            Some(St::Label(l)) => Some(*l),
            _ => None,
        };
        if lab.is_some() {
            inner.pop();
        }
        if !jumps_ok(&inner, lab, false) || writes_var(&inner, v) {
            return None;
        }
        // The label is the one `continue` jumps to only when every jump to it is inside the loop (and there is one): a
        // label of the program's own at the end of the body, jumped to from elsewhere, must stay.
        if let Some(l) = lab
            && (gotos(&inner, l) == 0 || gotos(&inner, l) != gotos(root, l))
        {
            return None;
        }
        if let Some(l) = lab {
            to_continue(&mut inner, l);
        }
        let limit = Ex::konst(l as u32, w, sg);
        Some(S { st: St::For { var: vp.clone(), from: from.clone(), limit, step, body: inner, free: false }, span: lp.span })
    }
    let mut any = false;
    for s in body.iter_mut() {
        for b in blocks_mut(&mut s.st) {
            any |= recover_in(b, v, vars, root);
        }
    }
    let mut i = 0;
    while i + 1 < body.len() {
        if let Some(f) = as_for(&body[i], &body[i + 1], v, vars, root) {
            body[i] = f;
            body.remove(i + 1);
            any = true;
        }
        i += 1;
    }
    any
}

/// `T = v; v += k; ... T ...`, the value `v++` or `v--` has before the step, read once: what reads `T` reads `v`, and the
/// step comes after it (`*p++` reads through `p` and then steps it). `T = v; v += k; if (T == c)` steps first and
/// compares `v` with `c + k` (`while (n--)`), as a step changes equality with a constant by that step only.
///
/// The step also moves past a routine that is called (`send(*p++)`, `*p++ = receive()`), when `v` is a local or a parameter whose
/// address is not taken: no other routine can tell when it changes. (A routine called again before it returned has its variables
/// kept for it.)
fn sink_steps(p: &mut Program) -> bool {
    let Some(mut shared) = interrupt_vars(p) else { return false };
    shared.extend(address_taken_vars(p.funcs.iter().map(|f| f.body.as_slice()).chain(std::iter::once(p.main.body.as_slice()))));
    let vars = p.vars.clone();
    fn count(body: &[S], t: VarId) -> usize {
        body.iter()
            .map(|s| {
                let mut head = s.clone();
                for b in blocks_mut(&mut head.st) {
                    b.clear();
                }
                usize::from(crate::ir::mentions(std::slice::from_ref(&head), t))
                    + sub_blocks_of(&s.st).into_iter().map(|b| count(b, t)).sum::<usize>()
            })
            .sum()
    }
    /// `v += k`, written either way: the variable and `k`.
    fn step_of(st: &St, vars: &[Var]) -> Option<(VarId, u32)> {
        match st {
            St::Add(vp, k) => Some((whole_var(vp, vars)?, *k)),
            St::Assign(vp, e) => {
                let v = whole_var(vp, vars)?;
                let ExK::Bin(op @ (BinKind::Add | BinKind::Sub), a, k) = &e.k else { return None };
                let ExK::Load(ap) = &a.k else { return None };
                let k = k.as_const()?;
                (whole_var(ap, vars) == Some(v) && u32::from(e.w) == vars[v].bytes * 8)
                    .then(|| (v, if *op == BinKind::Add { k } else { k.wrapping_neg() }))
            }
            _ => None,
        }
    }
    /// The copy at `i` and the step after it: `(T, v, k)`, when `v` is a variable that only this code changes and reads.
    fn pair(blk: &[S], i: usize, vars: &[Var], shared: &HashSet<VarId>) -> Option<(VarId, VarId, u32)> {
        let St::Assign(tp, from) = &blk[i].st else { return None };
        let (v, k) = step_of(&blk[i + 1].st, vars)?;
        let t = whole_var(tp, vars)?;
        let ExK::Load(lp) = &from.k else { return None };
        let var = &vars[v];
        let ok = t != v
            && whole_var(lp, vars) == Some(v)
            && vars[t].kind == VarKind::Hidden
            && !vars[t].volatile
            && vars[t].bytes == var.bytes
            && !var.volatile
            && !var.by_ref
            && !shared.contains(&v)
            && matches!(var.kind, VarKind::Global | VarKind::Local | VarKind::Param);
        ok.then_some((t, v, k))
    }
    /// `if (T == c)` or `!=` with the `T` and `c` of the statement after the step: the arms' first condition then reads `v`
    /// and compares it with `c + k`. `T` is mentioned nowhere else.
    fn compare(st: &mut St, t: VarId, v: VarId, k: u32, vars: &[Var]) -> bool {
        let St::If(arms, _) = st else { return false };
        if arms.iter().skip(1).any(|(c, _)| c.touches(t, true)) {
            return false;
        }
        let Some((c, _)) = arms.first_mut() else { return false };
        let ExK::Cmp(CmpKind::Eq | CmpKind::Ne, a, b) = &mut c.k else { return false };
        let ExK::Load(ap) = &mut a.k else { return false };
        let Some(n) = b.as_const() else { return false };
        let bits = vars[v].bytes * 8;
        if whole_var(ap, vars) != Some(t) || u32::from(a.w) != bits || u32::from(b.w) != bits {
            return false;
        }
        ap.base = Base::Var(v);
        **b = Ex::konst(n.wrapping_add(k) & mask(b.w), b.w, b.signed);
        true
    }
    fn walk(blk: &mut Vec<S>, vars: &[Var], shared: &HashSet<VarId>, uses: &dyn Fn(VarId) -> usize) -> bool {
        let mut changed = false;
        for s in blk.iter_mut() {
            for sub in blocks_mut(&mut s.st) {
                changed |= walk(sub, vars, shared, uses);
            }
        }
        let mut i = 0;
        while i + 2 < blk.len() {
            let Some((t, v, k)) = pair(blk, i, vars, shared) else {
                i += 1;
                continue;
            };
            if uses(t) == 2 && compare(&mut blk[i + 2].st, t, v, k, vars) {
                blk.remove(i);
                changed = true;
            } else if let Some(end) = sunk(blk, i, t, v, vars, uses) {
                let rename = |pl: &mut Place| {
                    if pl.base == Base::Var(t) {
                        pl.base = Base::Var(v);
                    } else if pl.base == Base::Ptr(t) {
                        pl.base = Base::Ptr(v);
                    }
                };
                m_block(&mut blk[i + 2..=end], &mut |e: &mut Ex| {
                    if let ExK::Load(pl) | ExK::Addr(pl) = &mut e.k {
                        rename(pl);
                    }
                });
                stmt_places(&mut blk[i + 2..=end], &mut |pl: &mut Place| rename(pl), &mut |_| {});
                let step = blk.remove(i + 1);
                blk.insert(end, step);
                blk.remove(i);
                changed = true;
            }
            i += 1;
        }
        changed
    }
    /// The last statement the step at `i + 1` can move past, when the rewrite is allowed.
    fn sunk(blk: &[S], i: usize, t: VarId, v: VarId, vars: &[Var], uses: &dyn Fn(VarId) -> usize) -> Option<usize> {
        /// Whether the step can move past `s`, which runs to its end on every path, and reads `t` at most (a store to it, or its
        /// address, would not survive the renaming).
        fn passes(s: &S, t: VarId, calls: bool) -> bool {
            let reads = |e: &Ex| !e.touches(t, false) && (calls || !e.has_call());
            let place = |pl: &Place| pl.base != Base::Var(t) && pl.sel().all(reads);
            match &s.st {
                St::Assign(dst, e) => place(dst) && reads(e),
                St::Call(_, args) => calls && args.iter().all(|(d, e)| place(d) && reads(e)),
                St::FlashSeekAt(e) => reads(e),
                St::If(arms, other) => {
                    arms.iter().all(|(c, b)| reads(c) && b.iter().all(|s| passes(s, t, calls))) && other.iter().all(|s| passes(s, t, calls))
                }
                _ => false,
            }
        }
        let uses_in_all = uses(t);
        let calls = matches!(vars[v].kind, VarKind::Local | VarKind::Param);
        let (mut seen, mut end) = (1, None);
        for (j, s) in blk.iter().enumerate().skip(i + 2) {
            let one = std::slice::from_ref(s);
            if crate::ir::mentions(one, v) || !passes(s, t, calls) {
                break;
            }
            if crate::ir::mentions(one, t) {
                seen += count(one, t);
                end = Some(j);
            }
        }
        // All of `t`'s mentions are the copy and the statements passed.
        end.filter(|_| seen == uses_in_all)
    }
    let bodies: Vec<Vec<S>> = p.funcs.iter().map(|f| f.body.clone()).chain(std::iter::once(p.main.body.clone())).collect();
    let uses = |t: VarId| bodies.iter().map(|b| count(b, t)).sum::<usize>();
    let mut changed = false;
    for (_, body) in all_bodies(p) {
        if body.iter().any(|s| matches!(s.st, St::Asm(_))) {
            continue;
        }
        changed |= walk(body, &vars, &shared, &uses);
    }
    changed
}

/// Turns a free `For` that runs a known number of times, at most 255, and never mentions its one-byte variable into a
/// `Count` on that variable (`decfsz`). Not a loop that calls something: the two words saved are nothing beside the call,
/// and the counter, mentioned less often, can be laid out elsewhere and cost more than that.
fn count_down(body: &mut [S], vars: &[Var]) {
    for s in body {
        for b in blocks_mut(&mut s.st) {
            count_down(b, vars);
        }
        let St::For { var, from, limit, step, body, free: true } = &mut s.st else { continue };
        let Some(v) = whole_var(var, vars) else { continue };
        let (Some(a), Some(z)) = (from.as_const(), limit.as_const()) else { continue };
        let (w, sg) = (from.w, from.signed);
        let (a, z, k) = (as_i64(a, w, sg), as_i64(z, w, sg), *step);
        let span = if k > 0 { z - a } else { a - z };
        if vars[v].bytes != 1 || k == 0 || span < 0 || span / k.abs() >= 255 || blocks_count_loop(body, v, true, true) {
            continue;
        }
        let count = (span / k.abs() + 1) as u8;
        let body = std::mem::take(body);
        s.st = St::Count { counter: var.clone(), count, body, step: None };
    }
}

/// Marks the `For` loops whose variable nothing reads after the loop (`St::For::free`). The test is on mentions, not
/// on paths: every mention of the variable in its routine is the loop variable of a `For` or lies in the body of one,
/// so each use is preceded by that loop's own store of the start value. The variable is a whole scalar that is not
/// `Volatile` or `ByRef`; a global must be named in one routine only and be invisible to interrupt handlers.
fn free_loop_ends(p: &mut Program) {
    fn is_for_over(st: &St, v: VarId, vars: &[Var]) -> bool {
        matches!(st, St::For { var, .. } if whole_var(var, vars) == Some(v))
    }
    // A loop over the same variable inside would change what the outer one sees.
    fn nested(b: &[S], v: VarId, vars: &[Var]) -> bool {
        b.iter().any(|s| is_for_over(&s.st, v, vars) || matches!(&s.st, St::Count { .. } if crate::ir::mentions(std::slice::from_ref(s), v) && !sub_blocks_of(&s.st).iter().any(|x| crate::ir::mentions(x, v))) || sub_blocks_of(&s.st).into_iter().any(|x| nested(x, v, vars)))
    }
    // `v = e; while (..v..) { .. }`, a C loop that stays a `While` (a limit that is no constant): what it reads of `v` it
    // stored itself, provided no jump enters the loop from outside.
    fn own_loop(init: &S, lp: &S, v: VarId, vars: &[Var], root: &[S]) -> bool {
        let (St::Assign(vp, from), St::While(c, b)) = (&init.st, &lp.st) else { return false };
        whole_var(vp, vars) == Some(v) && !from.touches(v, true) && c.touches(v, true) && !nested(b, v, vars) && !entered(b, root)
    }
    // Whether a label inside `inner` is jumped to from elsewhere in the routine, or raw assembly might jump there.
    fn entered(inner: &[S], root: &[S]) -> bool {
        fn labels(b: &[S], out: &mut Vec<crate::ir::LabelId>) -> bool {
            b.iter().any(|s| {
                if let St::Label(l) = s.st {
                    out.push(l);
                }
                matches!(s.st, St::Asm(_) | St::SubRet) || sub_blocks_of(&s.st).into_iter().any(|x| labels(x, out))
            })
        }
        fn gotos(b: &[S], l: crate::ir::LabelId) -> usize {
            b.iter()
                .map(|s| {
                    usize::from(matches!(s.st, St::Goto(x) | St::GoSub(x) if x == l))
                        + sub_blocks_of(&s.st).into_iter().map(|x| gotos(x, l)).sum::<usize>()
                })
                .sum()
        }
        let mut here = Vec::new();
        labels(inner, &mut here) || here.into_iter().any(|l| gotos(root, l) != gotos(inner, l))
    }
    // A mention of `v` that is not covered by a loop over it.
    fn outside(body: &[S], v: VarId, vars: &[Var], root: &[S]) -> bool {
        let mut covered = vec![false; body.len()];
        for i in 1..body.len() {
            if own_loop(&body[i - 1], &body[i], v, vars, root) {
                (covered[i - 1], covered[i]) = (true, true);
            }
        }
        body.iter().zip(covered).any(|(s, covered)| {
            if covered {
                return false;
            }
            if let St::For { from, limit, body: b, .. } = &s.st
                && is_for_over(&s.st, v, vars)
            {
                return from.touches(v, true) || limit.touches(v, true) || nested(b, v, vars);
            }
            let mut head = s.clone();
            for b in blocks_mut(&mut head.st) {
                b.clear();
            }
            crate::ir::mentions(std::slice::from_ref(&head), v) || sub_blocks_of(&s.st).into_iter().any(|b| outside(b, v, vars, root))
        })
    }
    fn mark(body: &mut [S], ok: &HashSet<VarId>, vars: &[Var]) {
        for s in body {
            if let St::For { var, free, .. } = &mut s.st
                && let Some(v) = whole_var(var, vars)
            {
                *free = ok.contains(&v);
            }
            for b in blocks_mut(&mut s.st) {
                mark(b, ok, vars);
            }
        }
    }
    let vars = p.vars.clone();
    let seen = interrupt_vars(p);
    let n_bodies = p.funcs.len() + 1;
    let results: HashSet<VarId> = p.funcs.iter().filter_map(|f| f.result).collect();
    let named: Vec<Vec<bool>> = {
        let bodies: Vec<&[S]> = p.funcs.iter().map(|f| f.body.as_slice()).chain(std::iter::once(p.main.body.as_slice())).collect();
        (0..vars.len()).map(|v| bodies.iter().map(|b| crate::ir::mentions(b, v)).collect()).collect()
    };
    for bi in 0..n_bodies {
        let mut work: Vec<S> = if bi < p.funcs.len() { p.funcs[bi].body.clone() } else { p.main.body.clone() };
        let mut ok = HashSet::new();
        for (v, var) in vars.iter().enumerate() {
            // A routine's result is read by its callers (a parameter can be one, `coalesce_results`).
            if var.volatile
                || var.by_ref
                || !named[v][bi]
                || !matches!(var.kind, VarKind::Global | VarKind::Local | VarKind::Param)
                || results.contains(&v)
            {
                continue;
            }
            if var.kind == VarKind::Global && (named[v].iter().filter(|x| **x).count() != 1 || seen.as_ref().is_none_or(|s| s.contains(&v)))
            {
                continue;
            }
            // Loops from C: `while` forms of counted loops over `v`; kept as `For` only when that frees `v`.
            if while_on(&work, v) {
                let mut trial = work.clone();
                if recover_for(&mut trial, v, &vars) && !outside(&trial, v, &vars, &trial) {
                    work = trial;
                    ok.insert(v);
                    continue;
                }
            }
            if !outside(&work, v, &vars, &work) {
                ok.insert(v);
            }
        }
        mark(&mut work, &ok, &vars);
        count_down(&mut work, &vars);
        let body: &mut Vec<S> = if bi < p.funcs.len() { &mut p.funcs[bi].body } else { &mut p.main.body };
        *body = work;
    }
}

/// Whether any expression of the program (in any routine, at any depth) satisfies `f`.
pub fn any_ex(p: &Program, f: &dyn Fn(&Ex) -> bool) -> bool {
    struct Any<'a>(&'a dyn Fn(&Ex) -> bool, bool);
    impl Visit for Any<'_> {
        fn ex(&mut self, e: &Ex) {
            if (self.0)(e) {
                self.1 = true;
            }
        }
    }
    let mut a = Any(f, false);
    for b in p.funcs.iter().map(|f| &f.body).chain(std::iter::once(&p.main.body)) {
        w_block(&mut a, b);
    }
    a.1
}

// ---- constant-result routines and call-site specialisation -------------------------------------

/// A call of a routine whose whole body stores constants into its `Result` (the last one is the value), with
/// arguments that have no effect, is that constant. A call statement of a routine with an empty body and
/// effect-free arguments is dropped. After `specialize_best` has given `PinOk(18)` its own copy, that copy is
/// `Result = True` and the test in the caller disappears.
fn const_result_calls(p: &mut Program) -> bool {
    let mut known: HashMap<FuncId, Option<(u32, u8)>> = HashMap::new();
    for (i, f) in p.funcs.iter().enumerate() {
        if f.reg || f.no_inline || p.isrs.iter().any(|(h, _)| *h == i) {
            continue;
        }
        if f.body.is_empty() && f.result.is_none() {
            known.insert(i, None);
            continue;
        }
        let Some(r) = f.result else { continue };
        let mut last: Option<(u32, u8)> = None;
        let mut ok = !f.body.is_empty();
        for s in &f.body {
            match &s.st {
                St::Assign(pl, e)
                    if matches!(pl.base, Base::Var(v) if v == r)
                        && pl.off == 0
                        && pl.bit.is_none()
                        && pl.idx.is_none()
                        && pl.dbit.is_none()
                        && pl.width() == e.w
                        && e.as_const().is_some()
                        && !p.vars[r].volatile =>
                {
                    last = Some((e.as_const().unwrap(), e.w));
                }
                _ => {
                    ok = false;
                    break;
                }
            }
        }
        if ok && last.is_some() {
            known.insert(i, last);
        }
    }
    if known.is_empty() {
        return false;
    }
    let mut hit = false;
    for (_, body) in all_bodies(p) {
        m_block(body, &mut |e: &mut Ex| {
            if let ExK::Call(g, args) = &e.k
                && let Some(Some((k, w))) = known.get(g)
                && *w == e.w
                && args.iter().all(|(pl, a)| pure(a) && pl.idx.is_none())
            {
                *e = Ex::konst(*k, e.w, e.signed);
                hit = true;
            }
        });
        retain_stmts(body, &mut |s: &mut S| {
            if let St::Call(g, args) = &s.st
                && known.contains_key(g)
                && args.iter().all(|(pl, a)| pure(a) && pl.idx.is_none())
            {
                hit = true;
                return false;
            }
            true
        });
    }
    hit
}

/// Labels, `Save` blocks and raw assembly of a routine body: what makes copying it harder.
#[derive(Default)]
struct Shape {
    save: bool,
    labels: Vec<LabelId>,
}

impl Visit for Shape {
    fn stmt(&mut self, s: &S) {
        match &s.st {
            St::Save { .. } => self.save = true,
            St::Label(l) | St::Goto(l) | St::GoSub(l) if !self.labels.contains(l) => {
                self.labels.push(*l);
            }
            _ => {}
        }
    }
}

/// Whether `target` can run again while `from` runs (a call cycle through `from`).
fn calls_reach(p: &Program, from: FuncId, target: FuncId) -> bool {
    let mut seen: HashSet<FuncId> = HashSet::new();
    let mut work = vec![from];
    while let Some(x) = work.pop() {
        if !seen.insert(x) {
            continue;
        }
        for g in scan(&p.funcs[x].body).sites.keys() {
            if *g == target {
                return true;
            }
            work.push(*g);
        }
    }
    false
}

/// Applies `g` to every place written in the statements of `b` (not those inside expressions) and every label.
fn stmt_places(b: &mut [S], g: &mut dyn FnMut(&mut Place), lab: &mut dyn FnMut(&mut LabelId)) {
    fn src(s: &mut StrSrc, g: &mut dyn FnMut(&mut Place)) {
        match s {
            StrSrc::Ram(p) => g(p),
            StrSrc::Lit(_) | StrSrc::Char(_) => {}
            StrSrc::Cat { tmp, parts } => {
                g(tmp);
                for q in parts {
                    src(q, g);
                }
            }
        }
    }
    for s in b {
        match &mut s.st {
            St::Assign(p, _)
            | St::Add(p, _)
            | St::SetBit(p, _)
            | St::ToggleBit(p)
            | St::Clear(p)
            | St::ClearMem(p, _)
            | St::Direction { place: p, .. } => g(p),
            St::Copy { dst, src, .. } => {
                g(dst);
                g(src);
            }
            St::StrSet { dst, parts, .. } => {
                g(dst);
                for q in parts {
                    src(q, g);
                }
            }
            St::Call(_, args) => {
                for (p, _) in args {
                    g(p);
                }
            }
            St::If(arms, other) => {
                for (_, blk) in arms {
                    stmt_places(blk, g, lab);
                }
                stmt_places(other, g, lab);
            }
            St::While(_, blk) | St::Repeat(blk, _) | St::Save { body: blk, .. } => stmt_places(blk, g, lab),
            St::For { var, body, .. } => {
                g(var);
                stmt_places(body, g, lab);
            }
            St::Count { counter, body, step, .. } => {
                g(counter);
                if let Some((p, _)) = step {
                    g(p);
                }
                stmt_places(body, g, lab);
            }
            St::Goto(l) | St::GoSub(l) | St::Label(l) => lab(l),
            _ => {}
        }
    }
}

/// What `each_call` is given: the routine called and the arguments.
type CallVisitor<'a> = dyn FnMut(&mut FuncId, &mut Vec<(Place, Ex)>) + 'a;

/// Applies `g` to every call, in statements and in expressions.
fn each_call(b: &mut [S], g: &mut CallVisitor<'_>) {
    fn blocks(b: &mut [S], g: &mut CallVisitor<'_>) {
        for s in b {
            match &mut s.st {
                St::Call(f, args) => g(f, args),
                St::If(arms, other) => {
                    for (_, blk) in arms {
                        blocks(blk, g);
                    }
                    blocks(other, g);
                }
                St::While(_, blk)
                | St::Repeat(blk, _)
                | St::For { body: blk, .. }
                | St::Count { body: blk, .. }
                | St::Save { body: blk, .. } => blocks(blk, g),
                _ => {}
            }
        }
    }
    blocks(b, g);
    m_block(b, &mut |e: &mut Ex| {
        if let ExK::Call(f, args) = &mut e.k {
            g(f, args);
        }
    });
}

/// The constant arguments of one call: (index into `spec`, value) for each parameter of `spec` given a constant.
fn site_key(args: &[(Place, Ex)], spec: &[(VarId, u32)], mask: u32) -> Vec<(usize, u32)> {
    let mut key = Vec::new();
    for (i, (pv, bytes)) in spec.iter().enumerate() {
        if mask >> i & 1 == 0 {
            continue;
        }
        let arg =
            args.iter().find(|(pl, _)| matches!(pl.base, Base::Var(v) if v == *pv) && pl.off == 0 && pl.bit.is_none() && pl.idx.is_none());
        if let Some((_, e)) = arg
            && let Some(k) = e.as_const()
            && e.w as u32 == bytes * 8
        {
            key.push((i, k));
        }
    }
    key
}

/// What `specialize_func` needs to know about the whole program, worked out once per version of it.
struct SpecCtx {
    all: Facts,
    other: HashSet<FuncId>,
    /// Routines a `Save` copies the frame of (`saved_funcs`): not copied.
    saved: HashSet<FuncId>,
}

fn spec_ctx(p: &Program) -> SpecCtx {
    let mut all = Facts::default();
    for body in p.funcs.iter().map(|f| &f.body).chain(std::iter::once(&p.main.body)) {
        w_block(&mut all, body);
    }
    SpecCtx { all, other: reachable_otherwise(p), saved: saved_funcs(p) }
}

/// The constant arguments a copy of a routine is made for: (parameter, value).
type SiteKey = Vec<(usize, u32)>;

/// Gives every group of calls of `f` that pass the same constants their own copy of `f`, so that
/// `propagate_params` and the folding passes can use the constants. Only the parameters whose bit is set in `mask`
/// (by position among the read-only ByVal ones) are fixed. Returns whether any copy was made.
fn specialize_func(p: &mut Program, f: FuncId, mask: u32, tried: Option<&mut HashSet<Vec<Vec<usize>>>>, ctx: &SpecCtx, dry: bool) -> bool {
    const MAX_COPIES: usize = 6;
    let all = &ctx.all;
    let fa = scan(&p.funcs[f].body);
    let mut shape = Shape::default();
    w_block(&mut shape, &p.funcs[f].body);
    let func = &p.funcs[f];
    if func.reg
        || func.no_inline
        || fa.asm
        || fa.save_func
        || ctx.saved.contains(&f)
        || shape.save
        || p.isrs.iter().any(|(i, _)| *i == f)
        || ctx.other.contains(&f)
    {
        return false;
    }
    // Parameters whose value a copy can fix: read-only ByVal scalars.
    let mut spec: Vec<(VarId, u32)> = Vec::new();
    for &pv in &func.params {
        let var = &p.vars[pv];
        if var.kind == VarKind::Param
            && !var.by_ref
            && var.bytes <= 4
            && !all.addr.contains(&pv)
            && !fa.written.contains(&pv)
            && func.result != Some(pv)
        {
            spec.push((pv, var.bytes));
        }
    }
    spec.truncate(16);
    if spec.is_empty() {
        return false;
    }
    // A copy can only fold what reads the parameters it fixes.
    {
        let mut reads = Facts::default();
        w_block(&mut reads, &p.funcs[f].body);
        if !spec.iter().any(|(pv, _)| reads.read.contains(pv)) {
            return false;
        }
    }
    let Some(sites) = all.sites.get(&f) else { return false };
    let mut groups: Vec<(SiteKey, Vec<usize>)> = Vec::new();
    for (si, site) in sites.iter().enumerate() {
        let key = site_key(site, &spec, mask);
        if key.is_empty() {
            continue;
        }
        match groups.iter_mut().find(|(k, _)| *k == key) {
            Some((_, v)) => v.push(si),
            None => groups.push((key, vec![si])),
        }
    }
    // One group that holds every call is `propagate_params`' business.
    if groups.is_empty() || (groups.len() == 1 && groups[0].1.len() == sites.len()) {
        return false;
    }
    groups.sort_by(|a, b| b.1.len().cmp(&a.1.len()).then(a.1[0].cmp(&b.1[0])));
    groups.truncate(MAX_COPIES);
    // The same split of the calls from another mask gives the same program.
    if let Some(t) = tried {
        let split: Vec<Vec<usize>> = groups.iter().map(|(_, v)| v.clone()).collect();
        if dry {
            if t.contains(&split) {
                return false;
            }
        } else if !t.insert(split) {
            return false;
        }
    }
    let count: Vec<(Vec<(usize, u32)>, usize)> = groups.into_iter().map(|(k, v)| (k, v.len())).collect();

    if dry {
        return !calls_reach(p, f, f);
    }
    if calls_reach(p, f, f) {
        return false;
    }
    // One copy per group. A bail-out below takes back every routine, variable and label the copies added.
    let (first_copy, first_var, first_label) = (p.funcs.len(), p.vars.len(), p.label_names.len());
    let mut copies: Vec<(SiteKey, FuncId, HashMap<VarId, VarId>)> = Vec::new();
    for (key, _) in &count {
        let nf = p.funcs.len();
        let old = p.funcs[f].clone();
        let mut vmap: HashMap<VarId, VarId> = HashMap::new();
        for i in 0..p.vars.len() {
            if p.vars[i].owner == Some(f) {
                let mut v = p.vars[i].clone();
                v.asm = format!("{}_S{nf}", v.asm);
                v.owner = Some(nf);
                p.vars.push(v);
                vmap.insert(i, p.vars.len() - 1);
            }
        }
        let mut lmap: HashMap<LabelId, LabelId> = HashMap::new();
        for &l in &shape.labels {
            let name = format!("{}_S{nf}", p.label_names[l]);
            p.label_names.push(name);
            lmap.insert(l, p.label_names.len() - 1);
        }
        let mut body = old.body.clone();
        let fix = |pl: &mut Place| {
            if let Base::Var(v) | Base::Ptr(v) = &mut pl.base
                && let Some(n) = vmap.get(v)
            {
                *v = *n;
            }
        };
        stmt_places(&mut body, &mut |pl| fix(pl), &mut |l| {
            if let Some(n) = lmap.get(l) {
                *l = *n;
            }
        });
        fn src_fix(s: &mut StrSrc, fix: &dyn Fn(&mut Place)) {
            match s {
                StrSrc::Ram(p) => fix(p),
                StrSrc::Lit(_) => {}
                StrSrc::Char(_) => {}
                StrSrc::Cat { tmp, parts } => {
                    fix(tmp);
                    for q in parts {
                        src_fix(q, fix);
                    }
                }
            }
        }
        m_block(&mut body, &mut |e: &mut Ex| match &mut e.k {
            ExK::Load(pl) | ExK::Addr(pl) => fix(pl),
            ExK::Call(_, args) => {
                for (pl, _) in args {
                    fix(pl);
                }
            }
            ExK::StrEq(a, b) => {
                src_fix(a, &fix);
                src_fix(b, &fix);
            }
            _ => {}
        });
        // Places inside the index expressions of statement places were visited by m_block (as expressions);
        // the index of a place that is itself rewritten above needs nothing more.
        let mapped = |v: VarId| *vmap.get(&v).unwrap_or(&v);
        p.funcs.push(Func {
            asm: format!("{}_S{nf}", old.asm),
            name: format!("{}_S{nf}", old.name),
            params: old.params.iter().map(|&v| mapped(v)).collect(),
            result: old.result.map(mapped),
            body,
            span: old.span,
            reg: false,
            no_inline: old.no_inline,
        });
        // The copy must not name any object of the original's frame: a place the walkers above did not know about
        // would leave both routines sharing storage. Give the copy up (and every copy made so far) when one does.
        let mut seen = Facts::default();
        w_block(&mut seen, &p.funcs[nf].body);
        let stale = |v: &VarId| vmap.contains_key(v);
        if seen
            .read
            .iter()
            .chain(&seen.written)
            .chain(&seen.raw)
            .chain(&seen.addr)
            .chain(&seen.ptr_stmt)
            .chain(&seen.ptr_written)
            .any(stale)
        {
            p.funcs.truncate(first_copy);
            p.vars.truncate(first_var);
            p.label_names.truncate(first_label);
            return false;
        }
        copies.push((key.clone(), nf, vmap));
    }

    // Send each group's calls to its copy; the arguments are re-pointed at the copy's parameters.
    let mut redirect = |g: &mut FuncId, args: &mut Vec<(Place, Ex)>| {
        if *g != f {
            return;
        }
        let key = site_key(args, &spec, mask);
        if key.is_empty() {
            return;
        }
        if let Some((_, nf, vmap)) = copies.iter().find(|(k, _, _)| *k == key) {
            *g = *nf;
            for (pl, _) in args.iter_mut() {
                if let Base::Var(v) = &mut pl.base
                    && let Some(n) = vmap.get(v)
                {
                    *v = *n;
                }
            }
        }
    };
    let nfuncs = p.funcs.len() - copies.len();
    for (i, fun) in p.funcs.iter_mut().enumerate() {
        if i < nfuncs {
            each_call(&mut fun.body, &mut redirect);
        }
    }
    each_call(&mut p.main.body, &mut redirect);
    true
}

/// Routines called at least twice, most calls first.
fn spec_candidates(p: &Program) -> Vec<FuncId> {
    let mut all = Facts::default();
    for body in p.funcs.iter().map(|f| &f.body).chain(std::iter::once(&p.main.body)) {
        w_block(&mut all, body);
    }
    // The most calls times the largest body first: that is where a copy that folds saves the most.
    let mut cands: Vec<(FuncId, usize)> = all
        .sites
        .iter()
        .filter(|(f, s)| s.len() >= 2 && **f < p.funcs.len())
        .map(|(f, s)| {
            let mut w = Facts::default();
            w_block(&mut w, &p.funcs[*f].body);
            (*f, s.len() * (p.funcs[*f].body.len() + w.read.len()))
        })
        .collect();
    cands.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    cands.into_iter().map(|(f, _)| f).collect()
}

/// Statements and expression nodes in every routine and the main program: a stand-in for how long a trial build takes.
fn ir_weight(p: &Program) -> usize {
    #[derive(Default)]
    struct W(usize);
    impl Visit for W {
        fn ex(&mut self, _: &Ex) {
            self.0 += 1;
        }
        fn stmt(&mut self, _: &S) {
            self.0 += 1;
        }
    }
    let mut w = W::default();
    for b in p.funcs.iter().map(|f| &f.body).chain(std::iter::once(&p.main.body)) {
        w_block(&mut w, b);
    }
    w.0
}

/// Programs heavier than this keep the shared routines (see `specialize_best`).
const SPEC_MAX_WEIGHT: usize = 4_000;

/// Trial builds `specialize_best` may make for a program of this IR weight: more for the small programs, whose builds
/// are quick, and always between 4 and 12, so the work is the same on every run.
fn spec_builds(weight: usize) -> u32 {
    (9_000 / weight.max(1)).clamp(4, 12) as u32
}

/// Most trial builds run at once unless `CPIC_JOBS` says otherwise. Each build is one thread, and a machine whose clock
/// falls when most of its cores are busy finishes more of them sooner this way: one six-core desktop ran every core at
/// 800 MHz with four or more busy, against about 4 GHz with three, so six builds at once took longer than six in a row.
/// The number is also written in docs/manual/driver.md (section 4.7.5): change it with it.
const MAX_TRIAL_JOBS: usize = 3;

/// How many trial builds run at once: `CPIC_JOBS` when it is a whole number of at least 1, otherwise the machine's
/// processors but no more than [`MAX_TRIAL_JOBS`]. Read once.
fn trial_jobs() -> usize {
    static JOBS: std::sync::OnceLock<usize> = std::sync::OnceLock::new();
    *JOBS.get_or_init(|| {
        let set = std::env::var("CPIC_JOBS").ok().and_then(|v| v.trim().parse::<usize>().ok()).filter(|&n| n >= 1);
        set.unwrap_or_else(|| std::thread::available_parallelism().map_or(1, |n| n.get()).min(MAX_TRIAL_JOBS))
    })
}

/// The build of every program in `qs`, in order, each on a thread of its own: the trial builds are independent and
/// the slowest part of a compile.
fn sizes<B: Send>(qs: &[&Program], size: &Size<B>) -> Vec<Option<(u32, B)>> {
    // No more threads at once than `trial_jobs`: in batches of that many.
    let jobs = trial_jobs();
    if qs.len() <= 1 || jobs == 1 {
        return qs.iter().map(|q| size(q)).collect();
    }
    if qs.len() > jobs {
        return qs.chunks(jobs).flat_map(|c| sizes(c, size)).collect();
    }
    std::thread::scope(|sc| {
        let handles: Vec<_> = qs
            .iter()
            .map(|&q| {
                // Code generation recurses on the expression trees: a stack as roomy as the main thread's, not the
                // small default of a spawned thread.
                std::thread::Builder::new().stack_size(64 << 20).spawn_scoped(sc, move || alone(|| size(q)))
            })
            .collect();
        handles
            .into_iter()
            .zip(qs)
            .map(|(h, q)| match h {
                Ok(h) => h.join().unwrap_or_else(|e| std::panic::resume_unwind(e)),
                // No thread to be had: built here.
                Err(_) => size(q),
            })
            .collect()
    })
}

thread_local! {
    /// Set on a thread that is one of several at work: it starts no more of its own (`both`).
    static ONE_OF_SEVERAL: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Runs `f` as one of several jobs at once.
fn alone<T>(f: impl FnOnce() -> T) -> T {
    let was = ONE_OF_SEVERAL.with(|c| c.replace(true));
    let r = f();
    ONE_OF_SEVERAL.with(|c| c.set(was));
    r
}

/// The results of two jobs that do not depend on each other, done at the same time unless this thread is itself one of
/// several (no more than `trial_jobs` run at once) or only one job at a time is wanted.
pub(crate) fn both<A: Send, B: Send>(a: impl Fn() -> A + Sync, b: impl Fn() -> B + Sync) -> (A, B) {
    if trial_jobs() == 1 || ONE_OF_SEVERAL.with(|c| c.get()) {
        return (a(), b());
    }
    std::thread::scope(|sc| {
        let h = std::thread::Builder::new().stack_size(64 << 20).spawn_scoped(sc, || alone(&b));
        let ra = alone(&a);
        match h {
            Ok(h) => (ra, h.join().unwrap_or_else(|e| std::panic::resume_unwind(e))),
            // No thread to be had: done here.
            Err(_) => (ra, b()),
        }
    })
}

/// The words of a built program with the build itself (`B`), `None` when it does not build; called from several
/// threads at once.
type Size<'a, B> = dyn Fn(&Program) -> Option<(u32, B)> + Sync + 'a;

/// The trial programs for routine `f` of `cur`: all constant parameters fixed, then each of the first four alone (the
/// smallest built one wins), each split of the calls once. No more than `max_builds` trial builds in all, `planned`
/// of them already counted. `cur` is not changed.
fn spec_trials(cur: &mut Program, f: FuncId, ctx: &SpecCtx, planned: u32, max_builds: u32) -> Vec<(u32, Program)> {
    let mut masks: Vec<u32> = vec![u32::MAX];
    masks.extend((0..4).map(|i| 1u32 << i));
    let mut tried: HashSet<Vec<Vec<usize>>> = HashSet::new();
    let mut qs: Vec<(u32, Program)> = Vec::new();
    for mask in masks {
        if planned + qs.len() as u32 >= max_builds {
            break;
        }
        // Worked out without touching the program; only a split of the calls not seen yet is built.
        if !specialize_func(cur, f, mask, Some(&mut tried), ctx, true) {
            continue;
        }
        let mut q = cur.clone();
        if !specialize_func(&mut q, f, mask, Some(&mut tried), ctx, false) {
            continue;
        }
        optimize_core(&mut q);
        qs.push((mask, q));
    }
    qs
}

/// The trials of one routine (`spec_trials`) and the builds of as many of them as are made so far, in order.
struct Trials<B> {
    f: FuncId,
    made: Vec<(u32, Program)>,
    built: Vec<Option<(u32, B)>>,
}

/// One routine at a time: a copy is kept when the built program shrinks. Returns the smallest program reached, its
/// words and its build (`start_b`, the build of `start`, when nothing shrank). `builds` counts the trial builds made,
/// at most `max_builds`.
///
/// The routines are decided in order, each against the program as the ones before it left it. Their trials are made
/// ahead, as they would be if no copy before them is kept, and built a wave of `trial_jobs` at a time, so that the
/// trials of the next routines are built together with the last ones of this one. A routine is decided as soon as all
/// its trials are built; when a copy is kept, the program has changed, so the trials made after it are thrown away
/// (and not counted) and made again. The decisions, and the builds counted, are those of one routine at a time.
fn specialize_greedy<B: Send>(
    start: Program,
    start_w: u32,
    start_b: B,
    size: &Size<B>,
    builds: &mut u32,
    max_builds: u32,
    debug: bool,
) -> (u32, Program, B) {
    let mut cur = start;
    let mut cur_w = start_w;
    let mut cur_b = start_b;
    let jobs = trial_jobs();
    for _round in 0..3 {
        let mut improved = false;
        let cands = spec_candidates(&cur);
        // `cands[..next]` are decided.
        let mut next = 0;
        'from: while next < cands.len() {
            let ctx = spec_ctx(&cur);
            // Trials made for `cands[next..made_to]`, counting builds as if every one before them were made.
            let mut planned = *builds;
            let mut made_to = next;
            let mut waiting: VecDeque<Trials<B>> = VecDeque::new();
            loop {
                // Enough trials made to fill a wave, or every routine left made.
                while made_to < cands.len() && waiting.iter().map(|t| t.made.len() - t.built.len()).sum::<usize>() < jobs {
                    let f = cands[made_to];
                    let made = spec_trials(&mut cur, f, &ctx, planned, max_builds);
                    planned += made.len() as u32;
                    waiting.push_back(Trials { f, made, built: Vec::new() });
                    made_to += 1;
                }
                // The first trials not built yet, in order.
                let wave: Vec<usize> =
                    waiting.iter().enumerate().flat_map(|(g, t)| std::iter::repeat_n(g, t.made.len() - t.built.len())).take(jobs).collect();
                if !wave.is_empty() {
                    let got = {
                        let mut at: Vec<usize> = waiting.iter().map(|t| t.built.len()).collect();
                        let progs: Vec<&Program> = wave
                            .iter()
                            .map(|&g| {
                                at[g] += 1;
                                &waiting[g].made[at[g] - 1].1
                            })
                            .collect();
                        sizes(&progs, size)
                    };
                    for (g, r) in wave.into_iter().zip(got) {
                        waiting[g].built.push(r);
                    }
                }
                // Every routine whose trials are all built, in order.
                while waiting.front().is_some_and(|t| t.built.len() == t.made.len()) {
                    let Some(t) = waiting.pop_front() else { unreachable!() };
                    next += 1;
                    *builds += t.made.len() as u32;
                    let mut pick: Option<(u32, Program, B)> = None;
                    for ((mask, q), sz) in t.made.into_iter().zip(t.built) {
                        if debug {
                            eprintln!("spec {} mask {mask}: {:?} words (now {cur_w})", cur.funcs[t.f].asm, sz.as_ref().map(|(w, _)| *w));
                        }
                        if let Some((w, b)) = sz
                            && w < pick.as_ref().map_or(cur_w, |(pw, _, _)| *pw)
                        {
                            pick = Some((w, q, b));
                        }
                    }
                    if let Some((w, q, b)) = pick {
                        cur_w = w;
                        cur = q;
                        cur_b = b;
                        improved = true;
                        // The trials still waiting were made for the program before this copy: thrown away, also those
                        // already built (fewer than `jobs`, the rest of the wave). They do not count as trial builds.
                        if debug {
                            let dropped: usize = waiting.iter().map(|t| t.built.len()).sum();
                            if dropped > 0 {
                                eprintln!("spec: {dropped} trial build(s) made ahead dropped");
                            }
                        }
                        continue 'from;
                    }
                }
                if waiting.is_empty() && made_to == cands.len() {
                    break 'from;
                }
            }
        }
        if !improved || *builds >= max_builds {
            break;
        }
    }
    (cur_w, cur, cur_b)
}

/// Two ways to use `specialize_func`, the smaller built program wins (`size` is the words of the generated program,
/// `None` when it does not build). One goes routine by routine and keeps a copy when the program shrinks. The other
/// gives copies to every routine called with differing constants, callers first, until nothing is left to copy: a
/// copy of a caller often only pays once its callees have copies too, which the first way never sees.
///
/// Returns the finished program that won (the settling passes of `optimize_post` already run on it) with its build, or
/// `None` when no trial build was made or the program as it is does not build. `p` itself gets no copies.
fn specialize_best<B: Send>(p: &mut Program, size: &Size<B>) -> Option<(Program, B)> {
    // Nothing to try, or a program too big to try on: no trial build is made at all.
    let weight = ir_weight(p);
    let debug = std::env::var("CPIC_SPEC_DEBUG").is_ok();
    if debug {
        eprintln!("spec: IR weight {weight}");
    }
    if weight > SPEC_MAX_WEIGHT
        || !{
            let ctx = spec_ctx(p);
            spec_candidates(p).into_iter().any(|f| specialize_func(p, f, u32::MAX, None, &ctx, true))
        }
    {
        return None;
    }
    // Sizes are of the finished program: the settling passes run on a copy, which is kept with its build so that the
    // winner need not be finished and built again.
    let measure = |q: &Program| {
        let mut r = q.clone();
        optimize_post(&mut r, true);
        size(&r).map(|(w, b)| (w, (r, b)))
    };
    let size: &Size<(Program, B)> = &measure;

    // Everything at once (made here so that it is built together with the program as it is).
    let mut all = p.clone();
    let limit = all.funcs.len() * 3 + 50;
    for _ in 0..4 {
        let mut any = false;
        let mut ctx = spec_ctx(&all);
        for f in spec_candidates(&all) {
            if all.funcs.len() > limit {
                break;
            }
            if specialize_func(&mut all, f, u32::MAX, None, &ctx, false) {
                any = true;
                ctx = spec_ctx(&all);
            }
        }
        if !any {
            break;
        }
        optimize_core(&mut all);
    }
    // (When the program as it is does not build, the build of everything at once is thrown away.)
    let Ok([base, all_w]) = <[_; 2]>::try_from(sizes(&[p, &all], size)) else { unreachable!() };
    let (base, base_b) = base?;
    let mut builds = 1u32;
    let max_builds = spec_builds(weight);

    // One at a time, from the program as it is. Nothing smaller found: the build of the program as it is comes back.
    let (mut best, _, mut best_b) = specialize_greedy(p.clone(), base, base_b, size, &mut builds, max_builds, debug);

    // The build of everything at once counts after the first way's builds, as if made then.
    builds += 1;
    if let Some((aw, all_b)) = all_w {
        if debug {
            eprintln!("spec all at once: {aw} words (best {best})");
        }
        // Whatever budget is left goes to one-at-a-time copies on top of it.
        let (w2, _, b2) = specialize_greedy(all, aw, all_b, size, &mut builds, max_builds, debug);
        if w2 < best {
            best = w2;
            best_b = b2;
        }
    }
    if debug {
        eprintln!("spec result: {best} words (was {base}), {builds} trial builds");
    }
    Some(best_b)
}

pub fn optimize(p: &mut Program, share_results: bool) {
    plain_asm(p);
    optimize_core(p);
    // (once the pointers that reach one space only are known: those keep the arm made for it)
    if p.seek_sum && one_space::one_space(p) {
        optimize_core(p);
    }
    optimize_post(p, share_results);
}

/// `optimize`, with calls that pass constants given copies of their routine where `size` says that is smaller (see
/// `specialize_best`). `size` builds a program and gives its words with the build (`B`), `None` when it does not build.
///
/// When trial builds were made, `p` becomes the very program the winning trial built and that build is returned: the
/// caller can use it instead of building `p` again (it must build `p` itself on `None`).
pub fn optimize_sized<B: Send>(p: &mut Program, size: &(dyn Fn(&Program) -> Option<(u32, B)> + Sync)) -> Option<B> {
    optimize_core(p);
    if let Some((finished, b)) = specialize_best(p, size) {
        *p = finished;
        return Some(b);
    }
    optimize_post(p, true);
    None
}

// ---- reading a flash byte twice -------------------------------------------------------------------

/// Whether a statement (and what is inside it) reads a byte at TBLPTR as it stands.
struct NextRead(bool);

impl Visit for NextRead {
    fn ex(&mut self, e: &Ex) {
        if let ExK::Load(p) | ExK::Addr(p) = &e.k {
            self.0 |= matches!(p.base, Base::FlashNext(_));
        }
    }
    fn place(&mut self, p: &Place, _: Acc) {
        self.0 |= matches!(p.base, Base::FlashNext(_));
    }
    fn stmt(&mut self, s: &S) {
        self.0 |= matches!(s.st, St::Asm(_));
    }
}

/// What a run of statements is known to leave in the pointer variables: a version for each variable (every write
/// makes a new one), the variable a copy was made from, and the last byte read from a program-memory address.
#[derive(Default)]
struct Known {
    ver: HashMap<VarId, u32>,
    from: HashMap<VarId, (VarId, u32)>,
    /// (what the address was a copy of, the Byte variable the read went to, that variable's version)
    read: Option<((VarId, u32), VarId, u32)>,
}

impl Known {
    fn version(&self, v: VarId) -> u32 {
        self.ver.get(&v).copied().unwrap_or(0)
    }
    fn key(&self, v: VarId) -> (VarId, u32) {
        self.from.get(&v).copied().unwrap_or((v, self.version(v)))
    }
    fn written(&mut self, v: VarId) {
        *self.ver.entry(v).or_insert(0) += 1;
        self.from.remove(&v);
    }
    fn forget(&mut self) {
        self.ver.clear();
        self.from.clear();
        self.read = None;
    }
}

/// A block that only leaves the enclosing loop or routine: the code after the `If` that holds it runs only when it did not.
fn only_exits(b: &[S]) -> bool {
    !b.is_empty() && b.iter().all(|s| matches!(s.st, St::Break | St::Continue | St::Return))
}

/// The statement `Assign(b, FlashNext)` of one byte, with `b` a whole Byte variable: `(b, the load)`.
fn byte_read(s: &S, vars: &[Var]) -> Option<(VarId, Ex)> {
    let St::Assign(pl, e) = &s.st else { return None };
    let Base::Var(b) = pl.base else { return None };
    let ExK::Load(src) = &e.k else { return None };
    let simple = pl.idx.is_none() && pl.bit.is_none() && pl.dbit.is_none() && pl.off == 0 && pl.width() == 8 && vars[b].bytes == 1;
    (simple && matches!(src.base, Base::FlashNext(_)) && src.idx.is_none() && e.w == 8).then(|| (b, e.clone()))
}

/// The whole pointer variable `e` loads: 24 bits, or the 16 bits of a narrowed one, zero-extended.
fn whole_ptr(e: &Ex, vars: &[Var]) -> Option<VarId> {
    let (pl, bits) = match &e.k {
        ExK::Load(pl) => (pl, e.w),
        ExK::Conv(x) if e.w == 24 && x.w == 16 && !x.signed => match &x.k {
            ExK::Load(pl) => (pl, 16),
            _ => return None,
        },
        _ => return None,
    };
    match pl.base {
        Base::Var(v)
            if pl.idx.is_none()
                && pl.bit.is_none()
                && pl.dbit.is_none()
                && pl.off == 0
                && pl.width() == bits
                && matches!(bits, 16 | 24)
                && vars[v].bytes * 8 == bits as u32 =>
        {
            Some(v)
        }
        _ => None,
    }
}

/// `*s` tested and then `*s++` read: the second `FlashSeekAt` / read of the same address (a pointer that is a copy of
/// the one the first read used, with nothing written to it since) takes the byte the first read left, which program memory
/// still holds. The copies that made the second address are then read by nothing and `drop_dead` takes them.
///
/// Followed in one run of statements: plain assignments (a copy of a whole variable keeps its source's version), and an
/// `If` whose arms only leave. Any other statement forgets everything. Only locals and parameters whose address is never
/// taken, which neither a call nor an interrupt can change.
fn flash_rereads(p: &mut Program) -> bool {
    let taken = address_taken_vars(p.funcs.iter().map(|f| &f.body[..]).chain(std::iter::once(&p.main.body[..])));
    let vars = p.vars.clone();
    let tracked = |v: VarId| {
        let x = &vars[v];
        !x.volatile && !x.by_ref && !taken.contains(&v) && matches!(x.kind, VarKind::Local | VarKind::Param | VarKind::Hidden)
    };
    let mut changed = false;
    for (_, body) in all_bodies(p) {
        changed |= reread_block(body, &vars, &tracked);
    }
    changed
}

fn reread_block(blk: &mut Vec<S>, vars: &[Var], tracked: &dyn Fn(VarId) -> bool) -> bool {
    let mut changed = false;
    let mut k = Known::default();
    let mut i = 0;
    while i < blk.len() {
        // the blocks inside are their own runs
        for b in blocks_mut(&mut blk[i].st) {
            changed |= reread_block(b, vars, tracked);
        }
        let mut next = i + 1;
        match &blk[i].st {
            St::Assign(pl, e) => {
                let has_call = e.has_call() || pl.sel().any(|x| x.has_call());
                if let Base::Var(d) = pl.base {
                    let whole =
                        pl.idx.is_none() && pl.bit.is_none() && pl.dbit.is_none() && pl.off == 0 && pl.width() as u32 == vars[d].bytes * 8;
                    let copy =
                        if whole { whole_ptr(e, vars).filter(|&s| s != d && tracked(s) && vars[s].bytes == vars[d].bytes) } else { None };
                    let key = copy.map(|s| k.key(s));
                    k.written(d);
                    if let (Some(key), true) = (key, tracked(d)) {
                        k.from.insert(d, key);
                    }
                }
                if has_call {
                    k.forget();
                }
            }
            St::Add(pl, _) | St::Clear(pl) | St::SetBit(pl, _) | St::ToggleBit(pl) => {
                if let Base::Var(d) = pl.base {
                    k.written(d);
                }
            }
            St::If(arms, other) if other.is_empty() && arms.iter().all(|(c, b)| !c.has_call() && only_exits(b)) => {}
            St::FlashSeekAt(e) => {
                let at = whole_ptr(e, vars).filter(|&v| tracked(v));
                let rd = blk.get(i + 1).and_then(|s| byte_read(s, vars));
                // a second byte read after this seek would continue from the first
                let alone = blk.get(i + 2).is_none_or(|s| {
                    let mut v = NextRead(false);
                    w_block(&mut v, std::slice::from_ref(s));
                    !v.0
                });
                match (at, rd) {
                    (Some(v), Some((b, load))) if alone && tracked(b) => {
                        let key = k.key(v);
                        match k.read {
                            Some((rk, rb, rv)) if rk == key && k.version(rb) == rv && rb != b => {
                                // the byte is still in `rb`: no seek, no read
                                let (pl, _) = match &blk[i + 1].st {
                                    St::Assign(pl, _) => (pl.clone(), ()),
                                    _ => unreachable!(),
                                };
                                let from =
                                    Place { base: Base::Var(rb), off: 0, bit: None, idx: None, dbit: None, ty: Ty::Int(8, load.signed) };
                                blk[i + 1].st = St::Assign(pl, Ex::new(ExK::Load(from), 8, load.signed));
                                blk.remove(i);
                                k.written(b);
                                k.read = Some((key, rb, k.version(rb)));
                                changed = true;
                                next = i + 1;
                            }
                            _ => {
                                k.written(b);
                                k.read = Some((key, b, k.version(b)));
                                next = i + 2;
                            }
                        }
                    }
                    _ => k.forget(),
                }
            }
            _ => k.forget(),
        }
        i = next;
    }
    changed
}

fn optimize_core(p: &mut Program) {
    for _ in 0..8 {
        fold_all(p);
        let mut changed = range_checks(p);
        changed |= propagate_params(p);
        changed |= pointer_spaces(p);
        changed |= specialize_literals(p);
        changed |= specialize_const_arrays(p);
        changed |= held_addresses::fold_address_reads(p);
        changed |= known_ptr::main_locals(p);
        changed |= propagate_ref_params(p);
        changed |= known_ptr::known_locals(p);
        fold_all(p);
        changed |= const_result_calls(p);
        changed |= eval_pure_calls(p);
        changed |= propagate_locals(p);
        changed |= sink_steps(p);
        changed |= forward_temps(p);
        changed |= address::narrow_kept_index(p);
        changed |= merge_branch_temps(p);
        changed |= thread_flags(p);
        changed |= flash_rereads(p);
        changed |= global_value_sets(p);
        changed |= global_values_after_init(p);
        changed |= drop_dead(p);
        if !changed {
            break;
        }
    }
}

/// A loop counter of 16 bits or more (`int i` in `for (i = 0; i < 10; i++)`, or a `size_t` once the bound is a constant)
/// that only runs over values a byte holds becomes a byte: the loop is a `DECFSZ` or a byte compare, and an index made of
/// it has no high byte to add. The counter must be a routine's own variable, written only by the loops (`For` with a
/// constant start and limit and a positive step, the last value it can have, one step past the limit, below 256) and read
/// only as a whole; a read widens the byte again (the value is not negative). For the 8-bit targets.
pub fn narrow_loop_counters(p: &mut Program) -> bool {
    struct Scan<'a> {
        vars: &'a [Var],
        /// Counters of loops that qualify, and those that do not or are used otherwise.
        ok: HashMap<VarId, bool>,
        /// The places that name the variable, and the ones of them that are writes whose value is known to stay in a
        /// byte: the head of a qualifying loop, a constant, the step of a loop that tests the variable first.
        named: HashMap<VarId, u32>,
        heads: HashMap<VarId, u32>,
    }
    impl Scan<'_> {
        fn bad(&mut self, v: VarId) {
            self.ok.insert(v, false);
        }
    }
    impl Visit for Scan<'_> {
        fn stmt(&mut self, s: &S) {
            if let St::For { var, from, limit, step, .. } = &s.st
                && let Some(v) = whole_var(var, self.vars)
            {
                let k = |e: &Ex| e.as_const().map(|c| as_i64(c, e.w, e.signed));
                let fits =
                    matches!((k(from), k(limit)), (Some(f), Some(l)) if f >= 0 && l >= 0 && *step >= 1 && l + *step <= 255 && f <= 255);
                if fits {
                    *self.heads.entry(v).or_default() += 1;
                    self.ok.entry(v).or_insert(true);
                } else {
                    self.bad(v);
                }
            }
            // `v = c` with a constant a byte holds.
            if let St::Assign(dp, de) = &s.st
                && let Some(v) = whole_var(dp, self.vars)
                && let Some(c) = de.as_const()
                && (0..=255).contains(&as_i64(c, de.w, de.signed))
            {
                *self.heads.entry(v).or_default() += 1;
                self.ok.entry(v).or_insert(true);
            }
            // `while (v < N) { ...; v += s; }`: the step is the last statement, nothing else in the body writes `v`, so it
            // runs only with `v < N` and leaves at most N - 1 + s, which a byte holds. The value after the loop is the same.
            if let St::While(c, body) = &s.st
                && let ExK::Cmp(k @ (CmpKind::Lt | CmpKind::Le), a, b) = &c.k
                && let ExK::Load(pl) = &a.k
                && let Some(v) = whole_var(pl, self.vars)
                && a.w as u32 == self.vars[v].bytes * 8
                && let Some(n) = b.as_const()
                && let Some((last, rest)) = body.split_last()
                && let Some(step) = match &last.st {
                    St::Add(dp, k) if whole_var(dp, self.vars) == Some(v) => Some(i64::from(*k)),
                    St::Assign(dp, de) if whole_var(dp, self.vars) == Some(v) => match &de.k {
                        ExK::Bin(BinKind::Add, l, r) => [(l, r), (r, l)].iter().find_map(|(x, y)| match (&x.k, y.as_const()) {
                            (ExK::Load(q), Some(st)) if whole_var(q, self.vars) == Some(v) && x.w == de.w => {
                                Some(as_i64(st, y.w, y.signed))
                            }
                            _ => None,
                        }),
                        _ => None,
                    },
                    _ => None,
                }
                && (1..=255).contains(&step)
                && !writes_var(rest, v)
                && !has_jump_label(rest)
            {
                let n = as_i64(n, b.w, b.signed);
                let top = if *k == CmpKind::Lt { n - 1 } else { n };
                if n >= 0 && top + step <= 255 {
                    *self.heads.entry(v).or_default() += 1;
                    self.ok.entry(v).or_insert(true);
                }
            }
        }
        fn place(&mut self, pl: &Place, _: Acc) {
            match pl.base {
                Base::Var(v) => *self.named.entry(v).or_default() += 1,
                // a pointer: what it points at is read through its bytes
                Base::Ptr(v) => self.bad(v),
                _ => {}
            }
        }
        fn ex(&mut self, e: &Ex) {
            match &e.k {
                ExK::Addr(pl) if matches!(pl.base, Base::Var(_) | Base::Ptr(_)) => {
                    if let Base::Var(v) | Base::Ptr(v) = pl.base {
                        self.bad(v);
                    }
                }
                ExK::Load(pl) if matches!(pl.base, Base::Ptr(_)) => {
                    if let Base::Ptr(v) = pl.base {
                        self.bad(v);
                    }
                }
                // A read of the whole variable or of some of its bytes (the high ones are zero).
                ExK::Load(pl) => {
                    if let Base::Var(v) = pl.base
                        && (pl.idx.is_some() || pl.bit.is_some() || pl.dbit.is_some() || pl.off + pl.bytes() > self.vars[v].bytes)
                    {
                        self.bad(v);
                    }
                }
                _ => {}
            }
        }
    }
    let mut sc = Scan { vars: &p.vars, ok: HashMap::default(), named: HashMap::default(), heads: HashMap::default() };
    let mut asm: Vec<&String> = Vec::new();
    for f in p.funcs.iter().map(|f| &f.body).chain(std::iter::once(&p.main.body)) {
        w_block(&mut sc, f);
        collect_asm(f, &mut asm);
    }
    let set: HashSet<VarId> = sc
        .ok
        .iter()
        .filter(|&(&v, &ok)| {
            let var = &p.vars[v];
            ok && sc.named.get(&v) == sc.heads.get(&v)
                && matches!(var.kind, VarKind::Local)
                && var.owner.is_some()
                && matches!(var.ty, Ty::Int(16 | 24 | 32, _))
                && var.bytes >= 2
                && !var.volatile
                && !var.by_ref
                && !var.persistent
                && var.init.is_none()
                && !asm.iter().any(|a| a.contains(var.asm.as_str()))
        })
        .map(|(&v, _)| v)
        .collect();
    if set.is_empty() {
        return false;
    }
    let vars = p.vars.clone();
    fn heads(b: &mut [S], set: &HashSet<VarId>, vars: &[Var]) {
        for s in b {
            // `v += k`: a byte add.
            if let St::Add(dp, _) = &mut s.st
                && let Some(v) = whole_var(dp, vars)
                && set.contains(&v)
            {
                dp.ty = Ty::Int(8, false);
            }
            // `v = c` and `v = v + s`: the byte is stored, the sum is a byte sum.
            if let St::Assign(dp, de) = &mut s.st
                && let Some(v) = whole_var(dp, vars)
                && set.contains(&v)
            {
                let step = match &de.k {
                    ExK::Bin(BinKind::Add, l, r) => [(l, r), (r, l)].iter().find_map(|(x, y)| match (&x.k, y.as_const()) {
                        (ExK::Load(q), Some(st)) if whole_var(q, vars) == Some(v) => Some(st),
                        _ => None,
                    }),
                    _ => None,
                };
                let new = match (de.as_const(), step) {
                    (Some(c), _) => Some(Ex::konst(c, 8, false)),
                    (None, Some(st)) => {
                        let mut inner = dp.clone();
                        inner.ty = Ty::Int(8, false);
                        Some(Ex::new(
                            ExK::Bin(BinKind::Add, Box::new(Ex::new(ExK::Load(inner), 8, false)), Box::new(Ex::konst(st, 8, false))),
                            8,
                            false,
                        ))
                    }
                    _ => None,
                };
                if let Some(new) = new {
                    dp.ty = Ty::Int(8, false);
                    *de = new;
                }
            }
            if let St::For { var, from, limit, .. } = &mut s.st
                && let Some(v) = whole_var(var, vars)
                && set.contains(&v)
            {
                var.ty = Ty::Int(8, false);
                *from = Ex::konst(from.as_const().unwrap_or(0), 8, false);
                *limit = Ex::konst(limit.as_const().unwrap_or(0), 8, false);
            }
            for sub in blocks_mut(&mut s.st) {
                heads(sub, set, vars);
            }
        }
    }
    for (_, body) in all_bodies(p) {
        heads(body, &set, &vars);
        m_block(body, &mut |e: &mut Ex| {
            if let ExK::Load(pl) = &e.k
                && let Base::Var(v) = pl.base
                && set.contains(&v)
            {
                if pl.off == 0 && pl.bytes() == 1 && e.w == 8 {
                    // already the first byte, which is the whole variable now
                } else if pl.off == 0 {
                    let mut inner = pl.clone();
                    inner.ty = Ty::Int(8, false);
                    *e = Ex::new(ExK::Conv(Box::new(Ex::new(ExK::Load(inner), 8, false))), e.w, e.signed);
                } else {
                    // a byte above the first: the value is below 256, so it is zero
                    *e = Ex::konst(0, e.w, e.signed);
                }
            }
        });
    }
    for &v in &set {
        let var = &mut p.vars[v];
        var.bytes = 1;
        var.ty = Ty::Int(8, false);
        var.ctype = None;
    }
    fold_all(p);
    true
}

/// `(u8)(x >> k)` for a 16-bit variable and `k` of 4 to 7 is `(lo >> k) | (hi << (8 - k))`: no 16-bit shift loop. Only a
/// plain variable that is not `volatile` (the two bytes are read in no promised order). For the 8-bit targets: the
/// dsPIC33 shifts a word in one instruction.
/// An index scaled by the element size (`i << 1`, `i * 3`) is worked out in 16 bits from the zero-extended byte `i`.
/// Inside a `For` loop over a byte variable with constant bounds the product often still fits a byte (`for (i = 0; i < 5;
/// i++) a[i] = v[i]` over `int` elements): it is then a byte shift or multiply, widened after. Only the loop's own body
/// is rewritten, and only when the body neither writes the variable nor takes its address, and no raw assembly is
/// there. For the 8-bit targets.
pub fn narrow_scaled_indexes(p: &mut Program) {
    fn walk(b: &mut [S], vars: &[Var], addr: &HashSet<VarId>) {
        for s in b.iter_mut() {
            for sub in blocks_mut(&mut s.st) {
                walk(sub, vars, addr);
            }
            let St::For { var, from, limit, step, body, .. } = &mut s.st else { continue };
            let Some(v) = whole_var(var, vars) else { continue };
            let k = |e: &Ex| e.as_const().map(|c| as_i64(c, e.w, e.signed));
            let (Some(f), Some(hi)) = (k(from), k(limit)) else { continue };
            if vars[v].bytes != 1
                || vars[v].volatile
                || addr.contains(&v)
                || *step < 1
                || f < 0
                || f > hi
                || hi > 255
                || writes_var(body, v)
            {
                continue;
            }
            let byte_of = |x: &Ex| match &x.k {
                ExK::Conv(i) if i.w == 8 && !i.signed && matches!(&i.k, ExK::Load(pl) if whole_var(pl, vars) == Some(v)) => {
                    Some((**i).clone())
                }
                _ => None,
            };
            m_block(body, &mut |e: &mut Ex| {
                let ExK::Bin(op, a, c) = &e.k else { return };
                if e.w <= 8 {
                    return;
                }
                let (x, m) = match op {
                    BinKind::Shl => match (byte_of(a), c.as_const()) {
                        (Some(x), Some(n)) if n < 8 => (x, 1i64 << n),
                        _ => return,
                    },
                    BinKind::Mul => match (byte_of(a), c.as_const(), byte_of(c), a.as_const()) {
                        (Some(x), Some(m), _, _) | (_, _, Some(x), Some(m)) => (x, i64::from(m)),
                        _ => return,
                    },
                    _ => return,
                };
                if m < 1 || hi * m > 255 {
                    return;
                }
                let inner = match op {
                    BinKind::Shl => {
                        Ex::new(ExK::Bin(BinKind::Shl, Box::new(x), Box::new(Ex::konst(m.trailing_zeros(), 8, false))), 8, false)
                    }
                    _ => Ex::new(ExK::Bin(BinKind::Mul, Box::new(x), Box::new(Ex::konst(m as u32, 8, false))), 8, false),
                };
                *e = Ex::new(ExK::Conv(Box::new(inner)), e.w, e.signed);
            });
        }
    }
    let vars = p.vars.clone();
    let mut addr = HashSet::new();
    for (_, body) in all_bodies(p) {
        addr.extend(scan(body).addr);
    }
    for (_, body) in all_bodies(p) {
        if body.iter().any(|s| matches!(s.st, St::Asm(_))) {
            continue;
        }
        walk(body, &vars, &addr);
    }
    fold_all(p);
}

/// Also a widened byte shifted right (`v >> 4`, `t[v >> 4]`): the shift is a byte's, and what it gives is widened.
pub fn split_narrow_shifts(p: &mut Program) {
    let vars = p.vars.clone();
    let mut rewrite = |e: &mut Ex| {
        if let ExK::Bin(BinKind::Shr, a, k) = &e.k
            && k.as_const().is_some_and(|k| k < 8)
            && let ExK::Conv(x) = &a.k
            && a.w > 8
            && x.w == 8
            && !x.signed
        {
            let byte = Ex::new(ExK::Bin(BinKind::Shr, x.clone(), k.clone()), 8, false);
            *e = Ex::new(ExK::Conv(Box::new(byte)), e.w, e.signed);
            return;
        }
        // (the byte of such a value, one step up)
        if e.w == 8
            && !e.signed
            && let ExK::Conv(x) = &e.k
            && let ExK::Conv(y) = &x.k
            && y.w == 8
            && !y.signed
            && matches!(y.k, ExK::Bin(BinKind::Shr, ..))
        {
            *e = (**y).clone();
            return;
        }
        let ExK::Conv(x) = &e.k else { return };
        let ExK::Bin(BinKind::Shr, a, k) = &x.k else { return };
        let ExK::Load(pl) = &a.k else { return };
        let Some(k @ 4..=7) = k.as_const() else { return };
        if e.w != 8
            || x.w != 16
            || a.w != 16
            || pl.idx.is_some()
            || pl.bit.is_some()
            || pl.dbit.is_some()
            || !matches!(pl.base, Base::Var(v) if !vars[v].volatile && !vars[v].by_ref)
        {
            return;
        }
        let byte = |n: u32| Ex::new(ExK::Load(Place { off: pl.off + n, ty: Ty::Int(8, false), ..pl.clone() }), 8, false);
        let shift = |op, x: Ex, n: u32| Ex::new(ExK::Bin(op, Box::new(x), Box::new(Ex::konst(n, 8, false))), 8, false);
        let or = Ex::new(
            ExK::Bin(BinKind::Or, Box::new(shift(BinKind::Shr, byte(0), k)), Box::new(shift(BinKind::Shl, byte(1), 8 - k))),
            8,
            false,
        );
        *e = if e.signed { Ex::new(ExK::Conv(Box::new(or)), 8, true) } else { or };
    };
    for (_, body) in all_bodies(p) {
        m_block(body, &mut rewrite);
    }
}

/// The passes that settle storage and loops; nothing is propagated after them. `share` lets a routine that ends in
/// a call use that callee's `Result` object (`share_results`).
fn optimize_post(p: &mut Program, share: bool) {
    sink_steps(p);
    share_counters(p);
    coalesce_results(p);
    if share && share_results(p) {
        drop_dead(p);
    }
    // Last: later passes would not know about a table walk.
    if flash_walk(p) {
        drop_dead(p);
    }
    free_loop_ends(p);
    pool_literals(p);
    narrow_addresses(p);
}

/// The address of a constant table, or a pointer read from one, cut down to the width it is used at (a string literal passed as a pointer is built at
/// the width of a generic pointer and converted) is made at that width, so that no upper bytes are worked out, or kept
/// room for. Last, as the pointer analyses read the wide form.
fn narrow_addresses(p: &mut Program) {
    let mut cut = |e: &mut Ex| {
        let ExK::Conv(x) = &e.k else { return };
        let mut core = x.as_ref();
        while let ExK::Conv(y) = &core.k
            && core.w >= e.w
        {
            core = y;
        }
        if core.w < e.w || e.w < 16 {
            return;
        }
        match &core.k {
            ExK::FlashAddr(..) => *e = Ex::new(core.k.clone(), e.w, e.signed),
            // Likewise a wider pointer read from a constant table: only its low bytes are read (little-endian).
            ExK::Load(pl) if matches!(pl.base, Base::Flash(_)) && pl.bit.is_none() && pl.dbit.is_none() && matches!(pl.ty, Ty::Int(..)) => {
                let low = Place { ty: Ty::Int(e.w, false), ..pl.clone() };
                *e = Ex::new(ExK::Load(low), e.w, e.signed);
            }
            _ => {}
        }
    };
    for (_, body) in all_bodies(p) {
        m_block(body, &mut cut);
    }
}

/// The RAM copies of string literals (`__STRLITn`, made for `ByRefConst` arguments, see `lower::lit_place`) each cost a
/// start-up copy of their own: TBLPTR and FSR0 set and a helper called, about 11 words a literal. When there are two
/// or more, they become one block (`__STRLITS`, each literal at its offset with its Null) filled by one table copy at
/// start-up. A literal nothing reads any more loses its copy. Each one's only write must be its start-up `StrSet` at the
/// top level of the main program.
fn pool_literals(p: &mut Program) {
    let lits: HashSet<VarId> = p
        .vars
        .iter()
        .enumerate()
        .filter(|(_, v)| v.kind == VarKind::Hidden && v.name == "(string literal)" && v.owner.is_none())
        .map(|(i, _)| i)
        .collect();
    if lits.is_empty() {
        return;
    }
    // The start-up copy of each literal: (statement index in the main body, variable, text).
    let mut inits: Vec<(usize, VarId, Vec<u8>)> = Vec::new();
    for (i, s) in p.main.body.iter().enumerate() {
        if let St::StrSet { dst, parts, keep: false, .. } = &s.st
            && let Base::Var(v) = dst.base
            && lits.contains(&v)
            && dst.off == 0
            && dst.idx.is_none()
            && let [StrSrc::Lit(b)] = parts.as_slice()
            && b.len() as u32 + 1 == p.vars[v].bytes
        {
            inits.push((i, v, b.clone()));
        }
    }
    // Everything else the program does with the literals, without their start-up copies.
    let mut rest = Facts::default();
    for f in &p.funcs {
        w_block(&mut rest, &f.body);
    }
    for (i, s) in p.main.body.iter().enumerate() {
        if !inits.iter().any(|(k, _, _)| *k == i) {
            w_block(&mut rest, std::slice::from_ref(s));
        }
    }
    let mut seen: HashSet<VarId> = HashSet::new();
    inits.retain(|(_, v, _)| seen.insert(*v) && !rest.written.contains(v) && !rest.ptr_written.contains(v));
    // Copies of literals nothing reads go; the others are pooled when there are two or more.
    let (used, unused): (Vec<_>, Vec<_>) = inits.into_iter().partition(|(_, v, _)| rest.read.contains(v) || rest.addr.contains(v));
    let mut drop: HashSet<usize> = unused.iter().map(|(i, _, _)| *i).collect();
    if used.len() >= 2 {
        let mut data: Vec<u8> = Vec::new();
        let mut at: HashMap<VarId, u32> = HashMap::new();
        for (_, v, b) in &used {
            at.insert(*v, data.len() as u32);
            data.extend_from_slice(b);
            data.push(0);
        }
        let total = data.len() as u32;
        let ty = Ty::Array(Box::new(Ty::Int(8, false)), total);
        let pool = p.vars.len();
        p.vars.push(Var {
            asm: "__STRLITS".into(),
            name: "(string literals)".into(),
            ty: ty.clone(),
            bytes: total,
            kind: VarKind::Hidden,
            owner: None,
            init: None,
            by_ref: false,
            volatile: false,
            persistent: false,
            even: false,
            static_in: None,
            ctype: None,
        });
        let f = p.flash.len();
        p.flash.push(FlashObj { asm: "__STRLITS_F".into(), bytes: data, alias: None, relocs: Vec::new(), held: Vec::new(), packed: false });
        let first = used[0].0;
        drop.extend(used.iter().map(|(i, _, _)| *i));
        drop.remove(&first);
        let span = p.main.body[first].span;
        // `Copy` moves 1 to 255 bytes: a longer block is copied in pieces of at most that.
        let mut copies: Vec<S> = Vec::new();
        let mut off = 0;
        while off < total {
            let n = (total - off).min(255);
            let piece = Ty::Array(Box::new(Ty::Int(8, false)), n);
            let place = |base: Base| Place { base, off, bit: None, idx: None, dbit: None, ty: piece.clone() };
            copies.push(S { st: St::Copy { dst: place(Base::Var(pool)), src: place(Base::Flash(f)), bytes: n }, span });
            off += n;
        }
        p.main.body.splice(first..=first, copies.iter().cloned());
        // The statements after `first` moved by the extra pieces.
        let extra = copies.len() - 1;
        drop = drop.into_iter().map(|i| if i > first { i + extra } else { i }).collect();
        let fix = |pl: &mut Place| {
            if let Base::Var(v) = pl.base
                && let Some(&o) = at.get(&v)
            {
                pl.base = Base::Var(pool);
                pl.off += o;
            }
        };
        fn src_fix(s: &mut StrSrc, fix: &dyn Fn(&mut Place)) {
            match s {
                StrSrc::Ram(p) => fix(p),
                StrSrc::Lit(_) | StrSrc::Char(_) => {}
                StrSrc::Cat { tmp, parts } => {
                    fix(tmp);
                    for q in parts {
                        src_fix(q, fix);
                    }
                }
            }
        }
        for (_, body) in all_bodies(p) {
            stmt_places(body, &mut |pl| fix(pl), &mut |_| {});
            m_block(body, &mut |e: &mut Ex| match &mut e.k {
                ExK::Load(pl) | ExK::Addr(pl) => fix(pl),
                ExK::Call(_, args) => {
                    for (pl, _) in args {
                        fix(pl);
                    }
                }
                ExK::StrEq(a, b) => {
                    src_fix(a, &fix);
                    src_fix(b, &fix);
                }
                _ => {}
            });
        }
    }
    if !drop.is_empty() {
        let mut i = 0;
        p.main.body.retain(|_| {
            i += 1;
            !drop.contains(&(i - 1))
        });
    }
}

#[cfg(test)]
mod local_storage_tests {
    use super::*;
    fn place(v: VarId) -> Place {
        Place { base: Base::Var(v), off: 0, bit: None, idx: None, dbit: None, ty: WORD }
    }
    fn stmt(st: St) -> S {
        S { st, span: Default::default() }
    }
    fn load(v: VarId) -> Ex {
        Ex::new(ExK::Load(place(v)), 16, false)
    }
    fn assign(v: VarId, e: Ex) -> S {
        stmt(St::Assign(place(v), e))
    }
    fn fixture() -> Program {
        let func = Func {
            asm: "F".into(),
            name: "F".into(),
            params: vec![],
            result: Some(2),
            body: vec![assign(0, Ex::konst(7, 16, false)), assign(2, load(0)), assign(1, Ex::konst(9, 16, false)), assign(2, load(1))],
            span: Default::default(),
            reg: false,
            no_inline: true,
        };
        Program {
            exported: Default::default(),
            reserved: Vec::new(),
            has_int24: false,
            odd_elems: false,
            core_pointers: false,
            flash_small: false,
            narrowed: Vec::new(),
            flash_pool: false,
            seek_sum: false,
            structs: Default::default(),
            vars: (0..3)
                .map(|i| Var {
                    asm: format!("V{i}"),
                    name: format!("v{i}"),
                    ty: WORD,
                    bytes: 2,
                    kind: if i == 2 { VarKind::Result } else { VarKind::Local },
                    owner: Some(0),
                    init: None,
                    by_ref: false,
                    volatile: false,
                    persistent: false,
                    even: false,
                    static_in: None,
                    ctype: None,
                })
                .collect(),
            funcs: vec![func.clone()],
            flash: vec![],
            fixed: vec![],
            powerup: false,
            main: Func { body: vec![], ..func },
            label_names: vec![],
            device: String::new(),
            clock_mhz: 64.0,
            config: vec![],
            edata: vec![],
            isrs: vec![],
            ivt: vec![],
            n_saves: 0,
            isr_shadow: true,
            isr_callees: false,
            fetch_nop: true,
            speed: false,
        }
    }
    #[test]
    fn separate_phases_reuse_storage_and_drop_only_the_replaced_entry_clear() {
        let mut p = fixture();
        p.funcs[0].body.splice(0..0, [stmt(St::Clear(place(0))), stmt(St::Clear(place(1)))]);
        assert!(reuse_locals(&mut p));
        let f = scan(&p.funcs[0].body);
        assert!(!f.read.contains(&1) && !f.written.contains(&1));
        assert!(matches!(p.funcs[0].body[0].st, St::Clear(_)));
        assert_eq!(p.funcs[0].body.len(), 5);
    }
    #[test]
    fn an_address_that_only_start_up_data_holds_is_known() {
        // `uint8_t *p[] = { &v0 };` before the call of `main`, and a table in program memory with `&v1`
        let mut p = fixture();
        let addr = |v| Ex::new(ExK::Addr(place(v)), 16, false);
        p.main.body = vec![assign(2, addr(0)), stmt(St::Held(0, vec![(0, addr(1))])), stmt(St::Call(0, vec![]))];
        assert_eq!(p.held_vars(), HashSet::from([0, 1]));
    }
    #[test]
    fn a_copied_parameter_that_is_a_pointer_keeps_its_accesses() {
        // `b = base; *b = 7;` with `base` a parameter: the copy goes and the access through `b` goes through `base`
        let tgt = crate::codegen::Target {
            ram: vec![(0x100, 0x400)],
            access: (0, 0x60),
            access_sfr: (0xf60, 0x1000),
            sfr: Default::default(),
            hw_context: false,
            ipen: None,
            prog_bytes: 0,
            data_top: 0x1000,
            hw_stack: 31,
            soft_stack: None,
            linked_modules: false,
            stkovf: None,
            opt: true,
            keep_vars: false,
            debug_files: vec![],
            pic16: None,
            dspic: None,
        };
        let mut p = fixture();
        p.vars[0].kind = VarKind::Param;
        let mut through = place(1);
        through.base = Base::Ptr(1);
        through.ty = crate::types::BYTE;
        p.funcs[0].body = vec![assign(1, Ex::new(ExK::Load(place(0)), 16, false)), stmt(St::Assign(through, Ex::konst(7, 8, false)))];
        let q = coalesce_copies(&p, &tgt).expect("the copy is removed");
        assert_eq!(q.funcs[0].body.len(), 1);
        let St::Assign(pl, _) = &q.funcs[0].body[0].st else { panic!("an assignment") };
        assert_eq!(pl.base, Base::Ptr(0));
    }
    #[test]
    fn absolute_reads_outside_the_routine_prevent_local_reuse() {
        let tgt = crate::codegen::Target {
            ram: vec![(0x100, 0x400)],
            access: (0, 0x60),
            access_sfr: (0xf60, 0x1000),
            sfr: Default::default(),
            hw_context: false,
            ipen: None,
            prog_bytes: 0,
            data_top: 0x1000,
            hw_stack: 31,
            soft_stack: None,
            linked_modules: false,
            stkovf: None,
            opt: true,
            keep_vars: false,
            debug_files: vec![],
            pic16: None,
            dspic: None,
        };
        for (addr, name) in [(0x20, "RAM"), (0xfef, "INDF0")] {
            let mut p = fixture();
            let mut pl = place(0);
            pl.base = Base::Abs { addr, name: name.into() };
            p.main.body.push(assign(2, Ex::new(ExK::Load(pl), 16, false)));
            assert!(compact_storage(&p, &tgt).is_none());
        }
    }
    #[test]
    fn reset_page_source_proof_covers_aliases_shadow_registers_and_wide_accesses() {
        let tgt = crate::codegen::Target {
            ram: vec![(0x20, 0x70)],
            access: (0x70, 0x80),
            access_sfr: (0, 0),
            sfr: [("PCLATH_SHAD".into(), 0x1fe7)].into_iter().collect(),
            hw_context: false,
            ipen: None,
            prog_bytes: 0,
            data_top: 0x2000,
            hw_stack: 16,
            soft_stack: None,
            linked_modules: false,
            stkovf: None,
            opt: true,
            keep_vars: false,
            debug_files: vec![],
            pic16: Some(crate::codegen::Pic16Mem {
                gpr: vec![(0x20, 0x70)],
                common: (0x70, 0x80),
                prog_words: 16384,
                reserved: Vec::new(),
            }),
            dspic: None,
        };
        assert!(preserves_page_zero(&fixture(), &tgt));
        for addr in [0, 1, 2, 10, 0x18a, 0x1fe7] {
            let mut p = fixture();
            let mut pl = place(0);
            pl.ty = crate::types::BYTE;
            pl.base = Base::Abs { addr, name: "ALIAS".into() };
            p.main.body.push(assign(2, Ex::new(ExK::Load(pl), 8, false)));
            assert!(!preserves_page_zero(&p, &tgt), "alias {addr:#x}");
        }
        let mut p = fixture();
        let mut wide = place(0);
        wide.base = Base::Abs { addr: 9, name: "WIDE".into() };
        p.main.body.push(assign(2, Ex::new(ExK::Load(wide), 16, false)));
        assert!(!preserves_page_zero(&p, &tgt));
        let mut p = fixture();
        let mut block = place(0);
        block.ty = crate::types::BYTE;
        block.base = Base::Abs { addr: 8, name: "RANGE".into() };
        p.main.body.push(stmt(St::ClearMem(block, 4)));
        assert!(!preserves_page_zero(&p, &tgt));
        let mut p = fixture();
        let mut ptr = place(0);
        ptr.base = Base::Ptr(0);
        p.main.body.push(assign(2, Ex::new(ExK::Load(ptr), 16, false)));
        assert!(preserves_page_zero(&p, &tgt), "a pointer to an object");
        p.core_pointers = true;
        assert!(!preserves_page_zero(&p, &tgt), "a pointer that may hold any address");
        let mut p = fixture();
        let mut port = place(0);
        port.ty = crate::types::BYTE;
        port.base = Base::Abs { addr: 12, name: "PORTA".into() };
        p.main.body.push(assign(2, Ex::new(ExK::Load(port), 8, false)));
        assert!(preserves_page_zero(&p, &tgt));
    }
    #[test]
    fn storage_reuse_across_known_calls_preserves_live_and_recursive_frames() {
        for case in 0..4 {
            let mut p = fixture();
            let mut callee = p.funcs[0].clone();
            callee.asm = "G".into();
            callee.name = "G".into();
            callee.result = None;
            callee.body.clear();
            p.funcs.push(callee);
            // The first value stays live across this call; the second starts after it dies.
            p.funcs[0].body.insert(1, stmt(St::Call(1, vec![])));
            match case {
                1 => p.funcs[1].body.push(stmt(St::Call(0, vec![]))),
                2 => p.funcs[1].body.push(assign(2, load(0))),
                3 => p.funcs[0].body.push(assign(2, load(0))),
                _ => {}
            }
            assert_eq!(reuse_locals(&mut p), case == 0, "call case {case}");
        }
    }
    #[test]
    fn storage_reuse_preserves_overlaps_initial_values_and_escaped_storage() {
        for case in 0..9 {
            let mut p = fixture();
            match case {
                0 => p.funcs[0].body.push(assign(2, load(0))),      // a is still live
                1 => p.funcs[0].body.insert(2, assign(2, load(1))), // b's initial zero is read
                2 => p.vars[1].volatile = true,
                3 => p.vars[1].init = Some(3),
                4 => p.funcs[0].body.insert(2, stmt(St::Label(0))),
                5 => {
                    // Taking an address anywhere prevents sharing that local.
                    p.main.body.push(assign(2, Ex::new(ExK::Addr(place(1)), 16, false)));
                }
                6 => {
                    // Both values belong to the same loop interval.
                    let body = std::mem::take(&mut p.funcs[0].body);
                    p.funcs[0].body.push(stmt(St::While(Ex::konst(1, 8, false), body)));
                }
                7 => {
                    if let St::Assign(pl, _) = &mut p.funcs[0].body[2].st {
                        pl.ty = crate::types::BYTE;
                    }
                }
                8 => p.funcs[0].body.push(stmt(St::Clear(place(1)))),
                _ => unreachable!(),
            }
            assert!(!reuse_locals(&mut p), "unsafe case {case}");
        }
    }
}
