//! Tokens and the lexer (translation phases 1-3 of C99 5.1.1.2: line splicing, comments, tokens).

use crate::ctype::Kind;
use crate::ast::WKind;
use backend::diag::{Diagnostics, Span};
use std::collections::HashSet;
use std::rc::Rc;

/// The macros a token may not be expanded by again (the "hide set" of the usual expansion algorithm).
pub type Hide = Rc<HashSet<String>>;

#[derive(Clone, Debug, PartialEq)]
pub enum Tk {
    Ident,
    /// A preprocessing number: converted to a value only where the parser needs one.
    Num,
    /// A character constant; the text is the spelling, the value is decoded by the parser.
    Char,
    /// A string literal; the text is the spelling.
    Str,
    Punct,
    /// An unexpected character (reported when it reaches the parser).
    Other,
    Eof,
}

#[derive(Clone, Debug)]
pub struct Token {
    pub k: Tk,
    /// The source spelling.
    pub text: String,
    pub span: Span,
    /// White space came before the token.
    pub ws: bool,
    /// First token of its line (so a `#` here starts a directive).
    pub bol: bool,
    /// For the last token of a logical line, the line of the file its newline is on (past any comment or backslash that
    /// carried the line on); 0 otherwise.
    pub eol: u32,
    /// A punctuator written as a digraph: `text` is the usual spelling, but `#` gives back the one written.
    pub digraph: bool,
    pub hide: Hide,
}

impl Token {
    pub fn new(k: Tk, text: impl Into<String>, span: Span) -> Token {
        Token {
            k,
            text: text.into(),
            span,
            ws: false,
            bol: false,
            eol: 0,
            digraph: false,
            hide: Rc::default(),
        }
    }
    /// The token as it was written.
    pub fn spelling(&self) -> &str {
        match self.text.as_str() {
            "[" if self.digraph => "<:",
            "]" if self.digraph => ":>",
            "{" if self.digraph => "<%",
            "}" if self.digraph => "%>",
            "#" if self.digraph => "%:",
            "##" if self.digraph => "%:%:",
            t => t,
        }
    }
    pub fn is(&self, p: &str) -> bool {
        self.k == Tk::Punct && self.text == p
    }
    pub fn is_ident(&self, s: &str) -> bool {
        self.k == Tk::Ident && self.text == s
    }
}

const PUNCTS: &[&str] = &[
    "%:%:", "...", "<<=", ">>=", "->", "++", "--", "<<", ">>", "<=", ">=", "==", "!=", "&&", "||",
    "*=", "/=", "%=", "+=", "-=", "&=", "^=", "|=", "##", "<:", ":>", "<%", "%>", "%:", "[", "]",
    "(", ")", "{", "}", ".", "&", "*", "+", "-", "~", "!", "/", "%", "<", ">", "^", "|", "?", ":",
    ";", "=", ",", "#",
];

/// The canonical spelling of a digraph (C99 6.4.6p3); other punctuators are their own.
pub fn canonical(p: &str) -> &str {
    match p {
        "<:" => "[",
        ":>" => "]",
        "<%" => "{",
        "%>" => "}",
        "%:" => "#",
        "%:%:" => "##",
        _ => p,
    }
}

#[derive(Default)]
struct Trigraphs {
    at: HashSet<usize>,
    splices: Vec<(u32, u32)>,
}

/// The character a trigraph `??c` stands for (C99 5.2.1.1).
fn trigraph(c: char) -> Option<char> {
    Some(match c {
        '=' => '#',
        '(' => '[',
        '/' => '\\',
        ')' => ']',
        '\'' => '^',
        '<' => '{',
        '!' => '|',
        '>' => '}',
        '-' => '~',
        _ => return None,
    })
}

