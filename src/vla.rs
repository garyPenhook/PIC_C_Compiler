//! Variably modified types (C99 6.7.5.2, C11 6.7.6.2) and variable length arrays.
//!
//! A variably modified type is one with an array size that is not a constant somewhere in its declarator: `int a[n]`,
//! `int (*p)[n]`, `typedef int T[n][m]`, a parameter `int a[n][m]`. Each variably sized level of such a type carries a
//! hidden variable with the size of that level in bytes (`Len::Runtime`), worked out once where the declaration is
//! reached, or on entry to the function for a parameter (`vm_length`). Indexing, pointer arithmetic and `sizeof` read it.
//! A size past 65535 bytes, which no object here can have, resets.
//!
//! Every other object of a program has its place fixed at build time (ADR 0004). A variable length array cannot, so the
//! arrays of a program are taken from one pool of RAM (`--vla-size`) that is used as a stack: a declaration takes the
//! array's bytes at the first free byte, and the end of the scope that declared it gives them back. That is `__vla_top`,
//! the offset of the first free byte. A scope that declares an array keeps the offset it found on entry in a hidden
//! variable and puts it back when it ends, and `break`, `continue` and `return` put back the offset of the outermost
//! scope they leave (`vla_release`). A pool that is too small makes the program reset, as an overflow of the software stack
//! does (ADR 0008).
//!
//! A variable length array cannot be initialised (C23 allows `= {}`, which zeroes it), `static`, `extern`, a member, or reach an interrupt routine, and a
//! variably modified type cannot have linkage (all diagnosed, E-VLA). A parameter `int a[n]` is a pointer, as always, and
//! its `n` is not evaluated.
//!
//! A `goto` out of the scope of an array, a block it leaves or a label before the declaration, gives back that array and
//! every one taken after it (`vla_gotos`). A jump into the scope of an identifier with a variably modified type, past its
//! declaration, is not valid C and is refused.

use crate::ctype::Kind;
use crate::ast::*;
use crate::ctype::*;
use crate::expr::Val;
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

fn load(v: VarId, w: u8) -> Ex {
    Ex::new(ExK::Load(var_place(v, w)), w, false)
}

fn load16(v: VarId) -> Ex {
    load(v, 16)
}

fn bin(k: BinKind, a: Ex, b: Ex, w: u8) -> Ex {
    Ex::new(ExK::Bin(k, Box::new(a), Box::new(b)), w, false)
}

fn gt(a: Ex, b: Ex) -> Ex {
    Ex::boolean(ExK::Cmp(CmpKind::Gt, Box::new(a), Box::new(b)))
}

/// The element count of a variably modified array level.
pub(crate) enum Count<'a> {
    Const(u32),
    Expr(&'a Expr),
}

