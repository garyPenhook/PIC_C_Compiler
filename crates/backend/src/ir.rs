//! The width-annotated intermediate representation.
//!
//! The IR is a resolved, structured tree: names are replaced by storage places, every integer
//! expression carries the bit width it is evaluated at and its signedness, aliases and
//! modifiers are flattened to a byte offset and bit number, and `For`/`Select` are reduced to
//! simpler forms. Control flow stays structured; the code generator chooses the branches.

use crate::diag::Span;
use crate::types::Ty;

pub type VarId = usize;
pub type FuncId = usize;
pub type LabelId = usize;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VarKind {
    Global,
    Local,
    Param,
    Result,
    /// Compiler-made storage that lives for the whole routine (loop limits, `Select` subjects).
    Hidden,
}

/// A statically allocated object (an array is one object of `bytes` = elements × size). A routine's variables are only live while the routine runs, and
/// the frames of routines that are never live together share addresses (`owner` names the routine).
#[derive(Clone, Debug)]
pub struct Var {
    /// Symbol written to the assembly file.
    pub asm: String,
    /// Name as written in the source, for reports.
    pub name: String,
    pub ty: Ty,
    pub bytes: u32,
    pub kind: VarKind,
    pub owner: Option<FuncId>,
    /// Value stored once at start-up (globals) or on every entry (locals).
    pub init: Option<u32>,
    /// A `ByRef` parameter: the object holds the 16-bit address of the argument, and `ty` is
    /// the type it points to (an array of unknown length for an array parameter).
    pub by_ref: bool,
    /// `Volatile`: other code (a handler, the hardware) may change it at any time, so no pass may
    /// keep its value, merge two accesses or drop one.
    pub volatile: bool,
    /// XC8 `__persistent`: start-up does not clear the object, so it keeps its value over a reset. Such an object has no
    /// `init`, and is `volatile` (nothing may be assumed about what it holds).
    pub persistent: bool,
    /// `_Alignas(2)` on a target that aligns words (the dsPIC33): the object is on an even address whatever its size.
    pub even: bool,
    /// The routine a `static` local is declared in, for the debugger: it is a global to the code generators.
    pub static_in: Option<FuncId>,
    /// The C type, for the debugger; the code generators do not read it.
    pub ctype: Option<std::sync::Arc<crate::dwarf::DType>>,
}