/// Source text after phases 1 and 2: trigraphs replaced and backslash-newline removed, each character with the position it
/// had in the file. A byte order mark at the start is dropped.
/// `changed` is given the places where a trigraph alters what the source seems to say: in a literal (by the index of the
/// character in the result), or as a backslash that takes the next line along.
fn splice(src: &str, changed: &mut Trigraphs) -> Vec<(char, u32, u32)> {
    let mut out = Vec::with_capacity(src.len());
    let (mut line, mut col) = (1u32, 1u32);
    let chars: Vec<char> = src.chars().collect();
    let mut i = usize::from(chars.first() == Some(&'\u{feff}'));
    while i < chars.len() {
        let (mut c, mut len) = (chars[i], 1);
        if c == '?'
            && chars.get(i + 1) == Some(&'?')
            && let Some(t) = chars.get(i + 2).copied().and_then(trigraph)
        {
            (c, len) = (t, 3);
        }
        if c == '\\' {
            // a backslash, optional spaces are not allowed by the standard but are common after a stray edit: only the exact form splices
            let mut j = i + len;
            if chars.get(j) == Some(&'\r') {
                j += 1;
            }
            if chars.get(j) == Some(&'\n') {
                if len == 3 {
                    changed.splices.push((line, col));
                }
                i = j + 1;
                line += 1;
                col = 1;
                continue;
            }
        }
        if c == '\r' && chars.get(i + 1) == Some(&'\n') {
            i += 1;
            continue;
        }
        if len == 3 {
            changed.at.insert(out.len());
        }
        out.push((c, line, col));
        if c == '\n' {
            line += 1;
            col = 1;
        } else {
            col += len as u32;
        }
        i += len;
    }
    out
}

pub(crate) fn is_id_start(c: char) -> bool {
    c.is_ascii_alphabetic() || c == '_' || c == '$'
}
pub(crate) fn is_id(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_' || c == '$'
}

/// A character beyond ASCII that may be in an identifier (C23 6.4.3): `XID_Start` first, `XID_Continue` after.
fn xid(c: char, first: bool) -> bool {
    !c.is_ascii() && if first { unicode_ident::is_xid_start(c) } else { unicode_ident::is_xid_continue(c) }
}

/// The character a universal character name `\uXXXX` or `\UXXXXXXXX` at `cs[i]` names, and the characters it takes.
fn ucn_at(cs: &[(char, u32, u32)], i: usize) -> Option<(char, usize)> {
    if cs.get(i)?.0 != '\\' {
        return None;
    }
    let digits = match cs.get(i + 1)?.0 {
        'u' => 4,
        'U' => 8,
        _ => return None,
    };
    let hex: String = cs.get(i + 2..i + 2 + digits)?.iter().map(|x| x.0).collect();
    if hex.len() != digits || !hex.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    Some((char::from_u32(u32::from_str_radix(&hex, 16).ok()?)?, 2 + digits))
}

/// The identifier character at `cs[i]`, as the character and the characters it takes: ASCII, a UTF-8 letter or a universal
/// character name. The two spellings of one character are one identifier.
fn id_char(cs: &[(char, u32, u32)], i: usize, first: bool) -> Option<(char, usize)> {
    let c = cs.get(i)?.0;
    if if first { is_id_start(c) } else { is_id(c) } || xid(c, first) {
        return Some((c, 1));
    }
    ucn_at(cs, i).filter(|(u, _)| xid(*u, first))
}

/// An identifier's text for the rest of the compiler, which names things in ASCII: a character beyond ASCII is written
/// `__uXXXX_` (`__UXXXXXXXX_` above U+FFFF). Diagnostics, `__func__` and the map file show that spelling.
fn push_id_char(word: &mut String, c: char) {
    use std::fmt::Write;
    match c as u32 {
        _ if c.is_ascii() => word.push(c),
        v if v <= 0xFFFF => write!(word, "__u{v:04X}_").unwrap(),
        v => write!(word, "__U{v:08X}_").unwrap(),
    }
}

