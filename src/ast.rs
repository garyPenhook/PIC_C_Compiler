//! The syntax tree. Declarations keep their declarators as written; the checker turns them into types.

use crate::ctype::Kind;
use backend::diag::Span;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Storage {
    None,
    Typedef,
    Extern,
    Static,
    Auto,
    Register,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Quals {
    pub is_const: bool,
    pub is_volatile: bool,
    pub is_restrict: bool,
    pub space: Space,
}

/// XC8's pointer-target qualifiers `__rom` and `__ram` (DS-50002737L 5.3.6.2): where a pointer's target may be.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Space {
    #[default]
    Any,
    Rom,
    Ram,
}

/// The space is checked where a pointer is given a value; it does not make a different type.
impl PartialEq for Quals {
    fn eq(&self, o: &Self) -> bool {
        (self.is_const, self.is_volatile, self.is_restrict) == (o.is_const, o.is_volatile, o.is_restrict)
    }
}
impl Eq for Quals {}

/// The type specifiers of a declaration, already combined (`unsigned long int`).
#[derive(Clone, Debug, PartialEq)]
pub enum BaseTy {
    Void,
    Bool,
    /// `char`: signedness `None` is plain `char`.
    Char(Option<bool>),
    Short(bool),
    Int(bool),
    Long(bool),
    /// XC8 `__int24` / `__uint24`: 24 bits (signedness).
    Int24(bool),
    /// XC8 `__bit`: one bit of data memory; only an object placed with `__at(bit address)` is supported.
    Bit,
    LongLong(bool),
    Float,
    Double,
    LongDouble,
    /// `float _Complex`, `double _Complex` or `long double _Complex`.
    Complex(Kind),
    /// `nullptr_t` (C23), spelt `__cpic_nullptr_t` for `<stddef.h>`'s typedef.
    Nullptr,
    Typedef(String),
    /// `auto` with no type (C23): the declaration's initialiser gives the type. The parser replaces it with `Typeof` of
    /// a `TypeofArg::Auto`; one that remains has no initialiser.
    Infer,
    /// `_BitInt(N)` (C23): the width as an expression (in a `TypeofArg::Expr`), and whether it is signed.
    BitInt(std::rc::Rc<TypeofArg>, bool),
    /// `typeof(...)` or `typeof_unqual(...)` (C23); true for the second.
    Typeof(std::rc::Rc<TypeofArg>, bool),
    /// A `struct` or `union` specifier.
    Agg(std::rc::Rc<AggSpec>),
    Enum(std::rc::Rc<EnumSpec>),
}

/// `struct tag { members }`, `union tag { members }` or `struct tag`. `id` tells one occurrence in the source from another.
#[derive(Clone, Debug)]
pub struct AggSpec {
    pub id: usize,
    pub is_union: bool,
    pub tag: Option<String>,
    /// `None` for a reference to a tag defined elsewhere.
    pub body: Option<Vec<MemberDecl>>,
    /// The `_Static_assert`s of the body (C11 6.7.2.1).
    pub asserts: Vec<(Expr, String, Span)>,
    pub span: Span,
}

impl PartialEq for AggSpec {
    fn eq(&self, o: &Self) -> bool {
        self.id == o.id
    }
}

/// One declaration in a structure body: `int a, *b[3], c : 4;`. With no items and an untagged structure or union as its
/// type it is an anonymous member (C11 6.7.2.1p13).
#[derive(Clone, Debug)]
pub struct MemberDecl {
    pub spec: DeclSpec,
    pub items: Vec<MemberItem>,
    pub span: Span,
}

#[derive(Clone, Debug)]
pub struct MemberItem {
    pub decl: Declarator,
    /// The width of a bit-field.
    pub bits: Option<Expr>,
}

/// `enum tag { A, B = 3 }` or `enum tag`. `id` tells one occurrence in the source from another, so a definition is entered once
/// however many declarators share it.
#[derive(Clone, Debug)]
pub struct EnumSpec {
    pub id: usize,
    pub tag: Option<String>,
    /// `None` for a reference to a tag defined elsewhere.
    pub body: Option<Vec<Enumerator>>,
    /// C23 `enum e : type`: the underlying type.
    pub fixed: Option<TypeName>,
    pub span: Span,
}

impl PartialEq for EnumSpec {
    fn eq(&self, o: &Self) -> bool {
        self.id == o.id
    }
}

#[derive(Clone, Debug)]
pub struct Enumerator {
    pub name: String,
    pub value: Option<Expr>,
    pub span: Span,
}

