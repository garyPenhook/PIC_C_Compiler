//! Linkage (C99 6.2.2) for a program of several source files (ADR 0002, ADR 0011).
//!
//! The files are lowered one after another into the one program. Each has a file scope, tags, typedefs and structure types
//! of its own; a name with linkage is entered in a table here and brought into the scope of a later file when that file
//! declares it, with the type as that file spells it. There are two tables: the names with external linkage, and the
//! definitions of the compiler's own headers, which are `static` there so that an unused one costs nothing, but of which
//! the program gets one copy however many files include the header (`rand` and `srand` must see the same state).

use crate::ast::{Quals, Storage};
use crate::ctype::*;
use crate::lower::*;
use backend::diag::Span;
use backend::ir::*;
use std::collections::HashMap;
use std::rc::Rc;

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum Linkage {
    /// Seen by this file only (`static` at file scope), or not linked at all.
    Internal,
    External,
    /// A `static` of a header built into the compiler.
    Library,
}

#[derive(Clone)]
pub(crate) enum Linked {
    Func(FuncId),
    /// The object, with the most complete type declared so far, and the file that defined it.
    Obj(Obj, Option<usize>),
}

#[derive(Default)]
pub(crate) struct Links {
    external: HashMap<String, Linked>,
    library: HashMap<String, Linked>,
    /// Every declaration of a name with linkage: its type, qualifiers and place.
    declared: Vec<(Linkage, String, CTy, Quals, Span)>,
    /// The type each name was first declared with, as written; for a `static` one, by its file.
    identities: HashMap<(Linkage, Option<usize>, String), (CTy, Span)>,
}

impl Links {
    /// The variables the files share: those with external linkage.
    pub(crate) fn external_vars(&self) -> std::collections::HashSet<VarId> {
        self.external.values().filter_map(|l| match l { Linked::Obj(Obj { loc: Loc::Var(v), .. }, _) => Some(*v), _ => None }).collect()
    }

    fn table(&mut self, l: Linkage) -> Option<&mut HashMap<String, Linked>> {
        match l {
            Linkage::Internal => None,
            Linkage::External => Some(&mut self.external),
            Linkage::Library => Some(&mut self.library),
        }
    }
    pub(crate) fn get(&mut self, l: Linkage, name: &str) -> Option<Linked> {
        self.table(l)?.get(name).cloned()
    }
    pub(crate) fn declared(&mut self, l: Linkage, name: &str, ty: CTy, q: Quals, span: Span) {
        if l != Linkage::Internal {
            self.declared.push((l, name.to_string(), ty, q, span));
        }
    }
    pub(crate) fn set(&mut self, l: Linkage, name: &str, v: Linked) {
        if let Some(t) = self.table(l) {
            t.insert(name.to_string(), v);
        }
    }
}

/// The type of `f` as an `()` declaration shows it.
fn no_prototype(f: &Rc<FnTy>) -> Rc<FnTy> {
    Rc::new(FnTy {
        unspecified: true,
        params: vec![],
        ..(**f).clone()
    })
}

/// One declaration of a name: its type, its qualifiers and where it is.
type Declared<'a> = (&'a CTy, Quals, Span);