/// Splits `src` into tokens. Newlines are not tokens; `bol` marks the first token of each line.
pub fn lex(src: &str, file: u32, diags: &mut Diagnostics) -> Vec<Token> {
    let mut trigraphs = Trigraphs::default();
    let cs = splice(src, &mut trigraphs);
    for &(line, col) in &trigraphs.splices {
        diags.warn("W-TRIGRAPH", Span { file, line, col }, "the trigraph '??/' is a backslash: the next line is joined to this one");
    }
    let mut out: Vec<Token> = Vec::new();
    let mut i = 0;
    let mut ws = false;
    let mut bol = true;
    let at = |i: usize| cs.get(i).map(|c| c.0);
    while i < cs.len() {
        let (c, line, col) = cs[i];
        let span = Span { file, line, col };
        if c == '\n' {
            if !bol && let Some(t) = out.last_mut() {
                t.eol = line;
            }
            bol = true;
            ws = true;
            i += 1;
            continue;
        }
        if c.is_whitespace() {
            ws = true;
            i += 1;
            continue;
        }
        if c == '/' && at(i + 1) == Some('/') {
            while i < cs.len() && cs[i].0 != '\n' {
                i += 1;
            }
            ws = true;
            continue;
        }
        if c == '/' && at(i + 1) == Some('*') {
            i += 2;
            loop {
                if i + 1 >= cs.len() {
                    diags.error("E-LEX", span, "unterminated /* comment");
                    i = cs.len();
                    break;
                }
                if cs[i].0 == '*' && cs[i + 1].0 == '/' {
                    i += 2;
                    break;
                }
                i += 1;
            }
            ws = true;
            continue;
        }
        let start = i;
        let k;
        let mut ident_text: Option<String> = None;
        if id_char(&cs, i, true).is_some() {
            // string and character prefixes are lexed as part of the literal
            let mut word = String::new();
            let mut first = true;
            while let Some((ch, n)) = id_char(&cs, i, first) {
                push_id_char(&mut word, ch);
                i += n;
                first = false;
            }
            ident_text = Some(word.clone());
            let quoted = if matches!(at(i), Some('"') | Some('\''))
                && matches!(word.as_str(), "L" | "u" | "U" | "u8")
            {
                scan_quoted(&cs, i, cs[i].0)
            } else {
                None
            };
            match quoted {
                Some(end) => {
                    k = if cs[i].0 == '"' { Tk::Str } else { Tk::Char };
                    i = end;
                }
                None => k = Tk::Ident,
            }
        } else if c.is_ascii_digit() || (c == '.' && at(i + 1).is_some_and(|d| d.is_ascii_digit()))
        {
            i += 1;
            while i < cs.len() {
                let d = cs[i].0;
                // a digit separator (C23 6.4.4.1): `'` between two digits, kept in the spelling
                let separator = d == '\''
                    && cs[i - 1].0.is_ascii_hexdigit()
                    && at(i + 1).is_some_and(|n| n.is_ascii_hexdigit());
                if (matches!(d, '+' | '-') && matches!(cs[i - 1].0, 'e' | 'E' | 'p' | 'P'))
                    || is_id(d)
                    || d == '.'
                    || separator
                {
                    i += 1;
                } else {
                    break;
                }
            }
            k = Tk::Num;
        } else if c == '"' || c == '\'' {
            match scan_quoted(&cs, i, c) {
                Some(end) => {
                    i = end;
                    k = if c == '"' { Tk::Str } else { Tk::Char };
                }
                None => {
                    i += 1;
                    k = Tk::Other;
                }
            }
        } else {
            let rest: String = cs[i..(i + 4).min(cs.len())].iter().map(|x| x.0).collect();
            match PUNCTS.iter().find(|p| rest.starts_with(**p)) {
                Some(p) => {
                    i += p.chars().count();
                    k = Tk::Punct;
                }
                None => {
                    i += 1;
                    k = Tk::Other;
                }
            }
        }
        if matches!(k, Tk::Str | Tk::Char) && !trigraphs.at.is_empty() && (start..i).any(|j| trigraphs.at.contains(&j)) {
            diags.warn("W-TRIGRAPH", span, "a trigraph is replaced in this literal (write '?\\?' to keep the two question marks)");
        }
        let mut raw: String = cs[start..i].iter().map(|x| x.0).collect();
        if k == Tk::Ident {
            raw = ident_text.take().unwrap_or(raw);
        }
        let digraph = k == Tk::Punct && canonical(&raw) != raw;
        let text = if k == Tk::Punct {
            canonical(&raw).to_string()
        } else {
            raw
        };
        out.push(Token {
            k,
            text,
            span,
            ws,
            bol,
            eol: 0,
            digraph,
            hide: Rc::default(),
        });
        ws = false;
        bol = false;
    }
    out
}

/// The index just past the closing quote of the literal that starts at `i` (a quote character), or `None` when the line
/// ends first. An unmatched quote is then a stray character (a token of its own); it is an error only if the preprocessor
/// hands it on, so an apostrophe in a skipped group or in `#error` text is harmless.
fn scan_quoted(cs: &[(char, u32, u32)], mut i: usize, q: char) -> Option<usize> {
    i += 1;
    while i < cs.len() {
        match cs[i].0 {
            '\\' => i += 2,
            c if c == q => return Some(i + 1),
            '\n' => return None,
            _ => i += 1,
        }
    }
    None
}

/// How the units of a literal are formed: bytes (UTF-8) for a narrow literal, UTF-16 units for `u`, code points for `L` and `U`.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Units {
    Byte,
    U16,
    U32,
}

