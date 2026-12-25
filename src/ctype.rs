//! C types and the pure integer rules: promotions, the usual arithmetic conversions, constant wrapping,
//! and the helpers that keep byte-sized arithmetic byte-sized in the IR (C99 6.3.1).

use backend::dwarf::{self, DField, DType};
use std::collections::HashMap;
use std::sync::Arc;
use crate::ast::Quals;
use backend::ir::{BinKind, CmpKind, Ex, ExK, Place, VarId, mask};
use backend::types::Ty;
use std::rc::Rc;

/// Which of the C types that share a representation a type is: plain `char` or `signed char`/`unsigned char`, `short` or
/// `int`, `float`, `double` or `long double` (or the `_Complex` of one of those). `==` never looks at it, so the code
/// generated is the same whichever it is; only diagnostics and `_Generic` ask, through `distinct`.
#[derive(Clone, Copy, Debug)]
pub enum Kind {
    /// The one of its representation that needs no mark: `signed char`, `unsigned char`, `int`, `long`, `float`.
    Std,
    PlainChar,
    Short,
    Double,
    LongDouble,
}

impl PartialEq for Kind {
    fn eq(&self, _: &Kind) -> bool {
        true
    }
}

impl Kind {
    /// The floating types in the order of their conversion rank (C99 6.3.1.8).
    fn float_rank(self) -> u8 {
        match self {
            Kind::Double => 1,
            Kind::LongDouble => 2,
            _ => 0,
        }
    }
}

/// Whether two types that `==` and `compatible` take as one, because they share a representation, are different types in C.
pub fn distinct(a: &CTy, b: &CTy) -> bool {
    differ(a, b, &mut Vec::new())
}

/// The names of two distinct types for a message: their own, or where those read alike (two function types, or pointers to
/// them), of the first parts of them that differ.
pub fn names_of_difference(a: &CTy, b: &CTy) -> (String, String) {
    let (x, y) = (a.name(), b.name());
    // of two function types it is the return type or parameter that says something
    if x != y && !matches!((a, b), (CTy::Func(_), CTy::Func(_))) {
        return (x, y);
    }
    let parts: Vec<(&CTy, &CTy)> = match (a, b) {
        (CTy::Array(p, _), CTy::Array(q, _)) | (CTy::Ptr(p, _), CTy::Ptr(q, _)) => vec![(p, q)],
        (CTy::Func(f), CTy::Func(g)) => std::iter::once((&f.ret, &g.ret)).chain(f.params.iter().zip(&g.params)).collect(),
        _ => vec![],
    };
    parts.into_iter().find(|(p, q)| distinct(p, q)).map_or((x, y), |(p, q)| names_of_difference(p, q))
}

