//! Pointers that hold the address of one object for as long as they are used: `uint8_t *p = (uint8_t *)&cfg;`, or a parameter that every
//! call sets to the same local of `main`. What is reached through them is reached by name: no pointer in RAM, no FSR set from it.

use super::{Acc, Facts, Visit, all_bodies, m_block, reachable_otherwise, saved_funcs, scan, stmt_places, w_block, whole_var};
use crate::ir::*;
use crate::types::Ty;
use std::collections::{HashMap, HashSet};

/// The place an expression is the address of: `&obj`, with no index.
pub(super) fn address_of(e: &Ex) -> Option<&Place> {
    match &e.k {
        ExK::Addr(a) if e.w == 16 && a.idx.is_none() && a.bit.is_none() && a.dbit.is_none() && matches!(a.base, Base::Var(_)) => Some(a),
        ExK::Conv(x) if e.w == 16 && x.w == 16 => address_of(x),
        _ => None,
    }
}

/// Writes of each 16-bit variable: how many there are, and the address they all store.
struct Writes<'a> {
    vars: &'a [Var],
    all: HashMap<VarId, usize>,
    same: HashMap<VarId, (usize, Ex)>,
}

impl Visit for Writes<'_> {
    fn place(&mut self, p: &Place, a: Acc) {
        if let Base::Var(v) = p.base
            && a != Acc::Read
        {
            *self.all.entry(v).or_default() += 1;
        }
    }
    fn stmt(&mut self, s: &S) {
        if let St::Assign(pl, e) = &s.st
            && let Some(v) = whole_var(pl, self.vars)
            && address_of(e).is_some()
        {
            let seen = self.same.entry(v).or_insert_with(|| (0, e.clone()));
            if address_of(&seen.1) == address_of(e) {
                seen.0 += 1;
            }
        }
    }
}

/// Replaces such locals. An address other than the start of the object is left alone when the pointer is indexed (a negative index would
/// leave the part a direct access can reach), and so is anything outside the object. The object is `volatile` (the front end makes every
/// object whose address is taken so), so no pass assumes more about a direct access than about one through the pointer.
pub(super) fn known_locals(p: &mut Program) -> bool {
    let vars = p.vars.clone();
    let saved = saved_funcs(p);
    let mut addr: HashSet<VarId> = HashSet::new();
    for (_, body) in all_bodies(p) {
        addr.extend(scan(body).addr);
    }
    let mut changed = false;
    for (owner, body) in all_bodies(p) {
        let Some(owner) = owner else { continue };
        if saved.contains(&owner) || body.iter().any(|s| matches!(s.st, St::Asm(_))) || scan(body).asm {
            continue;
        }
        let mut w = Writes { vars: &vars, all: HashMap::new(), same: HashMap::new() };
        w_block(&mut w, body);
        let mut found: Vec<(VarId, Ex)> = w
            .same
            .into_iter()
            .filter(|(v, (n, _))| {
                let var = &vars[*v];
                var.kind == VarKind::Local
                    && var.owner == Some(owner)
                    && !var.volatile
                    && !var.by_ref
                    && var.init.is_none()
                    && !addr.contains(v)
                    && w.all.get(v) == Some(n)
            })
            .map(|(v, (_, e))| (v, e))
            .collect();
        found.sort_by_key(|f| f.0);
        for (v, target) in found {
            let Some(at) = address_of(&target) else { continue };
            let Base::Var(g) = at.base else { continue };
            let object = &vars[g];
            if g == v || !object.volatile || object.by_ref || !(object.kind == VarKind::Global || object.owner == Some(owner)) {
                continue;
            }
            if let Some(b) = rewritten(body, v, &target, at, g, object.bytes, &vars) {
                *body = b;
                changed = true;
            }
        }
    }
    changed
}

/// `body` with what is reached through `v` reached in `g`, when nothing but stores to `v` is left of it.
fn rewritten(body: &[S], v: VarId, target: &Ex, at: &Place, g: VarId, size: u32, vars: &[Var]) -> Option<Vec<S>> {
    let mut out = body.to_vec();
    let mut ok = true;
    let mut direct = |pl: &mut Place| {
        if pl.base != Base::Ptr(v) {
            return;
        }
        let off = pl.off.wrapping_add(at.off);
        let len = match &pl.ty {
            Ty::Int(..) | Ty::Float | Ty::Bool => pl.bytes().max(1),
            _ => 1,
        };
        // (a word at an odd address is a trap on the dsPIC33, which a program may want: the pointer stays)
        if !at.off.is_multiple_of(2) && len > 1 || pl.idx.is_some() && at.off != 0 || off >= size || off + len > size {
            ok = false;
        }
        pl.base = Base::Var(g);
        pl.off = off;
    };
    m_block(&mut out, &mut |e: &mut Ex| match &mut e.k {
        ExK::Load(pl) if whole_var(pl, vars) == Some(v) && e.w == 16 => *e = Ex::new(target.k.clone(), 16, e.signed),
        ExK::Load(pl) | ExK::Addr(pl) => direct(pl),
        _ => {}
    });
    stmt_places(&mut out, &mut |pl: &mut Place| direct(pl), &mut |_| {});
    let left = scan(&out);
    (ok && !left.read.contains(&v) && !left.ptr_stmt.contains(&v)).then_some(out)
}

/// A local of `main` whose address is passed to a routine is made a static object: `main` is entered once and its variables share their
/// RAM with nothing, so only the name changes, and `propagate_ref_params` may then use it directly in the routine.
pub(super) fn main_locals(p: &mut Program) -> bool {
    let other = reachable_otherwise(p);
    let mut all = Facts::default();
    for (_, body) in all_bodies(p) {
        w_block(&mut all, body);
    }
    // `main` as C has it: called once, from the start-up code, at its top level
    let start = scan(&p.main.body);
    let once: Vec<FuncId> = start
        .sites
        .iter()
        .filter(|(f, s)| {
            s.len() == 1
                && all.sites.get(f).is_some_and(|a| a.len() == 1)
                && p.main.body.iter().any(|x| matches!(&x.st, St::Call(g, _) if g == *f))
        })
        .map(|(f, _)| *f)
        .filter(|f| !all.faddr.contains(f) && !other.contains(f) && !p.isrs.iter().any(|(i, _)| i == f))
        .collect();
    let saved = saved_funcs(p);
    // Only when every call of the routine gives that parameter the same object, and the routine keeps it.
    let mut passed: Vec<VarId> = Vec::new();
    for (f, sites) in &all.sites {
        for &pv in &p.funcs[*f].params {
            let mut given = sites.iter().map(|args| {
                let (_, e) = args.iter().find(|(pl, _)| whole_var(pl, &p.vars) == Some(pv))?;
                address_of(e).filter(|a| a.off == 0).and_then(|a| if let Base::Var(v) = a.base { Some(v) } else { None })
            });
            if !all.written.contains(&pv)
                && let Some(Some(v)) = given.next()
                && given.all(|g| g == Some(v))
            {
                passed.push(v);
            }
        }
    }
    passed.sort_unstable();
    let mut changed = false;
    for v in passed {
        let var = &mut p.vars[v];
        if let Some(o) = var.owner
            && once.contains(&o)
            && !saved.contains(&o)
            && var.kind == VarKind::Local
            && var.volatile
            && !var.by_ref
            && var.init.is_none()
        {
            var.kind = VarKind::Global;
            var.owner = None;
            var.static_in = Some(o);
            changed = true;
        }
    }
    changed
}
