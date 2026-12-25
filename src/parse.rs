//! The parser: tokens to the syntax tree (C99 6.5-6.9). It stops at the first syntax error; the error is in `diags`.

use crate::ast::*;
use crate::ctype::{BITINT_MAX, Kind};
use crate::lex::{
    Number, Tk, Token, body_of, char_value, parse_number, prefix_of, unescape, unescape_wide,
    wide_kind,
};
use crate::pp::Std;
use backend::diag::{Diagnostics, Span};
use std::collections::HashMap;

type R<T> = Result<T, ()>;

/// The text of adjacent string literals.
enum StrLit {
    Narrow(Vec<u8>),
    /// Some part had the prefix `u8`, under C23.
    Utf8(Vec<u8>),
    Wide(Vec<u32>, WKind),
}

pub struct Parser<'a> {
    /// `-std=c23`.
    c23: bool,
    /// A type name being read may hold the storage class of a compound literal.
    cl_storage: bool,
    /// `[[noreturn]]` was read in front of a declaration whose specifiers are not read yet.
    pending_noreturn: bool,
    pending_attrs: Attrs,
    toks: Vec<Token>,
    pos: usize,
    diags: &'a mut Diagnostics,
    /// Innermost last: whether a name is a typedef name (true) or hides one (false).
    scopes: Vec<HashMap<String, bool>>,
    /// Nesting of expressions, statements and declarators being parsed.
    depth: u32,
    /// Rungs of the `else if` ladder being parsed.
    ladder: u32,
    /// Numbers the `struct`, `union` and `enum` specifiers as they are met.
    next_tag: usize,
    /// The function whose body is being read: what `__func__` says.
    func_name: Option<String>,
}

/// C99 5.2.4.1 asks for 63 levels of parentheses and 127 of blocks; this is more than either and far below the stack.
const MAX_DEPTH: u32 = 400;

/// Words of XC8 and of C11 that are not read.
const NOT_PROVIDED: &[&str] = &["__attribute__", "_Atomic", "_Imaginary"];

/// XC8's qualifiers that say where an object goes (DS-50002737L 5.3.9).
const PLACE_KW: &[&str] = &["__persistent", "__near", "__far", "__bank", "__section"];

const TYPE_KW: &[&str] = &[
    "void", "char", "short", "int", "long", "float", "double", "signed", "unsigned", "_Bool",
    "_Complex", "_Atomic", "_Imaginary", "__cpic_nullptr_t", "struct", "union", "enum", "__bit", "__int24", "__uint24",
];
const QUAL_KW: &[&str] = &["const", "volatile", "restrict", "__restrict", "__rom", "__ram"];
const STORAGE_KW: &[&str] = &[
    "typedef",
    "extern",
    "static",
    "auto",
    "register",
    "_Thread_local",
    "__cpic_constexpr",
];
const FN_KW: &[&str] = &["inline", "__inline", "__inline__", "_Noreturn"];

/// The C23 keywords that are another spelling of one read already (6.4.1p2).
const C23_SPELLING: &[(&str, &str)] = &[
    ("bool", "_Bool"),
    ("alignas", "_Alignas"),
    ("alignof", "_Alignof"),
    ("static_assert", "_Static_assert"),
    ("thread_local", "_Thread_local"),
];

/// The C23 keywords for what is not provided: they are no names all the same.
const C23_NOT_YET: &[&str] = &[];

/// Puts the C23 keywords in the terms of the rest of the parser, which reads none of them.
fn c23_keywords(toks: Vec<Token>, diags: &mut Diagnostics) -> Option<Vec<Token>> {
    let mut out = Vec::with_capacity(toks.len());
    for mut t in toks {
        if t.k != Tk::Ident {
            out.push(t);
            continue;
        }
        if C23_NOT_YET.contains(&t.text.as_str()) {
            diags.error_with("E-UNSUPPORTED", t.span, format!("'{}' is not supported", t.text));
            return None;
        }
        if let Some((_, old)) = C23_SPELLING.iter().find(|s| s.0 == t.text) {
            t.text = old.to_string();
        } else if t.text == "typeof" || t.text == "typeof_unqual" || t.text == "constexpr" {
            t.text = format!("__cpic_{}", t.text);
        } else if t.text == "_BitInt" {
            t.text = "__cpic_bitint".into();
        } else if t.text == "nullptr" {
            // a null pointer constant of type `nullptr_t` (6.4.4.6)
            t.text = "__cpic_nullptr".into();
        } else if t.text == "true" || t.text == "false" {
            // a constant of type `bool` (6.4.4.5)
            let value = if t.text == "true" { "1" } else { "0" };
            for (k, text) in [(Tk::Punct, "("), (Tk::Punct, "("), (Tk::Ident, "_Bool"), (Tk::Punct, ")"), (Tk::Num, value), (Tk::Punct, ")")] {
                let mut part = t.clone();
                (part.k, part.text) = (k, text.to_string());
                out.push(part);
            }
            continue;
        }
        out.push(t);
    }
    Some(out)
}

pub fn parse(toks: Vec<Token>, std: Std, diags: &mut Diagnostics) -> Option<Vec<Item>> {
    let toks = if std == Std::C23 { c23_keywords(toks, diags)? } else { toks };
    let mut p = Parser {
        c23: std == Std::C23,
        cl_storage: false,
        pending_noreturn: false,
        pending_attrs: Attrs::default(),
        toks,
        pos: 0,
        diags,
        scopes: vec![HashMap::new()],
        depth: 0,
        ladder: 0,
        next_tag: 0,
        func_name: None,
    };
    let mut items = Vec::new();
    while !p.at_eof() {
        match p.external() {
            Ok(mut v) => items.append(&mut v),
            Err(()) => return None,
        }
    }
    Some(items)
}