fn differ(a: &CTy, b: &CTy, seen: &mut Vec<(usize, usize)>) -> bool {
    match (a, b) {
        (CTy::Int(_, _, x), CTy::Int(_, _, y)) | (CTy::Float(x), CTy::Float(y)) => std::mem::discriminant(x) != std::mem::discriminant(y),
        (CTy::Array(x, _), CTy::Array(y, _)) | (CTy::Ptr(x, _), CTy::Ptr(y, _)) => differ(x, y, seen),
        (CTy::Func(x), CTy::Func(y)) => {
            differ(&x.ret, &y.ret, seen)
                || !x.unspecified && !y.unspecified && x.params.iter().zip(&y.params).any(|(p, q)| differ(p, q, seen))
        }
        (CTy::Agg(x), CTy::Agg(y)) if x.complex.is_some() && y.complex.is_some() => {
            x.complex.map(|k| std::mem::discriminant(&k)) != y.complex.map(|k| std::mem::discriminant(&k))
        }
        (CTy::Agg(x), CTy::Agg(y)) if x.id != y.id && !seen.contains(&(x.id, y.id)) => {
            seen.push((x.id, y.id));
            let (dx, dy) = (x.def.borrow(), y.def.borrow());
            match (dx.as_ref(), dy.as_ref()) {
                (Some(dx), Some(dy)) => dx.members.iter().zip(&dy.members).any(|(m, n)| differ(&m.ty, &n.ty, seen)),
                _ => false,
            }
        }
        _ => false,
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum CTy {
    Void,
    Bool,
    /// IEEE 754 single precision, 32 bits: `float`, and also `double` and `long double`, as in XC8 (the `Kind` says which
    /// was written). It is held as its bit
    /// pattern in an unsigned 32-bit value; arithmetic and conversions are calls of the library in `include/__float.h`.
    Float(Kind),
    /// Width in bits (8, 16, 24 or 32), signedness, and which C type of that representation it is.
    Int(u8, bool, Kind),
    /// `_BitInt(N)` (C23): exactly N value bits (N up to `BITINT_MAX`) and signedness. It is held in the smallest of 8, 16, 24
    /// and 32 bits that has room (`bitint_container`), always as the value, sign-extended or zero-extended; arithmetic is
    /// done in that container and wrapped to N bits (ADR 0013). It is not promoted, and is a type of its own.
    BitInt(u8, bool),
    /// Element type and length.
    Array(Box<CTy>, Len),
    Func(Rc<FnTy>),
    /// A data pointer (ADR 0003, kind Data): 16 bits, unsigned. The pointee is never an incomplete array's element count.
    /// The qualifiers are those of the pointee (`const char *`, `volatile unsigned char *`).
    Ptr(Box<CTy>, Quals),
    /// A structure or union. Members are packed with no padding, as XC8 does (DS-50002737L 11.10).
    Agg(Rc<AggTy>),
}

/// The length of an array type.
#[derive(Clone, Copy, Debug)]
pub enum Len {
    /// A constant number of elements, of an element type whose size is constant.
    Known(u32),
    /// An incomplete array.
    Unknown,
    /// A variably modified level (C99 6.7.5.2): the count is not a constant, or the element's size is not. The variable
    /// holds the size of the whole array in bytes, worked out where the declaration was reached; `None` in a prototype,
    /// where nothing is evaluated.
    Runtime(Option<VarId>),
}

/// Sizes known only at run time agree with every size: a mismatch is undefined behaviour, not a different type.
impl PartialEq for Len {
    fn eq(&self, o: &Len) -> bool {
        match (self, o) {
            (Len::Known(a), Len::Known(b)) => a == b,
            (Len::Unknown, Len::Unknown) => true,
            (Len::Runtime(_), Len::Runtime(_) | Len::Known(_)) | (Len::Known(_), Len::Runtime(_)) => true,
            _ => false,
        }
    }
}

/// The bytes of an object, when they are a number or are held in a variable.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Bytes {
    Const(u32),
    Var(VarId),
}

/// A structure or union type. The members are filled in when the definition has been read, so a type can be named (and
/// pointed to) inside its own body. Two types are the same when they come from the same definition (`id`).
pub struct AggTy {
    pub id: usize,
    pub is_union: bool,
    pub tag: Option<String>,
    pub def: std::cell::RefCell<Option<AggDef>>,
    /// `Some(signed)` for the built-in 64-bit integer types `long long` and `unsigned long long` (ADR 0005): an object of
    /// eight bytes copied like a structure, whose arithmetic is done by the library `include/__ll.h`.
    pub ll: Option<bool>,
    /// `Some` for the built-in `_Complex` types, saying whose complex type it is: the real and the imaginary `float`,
    /// held and copied as a `long long` is. The three have one `id`, so that `==` takes them as one.
    pub complex: Option<Kind>,
    /// The marker `nullptr_t` points to (C23): see `CTy::nullptr_t`.
    pub nullptr: bool,
}

#[derive(Clone)]
pub struct AggDef {
    pub size: u32,
    pub members: Vec<Member>,
    /// Some part of the object is a union, so differently-sized accesses overlap.
    pub has_union: bool,
    /// A structure that ends in a flexible array member, or a union with such a structure among its members (C99
    /// 6.7.2.1p2, p16): it is no array element and no member of a structure. The member is not counted in `size`.
    pub flexible: bool,
    /// The alignment in bytes: 1 where the target has no alignment rule (PIC18, PIC16), else the largest of the members'.
    pub align: u32,
}

#[derive(Clone)]
pub struct Member {
    /// `None` for an anonymous structure or union, whose members belong to the enclosing one.
    pub name: Option<String>,
    pub ty: CTy,
    pub q: Quals,
    /// The byte offset; for a bit-field the byte of its storage unit.
    pub off: u32,
    /// A bit-field: the bit it starts at in that byte, and its width (XC8: always inside one byte, DS-50002737L 5.3.5.2).
    /// The member's `ty` is then the type a read of it has: `unsigned char`, or `_Bool`.
    pub bits: Option<(u8, u8)>,
}

impl FnTy {
    /// A structure or union is passed or returned by value: such a function is not called through a pointer.
    pub fn ret_or_param_is_agg(&self) -> bool {
        matches!(self.ret, CTy::Agg(_)) || self.params.iter().any(|p| matches!(p, CTy::Agg(_)))
    }
}

/// `ty` as a debugger shows it; `None` for a type no object has (`void`, a function, an incomplete structure). `seen`
/// keeps the structures already described, by their number, so that each is described once.
pub fn debug_type(ty: &CTy, seen: &mut HashMap<usize, Arc<DType>>) -> Option<Arc<DType>> {
    Some(Arc::new(match ty {
        CTy::Void | CTy::Func(_) => return None,
        CTy::Bool => DType::base("_Bool", 1, dwarf::ENC_BOOL),
        CTy::Float(_) => DType::base("float", 4, dwarf::ENC_FLOAT),
        CTy::Int(w, signed, _) => DType::int(u32::from(*w) / 8, *signed),
        CTy::BitInt(n, signed) => DType::int(u32::from(bitint_container(*n)) / 8, *signed),
        CTy::Array(e, Len::Known(n)) => DType::Array(debug_type(e, seen)?, *n),
        CTy::Array(..) => return None,
        // the value is the address (or a function's number); the name says what it points at
        CTy::Ptr(..) => {
            let bytes = ty.size()?;
            DType::Named(ty.name(), Arc::new(DType::int(bytes, false)))
        }
        CTy::Agg(a) => match a.ll {
            Some(signed) => DType::int(8, signed),
            None => {
                if let Some(t) = seen.get(&a.id) {
                    return Some(t.clone());
                }
                let def = a.def.borrow();
                let def = def.as_ref()?;
                let mut fields = Vec::new();
                debug_fields(def, 0, &mut fields, seen);
                let t = Arc::new(DType::Struct { tag: a.tag.clone().unwrap_or_default(), union: a.is_union, bytes: def.size, fields });
                seen.insert(a.id, t.clone());
                return Some(t);
            }
        },
    }))
}

/// The members of a structure or union, those of an anonymous one inside it among them.
fn debug_fields(def: &AggDef, base: u32, out: &mut Vec<DField>, seen: &mut HashMap<usize, Arc<DType>>) {
    for m in &def.members {
        match (&m.name, &m.ty) {
            (Some(name), t) => {
                if let Some(ty) = debug_type(t, seen) {
                    out.push(DField { name: name.clone(), offset: base + m.off, ty, bits: m.bits });
                }
            }
            (None, CTy::Agg(a)) => {
                if let Some(inner) = a.def.borrow().as_ref() {
                    debug_fields(inner, base + m.off, out, seen);
                }
            }
            (None, _) => {} // an unnamed bit-field
        }
    }
}

impl PartialEq for AggTy {
    fn eq(&self, o: &Self) -> bool {
        self.id == o.id
    }
}

impl std::fmt::Debug for AggTy {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "{} {}",
            if self.is_union { "union" } else { "struct" },
            self.tag.as_deref().unwrap_or("<anonymous>")
        )
    }
}