/// Decodes a literal body (without the quotes) into its units, resolving the escapes. A source character is one code point,
/// stored as the UTF-8 bytes of a narrow literal or as one (or, past U+FFFF in a `u` literal, two) units; an escape such as
/// `\x41` or `\101` is a unit as it stands, and a universal character name `\u00e9` is a source character (C99 6.4.3).
fn decode(body: &str, units: Units, span: Span, diags: &mut Diagnostics) -> Vec<u32> {
    let max: u64 = match units {
        Units::Byte => 0xFF,
        Units::U16 => 0xFFFF,
        Units::U32 => 0xFFFF_FFFF,
    };
    let push_char = |out: &mut Vec<u32>, c: char| match units {
        Units::Byte => {
            let mut buf = [0u8; 4];
            out.extend(c.encode_utf8(&mut buf).bytes().map(u32::from));
        }
        Units::U16 => {
            let mut buf = [0u16; 2];
            out.extend(c.encode_utf16(&mut buf).iter().map(|u| u32::from(*u)));
        }
        Units::U32 => out.push(c as u32),
    };
    let b: Vec<char> = body.chars().collect();
    let mut out: Vec<u32> = Vec::new();
    let mut i = 0;
    while i < b.len() {
        if b[i] != '\\' {
            push_char(&mut out, b[i]);
            i += 1;
            continue;
        }
        i += 1;
        let Some(&e) = b.get(i) else { break };
        i += 1;
        let simple = match e {
            'n' => Some(10),
            't' => Some(9),
            'r' => Some(13),
            'a' => Some(7),
            'b' => Some(8),
            'f' => Some(12),
            'v' => Some(11),
            '\\' => Some(u32::from(b'\\')),
            '\'' => Some(u32::from(b'\'')),
            '"' => Some(u32::from(b'"')),
            '?' => Some(u32::from(b'?')),
            _ => None,
        };
        if let Some(v) = simple {
            out.push(v);
        } else if e == 'x' {
            let mut v = 0u64;
            let mut n = 0;
            while let Some(d) = b.get(i).and_then(|c| c.to_digit(16)) {
                v = v.saturating_mul(16).saturating_add(u64::from(d));
                i += 1;
                n += 1;
            }
            if n == 0 {
                diags.error("E-LEX", span, "\\x used with no following hex digits");
            }
            if v > max {
                diags.error("E-LEX", span, "hex escape sequence out of range");
            }
            out.push(v as u32);
        } else if let Some(d) = e.to_digit(8) {
            let mut v = d;
            let mut n = 1;
            while n < 3 {
                match b.get(i).and_then(|c| c.to_digit(8)) {
                    Some(d) => {
                        v = v * 8 + d;
                        i += 1;
                        n += 1;
                    }
                    None => break,
                }
            }
            if u64::from(v) > max {
                diags.error("E-LEX", span, "octal escape sequence out of range");
            }
            out.push(v);
        } else if e == 'u' || e == 'U' {
            let want = if e == 'u' { 4 } else { 8 };
            let mut v = 0u32;
            let mut n = 0;
            while n < want {
                match b.get(i).and_then(|c| c.to_digit(16)) {
                    Some(d) => {
                        v = v.wrapping_mul(16).wrapping_add(d);
                        i += 1;
                        n += 1;
                    }
                    None => break,
                }
            }
            if n < want {
                diags.error(
                    "E-LEX",
                    span,
                    format!("\\{e} needs {want} hexadecimal digits"),
                );
            } else if let Some(c) = char::from_u32(v) {
                push_char(&mut out, c);
            } else {
                diags.error(
                    "E-LEX",
                    span,
                    format!("\\{e}{v:0want$X} is not a Unicode character", want = want),
                );
            }
        } else {
            diags.error("E-LEX", span, format!("unknown escape sequence '\\{e}'"));
        }
    }
    out
}

/// Decodes the escapes of a literal body (without the quotes) into bytes.
pub fn unescape(body: &str, span: Span, diags: &mut Diagnostics) -> Vec<u8> {
    decode(body, Units::Byte, span, diags)
        .into_iter()
        .map(|u| u as u8)
        .collect()
}