impl Parser<'_> {
    fn peek(&self) -> &Token {
        &self.toks[self.pos.min(self.toks.len() - 1)]
    }
    fn peek_at(&self, n: usize) -> &Token {
        &self.toks[(self.pos + n).min(self.toks.len() - 1)]
    }
    fn at_eof(&self) -> bool {
        self.peek().k == Tk::Eof
    }
    fn next(&mut self) -> Token {
        let t = self.peek().clone();
        if self.pos < self.toks.len() - 1 {
            self.pos += 1;
        }
        t
    }
    fn is(&self, p: &str) -> bool {
        self.peek().is(p)
    }
    fn eat(&mut self, p: &str) -> bool {
        if self.is(p) {
            self.next();
            true
        } else {
            false
        }
    }
    fn is_kw(&self, s: &str) -> bool {
        self.peek().is_ident(s)
    }
    fn err<T>(&mut self, span: Span, msg: impl Into<String>) -> R<T> {
        // what XC8 would read here is not "not C": say that it is not provided
        // (after a type, as in `int __far x`, the word was taken for the name and the error is at what follows it)
        if self.peek().span == span {
            let before = self.pos.checked_sub(1).and_then(|i| self.toks.get(i));
            let word = [Some(self.peek()), before]
                .into_iter()
                .flatten()
                .find(|t| t.k == Tk::Ident && NOT_PROVIDED.contains(&t.text.as_str()))
                .map(|t| (t.span, format!("'{}'", t.text)));
            if let Some((at, what)) = word {
                return self.unsupported(at, &what);
            }
        }
        self.diags.error("E-SYNTAX", span, msg);
        Err(())
    }
    fn unsupported<T>(&mut self, span: Span, what: &str) -> R<T> {
        self.diags.error_with(
            "E-UNSUPPORTED",
            span,
            format!("{what} is not supported"),
        );
        Err(())
    }
    fn expect(&mut self, p: &str) -> R<Token> {
        if self.is(p) {
            Ok(self.next())
        } else {
            let t = self.peek().clone();
            let found = if t.k == Tk::Eof {
                "end of file".to_string()
            } else {
                format!("'{}'", t.text)
            };
            self.err(t.span, format!("expected '{p}' but found {found}"))
        }
    }
    fn ident(&mut self) -> R<(String, Span)> {
        let t = self.peek().clone();
        if t.k == Tk::Ident && !is_keyword(&t.text) {
            self.next();
            Ok((t.text, t.span))
        } else {
            self.err(t.span, format!("expected a name but found '{}'", t.text))
        }
    }

    /// Counts one more level of nesting; a program nested deeper than `MAX_DEPTH` is refused instead of overflowing the stack.
    fn enter(&mut self) -> R<()> {
        self.depth += 1;
        if self.depth > MAX_DEPTH {
            let sp = self.peek().span;
            return self.err(
                sp,
                "this is nested too deeply (the limit is about 200 parentheses or blocks)",
            );
        }
        Ok(())
    }

    // ---- scopes ------------------------------------------------------------------------------

    fn is_typedef_name(&self, name: &str) -> bool {
        for s in self.scopes.iter().rev() {
            if let Some(&t) = s.get(name) {
                return t;
            }
        }
        false
    }
    fn declare(&mut self, name: &str, typedef: bool) {
        self.scopes
            .last_mut()
            .unwrap()
            .insert(name.to_string(), typedef);
    }

    fn is_type_start(&self, n: usize) -> bool {
        let t = self.peek_at(n);
        if t.k != Tk::Ident {
            return false;
        }
        let s = t.text.as_str();
        TYPE_KW.contains(&s)
            || QUAL_KW.contains(&s)
            || STORAGE_KW.contains(&s)
            || FN_KW.contains(&s)
            || s == "_Alignas"
            || s == "__cpic_typeof"
            || s == "__cpic_bitint"
            || s == "__cpic_typeof_unqual"
            || s == "__attribute__"
            || s == "__interrupt"
            || PLACE_KW.contains(&s)
            || s == "__eeprom"
            || (self.is_typedef_name(s) && !self.peek_at(n + 1).is(":"))
    }

    // ---- declarations ------------------------------------------------------------------------

    fn external(&mut self) -> R<Vec<Item>> {
        self.attributes()?;
        if self.eat(";") {
            return Ok(vec![]);
        }
        if self.is_kw("_Static_assert") {
            return Ok(vec![self.static_assert_item()?]);
        }
        if self.is_kw("asm") || self.is_kw("__asm__") || self.is_kw("__asm") {
            // `asm("NAME equ 0E1Fh");` at file scope, as the device headers write for the assembler. Only the `equ` form,
            // which defines an assembler symbol this compiler has no use for, is accepted; it is read and dropped.
            let t = self.next();
            self.expect("(")?;
            let s = self.peek().clone();
            if s.k != Tk::Str {
                return self.err(s.span, "expected a string after 'asm('");
            }
            let text = String::from_utf8_lossy(&self.string_literal()?).into_owned();
            self.expect(")")?;
            self.expect(";")?;
            if !text
                .split_whitespace()
                .nth(1)
                .is_some_and(|w| w.eq_ignore_ascii_case("equ"))
            {
                return self.unsupported(
                    t.span,
                    "assembly text outside a function (only 'NAME equ VALUE' is read)"
                );
            }
            return Ok(vec![]);
        }
        let spec = self.decl_specs()?;
        if self.eat(";") {
            return Ok(vec![Item::Decl(Decl {
                span: spec.span,
                spec,
                items: vec![],
            })]);
        }
        let first = self.declarator(false)?;
        if self.is("{") && matches!(first.derive.first(), Some(Derive::Func { .. })) {
            let span = first.name.as_ref().map_or(spec.span, |n| n.1);
            if let Some((n, _)) = &first.name {
                self.declare(n, false);
            }
            let body = self.function_body(&first)?;
            return Ok(vec![Item::Func(FuncDef {
                spec,
                decl: first,
                body,
                span,
            })]);
        }
        let d = self.decl_rest(spec, first)?;
        Ok(vec![Item::Decl(d)])
    }

    fn static_assert_item(&mut self) -> R<Item> {
        let t = self.next();
        self.expect("(")?;
        let e = self.assign_expr()?;
        let mut msg = String::new();
        if self.eat(",") {
            let s = self.peek().clone();
            if s.k != Tk::Str {
                return self.err(s.span, "expected the message string of _Static_assert");
            }
            msg = String::from_utf8_lossy(&self.string_literal()?).into_owned();
        }
        self.expect(")")?;
        self.expect(";")?;
        Ok(Item::StaticAssert(e, msg, t.span))
    }

    /// The declarators after the first one, the initialisers and the closing `;`.
    fn decl_rest(&mut self, mut spec: DeclSpec, first: Declarator) -> R<Decl> {
        let infer = spec.base == BaseTy::Infer;
        let mut items = Vec::new();
        let mut decl = first;
        loop {
            if let Some((n, _)) = &decl.name {
                let td = spec.storage == Storage::Typedef;
                self.declare(n, td);
            }
            let init = if self.eat("=") {
                Some(self.initializer()?)
            } else {
                None
            };
            if infer {
                // `auto x = e;` (6.7.10): the type is that of the initialiser, for a plain name and nothing else
                let at = decl.name.as_ref().map_or(spec.span, |n| n.1);
                match (&init, decl.derive.is_empty() && decl.name.is_some(), items.is_empty()) {
                    (Some(Init::Expr(e)), true, true) => {
                        spec.base = BaseTy::Typeof(std::rc::Rc::new(TypeofArg::Auto(e.clone())), false);
                    }
                    // the next name: the lowering checks that its initialiser has the same type
                    (Some(Init::Expr(_)), true, false) => {}
                    (Some(Init::List(..)), ..) => {
                        return self.err(at, "an 'auto' declaration cannot take a braced initialiser");
                    }
                    (None, ..) => return self.err(at, "an 'auto' declaration needs an initialiser"),
                    (_, false, _) => {
                        return self.err(at, "'auto' is for a plain name: no '*', '[]' or '()' in the declarator");
                    }
                }
            }
            items.push(InitDecl { decl, init });
            if self.eat(",") {
                decl = self.declarator(false)?;
            } else {
                break;
            }
        }
        self.expect(";")?;
        self.pending_attrs = Attrs::default();
        Ok(Decl {
            span: spec.span,
            spec,
            items,
        })
    }

    fn initializer(&mut self) -> R<Init> {
        self.enter()?;
        let r = self.initializer_inner();
        self.depth -= 1;
        r
    }

    fn initializer_inner(&mut self) -> R<Init> {
        if self.is("{") {
            let open = self.next();
            let mut items = Vec::new();
            while !self.is("}") {
                let mut desig = Vec::new();
                loop {
                    if self.eat("[") {
                        let e = self.cond_expr()?;
                        self.expect("]")?;
                        desig.push(Designator::Index(e));
                    } else if self.is(".") && self.peek_at(1).k == Tk::Ident {
                        self.next();
                        desig.push(Designator::Field(self.next().text));
                    } else {
                        break;
                    }
                }
                if !desig.is_empty() {
                    self.expect("=")?;
                }
                let init = self.initializer()?;
                items.push(InitItem { desig, init });
                if !self.eat(",") {
                    break;
                }
            }
            self.expect("}")?;
            if items.is_empty() && !self.c23 {
                self.diags.warn("W-C23", open.span, "an empty initialiser '{}' is C23: write '{0}', or build with -std=c23");
            }
            return Ok(Init::List(items, open.span));
        }
        Ok(Init::Expr(self.assign_expr()?))
    }

    /// After `struct` or `union`: an optional tag and an optional body of member declarations.
    /// The attributes inside a `struct`, `union` or `enum` specifier are not those of what the declaration declares.
    fn agg_spec(&mut self, is_union: bool, span: Span) -> R<AggSpec> {
        let saved = std::mem::take(&mut self.pending_attrs);
        let r = self.agg_spec_inner(is_union, span);
        self.pending_attrs = saved;
        r
    }

    fn agg_spec_inner(&mut self, is_union: bool, span: Span) -> R<AggSpec> {
        let id = self.next_tag;
        self.next_tag += 1;
        self.attributes()?;
        let tag = if self.peek().k == Tk::Ident && !self.is("{") {
            Some(self.ident()?.0)
        } else {
            None
        };
        self.attributes()?;
        let mut body = None;
        let mut asserts = Vec::new();
        if self.eat("{") {
            self.enter()?;
            let mut members = Vec::new();
            while !self.is("}") {
                if self.at_eof() {
                    let sp = self.peek().span;
                    return self.err(sp, "the structure body is not closed");
                }
                if self.is_kw("_Static_assert") {
                    if let Item::StaticAssert(e, m, s) = self.static_assert_item()? {
                        asserts.push((e, m, s));
                    }
                    continue;
                }
                let mspan = self.peek().span;
                let spec = self.decl_specs()?;
                let mut items = Vec::new();
                if !self.is(";") {
                    loop {
                        let decl = if self.is(":") {
                            Declarator::default()
                        } else {
                            self.declarator(false)?
                        };
                        let bits = if self.eat(":") {
                            Some(self.assign_expr()?)
                        } else {
                            None
                        };
                        items.push(MemberItem { decl, bits });
                        if !self.eat(",") {
                            break;
                        }
                    }
                }
                self.expect(";")?;
                members.push(MemberDecl {
                    spec,
                    items,
                    span: mspan,
                });
            }
            self.expect("}")?;
            self.depth -= 1;
            if members.is_empty() {
                return self.err(span, "a structure or union needs at least one member");
            }
            body = Some(members);
        } else if tag.is_none() {
            let kw = if is_union { "union" } else { "struct" };
            return self.err(span, format!("expected a tag or '{{' after '{kw}'"));
        }
        Ok(AggSpec {
            id,
            is_union,
            tag,
            asserts,
            body,
            span,
        })
    }

    /// After `enum`: an optional tag and an optional `{ name [= value], ... }`.
    fn enum_spec(&mut self, span: Span) -> R<EnumSpec> {
        let saved = std::mem::take(&mut self.pending_attrs);
        let r = self.enum_spec_inner(span);
        self.pending_attrs = saved;
        r
    }

    fn enum_spec_inner(&mut self, span: Span) -> R<EnumSpec> {
        let id = self.next_tag;
        self.next_tag += 1;
        self.attributes()?;
        let tag = if self.peek().k == Tk::Ident && !self.is("{") {
            Some(self.ident()?.0)
        } else {
            None
        };
        self.attributes()?;
        // C23 6.7.3.3: `enum e : unsigned char { ... }`; a width after a colon is a bit-field, which no type name is
        let mut fixed = None;
        if self.c23 && self.is(":") && self.is_type_start(1) {
            self.next();
            fixed = Some(self.type_name()?);
            self.attributes()?;
        }
        let mut body = None;
        if self.eat("{") {
            let mut list = Vec::new();
            while !self.is("}") {
                let (name, nspan) = self.ident()?;
                self.attributes()?;
                self.declare(&name, false);
                let value = if self.eat("=") {
                    Some(self.assign_expr()?)
                } else {
                    None
                };
                list.push(Enumerator {
                    name,
                    value,
                    span: nspan,
                });
                if !self.eat(",") {
                    break;
                }
            }
            self.expect("}")?;
            if list.is_empty() {
                return self.err(span, "an enumeration needs at least one name");
            }
            body = Some(list);
        } else if tag.is_none() {
            return self.err(span, "expected a tag or '{' after 'enum'");
        }
        Ok(EnumSpec {
            id,
            tag,
            body,
            fixed,
            span,
        })
    }

    fn decl_specs(&mut self) -> R<DeclSpec> {
        let span = self.peek().span;
        let mut storage = Storage::None;
        let mut quals = Quals::default();
        let (mut inline, mut noreturn) = (false, false);
        let mut isr: Option<IsrPrio> = None;
        let mut vectors: Option<Box<IsrVectors>> = None;
        let mut align: Vec<AlignAs> = Vec::new();
        let mut persistent: Option<Span> = None;
        let mut auto_seen = false;
        let mut constexpr = false;
        let mut bitint: Option<std::rc::Rc<TypeofArg>> = None;
        let mut eeprom: Option<Span> = None;
        let (mut signed, mut unsigned, mut short, mut longs) = (false, false, false, 0u8);
        let (mut kw_char, mut kw_int, mut kw_float, mut kw_double, mut kw_void, mut kw_bool) =
            (false, false, false, false, false, false);
        let mut kw_complex = false;
        let mut named: Option<BaseTy> = None;
        // XC8 `__bit`, `__int24`, `__uint24` (None, or Some(signed) for the 24-bit ones)
        let (mut kw_bit, mut kw_24): (bool, Option<bool>) = (false, None);
        let mut any = false;
        loop {
            if self.attr_ahead() {
                self.attributes()?;
                continue;
            }
            let t = self.peek().clone();
            if t.k != Tk::Ident {
                break;
            }
            let s = t.text.as_str();
            if s != "__attribute__" && NOT_PROVIDED.contains(&s) {
                let what = format!("'{s}'");
                return self.unsupported(t.span, &what);
            }
            if self.place_qualifier()? {
                any = true;
                continue;
            }
            match s {
                "__persistent" => persistent = Some(t.span),
                "__eeprom" => eeprom = Some(t.span),
                "__cpic_constexpr" => {
                    // C23 6.7.2: a storage-class specifier that makes the object `const` and its value a constant
                    constexpr = true;
                    quals.is_const = true;
                }
                "typedef" | "extern" | "static" | "auto" | "register" => {
                    // C23 6.7.2: `auto` may come with another storage class, as `static auto x = 1;`
                    let with_auto = self.c23 && (s == "auto" || auto_seen);
                    if s == "auto" {
                        auto_seen = true;
                    }
                    if storage != Storage::None && !(with_auto && (s == "auto" || storage == Storage::Auto)) {
                        return self.err(t.span, "more than one storage class in a declaration");
                    }
                    if s == "auto" && storage != Storage::None {
                        self.next();
                        continue;
                    }
                    storage = match s {
                        "typedef" => Storage::Typedef,
                        "extern" => Storage::Extern,
                        "static" => Storage::Static,
                        "auto" => Storage::Auto,
                        _ => Storage::Register,
                    };
                }
                "_Thread_local" => {
                    return self.unsupported(
                        t.span,
                        "_Thread_local"
                    );
                }
                "const" => quals.is_const = true,
                "volatile" => quals.is_volatile = true,
                "restrict" | "__restrict" => quals.is_restrict = true,
                "__rom" | "__ram" => {
                    if self.add_space(&mut quals, &t) {
                        return Err(());
                    }
                }
                "inline" | "__inline" | "__inline__" => inline = true,
                "_Noreturn" => noreturn = true,
                "__interrupt" => {
                    self.next();
                    let (prio, v) = self.interrupt_args()?;
                    isr = Some(prio);
                    vectors = v;
                    any = true;
                    continue;
                }
                "__attribute__" => {
                    self.next();
                    if self.attribute_list()? {
                        isr = Some(IsrPrio::Unspecified);
                    }
                    any = true;
                    continue;
                }
                "_Alignas" => {
                    self.next();
                    self.expect("(")?;
                    if self.is_type_start(0) {
                        let ty = self.type_name()?;
                        align.push(AlignAs::Type(Box::new(ty), t.span));
                    } else {
                        let e = self.cond_expr()?;
                        align.push(AlignAs::Expr(Box::new(e), t.span));
                    }
                    self.expect(")")?;
                    any = true;
                    continue;
                }
                "signed" => signed = true,
                "unsigned" => unsigned = true,
                "short" => short = true,
                "long" => longs += 1,
                "char" => kw_char = true,
                "int" => kw_int = true,
                "float" => kw_float = true,
                "double" => kw_double = true,
                "void" => kw_void = true,
                "_Bool" => kw_bool = true,
                "__bit" => kw_bit = true,
                "__int24" => kw_24 = Some(true),
                "__uint24" => kw_24 = Some(false),
                "_Complex" => kw_complex = true,
                "__cpic_bitint" if named.is_none() && bitint.is_none() => {
                    self.next();
                    self.expect("(")?;
                    let w = self.assign_expr()?;
                    self.expect(")")?;
                    bitint = Some(std::rc::Rc::new(TypeofArg::Expr(w)));
                    any = true;
                    continue;
                }
                "__cpic_typeof" | "__cpic_typeof_unqual" if named.is_none() => {
                    self.next();
                    self.expect("(")?;
                    let arg = if self.is_type_start(0) {
                        TypeofArg::Type(self.type_name()?)
                    } else {
                        TypeofArg::Expr(self.expr()?)
                    };
                    self.expect(")")?;
                    named = Some(BaseTy::Typeof(std::rc::Rc::new(arg), s == "__cpic_typeof_unqual"));
                    any = true;
                    continue;
                }
                "__cpic_nullptr_t" if named.is_none() => {
                    self.next();
                    named = Some(BaseTy::Nullptr);
                    any = true;
                    continue;
                }
                "enum" if named.is_none() => {
                    self.next();
                    let e = self.enum_spec(t.span)?;
                    named = Some(BaseTy::Enum(std::rc::Rc::new(e)));
                    any = true;
                    continue;
                }
                "struct" | "union" if named.is_none() => {
                    self.next();
                    let a = self.agg_spec(s == "union", t.span)?;
                    named = Some(BaseTy::Agg(std::rc::Rc::new(a)));
                    any = true;
                    continue;
                }
                _ if named.is_none()
                    && !(signed
                        || unsigned
                        || short
                        || longs > 0
                        || kw_char
                        || kw_int
                        || kw_float
                        || kw_double
                        || kw_void
                        || kw_bit
                        || kw_24.is_some()
                        || kw_bool
                        || kw_complex)
                    && self.is_typedef_name(s) =>
                {
                    named = Some(BaseTy::Typedef(s.to_string()));
                }
                _ => break,
            }
            any = true;
            self.next();
        }
        if !any {
            let t = self.peek().clone();
            return self.err(t.span, format!("expected a type but found '{}'", t.text));
        }
        let base = if let Some(w) = bitint {
            // `unsigned _BitInt(5)`, `signed _BitInt(5)`, `_BitInt(5)`: nothing else names the type
            if named.is_some() || short || longs > 0 || kw_char || kw_int || kw_float || kw_double || kw_void || kw_bit
                || kw_24.is_some() || kw_bool || kw_complex || (signed && unsigned)
            {
                return self.err(span, "'_BitInt' is combined with no other type specifier but 'signed' or 'unsigned'");
            }
            BaseTy::BitInt(w, !unsigned)
        } else if let Some(b) = named {
            b
        } else if kw_bit || kw_24.is_some() {
            let others = signed
                || unsigned
                || short
                || longs > 0
                || kw_char
                || kw_int
                || kw_float
                || kw_double
                || kw_void
                || kw_bool
                || kw_complex;
            if others || kw_bit && kw_24.is_some() {
                return self.err(span, "invalid combination of type specifiers");
            }
            match kw_24 {
                Some(s) => BaseTy::Int24(s),
                None => BaseTy::Bit,
            }
        } else {
            let count = [
                kw_char,
                kw_int && !(short || longs > 0),
                kw_float,
                kw_double,
                kw_void,
                kw_bool,
            ]
            .iter()
            .filter(|b| **b)
            .count();
            if signed && unsigned
                || kw_complex && (signed || unsigned || short || longs > 1 || kw_char || kw_int || kw_void || kw_bool)
                || count > 1
                || (kw_float || kw_void || kw_bool) && (signed || unsigned || short || longs > 0)
                || kw_char && (short || longs > 0)
                || short && longs > 0
                || longs > 2
                || kw_double && (short || longs > 1)
            {
                return self.err(span, "invalid combination of type specifiers");
            }
            let sign = !unsigned;
            if kw_complex {
                if !(kw_float || kw_double) {
                    return self.err(span, "'_Complex' goes with 'float', 'double' or 'long double'");
                }
                BaseTy::Complex(match (kw_float, longs) {
                    (true, _) => Kind::Std,
                    (false, 0) => Kind::Double,
                    _ => Kind::LongDouble,
                })
            } else if kw_void {
                BaseTy::Void
            } else if kw_bool {
                BaseTy::Bool
            } else if kw_float {
                BaseTy::Float
            } else if kw_double {
                if longs == 1 {
                    BaseTy::LongDouble
                } else {
                    BaseTy::Double
                }
            } else if kw_char {
                BaseTy::Char(if signed {
                    Some(true)
                } else if unsigned {
                    Some(false)
                } else {
                    None
                })
            } else if short {
                BaseTy::Short(sign)
            } else if longs == 2 {
                BaseTy::LongLong(sign)
            } else if longs == 1 {
                BaseTy::Long(sign)
            } else if kw_int || signed || unsigned {
                BaseTy::Int(sign)
            } else if self.c23 && auto_seen {
                BaseTy::Infer
            } else {
                return self.err(
                    span,
                    "a declaration needs a type (implicit int is not allowed in C99)",
                );
            }
        };
        if constexpr && matches!(storage, Storage::Typedef | Storage::Extern) {
            return self.err(span, "'constexpr' cannot be combined with 'typedef' or 'extern'");
        }
        // `constexpr auto x = 1;` is an object of its own at file scope, and automatic in a block
        if constexpr && storage == Storage::Auto && base == BaseTy::Infer {
            storage = Storage::None;
        }
        Ok(DeclSpec {
            attrs: std::mem::take(&mut self.pending_attrs),
            constexpr,
            storage,
            base,
            quals,
            inline,
            noreturn: noreturn || std::mem::take(&mut self.pending_noreturn),
            isr,
            vectors,
            align,
            signed_kw: signed,
            persistent,
            eeprom,
            span,
        })
    }

    /// `__rom` or `__ram`, at `t`; `__rom` implies `const`. True when it contradicts the other, which is reported.
    fn add_space(&mut self, q: &mut Quals, t: &Token) -> bool {
        let space = if t.text == "__rom" { Space::Rom } else { Space::Ram };
        if q.space != Space::Any && q.space != space {
            let _: R<()> = self.err(t.span, "'__rom' and '__ram' cannot both qualify one declaration");
            return true;
        }
        q.space = space;
        q.is_const |= space == Space::Rom;
        false
    }

    /// XC8's `__near`, `__far`, `__bank(n)` and `__section("name")`, when one comes next: read and dropped. XC8 itself
    /// ignores the first three unless `-maddrqual` makes them binding (DS-50002737L 5.3.9.1, 5.3.9.3, 5.3.9.4); a section
    /// has no meaning in a program written as one assembly file with every address fixed, which is warned about.
    fn place_qualifier(&mut self) -> R<bool> {
        let t = self.peek().clone();
        if t.k != Tk::Ident {
            return Ok(false);
        }
        match t.text.as_str() {
            "__near" | "__far" => {
                self.next();
            }
            "__bank" => {
                self.next();
                self.expect("(")?;
                self.cond_expr()?;
                self.expect(")")?;
            }
            "__section" => {
                self.next();
                self.expect("(")?;
                if self.peek().k != Tk::Str {
                    let s = self.peek().span;
                    return self.err(s, "expected a string after '__section('");
                }
                self.string_literal()?;
                self.expect(")")?;
                self.diags.warn(
                    "W-SECTION",
                    t.span,
                    "'__section' is ignored: the compiler places everything itself; use '__at' for a fixed address",
                );
            }
            _ => return Ok(false),
        }
        Ok(true)
    }

    /// After `__attribute__`: `((name [(args)], ...))`. Only the XC-DSC interrupt handler is read (DS-50003589D 15.2.2):
    /// `interrupt` (or `__interrupt__`), alone or with `auto_psv` / `no_auto_psv` / `shadow` as its arguments or beside it.
    /// Returns whether the list made the function an interrupt routine. `shadow` only chooses how the handler saves W0-W3
    /// and SR (the shadow registers instead of the stack); the back end saves them, and more, on the stack, so the handler
    /// does the same and taking it changes nothing. `save`, `irq`, `altirq`, `preprologue` and every other attribute are
    /// refused rather than ignored: an ignored `save(x)` would silently change what the handler does.
    fn attribute_list(&mut self) -> R<bool> {
        let bare = |s: &str| s.strip_prefix("__").and_then(|x| x.strip_suffix("__")).unwrap_or(s).to_string();
        self.expect("(")?;
        self.expect("(")?;
        let mut isr = false;
        while !self.is(")") {
            let t = self.next();
            let name = bare(&t.text);
            match name.as_str() {
                "interrupt" => {
                    isr = true;
                    if self.eat("(") {
                        while !self.is(")") {
                            let a = self.next();
                            if !matches!(bare(&a.text).as_str(), "auto_psv" | "no_auto_psv" | "shadow") {
                                return self.unsupported(a.span, &format!("'interrupt({}...)'", a.text));
                            }
                            if !self.eat(",") {
                                break;
                            }
                        }
                        self.expect(")")?;
                    }
                }
                "auto_psv" | "no_auto_psv" | "shadow" => {}
                _ => return self.unsupported(t.span, &format!("the attribute '{}'", t.text)),
            }
            if !self.eat(",") {
                break;
            }
        }
        self.expect(")")?;
        self.expect(")")?;
        Ok(isr)
    }

    /// After `__interrupt`: `()`, or a list of `high_priority` / `low_priority`, `irq(source, ...)` and `base(address, ...)`
    /// (each also with two leading underscores). XC8 also takes `__flags` (software vectors), which is refused.
    fn interrupt_args(&mut self) -> R<(IsrPrio, Option<Box<IsrVectors>>)> {
        self.expect("(")?;
        let mut prio = IsrPrio::Unspecified;
        let mut v = IsrVectors::default();
        while !self.is(")") {
            let t = self.next();
            match t.text.as_str() {
                w @ ("high_priority" | "__high_priority" | "low_priority" | "__low_priority") => {
                    if prio != IsrPrio::Unspecified {
                        return self.unsupported(t.span, "more than one priority of '__interrupt'");
                    }
                    prio = if w.ends_with("high_priority") { IsrPrio::High } else { IsrPrio::Low };
                }
                "irq" | "__irq" => {
                    self.expect("(")?;
                    loop {
                        let at = self.peek().span;
                        if matches!(self.peek().text.as_str(), "default" | "__default") {
                            self.next();
                            v.irqs.push((None, at));
                        } else {
                            v.irqs.push((Some(self.assign_expr()?), at));
                        }
                        if !self.eat(",") {
                            break;
                        }
                    }
                    self.expect(")")?;
                }
                "base" | "__base" => {
                    self.expect("(")?;
                    loop {
                        v.bases.push(self.assign_expr()?);
                        if !self.eat(",") {
                            break;
                        }
                    }
                    self.expect(")")?;
                }
                other => return self.unsupported(t.span, &format!("'__interrupt({other}...)'")),
            }
            if !self.eat(",") {
                break;
            }
        }
        self.expect(")")?;
        let some = !v.irqs.is_empty() || !v.bases.is_empty();
        Ok((prio, some.then(|| Box::new(v))))
    }

    /// `abstract`: the name may be left out (type names, unnamed parameters).
    fn declarator(&mut self, abstract_ok: bool) -> R<Declarator> {
        self.enter()?;
        let r = self.declarator_inner(abstract_ok);
        self.depth -= 1;
        r
    }

    fn declarator_inner(&mut self, abstract_ok: bool) -> R<Declarator> {
        let mut ptrs = Vec::new();
        while self.is("*") {
            self.next();
            let mut q = Quals::default();
            loop {
                if self.attr_ahead() {
                    self.attributes()?;
                    continue;
                }
                match self.peek().text.as_str() {
                    "const" => q.is_const = true,
                    "volatile" => q.is_volatile = true,
                    "restrict" | "__restrict" => q.is_restrict = true,
                    "__rom" | "__ram" => {
                        let t = self.peek().clone();
                        if self.add_space(&mut q, &t) {
                            return Err(());
                        }
                    }
                    "__persistent" => {
                        let s = self.peek().span;
                        return self.unsupported(s, "'__persistent' after '*' (write it before the type)");
                    }
                    _ => {
                        if self.place_qualifier()? {
                            continue;
                        }
                        break;
                    }
                }
                self.next();
            }
            ptrs.push(Derive::Ptr(q));
        }
        // XC8 lets `__at(address)` come before the name as well as after it (DS-50002737L 5.4.4.1)
        let before = self.at_address()?;
        let mut d = self.direct_declarator(abstract_ok)?;
        // the pointer closest to the name is the last one written
        d.derive.extend(ptrs.into_iter().rev());
        if let Some((sp, e)) = before {
            if d.at.is_some() {
                return self.err(sp, "'__at' is written twice for one name");
            }
            d.at = Some(e);
        }
        Ok(d)
    }

    /// `__at(address)`, when it comes next: its place and the address.
    fn at_address(&mut self) -> R<Option<(Span, Box<Expr>)>> {
        if !(self.is_kw("__at") && self.peek_at(1).is("(")) {
            return Ok(None);
        }
        let sp = self.peek().span;
        self.next();
        self.next();
        let e = self.assign_expr()?;
        self.expect(")")?;
        Ok(Some((sp, Box::new(e))))
    }

    fn direct_declarator(&mut self, abstract_ok: bool) -> R<Declarator> {
        let mut d = Declarator::default();
        let t = self.peek().clone();
        if self.is("(")
            && !self.is_type_start(1)
            && !self.peek_at(1).is(")")
            && !self.peek_at(1).is("...")
        {
            self.next();
            d = self.declarator(abstract_ok)?;
            self.expect(")")?;
        } else if t.k == Tk::Ident && !is_keyword(&t.text) {
            self.next();
            d.name = Some((t.text, t.span));
            let before = std::mem::take(&mut self.pending_attrs);
            self.attributes()?;
            d.attrs = std::mem::replace(&mut self.pending_attrs, before);
        } else if !abstract_ok {
            return self.err(t.span, format!("expected a name but found '{}'", t.text));
        }
        let mut suffix = Vec::new();
        loop {
            if self.attr_ahead() {
                self.attributes()?;
                continue;
            }
            if self.eat("[") {
                let mut ap = ArrayParam::default();
                loop {
                    let sp = self.peek().span;
                    if self.is_kw("static") {
                        if ap.is_static {
                            return self.err(sp, "'static' twice inside the brackets");
                        }
                        ap.is_static = true;
                    } else if self.is_kw("const") {
                        ap.q.is_const = true;
                    } else if self.is_kw("volatile") {
                        ap.q.is_volatile = true;
                    } else if self.is_kw("restrict") {
                        ap.q.is_restrict = true;
                    } else {
                        break;
                    }
                    ap.span.get_or_insert(sp);
                    self.next();
                }
                let n = if self.is("]") {
                    if ap.is_static {
                        let sp = self.peek().span;
                        return self.err(sp, "'static' inside the brackets needs the number of elements after it");
                    }
                    None
                } else if self.is("*") && self.peek_at(1).is("]") && !ap.is_static {
                    // `int a[*]` in a prototype: a variable size left unspecified
                    self.next();
                    ap.star = true;
                    None
                } else {
                    Some(Box::new(self.assign_expr()?))
                };
                self.expect("]")?;
                suffix.push(Derive::Array(n, ap));
            } else if self.is("(") {
                self.next();
                suffix.push(self.param_list()?);
            } else {
                break;
            }
        }
        // `a[2][3]`: the first bracket is the outermost array, so it is derived last
        let mut derive = std::mem::take(&mut d.derive);
        derive.extend(suffix);
        d.derive = derive;
        while self.place_qualifier()? {}
        d.at = self.at_address()?.map(|(_, e)| e);
        while self.place_qualifier()? {}
        Ok(d)
    }

    fn param_list(&mut self) -> R<Derive> {
        if self.eat(")") {
            // `()` is `(void)` in C23 (6.7.7.4)
            return Ok(Derive::Func {
                params: vec![],
                variadic: false,
                unspecified: !self.c23,
            });
        }
        if self.is_kw("void") && self.peek_at(1).is(")") {
            self.next();
            self.next();
            return Ok(Derive::Func {
                params: vec![],
                variadic: false,
                unspecified: false,
            });
        }
        let mut params = Vec::new();
        let mut variadic = false;
        loop {
            if self.eat("...") {
                variadic = true;
                break;
            }
            let spec = self.decl_specs()?;
            if spec.constexpr {
                return self.err(spec.span, "a parameter cannot be 'constexpr'");
            }
            let decl = self.declarator(true)?;
            params.push(Param { spec, decl });
            if !self.eat(",") {
                break;
            }
        }
        self.expect(")")?;
        Ok(Derive::Func {
            params,
            variadic,
            unspecified: false,
        })
    }

    /// `[[` under C23: an attribute specifier sequence begins (6.7.13.2).
    fn attr_ahead(&self) -> bool {
        self.c23 && self.is("[") && self.peek_at(1).is("[")
    }

    /// Reads the attribute specifiers that come next, `[[ name, prefix::name, name(arguments) ]]`, and applies none but
    /// `noreturn`: any other is ignored, as 6.7.13.1 lets an implementation do. `__has_c_attribute` says which are
    /// recognised.
    fn attributes(&mut self) -> R<()> {
        while self.attr_ahead() {
            self.next();
            self.next();
            loop {
                // an empty attribute is allowed between the commas
                if self.is(",") {
                    self.next();
                    continue;
                }
                if self.is("]") {
                    break;
                }
                let name = self.next();
                if name.k != Tk::Ident {
                    return self.err(name.span, format!("expected an attribute name but found '{}'", name.text));
                }
                let mut prefixed = false;
                if self.is(":") && self.peek_at(1).is(":") {
                    self.next();
                    self.next();
                    let suffix = self.next();
                    if suffix.k != Tk::Ident {
                        return self.err(suffix.span, "expected the name after '::' in an attribute");
                    }
                    prefixed = true;
                }
                let bare = name.text.strip_prefix("__").and_then(|x| x.strip_suffix("__")).unwrap_or(&name.text).to_string();
                if !prefixed && (bare == "deprecated" || bare == "nodiscard") {
                    // an optional message: one string, which a warning repeats
                    let mut msg = String::new();
                    if self.is("(") && self.peek_at(1).k == Tk::Str {
                        self.next();
                        msg = String::from_utf8_lossy(&self.string_literal()?).into_owned();
                        if !self.is(")") {
                            let t = self.peek().clone();
                            return self.err(t.span, format!("expected ')' after the message but found '{}'", t.text));
                        }
                        self.next();
                    }
                    if bare == "deprecated" {
                        self.pending_attrs.deprecated = Some(msg);
                    } else {
                        self.pending_attrs.nodiscard = Some(msg);
                    }
                }
                if self.is("(") {
                    // balanced tokens: any, so long as the brackets pair up
                    let open = self.next().span;
                    let mut depth = 1;
                    while depth > 0 {
                        let t = self.next();
                        match t.text.as_str() {
                            _ if t.k == Tk::Eof => return self.err(open, "the arguments of an attribute are not closed"),
                            "(" | "[" | "{" => depth += 1,
                            ")" | "]" | "}" => depth -= 1,
                            _ => {}
                        }
                    }
                }
                if !prefixed && bare == "noreturn" {
                    self.pending_noreturn = true;
                }
                if !self.eat(",") {
                    break;
                }
            }
            if !(self.is("]") && self.peek_at(1).is("]")) {
                let t = self.peek().clone();
                return self.err(t.span, format!("expected ']]' to end the attribute but found '{}'", t.text));
            }
            self.next();
            self.next();
        }
        Ok(())
    }

    /// After `(`: `static` or `register` that begins the type of a compound literal (C23 6.5.3.6).
    fn cl_storage_ahead(&self) -> bool {
        self.c23 && (self.peek_at(1).is_ident("static") || self.peek_at(1).is_ident("register") || self.peek_at(1).is_ident("__cpic_constexpr"))
    }

    /// A type name that may begin with the storage class of a compound literal, which `)` and a `{` show it is.
    fn type_name_or_literal(&mut self) -> R<TypeName> {
        self.cl_storage = self.c23;
        let r = self.type_name();
        self.cl_storage = false;
        r
    }

    fn check_literal_storage(&mut self, ty: &TypeName) -> R<()> {
        if !matches!(ty.spec.storage, Storage::None | Storage::Static | Storage::Register) {
            let sp = ty.spec.span;
            return self.err(sp, "a compound literal may have the storage class static or register only");
        }
        Ok(())
    }

    /// A storage class is no part of the type of a cast, `sizeof` or `_Alignof`.
    fn no_storage(&mut self, ty: &TypeName) -> R<()> {
        if ty.spec.storage != Storage::None {
            let sp = ty.spec.span;
            return self.err(sp, "a storage class is allowed in a compound literal only");
        }
        if ty.spec.constexpr {
            let sp = ty.spec.span;
            return self.err(sp, "'constexpr' is allowed in a compound literal only");
        }
        Ok(())
    }

    fn type_name(&mut self) -> R<TypeName> {
        let spec = self.decl_specs()?;
        if spec.storage != Storage::None && !self.cl_storage {
            let sp = spec.span;
            return self.err(sp, "a storage class is not allowed in a type name");
        }
        if spec.constexpr && !self.cl_storage {
            let sp = spec.span;
            return self.err(sp, "'constexpr' is allowed in a compound literal only");
        }
        if !spec.align.is_empty() {
            let sp = spec.span;
            return self.err(sp, "_Alignas is not allowed in a type name");
        }
        if let Some(sp) = spec.persistent {
            return self.err(sp, "'__persistent' is not allowed in a type name");
        }
        if let Some(sp) = spec.eeprom {
            return self.err(sp, "'__eeprom' is not allowed in a type name: pointers to EEPROM are not supported");
        }
        let decl = self.declarator(true)?;
        if let Some((n, sp)) = decl.name {
            return self.err(sp, format!("unexpected name '{n}' in a type name"));
        }
        Ok(TypeName { spec, decl })
    }

    fn function_body(&mut self, decl: &Declarator) -> R<Vec<BlockItem>> {
        self.pending_attrs = Attrs::default();
        self.scopes.push(HashMap::new());
        if let Some(Derive::Func { params, .. }) = decl.derive.first() {
            for p in params {
                if let Some((n, _)) = &p.decl.name {
                    self.declare(n, false);
                }
            }
        }
        self.func_name = decl.name.as_ref().map(|n| n.0.clone());
        let r = self.block();
        self.func_name = None;
        self.scopes.pop();
        r
    }

    // ---- statements --------------------------------------------------------------------------

    fn block(&mut self) -> R<Vec<BlockItem>> {
        self.expect("{")?;
        let mut items = Vec::new();
        while !self.is("}") {
            if self.at_eof() {
                let sp = self.peek().span;
                return self.err(sp, "expected '}' before the end of the file");
            }
            items.push(self.block_item()?);
        }
        self.next();
        Ok(items)
    }

    fn block_item(&mut self) -> R<BlockItem> {
        self.attributes()?;
        if self.is_kw("_Static_assert") {
            return match self.static_assert_item()? {
                Item::StaticAssert(e, m, s) => Ok(BlockItem::StaticAssert(e, m, s)),
                _ => unreachable!(),
            };
        }
        if self.is_type_start(0) {
            let spec = self.decl_specs()?;
            if self.eat(";") {
                return Ok(BlockItem::Decl(Decl {
                    span: spec.span,
                    spec,
                    items: vec![],
                }));
            }
            let first = self.declarator(false)?;
            if self.is("{") && matches!(first.derive.first(), Some(Derive::Func { .. })) {
                let sp = first.name.as_ref().map_or(spec.span, |n| n.1);
                return self.err(sp, "a function cannot be defined inside another function");
            }
            return Ok(BlockItem::Decl(self.decl_rest(spec, first)?));
        }
        Ok(BlockItem::Stmt(self.statement()?))
    }

    fn statement(&mut self) -> R<Stmt> {
        self.enter()?;
        let r = self.statement_inner();
        self.depth -= 1;
        r
    }

    fn statement_inner(&mut self) -> R<Stmt> {
        // an attribute in front of a statement or label: `[[fallthrough]];`
        self.attributes()?;
        self.pending_noreturn = false;
        let t = self.peek().clone();
        let span = t.span;
        let mk = |k| Ok(Stmt { k, span });
        if t.k == Tk::Ident {
            match t.text.as_str() {
                "if" => {
                    self.next();
                    self.expect("(")?;
                    let c = self.expr()?;
                    self.expect(")")?;
                    let then = Box::new(self.statement()?);
                    let els = if self.is_kw("else") {
                        self.next();
                        if self.is_kw("if") {
                            // an `else if` ladder is one level of nesting however long it is
                            self.ladder += 1;
                            if self.ladder > 20_000 {
                                let sp = self.peek().span;
                                return self
                                    .err(sp, "this `else if` ladder is longer than 20000 rungs");
                            }
                            Some(Box::new(self.statement_inner()?))
                        } else {
                            Some(Box::new(self.statement()?))
                        }
                    } else {
                        None
                    };
                    return mk(StmtK::If(c, then, els));
                }
                "while" => {
                    self.next();
                    self.expect("(")?;
                    let c = self.expr()?;
                    self.expect(")")?;
                    let body = Box::new(self.statement()?);
                    return mk(StmtK::While(c, body));
                }
                "do" => {
                    self.next();
                    let body = Box::new(self.statement()?);
                    if !self.is_kw("while") {
                        let sp = self.peek().span;
                        return self.err(sp, "expected 'while' after the body of do");
                    }
                    self.next();
                    self.expect("(")?;
                    let c = self.expr()?;
                    self.expect(")")?;
                    self.expect(";")?;
                    return mk(StmtK::DoWhile(body, c));
                }
                "for" => {
                    self.next();
                    self.expect("(")?;
                    self.scopes.push(HashMap::new());
                    let r = self.for_rest(span);
                    self.scopes.pop();
                    return r;
                }
                "switch" => {
                    self.next();
                    self.expect("(")?;
                    let c = self.expr()?;
                    self.expect(")")?;
                    let body = Box::new(self.statement()?);
                    return mk(StmtK::Switch(c, body));
                }
                "case" => {
                    self.next();
                    let e = self.cond_expr()?;
                    if self.is("...") {
                        let sp = self.peek().span;
                        return self.unsupported(sp, "a case range");
                    }
                    self.expect(":")?;
                    let s = Box::new(self.statement()?);
                    return mk(StmtK::Case(e, s));
                }
                "default" => {
                    self.next();
                    self.expect(":")?;
                    let s = Box::new(self.statement()?);
                    return mk(StmtK::Default(s));
                }
                "goto" => {
                    self.next();
                    let (n, _) = self.ident()?;
                    self.expect(";")?;
                    return mk(StmtK::Goto(n));
                }
                "break" => {
                    self.next();
                    self.expect(";")?;
                    return mk(StmtK::Break);
                }
                "continue" => {
                    self.next();
                    self.expect(";")?;
                    return mk(StmtK::Continue);
                }
                "return" => {
                    self.next();
                    let e = if self.is(";") {
                        None
                    } else {
                        Some(self.expr()?)
                    };
                    self.expect(";")?;
                    return mk(StmtK::Return(e));
                }
                "asm" | "__asm__" | "__asm" => {
                    self.next();
                    while self.is_kw("volatile") || self.is_kw("__volatile__") {
                        self.next();
                    }
                    self.expect("(")?;
                    if self.peek().k != Tk::Str {
                        let sp = self.peek().span;
                        return self.err(sp, "expected a string literal in asm");
                    }
                    let bytes = self.string_literal()?;
                    self.expect(")")?;
                    self.expect(";")?;
                    return mk(StmtK::Asm(String::from_utf8_lossy(&bytes).into_owned()));
                }
                s if !is_keyword(s) && self.peek_at(1).is(":") => {
                    self.next();
                    self.next();
                    // a label may stand before a declaration in C23 (6.8.2): it labels a null statement
                    let before_decl = self.c23 && (self.is_type_start(0) || self.is_kw("_Static_assert"));
                    let inner = Box::new(if self.is("}") || before_decl {
                        Stmt {
                            k: StmtK::Expr(None),
                            span,
                        }
                    } else {
                        self.statement()?
                    });
                    return mk(StmtK::Label(s.to_string(), inner));
                }
                _ => {}
            }
        }
        if self.is("{") {
            self.scopes.push(HashMap::new());
            let b = self.block();
            self.scopes.pop();
            return mk(StmtK::Block(b?));
        }
        if self.eat(";") {
            return mk(StmtK::Expr(None));
        }
        let e = self.expr()?;
        self.expect(";")?;
        mk(StmtK::Expr(Some(e)))
    }

    fn for_rest(&mut self, span: Span) -> R<Stmt> {
        let init = if self.eat(";") {
            ForInit::None
        } else if self.is_type_start(0) {
            let spec = self.decl_specs()?;
            let first = self.declarator(false)?;
            ForInit::Decl(self.decl_rest(spec, first)?)
        } else {
            let e = self.expr()?;
            self.expect(";")?;
            ForInit::Expr(e)
        };
        let cond = if self.is(";") {
            None
        } else {
            Some(self.expr()?)
        };
        self.expect(";")?;
        let step = if self.is(")") {
            None
        } else {
            Some(self.expr()?)
        };
        self.expect(")")?;
        let body = Box::new(self.statement()?);
        Ok(Stmt {
            k: StmtK::For(init, cond, step, body),
            span,
        })
    }

    // ---- expressions -------------------------------------------------------------------------

    fn expr(&mut self) -> R<Expr> {
        let mut e = self.assign_expr()?;
        while self.is(",") {
            let sp = self.next().span;
            let r = self.assign_expr()?;
            e = Expr {
                k: ExprK::Comma(Box::new(e), Box::new(r)),
                span: sp,
            };
        }
        Ok(e)
    }

    fn assign_expr(&mut self) -> R<Expr> {
        self.enter()?;
        let r = self.assign_expr_inner();
        self.depth -= 1;
        r
    }

    fn assign_expr_inner(&mut self) -> R<Expr> {
        let lhs = self.cond_expr()?;
        let t = self.peek().clone();
        if t.k == Tk::Punct {
            let op = match t.text.as_str() {
                "=" => Some(None),
                "+=" => Some(Some(BinOp::Add)),
                "-=" => Some(Some(BinOp::Sub)),
                "*=" => Some(Some(BinOp::Mul)),
                "/=" => Some(Some(BinOp::Div)),
                "%=" => Some(Some(BinOp::Mod)),
                "<<=" => Some(Some(BinOp::Shl)),
                ">>=" => Some(Some(BinOp::Shr)),
                "&=" => Some(Some(BinOp::BitAnd)),
                "^=" => Some(Some(BinOp::BitXor)),
                "|=" => Some(Some(BinOp::BitOr)),
                _ => None,
            };
            if let Some(op) = op {
                self.next();
                let rhs = self.assign_expr()?;
                return Ok(Expr {
                    k: ExprK::Assign(op, Box::new(lhs), Box::new(rhs)),
                    span: t.span,
                });
            }
        }
        Ok(lhs)
    }

    fn cond_expr(&mut self) -> R<Expr> {
        let c = self.binary(0)?;
        if self.is("?") {
            let sp = self.next().span;
            let a = self.expr()?;
            self.expect(":")?;
            let b = self.cond_expr()?;
            return Ok(Expr {
                k: ExprK::Cond(Box::new(c), Box::new(a), Box::new(b)),
                span: sp,
            });
        }
        Ok(c)
    }

    fn binop(t: &Token) -> Option<(BinOp, u8)> {
        if t.k != Tk::Punct {
            return None;
        }
        Some(match t.text.as_str() {
            "||" => (BinOp::LogOr, 1),
            "&&" => (BinOp::LogAnd, 2),
            "|" => (BinOp::BitOr, 3),
            "^" => (BinOp::BitXor, 4),
            "&" => (BinOp::BitAnd, 5),
            "==" => (BinOp::Eq, 6),
            "!=" => (BinOp::Ne, 6),
            "<" => (BinOp::Lt, 7),
            ">" => (BinOp::Gt, 7),
            "<=" => (BinOp::Le, 7),
            ">=" => (BinOp::Ge, 7),
            "<<" => (BinOp::Shl, 8),
            ">>" => (BinOp::Shr, 8),
            "+" => (BinOp::Add, 9),
            "-" => (BinOp::Sub, 9),
            "*" => (BinOp::Mul, 10),
            "/" => (BinOp::Div, 10),
            "%" => (BinOp::Mod, 10),
            _ => return None,
        })
    }

    fn binary(&mut self, min: u8) -> R<Expr> {
        let mut l = self.unary()?;
        while let Some((op, p)) = Self::binop(self.peek()) {
            if p < min.max(1) {
                break;
            }
            let sp = self.next().span;
            let r = self.binary(p + 1)?;
            l = Expr {
                k: ExprK::Binary(op, Box::new(l), Box::new(r)),
                span: sp,
            };
        }
        Ok(l)
    }

    fn unary(&mut self) -> R<Expr> {
        self.enter()?;
        let r = self.unary_inner();
        self.depth -= 1;
        r
    }

    fn unary_inner(&mut self) -> R<Expr> {
        let t = self.peek().clone();
        let span = t.span;
        let un = |op, e: Expr| Expr {
            k: ExprK::Unary(op, Box::new(e)),
            span,
        };
        if t.k == Tk::Punct {
            match t.text.as_str() {
                "++" | "--" => {
                    self.next();
                    let e = Box::new(self.unary()?);
                    return Ok(Expr {
                        k: if t.text == "++" {
                            ExprK::PreInc(e)
                        } else {
                            ExprK::PreDec(e)
                        },
                        span,
                    });
                }
                "-" | "+" | "!" | "~" | "*" | "&" => {
                    self.next();
                    let e = self.cast_expr()?;
                    let op = match t.text.as_str() {
                        "-" => UnOp::Neg,
                        "+" => UnOp::Plus,
                        "!" => UnOp::Not,
                        "~" => UnOp::BitNot,
                        "*" => UnOp::Deref,
                        _ => UnOp::AddrOf,
                    };
                    return Ok(un(op, e));
                }
                "(" if self.is_type_start(1) || self.cl_storage_ahead() => return self.cast_expr(),
                _ => {}
            }
        }
        if t.is_ident("sizeof") {
            self.next();
            if self.is("(") && (self.is_type_start(1) || self.cl_storage_ahead()) {
                self.next();
                let ty = self.type_name_or_literal()?;
                self.expect(")")?;
                if self.is("{") {
                    self.check_literal_storage(&ty)?;
                    // `sizeof (int[]){1, 2}`: the operand is a compound literal
                    let lit = self.compound_literal(span, ty)?;
                    let e = self.postfix_rest(lit)?;
                    return Ok(Expr {
                        k: ExprK::SizeofExpr(Box::new(e)),
                        span,
                    });
                }
                self.no_storage(&ty)?;
                return Ok(Expr {
                    k: ExprK::SizeofType(Box::new(ty)),
                    span,
                });
            }
            let e = self.unary()?;
            return Ok(Expr {
                k: ExprK::SizeofExpr(Box::new(e)),
                span,
            });
        }
        if t.is_ident("_Alignof") {
            self.next();
            self.expect("(")?;
            let ty = self.type_name()?;
            self.expect(")")?;
            return Ok(Expr {
                k: ExprK::AlignofType(Box::new(ty)),
                span,
            });
        }
        self.postfix()
    }

    fn cast_expr(&mut self) -> R<Expr> {
        if self.is("(") && (self.is_type_start(1) || self.cl_storage_ahead()) {
            let span = self.next().span;
            let ty = self.type_name_or_literal()?;
            self.expect(")")?;
            if self.is("{") {
                self.check_literal_storage(&ty)?;
                let lit = self.compound_literal(span, ty)?;
                return self.postfix_rest(lit);
            }
            self.no_storage(&ty)?;
            let e = self.cast_expr()?;
            return Ok(Expr {
                k: ExprK::Cast(Box::new(ty), Box::new(e)),
                span,
            });
        }
        self.unary()
    }

    /// After `( type-name )` with a `{` next: the initialiser list of a compound literal.
    fn compound_literal(&mut self, span: Span, ty: TypeName) -> R<Expr> {
        let init = self.initializer()?;
        Ok(Expr {
            k: ExprK::CompoundLit(Box::new(ty), Box::new(init)),
            span,
        })
    }

    fn postfix(&mut self) -> R<Expr> {
        let e = self.primary()?;
        self.postfix_rest(e)
    }

    /// The suffixes (`[]`, `()`, `.`, `->`, `++`, `--`) that follow a primary expression or a compound literal.
    fn postfix_rest(&mut self, mut e: Expr) -> R<Expr> {
        loop {
            let t = self.peek().clone();
            let span = t.span;
            if t.is("[") {
                self.next();
                let i = self.expr()?;
                self.expect("]")?;
                e = Expr {
                    k: ExprK::Index(Box::new(e), Box::new(i)),
                    span,
                };
            } else if t.is("(") {
                self.next();
                let mut args = Vec::new();
                if !self.is(")") {
                    loop {
                        args.push(self.assign_expr()?);
                        if !self.eat(",") {
                            break;
                        }
                    }
                }
                self.expect(")")?;
                e = Expr {
                    k: ExprK::Call(Box::new(e), args),
                    span,
                };
            } else if t.is(".") || t.is("->") {
                self.next();
                let (n, _) = self.ident()?;
                e = Expr {
                    k: ExprK::Member(Box::new(e), n, t.text == "->"),
                    span,
                };
            } else if t.is("++") {
                self.next();
                e = Expr {
                    k: ExprK::PostInc(Box::new(e)),
                    span,
                };
            } else if t.is("--") {
                self.next();
                e = Expr {
                    k: ExprK::PostDec(Box::new(e)),
                    span,
                };
            } else {
                return Ok(e);
            }
        }
    }

    /// One or more adjacent string literals as the bytes they spell (without the terminating zero). A wide literal is not
    /// accepted where the text is for the compiler (`asm`, `_Static_assert`).
    fn string_literal(&mut self) -> R<Vec<u8>> {
        let span = self.peek().span;
        match self.string_literal_any()? {
            StrLit::Narrow(b) | StrLit::Utf8(b) => Ok(b),
            StrLit::Wide(..) => self.err(span, "a wide string literal is not allowed here"),
        }
    }

    /// One or more adjacent string literals (C11 6.4.5p5): all narrow (or `u8`), or with one wide prefix, which a narrow
    /// one next to it takes. Different wide prefixes cannot be joined.
    fn string_literal_any(&mut self) -> R<StrLit> {
        let mut parts: Vec<(Token, Option<WKind>, bool)> = Vec::new();
        while self.peek().k == Tk::Str {
            let t = self.next();
            let prefix = prefix_of(&t.text).to_string();
            parts.push((t, wide_kind(&prefix), prefix == "u8"));
        }
        let kinds: Vec<WKind> = {
            let mut k: Vec<WKind> = parts.iter().filter_map(|p| p.1).collect();
            k.dedup();
            k
        };
        let wide = kinds.first().copied();
        if kinds.len() > 1 {
            let sp = parts[0].0.span;
            return self.err(sp, "string literals with different prefixes cannot be joined");
        }
        if wide.is_some() && parts.iter().any(|p| p.2) {
            let sp = parts[0].0.span;
            return self.err(sp, "a 'u8' string literal cannot be joined to a wide one");
        }
        match wide {
            None => {
                let mut out = Vec::new();
                for (t, _, _) in &parts {
                    out.extend(unescape(body_of(&t.text), t.span, self.diags));
                }
                Ok(if self.c23 && parts.iter().any(|p| p.2) { StrLit::Utf8(out) } else { StrLit::Narrow(out) })
            }
            Some(k) => {
                let mut out = Vec::new();
                for (t, _, _) in &parts {
                    out.extend(unescape_wide(body_of(&t.text), k, t.span, self.diags));
                }
                Ok(StrLit::Wide(out, k))
            }
        }
    }

    /// `_Generic ( assignment-expression , association {, association} )` (C11 6.5.1.1).
    fn generic_selection(&mut self) -> R<Expr> {
        let span = self.next().span;
        self.expect("(")?;
        let ctl = self.assign_expr()?;
        let mut assocs = Vec::new();
        while self.eat(",") {
            let aspan = self.peek().span;
            let ty = if self.is_kw("default") {
                self.next();
                None
            } else {
                Some(self.type_name()?)
            };
            self.expect(":")?;
            let expr = self.assign_expr()?;
            assocs.push(GenericAssoc {
                ty,
                expr,
                span: aspan,
            });
        }
        self.expect(")")?;
        if assocs.is_empty() {
            return self.err(span, "_Generic needs at least one association");
        }
        Ok(Expr {
            k: ExprK::Generic(Box::new(ctl), assocs),
            span,
        })
    }

    fn primary(&mut self) -> R<Expr> {
        let t = self.peek().clone();
        let span = t.span;
        match t.k {
            Tk::Num => {
                self.next();
                // `5wb` and `5uwb` (C23 6.4.4.1): a `_BitInt` just wide enough for the value, and its sign bit if signed
                let low = t.text.to_ascii_lowercase();
                if low.ends_with("wb") && !low.starts_with("0x") || low.starts_with("0x") && low.ends_with("wb") {
                    if !self.c23 {
                        return self.err(span, "the suffix 'wb' is C23 (-std=c23)");
                    }
                    let body = &t.text[..t.text.len() - 2];
                    let (body, unsigned) = match body.strip_suffix(['u', 'U']) {
                        Some(b) => (b, true),
                        None => (body, false),
                    };
                    return match parse_number(body) {
                        Ok(Number::Int(i)) if !i.unsigned && i.longs == 0 => {
                            let bits = (64 - i.value.leading_zeros()) as u8;
                            let n = if unsigned { bits.max(1) } else { (bits + 1).max(2) };
                            if n > BITINT_MAX {
                                return self.err(span, format!("'{}' needs {n} bits, and the widest _BitInt here has {BITINT_MAX}", t.text));
                            }
                            Ok(Expr { k: ExprK::BitIntLit(i.value, n, !unsigned), span })
                        }
                        _ => self.err(span, format!("invalid bit-precise integer constant '{}'", t.text)),
                    };
                }
                match parse_number(&t.text) {
                    Ok(Number::Int(i)) => Ok(Expr {
                        k: ExprK::Int(i.value, i.unsigned, i.longs, i.decimal),
                        span,
                    }),
                    Ok(Number::Float(v, kind)) => Ok(Expr {
                        k: ExprK::Float(v, kind),
                        span,
                    }),
                    Err(m) => self.err(span, m),
                }
            }
            Tk::Char => {
                self.next();
                let u8_prefix = prefix_of(&t.text) == "u8";
                if u8_prefix && !self.c23 {
                    return self.err(span, "a character constant with the prefix 'u8' is C23 (-std=c23)");
                }
                let v = char_value(&t.text, span, self.diags);
                let k = match wide_kind(prefix_of(&t.text)) {
                    Some(w) => ExprK::WChar(v, w),
                    None if u8_prefix => ExprK::Char8(v),
                    None => ExprK::Char(v),
                };
                Ok(Expr { k, span })
            }
            Tk::Str => Ok(Expr {
                k: match self.string_literal_any()? {
                    StrLit::Narrow(b) => ExprK::Str(b),
                    StrLit::Utf8(b) => ExprK::Str8(b),
                    StrLit::Wide(u, k) => ExprK::WStr(u, k),
                },
                span,
            }),
            Tk::Ident => {
                if t.text == "_Generic" {
                    return self.generic_selection();
                }
                if t.text == "__cpic_nullptr" {
                    self.next();
                    return Ok(Expr { k: ExprK::Nullptr, span });
                }
                if is_keyword(&t.text) {
                    return self.err(
                        span,
                        format!("expected an expression but found '{}'", t.text),
                    );
                }
                self.next();
                // `__func__` is a `char` array holding the name of the function (C99 6.4.2.2)
                let k = match &self.func_name {
                    Some(name) if t.text == "__func__" => ExprK::FuncName(name.clone().into_bytes()),
                    _ => ExprK::Ident(t.text),
                };
                Ok(Expr { k, span })
            }
            Tk::Punct if t.is("(") => {
                self.next();
                let e = self.expr()?;
                self.expect(")")?;
                Ok(e)
            }
            Tk::Eof => self.err(
                span,
                "expected an expression but reached the end of the file",
            ),
            _ => self.err(
                span,
                format!("expected an expression but found '{}'", t.text),
            ),
        }
    }
}