#[derive(Clone, Debug)]
pub struct DeclSpec {
    /// `[[deprecated]]` and `[[nodiscard]]` written before the declaration or among its specifiers (C23).
    pub attrs: Attrs,
    /// C23 `constexpr`: the object is `const` and its value is a constant expression.
    pub constexpr: bool,
    pub storage: Storage,
    pub base: BaseTy,
    pub quals: Quals,
    pub inline: bool,
    pub noreturn: bool,
    /// XC8 `__interrupt(...)`: an interrupt service routine, and the priority the specifier names.
    pub isr: Option<IsrPrio>,
    /// `irq()` and `base()` of `__interrupt(...)`, on a device with a vectored interrupt controller.
    pub vectors: Option<Box<IsrVectors>>,
    /// `_Alignas(...)` specifiers, in the order written.
    pub align: Vec<AlignAs>,
    /// The word `signed` is written: a bit-field of type `signed int` is signed, one of plain `int` unsigned (DIALECT.md).
    pub signed_kw: bool,
    /// XC8 `__persistent`, where it is written: the objects are not cleared at start-up.
    pub persistent: Option<Span>,
    /// XC8 `__eeprom`: the objects are in data EEPROM.
    pub eeprom: Option<Span>,
    pub span: Span,
}

/// The sources a routine serves and the tables it is put in (XC8 DS-50002737L 5.9.1.4).
#[derive(Clone, Debug, Default)]
pub struct IsrVectors {
    /// `None` is `default`: every vector of the table that no routine names.
    pub irqs: Vec<(Option<Expr>, Span)>,
    pub bases: Vec<Expr>,
}

/// The operand of `_Alignas`: a type (the alignment of that type) or an integer constant expression.
#[derive(Clone, Debug)]
pub enum AlignAs {
    Type(Box<TypeName>, Span),
    Expr(Box<Expr>, Span),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IsrPrio {
    /// `__interrupt()`: single vector, or the high one when the program also has a low-priority routine.
    Unspecified,
    High,
    Low,
}

#[derive(Clone, Debug)]
pub enum Derive {
    Ptr(Quals),
    /// Element count (`None` for `[]`), and what is written before it inside the brackets of an array parameter.
    Array(Option<Box<Expr>>, ArrayParam),
    /// Parameters, and whether the list ends in `...`. `unspecified` is an empty `()` list (K&R style, no prototype).
    Func {
        params: Vec<Param>,
        variadic: bool,
        unspecified: bool,
    },
}

/// `int a[static const 4]` (C99 6.7.5.2, 6.7.5.3p7): the qualifiers inside the brackets qualify the pointer the parameter
/// becomes; `static` promises at least that many elements. Only in the outermost array of a parameter.
#[derive(Clone, Copy, Debug, Default)]
pub struct ArrayParam {
    pub q: Quals,
    pub is_static: bool,
    /// `[*]`: a variable size left unspecified, in a prototype.
    pub star: bool,
    /// Where the first of them is written, when there is one.
    pub span: Option<Span>,
}

#[derive(Clone, Debug)]
pub struct Param {
    pub spec: DeclSpec,
    pub decl: Declarator,
}

/// A declarator: the name (absent in an abstract declarator) and the type derivations, ordered from the name outwards to the base type.
#[derive(Clone, Debug, Default)]
pub struct Declarator {
    /// `[[deprecated]]` and `[[nodiscard]]` written after the name (C23).
    pub attrs: Attrs,
    pub name: Option<(String, Span)>,
    pub derive: Vec<Derive>,
    /// XC8 `__at(address)` after the declarator: the object lives at that fixed address (bit address for `__bit`).
    pub at: Option<Box<Expr>>,
}

/// The attributes that have an effect (C23 6.7.13): each with its message, empty if it has none.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Attrs {
    pub deprecated: Option<String>,
    pub nodiscard: Option<String>,
}

impl Attrs {
    pub fn is_empty(&self) -> bool {
        self.deprecated.is_none() && self.nodiscard.is_none()
    }
    /// These and `o`, where one that is set here wins.
    pub fn or(&self, o: &Attrs) -> Attrs {
        Attrs {
            deprecated: self.deprecated.clone().or_else(|| o.deprecated.clone()),
            nodiscard: self.nodiscard.clone().or_else(|| o.nodiscard.clone()),
        }
    }
}

/// The operand of `typeof`: a type name or an expression.
#[derive(Debug)]
// Held behind an `Rc`, so the size of the larger variants costs little.
#[allow(clippy::large_enum_variant)]
pub enum TypeofArg {
    Type(TypeName),
    Expr(Expr),
    /// The initialiser of an `auto` declaration: its type after lvalue conversion, unqualified.
    Auto(Expr),
}

impl PartialEq for TypeofArg {
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}

#[derive(Clone, Debug)]
pub struct TypeName {
    pub spec: DeclSpec,
    pub decl: Declarator,
}

#[derive(Clone, Debug)]
pub struct InitDecl {
    pub decl: Declarator,
    pub init: Option<Init>,
}

#[derive(Clone, Debug)]
pub enum Init {
    Expr(Expr),
    List(Vec<InitItem>, Span),
}

#[derive(Clone, Debug)]
pub struct InitItem {
    pub desig: Vec<Designator>,
    pub init: Init,
}

#[derive(Clone, Debug)]
pub enum Designator {
    Index(Expr),
    Field(String),
}