/// The units of a wide (`L`), UTF-16 (`u`) or UTF-32 (`U`) literal body.
pub fn unescape_wide(body: &str, kind: WKind, span: Span, diags: &mut Diagnostics) -> Vec<u32> {
    let units = match kind {
        WKind::Wide | WKind::U32 => Units::U32,
        WKind::U16 => Units::U16,
    };
    decode(body, units, span, diags)
}

/// The prefix of a literal spelling (`L`, `u`, `U`, `u8` or nothing).
pub fn prefix_of(text: &str) -> &str {
    &text[..text.find(['"', '\'']).unwrap_or(0)]
}

/// The kind of wide literal a prefix names; `None` for a narrow one (no prefix, or `u8`).
pub fn wide_kind(prefix: &str) -> Option<WKind> {
    match prefix {
        "L" => Some(WKind::Wide),
        "u" => Some(WKind::U16),
        "U" => Some(WKind::U32),
        _ => None,
    }
}

/// The body of a quoted spelling: `"abc"` -> `abc`, `u8"abc"` -> `abc`.
pub fn body_of(text: &str) -> &str {
    let start = text.find(['"', '\'']).map_or(0, |p| p + 1);
    let end = text.len().saturating_sub(1);
    if start <= end { &text[start..end] } else { "" }
}

/// The value of a character constant: one character is its code; several are combined as GCC does (implementation-defined, C99 6.4.4.4p10).
pub fn char_value(text: &str, span: Span, diags: &mut Diagnostics) -> i64 {
    if !text.starts_with('\'') {
        let Some(kind) = wide_kind(prefix_of(text)) else {
            // `u8'x'` (C23 6.4.5): one UTF-8 code unit, a `char8_t`
            let bytes = unescape(body_of(text), span, diags);
            return match bytes.as_slice() {
                [b] => i64::from(*b),
                [] => {
                    diags.error("E-LEX", span, "empty character constant");
                    0
                }
                _ => {
                    diags.error("E-LEX", span, "this character does not fit one char8_t (it is several UTF-8 code units)");
                    0
                }
            };
        };
        return wide_char_value(text, kind, span, diags);
    }
    let bytes = unescape(body_of(text), span, diags);
    match bytes.len() {
        0 => {
            diags.error("E-LEX", span, "empty character constant");
            0
        }
        1 => i64::from(bytes[0]),
        _ => {
            diags.warn("W-MULTICHAR", span, "multi-character character constant");
            bytes
                .iter()
                .fold(0i64, |a, &b| ((a << 8) | i64::from(b)) & 0xFFFF_FFFF)
        }
    }
}

/// The value of a wide (`L`), `u` or `U` character constant. Only one unit fits (C11 6.4.4.4p11): a character outside the
/// Basic Multilingual Plane is two units in a `u` constant and is refused; several characters take the last one, as GCC does.
pub fn wide_char_value(text: &str, kind: WKind, span: Span, diags: &mut Diagnostics) -> i64 {
    let units = unescape_wide(body_of(text), kind, span, diags);
    match units.as_slice() {
        [] => {
            diags.error("E-LEX", span, "empty character constant");
            0
        }
        [u] => i64::from(*u),
        [.., last] => {
            if kind == WKind::U16 && units.len() == 2 && (0xD800..0xDC00).contains(&units[0]) {
                diags.error(
                    "E-LEX",
                    span,
                    "this character does not fit one char16_t (it is a surrogate pair in UTF-16)",
                );
            } else {
                diags.warn(
                    "W-MULTICHAR",
                    span,
                    "character constant too long for its type",
                );
            }
            i64::from(*last)
        }
    }
}

/// A parsed integer constant: its value, whether a `u` suffix was written, the number of `l` letters, and whether it was written in decimal.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct IntLit {
    pub value: u64,
    pub unsigned: bool,
    pub longs: u8,
    pub decimal: bool,
}

pub enum Number {
    Int(IntLit),
    /// The value, and `Kind::Std` for `float` (suffix `f`), `Double` or `LongDouble`.
    Float(f32, Kind),
}