/// A member found by name: its byte offset, type, qualifiers and, for a bit-field, first bit and width.
pub type Found = (u32, CTy, Quals, Option<(u8, u8)>);

impl AggTy {
    /// The member called `name`, looking into anonymous members; its offset from the start of this type.
    pub fn find(&self, name: &str) -> Option<Found> {
        let def = self.def.borrow();
        for m in &def.as_ref()?.members {
            match &m.name {
                Some(n) if n == name => return Some((m.off, m.ty.clone(), m.q, m.bits)),
                None => {
                    if let CTy::Agg(inner) = &m.ty
                        && let Some((o, t, q, b)) = inner.find(name)
                    {
                        return Some((
                            m.off + o,
                            t,
                            Quals {
                                is_const: q.is_const || m.q.is_const,
                                is_volatile: q.is_volatile || m.q.is_volatile,
                                is_restrict: false,
                                space: crate::ast::Space::Any,
                            },
                            b,
                        ));
                    }
                }
                _ => {}
            }
        }
        None
    }
}

/// Whether two declarations of one object or function agree (C99 6.2.7). Within a file this is nearly equality; each
/// source file has its own structure types, so across files they are compared member by member.
pub fn compatible(a: &CTy, b: &CTy) -> bool {
    compat(a, b, false, &mut Vec::new())
}

/// The same declaration in another file: compatible, and leaving open nothing the other gives (an incomplete structure, an
/// array size, a prototype). Unlike compatibility this is transitive.
pub fn equivalent(a: &CTy, b: &CTy) -> bool {
    compat(a, b, true, &mut Vec::new())
}

/// Whether a later declaration in the same file agrees with an earlier one: the same type, but for an array size that only
/// one of them gives.
pub fn redeclares(a: &CTy, b: &CTy) -> bool {
    match (a, b) {
        (CTy::Array(x, n), CTy::Array(y, m)) => x == y && (*n == Len::Unknown || *m == Len::Unknown || n == m),
        _ => a == b,
    }
}

/// Whether calls through pointers of types `a` and `b` can share one dispatcher.
pub fn equivalent_signature(a: &FnTy, b: &FnTy) -> bool {
    equivalent(&a.ret, &b.ret)
        && a.params.len() == b.params.len()
        && a.params.iter().zip(&b.params).all(|(p, q)| equivalent(p, q))
}

/// Whether a function of type `a` can be the one a call through a pointer to `b` reaches.
pub fn same_signature(a: &FnTy, b: &FnTy) -> bool {
    // a variadic function is never called through a pointer: its variable arguments would not be there
    a.variadic == b.variadic
        && compatible(&a.ret, &b.ret)
        && a.params.len() == b.params.len()
        && a.params.iter().zip(&b.params).all(|(p, q)| compatible(p, q))
}

/// Qualified types are compatible only when identically qualified (C99 6.7.3p9).
pub fn same_quals(a: Quals, b: Quals) -> bool {
    a.is_const == b.is_const && a.is_volatile == b.is_volatile
}