#[derive(Clone, Debug)]
pub struct Decl {
    pub spec: DeclSpec,
    pub items: Vec<InitDecl>,
    pub span: Span,
}

#[derive(Clone, Debug)]
pub struct FuncDef {
    pub spec: DeclSpec,
    pub decl: Declarator,
    pub body: Vec<BlockItem>,
    pub span: Span,
}

#[derive(Clone, Debug)]
pub enum Item {
    Decl(Decl),
    Func(FuncDef),
    StaticAssert(Expr, String, Span),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UnOp {
    Neg,
    Plus,
    Not,
    BitNot,
    Deref,
    AddrOf,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BinOp {
    Add,
    Sub,
    Mul,
    Div,
    Mod,
    Shl,
    Shr,
    Lt,
    Gt,
    Le,
    Ge,
    Eq,
    Ne,
    BitAnd,
    BitXor,
    BitOr,
    LogAnd,
    LogOr,
}

#[derive(Clone, Debug)]
pub struct Expr {
    pub k: ExprK,
    pub span: Span,
}

#[derive(Clone, Debug)]
pub enum ExprK {
    /// An integer constant: value, written with a `u` suffix, number of `l`s, and whether it was decimal.
    Int(u64, bool, u8, bool),
    Float(f32, crate::ctype::Kind),
    Char(i64),
    /// `L'x'`, `u'x'` or `U'x'`: the code, and which of the three.
    WChar(i64, WKind),
    /// `u8'x'` (C23): a `char8_t`, which is `unsigned char`.
    Char8(i64),
    /// `nullptr` (C23), spelt `__cpic_nullptr` after the keywords are read.
    Nullptr,
    /// `5wb`, `5uwb` (C23): the value, the width of its `_BitInt` type and whether that is signed.
    BitIntLit(u64, u8, bool),
    Str(Vec<u8>),
    /// A string with a `u8` prefix under C23: an array of `char8_t`, which is `unsigned char`.
    Str8(Vec<u8>),
    /// `__func__`: the name of the function being read.
    FuncName(Vec<u8>),
    /// `L"..."`, `u"..."` or `U"..."`: the units without the terminating zero.
    WStr(Vec<u32>, WKind),
    Ident(String),
    Unary(UnOp, Box<Expr>),
    Binary(BinOp, Box<Expr>, Box<Expr>),
    /// `a = b` (`None`) or `a op= b`.
    Assign(Option<BinOp>, Box<Expr>, Box<Expr>),
    PreInc(Box<Expr>),
    PreDec(Box<Expr>),
    PostInc(Box<Expr>),
    PostDec(Box<Expr>),
    Cond(Box<Expr>, Box<Expr>, Box<Expr>),
    Comma(Box<Expr>, Box<Expr>),
    Call(Box<Expr>, Vec<Expr>),
    Index(Box<Expr>, Box<Expr>),
    Member(Box<Expr>, String, bool),
    Cast(Box<TypeName>, Box<Expr>),
    SizeofExpr(Box<Expr>),
    SizeofType(Box<TypeName>),
    AlignofType(Box<TypeName>),
    /// `_Generic(controlling, type: expr, ..., default: expr)`; the type is `None` for `default`.
    Generic(Box<Expr>, Vec<GenericAssoc>),
    /// `(type){ initialiser list }`: an unnamed object (C99 6.5.2.5).
    CompoundLit(Box<TypeName>, Box<Init>),
}

/// The prefix of a wide literal: `L` (`wchar_t`, 32 bits, signed as in XC8), `u` (`char16_t`) or `U` (`char32_t`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum WKind {
    Wide,
    U16,
    U32,
}

#[derive(Clone, Debug)]
pub struct GenericAssoc {
    pub ty: Option<TypeName>,
    pub expr: Expr,
    pub span: Span,
}

#[derive(Clone, Debug)]
pub struct Stmt {
    pub k: StmtK,
    pub span: Span,
}

#[derive(Clone, Debug)]
pub enum BlockItem {
    Decl(Decl),
    StaticAssert(Expr, String, Span),
    Stmt(Stmt),
}

#[derive(Clone, Debug)]
pub enum ForInit {
    None,
    Expr(Expr),
    Decl(Decl),
}

#[derive(Clone, Debug)]
// The tree of one source file, built once: boxing the large variants is not worth the noise.
#[allow(clippy::large_enum_variant)]
pub enum StmtK {
    Expr(Option<Expr>),
    Block(Vec<BlockItem>),
    If(Expr, Box<Stmt>, Option<Box<Stmt>>),
    While(Expr, Box<Stmt>),
    DoWhile(Box<Stmt>, Expr),
    For(ForInit, Option<Expr>, Option<Expr>, Box<Stmt>),
    Switch(Expr, Box<Stmt>),
    Case(Expr, Box<Stmt>),
    Default(Box<Stmt>),
    Label(String, Box<Stmt>),
    Goto(String),
    Break,
    Continue,
    Return(Option<Expr>),
    /// `asm("...")`: the lines of text.
    Asm(String),
}