/// The number of elements `n` (of `w` bits) as a number of bytes.
pub(crate) fn scaled(n: Ex, size: Bytes, w: u8) -> Ex {
    match size {
        Bytes::Const(1) => n,
        Bytes::Const(s) if s.is_power_of_two() => bin(BinKind::Shl, n, Ex::konst(s.trailing_zeros(), 8, false), w),
        Bytes::Const(s) => bin(BinKind::Mul, n, konst(i128::from(s), w, false), w),
        Bytes::Var(v) => bin(BinKind::Mul, n, conv(load16(v), w, false), w),
    }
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
        let aty = CTy::Array(Box::new(CTy::Int(8, false, Kind::Std)), Len::Known(self.opts.vla_size));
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
        let r = self.probe_dim(e);
        // a size with a comma operator is not a constant expression (C99 6.6p3), whatever its value
        matches!(r, Some(v) if v.ty.is_integer() && (v.k.is_none() || self.not_constant_for_comma(e)))
    }

    /// The value a size expression has, if it can be lowered, leaving nothing behind: no code, and no call of a function
    /// it names.
    pub(crate) fn probe_dim(&mut self, e: &Expr) -> Option<Val> {
        let mark = self.cur.len();
        // the size is lowered again where it is used, and gives its warnings there
        let said = self.diags.items.len();
        let r = self.untraced(|l| l.quietly(|l| l.rv(e)));
        let mut i = 0;
        self.diags.items.retain(|d| {
            i += 1;
            i <= said || d.severity == backend::diag::Severity::Error
        });
        self.cur.truncate(mark);
        r
    }

    /// Runs `f`, which only looks at an expression: a function named there is not thereby called.
    pub(crate) fn untraced<T>(&mut self, f: impl FnOnce(&mut Self) -> T) -> T {
        let called: Vec<bool> = self.fsyms.iter().map(|f| f.called).collect();
        let edges = self.call_edges.len();
        let va_marks = self.va_ptrs.len();
        let r = f(self);
        for (f, c) in self.fsyms.iter_mut().zip(called) {
            f.called = c;
        }
        self.call_edges.truncate(edges);
        self.va_ptrs.truncate(va_marks);
        r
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
                        format!("this goto jumps to '{}', into the scope of a variably modified name", g.name),
                    );
                } else if let Some(&first) = g.live[at.len()..].iter().find_map(|n| self.vm_base.get(n))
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
                        ExK::Bin(BinKind::Sub, Box::new(load16(first)), Box::new(start)),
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

    /// `reset` when `c` holds: a size nothing can have, or one the pool has no room for.
    fn reset_if(&mut self, c: Ex) {
        let span = self.span;
        self.emit(St::If(vec![(c, vec![S { st: St::Asm(vec!["reset".to_string()]), span }])], vec![]));
    }

    /// Works out the size in bytes of an array of `count` elements of type `elem`, where the declaration that names it has
    /// been reached, and keeps it in a hidden variable: the length of the type from here on.
    pub(crate) fn vm_length(&mut self, elem: &CTy, count: Count, span: Span) -> Option<Len> {
        let Some(esz) = elem.bytes().filter(|s| *s != Bytes::Const(0)) else {
            self.err("E-TYPE", span, format!("the elements of this array have incomplete type '{}'", elem.name()));
            return None;
        };
        let n = self.temp(16, false);
        let value = match count {
            Count::Const(k) => konst(i128::from(k), 16, false),
            Count::Expr(dim) => {
                let nv = self.rv(dim)?;
                if !nv.ty.is_integer() {
                    self.err("E-TYPE", dim.span, format!("the size of an array must be an integer, not '{}'", nv.ty.name()));
                    return None;
                }
                // as a 16-bit unsigned value (a negative size is a huge one)
                if nv.ty.width() > 16 {
                    // a wider size is compared whole first: cutting it to 16 bits could make a huge one small
                    let wide = self.temp(32, false);
                    let w = conv(self.full(&nv), 32, false);
                    self.span = span;
                    self.emit(St::Assign(var_place(wide, 32), w));
                    self.reset_if(gt(load(wide, 32), konst(0xFFFF, 32, false)));
                    conv(load(wide, 32), 16, false)
                } else {
                    conv(self.full(&nv), 16, false)
                }
            }
        };
        self.span = span;
        self.emit(St::Assign(var_place(n, 16), value));
        match esz {
            Bytes::Const(1) => {}
            Bytes::Const(c) => {
                self.reset_if(gt(load16(n), konst(i128::from(0xFFFF / c.max(1)), 16, false)));
                let bytes = bin(BinKind::Mul, load16(n), konst(i128::from(c), 16, false), 16);
                self.emit(St::Assign(var_place(n, 16), bytes));
            }
            // the elements are variably sized too: the product is worked out whole
            Bytes::Var(e) => {
                let wide = self.temp(32, false);
                let product = bin(BinKind::Mul, conv(load16(n), 32, false), conv(load16(e), 32, false), 32);
                self.emit(St::Assign(var_place(wide, 32), product));
                self.reset_if(gt(load(wide, 32), konst(0xFFFF, 32, false)));
                self.emit(St::Assign(var_place(n, 16), conv(load(wide, 32), 16, false)));
            }
        }
        Some(Len::Runtime(Some(n)))
    }

    /// The composite (C99 6.2.7) of the types two arms of `?:` point to: a constant size of either arm, else the size the
    /// arm that runs found, which each arm's statements (`sa`, `sb`) put in one variable.
    pub(crate) fn composite(&mut self, x: &CTy, y: &CTy, sa: &mut Vec<S>, sb: &mut Vec<S>) -> CTy {
        match (x, y) {
            (CTy::Array(xe, xn), CTy::Array(ye, yn)) => {
                let elem = self.composite(xe, ye, sa, sb);
                let len = match (*xn, *yn) {
                    (Len::Known(n), _) | (_, Len::Known(n)) => Len::Known(n),
                    (Len::Runtime(Some(a)), Len::Runtime(Some(b))) if a != b => {
                        let t = self.temp(16, false);
                        let span = self.span;
                        sa.push(S { st: St::Assign(var_place(t, 16), load16(a)), span });
                        sb.push(S { st: St::Assign(var_place(t, 16), load16(b)), span });
                        Len::Runtime(Some(t))
                    }
                    (Len::Runtime(Some(a)), _) | (_, Len::Runtime(Some(a))) => Len::Runtime(Some(a)),
                    (n, Len::Unknown) | (_, n) => n,
                };
                CTy::Array(Box::new(elem), len)
            }
            (CTy::Ptr(xe, q), CTy::Ptr(ye, _)) => CTy::Ptr(Box::new(self.composite(xe, ye, sa, sb)), *q),
            (_, CTy::Void) => CTy::Void,
            _ => x.clone(),
        }
    }

    /// A variably modified name is declared here: a jump past this point from before it is not valid (C99 6.8.6.1).
    pub(crate) fn vm_name(&mut self) -> u32 {
        self.vm_next += 1;
        self.vm_live.push(self.vm_next);
        self.vm_next
    }

    /// `T name[n];` in a function: `ty` is the array, its size already worked out.
    pub(crate) fn declare_vla(&mut self, name: &str, span: Span, ty: CTy, q: Quals, zero: bool) {
        let CTy::Array(elem, Len::Runtime(Some(bytes))) = &ty else {
            return;
        };
        let bytes = *bytes;
        let size = self.opts.vla_size;
        if let Some(esz) = elem.size()
            && esz > size
        {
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
        let p = self.temp(16, false);
        self.span = span;
        // what is left of the pool must hold the array
        let room = bin(BinKind::Sub, konst(i128::from(size), 16, false), load16(top), 16);
        self.reset_if(gt(load16(bytes), room));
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
        self.emit(St::Assign(var_place(p, 16), bin(BinKind::Add, base, load16(top), 16)));
        self.emit(St::Assign(var_place(top, 16), bin(BinKind::Add, load16(top), load16(bytes), 16)));
        let number = self.vm_name();
        self.vm_base.insert(number, p);
        if zero {
            // `= {}` (C23 6.7.11): every byte is zero. A loop over the bytes, since their number is known only now
            let i = self.temp(16, false);
            self.span = span;
            self.emit(St::Assign(var_place(i, 16), konst(0, 16, false)));
            let byte = Place {
                base: Base::Ptr(p),
                off: 0,
                bit: None,
                idx: Some(Box::new(load16(i))),
                dbit: None,
                ty: Ty::Int(8, false),
            };
            let at = |st| S { st, span };
            let body = vec![
                at(St::Assign(byte, konst(0, 8, false))),
                at(St::Assign(var_place(i, 16), bin(BinKind::Add, load16(i), konst(1, 16, false), 16))),
            ];
            let more = Ex::boolean(ExK::Cmp(CmpKind::Lt, Box::new(load16(i)), Box::new(load16(bytes))));
            self.emit(St::While(more, body));
        }
        let ob = Obj {
            ty,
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
