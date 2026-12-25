//! Locals that can live in working registers (dsPIC33): which variables of each routine, by use.
//!
//! A variable qualifies when it is an automatic, hidden or parameter byte or word of one routine, is not `volatile`, never has its
//! address taken, and is only ever read or written whole, through plain loads, stores, `+=`-style adds and loop counters.
//! The routine's own code then reaches it as a register, so every instruction that named its memory names the register.

use super::{Acc, Visit, w_block};
use crate::ir::*;
use crate::types::Ty;
use std::collections::{HashMap, HashSet};

#[derive(Clone, Default)]
struct Use {
    /// Which routine bodies mention it (the index into `funcs`, the last being `main`).
    bodies: HashSet<usize>,
    weight: u32,
    bad: bool,
}

struct F<'a> {
    vars: &'a [Var],
    u: Vec<Use>,
    body: usize,
    /// The statement being visited is one that works on memory by address.
    risky: bool,
    weight: u32,
    depth: &'a HashMap<*const S, u32>,
}

impl F<'_> {
    fn touch(&mut self, p: &Place, whole_only: bool) {
        let (Base::Var(v) | Base::Ptr(v)) = p.base else { return };
        let u = &mut self.u[v];
        u.bodies.insert(self.body);
        u.weight += self.weight;
        let ok = matches!(p.base, Base::Var(_))
            && p.off == 0
            && p.bit.is_none()
            && p.idx.is_none()
            && p.dbit.is_none()
            && p.bytes() == self.vars[v].bytes;
        if !ok || self.risky || whole_only {
            u.bad = true;
        }
    }
}

impl Visit for F<'_> {
    fn stmt(&mut self, s: &S) {
        self.weight = 1 + 8 * self.depth.get(&(s as *const S)).copied().unwrap_or(0).min(3);
        self.risky = match &s.st {
            St::SetBit(..)
            | St::ToggleBit(_)
            | St::Clear(_)
            | St::ClearMem(..)
            | St::Copy { .. }
            | St::StrSet { .. }
            | St::Direction { .. } => true,
            // a step other than one goes through a store that must keep the flags
            St::For { step, .. } => step.unsigned_abs() != 1,
            St::Count { step, .. } => step.is_some(),
            St::Asm(_) | St::Goto(_) | St::GoSub(_) | St::SubRet | St::FlashSeek(..) | St::FlashSeekAt(_) => false,
            _ => false,
        };
        if let St::Asm(_) = &s.st {
            self.u.iter_mut().for_each(|u| {
                if u.bodies.contains(&self.body) {
                    u.bad = true;
                }
            });
        }
    }
    fn ex(&mut self, e: &Ex) {
        match &e.k {
            ExK::Load(p) => {
                let r = std::mem::replace(&mut self.risky, false);
                self.touch(p, false);
                self.risky = r;
            }
            ExK::Addr(p) => self.touch(p, true),
            _ => {}
        }
    }
    fn place(&mut self, p: &Place, _: Acc) {
        self.touch(p, false);
    }
    fn call(&mut self, _: FuncId, args: &[(Place, Ex)]) {
        // an argument's place is the callee's parameter: its home is set up by the caller, in memory or in a register
        for (p, _) in args {
            if !matches!(p.base, Base::Var(v) if self.vars[v].kind == VarKind::Param) {
                self.touch(p, true);
            }
        }
    }
}

fn depths(b: &[S], d: u32, out: &mut HashMap<*const S, u32>) {
    for s in b {
        out.insert(s as *const S, d);
        match &s.st {
            St::If(arms, other) => {
                for (_, body) in arms {
                    depths(body, d, out);
                }
                depths(other, d, out);
            }
            St::While(_, body) | St::Repeat(body, _) | St::For { body, .. } | St::Count { body, .. } => depths(body, d + 1, out),
            St::Save { body, .. } => depths(body, d, out),
            _ => {}
        }
    }
}

fn has_save_or_jump(b: &[S]) -> bool {
    b.iter().any(|s| match &s.st {
        St::Save { .. } => true,
        St::Asm(l) => jmp_marker(l).is_some(),
        St::If(arms, other) => arms.iter().any(|(_, x)| has_save_or_jump(x)) || has_save_or_jump(other),
        St::While(_, x) | St::Repeat(x, _) | St::For { body: x, .. } | St::Count { body: x, .. } => has_save_or_jump(x),
        _ => false,
    })
}

/// For every routine (`funcs` in order, then `main`) the variables to keep in registers, the most used first, at most
/// `max` and only those used `min_weight` or more (a use in a loop counts nine, in a loop in a loop seventeen).
pub fn register_vars(p: &Program, max: usize, min_weight: u32) -> Vec<Vec<VarId>> {
    let n = p.funcs.len() + 1;
    let body = |i: usize| -> &[S] { if i < p.funcs.len() { &p.funcs[i].body } else { &p.main.body } };
    if (0..n).any(|i| has_save_or_jump(body(i))) {
        return vec![Vec::new(); n];
    }
    let mut depth = HashMap::new();
    for i in 0..n {
        depths(body(i), 0, &mut depth);
    }
    let mut f = F { vars: &p.vars, u: vec![Use::default(); p.vars.len()], body: 0, risky: false, weight: 1, depth: &depth };
    for i in 0..n {
        f.body = i;
        w_block(&mut f, body(i));
    }
    let mut out = vec![Vec::new(); n];
    for (v, u) in f.u.iter().enumerate() {
        let var = &p.vars[v];
        if u.bad
            || u.bodies.len() != 1
            || !matches!(var.kind, VarKind::Local | VarKind::Hidden | VarKind::Param)
            || var.volatile
            || var.by_ref
            || var.persistent
            || !matches!(var.ty, Ty::Int(8 | 16, _))
            || !(1..=2).contains(&var.bytes)
            || u.weight < min_weight
        {
            continue;
        }
        let b = *u.bodies.iter().next().expect("one body");
        out[b].push(v);
    }
    for l in &mut out {
        l.sort_by_key(|&v| std::cmp::Reverse(f.u[v].weight));
        l.truncate(max);
    }
    out
}