/// `seen`: the pairs of structures being compared, taken as compatible while their members are (a list node points to its
/// own type).
fn compat(a: &CTy, b: &CTy, strict: bool, seen: &mut Vec<(usize, usize)>) -> bool {
    match (a, b) {
        (CTy::Array(x, n), CTy::Array(y, m)) => {
            (n == m || (!strict || matches!(n, Len::Runtime(_)) || matches!(m, Len::Runtime(_))) && (*n == Len::Unknown || *m == Len::Unknown)) && compat(x, y, strict, seen)
        }
        (CTy::Ptr(x, p), CTy::Ptr(y, q)) => same_quals(*p, *q) && compat(x, y, strict, seen),
        (CTy::Func(x), CTy::Func(y)) => {
            x.variadic == y.variadic
                && compat(&x.ret, &y.ret, strict, seen)
                && (!strict && (x.unspecified || y.unspecified)
                    || x.unspecified == y.unspecified
                        && x.params.len() == y.params.len()
                        && x.params.iter().zip(&y.params).all(|(p, q)| compat(p, q, strict, seen)))
        }
        (CTy::Agg(x), CTy::Agg(y)) => {
            if x.id == y.id {
                return true;
            }
            if x.ll != y.ll || x.is_union != y.is_union || x.tag != y.tag {
                return false;
            }
            let (dx, dy) = (x.def.borrow(), y.def.borrow());
            // an incomplete type is compatible with any definition of its tag
            let (Some(dx), Some(dy)) = (dx.as_ref(), dy.as_ref()) else {
                return !strict || dx.is_none() && dy.is_none();
            };
            if seen.contains(&(x.id, y.id)) {
                return true;
            }
            seen.push((x.id, y.id));
            dx.size == dy.size
                && dx.members.len() == dy.members.len()
                && dx.members.iter().zip(&dy.members).all(|(m, n)| {
                    m.name == n.name
                        && m.off == n.off
                        && m.bits == n.bits
                        && same_quals(m.q, n.q)
                        && compat(&m.ty, &n.ty, strict, seen)
                })
        }
        _ => a == b,
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct FnTy {
    pub ret: CTy,
    pub params: Vec<CTy>,
    pub variadic: bool,
    /// Declared with an empty `()`: no prototype, the parameters are not known (C99 6.7.5.3p14).
    pub unspecified: bool,
}

/// The widest `_BitInt` (`BITINT_MAXWIDTH`).
pub const BITINT_MAX: u8 = 32;

/// The width of the container of a `_BitInt(n)`: 8, 16, 24 or 32 bits.
pub fn bitint_container(n: u8) -> u8 {
    n.div_ceil(8) * 8
}

pub const INT: CTy = CTy::Int(16, true, Kind::Std);
pub const UINT: CTy = CTy::Int(16, false, Kind::Std);
pub const LONG: CTy = CTy::Int(32, true, Kind::Std);
pub const ULONG: CTy = CTy::Int(32, false, Kind::Std);

thread_local! {
    static LL_TYPES: [CTy; 2] = [ll_type(true), ll_type(false)];
}

/// The built-in eight-byte types, copied like structures.
fn eight_bytes(id: usize, ll: Option<bool>, complex: Option<Kind>) -> CTy {
    CTy::Agg(Rc::new(AggTy {
        id,
        is_union: false,
        tag: None,
        def: std::cell::RefCell::new(Some(AggDef {
            size: 8,
            members: vec![],
            has_union: false,
            flexible: false,
            align: 1,
        })),
        ll,
        complex,
        nullptr: false,
    }))
}

fn ll_type(signed: bool) -> CTy {
    eight_bytes(usize::MAX - usize::from(signed), Some(signed), None)
}

thread_local! {
    static COMPLEX_TYPES: [CTy; 3] = [Kind::Std, Kind::Double, Kind::LongDouble].map(|k| eight_bytes(usize::MAX - 2, None, Some(k)));
    /// `nullptr_t` (C23 6.2.5): a pointer, 16 bits, to a marker that is no type a program can name. It is no other pointer
    /// type, so `_Generic` tells it apart; a conversion of it to a pointer type or `_Bool` gives null.
    static NULLPTR_TYPE: CTy = CTy::Ptr(
        Box::new(CTy::Agg(Rc::new(AggTy {
            id: usize::MAX - 3,
            is_union: false,
            tag: Some("nullptr_t".into()),
            def: std::cell::RefCell::new(None),
            ll: None,
            complex: None,
            nullptr: true,
        }))),
        Quals::default(),
    );
}

impl CTy {
    /// `long long` (signed) or `unsigned long long`.
    pub fn ll(signed: bool) -> CTy {
        LL_TYPES.with(|t| t[usize::from(!signed)].clone())
    }
    pub fn is_ll(&self) -> bool {
        matches!(self, CTy::Agg(a) if a.ll.is_some())
    }
    /// Plain `char`, which is signed or not as `-fsigned-char` says and is the same type either way.
    pub fn plain_char(signed: bool) -> CTy {
        CTy::Int(8, signed, Kind::PlainChar)
    }
    /// The element type of a narrow string literal: plain `char`, or for C23's `u8""` `char8_t`, which is `unsigned char`.
    pub fn string_elem(unsigned_char: bool, utf8: bool) -> CTy {
        if utf8 { CTy::Int(8, false, Kind::Std) } else { CTy::plain_char(!unsigned_char) }
    }
    /// `float _Complex`, `double _Complex` or `long double _Complex`, by the real type's kind.
    pub fn complex(of: Kind) -> CTy {
        COMPLEX_TYPES.with(|t| t[usize::from(of.float_rank())].clone())
    }
    /// The kind of the real type that corresponds to a floating or complex type; that of `float` for any other.
    pub fn real_kind(&self) -> Kind {
        match self {
            CTy::Float(k) => *k,
            CTy::Agg(a) => a.complex.unwrap_or(Kind::Std),
            _ => Kind::Std,
        }
    }
    /// `nullptr_t`.
    pub fn nullptr_t() -> CTy {
        NULLPTR_TYPE.with(Clone::clone)
    }
    pub fn is_nullptr(&self) -> bool {
        matches!(self, CTy::Ptr(p, _) if matches!(&**p, CTy::Agg(a) if a.nullptr))
    }
    pub fn is_complex(&self) -> bool {
        matches!(self, CTy::Agg(a) if a.complex.is_some())
    }
    /// An arithmetic type that is an eight-byte object: a 64-bit integer or a complex number.
    pub fn is_wide(&self) -> bool {
        self.is_ll() || self.is_complex()
    }
    /// `_BitInt(N)`.
    pub fn is_bitint(&self) -> bool {
        matches!(self, CTy::BitInt(..))
    }
    /// A `_BitInt` as the integer type of its container, which holds its value as it is; any other type as it is.
    pub fn container(&self) -> CTy {
        match self {
            CTy::BitInt(n, s) => CTy::Int(bitint_container(*n), *s, Kind::Std),
            t => t.clone(),
        }
    }
    /// The number of value bits: N of a `_BitInt(N)`, else the width.
    pub fn value_width(&self) -> u8 {
        match self {
            CTy::BitInt(n, _) => *n,
            t => t.width(),
        }
    }
    pub fn is_integer(&self) -> bool {
        matches!(self, CTy::Bool | CTy::Int(..))
    }
    /// Whether some part of an object of this type is a union.
    pub fn has_union(&self) -> bool {
        match self {
            CTy::Agg(a) => a.is_union || a.def.borrow().as_ref().is_some_and(|d| d.has_union),
            CTy::Array(e, _) => e.has_union(),
            _ => false,
        }
    }
    /// A structure or union, or an array of them, with a `volatile` member at any depth: the object as a whole is then
    /// treated as `volatile`, so that no access to it is left out.
    pub fn has_volatile_member(&self) -> bool {
        match self {
            CTy::Agg(a) => a.def.borrow().as_ref().is_some_and(|d| d.members.iter().any(|m| m.q.is_volatile || m.ty.has_volatile_member())),
            CTy::Array(e, _) => e.has_volatile_member(),
            _ => false,
        }
    }
    pub fn is_float(&self) -> bool {
        matches!(self, CTy::Float(_))
    }
    /// A structure with a flexible array member, or a union holding one.
    pub fn has_flexible(&self) -> bool {
        matches!(self, CTy::Agg(a) if a.def.borrow().as_ref().is_some_and(|d| d.flexible))
    }
    pub fn is_array(&self) -> bool {
        matches!(self, CTy::Array(..))
    }
    pub fn is_pointer(&self) -> bool {
        matches!(self, CTy::Ptr(..))
    }
    /// A `const T *`: a pointer that may hold the address of data memory or of program memory (ADR 0003, kind Generic).
    /// It is 24 bits wide; bit 23 is set for data memory and clear for program memory.
    pub fn is_generic(&self) -> bool {
        matches!(self, CTy::Ptr(p, q) if q.is_const && !matches!(**p, CTy::Func(_)))
    }
    /// A pointer to a function. It holds a small number that names the function (0 is null), not an address: a call
    /// through it is a call of the dispatcher of its signature, which calls the function that has that number.
    /// Whether it is, or has an element or a member that is, a pointer to an object.
    pub fn holds_pointer(&self) -> bool {
        match self.base_elem() {
            CTy::Agg(t) => t.def.borrow().as_ref().is_some_and(|d| d.members.iter().any(|m| m.ty.holds_pointer())),
            t => t.is_pointer() && !t.is_fnptr(),
        }
    }
    pub fn is_fnptr(&self) -> bool {
        matches!(self, CTy::Ptr(p, _) if matches!(**p, CTy::Func(_)))
    }
    /// An integer, `_Bool` or pointer: what a condition, `!`, `&&` and `?:` accept.
    pub fn is_scalar(&self) -> bool {
        self.is_integer() || self.is_bitint() || self.is_pointer() || self.is_float() || self.is_wide()
    }
    /// An integer, `_Bool`, `long long` or floating type: a number.
    pub fn is_arithmetic(&self) -> bool {
        self.is_integer() || self.is_bitint() || self.is_float() || self.is_wide()
    }
    /// Width in bits of an integer, `_Bool` or pointer.
    pub fn width(&self) -> u8 {
        match self {
            CTy::Bool => 8,
            CTy::Float(_) => 32,
            CTy::Int(w, _, _) => *w,
            CTy::BitInt(n, _) => bitint_container(*n),
            CTy::Agg(a) if a.ll.is_some() => 64,
            CTy::Ptr(..) if self.is_fnptr() => 8,
            CTy::Ptr(..) => {
                if self.is_generic() {
                    24
                } else {
                    16
                }
            }
            _ => 0,
        }
    }
    pub fn signed(&self) -> bool {
        matches!(self, CTy::Int(_, true, _) | CTy::BitInt(_, true)) || matches!(self, CTy::Agg(a) if a.ll == Some(true))
    }
    /// Bytes the object takes; `None` for an incomplete or function type.
    pub fn size(&self) -> Option<u32> {
        match self {
            CTy::Void | CTy::Func(_) => None,
            CTy::Bool => Some(1),
            CTy::Float(_) => Some(4),
            CTy::Int(w, _, _) => Some(u32::from(*w) / 8),
            CTy::BitInt(n, _) => Some(u32::from(bitint_container(*n)) / 8),
            CTy::Array(e, Len::Known(n)) => Some(e.size()? * n),
            CTy::Array(..) => None,
            CTy::Ptr(..) if self.is_fnptr() => Some(1),
            CTy::Ptr(..) => Some(if self.is_generic() { 3 } else { 2 }),
            CTy::Agg(a) => a.def.borrow().as_ref().map(|d| d.size),
        }
    }
    /// `size`, or the variable that holds it for a variably modified array.
    pub fn bytes(&self) -> Option<Bytes> {
        match self {
            CTy::Array(_, Len::Runtime(v)) => v.map(Bytes::Var),
            t => t.size().map(Bytes::Const),
        }
    }
    /// An array whose size is found at run time: a variable length array.
    pub fn is_vla(&self) -> bool {
        matches!(self, CTy::Array(_, Len::Runtime(_)))
    }
    /// A variably modified type (C99 6.7.5p3): one with a variable length array somewhere in its declarator.
    pub fn is_vm(&self) -> bool {
        match self {
            CTy::Array(e, n) => matches!(n, Len::Runtime(_)) || e.is_vm(),
            CTy::Ptr(e, _) => e.is_vm(),
            CTy::Func(f) => f.ret.is_vm(),
            _ => false,
        }
    }
    /// The alignment in bytes of an object of this type. `word` is the target's rule that an object of two bytes or more
    /// sits at an even address (the dsPIC33); without it everything is 1, as on the PIC18 and PIC16.
    pub fn align(&self, word: bool) -> u32 {
        if !word {
            return 1;
        }
        match self {
            CTy::Array(e, _) => e.align(word),
            CTy::Agg(a) if a.ll.is_some() => 2,
            CTy::Agg(a) => a.def.borrow().as_ref().map_or(1, |d| d.align),
            t => if t.size().is_some_and(|n| n >= 2) { 2 } else { 1 },
        }
    }
    /// The backend's type for a scalar or an array of scalars.
    pub fn ir(&self) -> Ty {
        match self {
            CTy::Bool => Ty::Int(8, false),
            CTy::Float(_) => Ty::Int(32, false),
            CTy::Int(w, s, _) => Ty::Int(*w, *s),
            CTy::BitInt(n, s) => Ty::Int(bitint_container(*n), *s),
            CTy::Array(e, n) => Ty::Array(Box::new(e.ir()), if let Len::Known(n) = n { *n } else { 0 }),
            CTy::Ptr(..) => Ty::Int(self.width(), false),
            // a structure is bytes; its members are reached by offset
            CTy::Agg(a) => match a.def.borrow().as_ref() {
                Some(d) => Ty::Array(Box::new(Ty::Int(8, false)), d.size),
                None => Ty::Void,
            },
            CTy::Void | CTy::Func(_) => Ty::Void,
        }
    }
    /// The type the name of an object with this type is spelled with in messages.
    pub fn name(&self) -> String {
        match self {
            CTy::Void => "void".into(),
            CTy::Bool => "_Bool".into(),
            CTy::Float(Kind::Double) => "double".into(),
            CTy::Float(Kind::LongDouble) => "long double".into(),
            CTy::Float(_) => "float".into(),
            CTy::Int(8, _, Kind::PlainChar) => "char".into(),
            CTy::Int(16, true, Kind::Short) => "short".into(),
            CTy::Int(16, false, Kind::Short) => "unsigned short".into(),
            CTy::Int(8, false, _) => "unsigned char".into(),
            CTy::Int(8, true, _) => "signed char".into(),
            CTy::Int(16, true, _) => "int".into(),
            CTy::Int(16, false, _) => "unsigned int".into(),
            CTy::Int(32, true, _) => "long".into(),
            CTy::Int(32, false, _) => "unsigned long".into(),
            CTy::Int(w, s, _) => format!("{}int{w}", if *s { "" } else { "u" }),
            CTy::BitInt(n, s) => format!("{}_BitInt({n})", if *s { "" } else { "unsigned " }),
            CTy::Array(e, Len::Known(n)) => format!("{}[{n}]", e.name()),
            CTy::Array(e, Len::Unknown) => format!("{}[]", e.name()),
            CTy::Array(e, Len::Runtime(_)) => format!("{}[*]", e.name()),
            CTy::Func(f) => format!("{} (...)", f.ret.name()),
            CTy::Agg(a) if a.ll == Some(true) => "long long".into(),
            CTy::Agg(a) if a.ll == Some(false) => "unsigned long long".into(),
            CTy::Agg(a) if a.complex.is_some() => format!("{} _Complex", CTy::Float(self.real_kind()).name()),
            CTy::Agg(a) => format!(
                "{} {}",
                if a.is_union { "union" } else { "struct" },
                a.tag.as_deref().unwrap_or("<anonymous>")
            ),
            CTy::Ptr(..) if self.is_nullptr() => "nullptr_t".into(),
            CTy::Ptr(t, q) => format!(
                "{}{}{} *",
                if q.is_const { "const " } else { "" },
                if q.is_volatile { "volatile " } else { "" },
                t.name()
            ),
        }
    }
    /// Number of scalar elements an object of this type holds (a scalar is 1).
    pub fn scalar_count(&self) -> u32 {
        match self {
            CTy::Array(e, Len::Known(n)) => e.scalar_count() * n,
            _ => 1,
        }
    }
    /// The innermost element type of nested arrays.
    pub fn base_elem(&self) -> &CTy {
        match self {
            CTy::Array(e, _) => e.base_elem(),
            t => t,
        }
    }
}

/// C99 6.3.1.1p2: operands narrower than `int` become `int`. `int` is 16 bits here, so every 8-bit type fits.
pub fn promote(t: &CTy) -> CTy {
    match t {
        CTy::Bool => INT,
        CTy::Int(w, _, _) if *w < 16 => INT,
        // `short` becomes `int`, whose values it has
        CTy::Int(w, s, _) => CTy::Int(*w, *s, Kind::Std),
        t => t.clone(),
    }
}

/// C99 6.3.1.8: the type both operands convert to.
pub fn common(a: &CTy, b: &CTy) -> CTy {
    // the floating type, or the complex one, of the higher rank (6.3.1.8)
    let (x, y) = (a.real_kind(), b.real_kind());
    let kind = if x.float_rank() >= y.float_rank() { x } else { y };
    if a.is_complex() || b.is_complex() {
        return CTy::complex(kind);
    }
    if a.is_float() || b.is_float() {
        return CTy::Float(kind);
    }
    if a.is_ll() || b.is_ll() {
        // `long long` holds every value of the narrower types, so only an unsigned 64-bit operand makes it unsigned
        return CTy::ll(!(a.is_ll() && !a.signed() || b.is_ll() && !b.signed()));
    }
    let (a, b) = (promote(a), promote(b));
    let (wa, sa, wb, sb) = (a.width(), a.signed(), b.width(), b.signed());
    if wa == wb && sa == sb {
        return a;
    }
    if sa == sb {
        return if wa > wb { a } else { b };
    }
    let (u, s) = if !sa { (a, b) } else { (b, a) };
    // the unsigned type wins unless the signed one is wider and so holds every value of it
    if u.width() >= s.width() { u } else { s }
}

/// The value `k` as it reads in an integer type of `w` bits: wrapped into range.
pub fn wrap(k: i128, w: u8, signed: bool) -> i128 {
    let m = 1i128 << w;
    let v = k.rem_euclid(m);
    if signed && v >= m / 2 { v - m } else { v }
}

/// The width in bits of the bytes that hold a bit-field starting at bit `shift` of its first byte: what is read and written
/// to reach it.
pub fn field_storage(shift: u8, width: u8) -> u8 {
    (shift + width).div_ceil(8) * 8
}

/// The type of the value read from a bit-field of `width` bits whose member type is `ty` (ADR 0012): one of up to 8 bits
/// is a `char` of its signedness, one narrower than `int` is an `int` (it holds every value, as C99 6.3.1.1p2 wants), a
/// wider one has its own type, `unsigned int` for 16 unsigned bits.
pub fn field_value_ty(ty: &CTy, width: u8) -> CTy {
    match ty {
        CTy::Int(w, s, k) if width <= 8 => CTy::Int(8, *s, if *w == 8 { *k } else { Kind::Std }),
        CTy::Int(..) if width < 16 => CTy::Int(16, true, Kind::Std),
        CTy::Int(_, s, k) if width == 16 => CTy::Int(16, *s, *k),
        t => t.clone(),
    }
}

/// Whether the constant `k` is a value of a bit-field of `width` bits.
pub fn fits_field(k: i128, width: u8, signed: bool) -> bool {
    let (lo, hi) = range_of(width, signed);
    (lo..=hi).contains(&k)
}

pub fn range_of(w: u8, signed: bool) -> (i128, i128) {
    if signed {
        (-(1i128 << (w - 1)), (1i128 << (w - 1)) - 1)
    } else {
        (0, (1i128 << w) - 1)
    }
}

pub fn konst(k: i128, w: u8, signed: bool) -> Ex {
    Ex::konst(k as u32, w, signed)
}

/// The value of a constant expression as an integer.
pub fn const_value(ex: &Ex) -> Option<i128> {
    match ex.k {
        ExK::Const(v) => Some(if ex.signed {
            wrap(i128::from(v), ex.w, true)
        } else {
            i128::from(v & mask(ex.w))
        }),
        _ => None,
    }
}

/// Converts `ex` to `w` bits and `signed`, extending by the operand's own signedness; a constant is folded, a load is reread.
pub fn conv(ex: Ex, w: u8, signed: bool) -> Ex {
    if ex.w == w && ex.signed == signed {
        return ex;
    }
    if let Some(v) = const_value(&ex) {
        return konst(v, w, signed);
    }
    if ex.w == w {
        // the same bits read the other way: nodes whose result does not depend on the flag take the new one
        let free = match &ex.k {
            ExK::Load(_) | ExK::Conv(_) | ExK::Neg(_) | ExK::Com(_) => true,
            ExK::Bin(op, ..) => matches!(
                op,
                BinKind::Add
                    | BinKind::Sub
                    | BinKind::Mul
                    | BinKind::And
                    | BinKind::Or
                    | BinKind::Xor
            ),
            _ => false,
        };
        if free {
            return Ex { signed, ..ex };
        }
    }
    if w < ex.w {
        return narrow(ex, w, signed);
    }
    Ex::new(ExK::Conv(Box::new(ex)), w, signed)
}

/// `ex` cut to its low `w` bits (`w` is below the width of `ex`). Operations whose low bits depend only on the low
/// bits of their operands are narrowed first, so `(unsigned char)(a + b)` is an 8-bit addition.
pub fn narrow(ex: Ex, w: u8, signed: bool) -> Ex {
    debug_assert!(w < ex.w);
    let shrink = |x: Box<Ex>| Box::new(conv(*x, w, signed));
    match ex.k {
        ExK::Const(v) => Ex::konst(v, w, signed),
        ExK::Load(p) if p.bit.is_none() && p.dbit.is_none() && matches!(p.ty, Ty::Int(..)) => {
            Ex::new(
                ExK::Load(Place {
                    ty: Ty::Int(w, signed),
                    ..p
                }),
                w,
                signed,
            )
        }
        ExK::Neg(x) => Ex::new(ExK::Neg(shrink(x)), w, signed),
        ExK::Com(x) => Ex::new(ExK::Com(shrink(x)), w, signed),
        ExK::Bin(
            op @ (BinKind::Add
            | BinKind::Sub
            | BinKind::Mul
            | BinKind::And
            | BinKind::Or
            | BinKind::Xor),
            a,
            b,
        ) => Ex::new(ExK::Bin(op, shrink(a), shrink(b)), w, signed),
        ExK::Bin(BinKind::Shl, a, b) => Ex::new(ExK::Bin(BinKind::Shl, shrink(a), b), w, signed),
        ExK::Conv(x) => conv(*x, w, signed),
        k => Ex::new(ExK::Conv(Box::new(Ex { k, ..ex })), w, signed),
    }
}

/// The smallest and largest value the expression can take, judged from how it was built.
pub fn value_range(ex: &Ex) -> (i128, i128) {
    if let Some(v) = const_value(ex) {
        return (v, v);
    }
    match &ex.k {
        ExK::Conv(x) if x.w < ex.w => {
            let (lo, hi) = value_range(x);
            // a sign extension keeps the value; a zero extension of a signed value that may be negative does not
            if ex.signed || lo >= 0 {
                (lo, hi)
            } else {
                range_of(ex.w, ex.signed)
            }
        }
        ExK::Cmp(..) | ExK::AndAlso(..) | ExK::OrElse(..) | ExK::NotB(_) => (0, 1),
        // Two operands that are never negative: the result is no wider than the wider of them. (Not the narrower one,
        // true as that is: `compare` would then cut a wide operand down, and a `volatile` object or register pair
        // must still have all its bytes read.)
        ExK::Bin(BinKind::And, a, b) => {
            let (_, max) = range_of(ex.w, ex.signed);
            let (ra, rb) = (value_range(a), value_range(b));
            if ra.0 >= 0 && rb.0 >= 0 && ra.1.max(rb.1) <= max {
                (0, ra.1.max(rb.1))
            } else {
                range_of(ex.w, ex.signed)
            }
        }
        _ => range_of(ex.w, ex.signed),
    }
}

/// A comparison of two operands of one type, done in the narrowest width that holds both.
pub fn compare(kind: CmpKind, a: Ex, b: Ex) -> Ex {
    debug_assert!(a.w == b.w && a.signed == b.signed);
    let (ra, rb) = (value_range(&a), value_range(&b));
    for w in [8u8, 16] {
        if w >= a.w {
            break;
        }
        for signed in [false, true] {
            let (lo, hi) = range_of(w, signed);
            if ra.0 >= lo && ra.1 <= hi && rb.0 >= lo && rb.1 <= hi {
                let (x, y) = (conv(a, w, signed), conv(b, w, signed));
                return Ex::boolean(ExK::Cmp(kind, Box::new(x), Box::new(y)));
            }
        }
    }
    Ex::boolean(ExK::Cmp(kind, Box::new(a), Box::new(b)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use backend::ir::Base;

    fn var8() -> Ex {
        Ex::new(
            ExK::Load(Place {
                base: Base::Var(0),
                off: 0,
                bit: None,
                idx: None,
                dbit: None,
                ty: Ty::Int(8, false),
            }),
            8,
            false,
        )
    }

    #[test]
    fn promotions_and_common_types() {
        assert_eq!(promote(&CTy::Int(8, false, Kind::Std)), INT);
        assert_eq!(promote(&CTy::Bool), INT);
        assert_eq!(promote(&UINT), UINT);
        assert_eq!(common(&CTy::Int(8, false, Kind::Std), &CTy::Int(8, true, Kind::Std)), INT);
        assert_eq!(common(&UINT, &INT), UINT);
        assert_eq!(common(&LONG, &UINT), LONG);
        assert_eq!(common(&ULONG, &INT), ULONG);
        assert_eq!(common(&INT, &LONG), LONG);
        assert_eq!(common(&UINT, &ULONG), ULONG);
        assert_eq!(common(&LONG, &ULONG), ULONG);
    }

    #[test]
    fn wrapping() {
        assert_eq!(wrap(300, 8, false), 44);
        assert_eq!(wrap(-1, 8, false), 255);
        assert_eq!(wrap(200, 8, true), -56);
        assert_eq!(wrap(32768, 16, true), -32768);
        assert_eq!(wrap(-32769, 16, true), 32767);
    }

    #[test]
    fn narrowing_pushes_through_addition() {
        // (unsigned char)((int)a + (int)a) is an 8-bit addition of the loads
        let a16 = conv(var8(), 16, true);
        let sum = Ex::new(
            ExK::Bin(BinKind::Add, Box::new(a16.clone()), Box::new(a16)),
            16,
            true,
        );
        let n = conv(sum, 8, false);
        assert_eq!(n.w, 8);
        let ExK::Bin(BinKind::Add, x, y) = &n.k else {
            panic!("{n:?}")
        };
        assert!(matches!(x.k, ExK::Load(_)) && matches!(y.k, ExK::Load(_)));
    }

    #[test]
    fn and_of_two_narrow_operands_is_narrow() {
        let wide = |x: Ex| Ex::new(ExK::Conv(Box::new(x)), 16, true);
        let and = Ex::new(
            ExK::Bin(BinKind::And, Box::new(wide(var8())), Box::new(wide(var8()))),
            16,
            true,
        );
        let (_, hi) = value_range(&and);
        assert!(hi <= 255, "{hi}");
        let test = compare(CmpKind::Ne, and, konst(0, 16, true));
        let ExK::Cmp(_, a, _) = test.k else { panic!("no comparison") };
        assert_eq!(a.w, 8);

        // a wide operand keeps its width, so that all of it is read
        let word = Ex::new(
            ExK::Load(Place { base: Base::Var(1), off: 0, bit: None, idx: None, dbit: None, ty: Ty::Int(16, false) }),
            16,
            false,
        );
        let and = Ex::new(
            ExK::Bin(BinKind::And, Box::new(word), Box::new(konst(15, 16, false))),
            16,
            false,
        );
        let ExK::Cmp(_, a, _) = compare(CmpKind::Ne, and, konst(0, 16, false)).k else { panic!("no comparison") };
        assert_eq!(a.w, 16);
    }

    #[test]
    fn narrowing_keeps_division_wide() {
        let a16 = conv(var8(), 16, true);
        let q = Ex::new(
            ExK::Bin(BinKind::Div, Box::new(a16.clone()), Box::new(a16)),
            16,
            true,
        );
        let n = conv(q, 8, false);
        assert!(matches!(n.k, ExK::Conv(_)));
    }

    #[test]
    fn comparisons_of_bytes_are_bytes() {
        let a = conv(var8(), 16, true);
        let c = compare(CmpKind::Lt, a.clone(), a);
        let ExK::Cmp(_, x, _) = &c.k else { panic!() };
        assert_eq!(x.w, 8);
        // a constant that does not fit a byte keeps the compare wide
        let c = compare(CmpKind::Lt, conv(var8(), 16, true), konst(300, 16, true));
        let ExK::Cmp(_, x, _) = &c.k else { panic!() };
        assert_eq!(x.w, 16);
        // a byte against a negative constant: signed 16-bit is the narrowest that holds both
        let c = compare(CmpKind::Gt, conv(var8(), 16, true), konst(-1, 16, true));
        let ExK::Cmp(_, x, _) = &c.k else { panic!() };
        assert_eq!(x.w, 16);
    }

    #[test]
    fn constants_fold_through_conv() {
        assert_eq!(const_value(&conv(konst(-1, 16, true), 8, false)), Some(255));
        assert_eq!(
            const_value(&conv(konst(255, 8, false), 16, true)),
            Some(255)
        );
        assert_eq!(
            const_value(&conv(konst(-1, 8, true), 16, false)),
            Some(65535)
        );
    }
}