pub fn is_keyword(s: &str) -> bool {
    matches!(
        s,
        "auto"
            | "break"
            | "case"
            | "char"
            | "const"
            | "continue"
            | "default"
            | "do"
            | "double"
            | "else"
            | "enum"
            | "extern"
            | "float"
            | "for"
            | "goto"
            | "if"
            | "inline"
            | "int"
            | "long"
            | "register"
            | "restrict"
            | "return"
            | "short"
            | "signed"
            | "sizeof"
            | "static"
            | "struct"
            | "switch"
            | "typedef"
            | "union"
            | "unsigned"
            | "void"
            | "volatile"
            | "while"
            | "_Alignas"
            | "_Alignof"
            | "_Atomic"
            | "_Bool"
            | "_Complex"
            | "__cpic_nullptr"
            | "__cpic_nullptr_t"
            | "_Generic"
            | "_Imaginary"
            | "_Noreturn"
            | "_Static_assert"
            | "_Thread_local"
            | "__bit"
            | "__eeprom"
            | "__int24"
            | "__uint24"
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pp::Pp;
    use std::path::PathBuf;

    fn parse_src(src: &str) -> (Option<Vec<Item>>, Diagnostics) {
        let mut pp = Pp::new(Std::C11, vec![], &[]);
        let toks = pp.run_text("t.c", src, PathBuf::new());
        let mut d = pp.diags;
        let r = parse(toks, Std::C11, &mut d);
        (r, d)
    }
    pub(super) fn ok(src: &str) -> Vec<Item> {
        let (r, d) = parse_src(src);
        assert!(
            !d.has_errors(),
            "{:?}",
            d.items.iter().map(|x| x.msg.clone()).collect::<Vec<_>>()
        );
        r.unwrap()
    }

    #[test]
    fn declarations() {
        let items = ok("int a, b = 2; static unsigned long c; const volatile char d;");
        assert_eq!(items.len(), 3);
        let Item::Decl(d) = &items[0] else { panic!() };
        assert_eq!(d.items.len(), 2);
        assert!(d.items[1].init.is_some());
        let Item::Decl(d) = &items[1] else { panic!() };
        assert!(matches!(d.spec.base, BaseTy::Long(false)) && d.spec.storage == Storage::Static);
    }

    #[test]
    fn declarator_order() {
        let items = ok("int *a[3]; int (*f)(int); int m[2][3];");
        let get = |i: usize| match &items[i] {
            Item::Decl(d) => d.items[0].decl.derive.clone(),
            _ => panic!(),
        };
        // a: array of 3, of pointers
        assert!(matches!(
            get(0).as_slice(),
            [Derive::Array(..), Derive::Ptr(_)]
        ));
        // f: pointer to function
        assert!(matches!(
            get(1).as_slice(),
            [Derive::Ptr(_), Derive::Func { .. }]
        ));
        // m[2][3]: array 2 of array 3
        assert!(matches!(
            get(2).as_slice(),
            [Derive::Array(Some(_), _), Derive::Array(Some(_), _)]
        ));
    }

    #[test]
    fn function_definition_and_statements() {
        let items = ok(
            "int f(int a, unsigned char b) { int x = a; if (x) return 1; else { x++; } for (int i = 0; i < 3; i++) x += i; while (x) x--; do x++; while (x < 4); switch (x) { case 1: break; default: ; } L: goto L; }",
        );
        let Item::Func(f) = &items[0] else { panic!() };
        assert_eq!(f.body.len(), 7);
    }

    #[test]
    fn typedefs_change_how_names_parse() {
        let items = ok("typedef unsigned char u8; u8 x; void f(void) { u8 y; y = 1; }");
        assert_eq!(items.len(), 3);
        // a variable hides the typedef name
        let items = ok("typedef int T; void f(void) { int T; T = 1; }");
        assert_eq!(items.len(), 2);
    }

    #[test]
    fn expressions_bind_correctly() {
        let items = ok("int x = 1 + 2 * 3 - 4 / 2 << 1 == 3 && 0 || 1 ? 2 : 3;");
        let Item::Decl(d) = &items[0] else { panic!() };
        assert!(matches!(
            d.items[0].init,
            Some(Init::Expr(Expr {
                k: ExprK::Cond(..),
                ..
            }))
        ));
        let items = ok("int y = sizeof(int) + sizeof y + (char)3 + -x++;");
        assert_eq!(items.len(), 1);
    }

    #[test]
    fn initialiser_lists() {
        ok("int a[4] = { 1, 2, [3] = 9, };");
    }

    #[test]
    fn static_assert_and_empty_declaration() {
        let items = ok("_Static_assert(1, \"ok\");;");
        assert!(matches!(items[0], Item::StaticAssert(..)));
    }

    #[test]
    fn syntax_errors() {
        for bad in [
            "int",
            "int x = ;",
            "int f( { }",
            "x y;",
            "int a[;",
            "void f(void) { if }",
            "int x = 1 +;",
            "void f(void) { int }",
        ] {
            let (r, d) = parse_src(bad);
            assert!(r.is_none() && d.has_errors(), "{bad}");
        }
    }

    #[test]
    fn unsupported_constructs_are_named() {
        {
            let (src, ms) = ("_Thread_local int x;", "_Thread_local");
            let (_, d) = parse_src(src);
            assert!(d.has_code("E-UNSUPPORTED"), "{src}");
            assert!(d.items[0].msg.contains(ms), "{src}: {}", d.items[0].msg);
        }
    }

    #[test]
    fn adjacent_strings_join() {
        let items = ok("int f(void) { asm(\"movlw 1\\n\" \"nop\"); }");
        let Item::Func(f) = &items[0] else { panic!() };
        assert!(
            matches!(&f.body[0], BlockItem::Stmt(Stmt { k: StmtK::Asm(s), .. }) if s == "movlw 1\nnop")
        );
    }
}

#[cfg(test)]
mod tests_m6b {
    use super::*;
    use super::tests::ok as items;

    fn init_of(src: &str) -> ExprK {
        let Item::Decl(d) = &items(src)[0] else { panic!() };
        let Some(Init::Expr(e)) = &d.items[0].init else { panic!() };
        e.k.clone()
    }

    #[test]
    fn generic_selection_and_compound_literal_parse() {
        let ExprK::Generic(c, a) = init_of("int x = _Generic(1, int: 2, char *: 3, default: 4);") else {
            panic!()
        };
        assert!(matches!(c.k, ExprK::Int(..)));
        assert_eq!(a.len(), 3);
        assert!(a[0].ty.is_some() && a[1].ty.is_some() && a[2].ty.is_none());
        // a compound literal takes the postfix operators, and is not a cast
        assert!(matches!(init_of("int x = (int[]){1, 2}[1];"), ExprK::Index(..)));
        assert!(matches!(init_of("int x = (struct S { int a; }){1}.a;"), ExprK::Member(..)));
        assert!(matches!(init_of("int *x = &(int){1};"), ExprK::Unary(UnOp::AddrOf, _)));
        assert!(matches!(init_of("int x = sizeof (int[]){1, 2};"), ExprK::SizeofExpr(_)));
        assert!(matches!(init_of("int x = sizeof (int);"), ExprK::SizeofType(_)));
        assert!(matches!(init_of("int x = (int)3;"), ExprK::Cast(..)));
    }

    #[test]
    fn wide_literals_parse() {
        assert!(matches!(init_of("int x = L'a';"), ExprK::WChar(97, WKind::Wide)));
        assert!(matches!(init_of("int x = u'\\xFFFF';"), ExprK::WChar(65535, WKind::U16)));
        let ExprK::WStr(u, WKind::U16) = init_of("int x = u\"a\\U0001F600\";") else { panic!() };
        assert_eq!(u, vec![0x61, 0xD83D, 0xDE00]);
        let ExprK::WStr(u, WKind::Wide) = init_of("int x = \"a\" L\"b\" \"\\u00e9\";") else { panic!() };
        assert_eq!(u, vec![0x61, 0x62, 0xE9]);
        assert!(matches!(init_of("int x = u8\"\\u00e9\";"), ExprK::Str(b) if b == vec![0xC3, 0xA9]));
    }

    #[test]
    fn alignas_parses_in_specifiers() {
        let Item::Decl(d) = &items("_Alignas(8) static _Alignas(int) char c;")[0] else { panic!() };
        assert_eq!(d.spec.align.len(), 2);
        assert!(matches!(d.spec.align[0], AlignAs::Expr(..)));
        assert!(matches!(d.spec.align[1], AlignAs::Type(..)));
    }
}
