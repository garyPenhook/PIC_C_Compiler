//! Variable length arrays (C99 6.7.5.2, C11 6.7.6.2), the part of them this target can carry.
//!
//! Every other object of a program has its place fixed at build time (ADR 0004). A variable length array cannot, so the
//! arrays of a program are taken from one pool of RAM (`--vla-size`) that is used as a stack: a declaration takes
//! `n * sizeof(element)` bytes at the first free byte, and the end of the scope that declared it gives them back. That is
//! `__vla_top`, the offset of the first free byte. A scope that declares an array keeps the offset it found on entry in a
//! hidden variable and puts it back when it ends, and `break`, `continue` and `return` put back the offset of the outermost
//! scope they leave (`vla_release`). A pool that is too small makes the program reset, as an overflow of the software stack
//! does (ADR 0008).
//!
//! What is supported: an automatic object `T a[n];` whose first (and only) dimension is a run-time value and whose element
//! `T` has a constant size (so `int a[n][3]` is fine and `int a[3][n]` is not); `a[i]`, `*a`, `a + i`, passing `a`,
//! `sizeof a` (a run-time value) and `sizeof(T[n])`. A parameter `int a[n]` is a pointer, as always. A variable length array
//! cannot be initialised, `static`, `extern`, a member, a typedef, or reach an interrupt routine, and `&a` and a pointer to
//! one are not supported (all diagnosed, E-VLA or E-UNSUPPORTED).
//!
//! A `goto` out of the scope of an array, a block it leaves or a label before the declaration, gives back that array and
//! every one taken after it (`vla_gotos`). A jump into the scope of an array, past its declaration, is not valid C and is
//! refused.

use crate::ast::*;
use crate::ctype::*;
use crate::lower::*;
use backend::diag::Span;
use backend::ir::*;
use backend::types::Ty;
use std::collections::HashMap;

fn var_place(v: VarId, w: u8) -> Place {
    Place {
        base: Base::Var(v),
        off: 0,
        bit: None,
        idx: None,
        dbit: None,
        ty: Ty::Int(w, false),
    }
}

fn load16(v: VarId) -> Ex {
    Ex::new(ExK::Load(var_place(v, 16)), 16, false)
}

/// Replaces each jump to a stand-in label by the jump it stands for, after what it gives back.
fn resolve_jumps(body: &mut Vec<S>, jumps: &HashMap<LabelId, (LabelId, Option<St>)>) {
    let mut i = 0;
    while i < body.len() {
        let span = body[i].span;
        match &mut body[i].st {
            St::Goto(l) => {
                if let Some((to, release)) = jumps.get(l) {
                    *l = *to;
                    if let Some(st) = release {
                        body.insert(i, S { st: st.clone(), span });
                        i += 1;
                    }
                }
            }
            St::If(arms, els) => {
                for (_, b) in arms {
                    resolve_jumps(b, jumps);
                }
                resolve_jumps(els, jumps);
            }
            St::While(_, b) | St::Repeat(b, _) => resolve_jumps(b, jumps),
            St::For { body, .. } | St::Count { body, .. } | St::Save { body, .. } => resolve_jumps(body, jumps),
            _ => {}
        }
        i += 1;
    }
}