impl Var {
    /// A variable of the program's, which a debugger lists: not the compiler's own storage.
    pub fn in_debugger(&self) -> bool {
        !matches!(self.kind, VarKind::Hidden | VarKind::Result) && !self.name.starts_with('(')
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Base {
    Var(VarId),
    /// The object a `ByRef` parameter points to (the variable holds its address).
    Ptr(VarId),
    /// A device register or other fixed data address. The name is the symbol pic-as knows.
    Abs {
        addr: u32,
        name: String,
    },
    /// A constant table in program memory (`Program::flash[i]`), read-only.
    Flash(usize),
    /// A byte of `Program::flash[i]` read through TBLPTR as it stands, advancing it (`TBLRD*+`).
    /// Only loads of one byte; `St::FlashSeek` sets the pointer.
    FlashNext(usize),
}

/// Constant data placed in program memory, labelled `asm`.
#[derive(Clone, Debug)]
pub struct FlashObj {
    pub asm: String,
    pub bytes: Vec<u8>,
    /// A table merged into another (`specialize_const_arrays`, a `__CAT<n>`): its bytes lie in table `.0` from
    /// byte `.1` on, `asm` is that table's label (plus `.1` when that is not 0), and it is not emitted itself. `bytes` stays as it was,
    /// so its own reads keep its size: the PIC18 short TBLPTR path for a table of at most 256 bytes still applies
    /// to them, while reads through the merged table go by the size of the whole.
    pub alias: Option<(usize, u32)>,
    /// Addresses of other tables held in this one, as (byte offset here, table, byte offset in it): the table of a
    /// `static const char *const names[]`. `bytes` has zeros there; the code generator writes the three bytes of the
    /// address (a generic pointer to program memory) once the tables are placed.
    pub relocs: Vec<(u32, usize, u32)>,
    /// Where this table holds the address of a variable: the byte offsets of its two bytes, zeros in `bytes`. The
    /// addresses themselves are in the table's `St::Held`, where every pass that looks for `ExK::Addr` meets them.
    pub held: Vec<u32>,
    /// A table of structures or unions: an element may start at an odd offset, and `relocs` covers only some of its
    /// pointer-sized members.
    pub packed: bool,
}

impl FlashObj {
    /// Whether some of the `n` bytes from `off` on belong to an address, which is not known until everything has its place.
    pub fn address_in(&self, off: u32, n: u32) -> bool {
        self.relocs.iter().any(|r| r.0 < off + n && off < r.0 + 3) || self.held.iter().any(|&h| h < off + n && off < h + 2)
    }

    /// Whether the table holds any address.
    pub fn has_addresses(&self) -> bool {
        !self.relocs.is_empty() || !self.held.is_empty()
    }
}

/// A scalar storage place: `bytes` bytes starting `off` bytes into `base`, or a single bit of
/// the byte at `off`.
#[derive(Clone, Debug, PartialEq)]
pub struct Place {
    pub base: Base,
    pub off: u32,
    pub bit: Option<u8>,
    /// Array element selected at run time: the unsigned 16-bit byte offset from `base + off`.
    pub idx: Option<Box<Ex>>,
    /// Bit of the selected byte chosen at run time (0 to 7), for an element of a packed bit
    /// array; `bit` is then None.
    pub dbit: Option<Box<Ex>>,
    pub ty: Ty,
}

impl Place {
    /// Reached through FSR0 (a run-time array index or a `ByRef` parameter) or, for a constant
    /// table, through TBLPTR: there is no direct memory operand.
    pub fn indirect(&self) -> bool {
        self.idx.is_some() || matches!(self.base, Base::Ptr(_) | Base::Flash(_) | Base::FlashNext(_))
    }
    /// The run-time expressions that select the place: the element index and the bit index.
    pub fn sel(&self) -> impl Iterator<Item = &Ex> {
        self.idx.iter().chain(self.dbit.iter()).map(|b| &**b)
    }
    /// A single bit of a byte, fixed or chosen at run time.
    pub fn is_bit(&self) -> bool {
        self.bit.is_some() || self.dbit.is_some()
    }
    /// Width in bits of the value the place holds (a bit place reads as 0/1 in 8 bits).
    pub fn width(&self) -> u8 {
        match &self.ty {
            Ty::Int(w, _) => *w,
            Ty::Float => 32,
            _ => 8,
        }
    }
    pub fn signed(&self) -> bool {
        matches!(self.ty, Ty::Int(_, true))
    }
    pub fn bytes(&self) -> u32 {
        self.width() as u32 / 8
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BinKind {
    Add,
    Sub,
    Mul,
    Div,
    Mod,
    And,
    Or,
    Xor,
    Shl,
    Shr,
    /// `Min` / `Max` of any width and signedness. The back ends read each operand once when it matters
    /// ([`reread_safe`]); otherwise PIC18 `-O0` and signed PIC16 ones use the mask form of `expand::minmax_expand`.
    Min,
    Max,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CmpKind {
    Eq,
    Ne,
    Lt,
    Gt,
    Le,
    Ge,
}

impl CmpKind {
    pub fn negate(self) -> CmpKind {
        match self {
            CmpKind::Eq => CmpKind::Ne,
            CmpKind::Ne => CmpKind::Eq,
            CmpKind::Lt => CmpKind::Ge,
            CmpKind::Ge => CmpKind::Lt,
            CmpKind::Gt => CmpKind::Le,
            CmpKind::Le => CmpKind::Gt,
        }
    }
    /// The relation with its operands exchanged: `a < b` is `b > a`.
    pub fn swap(self) -> CmpKind {
        match self {
            CmpKind::Lt => CmpKind::Gt,
            CmpKind::Gt => CmpKind::Lt,
            CmpKind::Le => CmpKind::Ge,
            CmpKind::Ge => CmpKind::Le,
            k => k,
        }
    }
}

/// An expression. `w` is the width in bits the value has (8, 16, 24 or 32) and `signed` how its
/// extension and ordering are read. Boolean values are 0/1 in 8 bits.
#[derive(Clone, Debug, PartialEq)]
pub struct Ex {
    pub k: ExK,
    pub w: u8,
    pub signed: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub enum ExK {
    /// Value truncated to `w` bits (negative numbers are stored two's complement).
    Const(u32),
    Load(Place),
    Neg(Box<Ex>),
    /// Magnitude of a signed value (`-O0` and the PIC16 back end expand it by `expand::abs_expand`).
    Abs(Box<Ex>),
    /// Bitwise complement.
    Com(Box<Ex>),
    Bin(BinKind, Box<Ex>, Box<Ex>),
    /// Converts to `w`/`signed`, extending by the operand's own signedness.
    Conv(Box<Ex>),
    Cmp(CmpKind, Box<Ex>, Box<Ex>),
    /// Short-circuit logic on Boolean operands.
    AndAlso(Box<Ex>, Box<Ex>),
    OrElse(Box<Ex>, Box<Ex>),
    NotB(Box<Ex>),
    Call(FuncId, Vec<(Place, Ex)>),
    /// The 16-bit data address of a place (the argument of a `ByRef` parameter).
    Addr(Place),
    /// The 24-bit program-memory address of a routine, as a 32-bit value (`AddressOf(Routine)`).
    FuncAddr(FuncId),
    /// The 24-bit program-memory address of a constant table plus a byte offset, as a 32-bit value.
    FlashAddr(usize, u32),
    /// `a = b` on strings: 1 when equal. `a` is a RAM string, `b` a RAM string or a literal.
    StrEq(StrSrc, StrSrc),
}

/// One piece of a string value.
#[derive(Clone, Debug, PartialEq)]
pub enum StrSrc {
    /// A `String` variable or `ByRef` string parameter (`Place::ty` is `Str`).
    Ram(Place),
    /// A literal held in program flash (without the terminating Null).
    Lit(Vec<u8>),
    /// A single Char value, appended to the text.
    Char(Box<Ex>),
    /// A concatenation, built into the hidden String `tmp` (its size is the room) when the value
    /// is needed. Only a string comparison takes one.
    Cat { tmp: Place, parts: Vec<StrSrc> },
}

impl Ex {
    pub fn new(k: ExK, w: u8, signed: bool) -> Ex {
        Ex { k, w, signed }
    }
    pub fn konst(v: u32, w: u8, signed: bool) -> Ex {
        Ex { k: ExK::Const(v & mask(w)), w, signed }
    }
    pub fn boolean(k: ExK) -> Ex {
        Ex { k, w: 8, signed: false }
    }
    /// `x` when the expression is `x Xor $80000000`: a Float with its sign bit flipped.
    pub fn sign_flipped(&self) -> Option<&Ex> {
        let ExK::Bin(BinKind::Xor, a, b) = &self.k else { return None };
        if self.w != 32 {
            return None;
        }
        match (a.as_const(), b.as_const()) {
            (None, Some(0x8000_0000)) => Some(a),
            (Some(0x8000_0000), None) => Some(b),
            _ => None,
        }
    }
    pub fn has_call(&self) -> bool {
        match &self.k {
            ExK::Call(..) => true,
            ExK::Const(_) | ExK::FuncAddr(_) | ExK::FlashAddr(..) => false,
            ExK::Load(p) | ExK::Addr(p) => p.sel().any(|i| i.has_call()),
            ExK::Neg(x) | ExK::Com(x) | ExK::Conv(x) | ExK::NotB(x) | ExK::Abs(x) => x.has_call(),
            ExK::Bin(_, a, b) | ExK::Cmp(_, a, b) | ExK::AndAlso(a, b) | ExK::OrElse(a, b) => a.has_call() || b.has_call(),
            ExK::StrEq(a, b) => a.has_call() || b.has_call(),
        }
    }
    /// True when evaluating the expression reads memory through an FSR (an array element or a
    /// `ByRef` parameter), which would disturb a string pointer set up beforehand.
    pub fn uses_fsr(&self) -> bool {
        match &self.k {
            ExK::Const(_) | ExK::FuncAddr(_) | ExK::FlashAddr(..) | ExK::Call(..) => false,
            ExK::Load(p) | ExK::Addr(p) => p.indirect() || p.sel().any(|i| i.uses_fsr()),
            ExK::Neg(x) | ExK::Com(x) | ExK::Conv(x) | ExK::NotB(x) | ExK::Abs(x) => x.uses_fsr(),
            ExK::Bin(_, a, b) | ExK::Cmp(_, a, b) | ExK::AndAlso(a, b) | ExK::OrElse(a, b) => a.uses_fsr() || b.uses_fsr(),
            ExK::StrEq(..) => true,
        }
    }
    pub fn as_const(&self) -> Option<u32> {
        match self.k {
            ExK::Const(v) => Some(v),
            _ => None,
        }
    }
}

impl StrSrc {
    pub fn has_call(&self) -> bool {
        match self {
            StrSrc::Ram(p) => p.sel().any(|i| i.has_call()),
            StrSrc::Lit(_) => false,
            StrSrc::Char(e) => e.has_call(),
            StrSrc::Cat { tmp, parts } => tmp.sel().any(|i| i.has_call()) || parts.iter().any(|p| p.has_call()),
        }
    }
}

pub fn mask(w: u8) -> u32 {
    if w >= 32 { u32::MAX } else { (1u32 << w) - 1 }
}

#[derive(Clone, Debug)]
// Statements are matched and rebuilt by value all through the back end; boxing the large variants is not worth that.
#[allow(clippy::large_enum_variant)]
pub enum St {
    Assign(Place, Ex),
    /// `Inc`/`Dec`: add a constant (two's complement) to a place.
    Add(Place, u32),
    SetBit(Place, bool),
    ToggleBit(Place),
    Clear(Place),
    /// Zero `n` bytes (1 to 255) of a structure or array.
    ClearMem(Place, u32),
    /// Copy `bytes` bytes (1 to 255) from `src` to `dst`, two places of one structure or array type.
    Copy {
        dst: Place,
        src: Place,
        bytes: u32,
    },
    /// `dst = parts[0] + parts[1] + …`, cut off after `cap` characters and Null-terminated. When
    /// `keep` is set `parts[0]` is `dst` itself and is not copied. Only `parts[0]` may be `dst`.
    StrSet {
        dst: Place,
        cap: u32,
        parts: Vec<StrSrc>,
        keep: bool,
    },
    /// `Input`/`Output` on a port bit or a whole port: sets the matching TRIS bits.
    Direction {
        place: Place,
        output: bool,
    },
    Call(FuncId, Vec<(Place, Ex)>),
    /// Points TBLPTR at byte `n` of `Program::flash[i]`, for the `Base::FlashNext` loads that follow.
    /// With an expression (16 bits, unsigned) its value is added to the offset at run time.
    FlashSeek(usize, u32, Option<Ex>),
    /// Points TBLPTR at the program-memory byte whose 24-bit address is the value of the expression (bit 23 is not
    /// part of the address and must be clear), for the `Base::FlashNext` loads that follow. PIC18 only.
    FlashSeekAt(Ex),
    /// `Program::flash[i]` holds these addresses of variables (`ExK::Addr`, 16 bits) at these byte offsets. Makes no code: the
    /// code generator writes them into the table once the variables have their places. Only in `Program::main`.
    Held(usize, Vec<(u32, Ex)>),
    If(Vec<(Ex, Vec<S>)>, Vec<S>),
    While(Ex, Vec<S>),
    Repeat(Vec<S>, Ex),
    /// `For`: `var` runs from `from` to the value held in `limit` (a constant, or a hidden
    /// variable evaluated once) in steps of the constant `step`.
    /// `free`: nothing reads the variable after the loop before writing it (`opt::free_loop_ends`), so it need not
    /// keep the last value it took and the loop may step before it tests.
    For {
        var: Place,
        from: Ex,
        limit: Ex,
        step: i64,
        body: Vec<S>,
        free: bool,
    },
    /// A loop that runs `count` (1 to 255) times, counted down in the hidden Byte `counter` with
    /// `DECFSZ`. With `step` the loop variable is kept up to date (added to between passes); the
    /// body never writes it. Without, the body does not mention the variable at all.
    Count {
        counter: Place,
        count: u8,
        body: Vec<S>,
        step: Option<(Place, u32)>,
    },
    Break,
    Continue,
    Return,
    Goto(LabelId),
    /// `GoSub`: call the code at the label (of this routine) with the hardware return stack; it ends in `SubRet`.
    GoSub(LabelId),
    /// `Return`: leave the code a `GoSub` entered.
    SubRet,
    Label(LabelId),
    /// Raw pic-as lines (`Asm … End Asm`).
    Asm(Vec<String>),
    /// `nop`, `clrwdt` or `sleep` written as `asm` (`NOP()`, `CLRWDT()`): no variable, no jump, no working register.
    /// Made from `Asm` by the optimiser (`opt::plain_asm`), so that such a line does not count as code nothing is known about.
    Inert(String),
    DelayUs(Ex),
    DelayMs(Ex),
    /// XC8's `_delay(n)`: wait exactly `n` instruction cycles.
    DelayCycles(u64),
    /// `Terminate`: stop forever.
    Halt,
    /// `Enable`/`Disable` of the interrupt handler that serves `level`.
    Int {
        level: Level,
        on: bool,
    },
    /// `Save … Restore`: `items` are copied to a private save area before `body` and back after
    /// it, including on `Return`, `Break` and `Continue`. `id` names the area.
    Save {
        id: usize,
        items: Vec<SaveIt>,
        body: Vec<S>,
    },
}

/// Which vector a handler serves. `Single` is the compatibility mode (IPEN = 0): one handler
/// at the high vector for every source.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Level {
    Single,
    Low,
    High,
}

/// One interrupt vector table: a word for each interrupt source, holding the routine's byte address divided by four
/// `[DS40002214G 11.3 p.113-114]`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VectorTable {
    /// Byte address of the entry of vector 0.
    pub base: u32,
    /// For each vector number, the index in `Program::isrs` of its routine.
    pub entries: Vec<Option<usize>>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SaveIt {
    /// The compiler's working registers.
    Regs,
    Var(VarId),
    /// The frame of a routine and of everything it calls.
    Func(FuncId),
}

#[derive(Clone, Debug)]
pub struct S {
    pub st: St,
    pub span: Span,
}

#[derive(Clone, Debug)]
pub struct Func {
    /// Assembly label.
    pub asm: String,
    pub name: String,
    pub params: Vec<VarId>,
    pub result: Option<VarId>,
    pub body: Vec<S>,
    pub span: Span,
    /// A register-call routine (the FloatLib arithmetic): the caller loads the first argument into `__A` and the
    /// second into `__B` instead of storing them in the parameters, and the value comes back in `__A` (WREG when
    /// it is a byte). The parameters and `Result` are never stored.
    pub reg: bool,
    /// Declared `NoInline`: the optimiser keeps it a called routine even when it has only one call.
    pub no_inline: bool,
}

impl Program {
    /// Writes the data addresses that table `t` holds into its bytes, `at` giving the address a variable is reached by.
    pub(crate) fn write_held(&self, t: usize, bytes: &mut [u8], at: &dyn Fn(VarId) -> Option<u32>) {
        for s in &self.main.body {
            let St::Held(u, places) = &s.st else { continue };
            for (off, e) in places.iter().filter(|_| *u == t) {
                let ExK::Addr(pl) = &e.k else { continue };
                let Base::Var(v) = pl.base else { continue };
                let addr = at(v).expect("a variable whose address is in a table has a place") + pl.off;
                bytes[*off as usize..][..2].copy_from_slice(&(addr as u16).to_le_bytes());
            }
        }
    }

    /// The variables whose addresses only data may hold: those in tables in program memory (`St::Held`), and those the
    /// start-up code stores, which it may copy from an image instead. No instruction names such an address.
    pub(crate) fn held_vars(&self) -> std::collections::HashSet<VarId> {
        let start = self.main.body.iter().take_while(|s| matches!(s.st, St::Held(..) | St::Assign(..))).count();
        crate::opt::address_taken_vars([&self.main.body[..start]])
    }

    /// The `fixed` objects as assembly, one absolute section each. `end` is the first address past the code, in the units
    /// of the addresses; an object that lies in the code, or in another object, is an error.
    pub fn fixed_asm(&self, delta: u32, end: u32) -> Result<String, String> {
        let mut t = String::new();
        let mut used: Vec<(u32, u32, &str)> = Vec::new();
        for (i, (name, at, bytes)) in self.fixed.iter().enumerate() {
            let last = at + bytes.len() as u32;
            if *at < end {
                return Err(format!("'{name}' is placed at 0x{at:X} by '__at', inside the program's code, which ends at 0x{end:X}"));
            }
            if let Some(o) = used.iter().find(|o| *at < o.1 && o.0 < last) {
                return Err(format!("'{name}' and '{}' are placed by '__at' over one another", o.2));
            }
            used.push((*at, last, name));
            t.push_str(&format!("PSECT fixed{i},class=CODE,abs,delta={delta}\n    ORG 0x{at:X}\n"));
            for row in bytes.chunks(16) {
                let v: Vec<String> = row.iter().map(|b| format!("0x{b:02X}")).collect();
                t.push_str(&format!("    DB {}\n", v.join(",")));
            }
        }
        Ok(t)
    }

    /// The `EData` runs as assembly: one absolute section per run at the part's EEPROM address (`delta` is the
    /// address unit, 1 on the PIC18 and 2 on the PIC16, whose EEPROM is addressed in words).
    pub fn edata_asm(&self, delta: u32) -> String {
        let mut t = String::new();
        for (i, (at, bytes)) in self.edata.iter().enumerate() {
            t.push_str(&format!("PSECT eedata{i},class=EEDATA,abs,delta={delta},noexec\n    ORG 0x{at:X}\n"));
            for row in bytes.chunks(16) {
                let v: Vec<String> = row.iter().map(|b| format!("0x{b:02X}")).collect();
                t.push_str(&format!("    DB {}\n", v.join(",")));
            }
        }
        t
    }
}

/// A structure's layout, for the debug information (`-g`).
#[derive(Clone, Debug, Default)]
pub struct StructDbg {
    pub name: String,
    pub size: u32,
    /// Field name, byte offset and type. Fields that are bits of a byte are left out.
    pub fields: Vec<(String, u32, Ty)>,
}

#[derive(Clone, Debug)]
pub struct Program {
    /// The variables with external linkage: something outside the program, such as a debugger, may read them.
    pub exported: std::collections::HashSet<VarId>,
    /// Layout of every structure, by symbol id.
    pub structs: std::collections::HashMap<usize, StructDbg>,
    pub vars: Vec<Var>,
    pub funcs: Vec<Func>,
    /// Constant tables kept in program memory.
    pub flash: Vec<FlashObj>,
    /// An assembly module defines XC8's `powerup` routine: reset goes to it, and it returns to the start-up code by
    /// `goto start` (DS-50002737L 5.10.3).
    pub powerup: bool,
    /// `const` objects with an initialiser placed by `__at`: (name, program memory address, bytes). The address is a byte's
    /// on the PIC18 and a word's (one byte to a word) on the PIC16.
    pub fixed: Vec<(String, u32, Vec<u8>)>,
    /// Module initialisation followed by the program body; runs once after reset.
    pub main: Func,
    pub label_names: Vec<String>,
    pub device: String,
    pub clock_mhz: f64,
    /// `CONFIGnX` register name and the byte written to it.
    pub config: Vec<(String, u32, u16)>,
    /// `EData`: runs of data EEPROM bytes as (address in the device's EEPROM units, bytes).
    pub edata: Vec<(u32, Vec<u8>)>,
    /// Interrupt handlers (each is also an entry of `funcs`).
    pub isrs: Vec<(FuncId, Level)>,
    /// Hardware vector tables (the vectored interrupt controller with `MVECEN` on), in ascending address order. Empty: the
    /// handlers are reached through the fixed vectors.
    pub ivt: Vec<VectorTable>,
    /// Number of `Save` blocks (`St::Save::id` is below this).
    pub n_saves: usize,
    /// `#option ISR_SHADOW`: a handler may use the hardware shadow registers.
    pub isr_shadow: bool,
    /// Interrupt handlers may call routines (the C front end). Everything a handler reaches then gets storage that no other
    /// routine's frame overlays, the handler saves the registers those routines use, and a routine reachable from a handler
    /// and also from the main line or another handler is an error (its frame would be used by both at once).
    pub isr_callees: bool,
    /// `#option FetchNop` (default on): see `codegen16`, erratum 1.3.1 of the PIC16F13145 family.
    pub fetch_nop: bool,
    /// `Option Optimize = Speed`: code that is faster but larger than the size-balanced form is allowed.
    pub speed: bool,
    /// General-purpose RAM `[start, end)` that the program's own objects placed at fixed addresses (`__at`) occupy: no
    /// variable or stack goes there, and start-up does not clear it.
    pub reserved: Vec<(u32, u32)>,
    /// The source declares an object of the `__int24` type: a 24-bit value is then not always a generic pointer.
    pub has_int24: bool,
    /// Some array has elements of an odd size that need an even address (generic pointers, `__uint24`), so every other
    /// one starts at an odd address, as does what a pointer to it reaches. The dsPIC33, which reads a word only at an
    /// even address, then moves words byte by byte wherever it cannot tell that the address is even.
    pub odd_elems: bool,
    /// Some pointer may reach a core register (`core_register`): one was made from its address, or from a number (a cast, an
    /// access based on a null pointer, a union with a pointer in it). Without it every pointer was made from the
    /// name of an object or of another register, inside which C keeps it, and the page bits of the enhanced mid-range core are
    /// the compiler's own.
    pub core_pointers: bool,
    /// Every program-memory address fits 16 bits (a PIC18 with at most 64 KB of program memory, or an enhanced mid-range
    /// part, whose FSR value for a program word is its address with bit 15 set), so a pointer that only ever holds such
    /// addresses is kept in two bytes (`opt::pointer_spaces`).
    pub flash_small: bool,
    /// A seek of the table pointer may be given the sum itself (`T = P + k; seek T` is `seek P + k`): the enhanced mid-range
    /// part, where no pointer is kept in one byte (`opt::narrow_bytes` is for the PIC18).
    pub seek_sum: bool,
    /// The variables `opt::narrow_pointers` keeps in two bytes.
    pub narrowed: Vec<VarId>,
    /// Some pointers are one byte (`opt::narrow_bytes`): the low byte of an address, with the high byte of every constant table
    /// the same. The tables (`flash`) are laid out together and must not cross a 256-byte page.
    pub flash_pool: bool,
}

/// Whether any of the `bytes` bytes at data address `addr` of the enhanced mid-range core is `INDF0`, `INDF1`, `PCL` or
/// `PCLATH` (offsets 0, 1, 2 and 10 of every bank) or in the last bank, which has the shadow registers and the stack: bank 31
/// of the parts with 32 banks (`PCLATH_SHAD` at 0xFE7 on the PIC16F183xx), bank 63 of the others. Above the banks there are only the linear view of the general-purpose RAM and program memory.
pub fn core_register(addr: u32, bytes: u32) -> bool {
    (addr..addr.saturating_add(bytes.max(1)))
        .take(0x2000)
        .any(|a| a < 0x2000 && (matches!(a & 0x7F, 0 | 1 | 2 | 10) || matches!(a >> 7, 31 | 63)))
}

#[cfg(test)]
#[test]
fn core_registers_are_found_in_every_bank_and_not_above_them() {
    for a in [0, 1, 2, 10, 0x8A, 0xFE7, 0x1FE7, 0x1FEF] {
        assert!(core_register(a, 1), "{a:#x}");
    }
    for a in [3, 9, 11, 12, 0x70, 0x20, 0x2000, 0x200A, 0x8000, 0xFFFF] {
        assert!(!core_register(a, 1), "{a:#x}");
    }
    assert!(core_register(9, 2) && core_register(0x7F, 2) && !core_register(11, 4) && !core_register(0x1F70, 16));
}

impl Place {
    /// True when the place is, or may overlap, the object `v` (directly or through a pointer).
    fn is_var(&self, v: VarId) -> bool {
        matches!(self.base, Base::Var(i) | Base::Ptr(i) if i == v)
    }
    fn touches(&self, v: VarId, reads: bool) -> bool {
        self.is_var(v) || self.sel().any(|i| i.touches(v, reads))
    }
}

impl Ex {
    /// True when the expression changes or exposes variable `v`: its address is taken, or, when
    /// `reads` is set, it is loaded as well.
    pub fn touches(&self, v: VarId, reads: bool) -> bool {
        match &self.k {
            ExK::Const(_) | ExK::FuncAddr(_) | ExK::FlashAddr(..) => false,
            ExK::Load(p) => (reads && p.is_var(v)) || p.sel().any(|i| i.touches(v, reads)),
            ExK::Addr(p) => p.touches(v, reads),
            ExK::Neg(x) | ExK::Com(x) | ExK::Conv(x) | ExK::NotB(x) | ExK::Abs(x) => x.touches(v, reads),
            ExK::Bin(_, a, b) | ExK::Cmp(_, a, b) | ExK::AndAlso(a, b) | ExK::OrElse(a, b) => a.touches(v, reads) || b.touches(v, reads),
            ExK::Call(_, args) => args.iter().any(|(p, e)| p.touches(v, reads) || e.touches(v, reads)),
            ExK::StrEq(a, b) => a.touches(v, reads) || b.touches(v, reads),
        }
    }
}

impl StrSrc {
    fn touches(&self, v: VarId, reads: bool) -> bool {
        match self {
            StrSrc::Ram(p) => (reads && p.is_var(v)) || p.sel().any(|i| i.touches(v, reads)),
            StrSrc::Lit(_) => false,
            StrSrc::Char(e) => e.touches(v, reads),
            StrSrc::Cat { tmp, parts } => tmp.is_var(v) || parts.iter().any(|p| p.touches(v, reads)),
        }
    }
}

/// Whether a statement list stops `var` from being the control of a counted loop.
///
/// With `reads` set the body may not mention `var` at all and may not leave the loop (the
/// variable is then set once, after the loop). Without it the body may read `var` and leave the
/// loop, but may not write it or take its address. In both cases a call is refused when `calls`
/// says the callee could reach `var` (a global), and raw assembly is always refused.
pub fn blocks_count_loop(body: &[S], var: VarId, calls: bool, reads: bool) -> bool {
    let ex = |e: &Ex| e.touches(var, reads) || (calls && e.has_call());
    let sub = |b: &[S]| blocks_count_loop(b, var, calls, reads);
    body.iter().any(|s| match &s.st {
        St::Assign(p, e) => p.touches(var, true) || ex(e),
        St::Add(p, _) | St::SetBit(p, _) | St::ToggleBit(p) | St::Clear(p) | St::ClearMem(p, _) | St::Direction { place: p, .. } => {
            p.touches(var, true)
        }
        St::Copy { dst, src, .. } => dst.touches(var, true) || src.touches(var, reads),
        St::StrSet { dst, parts, .. } => dst.touches(var, true) || parts.iter().any(|p| p.touches(var, reads) || (calls && p.has_call())),
        St::Call(_, args) => calls || args.iter().any(|(p, e)| p.touches(var, true) || ex(e)),
        St::If(arms, other) => arms.iter().any(|(c, b)| ex(c) || sub(b)) || sub(other),
        St::While(c, b) | St::Repeat(b, c) => ex(c) || sub(b),
        St::For { var: p, from, limit, body, .. } => p.touches(var, true) || ex(from) || ex(limit) || sub(body),
        St::Count { counter, body, step, .. } => {
            counter.touches(var, true) || step.as_ref().is_some_and(|(p, _)| p.touches(var, true)) || sub(body)
        }
        St::Asm(_) => true,
        St::Save { items, body, .. } => items.contains(&SaveIt::Var(var)) || sub(body),
        // A jump out leaves `var` unset when it is only assigned after the loop.
        St::DelayCycles(_) | St::Inert(_) => false,
        St::Break | St::Return | St::Goto(_) | St::GoSub(_) | St::SubRet | St::Label(_) | St::Halt => reads,
        St::Continue | St::Int { .. } => false,
        St::FlashSeek(_, _, e) => e.as_ref().is_some_and(ex),
        St::FlashSeekAt(e) => ex(e),
        St::Held(_, at) => at.iter().any(|(_, e)| ex(e)),
        St::DelayUs(e) | St::DelayMs(e) => ex(e),
    })
}

/// The statement lists nested directly inside `st`.
pub fn sub_blocks(st: &St) -> Vec<&[S]> {
    match st {
        St::If(arms, other) => arms.iter().map(|(_, b)| b.as_slice()).chain(std::iter::once(other.as_slice())).collect(),
        St::While(_, b) | St::Repeat(b, _) | St::For { body: b, .. } | St::Count { body: b, .. } | St::Save { body: b, .. } => {
            vec![b.as_slice()]
        }
        _ => Vec::new(),
    }
}

/// The bit of the loop variable that is set for the first time by the step that ends a `free` loop, so that testing it
/// is the whole end test. Counting up by one to a limit of `2^k - 1`, no value before `2^k` has bit `k`; counting down by
/// one to 0, only -1 has the sign bit. `w` and `signed` are the variable's. A start that is no constant was compared
/// with the limit on the way in; a signed one can still be below zero, where the bit may be set already.
pub fn end_bit(from: &Ex, limit: &Ex, step: i64, w: u8, signed: bool) -> Option<u8> {
    let l = limit.as_const()?;
    if !matches!(w, 8 | 16 | 24 | 32) {
        return None;
    }
    let from = from.as_const().map(|f| f & mask(w));
    match step {
        1 => {
            let end = l.wrapping_add(1) & mask(w);
            (end.is_power_of_two() && from.map_or(!signed, |f| f < end)).then(|| end.trailing_zeros() as u8)
        }
        -1 => {
            let top = w - 1;
            (l == 0 && from.map_or(signed, |f| f >> top == 0)).then_some(top)
        }
        _ => None,
    }
}

/// Whether any statement of `body` (at any depth) reads, writes or takes the address of `var`.
/// Raw assembly counts as a mention; a call does not (a routine's own variables are not visible
/// to its callees).
pub fn mentions(body: &[S], var: VarId) -> bool {
    let ex = |e: &Ex| e.touches(var, true);
    body.iter().any(|s| match &s.st {
        St::Assign(p, e) => p.touches(var, true) || ex(e),
        St::Add(p, _) | St::SetBit(p, _) | St::ToggleBit(p) | St::Clear(p) | St::ClearMem(p, _) | St::Direction { place: p, .. } => {
            p.touches(var, true)
        }
        St::Copy { dst, src, .. } => dst.touches(var, true) || src.touches(var, true),
        St::StrSet { dst, parts, .. } => dst.touches(var, true) || parts.iter().any(|p| p.touches(var, true)),
        St::Call(_, args) => args.iter().any(|(p, e)| p.touches(var, true) || ex(e)),
        St::If(arms, other) => arms.iter().any(|(c, b)| ex(c) || mentions(b, var)) || mentions(other, var),
        St::While(c, b) | St::Repeat(b, c) => ex(c) || mentions(b, var),
        St::For { var: p, from, limit, body, .. } => p.touches(var, true) || ex(from) || ex(limit) || mentions(body, var),
        St::Count { counter, body, step, .. } => {
            counter.touches(var, true) || step.as_ref().is_some_and(|(p, _)| p.touches(var, true)) || mentions(body, var)
        }
        St::Asm(_) => true,
        St::Save { items, body, .. } => items.contains(&SaveIt::Var(var)) || mentions(body, var),
        St::DelayUs(e) | St::DelayMs(e) => ex(e),
        St::Break
        | St::Continue
        | St::Return
        | St::Goto(_)
        | St::GoSub(_)
        | St::SubRet
        | St::Label(_)
        | St::DelayCycles(_)
        | St::Inert(_)
        | St::Halt
        | St::Int { .. } => false,
        St::FlashSeek(_, _, e) => e.as_ref().is_some_and(ex),
        St::FlashSeekAt(e) => ex(e),
        St::Held(_, at) => at.iter().any(|(_, e)| ex(e)),
    })
}

fn has_return(s: &S) -> bool {
    matches!(s.st, St::Return) || sub_blocks(&s.st).into_iter().any(|b| b.iter().any(has_return))
}

fn has_break(s: &S) -> bool {
    matches!(s.st, St::Break) || sub_blocks(&s.st).into_iter().any(|b| b.iter().any(has_break))
}

/// The two lines of `<setjmp.h>` that the code generators write for the part: `Some(true)` for the restore.
pub fn jmp_marker(lines: &[String]) -> Option<bool> {
    match lines {
        [l] if l == "__cpic_jmp_save" => Some(false),
        [l] if l == "__cpic_jmp_restore" => Some(true),
        _ => None,
    }
}

pub fn has_jump_target(body: &[S]) -> bool {
    body.iter().any(|s| {
        matches!(s.st, St::Label(_) | St::Goto(_) | St::GoSub(_) | St::SubRet) || sub_blocks(&s.st).into_iter().any(has_jump_target)
    })
}

/// Whether a `Goto` outside `inside` enters it: code that a constant condition skips must still be there then. A label
/// only jumped to from within, as those of a `switch` are, does not count. Label numbers are unique in the program.
pub fn entered_from_outside(p: &Program, inside: &[&[S]]) -> bool {
    fn labels(body: &[S], out: &mut Vec<LabelId>) {
        for s in body {
            if let St::Label(l) = s.st {
                out.push(l);
            }
            sub_blocks(&s.st).into_iter().for_each(|b| labels(b, out));
        }
    }
    fn jumps(body: &[S], to: LabelId) -> usize {
        body.iter()
            .map(|s| {
                usize::from(matches!(s.st, St::Goto(l) | St::GoSub(l) if l == to))
                    + sub_blocks(&s.st).into_iter().map(|b| jumps(b, to)).sum::<usize>()
            })
            .sum()
    }
    let mut here = Vec::new();
    inside.iter().for_each(|b| labels(b, &mut here));
    here.into_iter().any(|l| {
        let all: usize = p.funcs.iter().map(|f| jumps(&f.body, l)).sum::<usize>() + jumps(&p.main.body, l);
        all > inside.iter().map(|b| jumps(b, l)).sum()
    })
}

/// Whether the scalar `var` is certainly assigned before anything reads it: the first top-level
/// statement that mentions it is a plain assignment of the whole variable from an expression that
/// does not mention it, and the body has no `Goto`/label that could jump over that assignment.
///
/// A `Return` before that assignment leaves the variable unwritten, which matters only when something
/// reads it after the routine is left (`after_exit`: the `Result`); a local nobody can see again is
/// never read on that path.
pub fn written_first(body: &[S], var: VarId, after_exit: bool) -> bool {
    if has_jump_target(body) {
        return false;
    }
    let Some(at) = body.iter().position(|s| mentions(std::slice::from_ref(s), var)) else { return false };
    // A `Return` before the assignment leaves the variable unwritten.
    if after_exit && body[..at].iter().any(has_return) {
        return false;
    }
    let first = &body[at];
    match &first.st {
        // A loop that always runs its body once: the write may come first inside it, provided
        // nothing before it can leave the loop.
        St::While(c, inner) if c.as_const().is_some_and(|v| v != 0) => {
            !inner.iter().take_while(|s| !mentions(std::slice::from_ref(s), var)).any(has_break) && written_first(inner, var, after_exit)
        }
        St::Assign(p, e) => {
            matches!(p.base, Base::Var(v) if v == var) && p.off == 0 && p.bit.is_none() && p.idx.is_none() && !e.touches(var, true)
        }
        // A `Count` stores its count before the first pass.
        St::Count { counter: p, step: None, .. } => {
            matches!(p.base, Base::Var(v) if v == var) && p.off == 0 && p.bit.is_none() && p.idx.is_none()
        }
        // A `For` sets its variable to `from` before the first test.
        St::For { var: p, from, limit, .. } => {
            matches!(p.base, Base::Var(v) if v == var)
                && p.off == 0
                && p.bit.is_none()
                && p.idx.is_none()
                && !from.touches(var, true)
                && !limit.touches(var, true)
        }
        _ => false,
    }
}

/// The variables a routine body writes and reads itself (not through its callees), and the routines
/// it calls. `None` when that cannot be known: raw assembly, or an access through a `ByRef` pointer
/// (which may reach any object whose address was passed).
#[derive(Clone, Debug, Default)]
pub struct Effects {
    pub writes: std::collections::BTreeSet<VarId>,
    pub reads: std::collections::BTreeSet<VarId>,
    pub calls: std::collections::BTreeSet<FuncId>,
}

impl Effects {
    fn place(&mut self, p: &Place, write: bool) -> Option<()> {
        match p.base {
            Base::Var(v) => {
                if write {
                    self.writes.insert(v);
                } else {
                    self.reads.insert(v);
                }
            }
            Base::Ptr(_) => return None,
            // An indirect-access register reaches whatever RAM its FSR points at.
            Base::Abs { ref name, .. } if indirect_sfr(name) => return None,
            Base::Abs { .. } | Base::Flash(_) | Base::FlashNext(_) => {}
        }
        if let Some(i) = &p.idx {
            self.ex(i)?;
        }
        if let Some(b) = &p.dbit {
            self.ex(b)?;
        }
        Some(())
    }
    fn src(&mut self, s: &StrSrc) -> Option<()> {
        match s {
            StrSrc::Ram(p) => self.place(p, false),
            StrSrc::Lit(_) => Some(()),
            StrSrc::Char(e) => self.ex(e),
            StrSrc::Cat { tmp, parts } => {
                self.place(tmp, true)?;
                self.place(tmp, false)?;
                parts.iter().try_for_each(|p| self.src(p))
            }
        }
    }
    fn call(&mut self, f: FuncId, args: &[(Place, Ex)]) -> Option<()> {
        self.calls.insert(f);
        for (p, e) in args {
            self.place(p, true)?;
            self.ex(e)?;
        }
        Some(())
    }
    fn ex(&mut self, e: &Ex) -> Option<()> {
        match &e.k {
            ExK::Const(_) | ExK::FuncAddr(_) | ExK::FlashAddr(..) => Some(()),
            ExK::Load(p) => self.place(p, false),
            // The address escapes; whatever writes through it is a `ByRef` access, which is unknown.
            ExK::Addr(p) => self.place(p, false),
            ExK::Neg(x) | ExK::Com(x) | ExK::Conv(x) | ExK::NotB(x) | ExK::Abs(x) => self.ex(x),
            ExK::Bin(_, a, b) | ExK::Cmp(_, a, b) | ExK::AndAlso(a, b) | ExK::OrElse(a, b) => {
                self.ex(a)?;
                self.ex(b)
            }
            ExK::Call(f, args) => self.call(*f, args),
            ExK::StrEq(a, b) => {
                self.src(a)?;
                self.src(b)
            }
        }
    }
    /// A read-modify-write of `p` (`Inc`, a bit set, a loop variable).
    fn rmw(&mut self, p: &Place) -> Option<()> {
        self.place(p, true)?;
        self.place(p, false)
    }
    pub fn block(&mut self, body: &[S]) -> Option<()> {
        for s in body {
            match &s.st {
                St::Assign(p, e) => {
                    self.ex(e)?;
                    self.place(p, true)?;
                    // A part of a variable (a byte, a bit) keeps the rest of it.
                    self.place(p, false)?;
                }
                St::Add(p, _)
                | St::SetBit(p, _)
                | St::ToggleBit(p)
                | St::Clear(p)
                | St::ClearMem(p, _)
                | St::Direction { place: p, .. } => self.rmw(p)?,
                St::Copy { dst, src, .. } => {
                    self.place(src, false)?;
                    self.rmw(dst)?;
                }
                St::StrSet { dst, parts, .. } => {
                    parts.iter().try_for_each(|p| self.src(p))?;
                    self.rmw(dst)?;
                }
                St::Call(f, args) => self.call(*f, args)?,
                St::FlashSeekAt(e) => self.ex(e)?,
                St::Held(_, at) => at.iter().try_for_each(|(_, e)| self.ex(e))?,
                St::FlashSeek(_, _, e) => {
                    if let Some(e) = e {
                        self.ex(e)?;
                    }
                }
                St::If(arms, other) => {
                    for (c, b) in arms {
                        self.ex(c)?;
                        self.block(b)?;
                    }
                    self.block(other)?;
                }
                St::While(c, b) | St::Repeat(b, c) => {
                    self.ex(c)?;
                    self.block(b)?;
                }
                St::For { var, from, limit, body, .. } => {
                    self.ex(from)?;
                    self.ex(limit)?;
                    self.rmw(var)?;
                    self.block(body)?;
                }
                St::Count { counter, body, step, .. } => {
                    self.rmw(counter)?;
                    if let Some((p, _)) = step {
                        self.rmw(p)?;
                    }
                    self.block(body)?;
                }
                St::Asm(_) => return None,
                St::Save { items, body, .. } => {
                    for i in items {
                        match i {
                            SaveIt::Var(v) => {
                                self.writes.insert(*v);
                                self.reads.insert(*v);
                            }
                            SaveIt::Func(_) => return None,
                            SaveIt::Regs => {}
                        }
                    }
                    self.block(body)?;
                }
                St::DelayUs(e) | St::DelayMs(e) => self.ex(e)?,
                St::Break
                | St::Continue
                | St::Return
                | St::Goto(_)
                | St::GoSub(_)
                | St::SubRet
                | St::Label(_)
                | St::DelayCycles(_)
                | St::Inert(_)
                | St::Halt
                | St::Int { .. } => {}
            }
        }
        Some(())
    }
}

/// `INDFn`, `POSTINCn`, `POSTDECn`, `PREINCn`, `PLUSWn`: a register whose access reads or writes the RAM byte an FSR
/// points at.
pub fn indirect_sfr(name: &str) -> bool {
    let n = name.to_ascii_uppercase();
    ["INDF", "POSTINC", "POSTDEC", "PREINC", "PLUSW"]
        .iter()
        .any(|p| n.strip_prefix(p).is_some_and(|d| d.len() == 1 && d.as_bytes()[0].is_ascii_digit()))
}

/// Whether evaluating `e` reads memory through a pointer: a `ByRef` parameter or an indirect-access register (an
/// array element is a known object and does not count).
pub fn reads_through_pointer(e: &Ex) -> bool {
    let place = |p: &Place| {
        matches!(&p.base, Base::Ptr(_))
            || matches!(&p.base, Base::Abs { name, .. } if indirect_sfr(name))
            || p.sel().any(reads_through_pointer)
    };
    match &e.k {
        ExK::Const(_) | ExK::FuncAddr(_) | ExK::FlashAddr(..) => false,
        ExK::Load(p) | ExK::Addr(p) => place(p),
        ExK::Neg(x) | ExK::Com(x) | ExK::Conv(x) | ExK::NotB(x) | ExK::Abs(x) => reads_through_pointer(x),
        ExK::Bin(_, a, b) | ExK::Cmp(_, a, b) | ExK::AndAlso(a, b) | ExK::OrElse(a, b) => {
            reads_through_pointer(a) || reads_through_pointer(b)
        }
        ExK::Call(_, args) => args.iter().any(|(p, a)| place(p) || reads_through_pointer(a)),
        ExK::StrEq(..) => true,
    }
}

/// For each routine, everything it and the routines it calls may write and read, or `None` when
/// that is unknown for it or for anything it can reach (raw assembly, `ByRef` accesses).
pub fn routine_effects(p: &Program) -> Vec<Option<Effects>> {
    let direct: Vec<Option<Effects>> = p
        .funcs
        .iter()
        .map(|f| {
            // The routines in assembly touch the scratch registers alone (and `PRODH:PRODL`).
            if f.reg {
                return matches!(f.name.as_str(), "__fadd" | "__fmul" | "__fdiv" | "__fmulerr").then(Effects::default);
            }
            let mut e = Effects::default();
            e.block(&f.body)?;
            Some(e)
        })
        .collect();
    (0..direct.len())
        .map(|f| {
            let mut out = Effects::default();
            let mut seen = std::collections::BTreeSet::new();
            let mut todo = vec![f];
            while let Some(g) = todo.pop() {
                if !seen.insert(g) {
                    continue;
                }
                let d = direct.get(g)?.as_ref()?;
                out.writes.extend(d.writes.iter().copied());
                out.reads.extend(d.reads.iter().copied());
                todo.extend(d.calls.iter().copied());
            }
            Some(out)
        })
        .collect()
}

/// Whether the scalar `var` may be read before it is written on some path through `body`: the opposite of the
/// guarantee the entry clear of a local relies on. Conservative: raw assembly, a jump or label, a `Save` of it,
/// a partial write (a byte or bit of it) before a whole write, and any mention that is not a whole write count as a
/// read. With `after_exit` (the `Result`), leaving the routine before a whole write also counts as a read.
pub fn may_read_unset(body: &[S], var: VarId, bytes: u32, after_exit: bool) -> bool {
    if has_jump_target(body) {
        return true;
    }
    let mut set = false;
    let read = rbw_block(body, var, bytes, after_exit, &mut set);
    read || (after_exit && !set)
}

/// The whole of `var` (all `bytes` of it, no bit, no index): `w.Byte0 = k` writes only part of it.
fn whole_of(p: &Place, var: VarId, bytes: u32) -> bool {
    matches!(p.base, Base::Var(v) if v == var) && p.off == 0 && p.bit.is_none() && p.dbit.is_none() && p.idx.is_none() && p.bytes() == bytes
}

fn may_run_zero(from: &Ex, limit: &Ex, step: i64) -> bool {
    match (from.as_const(), limit.as_const()) {
        (Some(a), Some(b)) => {
            let (a, b) = (as_signed(a, from), as_signed(b, limit));
            if step > 0 { a > b } else { a < b }
        }
        _ => true,
    }
}

fn as_signed(v: u32, e: &Ex) -> i64 {
    if e.signed && e.w < 32 && v & (1 << (e.w - 1)) != 0 {
        v as i64 - (1i64 << e.w)
    } else if e.signed && e.w == 32 {
        v as i32 as i64
    } else {
        v as i64
    }
}

/// A `Break`/`Continue` that leaves (or restarts) the loop whose body is `b`: not those inside nested loops.
fn leaves_loop(b: &[S]) -> bool {
    b.iter().any(|s| match &s.st {
        St::Break | St::Continue => true,
        St::If(..) | St::Save { .. } => sub_blocks(&s.st).into_iter().any(leaves_loop),
        _ => false,
    })
}

/// Walks `body` in order with `set` (the variable is certainly written whole on every path so far); returns true
/// at the first possible read while it is not set.
fn rbw_block(body: &[S], var: VarId, bytes: u32, after_exit: bool, set: &mut bool) -> bool {
    let ex = |e: &Ex, set: bool| !set && e.touches(var, true);
    for s in body {
        match &s.st {
            St::Assign(p, e) => {
                if ex(e, *set) || p.sel().any(|i| ex(i, *set)) {
                    return true;
                }
                if whole_of(p, var, bytes) {
                    *set = true;
                } else if p.touches(var, true) && !*set {
                    return true;
                }
            }
            St::Clear(p) => {
                if whole_of(p, var, bytes) {
                    *set = true;
                } else if p.touches(var, true) && !*set {
                    return true;
                }
            }
            St::Add(p, _) | St::SetBit(p, _) | St::ToggleBit(p) | St::ClearMem(p, _) | St::Direction { place: p, .. } => {
                if p.touches(var, true) && !*set {
                    return true;
                }
            }
            St::Copy { dst, src, .. } => {
                if !*set && (dst.touches(var, true) || src.touches(var, true)) {
                    return true;
                }
            }
            St::StrSet { dst, parts, .. } => {
                if !*set && (dst.touches(var, true) || parts.iter().any(|p| p.touches(var, true))) {
                    return true;
                }
            }
            St::Call(_, args) => {
                if args.iter().any(|(p, e)| ex(e, *set) || (!*set && p.touches(var, true))) {
                    return true;
                }
            }
            St::FlashSeek(_, _, e) => {
                if e.as_ref().is_some_and(|e| ex(e, *set)) {
                    return true;
                }
            }
            St::FlashSeekAt(e) => {
                if ex(e, *set) {
                    return true;
                }
            }
            St::Held(_, at) => {
                if at.iter().any(|(_, e)| ex(e, *set)) {
                    return true;
                }
            }
            St::DelayUs(e) | St::DelayMs(e) => {
                if ex(e, *set) {
                    return true;
                }
            }
            St::If(arms, other) => {
                let before = *set;
                let mut all = true;
                for (c, b) in arms {
                    if ex(c, before) {
                        return true;
                    }
                    let mut s2 = before;
                    if rbw_block(b, var, bytes, after_exit, &mut s2) {
                        return true;
                    }
                    all &= s2;
                }
                let mut s2 = before;
                if rbw_block(other, var, bytes, after_exit, &mut s2) {
                    return true;
                }
                *set = before || (all && s2);
            }
            St::While(c, b) => {
                if ex(c, *set) {
                    return true;
                }
                let mut s2 = *set;
                if rbw_block(b, var, bytes, after_exit, &mut s2) {
                    return true;
                }
                // The test runs again after the body, with at least what was set before it; the body may not run at
                // all, so nothing it sets carries past the loop.
            }
            St::Repeat(b, c) => {
                let mut s2 = *set;
                if rbw_block(b, var, bytes, after_exit, &mut s2) {
                    return true;
                }
                let s2 = s2 && !leaves_loop(b);
                if ex(c, s2) {
                    return true;
                }
                *set = s2;
            }
            St::For { var: p, from, limit, step, body, .. } => {
                if ex(from, *set) || ex(limit, *set) {
                    return true;
                }
                if whole_of(p, var, bytes) {
                    *set = true;
                } else if p.touches(var, true) && !*set {
                    return true;
                }
                let mut s2 = *set;
                if rbw_block(body, var, bytes, after_exit, &mut s2) {
                    return true;
                }
                if !may_run_zero(from, limit, *step) && !leaves_loop(body) {
                    *set = s2;
                }
            }
            St::Count { counter, body, step, .. } => {
                if !*set && step.as_ref().is_some_and(|(p, _)| p.touches(var, true)) {
                    return true;
                }
                // The loop stores its count before anything else.
                if whole_of(counter, var, bytes) {
                    *set = true;
                } else if counter.touches(var, true) && !*set {
                    return true;
                }
                let mut s2 = *set;
                if rbw_block(body, var, bytes, after_exit, &mut s2) {
                    return true;
                }
                // `count` is 1 to 255: the body runs at least once.
                if !leaves_loop(body) {
                    *set = s2;
                }
            }
            St::Asm(_) => return true,
            St::Save { items, body, .. } => {
                if items.contains(&SaveIt::Var(var)) {
                    return true;
                }
                if rbw_block(body, var, bytes, after_exit, set) {
                    return true;
                }
            }
            St::Return => {
                if after_exit && !*set {
                    return true;
                }
            }
            St::Goto(_) | St::GoSub(_) | St::SubRet | St::Label(_) => return true,
            St::Break | St::Continue | St::DelayCycles(_) | St::Inert(_) | St::Halt | St::Int { .. } => {}
        }
    }
    false
}

/// Whether the address of `p` is the same each time it is worked out, so that `p = p op x` may work it out once.
pub fn steady_address(vars: &[Var], p: &Place) -> bool {
    p.sel().all(|x| reread_safe(vars, x)) && !matches!(p.base, Base::Ptr(v) if vars[v].volatile)
}

/// True when reading `e` twice gives the same value and does nothing else: no call, no `Volatile` variable, no
/// device register, no table read that advances TBLPTR. An operand that is not must be read once (the mask form of
/// `Min` / `Max` reads each operand twice).
pub fn reread_safe(vars: &[Var], e: &Ex) -> bool {
    let place_ok = |p: &Place| {
        let base = match &p.base {
            Base::Var(v) | Base::Ptr(v) => !vars[*v].volatile,
            Base::Flash(_) => true,
            Base::Abs { .. } | Base::FlashNext(_) => false,
        };
        base && p.idx.as_ref().is_none_or(|i| reread_safe(vars, i)) && p.dbit.as_ref().is_none_or(|i| reread_safe(vars, i))
    };
    match &e.k {
        ExK::Const(_) | ExK::FuncAddr(_) | ExK::FlashAddr(..) => true,
        ExK::Call(..) | ExK::StrEq(..) => false,
        ExK::Load(p) => place_ok(p),
        ExK::Addr(p) => p.sel().all(|i| reread_safe(vars, i)),
        ExK::Neg(x) | ExK::Com(x) | ExK::Conv(x) | ExK::NotB(x) | ExK::Abs(x) => reread_safe(vars, x),
        ExK::Bin(_, a, b) | ExK::Cmp(_, a, b) | ExK::AndAlso(a, b) | ExK::OrElse(a, b) => reread_safe(vars, a) && reread_safe(vars, b),
    }
}