impl Lower<'_> {
    /// Warns when a declaration spells a type that shares its representation with an earlier one's but is another type, as
    /// `short` after `int`: C does not let the two name one thing (6.2.7, 6.7p4). Nothing else follows from it, and
    /// declarations that do not agree at all are refused elsewhere.
    pub(crate) fn check_identity(&mut self, link: Linkage, name: &str, ty: &CTy, span: Span) {
        let key = (link, (link == Linkage::Internal).then_some(self.unit), name.to_string());
        match self.links.identities.get(&key) {
            // a prototype says more than a `()` declaration: it is what later ones are compared with
            Some((CTy::Func(first), _)) if first.unspecified && matches!(ty, CTy::Func(f) if !f.unspecified) => {}
            Some((first, prev)) => {
                if compatible(first, ty) && distinct(first, ty) {
                    let (was, is) = names_of_difference(first, ty);
                    let (message, prev) = (format!("'{name}' was declared with '{was}' and now with '{is}'"), *prev);
                    self.diags.warn_with("W-REDECL-TYPE", span, message).note(prev, "previous declaration is here");
                }
                return;
            }
            None => {}
        }
        self.links.identities.insert(key, (ty.clone(), span));
    }

    /// Starts the next source file: its own file scope.
    pub fn begin_unit(&mut self) {
        self.unit += 1;
        self.scopes = vec![HashMap::new()];
        self.internal.clear();
        self.not_inline.clear();
        self.internal_funcs.clear();
        // the parser numbers `struct` and `enum` specifiers from 0 in every file
        self.enum_types.clear();
        self.opaque_enums.clear();
        self.agg_types.clear();
        self.off_data.clear();
    }

    /// The linkage of a function declared with this storage class: external unless `static`, also inside a function.
    pub(crate) fn function_linkage(&self, storage: Storage, span: Span) -> Linkage {
        match storage {
            Storage::Static if self.builtin_files.contains(&span.file) => Linkage::Library,
            Storage::Static => Linkage::Internal,
            _ => Linkage::External,
        }
    }

    /// The linkage of an object declared with this storage class whose name is at `span`.
    pub(crate) fn object_linkage(&self, name: &str, storage: Storage, span: Span) -> Linkage {
        // `extern` after `static` keeps the internal linkage (C99 6.2.2p4)
        if self.internal.contains(name) {
            return Linkage::Internal;
        }
        let global = self.fid.is_none();
        match storage {
            Storage::Static if global && self.builtin_files.contains(&span.file) => Linkage::Library,
            Storage::Static => Linkage::Internal,
            Storage::Extern => Linkage::External,
            _ if global => Linkage::External,
            _ => Linkage::Internal,
        }
    }

    /// Before a function is declared: when this file has not declared it yet and another has, brings it into the file scope
    /// with the type spelled here. `false` when the two declarations do not agree (reported).
    pub(crate) fn import_func(
        &mut self,
        name: &str,
        fty: &Rc<FnTy>,
        span: Span,
        link: Linkage,
    ) -> bool {
        if self.scopes[0].contains_key(name) {
            // C99 6.2.2p7: internal and external linkage for one name in one file
            if link == Linkage::Internal
                && self.fid.is_none()
                && let Some(Sym::Func(id)) = self.scopes[0].get(name)
                && matches!(self.links.get(Linkage::External, name), Some(Linked::Func(x)) if x == *id)
            {
                self.err(
                    "E-REDECL",
                    span,
                    format!("'{name}' is declared 'static' after a declaration without it"),
                );
                return false;
            }
            return true;
        }
        match self.links.get(link, name) {
            None => true,
            Some(Linked::Obj(o, _)) => {
                self.clash(name, span, o.span);
                false
            }
            Some(Linked::Func(id)) => {
                let f = &self.fsyms[id];
                let proto = f.proto.clone();
                let whole = proto.clone().unwrap_or_else(|| f.ty.clone());
                if !compatible(&CTy::Func(whole), &CTy::Func(fty.clone())) {
                    let prev = f.span;
                    let d = self.diags.error_with(
                        "E-REDECL",
                        span,
                        format!("conflicting types for function '{name}'"),
                    );
                    d.note(prev, "previous declaration is here");
                    self.fail();
                    return false;
                }
                // the file sees the function as it declares it; a prototype after only `()` declarations elsewhere is
                // completed by `declare_func`, which this leaves the `()` type for
                self.fsyms[id].ty = match proto {
                    Some(_) if !fty.unspecified => fty.clone(),
                    _ => no_prototype(fty),
                };
                self.scopes[0].insert(name.to_string(), Sym::Func(id));
                true
            }
        }
    }

    fn clash(&mut self, name: &str, span: Span, prev: Span) {
        let d = self.diags.error_with(
            "E-REDECL",
            span,
            format!("'{name}' redeclared as a different kind of symbol"),
        );
        d.note(prev, "previous declaration is here");
        self.fail();
    }

    /// Before an object with linkage is declared: when this file has not declared it yet and another has, brings it into
    /// the file scope. `false` when there is nothing left to do: the declarations do not agree (reported), or this defines
    /// what another file has defined.
    pub(crate) fn import_object(
        &mut self,
        name: &str,
        span: Span,
        ty: &CTy,
        q: Quals,
        link: Linkage,
        defines: bool,
    ) -> bool {
        if let Some(sym) = self.scopes[0].get(name) {
            // this file has declared it already, perhaps only `extern`; a definition may still be the program's second
            return !(defines && matches!(sym, Sym::Obj(_)) && self.defined_elsewhere(name, span, link));
        }
        let mut o = match self.links.get(link, name) {
            None => return true,
            Some(Linked::Func(id)) => {
                let prev = self.fsyms[id].span;
                self.clash(name, span, prev);
                return false;
            }
            Some(Linked::Obj(o, _)) => o,
        };
        if !compatible(&o.ty, ty) || !same_quals(o.q, q) {
            let d = self.diags.error_with(
                "E-REDECL",
                span,
                format!("conflicting types for '{name}'"),
            );
            d.note(o.span, "previous declaration is here");
            self.fail();
            return false;
        }
        if let Loc::Var(v) = o.loc {
            self.vars[v].volatile |= q.is_volatile || ty.has_union();
        }
        o.ty = ty.clone();
        o.q = q;
        self.scopes[0].insert(name.to_string(), Sym::Obj(o));
        !(defines && self.defined_elsewhere(name, span, link))
    }

    /// Whether another file has defined the object, so that this file's definition is not to be made. That is an error,
    /// except for the definitions of the built-in headers, of which every file that includes one meets the same.
    fn defined_elsewhere(&mut self, name: &str, span: Span, link: Linkage) -> bool {
        let prev = match self.links.get(link, name) {
            Some(Linked::Obj(o, Some(u))) if u != self.unit && !matches!(o.loc, Loc::Abs(..) | Loc::Rom(_)) => o.span,
            _ => return false,
        };
        if link != Linkage::Library {
            let d = self.diags.error_with(
                "E-REDECL",
                span,
                format!("'{name}' is defined in two source files"),
            );
            d.note(prev, "first defined here");
            d.help("define it in one file and declare it 'extern' in the others");
            self.fail();
        }
        true
    }

    /// After an object with linkage was declared: records what is now known about it.
    pub(crate) fn publish_object(&mut self, name: &str, span: Span, link: Linkage) {
        let Some(Sym::Obj(o)) = self.scopes[0].get(name).cloned() else {
            return;
        };
        let (mut known, mut def_unit) = match self.links.get(link, name) {
            Some(Linked::Obj(k, u)) => (k, u),
            _ => (o.clone(), None),
        };
        if !compatible(&known.ty, &o.ty) {
            let d = self.diags.error_with(
                "E-REDECL",
                span,
                format!("conflicting types for '{name}'"),
            );
            d.note(known.span, "previous declaration is here");
            self.fail();
            return;
        }
        if known.ty.size().is_none() && o.ty.size().is_some() {
            known.ty = o.ty.clone();
        }
        if o.defined && def_unit.is_none() {
            def_unit = Some(self.unit);
            known.span = o.span;
        }
        self.links.declared(link, name, o.ty.clone(), o.q, span);
        known.loc = o.loc.clone();
        known.defined |= o.defined;
        known.has_init |= o.has_init;
        self.links.set(link, name, Linked::Obj(known, def_unit));
    }

    /// Every declaration of a name against every other. The checks made as each file is lowered compare with what was
    /// known then; a structure may be completed, or told apart from another of its tag, only by a later file.
    pub(crate) fn check_declarations(&mut self) {
        let mut seen: HashMap<(Linkage, &str), Vec<Declared<'_>>> = HashMap::new();
        let mut clashes = Vec::new();
        for (link, name, ty, q, span) in &self.links.declared {
            // the declarations that differ from one another; a repeat of one of them needs no look
            let kept = seen.entry((*link, name.as_str())).or_default();
            if kept.iter().any(|(t, p, _)| equivalent(t, ty) && same_quals(*p, *q)) {
                continue;
            }
            match kept
                .iter()
                .find(|(t, p, _)| !compatible(t, ty) || !same_quals(*p, *q))
            {
                Some((_, _, prev)) => clashes.push((name.clone(), *span, *prev)),
                None => kept.push((ty, *q, *span)),
            }
        }
        let mut told = std::collections::HashSet::new();
        for (name, span, prev) in clashes {
            if told.insert(name.clone()) {
                let d = self.diags.error_with(
                    "E-REDECL",
                    span,
                    format!("conflicting types for '{name}'"),
                );
                d.note(prev, "previous declaration is here");
                self.fail();
            }
        }
    }

    /// An object that is declared and used but that no file defines.
    pub(crate) fn check_undefined_objects(&mut self) {
        let blocks = self
            .funcs
            .iter()
            .flatten()
            .map(|f| f.body.as_slice())
            .chain(std::iter::once(self.startup.as_slice()));
        let (vars, tables) = backend::opt::referenced(blocks);
        let mut missing: Vec<(Span, String)> = self
            .links
            .external
            .iter()
            .chain(self.links.library.iter())
            .filter_map(|(name, l)| match l {
                Linked::Obj(o, _) if !o.defined && !self.rejected.contains(name) => match o.loc {
                    Loc::Var(v) if vars.contains(&v) => Some((o.span, name.clone())),
                    Loc::Flash(t) if tables.contains(&t) => Some((o.span, name.clone())),
                    Loc::Eeprom(a) if self.ee_used.contains(&a) => Some((o.span, name.clone())),
                    _ => None,
                },
                _ => None,
            })
            .collect();
        missing.sort_by_key(|(s, n)| (s.file, s.line, n.clone()));
        for (span, name) in missing {
            let d = self.diags.error_with(
                "E-UNDEF",
                span,
                format!("'{name}' is used but never defined"),
            );
            d.help("define it, or add the source file that does to the command line");
            self.fail();
        }
    }

    /// The `main` of the program.
    pub(crate) fn main_function(&mut self) -> Option<FuncId> {
        match self.links.get(Linkage::External, "main") {
            Some(Linked::Func(id)) => Some(id),
            _ => self.static_main,
        }
    }
}