impl Lower<'_> {
    /// The pool and `__vla_top`, made on first use.
    fn vla_pool(&mut self) -> (VarId, VarId) {
        if let Some(p) = self.vla_pool {
            return p;
        }
        let aty = CTy::Array(Box::new(CTy::Int(8, false)), Some(self.opts.vla_size));
        let pool = self.new_var(
            "C___vla_pool".into(),
            "__vla_pool",
            &aty,
            VarKind::Global,
            None,
            true,
        );
        let top = self.new_var(
            "C___vla_top".into(),
            "__vla_top",
            &UINT,
            VarKind::Global,
            None,
            true,
        );
        self.vla_pool = Some((pool, top));
        (pool, top)
    }

    /// Whether `e` is an integer that is not a constant: the size of a variable length array rather than a mistake.
    pub(crate) fn is_runtime_dim(&mut self, e: &Expr) -> bool {
        let mark = self.cur.len();
        let called: Vec<bool> = self.fsyms.iter().map(|f| f.called).collect();
        let edges = self.call_edges.len();
        let va_marks = self.va_ptrs.len();
        // the size is lowered again where it is used, and gives its warnings there
        let said = self.diags.items.len();
        let r = self.quietly(|l| l.rv(e));
        let mut i = 0;
        self.diags.items.retain(|d| {
            i += 1;
            i <= said || d.severity == backend::diag::Severity::Error
        });
        self.cur.truncate(mark);
        for (f, c) in self.fsyms.iter_mut().zip(called) {
            f.called = c;
        }
        self.call_edges.truncate(edges);
        self.va_ptrs.truncate(va_marks);
        // a size with a comma operator is not a constant expression (C99 6.6p3), whatever its value
        matches!(r, Some(v) if v.ty.is_integer() && (v.k.is_none() || self.not_constant_for_comma(e)))
    }

    /// Lowers the statements `f` emits as one scope. If a variable length array is declared directly in it, the pool
    /// position is saved on entry and restored at the end.
    pub(crate) fn vla_scope(&mut self, f: impl FnOnce(&mut Self)) {
        self.vla_save.push(None);
        let vm = self.vm_live.len();
        let ((), body) = self.capture(f);
        self.vm_live.truncate(vm);
        let save = self.vla_save.pop().flatten();
        match (save, self.vla_pool) {
            (Some(sv), Some((_, top))) => {
                self.emit(St::Assign(var_place(sv, 16), load16(top)));
                self.cur.extend(body);
                self.emit(St::Assign(var_place(top, 16), load16(sv)));
            }
            _ => self.cur.extend(body),
        }
    }

    /// A jump out of every scope from number `depth` of `vla_save` inwards: gives their arrays back by restoring the pool
    /// position of the outermost one that declared any.
    pub(crate) fn vla_release(&mut self, depth: usize) {
        let first = self
            .vla_save
            .get(depth..)
            .and_then(|s| s.iter().flatten().next().copied());
        if let (Some(sv), Some((_, top))) = (first, self.vla_pool) {
            self.emit(St::Assign(var_place(top, 16), load16(sv)));
        }
    }

    /// Fills in the `goto`s of the function whose body is in `cur`, now that every label has been seen. The arrays in
    /// scope at the label are the first of those in scope at the `goto` (anything else enters the scope of one); the pool
    /// position goes back to where the first of the others starts.
    pub(crate) fn vla_gotos(&mut self) {
        let mut jumps = HashMap::new();
        for g in std::mem::take(&mut self.vm_gotos) {
            // a label that was never defined is reported by the caller
            let Some(&(to, _)) = self.labels.get(&g.name) else {
                continue;
            };
            let mut release = None;
            if let Some(at) = self.vm_labels.get(&g.name) {
                if !g.live.starts_with(at) {
                    self.err(
                        "E-VLA",
                        g.span,
                        format!("this goto jumps to '{}', into the scope of a variable length array", g.name),
                    );
                } else if let Some(first) = g.live.get(at.len())
                    && let Some((pool, top)) = self.vla_pool
                {
                    let start = Ex::new(
                        ExK::Addr(Place {
                            base: Base::Var(pool),
                            off: 0,
                            bit: None,
                            idx: None,
                            dbit: None,
                            ty: Ty::Int(8, false),
                        }),
                        16,
                        false,
                    );
                    let used = Ex::new(
                        ExK::Bin(BinKind::Sub, Box::new(load16(self.vm_base[first])), Box::new(start)),
                        16,
                        false,
                    );
                    release = Some(St::Assign(var_place(top, 16), used));
                }
            }
            if let Some(l) = g.stand_in {
                jumps.insert(l, (to, release));
            }
        }
        if !jumps.is_empty() {
            resolve_jumps(&mut self.cur, &jumps);
        }
    }

    /// `T name[dim];` in a function.
    pub(crate) fn declare_vla(&mut self, name: &str, span: Span, elem: CTy, q: Quals, dim: &Expr) {
        let Some(esz) = elem.size().filter(|s| *s > 0) else {
            self.err(
                "E-TYPE",
                span,
                format!("the elements of '{name}' have incomplete type '{}'", elem.name()),
            );
            return;
        };
        let size = self.opts.vla_size;
        if esz > size {
            self.err(
                "E-VLA",
                span,
                format!("one element of '{name}' is {esz} bytes, more than the pool of {size} bytes (--vla-size)"),
            );
            return;
        }
        if self.scopes.last().is_some_and(|s| s.contains_key(name)) {
            self.err(
                "E-REDECL",
                span,
                format!("redeclaration of '{name}' in the same scope"),
            );
            return;
        }
        let Some(nv) = self.rv(dim) else { return };
        if !nv.ty.is_integer() {
            self.err(
                "E-TYPE",
                dim.span,
                format!("the size of an array must be an integer, not '{}'", nv.ty.name()),
            );
            return;
        }
        let (pool, top) = self.vla_pool();
        if let Some(f) = self.fid
            && !self.vla_funcs.iter().any(|v| v.0 == f)
        {
            self.vla_funcs.push((f, span));
        }
        // the scope that holds the declaration keeps the pool position it found
        let Some(slot) = self.vla_save.len().checked_sub(1) else {
            self.err("E-VLA", span, "a variable length array outside a function body");
            return;
        };
        if self.vla_save[slot].is_none() {
            let sv = self.temp(16, false);
            self.vla_save[slot] = Some(sv);
            // also here, not only where the scope starts: a `switch` jumps to its case labels past the start of its body
            self.span = span;
            self.emit(St::Assign(var_place(sv, 16), load16(top)));
        }
        let n = self.temp(16, false);
        let p = self.temp(16, false);
        self.span = span;
        let gt = |a: Ex, b: Ex| Ex::boolean(ExK::Cmp(CmpKind::Gt, Box::new(a), Box::new(b)));
        let reset = |l: &mut Self, c: Ex| {
            l.emit(St::If(
                vec![(
                    c,
                    vec![S {
                        st: St::Asm(vec!["reset".to_string()]),
                        span,
                    }],
                )],
                vec![],
            ));
        };
        // n, as a 16-bit unsigned value (a negative size is a huge one), at most what the pool holds
        let nex = if nv.ty.width() > 16 {
            // a wider size is compared whole first: cutting it to 16 bits could make a huge one small
            let wide = self.temp(32, false);
            let w = conv(self.full(&nv), 32, false);
            self.span = span;
            self.emit(St::Assign(var_place(wide, 32), w));
            let load = Ex::new(ExK::Load(var_place(wide, 32)), 32, false);
            reset(self, gt(load.clone(), konst(0xFFFF, 32, false)));
            conv(load, 16, false)
        } else {
            conv(self.full(&nv), 16, false)
        };
        self.span = span;
        self.emit(St::Assign(var_place(n, 16), nex));
        reset(self, gt(load16(n), konst(i128::from(size / esz), 16, false)));
        // bytes: what is left of the pool must hold them
        if esz > 1 {
            let bytes = Ex::new(
                ExK::Bin(
                    BinKind::Mul,
                    Box::new(load16(n)),
                    Box::new(konst(i128::from(esz), 16, false)),
                ),
                16,
                false,
            );
            self.emit(St::Assign(var_place(n, 16), bytes));
        }
        let room = Ex::new(
            ExK::Bin(
                BinKind::Sub,
                Box::new(konst(i128::from(size), 16, false)),
                Box::new(load16(top)),
            ),
            16,
            false,
        );
        reset(self, gt(load16(n), room));
        // the array starts at the first free byte
        let base = Ex::new(
            ExK::Addr(Place {
                base: Base::Var(pool),
                off: 0,
                bit: None,
                idx: None,
                dbit: None,
                ty: Ty::Int(8, false),
            }),
            16,
            false,
        );
        let at = Ex::new(
            ExK::Bin(BinKind::Add, Box::new(base), Box::new(load16(top))),
            16,
            false,
        );
        self.emit(St::Assign(var_place(p, 16), at));
        let next = Ex::new(
            ExK::Bin(BinKind::Add, Box::new(load16(top)), Box::new(load16(n))),
            16,
            false,
        );
        self.emit(St::Assign(var_place(top, 16), next));
        self.vla_sizes.insert(p, n);
        self.vm_next += 1;
        self.vm_live.push(self.vm_next);
        self.vm_base.insert(self.vm_next, p);
        let ob = Obj {
            ty: CTy::Array(Box::new(elem), None),
            q,
            loc: Loc::Deref(p),
            defined: true,
            has_init: false,
            bits: None,
            span,
        };
        self.define(name, Sym::Obj(ob));
    }

    /// The functions that declare a variable length array share the pool and its position with every other one, so an
    /// interrupt routine (or anything it calls) cannot be one of them.
    pub(crate) fn check_vla_interrupts(&mut self) {
        let isrs: Vec<FuncId> = self.isrs.iter().map(|i| i.0).collect();
        for (f, span) in self.vla_funcs.clone() {
            if isrs.iter().any(|&i| i == f || self.reaches(i, f)) {
                self.err(
                    "E-VLA",
                    span,
                    "a variable length array in a function an interrupt routine can run: the pool is shared with the main line",
                );
            }
        }
    }
}