/// A hexadecimal floating constant (`0x1.8p3`, C99 6.4.4.2) rounded once, to nearest even, to binary32. A result too small
/// for a normal number is zero, as everywhere in this library.
fn hex_float(body: &str) -> Option<f32> {
    let (mant, exp) = body.strip_prefix("0x")?.split_once('p')?;
    let (int, frac) = mant.split_once('.').unwrap_or((mant, ""));
    if int.is_empty() && frac.is_empty() {
        return None;
    }
    let mut m: u64 = 0;
    let mut e2: i64 = 0;
    let mut sticky = false;
    for (i, c) in int.chars().chain(frac.chars()).enumerate() {
        let d = u64::from(c.to_digit(16)?);
        let fractional = i >= int.len();
        if m < 1 << 56 {
            m = m * 16 + d;
            if fractional {
                e2 -= 4;
            }
        } else {
            sticky |= d != 0;
            if !fractional {
                e2 += 4;
            }
        }
    }
    let (neg, digits) = match exp.as_bytes().first()? {
        b'-' => (true, &exp[1..]),
        b'+' => (false, &exp[1..]),
        _ => (false, exp),
    };
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let mut x: i64 = 0;
    for b in digits.bytes() {
        x = (x * 10 + i64::from(b - b'0')).min(100_000);
    }
    e2 += if neg { -x } else { x };
    if m == 0 {
        return Some(0.0);
    }
    let lz = i64::from(m.leading_zeros());
    let m = m << lz;
    let mut e = e2 - lz + 63; // value = m * 2^(e-63), m in [2^63, 2^64)
    let mut q = m >> 40;
    let rem = m & ((1 << 40) - 1);
    let half = 1 << 39;
    if rem > half || (rem == half && (sticky || q & 1 == 1)) {
        q += 1;
        if q == 1 << 24 {
            q >>= 1;
            e += 1;
        }
    }
    if e > 127 {
        return Some(f32::INFINITY);
    }
    if e < -126 {
        return Some(0.0);
    }
    Some((q as f64 * 2f64.powi((e - 23) as i32)) as f32)
}

/// Interprets a preprocessing number as an integer or floating constant; `Err` carries the message.
pub fn parse_number(t: &str) -> Result<Number, String> {
    // digit separators do not count (C23 6.4.4.1)
    let t = &t.replace('\'', "");
    let lower = t.to_ascii_lowercase();
    let is_hex = lower.starts_with("0x");
    let is_float = if is_hex {
        lower.contains('p')
    } else {
        lower.contains('.') || lower.contains('e')
    };
    if is_float {
        // for a hexadecimal constant the `f` after the binary exponent is the suffix, not a digit
        let (body, kind) = match (lower.strip_suffix('f'), lower.strip_suffix('l')) {
            (Some(b), _) => (b, Kind::Std),
            (None, Some(b)) => (b, Kind::LongDouble),
            (None, None) => (lower.as_str(), Kind::Double),
        };
        if is_hex {
            return hex_float(body)
                .map(|v| Number::Float(v, kind))
                .ok_or_else(|| format!("invalid floating constant '{t}'"));
        }
        // straight to binary32: going through binary64 first rounds twice and can be an ulp off near a midpoint
        return body
            .parse::<f32>()
            .map(|v| Number::Float(v, kind))
            .map_err(|_| format!("invalid floating constant '{t}'"));
    }
    let (digits, radix, decimal) = if let Some(h) = lower.strip_prefix("0x") {
        (h, 16, false)
    } else if let Some(b) = lower.strip_prefix("0b") {
        (b, 2, false)
    } else if lower.len() > 1 && lower.starts_with('0') {
        (&lower[1..], 8, false)
    } else {
        (lower.as_str(), 10, true)
    };
    let end = digits
        .find(|c: char| !c.is_digit(radix))
        .unwrap_or(digits.len());
    let (num, suffix) = digits.split_at(end);
    if num.is_empty() && !(radix == 8 && lower == "0") {
        // `0` alone is parsed with an empty octal body
        if !(radix == 8) {
            return Err(format!("invalid integer constant '{t}'"));
        }
    }
    // `ll` and `LL`, never `lL` (the lower-cased copy has the same length)
    let written = &t[t.len() - suffix.len()..];
    if written.contains("lL") || written.contains("Ll") {
        return Err(format!("invalid suffix on integer constant '{t}'"));
    }
    let (mut unsigned, mut longs) = (false, 0u8);
    let sfx: Vec<char> = suffix.chars().collect();
    let mut k = 0;
    while k < sfx.len() {
        match sfx[k] {
            'u' if !unsigned => unsigned = true,
            'l' if longs == 0 => {
                longs = 1;
                if sfx.get(k + 1) == Some(&'l') {
                    longs = 2;
                    k += 1;
                }
            }
            _ => return Err(format!("invalid suffix on integer constant '{t}'")),
        }
        k += 1;
    }
    let value = if num.is_empty() {
        0
    } else {
        u64::from_str_radix(num, radix)
            .map_err(|_| format!("integer constant '{t}' is too large"))?
    };
    Ok(Number::Int(IntLit {
        value,
        unsigned,
        longs,
        decimal,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn toks(s: &str) -> Vec<String> {
        let mut d = Diagnostics::default();
        lex(s, 0, &mut d).into_iter().map(|t| t.text).collect()
    }

    #[test]
    fn splices_and_comments() {
        assert_eq!(toks("a /* x */ b // y\nc"), ["a", "b", "c"]);
        assert_eq!(toks("ab\\\ncd"), ["abcd"]);
        assert_eq!(toks("a\\\r\nb"), ["ab"]);
    }

    #[test]
    fn punctuators_are_longest_match_and_digraphs_map() {
        assert_eq!(
            toks("a<<=b>>c->d...e"),
            ["a", "<<=", "b", ">>", "c", "->", "d", "...", "e"]
        );
        assert_eq!(toks("<: :> <% %> %: %:%:"), ["[", "]", "{", "}", "#", "##"]);
    }

    #[test]
    fn numbers_keep_exponent_signs() {
        assert_eq!(
            toks("1e+5 0x1p-3 1.5f 12ul a+b"),
            ["1e+5", "0x1p-3", "1.5f", "12ul", "a", "+", "b"]
        );
    }

    #[test]
    fn positions() {
        let mut d = Diagnostics::default();
        let t = lex("int\n  x;", 0, &mut d);
        assert_eq!((t[1].span.line, t[1].span.col, t[1].bol), (2, 3, true));
    }

    #[test]
    fn escapes() {
        let mut d = Diagnostics::default();
        assert_eq!(
            unescape(r"a\n\x41\101\0", Span::default(), &mut d),
            b"a\nAA\0"
        );
        assert!(!d.has_errors());
        assert_eq!(char_value("'\\n'", Span::default(), &mut d), 10);
        assert_eq!(char_value("'A'", Span::default(), &mut d), 65);
    }

    #[test]
    fn number_parsing() {
        let int = |s: &str| match parse_number(s).unwrap() {
            Number::Int(i) => i,
            _ => panic!(),
        };
        assert_eq!(int("0").value, 0);
        assert_eq!(int("017").value, 15);
        assert_eq!(int("0xFFul").value, 255);
        assert!(int("0xFFul").unsigned && int("0xFFul").longs == 1);
        assert_eq!(int("0b101").value, 5);
        assert_eq!(int("5LL").longs, 2);
        assert!(parse_number("12abc").is_err());
        assert!(parse_number("99999999999999999999").is_err());
        assert!(matches!(parse_number("1.5f").unwrap(), Number::Float(v, Kind::Std) if v == 1.5));
        let hf = |t: &str| match parse_number(t).unwrap() {
            Number::Float(v, _) => v,
            _ => panic!(),
        };
        assert_eq!(hf("0x1.8p3"), 12.0);
        assert_eq!(hf("0x.8p1"), 1.0);
        assert_eq!(hf("0xAp-2f"), 2.5);
        assert_eq!(hf("0x1.000001p0"), 1.0); // a tie rounds to even
        assert_eq!(hf("0x1.0000010000000000001p0"), 1.0 + f32::EPSILON);
        assert_eq!(hf("0x1p200"), f32::INFINITY);
        assert_eq!(hf("0x1p-130"), 0.0);
        assert!(parse_number("0x1.8").is_err());
        assert_eq!(hf("16777217.0000000000000001"), 16777218.0);
        assert!(matches!(parse_number("1e3").unwrap(), Number::Float(v, Kind::Double) if v == 1000.0));
    }

    #[test]
    fn an_unmatched_quote_is_a_stray_character_not_a_lexical_error() {
        let mut d = Diagnostics::default();
        let t = lex("don't \"abc\n'x'", 0, &mut d);
        assert!(!d.has_errors());
        assert_eq!(
            t.iter().map(|t| t.text.as_str()).collect::<Vec<_>>(),
            ["don", "'", "t", "\"", "abc", "'x'"]
        );
        assert_eq!(t[1].k, Tk::Other);
        assert_eq!(t[5].k, Tk::Char);
    }

    #[test]
    fn an_unterminated_comment_is_an_error() {
        let mut d = Diagnostics::default();
        lex("a /* open", 0, &mut d);
        assert!(d.has_errors());
    }
}
