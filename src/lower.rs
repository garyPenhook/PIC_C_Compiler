//! Semantic analysis and lowering in one pass: the syntax tree is checked and written out as the back end's `Program`.
//!
//! Side effects inside expressions (`=`, `++`, `?:`, `,`, `&&`/`||` with a side effect on the right) are hoisted into
//! statements in sequence-point order; `Ex` stays free of them. What the compiler
//! does not support stops here with a diagnostic.

use crate::ctype::distinct;
use crate::ctype::Kind;
use crate::ctype::debug_type;
use crate::ast::*;
use crate::ctype::*;
use crate::vla::Count;
use crate::expr::{LVal, Val, wide_ty};
use crate::link::{Linkage, Linked, Links};
use crate::pp::Std;
use backend::diag::{Diagnostic, Diagnostics, Severity, Span};
use backend::ir::*;
use backend::types::Ty;
use std::collections::{HashMap, HashSet, VecDeque};
use std::rc::Rc;

pub struct Options {
    pub std: Std,
    /// Plain `char` is unsigned (the default of the target compiler, DIALECT.md).
    pub unsigned_char: bool,
    /// An undeclared name that is a device register names it.
    pub sfr_fallback: bool,
    /// Bytes of the pool the variable length arrays of the program are taken from.
    pub vla_size: u32,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Loc {
    Var(VarId),
    Flash(usize),
    Abs(u32, String),
    /// What the pointer variable points to (`Base::Ptr`): the variable holds a 16-bit data address.
    Deref(VarId),
    /// What a generic pointer variable (24 bits, `const T *`) points to: data or program memory, told by bit 23. Read only.
    DerefGen(VarId),
    /// A `const` object placed with `__at`: at that address of program memory (XC8 DS-50002737L 5.4.4.2), read with table
    /// reads. A use of it is `*(const T *)address` (`ident_lval`).
    Rom(u32),
    /// An `__eeprom` object: at that byte of data EEPROM, read and written by `eeprom_read` and `eeprom_write`.
    Eeprom(u32),
}

/// A pointer among variable arguments (`Lowerer::va_ptrs`).
#[derive(Clone)]
pub(crate) enum VaPtr {
    /// A call passed a pointer to `const`; `flash`: an address known to be in program memory; `literal`: that of a string
    /// literal, which can have a copy in RAM instead.
    Passed { flash: bool, literal: bool },
    /// `va_arg` takes a data pointer, of this type (its name).
    ReadData(String),
    /// `va_arg` takes a pointer to `const` (a generic pointer).
    ReadGeneric,
}

#[derive(Clone, Debug)]
pub(crate) struct Obj {
    pub ty: CTy,
    pub q: Quals,
    pub loc: Loc,
    /// A definition (not only an `extern` declaration) has been seen.
    pub defined: bool,
    /// The definition had an initialiser (a second one is an error).
    pub has_init: bool,
    /// A `__bit` object: the bit (and width 1) inside the byte `loc` names.
    pub bits: Option<(u8, u8)>,
    pub span: Span,
}

/// One scalar of an initialiser of a structure: where it goes, its type, and its value.
#[derive(Clone, Debug)]
pub(crate) struct Leaf {
    pub off: u32,
    pub ty: CTy,
    pub bits: Option<(u8, u8)>,
    pub slot: Slot,
    pub name: String,
    pub span: Span,
}

/// One scalar of an initialiser.
#[derive(Clone, Debug)]
pub(crate) enum Slot {
    Const(i128),
    /// Run where the declaration is (an automatic object only).
    Expr(Expr),
    /// A whole structure or union member given by an object or a call of that type (an automatic object only).
    Agg(Expr),
}

#[derive(Clone, Debug)]
pub(crate) enum Sym {
    Obj(Obj),
    Func(FuncId),
    Typedef(CTy, Quals),
    /// An enumeration constant: its value and its type, `int` unless C23 gives the enumeration a type of its own.
    EnumConst(i128, CTy),
    /// A `struct`, `union` or `enum` tag (the name is kept as `tag:<name>`, apart from ordinary names).
    Tag(CTy),
    /// Marks, under a key of its own, that a declaration in this scope was refused (see `refuse`).
    Refused,
}

#[derive(Clone)]
pub(crate) struct FuncInfo {
    pub name: String,
    pub ty: Rc<FnTy>,
    pub params: Vec<VarId>,
    pub result: Option<VarId>,
    /// A function that returns a structure or union gets a hidden last parameter: the address the result is copied to.
    pub ret_ptr: Option<VarId>,
    pub defined: bool,
    pub called: bool,
    pub span: Span,
    pub asm: String,
    /// The latest prototype any file gave; `ty` is the type as the file being lowered declares it.
    pub proto: Option<Rc<FnTy>>,
    /// The type of the definition and the source file it is in. For a plain `inline` one, of which every file that includes
    /// it has a copy: the definition's text (see `fingerprint`), and whether the file also made it an external one.
    pub def_ty: Option<Rc<FnTy>>,
    pub def_unit: usize,
    pub inline_def: Option<(String, bool)>,
    /// A variadic function: the hidden parameter its calls store their variable arguments in, one after the other with the
    /// default promotions (ADR 0006); as large as the most any call passes.
    pub va: Option<VarId>,
}

/// What `break` and `continue` mean at this point of the statement being lowered.
pub(crate) struct Breakable {
    pub switch: bool,
    /// Where `break` goes when it is a jump (always for a switch).
    pub brk: LabelId,
    /// Where `continue` goes when it is a jump; `None` means the loop's own `Continue` statement does it.
    pub cont: Option<LabelId>,
    /// How many scopes with a variable length array (`vla_save`) were open outside this statement.
    pub vla: usize,
}

/// A `goto` with variable length arrays in scope.
pub(crate) struct VmGoto {
    pub name: String,
    pub live: Vec<u32>,
    pub span: Span,
    /// Where the jump goes until the label has been seen and it is known which arrays it leaves; `None` when there are
    /// none to leave.
    pub stand_in: Option<LabelId>,
}

pub(crate) struct SwitchCtx {
    pub labels: VecDeque<LabelId>,
    /// How many variable length arrays were in scope at the `switch`.
    pub vm: usize,
}

/// The vector numbers (`None`: default) and table addresses one routine's `irq()` and `base()` give, each with its place.
type IrqVectors = (Vec<(Option<u32>, Span)>, Vec<(u32, Span)>);

pub struct Lower<'a> {
    pub(crate) dev: &'a devdesc::Device,
    pub(crate) opts: &'a Options,
    pub(crate) diags: &'a mut Diagnostics,
    pub(crate) scopes: Vec<HashMap<String, Sym>>,
    pub(crate) vars: Vec<Var>,
    /// The structures described to the debugger so far, by their number.
    pub(crate) debug_types: HashMap<usize, std::sync::Arc<backend::dwarf::DType>>,
    pub(crate) funcs: Vec<Option<Func>>,
    pub(crate) fsyms: Vec<FuncInfo>,
    pub(crate) flash: Vec<FlashObj>,
    /// String literals already placed in program memory, by content (index into `flash`).
    pub(crate) str_lits: std::collections::HashMap<Vec<u8>, usize>,
    /// The `__func__` arrays, by content, apart from the literals.
    pub(crate) func_names: std::collections::HashMap<Vec<u8>, usize>,
    /// The RAM copy of each string literal used as a pointer to non-`const` (by index into `flash`).
    pub(crate) lit_ram: HashMap<usize, VarId>,
    /// The temporaries of `?:` that may point into string literals, and into nothing else in program memory.
    pub(crate) lit_temps: HashMap<VarId, std::collections::BTreeSet<usize>>,
    /// The type each `enum` occurrence in the source defined or named (by `EnumSpec::id`).
    pub(crate) enum_types: std::collections::HashMap<usize, CTy>,
    /// Tags declared as `enum e : type;`, with the depth of the scope, until the enumeration is defined (C23).
    pub(crate) opaque_enums: std::collections::HashSet<String>,
    /// The `constexpr` objects (C23), by where they are declared: the type and the value, which for a floating type is
    /// its bits. A use of one is that constant.
    /// A call is the operand of a cast to `void`, which discards its result on purpose.
    pub(crate) deliberate: bool,
    pub(crate) attr_funcs: std::collections::HashMap<FuncId, Attrs>,
    /// The same for objects, by where they are declared.
    pub(crate) attr_objs: std::collections::HashMap<Span, Attrs>,
    pub(crate) constexprs: std::collections::HashMap<Span, (CTy, i128)>,
    /// The scalar members of each `constexpr` structure or array (C23), by where it is declared: byte offset, type, value.
    /// A member of a structure that is not listed is zero. `s.m` of such a structure is a constant (6.6); an element of an
    /// array is not.
    pub(crate) constexpr_aggs: std::collections::HashMap<Span, Vec<(u32, CTy, i128)>>,
    /// The type each `struct` or `union` occurrence in the source defined or named (by `AggSpec::id`).
    pub(crate) agg_types: std::collections::HashMap<usize, CTy>,
    /// Interrupt service routines: the function, the priority its `__interrupt` names and where it is defined.
    pub(crate) isrs: Vec<(FuncId, IsrPrio, Span)>,
    /// The vector numbers (`None`: default) and table addresses of the routines that give `irq()`.
    vectors: HashMap<FuncId, IrqVectors>,
    /// The dsPIC33: the interrupt source or trap an `irq(NAME)` gives a routine, which the code generator takes as its name.
    dspic_source: HashMap<FuncId, String>,
    /// Declaration specifiers (by span) with an `_Alignas` of 2 or more, which the dsPIC33 honours.
    even_specs: HashSet<Span>,
    even_vars: HashSet<VarId>,
    /// Functions whose address is taken, in the order it was first taken: the function pointer `k + 1` names `fn_ids[k]`.
    pub(crate) fn_ids: Vec<FuncId>,
    /// One dispatcher per signature called through a pointer: the type and the hidden function that does the call.
    pub(crate) dispatchers: Vec<(Rc<FnTy>, FuncId)>,
    /// The `#pragma` lines of the translation (`config` is read, the others are ignored as C99 6.10.6 allows).
    pub pragmas: Vec<(Span, String)>,
    /// How many of `pragmas` the first file, the first two, ... have.
    pub pragma_ends: Vec<usize>,
    /// The clock the program's `__delay_ms`/`__delay_us` calls were written for (`_XTAL_FREQ`), in Hz.
    pub(crate) clock_hz: Option<u64>,
    /// Objects placed with `__at` outside data memory (configuration words, ID locations, device ID): declared by the device
    /// header, not readable from C yet. Name -> address.
    pub(crate) off_data: std::collections::HashMap<String, u32>,
    pub(crate) next_agg: usize,
    pub(crate) label_names: Vec<String>,
    names: HashSet<String>,
    /// The number of the source file being lowered, the names with linkage the files share, the names this file declares
    /// `static`, and the file numbers of the compiler's own headers (see `link.rs`).
    pub(crate) unit: usize,
    pub(crate) links: Links,
    pub(crate) internal: HashSet<String>,
    /// Names a declaration of which was refused: that they are then without a definition is no second error.
    pub(crate) rejected: HashSet<String>,
    /// A `printf` call writes through `putch`; with only `sprintf`, `putch` is never reached and need not be defined.
    pub(crate) printf_to_putch: bool,
    /// A `sprintf`, or a `printf` whose count is used: the output needs its destination and its count.
    pub(crate) printf_buffered: bool,
    /// An `snprintf` was expanded: the output must stop at the size given.
    pub(crate) printf_bounded: bool,
    /// A `float` was given to a variadic function, so a `va_list` format may have to print one.
    pub(crate) va_float: bool,
    /// A plain decimal conversion of 16 bits, and of 32, is used: its table of powers of ten is needed.
    pub(crate) printf_decimal: [bool; 2],
    /// Structure and union types (by number) with a member that was refused.
    pub(crate) broken_aggs: HashSet<usize>,
    /// Structure and union types whose members are being read.
    defining: HashSet<usize>,
    /// Errors of structure, union and enumeration declarations (see `keep_errors`).
    declaration_errors: Vec<Diagnostic>,
    /// File-scope tentative definitions whose type was still incomplete (an array without a size, a structure or union not
    /// yet defined), to be settled at the end of the file.
    open_objects: Vec<(String, Span)>,
    /// Functions this file has declared without `inline`, or with `extern`.
    pub(crate) not_inline: HashSet<FuncId>,
    /// The functions this file declares `static`.
    pub(crate) internal_funcs: HashSet<String>,
    /// The `inline` function with external linkage whose body is being lowered, and where it is named; and what such bodies
    /// used that they may not if no declaration makes them external definitions (see `end_unit`).
    inline_body: Option<(FuncId, Span)>,
    inline_uses: std::cell::RefCell<Vec<(FuncId, String, Span)>>,
    /// A `static main`, taken when no file has an external one.
    pub(crate) static_main: Option<FuncId>,
    pub builtin_files: HashSet<u32>,
    /// The variadic functions whose string literal arguments are copied to RAM, found by lowering the program once before
    /// (`finish`).
    pub va_copy: HashSet<FuncId>,
    /// Constant tables that hold addresses stay in RAM: the program, lowered once before, may read one through a pointer
    /// that has lost its `const` (`tables_wanted_in_ram`).
    pub ram_tables: bool,
    /// The tables that are in program memory only because `ram_tables` is not set, by assembly name.
    moved_tables: Vec<String>,
    /// The lines of every `asm` statement.
    asm_lines: Vec<String>,
    /// The functions (`None`: an initialiser) that make a data pointer or a number of a pointer that may point into program
    /// memory.
    pub(crate) const_lost: HashSet<Option<FuncId>>,
    pub(crate) startup: Vec<S>,
    /// The addresses of variables that tables in program memory hold (`St::Held`), after the start-up code.
    held: Vec<S>,
    // the function being lowered
    pub(crate) cur: Vec<S>,
    pub(crate) fid: Option<FuncId>,
    pub(crate) ret_ty: CTy,
    pub(crate) result: Option<VarId>,
    pub(crate) ret_ptr: Option<VarId>,
    /// Every direct call: (the function it is in, the function called, where).
    pub(crate) call_edges: Vec<(FuncId, FuncId, Span)>,
    /// Pointers among variable arguments, checked once the whole program is lowered (`check_va_pointers`): a pointer to
    /// `const` passed to a function's `...`, and a `va_arg` that takes a data pointer. Undone with `call_edges`.
    pub(crate) va_ptrs: Vec<(FuncId, Span, VaPtr)>,
    /// The temporaries that hold `printf` arguments, (function, width, signed, object): one call is done with them when
    /// it ends, so the next one in the function uses them again.
    pub(crate) pf_temps: Vec<(Option<FuncId>, u8, bool, VarId)>,
    /// A call of a function that returns a 64-bit integer: the caller, the callee, and the hidden variable the callee writes
    /// its result to (made a global when the call is in a recursion cycle, so that the restore of the caller's variables after
    /// the call does not undo it).
    pub(crate) ll_results: Vec<(FuncId, FuncId, VarId)>,
    /// The structure a call that returns one has just stored its result in (see `call_lval`).
    pub(crate) agg_ret: Option<LVal>,
    pub(crate) labels: HashMap<String, (LabelId, Option<Span>)>,
    pub(crate) brk: Vec<Breakable>,
    pub(crate) switches: Vec<SwitchCtx>,
    pub(crate) span: Span,
    pub(crate) ntemp: u32,
    /// `__int24` appears in the source (`ir::Program::has_int24`).
    pub(crate) has_int24: bool,
    /// The tables of `flash` that are string literals.
    pub(crate) literals: HashSet<usize>,
    /// An array of elements of an odd size that hold a word was declared (`ir::Program::odd_elems`).
    odd_elems: bool,
    /// A pointer may hold the address of a core register (`ir::Program::core_pointers`).
    pub(crate) core_pointers: bool,
    /// Depth of the expression being lowered.
    pub(crate) rdepth: u32,
    pub(crate) failed: bool,
    /// The scopes being lowered, innermost last: the hidden variable that holds the pool position on entry, once one of
    /// them has declared a variable length array (see `vla.rs`).
    pub(crate) vla_save: Vec<Option<VarId>>,
    /// The variable length arrays in scope, by number; the labels of the function with the ones in scope there, and its
    /// `goto`s with theirs. No jump may enter the scope of one (C99 6.8.6.1p1, 6.8.4.2p2), and a `goto` that leaves the
    /// scope of one gives it back (`vla_gotos`).
    pub(crate) vm_live: Vec<u32>,
    pub(crate) vm_next: u32,
    pub(crate) vm_labels: HashMap<String, Vec<u32>>,
    pub(crate) vm_gotos: Vec<VmGoto>,
    /// For each array number, the hidden pointer variable that holds where it starts.
    pub(crate) vm_base: HashMap<u32, VarId>,
    /// Objects declared `register`: their address cannot be taken.
    pub(crate) register_vars: HashSet<VarId>,
    /// Set while the parameters of a function definition are resolved again on entry to it, to work out the sizes of their
    /// variably modified types.
    pub(crate) vm_eval: bool,
    /// Whether the declarator being resolved may have a run-time size (an automatic object); or is a parameter's.
    pub(crate) vla_allowed: bool,
    /// The declarator being resolved may have the type `__bit`: a file-scope object placed with `__at`.
    pub(crate) bit_allowed: bool,
    /// The bytes that hold `__bit` objects, eight to each, by (volatile, persistent): the byte in use and its next free bit.
    bit_bytes: HashMap<(bool, bool), (VarId, u8)>,
    /// The `__eeprom` objects: (name, first byte, bytes, whether an initialiser gave them).
    ee: Vec<(String, u32, Vec<u8>, bool)>,
    /// Where in EEPROM the objects the program reads or writes start.
    pub(crate) ee_used: HashSet<u32>,
    /// The declaration being resolved may be `__eeprom`.
    ee_allowed: bool,
    /// An `__eeprom` object was used where only an object in memory can be (`place_of`).
    pub(crate) ee_misuse: std::cell::Cell<Option<Span>>,
    /// The names of those objects, with the file of a `static` one.
    fixed_names: HashSet<(String, Option<usize>)>,
    /// The initialised `const` objects placed with `__at`: (name, address, bytes).
    fixed: Vec<(String, u32, Vec<u8>)>,
    /// The function being lowered returns `__bit`: only the lowest bit of its value is returned.
    ret_bit: bool,
    /// General-purpose RAM that objects placed with `__at` occupy (`Program::reserved`).
    pub(crate) at_ranges: Vec<(u32, u32)>,
    /// Objects declared `__persistent`, and objects given an initialiser, which are never persistent.
    pub(crate) asm_modules: Vec<(String, String)>,
    /// Every label an assembly module defines.
    module_labels: HashSet<String>,
    persistent: std::collections::HashSet<VarId>,
    initialised: std::collections::HashSet<VarId>,
    /// Temporaries that hold the address of a `const` object placed with `__at` (`Loc::Rom`): it is in program memory, so a
    /// read through one needs no test of bit 23.
    pub(crate) rom_ptrs: HashSet<VarId>,
    pub(crate) param_ctx: bool,
    /// The pool and the offset of its first free byte, made when the first variable length array is declared.
    pub(crate) vla_pool: Option<(VarId, VarId)>,
    /// Functions that declare one, for the check against interrupt routines.
    pub(crate) vla_funcs: Vec<(FuncId, Span)>,
}

/// A member to initialise: its type, byte offset, bit-field and name.
type Part = (CTy, u32, Option<(u8, u8)>, String);

/// One vector table being built: the routine of each vector, the default one and where the table was first named.
type TableUse = (Vec<Option<usize>>, Option<usize>, Span);

impl<'a> Lower<'a> {
    pub fn new(
        dev: &'a devdesc::Device,
        opts: &'a Options,
        diags: &'a mut Diagnostics,
    ) -> Lower<'a> {
        Lower {
            dev,
            opts,
            diags,
            scopes: vec![HashMap::new()],
            vars: Vec::new(),
            debug_types: HashMap::new(),
            funcs: Vec::new(),
            fsyms: Vec::new(),
            flash: Vec::new(),
            str_lits: std::collections::HashMap::new(),
            func_names: std::collections::HashMap::new(),
            lit_ram: HashMap::new(),
            lit_temps: HashMap::new(),
            enum_types: std::collections::HashMap::new(),
            opaque_enums: std::collections::HashSet::new(),
            constexprs: std::collections::HashMap::new(),
            constexpr_aggs: std::collections::HashMap::new(),
            attr_funcs: std::collections::HashMap::new(),
            deliberate: false,
            attr_objs: std::collections::HashMap::new(),
            agg_types: std::collections::HashMap::new(),
            isrs: Vec::new(),
            vectors: Default::default(),
            dspic_source: Default::default(),
            even_specs: Default::default(),
            even_vars: Default::default(),
            fn_ids: Vec::new(),
            dispatchers: Vec::new(),
            pragmas: Vec::new(),
            pragma_ends: Vec::new(),
            clock_hz: None,
            off_data: std::collections::HashMap::new(),
            next_agg: 0,
            label_names: Vec::new(),
            names: HashSet::new(),
            unit: 0,
            links: Links::default(),
            internal: HashSet::new(),
            rejected: HashSet::new(),
            printf_to_putch: false,
            printf_buffered: false,
            printf_bounded: false,
            va_float: false,
            printf_decimal: [false; 2],
            broken_aggs: HashSet::new(),
            defining: HashSet::new(),
            declaration_errors: Vec::new(),
            open_objects: Vec::new(),
            not_inline: HashSet::new(),
            internal_funcs: HashSet::new(),
            inline_body: None,
            inline_uses: Default::default(),
            static_main: None,
            builtin_files: HashSet::new(),
            startup: Vec::new(),
            held: Vec::new(),
            cur: Vec::new(),
            fid: None,
            ret_ty: CTy::Void,
            ret_ptr: None,
            call_edges: Vec::new(),
            va_ptrs: Vec::new(),
            pf_temps: Vec::new(),
            va_copy: HashSet::new(),
            ram_tables: false,
            moved_tables: Vec::new(),
            asm_lines: Vec::new(),
            const_lost: HashSet::new(),
            ll_results: Vec::new(),
            agg_ret: None,
            result: None,
            labels: HashMap::new(),
            brk: Vec::new(),
            switches: Vec::new(),
            span: Span::default(),
            ntemp: 0,
            has_int24: false,
            literals: Default::default(),
            odd_elems: false,
            core_pointers: false,
            rdepth: 0,
            failed: false,
            vla_save: Vec::new(),
            vm_live: Vec::new(),
            vm_next: 0,
            vm_labels: HashMap::new(),
            vm_gotos: Vec::new(),
            vm_base: HashMap::new(),
            register_vars: HashSet::new(),
            vm_eval: false,
            vla_allowed: false,
            bit_allowed: false,
            bit_bytes: HashMap::new(),
            ret_bit: false,
            fixed: Vec::new(),
            fixed_names: HashSet::new(),
            ee: Vec::new(),
            ee_allowed: false,
            ee_used: HashSet::new(),
            ee_misuse: Default::default(),
            rom_ptrs: HashSet::new(),
            at_ranges: Vec::new(),
            asm_modules: Vec::new(),
            module_labels: Default::default(),
            persistent: Default::default(),
            initialised: Default::default(),
            param_ctx: false,
            vla_pool: None,
            vla_funcs: Vec::new(),
        }
    }

    // ---- diagnostics and small helpers ----------------------------------------------------------

    pub(crate) fn err(&mut self, code: &'static str, span: Span, msg: impl Into<String>) {
        self.failed = true;
        self.diags.error(code, span, msg);
    }
    pub(crate) fn fail(&mut self) {
        self.failed = true;
    }
    /// Notes that a declaration of `name` in the current scope was refused.
    pub(crate) fn refuse(&mut self, name: &str) {
        self.rejected.insert(name.to_string());
        if self.lookup(name).is_none() {
            // under a key no C name has, so that only `refused` finds it; it ends with the scope
            self.define(&refused_key(name), Sym::Refused);
        }
    }

    /// Whether a declaration of `name` visible here was refused, so that finding it undeclared is no second error.
    pub(crate) fn refused(&mut self, name: &str) -> bool {
        let refused = self.lookup(&refused_key(name)).is_some() && self.diags.has_errors();
        if refused {
            self.fail();
        }
        refused
    }

    pub(crate) fn unsupported(&mut self, span: Span, what: &str) {
        self.failed = true;
        self.diags.error_with(
            "E-UNSUPPORTED",
            span,
            format!("{what} is not supported"),
        );
    }
    pub(crate) fn emit(&mut self, st: St) {
        self.cur.push(S {
            st,
            span: self.span,
        });
    }
    pub(crate) fn unique(&mut self, base: String) -> String {
        if self.names.insert(base.clone()) {
            return base;
        }
        let mut n = 2;
        loop {
            let t = format!("{base}_{n}");
            if self.names.insert(t.clone()) {
                return t;
            }
            n += 1;
        }
    }
    /// Runs `f` with an empty statement list and returns what it emitted.
    pub(crate) fn capture<T>(&mut self, f: impl FnOnce(&mut Self) -> T) -> (T, Vec<S>) {
        let saved = std::mem::take(&mut self.cur);
        let r = f(self);
        let got = std::mem::replace(&mut self.cur, saved);
        (r, got)
    }
    pub(crate) fn new_label(&mut self) -> LabelId {
        let n = self.label_names.len();
        let name = self.unique(format!("__CL{n}"));
        self.label_names.push(name);
        n
    }
    pub(crate) fn fasm(&self) -> String {
        self.fid.map_or("C_".into(), |f| self.fsyms[f].asm.clone())
    }
    pub(crate) fn new_var(
        &mut self,
        asm: String,
        name: &str,
        ty: &CTy,
        kind: VarKind,
        owner: Option<FuncId>,
        volatile: bool,
    ) -> VarId {
        let asm = self.unique(asm);
        let bytes = ty.size().unwrap_or(0);
        let volatile = volatile || ty.has_volatile_member();
        self.vars.push(Var {
            asm,
            name: name.to_string(),
            ty: ty.ir(),
            bytes,
            kind,
            owner,
            init: None,
            by_ref: false,
            volatile,
            persistent: false, even: false,
            static_in: None,
            ctype: debug_type(ty, &mut self.debug_types),
        });
        self.vars.len() - 1
    }
    /// A compiler temporary that holds an integer of `w` bits for the rest of the routine.
    pub(crate) fn temp(&mut self, w: u8, signed: bool) -> VarId {
        self.ntemp += 1;
        let asm = format!("{}__T{}", self.fasm(), self.ntemp);
        let ty = CTy::Int(w, signed, Kind::Std);
        self.new_var(asm, "(temporary)", &ty, VarKind::Hidden, self.fid, false)
    }

    // ---- scopes ---------------------------------------------------------------------------------

    pub(crate) fn lookup(&self, name: &str) -> Option<&Sym> {
        let (depth, sym) = self.scopes.iter().enumerate().rev().find_map(|(i, s)| s.get(name).map(|sym| (i, sym)))?;
        if let Some((id, span)) = self.inline_body {
            let internal = match sym {
                Sym::Func(_) => self.internal_funcs.contains(name),
                // the file scope's object of the name, also where a block's `extern` declares it again
                Sym::Obj(o) => {
                    self.internal.contains(name) && (depth == 0 || matches!(self.scopes[0].get(name), Some(Sym::Obj(g)) if g.loc == o.loc))
                }
                _ => false,
            };
            if internal {
                self.note_inline_use(id, name, span);
            }
        }
        Some(sym)
    }
    fn note_inline_use(&self, id: FuncId, name: &str, span: Span) {
        let mut uses = self.inline_uses.borrow_mut();
        if !uses.iter().any(|(i, n, _)| *i == id && n == name) {
            uses.push((id, name.to_string(), span));
        }
    }
    /// Whether the innermost block declares `name` without linkage (C99 6.2.2): a typedef, an enumeration constant, or an
    /// object of its own, which is one that is neither the file scope's object of the name nor the program's.
    fn declared_unlinked_here(&mut self, name: &str) -> bool {
        let program = self.links.get(Linkage::External, name);
        match self.scopes.last().and_then(|s| s.get(name)) {
            Some(Sym::Typedef(..) | Sym::EnumConst(..)) => true,
            Some(Sym::Obj(o)) => {
                let same = |g: &Obj| g.loc == o.loc && g.bits == o.bits;
                !matches!(self.scopes[0].get(name), Some(Sym::Obj(g)) if same(g))
                    && !matches!(&program, Some(Linked::Obj(g, _)) if same(g))
            }
            _ => false,
        }
    }
    pub(crate) fn define(&mut self, name: &str, sym: Sym) {
        self.scopes
            .last_mut()
            .unwrap()
            .insert(name.to_string(), sym);
    }

    // ---- types ----------------------------------------------------------------------------------

    /// `_Alignas` (C11 6.7.5). Every type here has alignment 1, so a request for 0 or 1, or for the alignment of a type, changes
    /// nothing. A larger power of two is an extended alignment, which the data layout does not support (C11 6.2.8p4 lets an
    /// implementation refuse it), so it is an error and the object is never placed unaligned.
    fn check_align(&mut self, spec: &DeclSpec) {
        // the dsPIC33 puts what is two bytes or more on an even address, so a request of 2, or for the alignment of such
        // a type, is one it can keep for any object
        let word = self.dev.device.family == "dspic33";
        for a in &spec.align {
            match a {
                AlignAs::Type(t, _) => {
                    if let Some(ty) = self.type_name(t)
                        && ty.align(word) > 1
                    {
                        self.even_specs.insert(spec.span);
                    }
                }
                AlignAs::Expr(e, sp) => {
                    let Some(v) = self.const_expr(e) else {
                        continue;
                    };
                    let n = v.k.unwrap_or(0);
                    if n < 0 || n > 1 && n & (n - 1) != 0 {
                        self.err(
                            "E-ALIGN",
                            e.span,
                            format!("{n} is not a valid alignment: it must be zero or a power of two"),
                        );
                    } else if n == 2 && word {
                        self.even_specs.insert(spec.span);
                    } else if n > 1 {
                        let d = self.diags.error_with(
                            "E-UNSUPPORTED",
                            *sp,
                            format!("_Alignas({n}) is not supported: this target aligns {}, and data is placed at the next free address", if word { "to 2 bytes at most" } else { "nothing" }),
                        );
                        d.help(if word { "an alignment of 0, 1 or 2 is accepted; so is the alignment of a type" } else { "an alignment of 0 or 1 is accepted; so is the alignment of a type, which is always 1" });
                        self.failed = true;
                    }
                }
            }
        }
    }

    pub(crate) fn base_type(&mut self, spec: &DeclSpec) -> Option<(CTy, Quals)> {
        // a refused alignment is an error, but the declaration still stands, so that its names are known further on
        self.check_align(spec);
        let sp = spec.span;
        if let Some(at) = spec.eeprom.filter(|_| !std::mem::take(&mut self.ee_allowed)) {
            self.err("E-UNSUPPORTED", at, "'__eeprom' qualifies only a file-scope or 'static' object, not a parameter, a member, a type name, a pointer or a function");
        }
        let ty = match &spec.base {
            BaseTy::Void => CTy::Void,
            BaseTy::Bool => CTy::Bool,
            BaseTy::Char(None) => CTy::plain_char(!self.opts.unsigned_char),
            BaseTy::Char(Some(s)) => CTy::Int(8, *s, Kind::Std),
            BaseTy::Short(s) => CTy::Int(16, *s, Kind::Short),
            BaseTy::Int(s) => CTy::Int(16, *s, Kind::Std),
            BaseTy::Long(s) => CTy::Int(32, *s, Kind::Std),
            BaseTy::Int24(s) => {
                // the generated device header declares its 24-bit registers with it: only the program's own use counts
                if !self.builtin_files.contains(&sp.file) {
                    self.has_int24 = true;
                }
                CTy::Int(24, *s, Kind::Std)
            }
            // a `__bit` object is a one-bit unsigned field of the byte `__at` names: it reads as 0 or 1, and a value stored in
            // it keeps its lowest bit (XC8 DS-50002737L 5.3.2.1), where a `_Bool` would keep whether it is zero
            BaseTy::Bit => {
                if !std::mem::take(&mut self.bit_allowed) {
                    let d = self.diags.error_with(
                        "E-UNSUPPORTED",
                        sp,
                        "'__bit' is the type of a file-scope or 'static' object, or what a function returns",
                    );
                    d.help("it cannot be a parameter, an automatic variable, an array, a member or what a pointer points to; 'unsigned char' can");
                    self.failed = true;
                    return None;
                }
                CTy::Int(8, false, Kind::Std)
            }
            BaseTy::LongLong(sg) => CTy::ll(*sg),
            BaseTy::Complex(k) => CTy::complex(*k),
            BaseTy::Nullptr => CTy::nullptr_t(),
            BaseTy::Float => CTy::Float(Kind::Std),
            BaseTy::Double => CTy::Float(Kind::Double),
            BaseTy::LongDouble => CTy::Float(Kind::LongDouble),
            BaseTy::Typedef(n) => match self.lookup(n) {
                Some(Sym::Typedef(t, q)) => {
                    let (t, q) = (t.clone(), *q);
                    return Some((
                        t,
                        Quals {
                            is_const: q.is_const || spec.quals.is_const,
                            is_volatile: q.is_volatile || spec.quals.is_volatile,
                            is_restrict: false,
                            space: if q.space == Space::Any { spec.quals.space } else { q.space },
                        },
                    ));
                }
                _ => {
                    if self.refused(n) {
                        return None;
                    }
                    self.err("E-TYPE", sp, format!("'{n}' is not a type"));
                    return None;
                }
            },
            BaseTy::BitInt(w, signed) => {
                let TypeofArg::Expr(e) = &**w else { unreachable!() };
                let n = self.const_expr(e).and_then(|c| c.k)?;
                let min = if *signed { 2 } else { 1 };
                if n < min {
                    self.err("E-CONST", sp, format!("the width of a '_BitInt' is at least {min} here, not {n}"));
                    return None;
                }
                if n > i128::from(BITINT_MAX) {
                    self.err(
                        "E-UNSUPPORTED",
                        sp,
                        format!("'_BitInt({n})' is wider than {BITINT_MAX} bits, the most this compiler has (BITINT_MAXWIDTH)"),
                    );
                    return None;
                }
                CTy::BitInt(n as u8, *signed)
            }
            BaseTy::Infer => {
                self.err("E-DECL", sp, "'auto' with no type needs an initialiser to take its type from, in a declaration of one name");
                return None;
            }
            BaseTy::Typeof(a, unqual) => {
                let (ty, q) = self.typeof_type(a, *unqual, sp)?;
                return Some((
                    ty,
                    Quals {
                        is_const: q.is_const || spec.quals.is_const,
                        is_volatile: q.is_volatile || spec.quals.is_volatile,
                        is_restrict: false,
                        space: if q.space == Space::Any { spec.quals.space } else { q.space },
                    },
                ));
            }
            BaseTy::Enum(e) => {
                let ty = self.enum_type(e)?;
                return Some((ty, spec.quals));
            }
            BaseTy::Agg(a) => {
                let ty = self.agg_type(a)?;
                return Some((ty, spec.quals));
            }
        };
        Some((ty, spec.quals))
    }

    /// The type of a `struct` or `union` specifier. A definition enters its tag (before the members are read, so the body
    /// can point to its own type) and fills in the members; a reference finds the tag, or declares an incomplete type.
    fn agg_type(&mut self, a: &AggSpec) -> Option<CTy> {
        let from = self.diags.items.len();
        let ty = self.agg_type_here(a);
        self.keep_errors(from);
        ty
    }

    fn agg_type_here(&mut self, a: &AggSpec) -> Option<CTy> {
        if let Some(t) = self.agg_types.get(&a.id) {
            return Some(t.clone());
        }
        let key = a.tag.as_ref().map(|t| format!("tag:{t}"));
        let kind = if a.is_union { "union" } else { "struct" };
        let tag = a.tag.as_deref().unwrap_or("");
        let found = match &key {
            Some(k) => {
                let sym = if a.body.is_some() {
                    self.scopes.last().and_then(|s| s.get(k)).cloned()
                } else {
                    self.lookup(k).cloned()
                };
                match sym {
                    Some(Sym::Tag(CTy::Agg(t))) => Some(t),
                    Some(Sym::Tag(_)) => {
                        self.err(
                            "E-TYPE",
                            a.span,
                            format!("'{tag}' is already used as a different kind of tag"),
                        );
                        return None;
                    }
                    _ => None,
                }
            }
            None => None,
        };
        if let Some(t) = &found
            && t.is_union != a.is_union
        {
            self.err(
                "E-TYPE",
                a.span,
                format!(
                    "'{tag}' is a {}, not a {kind}",
                    if t.is_union { "union" } else { "struct" }
                ),
            );
            return None;
        }
        let rc = match found {
            Some(t) => t,
            None => {
                let t = Rc::new(AggTy {
                    id: self.next_agg,
                    is_union: a.is_union,
                    tag: a.tag.clone(),
                    def: std::cell::RefCell::new(None),
                    ll: None,
                    complex: None,
                    nullptr: false,
                });
                self.next_agg += 1;
                if let Some(k) = &key {
                    self.define(k, Sym::Tag(CTy::Agg(t.clone())));
                }
                t
            }
        };
        let ty = CTy::Agg(rc.clone());
        self.agg_types.insert(a.id, ty.clone());
        let Some(body) = &a.body else { return Some(ty) };
        // C23 (6.7.3.4): a definition of the same tag again, with the same members, declares the same type. It is laid out
        // as a type of its own, and compared with the first when it is done
        let mut redef = None;
        let (rc, ty) = if self.opts.std == Std::C23 && rc.def.borrow().is_some() && !self.defining.contains(&rc.id) {
            let fresh = Rc::new(AggTy {
                id: self.next_agg,
                is_union: a.is_union,
                tag: a.tag.clone(),
                def: std::cell::RefCell::new(None),
                ll: None,
                complex: None,
                nullptr: false,
            });
            self.next_agg += 1;
            redef = Some(ty.clone());
            (fresh.clone(), CTy::Agg(fresh))
        } else {
            (rc, ty)
        };
        if redef.is_none() && (rc.def.borrow().is_some() || self.defining.contains(&rc.id)) {
            self.err(
                "E-DECL",
                a.span,
                format!("the {kind} '{tag}' is already defined"),
            );
            return None;
        }
        let mut members: Vec<Member> = Vec::new();
        let (mut off, mut size) = (0u32, 0u32);
        // the byte that holds the bit-fields being laid out and the bits of it already taken
        let mut unit: Option<(u32, u8)> = None;
        let mut has_union = a.is_union;
        self.defining.insert(rc.id);
        // a member that is refused is left out and the others are laid out, so that the type is not also "incomplete"
        // an anonymous structure or union after the array counts: the array would not be last
        let last = body.len().checked_sub(1);
        for (mi, md) in body.iter().enumerate() {
            self.refuse_persistent(&md.spec, "a member");
            if md.items.is_empty() {
                // an anonymous structure or union: its members are the enclosing type's
                let added = (|| {
                    let (mty, mq) = self.base_type(&md.spec)?;
                    match &mty {
                        CTy::Agg(inner) if inner.tag.is_none() => {}
                        _ => {
                            self.err("E-DECL", md.span, "this declaration declares no member");
                            return None;
                        }
                    }
                    unit = None;
                    self.add_member(
                        &mut members,
                        &mut off,
                        &mut size,
                        &mut has_union,
                        a.is_union,
                        None,
                        mty,
                        mq,
                        md.span,
                    )
                })();
                if added.is_none() {
                    self.member_refused(&rc, md.span);
                }
                continue;
            }
            for (ii, item) in md.items.iter().enumerate() {
                let is_last = Some(mi) == last && ii + 1 == md.items.len();
                let added = (|| {
                    if let Some(bits) = &item.bits {
                        return self.add_bitfield(
                            &mut members,
                            &mut off,
                            &mut size,
                            &mut unit,
                            a.is_union,
                            md,
                            item,
                            bits,
                        );
                    }
                    let Some((name, nspan)) = item.decl.name.clone() else {
                        self.err("E-DECL", md.span, "a member needs a name");
                        return None;
                    };
                    let (mty, mq) = self.resolve(&md.spec, &item.decl)?;
                    if members
                        .iter()
                        .any(|m| m.name.as_deref() == Some(name.as_str()))
                    {
                        self.err("E-DECL", nspan, format!("duplicate member '{name}'"));
                        return None;
                    }
                    unit = None;
                    if let CTy::Array(_, Len::Unknown) = mty {
                        // C99 6.7.2.1p16: the last member of a structure with another member may be an array without a
                        // size; it starts where the structure ends and adds nothing to its size
                        if a.is_union || !is_last || members.is_empty() {
                            self.err(
                                "E-TYPE",
                                nspan,
                                format!("the array '{name}' has no size: only the last member of a structure with other members may be a flexible array member"),
                            );
                            return None;
                        }
                        let off = off.next_multiple_of(mty.align(self.dev.device.family == "dspic33"));
                        members.push(Member {
                            name: Some(name),
                            ty: mty,
                            q: mq,
                            off,
                            bits: None,
                        });
                        return Some(());
                    }
                    self.add_member(
                        &mut members,
                        &mut off,
                        &mut size,
                        &mut has_union,
                        a.is_union,
                        Some(name),
                        mty,
                        mq,
                        nspan,
                    )
                })();
                if added.is_none() {
                    self.member_refused(&rc, md.span);
                }
            }
        }
        for (e, m, s) in &a.asserts {
            self.static_assert(e, m, *s);
        }
        self.defining.remove(&rc.id);
        // a type that holds a broken one is broken: settled here, once, so that asking never walks the members
        if members.iter().any(|m| self.is_broken(&m.ty)) {
            self.broken_aggs.insert(rc.id);
        }
        if size > 0xFFFF {
            self.err(
                "E-TYPE",
                a.span,
                format!("the {kind} '{tag}' is larger than 65535 bytes"),
            );
            return None;
        }
        let flexible = members.iter().any(|m| matches!(m.ty, CTy::Array(_, Len::Unknown)))
            || a.is_union && members.iter().any(|m| m.ty.has_flexible());
        // the bytes of a pointer in a union may be written as a number
        self.core_pointers |= a.is_union && members.len() > 1 && members.iter().any(|m| m.ty.holds_pointer());
        // the dsPIC33 aligns a member of two bytes or more to an even address, and a structure's size is a multiple of its
        // alignment, as XC-DSC lays it out
        let word = self.dev.device.family == "dspic33";
        let align = members.iter().filter(|m| m.bits.is_none()).map(|m| m.ty.align(word)).max().unwrap_or(1);
        let size = size.next_multiple_of(align);
        *rc.def.borrow_mut() = Some(AggDef {
            size,
            members,
            has_union,
            flexible,
            align,
        });
        if let Some(first) = redef {
            if !compatible(&first, &ty) {
                self.err("E-DECL", a.span, format!("the {kind} '{tag}' is already defined, and with other members"));
                return None;
            }
            self.agg_types.insert(a.id, first.clone());
            return Some(first);
        }
        self.complete_objects(&ty);
        Some(ty)
    }

    /// A member of `t` was refused: that it is then not found is no second error.
    fn member_refused(&mut self, t: &AggTy, span: Span) {
        // the member is missing from the layout, so there must be an error that stops the compilation
        if !self.diags.has_errors() {
            self.err("E-TYPE", span, "this member cannot be compiled");
        }
        self.failed = true;
        self.broken_aggs.insert(t.id);
    }

    /// Whether `ty` is, or holds, a structure or union with a refused member.
    pub(crate) fn is_broken(&self, ty: &CTy) -> bool {
        matches!(ty.base_elem(), CTy::Agg(t) if self.broken_aggs.contains(&t.id))
    }

    /// A structure or union was just defined: the variables of the file-scope objects declared while it was incomplete get
    /// their size now, so that the code that follows sees them as it would had the definition come first.
    fn complete_objects(&mut self, ty: &CTy) {
        for sym in self.scopes[0].values() {
            if let Sym::Obj(o) = sym
                && o.ty == *ty
                && let Loc::Var(v) = o.loc
            {
                self.vars[v].ty = ty.ir();
                self.vars[v].ctype = debug_type(ty, &mut self.debug_types);
                self.vars[v].bytes = ty.size().unwrap_or(0);
                self.vars[v].volatile |= o.q.is_volatile || ty.has_union() || ty.has_volatile_member();
            }
        }
    }

    /// A bit-field (XC8, DS-50002737L 5.3.5.2 and 11.10, for those of up to 8 bits): taken from the low bit of a byte upwards,
    /// never across a byte, so one that does not fit in what is left of the byte starts the next one. A wider field (ADR
    /// 0012) starts a byte and takes as many as it needs; what it leaves of its last byte is there for the next field. A field
    /// of plain `int` is unsigned; any other has the signedness of its type (`signed int`, `signed char`, `short`, `long`, a
    /// typedef name are signed; an enumerated type is signed only when it has a negative constant). A width of 0 ends the byte; a field without a name takes its bits and
    /// is no member. The member's type is that of the field, `char` for one of up to 8 bits.
    #[allow(clippy::too_many_arguments)]
    fn add_bitfield(
        &mut self,
        members: &mut Vec<Member>,
        off: &mut u32,
        size: &mut u32,
        unit: &mut Option<(u32, u8)>,
        union: bool,
        md: &MemberDecl,
        item: &MemberItem,
        bits: &Expr,
    ) -> Option<()> {
        let (mty, mq) = self.resolve(&md.spec, &item.decl)?;
        // a `_BitInt(N)` field (C23 6.7.3.2) is at most N bits wide, and a read of it is a `_BitInt` of its own width
        let bit_int = matches!(mty, CTy::BitInt(..));
        if !mty.is_integer() && !bit_int {
            self.err(
                "E-TYPE",
                md.span,
                format!("a bit-field has an integer type, not '{}'", mty.name()),
            );
            return None;
        }
        let k = self.const_expr(bits)?.k?;
        let name = item.decl.name.clone();
        let most = mty.value_width();
        if k < 0 || k > i128::from(most) {
            self.err(
                "E-TYPE",
                bits.span,
                format!(
                    "a bit-field of {k} bits does not fit its type '{}': at most {most}, and not negative",
                    mty.name()
                ),
            );
            return None;
        }
        // plain `int` is unsigned (C99 6.7.2p5 leaves it open); every other type keeps its signedness
        let signed = mty.signed() && (md.spec.signed_kw || !matches!(md.spec.base, BaseTy::Int(_)));
        if mty == CTy::Bool && k > 1 {
            self.err("E-TYPE", bits.span, "a _Bool bit-field is one bit wide");
            return None;
        }
        if k == 0 {
            if let Some((_, nspan)) = &name {
                self.err(
                    "E-TYPE",
                    *nspan,
                    "a bit-field with a name has at least one bit",
                );
                return None;
            }
            *unit = None;
            return Some(());
        }
        let w = k as u8;
        let bytes = u32::from(w).div_ceil(8);
        let (at, shift) = if union {
            *size = (*size).max(bytes);
            (0, 0)
        } else {
            match *unit {
                Some((o, used)) if used + w <= 8 => {
                    *unit = Some((o, used + w));
                    (o, used)
                }
                _ => {
                    // the bits a wide field leaves in its last byte are open to the next field
                    *unit = Some((*off + bytes - 1, (w - 1) % 8 + 1));
                    *off += bytes;
                    *size = *off;
                    (*off - bytes, 0)
                }
            }
        };
        if let Some((n, nspan)) = name {
            if members
                .iter()
                .any(|m| m.name.as_deref() == Some(n.as_str()))
            {
                self.err("E-DECL", nspan, format!("duplicate member '{n}'"));
                return None;
            }
            let ty = if bit_int {
                CTy::BitInt(w, mty.signed())
            } else if mty == CTy::Bool {
                CTy::Bool
            } else if w <= 8 {
                CTy::Int(8, signed, Kind::Std)
            } else {
                CTy::Int(most, signed, Kind::Std)
            };
            members.push(Member {
                name: Some(n),
                ty,
                q: mq,
                off: at,
                bits: Some((shift, w)),
            });
        }
        Some(())
    }

    #[allow(clippy::too_many_arguments)]
    fn add_member(
        &mut self,
        members: &mut Vec<Member>,
        off: &mut u32,
        size: &mut u32,
        has_union: &mut bool,
        union: bool,
        name: Option<String>,
        ty: CTy,
        q: Quals,
        span: Span,
    ) -> Option<()> {
        if matches!(ty, CTy::Func(_) | CTy::Void) {
            self.err(
                "E-TYPE",
                span,
                format!("a member cannot have type '{}'", ty.name()),
            );
            return None;
        }
        if ty.is_vm() {
            self.err("E-VLA", span, "a member cannot have a variably modified type");
            return None;
        }
        let Some(sz) = ty.size() else {
            self.err(
                "E-TYPE",
                span,
                format!("the member has incomplete type '{}'", ty.name()),
            );
            return None;
        };
        if !union && ty.has_flexible() {
            self.err(
                "E-TYPE",
                span,
                format!("'{}' ends in a flexible array member, so it cannot be a member of a structure", ty.name()),
            );
            return None;
        }
        *has_union |= ty.has_union();
        if !union {
            *off = (*off).next_multiple_of(ty.align(self.dev.device.family == "dspic33"));
        }
        let at = if union { 0 } else { *off };
        members.push(Member {
            name,
            ty,
            q,
            off: at,
            bits: None,
        });
        if union {
            *size = (*size).max(sz);
        } else {
            *off += sz;
            *size = *off;
        }
        Some(())
    }

    /// The type of an `enum` specifier: a definition enters its constants and tag once, a reference finds the tag.
    /// As in XC8 (DS-50002737L 11.10) the type is `char` when the values fit, otherwise `int`; it is signed when
    /// any value is negative.
    fn enum_type(&mut self, e: &EnumSpec) -> Option<CTy> {
        let from = self.diags.items.len();
        let ty = self.enum_type_here(e);
        self.keep_errors(from);
        ty
    }

    fn enum_type_here(&mut self, e: &EnumSpec) -> Option<CTy> {
        if let Some(t) = self.enum_types.get(&e.id) {
            return Some(t.clone());
        }
        let c23 = self.opts.std == Std::C23;
        let tag_key = e.tag.as_ref().map(|t| format!("tag:{t}"));
        // C23 6.7.3.3: the underlying type, an integer type that is not an enumeration
        let fixed = match &e.fixed {
            Some(t) => {
                let (ty, _) = self.resolve(&t.spec, &t.decl)?;
                if !matches!(ty, CTy::Int(..)) {
                    self.err("E-TYPE", e.span, "the underlying type of an enumeration is an integer type");
                    return None;
                }
                Some(ty)
            }
            None => None,
        };
        let opaque_key = tag_key.as_ref().map(|k| format!("{}:{k}", self.scopes.len()));
        let Some(body) = &e.body else {
            let key = tag_key?;
            if let Some(f) = fixed {
                // `enum e : type;` declares the type, to be defined later
                match self.scopes.last().and_then(|s| s.get(&key)).cloned() {
                    Some(Sym::Tag(t)) if t == f => {}
                    Some(_) => {
                        self.err("E-TYPE", e.span, format!("'{}' is declared with another type", e.tag.as_deref().unwrap_or("")));
                        return None;
                    }
                    None => {
                        self.define(&key, Sym::Tag(f.clone()));
                        self.opaque_enums.extend(opaque_key);
                    }
                }
                self.enum_types.insert(e.id, f.clone());
                return Some(f);
            }
            return match self.lookup(&key) {
                Some(Sym::Tag(t @ CTy::Int(..))) => Some(t.clone()),
                Some(Sym::Tag(_)) => {
                    self.err(
                        "E-TYPE",
                        e.span,
                        format!("'{}' is not an enumeration", e.tag.as_deref().unwrap_or("")),
                    );
                    None
                }
                _ => {
                    self.err(
                        "E-TYPE",
                        e.span,
                        format!(
                            "the enumeration '{}' is not defined",
                            e.tag.as_deref().unwrap_or("")
                        ),
                    );
                    None
                }
            };
        };
        if let Some(k) = &tag_key
            && self.scopes.last().is_some_and(|s| s.contains_key(k))
        {
            // a tag declared with its type may be defined once, with the same type
            let was_opaque = opaque_key.as_ref().is_some_and(|o| self.opaque_enums.remove(o));
            let same = was_opaque
                && matches!((self.scopes.last().and_then(|s| s.get(k)), &fixed), (Some(Sym::Tag(t)), Some(f)) if t == f);
            if !same {
                self.err(
                    "E-DECL",
                    e.span,
                    format!(
                        "the tag '{}' is already defined in this scope",
                        e.tag.as_deref().unwrap_or("")
                    ),
                );
                return None;
            }
        }
        // without a type of its own, an enumeration's constants are `int`, and in C23 a value beyond 16 bits gives them,
        // and the enumeration, a 32-bit type (6.7.3.3p15)
        let limit = if c23 { i128::from(u32::MAX) } else { i128::from(i32::MAX) };
        let mut next: i128 = 0;
        let (mut lo, mut hi) = (0i128, 0i128);
        let mut names: Vec<(String, i128)> = Vec::new();
        for item in body {
            // a refused value or name is an error, but the other enumerators are still declared
            if let Some(v) = &item.value {
                match self.const_expr(v).and_then(|c| c.k) {
                    Some(k) => next = k,
                    None if self.diags.has_errors() => self.failed = true,
                    None => return None,
                }
            }
            let fits = match &fixed {
                Some(CTy::Int(w, sg, _)) => {
                    let (min, max) = if *sg { (-(1i128 << (w - 1)), (1i128 << (w - 1)) - 1) } else { (0, (1i128 << w) - 1) };
                    (min..=max).contains(&next)
                }
                _ => next >= i128::from(i32::MIN) && next <= limit,
            };
            if !fits {
                self.err(
                    "E-CONST",
                    item.span,
                    match &fixed {
                        Some(_) => format!("the value {next} of '{}' does not fit the type of the enumeration", item.name),
                        None => format!("the value {next} of '{}' does not fit an int", item.name),
                    },
                );
                next = 0;
            }
            if self
                .scopes
                .last()
                .is_some_and(|s| s.contains_key(&item.name))
            {
                self.err(
                    "E-DECL",
                    item.span,
                    format!("'{}' is already declared in this scope", item.name),
                );
                continue;
            }
            // later enumerators may use this one
            self.define(&item.name, Sym::EnumConst(next, fixed.clone().unwrap_or(INT)));
            names.push((item.name.clone(), next));
            lo = lo.min(next);
            hi = hi.max(next);
            next += 1;
        }
        let signed = lo < 0;
        let wide = lo < -0x8000 || hi > 0xFFFF || signed && hi > 0x7FFF;
        let ty = if let Some(f) = fixed {
            f
        } else if signed && lo >= -128 && hi <= 127 || !signed && hi <= 255 {
            CTy::Int(8, signed, Kind::Std)
        } else if wide && c23 {
            let ty = CTy::Int(32, signed, Kind::Std);
            for (n, k) in &names {
                self.define(n, Sym::EnumConst(*k, ty.clone()));
            }
            ty
        } else {
            if wide {
                self.diags.warn(
                    "W-OVERFLOW",
                    e.span,
                    "an enumeration value does not fit 16 bits and is truncated",
                );
            }
            CTy::Int(16, signed, Kind::Std)
        };
        if let Some(k) = tag_key {
            self.define(&k, Sym::Tag(ty.clone()));
        }
        self.enum_types.insert(e.id, ty.clone());
        Some(ty)
    }

    /// The type a declarator gives to `base`.
    pub(crate) fn derive_type(
        &mut self,
        base: CTy,
        bq: Quals,
        d: &Declarator,
        span: Span,
    ) -> Option<CTy> {
        let mut ty = base;
        // the qualifiers of what the next `*` will point to
        let mut cq = Quals {
            is_restrict: false,
            ..bq
        };
        for (i, dv) in d.derive.iter().enumerate().rev() {
            match dv {
                Derive::Ptr(pq) => {
                    ty = CTy::Ptr(Box::new(ty), cq);
                    cq = Quals {
                        is_restrict: false,
                        ..*pq
                    };
                }
                // the qualifiers of an array are those of its elements, so a `*` before the brackets points to them too
                Derive::Array(n, ap) => {
                    // C99 6.7.5.2p1: only the outermost array of a parameter takes `static` or a qualifier
                    if let Some(sp) = ap.span
                        && !(self.param_ctx && i == 0)
                    {
                        self.err(
                            "E-DECL",
                            sp,
                            "'static' or a qualifier inside brackets belongs only to the outermost array of a function parameter",
                        );
                        return None;
                    }
                    if ty.has_flexible() {
                        self.err(
                            "E-TYPE",
                            span,
                            format!("'{}' ends in a flexible array member, so there are no arrays of it", ty.name()),
                        );
                        return None;
                    }
                    if matches!(ty, CTy::Void | CTy::Func(_))
                        || ty.size().is_none() && !ty.is_array()
                    {
                        self.err(
                            "E-TYPE",
                            span,
                            format!("an array of '{}' is not allowed", ty.name()),
                        );
                        return None;
                    }
                    let count = match n {
                        None if ap.star && !(self.param_ctx && !self.vm_eval) => {
                            self.err("E-TYPE", span, "'[*]' is only for the parameters of a prototype");
                            return None;
                        }
                        // the outermost size of a parameter is dropped with the array; an inner `[*]` agrees with any
                        None if ap.star && i > 0 => Len::Runtime(None),
                        None => Len::Unknown,
                        Some(e) => match self.untraced(|l| l.quietly(|l| l.const_expr(e))) {
                            Some(v) => {
                                let k = v.k.unwrap();
                                if k <= 0 || k > 0xFFFF {
                                    self.err(
                                        "E-TYPE",
                                        e.span,
                                        format!(
                                            "the size of an array must be between 1 and 65535, not {k}"
                                        ),
                                    );
                                    return None;
                                }
                                Len::Known(k as u32)
                            }
                            // `int a[n]` as a parameter is a pointer; its size expression is not evaluated
                            None if self.param_ctx && i == 0 => Len::Unknown,
                            // an inner size in a prototype is not evaluated either: a definition works it out on entry
                            None if self.param_ctx && !self.vm_eval => {
                                let v = self.probe_dim(e);
                                if v.is_some_and(|v| v.k.is_some() || !v.ty.is_integer()) {
                                    self.const_expr(e)?;
                                    return None;
                                }
                                Len::Runtime(None)
                            }
                            None if self.fid.is_some() && self.is_runtime_dim(e) => {
                                if !self.vla_allowed {
                                    let d = self.diags.error_with(
                                        "E-VLA",
                                        e.span,
                                        "a variable length array is not allowed here",
                                    );
                                    d.help("only a declaration in a function body, a parameter, a cast or 'sizeof' may have one");
                                    self.failed = true;
                                    return None;
                                }
                                self.vm_length(&ty, Count::Expr(e), e.span)?
                            }
                            None => {
                                self.const_expr(e)?;
                                return None;
                            }
                        },
                    };
                    // a constant number of variably sized elements has a size found at run time too
                    let count = match (count, &ty) {
                        (Len::Known(k), CTy::Array(_, Len::Runtime(Some(_)))) => self.vm_length(&ty, Count::Const(k), span)?,
                        (Len::Known(_), CTy::Array(_, Len::Runtime(None))) => Len::Runtime(None),
                        (c, _) => c,
                    };
                    self.odd_elems |= ty.align(true) > 1 && ty.base_elem().size().is_some_and(|n| n % 2 == 1);
                    ty = CTy::Array(Box::new(ty), count);
                }
                Derive::Func {
                    params,
                    variadic,
                    unspecified,
                } => {
                    cq = Quals::default();
                    if ty.is_array() || matches!(ty, CTy::Func(_)) {
                        self.err(
                            "E-TYPE",
                            span,
                            "a function cannot return an array or a function",
                        );
                        return None;
                    }
                    let mut names = std::collections::HashSet::new();
                    if let Some((n, sp)) = params.iter().filter_map(|p| p.decl.name.as_ref()).find(|(n, _)| !names.insert(n)) {
                        self.err("E-REDECL", *sp, format!("two parameters are named '{n}'"));
                        return None;
                    }
                    if *variadic && params.is_empty() && self.opts.std != Std::C23 {
                        // C99 6.7.5.3: `...` follows at least one parameter (va_start names the last of them); C23 does not
                        // need one, as va_start no longer names it (6.7.7.4)
                        self.err("E-DECL", span, "a variadic function needs a named parameter before '...'");
                        return None;
                    }
                    let mut ps = Vec::new();
                    for (at, p) in params.iter().enumerate() {
                        self.refuse_persistent(&p.spec, "a parameter");
                        if !p.spec.align.is_empty() {
                            self.err("E-ALIGN", p.spec.span, "_Alignas cannot be used on a parameter");
                            return None;
                        }
                        let (bt, bq) = self.base_type(&p.spec)?;
                        let saved = (self.param_ctx, self.vla_allowed, self.vm_eval);
                        (self.param_ctx, self.vla_allowed, self.vm_eval) = (true, false, false);
                        // in a later parameter's sizes an earlier one's name is that parameter's, whose value nothing here
                        // has: it hides what the name means outside
                        let hide = Self::has_inner_array(&p.decl);
                        if hide {
                            self.scopes.push(Default::default());
                            for (n, _) in params[..at].iter().filter_map(|p| p.decl.name.as_ref()) {
                                self.define(n, Sym::Refused);
                            }
                        }
                        let pt = self.derive_type(bt, bq, &p.decl, p.spec.span);
                        if hide {
                            self.scopes.pop();
                        }
                        (self.param_ctx, self.vla_allowed, self.vm_eval) = saved;
                        let pt = pt?;
                        match pt {
                            CTy::Void => {
                                self.err(
                                    "E-TYPE",
                                    p.spec.span,
                                    "a parameter cannot have type void",
                                );
                                return None;
                            }
                            // C99 6.7.5.3p7: a parameter of array type is adjusted to a pointer to the element (the
                            // qualifiers inside its brackets are the pointer's own, which the parameter's type does not show)
                            CTy::Array(e, _) => ps.push(CTy::Ptr(
                                e,
                                obj_quals(p.decl.derive.get(1..).unwrap_or(&[]), bq),
                            )),
                            // C99 6.7.5.3p8: a parameter of function type is adjusted to a pointer to that function
                            t @ CTy::Func(_) => ps.push(CTy::Ptr(Box::new(t), Quals::default())),
                            t => ps.push(t),
                        }
                    }
                    ty = CTy::Func(Rc::new(FnTy {
                        ret: ty,
                        unspecified: *unspecified && ps.is_empty(),
                        params: ps,
                        variadic: *variadic,
                    }));
                }
            }
        }
        Some(ty)
    }

    /// Whether a parameter's declarator has an array size that stays in its type once the parameter is adjusted.
    fn has_inner_array(d: &Declarator) -> bool {
        d.derive.iter().enumerate().any(|(i, x)| i > 0 && matches!(x, Derive::Array(Some(_), _)))
    }

    /// The type of a parameter of the function being defined, its variably modified sizes evaluated.
    fn param_type_on_entry(&mut self, p: &Param) -> Option<CTy> {
        let (bt, bq) = self.quietly(|l| l.base_type(&p.spec))?;
        let span = p.decl.name.as_ref().map_or(p.spec.span, |n| n.1);
        let saved = (self.param_ctx, self.vla_allowed, self.vm_eval);
        (self.param_ctx, self.vla_allowed, self.vm_eval) = (true, true, true);
        self.span = span;
        let t = self.derive_type(bt, bq, &p.decl, p.spec.span);
        (self.param_ctx, self.vla_allowed, self.vm_eval) = saved;
        Some(match t? {
            CTy::Array(e, _) => CTy::Ptr(e, obj_quals(p.decl.derive.get(1..).unwrap_or(&[]), bq)),
            CTy::Func(f) => CTy::Ptr(Box::new(CTy::Func(f)), Quals::default()),
            t => t,
        })
    }

    pub(crate) fn resolve(&mut self, spec: &DeclSpec, d: &Declarator) -> Option<(CTy, Quals)> {
        // a structure body or an `_Alignas` in the specifiers is not the declarator: nothing in it may be a variable length array
        let allowed = std::mem::replace(&mut self.vla_allowed, false);
        let base = self.base_type(spec);
        self.vla_allowed = allowed;
        let (base, q) = base?;
        let span = d.name.as_ref().map_or(spec.span, |n| n.1);
        let ty = self.derive_type(base, q, d, span)?;
        // `const char *p`: the qualifier belongs to what p points to; the object is qualified by the `*` nearest the name
        Some((ty, obj_quals(&d.derive, q)))
    }

    pub(crate) fn type_name(&mut self, t: &TypeName) -> Option<CTy> {
        self.resolve(&t.spec, &t.decl).map(|r| r.0)
    }

    // ---- functions ------------------------------------------------------------------------------

    fn declare_func(
        &mut self,
        name: &str,
        fty: &Rc<FnTy>,
        span: Span,
        pnames: &[Option<String>],
        link: Linkage,
    ) -> Option<FuncId> {
        if !self.import_func(name, fty, span, link) {
            return None;
        }
        self.check_identity(link, name, &CTy::Func(fty.clone()), span);
        if link == Linkage::Internal {
            self.internal_funcs.insert(name.to_string());
        }
        self.links
            .declared(link, name, CTy::Func(fty.clone()), Quals::default(), span);
        if let Some(sym) = self.scopes[0].get(name).cloned() {
            return match sym {
                Sym::Func(id) => {
                    let old = self.fsyms[id].ty.clone();
                    // an old-style `()` declaration is compatible with any prototype that returns the same type (C99 6.7.5.3p15)
                    // C99 6.7.5.3p15: nor is it compatible with one that ends in `...`
                    let agrees = old.ret == fty.ret
                        && (old.unspecified && !fty.variadic
                            || fty.unspecified && !old.variadic
                            || old.params == fty.params && old.variadic == fty.variadic);
                    if !agrees {
                        let prev = self.fsyms[id].span;
                        let d = self.diags.error_with(
                            "E-REDECL",
                            span,
                            format!("conflicting types for function '{name}'"),
                        );
                        d.note(prev, "previous declaration is here");
                        self.failed = true;
                        None
                    } else {
                        if !fty.unspecified
                            && let Some(p) = &self.fsyms[id].proto
                            && !compatible(&CTy::Func(p.clone()), &CTy::Func(fty.clone()))
                        {
                            let prev = self.fsyms[id].span;
                            let d = self.diags.error_with(
                                "E-REDECL",
                                span,
                                format!("conflicting types for function '{name}'"),
                            );
                            d.note(prev, "previous declaration is here");
                            self.failed = true;
                            return None;
                        }
                        // another file's prototype already made the parameters
                        if old.unspecified && !fty.unspecified && !self.fsyms[id].params.is_empty() {
                            self.fsyms[id].ty = fty.clone();
                        } else if old.unspecified && !fty.unspecified {
                            // the prototype arrives after the `()` declaration: the function now has its parameters
                            let asm = self.fsyms[id].asm.clone();
                            let mut params = Vec::new();
                            for (i, pt) in fty.params.iter().enumerate() {
                                let pn = pnames
                                    .get(i)
                                    .cloned()
                                    .flatten()
                                    .unwrap_or_else(|| format!("p{i}"));
                                params.push(self.new_var(
                                    format!("{asm}__{pn}"),
                                    &pn,
                                    pt,
                                    VarKind::Param,
                                    Some(id),
                                    false,
                                ));
                            }
                            self.fsyms[id].params = params;
                            self.fsyms[id].ty = fty.clone();
                        }
                        if !fty.unspecified {
                            self.fsyms[id].proto = Some(fty.clone());
                        }
                        Some(id)
                    }
                }
                _ => {
                    self.err(
                        "E-REDECL",
                        span,
                        format!("'{name}' redeclared as a different kind of symbol"),
                    );
                    None
                }
            };
        }
        let id = self.funcs.len();
        let asm = self.unique(format!("C_{name}"));
        let mut params = Vec::new();
        for (i, pt) in fty.params.iter().enumerate() {
            let pn = pnames
                .get(i)
                .cloned()
                .flatten()
                .unwrap_or_else(|| format!("p{i}"));
            params.push(self.new_var(
                format!("{asm}__{pn}"),
                &pn,
                pt,
                VarKind::Param,
                Some(id),
                false,
            ));
        }
        let ret_ptr = matches!(fty.ret, CTy::Agg(_)).then(|| {
            self.new_var(
                format!("{asm}__RET"),
                "(result address)",
                &abi_ty(&fty.ret),
                VarKind::Param,
                Some(id),
                false,
            )
        });
        let result = (fty.ret != CTy::Void && ret_ptr.is_none()).then(|| {
            self.new_var(
                format!("{asm}__RESULT"),
                "Result",
                &fty.ret,
                VarKind::Result,
                Some(id),
                false,
            )
        });
        let va = fty.variadic.then(|| self.va_area(&asm, id));
        self.funcs.push(None);
        self.fsyms.push(FuncInfo {
            name: name.to_string(),
            ty: fty.clone(),
            params,
            result,
            ret_ptr,
            defined: false,
            called: false,
            span,
            asm,
            proto: (!fty.unspecified).then(|| fty.clone()),
            def_ty: None,
            def_unit: 0,
            inline_def: None,
            va,
        });
        self.scopes[0].insert(name.to_string(), Sym::Func(id));
        self.links.set(link, name, Linked::Func(id));
        if name == "main" && link == Linkage::Internal {
            self.static_main = Some(id);
        }
        Some(id)
    }

    /// The hidden parameter of the variadic function `id` that holds its variable arguments. Calls make it larger.
    fn va_area(&mut self, asm: &str, id: FuncId) -> VarId {
        let v = self.new_var(
            format!("{asm}__VA"),
            "(variable arguments)",
            &CTy::Array(Box::new(CTy::Int(8, false, Kind::Std)), Len::Known(1)),
            VarKind::Param,
            Some(id),
            false,
        );
        // on the dsPIC33 every argument starts on an even address (`va_slot`), so the area does
        self.vars[v].even = self.dev.device.family == "dspic33";
        v
    }

    /// The bytes a variable argument of `size` bytes takes in the area: on the dsPIC33, which reads a word only at an even
    /// address, a whole number of words, so that every argument starts on an even address; elsewhere its size.
    pub(crate) fn va_slot(&self, size: u32) -> u32 {
        if self.dev.device.family == "dspic33" { size.next_multiple_of(2) } else { size }
    }

    /// The variable arguments of a call of `id` take `bytes`: its area grows to hold them.
    pub(crate) fn va_need(&mut self, va: VarId, bytes: u32) {
        let v = &mut self.vars[va];
        if bytes > v.bytes {
            v.bytes = bytes;
            v.ty = Ty::Array(Box::new(Ty::Int(8, false)), bytes);
        }
    }

    fn param_names(d: &Declarator) -> Vec<Option<String>> {
        match d.derive.first() {
            Some(Derive::Func { params, .. }) => params
                .iter()
                .map(|p| p.decl.name.as_ref().map(|n| n.0.clone()))
                .collect(),
            _ => vec![],
        }
    }

    fn function(&mut self, f: &FuncDef) {
        self.ret_bit = f.spec.base == BaseTy::Bit;
        self.bit_allowed = self.ret_bit && matches!(f.decl.derive[..], [Derive::Func { .. }]);
        let resolved = self.resolve(&f.spec, &f.decl);
        self.bit_allowed = false;
        let Some((CTy::Func(fty), _)) = resolved else {
            if let Some((name, _)) = &f.decl.name {
                self.refuse(name);
            }
            return;
        };
        // a definition with `()` takes no parameters and, from here on, has a prototype
        let fty = if fty.unspecified {
            Rc::new(FnTy {
                unspecified: false,
                ..(*fty).clone()
            })
        } else {
            fty
        };
        let (name, nspan) = f.decl.name.clone().unwrap();
        let pnames = Self::param_names(&f.decl);
        self.refuse_persistent(&f.spec, "a function");
        self.file_scope_storage(f.spec.storage, nspan);
        let link = self.function_linkage(f.spec.storage, nspan);
        let inline = (f.spec.inline && f.spec.storage == Storage::None).then(|| fingerprint(f));
        let Some(id) = self.declare_func(&name, &fty, nspan, &pnames, link) else {
            self.refuse(&name);
            return;
        };
        self.keep_attrs(id, &f.spec.attrs.or(&f.decl.attrs));
        // a declaration without `inline`, or with `extern`, makes the file's definition an external one (C99 6.7.4p6)
        let inline = inline.map(|text| (text, self.not_inline.contains(&id)));
        if self.fsyms[id].defined {
            // a header's definition met again in another file: the program has it already
            let copy = match (&inline, &self.fsyms[id].inline_def) {
                (Some((a, x)), Some((b, y))) => a == b && !(*x && *y),
                _ => false,
            };
            if self.fsyms[id].def_unit != self.unit && (link == Linkage::Library || copy) {
                return;
            }
            let prev = self.fsyms[id].span;
            let d = self.diags.error_with(
                "E-REDECL",
                nspan,
                format!("redefinition of function '{name}'"),
            );
            d.note(prev, "previous definition is here");
            self.failed = true;
            return;
        }
        self.fsyms[id].defined = true;
        self.fsyms[id].span = nspan;
        self.fsyms[id].def_ty = Some(fty.clone());
        self.fsyms[id].def_unit = self.unit;
        self.fsyms[id].inline_def = inline;
        // an earlier declaration may have named a structure that was not complete yet
        for (i, pt) in fty.params.iter().enumerate() {
            let v = self.fsyms[id].params[i];
            self.vars[v].ty = pt.ir();
            self.vars[v].ctype = debug_type(pt, &mut self.debug_types);
            self.vars[v].bytes = pt.size().unwrap_or(0);
        }
        if let Some(r) = self.fsyms[id].result {
            self.vars[r].ty = fty.ret.ir();
            self.vars[r].ctype = debug_type(&fty.ret, &mut self.debug_types);
            self.vars[r].bytes = fty.ret.size().unwrap_or(0);
        }
        if let Some(prio) = f.spec.isr {
            let named = f.spec.vectors.as_deref().filter(|v| !v.irqs.is_empty());
            // with `irq()` the routine may take the number of the source that called it
            let source = named.is_some() && matches!(fty.params.as_slice(), [CTy::Int(8, _, _)]);
            if !(fty.params.is_empty() || source) || fty.ret != CTy::Void || fty.variadic {
                self.unsupported(
                    nspan,
                    "an interrupt routine with a parameter or a result (write 'void name(void)', or with irq() 'void name(unsigned char source)')"
                );
            }
            if source {
                // the entry code stores it, which no pass may lose sight of
                let v = self.fsyms[id].params[0];
                self.vars[v].volatile = true;
            }
            if let Some(v) = f.spec.vectors.as_deref() {
                self.read_vectors(id, v, nspan);
            }
            if f.spec.storage == Storage::Static {
                self.err(
                    "E-DECL",
                    nspan,
                    "an interrupt routine cannot be 'static': the vector reaches it from outside",
                );
            }
            self.isrs.push((id, prio, nspan));
        }
        if name == "main"
            && (!fty.params.is_empty() || !matches!(fty.ret, CTy::Void | CTy::Int(16, true, _)))
        {
            self.err(
                "E-TYPE",
                nspan,
                "'main' must be 'int main(void)' or 'void main(void)'",
            );
        }
        // name the parameters as the definition spells them
        for (i, pn) in pnames.iter().enumerate() {
            if let Some(pn) = pn {
                let v = self.fsyms[id].params[i];
                if self.vars[v].name != *pn {
                    let asm = self.unique(format!("{}__{pn}", self.fsyms[id].asm));
                    self.vars[v].name = pn.clone();
                    self.vars[v].asm = asm;
                }
            }
        }
        self.fid = Some(id);
        let external_inline = f.spec.inline && f.spec.storage == Storage::None && !self.internal_funcs.contains(&name);
        self.inline_body = external_inline.then_some((id, nspan));
        self.ret_ty = fty.ret.clone();
        self.result = self.fsyms[id].result;
        self.ret_ptr = self.fsyms[id].ret_ptr;
        self.labels.clear();
        self.brk.clear();
        self.cur = Vec::new();
        self.span = nspan;
        self.scopes.push(HashMap::new());
        let pquals: Vec<Quals> = match f.decl.derive.first() {
            Some(Derive::Func { params, .. }) => params
                .iter()
                .map(|p| {
                    if let Some(Derive::Array(_, ap)) = p.decl.derive.first() {
                        ap.q
                    } else {
                        let was = std::mem::replace(&mut self.param_ctx, true);
                        let q = self.quietly(|l| l.resolve(&p.spec, &p.decl))
                            .map(|b| b.1)
                            .unwrap_or_default();
                        self.param_ctx = was;
                        q
                    }
                })
                .collect(),
            _ => vec![],
        };
        for (i, pn) in pnames.iter().enumerate() {
            if let Some(pn) = pn {
                let v = self.fsyms[id].params[i];
                if matches!(f.decl.derive.first(), Some(Derive::Func { params, .. })
                    if params.get(i).is_some_and(|p| p.spec.storage == Storage::Register))
                {
                    self.register_vars.insert(v);
                }
                let q = Quals {
                    is_restrict: false,
                    ..pquals.get(i).copied().unwrap_or_default()
                };
                self.vars[v].volatile |= q.is_volatile;
                if let Some(Derive::Func { params, .. }) = f.decl.derive.first()
                    && let Some(p) = params.get(i)
                {
                    // C99 6.7.5.2p4, 6.7.5.3p4: in a definition no size is left unsaid but the outermost one, and `[*]`
                    // belongs to prototypes
                    if p.decl.derive.iter().any(|x| matches!(x, Derive::Array(_, ap) if ap.star)) {
                        self.err("E-TYPE", nspan, format!("'{pn}': '[*]' is only for a prototype that is not a definition"));
                    } else if matches!(p.decl.derive.first(), Some(Derive::Array(..)))
                        && p.decl.derive.iter().skip(1).take_while(|x| matches!(x, Derive::Array(..))).any(|x| matches!(x, Derive::Array(None, _)))
                    {
                        self.err("E-TYPE", nspan, format!("'{pn}': the elements of an array parameter need their size"));
                    }
                }
                // on entry, the sizes of a variably modified parameter type are worked out, from the parameters before it
                let ty = match f.decl.derive.first() {
                    Some(Derive::Func { params, .. }) if params.get(i).is_some_and(|p| Self::has_inner_array(&p.decl)) => {
                        self.param_type_on_entry(&params[i]).unwrap_or_else(|| fty.params[i].clone())
                    }
                    _ => fty.params[i].clone(),
                };
                let ob = Obj {
                    ty,
                    q,
                    loc: Loc::Var(v),
                    defined: true,
                    has_init: true,
                    bits: None,
                    span: nspan,
                };
                self.define(pn, Sym::Obj(ob));
            }
        }
        self.vla_save.clear();
        self.vm_live.clear();
        self.vm_labels.clear();
        self.vm_gotos.clear();
        self.vm_base.clear();
        self.vla_scope(|l| {
            for item in &f.body {
                l.block_item(item);
            }
        });
        self.scopes.pop();
        self.vla_gotos();
        for (n, (_, def)) in std::mem::take(&mut self.labels) {
            if def.is_none() {
                self.err(
                    "E-LABEL",
                    nspan,
                    format!("label '{n}' is used but never defined"),
                );
            }
        }
        if !matches!(self.cur.last(), Some(S { st: St::Return, .. })) {
            self.emit(St::Return);
        }
        let body = std::mem::take(&mut self.cur);
        let info = &self.fsyms[id];
        self.funcs[id] = Some(Func {
            asm: info.asm.clone(),
            name: self.dspic_source.get(&id).cloned().unwrap_or_else(|| name.clone()),
            params: info
                .params
                .iter()
                .chain(info.ret_ptr.iter())
                .copied()
                .collect(),
            result: info.result,
            body,
            span: nspan,
            reg: false,
            no_inline: false,
        });
        self.fid = None;
        self.inline_body = None;
    }

    // ---- declarations ---------------------------------------------------------------------------

    /// Remembers the errors reported since there were `from` diagnostics as those of a type declaration. The type is not
    /// declared a second time, so `quietly` must not take them back: nothing would report them again.
    fn keep_errors(&mut self, from: usize) {
        for d in self.diags.items[from.min(self.diags.items.len())..].iter() {
            let seen = |k: &Diagnostic| k.code == d.code && k.span == d.span && k.msg == d.msg;
            if d.severity == Severity::Error && !self.declaration_errors.iter().any(seen) {
                self.declaration_errors.push(d.clone());
            }
        }
    }

    /// Runs `f`; when it fails, takes back what it reported (used to try a constant initialiser before falling back).
    /// What was wrong with a type declared on the way stays.
    pub(crate) fn quietly<T>(&mut self, f: impl FnOnce(&mut Self) -> Option<T>) -> Option<T> {
        let (n, failed) = (self.diags.items.len(), self.failed);
        let kept = self.declaration_errors.len();
        let r = f(self);
        if r.is_none() {
            self.diags.items.truncate(n);
            self.failed = failed || self.declaration_errors.len() > kept;
            self.diags.items.extend_from_slice(&self.declaration_errors[kept..]);
        }
        r
    }

    /// The end of a source file: the definitions it left tentative with an incomplete type are made (C99 6.9.2p2). An array
    /// never given a size has one element; a structure or union has to have been defined by now.
    pub(crate) fn end_unit(&mut self) {
        // C99 6.7.4p3: an inline definition of a function with external linkage (no declaration of it in the file is without
        // `inline` or has `extern`) refers to nothing with internal linkage and has no modifiable static object
        for (id, name, span) in std::mem::take(self.inline_uses.get_mut()) {
            if !self.not_inline.contains(&id) {
                let function = &self.fsyms[id].name;
                self.diags.warn(
                    "W-INLINE",
                    span,
                    format!("'{function}' is inline with external linkage, so it may not use '{name}', which is private to this file or to it: add 'static' to the function"),
                );
            }
        }
        let mut told = HashSet::new();
        for (name, span) in std::mem::take(&mut self.open_objects) {
            let Some(Sym::Obj(o)) = self.scopes[0].get(&name).cloned() else {
                continue;
            };
            if o.defined {
                continue;
            }
            let ty = match &o.ty {
                CTy::Array(e, Len::Unknown) => CTy::Array(e.clone(), Len::Known(1)),
                t => t.clone(),
            };
            if ty.size().is_none() {
                // once for a name, however often it was declared
                if told.insert(name.clone()) {
                    self.rejected.insert(name.clone());
                    self.err(
                        "E-TYPE",
                        span,
                        format!("'{name}' has incomplete type '{}'", ty.name()),
                    );
                }
                continue;
            }
            // `declare_object` finds the object declared and makes this its definition
            self.declare_object(&name, span, ty, o.q, Storage::None, None);
        }
    }

    /// Declares an object, sharing it with the other source files when its name has linkage.
    pub(crate) fn declare_object(
        &mut self,
        name: &str,
        span: Span,
        ty: CTy,
        q: Quals,
        storage: Storage,
        init: Option<&Init>,
    ) {
        let errors = self.diags.error_count();
        self.declare_linked_object(name, span, ty, q, storage, init);
        if self.diags.error_count() > errors {
            self.refuse(name);
        }
    }

    fn declare_linked_object(
        &mut self,
        name: &str,
        span: Span,
        ty: CTy,
        q: Quals,
        storage: Storage,
        init: Option<&Init>,
    ) {
        let global = self.fid.is_none();
        let link = if global || storage == Storage::Extern {
            self.object_linkage(name, storage, span)
        } else {
            Linkage::Internal
        };
        if !global && storage == Storage::Static && !q.is_const
            && let Some((id, at)) = self.inline_body
        {
            // a modifiable object of static duration inside the function
            self.note_inline_use(id, name, at);
        }
        if global && storage == Storage::Static
            && link == Linkage::Internal && !self.internal.contains(name) {
                if self.scopes[0].contains_key(name) {
                    self.err(
                        "E-REDECL",
                        span,
                        format!("'{name}' is declared 'static' after a declaration without it"),
                    );
                    return;
                }
                self.internal.insert(name.to_string());
            }
        let defines = !(storage == Storage::Extern && init.is_none());
        if link != Linkage::Internal && !self.import_object(name, span, &ty, q, link, defines) {
            return;
        }
        if global || link != Linkage::Internal {
            self.check_identity(link, name, &ty, span);
        }
        self.declare_object_here(name, span, ty, q, storage, init);
        if link != Linkage::Internal {
            self.publish_object(name, span, link);
        }
    }

    fn declare_object_here(
        &mut self,
        name: &str,
        span: Span,
        ty: CTy,
        q: Quals,
        storage: Storage,
        init: Option<&Init>,
    ) {
        let global = self.fid.is_none();
        // `int a[];` or `struct s x;` before `struct s` is defined, at file scope, is a tentative definition whose type the
        // rest of the file may complete (C99 6.9.2): until the file ends it declares no more than `extern` would. With
        // internal linkage the type may not be left incomplete (6.9.2p3).
        if global
            && storage == Storage::None
            && init.is_none()
            && !self.internal.contains(name)
            && matches!(ty, CTy::Array(_, Len::Unknown) | CTy::Agg(_))
            && ty.size().is_none()
            && !matches!(self.scopes[0].get(name), Some(Sym::Obj(o)) if o.ty.size().is_some())
        {
            self.declare_object_here(name, span, ty, q, Storage::Extern, None);
            self.open_objects.push((name.to_string(), span));
            return;
        }
        let is_static = storage == Storage::Static || global;
        let clash = if global {
            self.scopes[0].get(name)
        } else {
            self.scopes.last().unwrap().get(name)
        };
        if let Some(Sym::Func(_) | Sym::Typedef(..) | Sym::EnumConst(..)) = clash {
            self.err(
                "E-REDECL",
                span,
                format!("'{name}' redeclared as a different kind of symbol"),
            );
            return;
        }
        // (an `extern` without `__eeprom` names the EEPROM object; anything else would be another object under its name)
        let repeats = storage == Storage::Extern && init.is_none();
        if let Some(Sym::Obj(o)) = clash
            && (matches!(o.loc, Loc::Var(_)) && o.bits.is_some() || matches!(o.loc, Loc::Eeprom(_)) && !repeats)
        {
            let kind = if o.bits.is_some() { "__bit" } else { "__eeprom" };
            let d = self.diags.error_with("E-REDECL", span, format!("'{name}' is declared '{kind}' and also without it"));
            d.note(o.span, "previous declaration is here");
            self.failed = true;
            return;
        }
        if storage == Storage::Extern
            && !global
            && let Some(Sym::Func(_)) = self.scopes[0].get(name)
        {
            self.err(
                "E-REDECL",
                span,
                format!("'{name}' redeclared as a different kind of symbol"),
            );
            return;
        }
        if storage == Storage::Extern && init.is_none() {
            // a declaration only: an earlier definition of the same object satisfies it
            let scope = if global { 0 } else { self.scopes.len() - 1 };
            if let Some(Sym::Obj(o)) = self.scopes[0].get(name).cloned() {
                let mut o = o;
                if !redeclares(&o.ty, &ty) || !same_quals(o.q, q) {
                    self.err("E-REDECL", span, format!("conflicting types for '{name}'"));
                } else if o.ty.size().is_none() && ty.size().is_some() {
                    if let Loc::Var(v) = o.loc {
                        self.vars[v].ctype = debug_type(&ty, &mut self.debug_types);
                        self.vars[v].bytes = ty.size().unwrap_or(0);
                    }
                    o.ty = ty;
                    self.scopes[0].insert(name.to_string(), Sym::Obj(o.clone()));
                }
                if scope != 0 {
                    self.define(name, Sym::Obj(o));
                }
                return;
            }
            // a `const` table is in program memory wherever it is defined, so a declaration of it already says so; the
            // definition fills in the bytes
            let loc = if q.is_const && !q.is_volatile && flash_ok(&ty, false) {
                let asm = self.unique(format!("C_{name}"));
                self.flash.push(FlashObj {
                    asm,
                    bytes: vec![],
                    alias: None,
                    relocs: Vec::new(),
                    held: Vec::new(),
                    packed: matches!(ty.base_elem(), CTy::Agg(_)),
                });
                Loc::Flash(self.flash.len() - 1)
            } else {
                Loc::Var(self.new_var(
                    format!("C_{name}"),
                    name,
                    &ty,
                    VarKind::Global,
                    None,
                    q.is_volatile || ty.has_union(),
                ))
            };
            let ob = Obj {
                ty,
                q,
                loc,
                defined: false,
                has_init: false,
                bits: None,
                span,
            };
            self.scopes[0].insert(name.to_string(), Sym::Obj(ob.clone()));
            if scope != 0 {
                self.define(name, Sym::Obj(ob));
            }
            return;
        }
        if let CTy::Void = ty {
            self.err("E-TYPE", span, format!("variable '{name}' has type void"));
            return;
        }
        // an earlier declaration at file scope (`extern`, or a tentative definition) is the same object: a later
        // definition fills it in, so code lowered in between refers to the object that gets initialised
        let prior: Option<Obj> = if global {
            match self.scopes[0].get(name) {
                Some(Sym::Obj(o)) => Some(o.clone()),
                _ => None,
            }
        } else {
            None
        };
        if let Some(o) = &prior {
            if !redeclares(&o.ty, &ty) || !same_quals(o.q, q) {
                let d = self.diags.error_with(
                    "E-REDECL",
                    span,
                    format!("conflicting types for '{name}'"),
                );
                d.note(o.span, "previous declaration is here");
                self.failed = true;
                return;
            }
            if init.is_none() {
                // a tentative definition: the declaration becomes a definition, and its type may complete the object's
                let mut o2 = o.clone();
                if ty.size().is_some() {
                    o2.ty = ty;
                }
                let Some(bytes) = o2.ty.size() else {
                    self.err(
                        "E-TYPE",
                        span,
                        format!("'{name}' has incomplete type '{}'", o2.ty.name()),
                    );
                    return;
                };
                match o2.loc {
                    Loc::Var(v) => {
                        self.vars[v].ty = o2.ty.ir();
                        self.vars[v].ctype = debug_type(&o2.ty, &mut self.debug_types);
                        self.vars[v].bytes = bytes;
                        self.vars[v].volatile |= q.is_volatile || o2.ty.has_union() || o2.ty.has_volatile_member();
                    }
                    Loc::Flash(t) if !o.defined => self.flash[t].bytes = vec![0; bytes as usize],
                    _ => {}
                }
                if !o.defined {
                    o2.defined = true;
                    o2.span = span;
                }
                self.scopes[0].insert(name.to_string(), Sym::Obj(o2));
                return;
            }
            if matches!(o.loc, Loc::Abs(..) | Loc::Rom(_)) {
                self.err(
                    "E-DECL",
                    span,
                    format!("'{name}' is placed with __at and cannot be initialised"),
                );
                return;
            }
            if o.has_init {
                let d =
                    self.diags
                        .error_with("E-REDECL", span, format!("redefinition of '{name}'"));
                d.note(o.span, "first defined here");
                self.failed = true;
                return;
            }
        } else if !global && self.scopes.last().unwrap().contains_key(name) {
            self.err(
                "E-REDECL",
                span,
                format!("redeclaration of '{name}' in the same scope"),
            );
            return;
        }
        // an array declared before with a size keeps it (the composite type, C99 6.2.7); otherwise an incomplete array takes
        // its size from the initialiser
        let mut ty = ty;
        if let (CTy::Array(_, Len::Unknown), Some(o)) = (&ty, &prior)
            && matches!(o.ty, CTy::Array(_, Len::Known(_)))
        {
            ty = o.ty.clone();
        }
        if let (CTy::Array(e, Len::Unknown), Some(i)) = (&ty, init) {
            let Some(n) = self.infer_len(e, i) else {
                return;
            };
            ty = CTy::Array(e.clone(), Len::Known(n));
        }
        if ty.size().is_none() {
            self.err(
                "E-TYPE",
                span,
                format!("'{name}' has incomplete type '{}'", ty.name()),
            );
            return;
        }
        // declared `const` before: its table in program memory is there to be filled in
        if let Some(o) = &prior
            && let Loc::Flash(t) = o.loc
            && let Some(init) = init
        {
            let relocs_ok = matches!(self.dev.device.family.as_str(), "pic18" | "pic16e");
            let failed = self.failed;
            let Some(image) = self.flash_image(&ty, init, span, relocs_ok) else {
                if self.failed == failed {
                    self.err("E-INIT", span, format!("'{name}' is in program memory, so its initialiser must be constant"));
                }
                return;
            };
            self.flash[t].packed = matches!(ty.base_elem(), CTy::Agg(_));
            self.fill_table(t, image, span);
            let ob = Obj {
                ty,
                defined: true,
                has_init: true,
                span,
                ..o.clone()
            };
            self.scopes[0].insert(name.to_string(), Sym::Obj(ob));
            return;
        }
        // a `const` object that is not volatile and is initialised with constants lives in program memory (a static
        // object of any shape, or an automatic array; an automatic scalar or structure is an ordinary variable). A
        // structure that holds pointers goes there too, on the parts whose tables can hold an address, when every pointer is
        // null, a function, a number, or the address of something in program memory or of a static object in RAM; and so
        // does a table of pointers
        let relocs_ok = matches!(self.dev.device.family.as_str(), "pic18" | "pic16e");
        // a declaration that nothing has used yet (the object's `extern` in its own header) does not hold it to RAM
        let declared = match &prior {
            Some(Obj { loc: Loc::Var(v), defined: false, .. }) if q.is_const && init.is_some() && !self.is_named(*v) => Some(*v),
            _ => None,
        };
        let first = prior.is_none() || declared.is_some();
        if first
            && q.is_const
            && !q.is_volatile
            && let Some(init) = init
            && (flash_ok(&ty, false) || relocs_ok && (matches!(ty.base_elem(), CTy::Agg(_)) || is_static && ty.is_array()) && flash_ok(&ty, true))
            && storage != Storage::Register
            && (is_static || ty.is_array())
            && let Some(image) = self.quietly(|l| l.flash_image(&ty, init, span, relocs_ok))
            && let moved = (ty.base_elem().is_pointer() || !image.held.is_empty())
            && !(moved && self.ram_tables)
        {
            self.new_flash_obj(name, span, ty, q, image);
            if moved {
                self.moved_tables.extend(self.flash.last().map(|t| t.asm.clone()));
            }
            self.replace_declaration(declared);
            return;
        }
        let v = match &prior {
            Some(Obj {
                loc: Loc::Var(v), ..
            }) => {
                let v = *v;
                self.vars[v].ty = ty.ir();
                self.vars[v].ctype = debug_type(&ty, &mut self.debug_types);
                self.vars[v].bytes = ty.size().unwrap_or(0);
                self.vars[v].volatile |= q.is_volatile;
                v
            }
            _ => {
                let owner = if is_static { None } else { self.fid };
                let kind = if is_static {
                    VarKind::Global
                } else {
                    VarKind::Local
                };
                let asm = if global {
                    format!("C_{name}")
                } else {
                    format!("{}__{name}", self.fasm())
                };
                let v = self.new_var(asm, name, &ty, kind, owner, q.is_volatile || ty.has_union());
                if is_static && !global {
                    self.vars[v].static_in = self.fid;
                }
                v
            }
        };
        if storage == Storage::Register {
            self.register_vars.insert(v);
        }
        let ob = Obj {
            ty: ty.clone(),
            q,
            loc: Loc::Var(v),
            defined: true,
            has_init: init.is_some(),
            bits: None,
            span,
        };
        if global {
            self.scopes[0].insert(name.to_string(), Sym::Obj(ob));
        } else {
            self.define(name, Sym::Obj(ob));
        }
        let Some(init) = init else { return };
        self.span = span;
        if matches!(ty.base_elem(), CTy::Agg(_)) {
            self.agg_init(v, name, &ty, init, span, is_static);
        } else if is_static && ty.is_pointer() {
            self.static_pointer_init(v, &ty, init, span);
        } else if is_static && ty.is_array() && ty.base_elem().is_pointer() {
            self.static_pointer_array_init(v, &ty, init, span);
        } else if is_static {
            // constants only; written once at start-up
            let Some(vals) = self.flat_init(&ty, init, span, false) else {
                return;
            };
            self.static_init(v, &ty, &vals);
        } else {
            self.local_init(v, &ty, init, span);
        }
    }

    /// Whether any code lowered so far reads, writes or takes the address of `v`.
    fn is_named(&self, v: VarId) -> bool {
        let blocks = self.funcs.iter().flatten().map(|f| f.body.as_slice()).chain([self.startup.as_slice(), self.held.as_slice(), self.cur.as_slice()]);
        backend::opt::referenced(blocks).0.contains(&v)
    }

    /// The table just made takes the place of the variable `v` that a declaration of its name made: it takes its label,
    /// and `v` takes no RAM.
    fn replace_declaration(&mut self, v: Option<VarId>) {
        if let Some(v) = v
            && let Some(t) = self.flash.last_mut()
        {
            std::mem::swap(&mut t.asm, &mut self.vars[v].asm);
            self.vars[v].bytes = 0;
        }
    }

    /// What a constant object holds in program memory. `None` when the initialiser is not one of constants: the object then
    /// has to be in RAM.
    fn flash_image(&mut self, ty: &CTy, init: &Init, span: Span, relocs_ok: bool) -> Option<TableImage> {
        if !matches!(ty.base_elem(), CTy::Agg(_)) {
            let pointers = relocs_ok && ty.base_elem().is_pointer();
            let slots = self.flat_init(ty, init, span, pointers)?;
            if !pointers {
                return Some(TableImage { bytes: flash_bytes(ty, &slots), ..Default::default() });
            }
            let elem = ty.base_elem().clone();
            let size = elem.size()?;
            let mut image = TableImage { bytes: vec![0; ty.size()? as usize], ..Default::default() };
            for (i, slot) in slots.into_iter().enumerate() {
                let Some(slot) = slot else { continue };
                let leaf = Leaf { off: i as u32 * size, ty: elem.clone(), bits: None, slot, name: String::new(), span };
                self.table_leaf(&mut image, &leaf, relocs_ok)?;
            }
            return Some(image);
        }
        let Init::List(items, sp) = init else { return None };
        let mut leaves = Vec::new();
        let mut pos = 0;
        self.init_into(ty, items, &mut pos, 0, true, false, &mut leaves)?;
        if pos < items.len() {
            self.diags.warn("W-INIT", *sp, "excess elements in the initialiser");
        }
        let mut image = TableImage { bytes: vec![0u8; ty.size()? as usize], ..Default::default() };
        for l in &leaves {
            self.table_leaf(&mut image, l, relocs_ok)?;
        }
        Some(image)
    }

    /// One initialised member or element of a constant object, a number or an address (`None`: neither).
    fn table_leaf(&mut self, image: &mut TableImage, l: &Leaf, relocs_ok: bool) -> Option<()> {
        // a later initialiser of the same place, or of another member of a union, replaces the earlier one (C99 6.7.8p19)
        let end = l.off + l.ty.size().unwrap_or(1);
        image.relocs.retain(|r| r.0 + 3 <= l.off || end <= r.0);
        image.held.retain(|h| h.0 + 2 <= l.off || end <= h.0);
        match &l.slot {
            Slot::Const(k) => put_const(&mut image.bytes, l, *k),
            Slot::Expr(e) if l.ty.is_pointer() => {
                let (val, pre) = self.capture(|x| {
                    let val = x.rv(e)?;
                    x.assign_conv(val, &l.ty, e.span)
                });
                let val = val?;
                if !pre.is_empty() {
                    return None;
                }
                if let Some(k) = val.k.or_else(|| const_value(&val.ex)) {
                    put_const(&mut image.bytes, l, k);
                } else if !relocs_ok {
                    return None;
                } else if l.ty.width() == 24
                    && let Some((t, off)) = flash_target(&val.ex)
                {
                    put_const(&mut image.bytes, l, 0);
                    image.relocs.push((l.off, t, off));
                } else {
                    let (v, off, generic) = data_target(&val.ex, &self.vars)?;
                    if l.ty.width() != if generic { 24 } else { 16 } {
                        return None;
                    }
                    put_const(&mut image.bytes, l, if generic { 0x80_0000 } else { 0 });
                    image.held.push((l.off, v, off));
                }
            }
            Slot::Expr(_) | Slot::Agg(_) => return None,
        }
        Some(())
    }

    /// Gives table `t` its contents.
    fn fill_table(&mut self, t: usize, mut image: TableImage, span: Span) {
        image.held.sort_unstable();
        self.held.retain(|s| !matches!(s.st, St::Held(u, _) if u == t));
        self.flash[t].bytes = image.bytes;
        self.flash[t].relocs = image.relocs;
        self.flash[t].held = image.held.iter().map(|h| h.0).collect();
        if image.held.is_empty() {
            return;
        }
        let at = |v: VarId, off: u32| Ex::new(ExK::Addr(Place { base: Base::Var(v), off, bit: None, idx: None, dbit: None, ty: Ty::Int(8, false) }), 16, false);
        self.held.push(S { st: St::Held(t, image.held.iter().map(|&(o, v, off)| (o, at(v, off))).collect()), span });
    }

    fn new_flash_obj(&mut self, name: &str, span: Span, ty: CTy, q: Quals, image: TableImage) {
        let asm = self.unique(if self.fid.is_none() {
            format!("C_{name}")
        } else {
            format!("{}__{name}", self.fasm())
        });
        self.flash.push(FlashObj {
            asm,
            bytes: Vec::new(),
            alias: None,
            relocs: Vec::new(),
            held: Vec::new(),
            packed: matches!(ty.base_elem(), CTy::Agg(_)),
        });
        self.fill_table(self.flash.len() - 1, image, span);
        let loc = Loc::Flash(self.flash.len() - 1);
        let ob = Obj {
            ty,
            q,
            loc,
            defined: true,
            has_init: true,
            bits: None,
            span,
        };
        if self.fid.is_none() {
            self.scopes[0].insert(name.to_string(), Sym::Obj(ob));
        } else {
            self.define(name, Sym::Obj(ob));
        }
    }

    /// Moves `pos` past the items that initialise one object of type `ty`: one item, or, when its braces are left out
    /// (C99 6.7.8p20), as many as its members take.
    fn skip_object(&mut self, ty: &CTy, items: &[InitItem], pos: &mut usize) -> Option<()> {
        let Init::Expr(e) = &items[*pos].init else {
            *pos += 1;
            return Some(());
        };
        let one = match ty {
            CTy::Array(el, _) => match &e.k {
                ExprK::Str(_) | ExprK::Str8(_) => matches!(**el, CTy::Int(8, _, _)),
                ExprK::WStr(_, w) => **el == wide_ty(*w),
                _ => false,
            },
            CTy::Agg(_) => ty.is_wide() || self.is_object_of(e, ty),
            _ => true,
        };
        if one {
            *pos += 1;
            return Some(());
        }
        let parts: Vec<CTy> = match ty {
            CTy::Array(el, Len::Known(n)) => (0..*n).map(|_| (**el).clone()).collect(),
            CTy::Agg(a) => {
                let def = a.def.borrow();
                let members = def.as_ref()?.members.iter().filter(|m| m.name.is_some() || m.bits.is_none());
                members.map(|m| m.ty.clone()).take(if a.is_union { 1 } else { usize::MAX }).collect()
            }
            _ => return None,
        };
        let first = *pos;
        for part in &parts {
            // a designator belongs to the braced list around this object, so it ends the object
            if *pos >= items.len() || (*pos > first && !items[*pos].desig.is_empty()) {
                break;
            }
            self.skip_object(part, items, pos)?;
        }
        // an object without members takes the item all the same, so the walk ends
        if *pos == first {
            *pos += 1;
        }
        Some(())
    }

    /// `__func__` is an array, not a string literal: it cannot fill a character array, and brace elision must not take it
    /// for the array's first element.
    fn not_func_name(&mut self, elem: &CTy, e: &Expr) -> Option<()> {
        if matches!(e.k, ExprK::FuncName(_)) && matches!(elem, CTy::Int(8, _, _)) {
            self.err("E-INIT", e.span, "an array cannot be initialised with __func__, which is not a string literal");
            return None;
        }
        Some(())
    }

    /// The `n` of `T name[] = ...`.
    pub(crate) fn infer_len(&mut self, elem: &CTy, init: &Init) -> Option<u32> {
        match unbraced(elem, init) {
            Init::Expr(Expr {
                k: ExprK::Str(s) | ExprK::Str8(s), ..
            }) if matches!(elem, CTy::Int(8, _, _)) => Some(s.len() as u32 + 1),
            Init::Expr(Expr {
                k: ExprK::WStr(u, w),
                ..
            }) if *elem == wide_ty(*w) => Some(u.len() as u32 + 1),
            Init::List(items, span) => {
                let (mut cur, mut max, mut pos) = (0u32, 0u32, 0usize);
                while pos < items.len() {
                    let it = &items[pos];
                    if let Some(Designator::Index(e)) = it.desig.first() {
                        let k = self.const_expr(e)?.k?;
                        if !(0..=0xFFFF).contains(&k) {
                            self.err("E-INIT", e.span, format!("the index {k} is outside any array"));
                            return None;
                        }
                        cur = k as u32;
                    }
                    if it.desig.len() > 1 {
                        pos += 1;
                    } else {
                        self.skip_object(elem, items, &mut pos)?;
                    }
                    cur += 1;
                    max = max.max(cur);
                }
                if max == 0 {
                    self.err(
                        "E-TYPE",
                        *span,
                        "an array with no size needs at least one initialiser",
                    );
                    return None;
                }
                Some(max)
            }
            Init::Expr(e) => {
                self.err(
                    "E-INIT",
                    e.span,
                    "an array must be initialised with a brace-enclosed list",
                );
                None
            }
        }
    }

    /// The scalars of an initialiser for `ty`, in memory order; `None` entries are zero. With `rt` (an automatic object)
    /// an element that is not constant is kept as an expression to run where the declaration is.
    pub(crate) fn flat_init(
        &mut self,
        ty: &CTy,
        init: &Init,
        span: Span,
        rt: bool,
    ) -> Option<Vec<Option<Slot>>> {
        let n = ty.scalar_count() as usize;
        let mut out: Vec<Option<Slot>> = vec![None; n];
        let elem = ty.base_elem().clone();
        let init = match ty {
            CTy::Array(el, _) => unbraced(el, init),
            _ => init,
        };
        match (ty, init) {
            (
                CTy::Array(..),
                Init::Expr(Expr {
                    k: ExprK::Str(s) | ExprK::Str8(s),
                    span: ssp,
                }),
            ) => {
                if !matches!(ty, CTy::Array(e, _) if matches!(**e, CTy::Int(8, _, _))) {
                    self.err(
                        "E-INIT",
                        *ssp,
                        "a string can only initialise an array of char",
                    );
                    return None;
                }
                if s.len() > n {
                    self.err(
                        "E-INIT",
                        *ssp,
                        format!(
                            "a string of {} characters does not fit an array of {n}",
                            s.len()
                        ),
                    );
                    return None;
                }
                for (i, b) in s.iter().enumerate() {
                    out[i] = Some(Slot::Const(i128::from(*b)));
                }
                Some(out)
            }
            (
                CTy::Array(el, _),
                Init::Expr(Expr {
                    k: ExprK::WStr(u, w),
                    span: ssp,
                }),
            ) if **el == wide_ty(*w) => {
                if u.len() > n {
                    self.err(
                        "E-INIT",
                        *ssp,
                        format!(
                            "a string of {} characters does not fit an array of {n}",
                            u.len()
                        ),
                    );
                    return None;
                }
                for (i, c) in u.iter().enumerate() {
                    out[i] = Some(Slot::Const(i128::from(*c)));
                }
                Some(out)
            }
            (CTy::Array(..), Init::Expr(e)) => {
                self.err(
                    "E-INIT",
                    e.span,
                    "an array must be initialised with a brace-enclosed list",
                );
                None
            }
            (CTy::Array(..), Init::List(items, _)) => {
                let mut pos = 0;
                self.fill(ty, items, &mut pos, &mut out, 0, true, rt)?;
                if pos < items.len() {
                    self.diags
                        .warn("W-INIT", span, "excess elements in the array initialiser");
                }
                Some(out)
            }
            (_, Init::Expr(e)) => {
                out[0] = Some(self.scalar_slot(e, &elem, rt)?);
                Some(out)
            }
            (_, Init::List(items, sp)) => {
                if items.len() != 1 || !items[0].desig.is_empty() {
                    self.err("E-INIT", *sp, "a scalar is initialised with one value");
                    return None;
                }
                let Init::Expr(e) = &items[0].init else {
                    self.err("E-INIT", *sp, "too many braces around a scalar initialiser");
                    return None;
                };
                out[0] = Some(self.scalar_slot(e, &elem, rt)?);
                Some(out)
            }
        }
    }

    /// Fills the slots of `out[at..]` for an object of array type `ty` from `items[*pos..]`, following C99 6.7.8
    /// (brace elision and designators included). `braced`: the items are the contents of this array's own braces,
    /// so a designator belongs to it; without braces a designator ends the array and belongs to the list around it.
    #[allow(clippy::too_many_arguments)]
    fn fill(
        &mut self,
        ty: &CTy,
        items: &[InitItem],
        pos: &mut usize,
        out: &mut [Option<Slot>],
        at: usize,
        braced: bool,
        rt: bool,
    ) -> Option<()> {
        let CTy::Array(elem, Len::Known(n)) = ty else {
            unreachable!()
        };
        let per = elem.scalar_count() as usize;
        let mut k = 0usize;
        while *pos < items.len() {
            let item = &items[*pos];
            if let Some(d) = item.desig.first() {
                if !braced {
                    break;
                }
                match d {
                    Designator::Index(e) => {
                        let idx = self.const_expr(e)?.k?;
                        if idx < 0 || idx >= i128::from(*n) {
                            self.err(
                                "E-INIT",
                                e.span,
                                format!("the index {idx} is outside the array of {n}"),
                            );
                            return None;
                        }
                        k = idx as usize;
                    }
                    Designator::Field(_) => {
                        self.unsupported(self.span, "a field designator");
                        return None;
                    }
                }
            } else if k >= *n as usize {
                break;
            }
            let slot = at + k * per;
            let given = match &**elem {
                CTy::Array(el, _) => unbraced(el, &item.init),
                _ => &item.init,
            };
            match (&**elem, given) {
                (CTy::Array(..), Init::List(sub, _)) => {
                    let mut p = 0;
                    self.fill(elem, sub, &mut p, out, slot, true, rt)?;
                    if p < sub.len() {
                        self.diags.warn(
                            "W-INIT",
                            self.span,
                            "excess elements in the array initialiser",
                        );
                    }
                    *pos += 1;
                }
                (
                    CTy::Array(..),
                    Init::Expr(Expr {
                        k: ExprK::Str(s) | ExprK::Str8(s),
                        span,
                    }),
                ) => {
                    if !matches!(**elem, CTy::Array(ref e, _) if matches!(**e, CTy::Int(8, _, _)))
                        || s.len() > per
                    {
                        self.err(
                            "E-INIT",
                            *span,
                            "this string does not fit the array it initialises",
                        );
                        return None;
                    }
                    for (i, b) in s.iter().enumerate() {
                        out[slot + i] = Some(Slot::Const(i128::from(*b)));
                    }
                    *pos += 1;
                }
                (
                    CTy::Array(el, _),
                    Init::Expr(Expr {
                        k: ExprK::WStr(u, w),
                        span,
                    }),
                ) if **el == wide_ty(*w) => {
                    if u.len() > per {
                        self.err(
                            "E-INIT",
                            *span,
                            "this string does not fit the array it initialises",
                        );
                        return None;
                    }
                    for (i, c) in u.iter().enumerate() {
                        out[slot + i] = Some(Slot::Const(i128::from(*c)));
                    }
                    *pos += 1;
                }
                (CTy::Array(el, _), Init::Expr(e)) => {
                    self.not_func_name(el, e)?;
                    // brace elision: the following scalars fill the nested array
                    self.fill(elem, items, pos, out, slot, false, rt)?;
                }
                (sc, Init::Expr(e)) => {
                    out[slot] = Some(self.scalar_slot(e, sc, rt)?);
                    *pos += 1;
                }
                (sc, Init::List(sub, sp)) => {
                    let Some(InitItem {
                        init: Init::Expr(e),
                        desig,
                    }) = sub.first()
                    else {
                        self.err(
                            "E-INIT",
                            *sp,
                            "an empty or nested brace in a scalar initialiser",
                        );
                        return None;
                    };
                    if sub.len() != 1 || !desig.is_empty() {
                        self.err("E-INIT", *sp, "a scalar is initialised with one value");
                        return None;
                    }
                    out[slot] = Some(self.scalar_slot(e, sc, rt)?);
                    *pos += 1;
                }
            }
            k += 1;
        }
        Some(())
    }

    /// One scalar of an initialiser: a constant, or with `rt` the expression itself when it is not constant.
    fn scalar_slot(&mut self, e: &Expr, ty: &CTy, rt: bool) -> Option<Slot> {
        if rt {
            if let Some(v) = self.quietly(|l| l.const_arith(e)) {
                return self.const_slot(v, ty, e.span);
            }
            return Some(Slot::Expr(e.clone()));
        }
        let v = self.const_arith(e)?;
        self.const_slot(v, ty, e.span)
    }

    fn const_slot(&mut self, v: Val, ty: &CTy, span: Span) -> Option<Slot> {
        if ty.is_float() || v.ty.is_float() || ty.is_wide() || v.ty.is_wide() {
            let c = self.convert(v, ty, span, true)?;
            return Some(Slot::Const(c.k?));
        }
        let k = v.k.unwrap();
        Some(Slot::Const(self.fit_const(k, ty, span)))
    }

    pub(crate) fn fit_const(&mut self, k: i128, ty: &CTy, span: Span) -> i128 {
        match ty {
            CTy::Bool => i128::from(k != 0),
            CTy::Int(w, s, _) => {
                let r = wrap(k, *w, *s);
                if r != k {
                    self.diags.warn(
                        "W-OVERFLOW",
                        span,
                        format!(
                            "the constant {k} does not fit '{}' and becomes {r}",
                            ty.name()
                        ),
                    );
                }
                r
            }
            _ => k,
        }
    }

    /// Start-up code for an initialised static object.
    fn static_init(&mut self, v: VarId, ty: &CTy, vals: &[Option<Slot>]) {
        let konst_of = |s: &Option<Slot>| match s {
            Some(Slot::Const(k)) => *k,
            _ => 0,
        };
        if let CTy::Array(..) = ty {
            let elem = ty.base_elem().clone();
            let esz = elem.size().unwrap();
            for (i, val) in vals.iter().enumerate() {
                let x = konst_of(val);
                if x == 0 {
                    continue;
                }
                let place = Place {
                    base: Base::Var(v),
                    off: i as u32 * esz,
                    bit: None,
                    idx: None,
                    dbit: None,
                    ty: elem.ir(),
                };
                let st = St::Assign(place, konst(x, elem.width(), elem.signed()));
                self.startup.push(S {
                    st,
                    span: self.span,
                });
            }
        } else if let Some(s) = vals.first() {
            let x = konst_of(s);
            self.vars[v].init = Some(x as u32 & mask(ty.width()));
        }
    }

    /// A static pointer takes its address at start-up: an address is only known once the variables are placed.
    fn static_pointer_init(&mut self, v: VarId, ty: &CTy, init: &Init, span: Span) {
        let e = match init {
            Init::Expr(e) => e,
            Init::List(items, sp) => match items.as_slice() {
                [
                    InitItem {
                        init: Init::Expr(e),
                        desig,
                    },
                ] if desig.is_empty() => e,
                _ => {
                    self.err("E-INIT", *sp, "a scalar is initialised with one value");
                    return;
                }
            },
        };
        self.static_pointer_store(v, 0, ty, e, span);
    }

    /// The start-up store of one address constant into the pointer at byte `off` of the static object `v`.
    fn static_pointer_store(&mut self, v: VarId, off: u32, ty: &CTy, e: &Expr, span: Span) {
        let (val, pre) = self.capture(|l| {
            let val = l.rv(e)?;
            l.assign_conv(val, ty, e.span)
        });
        let Some(val) = val else { return };
        if !pre.is_empty() {
            self.err(
                "E-INIT",
                e.span,
                "the initialiser of a static pointer must be an address constant",
            );
            return;
        }
        if val.k == Some(0) {
            return;
        }
        if !address_constant(&val.ex, &self.vars) {
            self.err(
                "E-INIT",
                e.span,
                "the initialiser of a static pointer must be an address constant (C99 6.7.8p4)",
            );
            return;
        }
        let place = Place {
            base: Base::Var(v),
            off,
            bit: None,
            idx: None,
            dbit: None,
            ty: ty.ir(),
        };
        let ex = self.full(&val);
        self.startup.push(S {
            st: St::Assign(place, ex),
            span,
        });
    }

    /// A static array of pointers: each element takes its address at start-up.
    fn static_pointer_array_init(&mut self, v: VarId, ty: &CTy, init: &Init, span: Span) {
        let Some(slots) = self.flat_init(ty, init, span, true) else {
            return;
        };
        let elem = ty.base_elem().clone();
        let esz = elem.size().unwrap_or(2);
        for (i, slot) in slots.iter().enumerate() {
            match slot {
                None | Some(Slot::Const(0)) | Some(Slot::Agg(_)) => {}
                Some(Slot::Const(_)) => self.err(
                    "E-INIT",
                    span,
                    "the initialiser of a static pointer must be an address constant (C99 6.7.8p4)",
                ),
                Some(Slot::Expr(e)) => self.static_pointer_store(v, i as u32 * esz, &elem, e, span),
            }
        }
    }

    /// An initialiser of a structure, a union, or an array of them (C99 6.7.8): designators, nested braces and brace elision.
    /// The initialiser is flattened into scalar `Leaf`s with their byte offsets; a static object is written at start-up (the
    /// rest is zero already), an automatic one is cleared where it is not covered and then assigned member by member.
    fn agg_init(
        &mut self,
        v: VarId,
        name: &str,
        ty: &CTy,
        init: &Init,
        span: Span,
        is_static: bool,
    ) {
        // `struct S b = a;`
        if let (CTy::Agg(_), Init::Expr(e)) = (ty, init)
            && !ty.is_wide()
        {
            if is_static {
                self.err(
                    "E-INIT",
                    e.span,
                    "a static structure is initialised with a brace-enclosed list of constants",
                );
                return;
            }
            let l = Expr {
                k: ExprK::Ident(name.to_string()),
                span,
            };
            self.assign(span, None, &l, e, false);
            return;
        }
        let wrapped;
        let init = match init {
            // `long long x = 5;` is `long long x = {5};`
            Init::Expr(_) if ty.is_wide() => {
                wrapped = Init::List(
                    vec![InitItem {
                        desig: vec![],
                        init: init.clone(),
                    }],
                    span,
                );
                &wrapped
            }
            _ => init,
        };
        let Init::List(items, sp) = init else {
            self.err(
                "E-INIT",
                span,
                "an array of structures must be initialised with a brace-enclosed list",
            );
            return;
        };
        let mut leaves = Vec::new();
        let mut pos = 0;
        if self
            .init_into(ty, items, &mut pos, 0, true, !is_static, &mut leaves)
            .is_none()
        {
            return;
        }
        if pos < items.len() {
            self.diags
                .warn("W-INIT", *sp, "excess elements in the initialiser");
        }
        let total = ty.size().unwrap_or(0);
        self.span = span;
        if is_static {
            let mut image = vec![0u8; total as usize];
            for l in &leaves {
                match &l.slot {
                    Slot::Const(k) => {
                        put_const(&mut image, l, *k);
                    }
                    Slot::Expr(e) => self.static_pointer_store(v, l.off, &l.ty, e, span),
                    Slot::Agg(_) => unreachable!("rejected while the leaves were made"),
                }
            }
            // a pointer's bytes were stored by their own start-up code, which an image byte of zero must not undo
            for (i, b) in image.iter().enumerate() {
                if *b != 0 {
                    let place = Place {
                        base: Base::Var(v),
                        off: i as u32,
                        bit: None,
                        idx: None,
                        dbit: None,
                        ty: Ty::Int(8, false),
                    };
                    self.startup.push(S {
                        st: St::Assign(place, konst(i128::from(*b), 8, false)),
                        span,
                    });
                }
            }
            return;
        }
        let mut covered = vec![false; total as usize];
        for l in &leaves {
            if l.bits.is_none() {
                for i in 0..l.ty.size().unwrap_or(1) {
                    covered[(l.off + i) as usize] = true;
                }
            }
        }
        let cleared = covered.iter().any(|c| !c);
        if cleared {
            let mut off = 0;
            while off < total {
                let n = (total - off).min(255);
                let place = Place {
                    base: Base::Var(v),
                    off,
                    bit: None,
                    idx: None,
                    dbit: None,
                    ty: ty.ir(),
                };
                self.emit(St::ClearMem(place, n));
                off += n;
            }
        }
        for l in leaves {
            let lv = LVal {
                loc: Loc::Var(v),
                off: l.off,
                idx: None,
                ty: l.ty.clone(),
                q: Quals::default(),
                name: l.name.clone(),
                bits: l.bits,
            };
            let val = match &l.slot {
                Slot::Agg(e) => {
                    let Some(src) = self.lval(e) else { continue };
                    let bytes = l.ty.size().unwrap_or(0);
                    if src.ty != l.ty || bytes > 255 {
                        self.err(
                            "E-INIT",
                            e.span,
                            "this structure cannot initialise that member",
                        );
                        continue;
                    }
                    self.copy_object(&lv, &src, l.span);
                    continue;
                }
                Slot::Const(0) if cleared => continue,
                Slot::Const(k) => self.cv(l.ty.clone(), *k),
                Slot::Expr(e) => {
                    let Some(val) = self.rv(e) else { continue };
                    let Some(val) = self.assign_conv(val, &l.ty, e.span) else {
                        continue;
                    };
                    val
                }
            };
            self.span = l.span;
            if val.ty.is_wide() {
                self.ll_store(&lv, &val, l.span);
                continue;
            }
            let ex = self.full(&val);
            if let Some((shift, width)) = l.bits {
                self.store_bits(&lv, shift, width, ex);
            } else {
                let place = self.place_of(&lv);
                self.emit(St::Assign(place, ex));
            }
        }
    }

    /// The leaves of the members of `ty` (an array, structure or union) taken from `items[*pos..]`, which sit at byte `off`.
    /// `braced`: the items are the contents of this object's own braces, so a designator belongs to it; without braces a
    /// designator ends the object and belongs to the list around it.
    #[allow(clippy::too_many_arguments)]
    fn init_into(
        &mut self,
        ty: &CTy,
        items: &[InitItem],
        pos: &mut usize,
        off: u32,
        braced: bool,
        rt: bool,
        out: &mut Vec<Leaf>,
    ) -> Option<()> {
        if ty.is_wide() {
            // a 64-bit integer, or a complex number, is one scalar
            return self.init_elem(ty, items, pos, off, rt, out, None, "");
        }
        // the members in order: (type, byte offset, bit-field, name)
        let parts: Vec<Part>;
        let is_array = matches!(ty, CTy::Array(..));
        let mut union = false;
        match ty {
            CTy::Array(elem, Len::Known(n)) => {
                let esz = elem.size()?;
                parts = (0..*n)
                    .map(|i| ((**elem).clone(), i * esz, None, String::new()))
                    .collect();
            }
            CTy::Agg(a) => {
                let def = a.def.borrow();
                let def = def.as_ref()?;
                union = a.is_union;
                parts = def
                    .members
                    .iter()
                    .filter(|m| m.name.is_some() || m.bits.is_none())
                    .map(|m| {
                        (
                            m.ty.clone(),
                            m.off,
                            m.bits,
                            m.name.clone().unwrap_or_default(),
                        )
                    })
                    .collect();
            }
            _ => unreachable!(),
        }
        let limit = if union {
            1.min(parts.len())
        } else {
            parts.len()
        };
        let mut k = 0usize;
        let first = *pos;
        while *pos < items.len() {
            let item = &items[*pos];
            let mut rest: Option<InitItem> = None;
            // without braces of its own an object ends at a designator; the one on its first item named the object itself
            // and has been applied by the list around it
            if !braced && *pos > first && !item.desig.is_empty() {
                break;
            }
            if let Some(d) = item.desig.first().filter(|_| braced) {
                match d {
                    Designator::Index(e) if is_array => {
                        let idx = self.const_expr(e)?.k?;
                        if idx < 0 || idx as usize >= parts.len() {
                            self.err(
                                "E-INIT",
                                e.span,
                                format!("the index {idx} is outside the array of {}", parts.len()),
                            );
                            return None;
                        }
                        k = idx as usize;
                    }
                    Designator::Field(f) if !is_array => {
                        let Some(i) = parts.iter().position(|p| p.3 == *f) else {
                            self.err(
                                "E-INIT",
                                self.span,
                                format!("'{f}' is not a member of '{}'", ty.name()),
                            );
                            return None;
                        };
                        k = i;
                    }
                    _ => {
                        self.err(
                            "E-INIT",
                            self.span,
                            "this designator does not fit the type it designates",
                        );
                        return None;
                    }
                }
                if item.desig.len() > 1 {
                    rest = Some(InitItem {
                        desig: item.desig[1..].to_vec(),
                        init: item.init.clone(),
                    });
                }
            } else if k >= limit {
                break;
            }
            let (mty, moff, mbits, mname) = parts[k].clone();
            let at = off + moff;
            if let Some(sub) = rest {
                let items = [sub];
                let mut p = 0;
                self.init_into(&mty, &items, &mut p, at, true, rt, out)?;
                *pos += 1;
            } else {
                self.init_elem(&mty, items, pos, at, rt, out, mbits, &mname)?;
            }
            k += 1;
            // a union has only the one member initialised, and a designator can name an earlier or later one
            if union && item.desig.is_empty() && k >= limit {
                break;
            }
        }
        Some(())
    }

    /// `e` is an object, or a call of a function that returns a value, of the structure type `ty`.
    fn is_object_of(&mut self, e: &Expr, ty: &CTy) -> bool {
        match &e.k {
            ExprK::Cond(_, a, _) => self.is_object_of(a, ty),
            ExprK::Comma(_, b) => self.is_object_of(b, ty),
            ExprK::Assign(None, l, _) => self.is_object_of(l, ty),
            ExprK::Call(f, _) => matches!(&f.k, ExprK::Ident(n)
                if matches!(self.lookup(n), Some(Sym::Func(id)) if self.fsyms[*id].ty.ret == *ty)),
            ExprK::Ident(_) | ExprK::Index(..) | ExprK::Member(..) | ExprK::Unary(UnOp::Deref, _)
            | ExprK::CompoundLit(..) | ExprK::Generic(..) => {
                // the type from the syntax where that is enough, else by lowering the expression and discarding the code
                let found = self.quietly(|l| l.lvalue_type_of(e)).or_else(|| self.quietly(|l| l.type_of(e)));
                found.is_some_and(|t| t == *ty)
            }
            _ => false,
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn init_elem(
        &mut self,
        ty: &CTy,
        items: &[InitItem],
        pos: &mut usize,
        off: u32,
        rt: bool,
        out: &mut Vec<Leaf>,
        bits: Option<(u8, u8)>,
        name: &str,
    ) -> Option<()> {
        let item = &items[*pos];
        if let CTy::Array(_, Len::Unknown) = ty {
            // C99 6.7.8p3 via 6.7.2.1p16: the member has no size, so there is nothing to initialise
            let sp = match &item.init {
                Init::Expr(e) => e.span,
                Init::List(_, sp) => *sp,
            };
            self.err(
                "E-INIT",
                sp,
                format!("the flexible array member '{name}' cannot be initialised"),
            );
            return None;
        }
        let given = match ty {
            CTy::Array(el, _) => unbraced(el, &item.init),
            _ => &item.init,
        };
        match ty {
            CTy::Array(..) | CTy::Agg(_) if !ty.is_wide() => match given {
                Init::List(sub, sp) => {
                    let mut p = 0;
                    self.init_into(ty, sub, &mut p, off, true, rt, out)?;
                    if p < sub.len() {
                        self.diags
                            .warn("W-INIT", *sp, "excess elements in the initialiser");
                    }
                    *pos += 1;
                }
                Init::Expr(Expr {
                    k: ExprK::Str(s) | ExprK::Str8(s),
                    span,
                }) if matches!(ty, CTy::Array(e, _) if matches!(**e, CTy::Int(8, _, _))) => {
                    let n = ty.size()? as usize;
                    if s.len() > n {
                        self.err(
                            "E-INIT",
                            *span,
                            format!(
                                "a string of {} characters does not fit an array of {n}",
                                s.len()
                            ),
                        );
                        return None;
                    }
                    for (i, b) in s.iter().enumerate() {
                        out.push(Leaf {
                            off: off + i as u32,
                            ty: CTy::Int(8, false, Kind::Std),
                            bits: None,
                            slot: Slot::Const(i128::from(*b)),
                            name: name.to_string(),
                            span: *span,
                        });
                    }
                    *pos += 1;
                }
                Init::Expr(Expr {
                    k: ExprK::WStr(u, w),
                    span,
                }) if matches!(ty, CTy::Array(e, _) if **e == wide_ty(*w)) => {
                    let CTy::Array(el, _) = ty else { unreachable!() };
                    let esz = el.size()?;
                    let n = (ty.size()? / esz) as usize;
                    if u.len() > n {
                        self.err(
                            "E-INIT",
                            *span,
                            format!(
                                "a string of {} characters does not fit an array of {n}",
                                u.len()
                            ),
                        );
                        return None;
                    }
                    for (i, c) in u.iter().enumerate() {
                        out.push(Leaf {
                            off: off + i as u32 * esz,
                            ty: (**el).clone(),
                            bits: None,
                            slot: Slot::Const(i128::from(*c)),
                            name: name.to_string(),
                            span: *span,
                        });
                    }
                    *pos += 1;
                }
                Init::Expr(e) if matches!(ty, CTy::Agg(_)) && self.is_object_of(e, ty) => {
                    if !rt {
                        self.err(
                            "E-INIT",
                            e.span,
                            "a static structure is initialised with constants",
                        );
                        return None;
                    }
                    out.push(Leaf {
                        off,
                        ty: ty.clone(),
                        bits: None,
                        slot: Slot::Agg(e.clone()),
                        name: name.to_string(),
                        span: e.span,
                    });
                    *pos += 1;
                }
                Init::Expr(e) => {
                    if let CTy::Array(el, _) = ty {
                        self.not_func_name(el, e)?;
                    }
                    // brace elision: the following items fill this object
                    self.init_into(ty, items, pos, off, false, rt, out)?;
                }
            },
            _ => {
                let e = match &item.init {
                    Init::Expr(e) => e,
                    Init::List(sub, sp) => match sub.as_slice() {
                        [
                            InitItem {
                                init: Init::Expr(e),
                                desig,
                            },
                        ] if desig.is_empty() => e,
                        _ => {
                            self.err("E-INIT", *sp, "a scalar is initialised with one value");
                            return None;
                        }
                    },
                };
                let slot = if ty.is_pointer() {
                    Slot::Expr(e.clone())
                } else if let Some((_, width)) = bits {
                    let s = self.scalar_slot(e, ty, rt)?;
                    if let Slot::Const(k) = &s
                        && *ty != CTy::Bool
                        && !fits_field(*k, width, ty.signed())
                    {
                        let cut = wrap(*k, width, ty.signed());
                        self.diags.warn("W-OVERFLOW", e.span, format!("the constant {k} does not fit the {width}-bit field '{name}' and is cut to {cut}"));
                    }
                    s
                } else {
                    self.scalar_slot(e, ty, rt)?
                };
                out.push(Leaf {
                    off,
                    ty: ty.clone(),
                    bits,
                    slot,
                    name: name.to_string(),
                    span: e.span,
                });
                *pos += 1;
            }
        }
        Some(())
    }

    /// An initialiser of an automatic object, executed where the declaration is.
    fn local_init(&mut self, v: VarId, ty: &CTy, init: &Init, span: Span) {
        if ty.is_array() {
            let Some(slots) = self.flat_init(ty, init, span, true) else {
                return;
            };
            let total = ty.size().unwrap();
            let elem = ty.base_elem().clone();
            let esz = elem.size().unwrap();
            // zero what the list leaves out; then every element is stored (or, after the clear, every nonzero one)
            let cleared = slots.iter().any(|s| s.is_none());
            if cleared {
                let mut off = 0;
                while off < total {
                    let n = (total - off).min(255);
                    let place = Place {
                        base: Base::Var(v),
                        off,
                        bit: None,
                        idx: None,
                        dbit: None,
                        ty: ty.ir(),
                    };
                    self.emit(St::ClearMem(place, n));
                    off += n;
                }
            }
            for (i, slot) in slots.iter().enumerate() {
                let place = Place {
                    base: Base::Var(v),
                    off: i as u32 * esz,
                    bit: None,
                    idx: None,
                    dbit: None,
                    ty: elem.ir(),
                };
                match slot {
                    None | Some(Slot::Agg(_)) => {}
                    Some(Slot::Const(0)) if cleared => {}
                    Some(Slot::Const(x)) => {
                        self.span = span;
                        self.emit(St::Assign(place, konst(*x, elem.width(), elem.signed())));
                    }
                    Some(Slot::Expr(e)) => {
                        let Some(val) = self.rv(e) else { continue };
                        let Some(val) = self.assign_conv(val, &elem, e.span) else {
                            continue;
                        };
                        let ex = self.full(&val);
                        self.span = e.span;
                        self.emit(St::Assign(place, ex));
                    }
                }
            }
            return;
        }
        let e = match init {
            Init::Expr(e) => e,
            Init::List(items, sp) => match items.as_slice() {
                [
                    InitItem {
                        init: Init::Expr(e),
                        desig,
                    },
                ] if desig.is_empty() => e,
                _ => {
                    self.err("E-INIT", *sp, "a scalar is initialised with one value");
                    return;
                }
            },
        };
        let Some(val) = self.rv(e) else { return };
        let Some(val) = self.assign_conv(val, ty, e.span) else {
            return;
        };
        let place = Place {
            base: Base::Var(v),
            off: 0,
            bit: None,
            idx: None,
            dbit: None,
            ty: ty.ir(),
        };
        let ex = self.full(&val);
        self.emit(St::Assign(place, ex));
    }

    pub(crate) fn decl(&mut self, d: &Decl) {
        if d.items.is_empty() {
            // `int;` declares nothing; a lone struct tag would, but those are M4
            if !matches!(d.spec.base, BaseTy::Agg(_) | BaseTy::Enum(_)) {
                self.diags
                    .warn("W-DECL", d.span, "this declaration declares nothing");
            }
            let _ = self.base_type(&d.spec);
            return;
        }
        // the file scope's typedef or enumeration constant, while a block's declaration of its name with linkage is made
        let mut hidden: Option<(String, Sym)> = None;
        let mut auto_first: Option<(CTy, Quals)> = None;
        for it in &d.items {
            if let Some((name, sym)) = hidden.take() {
                self.scopes[0].insert(name, sym);
            }
            let Some((name, nspan)) = it.decl.name.clone() else {
                continue;
            };
            // any block declaration may have a variably modified type; which ones may not is told once the type is known
            self.vla_allowed = self.fid.is_some() && d.spec.base != BaseTy::Bit;
            let returns = matches!(it.decl.derive[..], [Derive::Func { .. }]);
            let static_duration = self.fid.is_none() || matches!(d.spec.storage, Storage::Static | Storage::Extern);
            self.bit_allowed = d.spec.base == BaseTy::Bit
                && d.spec.storage != Storage::Typedef
                && (returns || it.decl.derive.is_empty() && static_duration && (it.decl.at.is_none() || self.fid.is_none()));
            self.ee_allowed = d.spec.eeprom.is_some()
                && d.spec.storage != Storage::Typedef
                && static_duration
                && !it.decl.derive.iter().any(|x| !matches!(x, Derive::Array(..)));
            let errors = self.diags.error_count();
            // `auto a = 1, b = 2;` (C23 6.7.10): each name takes its own initialiser's type, and they must agree
            let later_auto = match (&d.spec.base, &it.init) {
                (BaseTy::Typeof(arg, _), Some(Init::Expr(e))) if matches!(**arg, TypeofArg::Auto(_)) && auto_first.is_some() => Some(e),
                _ => None,
            };
            let mut resolved = match later_auto {
                Some(e) => {
                    let mut spec = d.spec.clone();
                    spec.base = BaseTy::Typeof(std::rc::Rc::new(TypeofArg::Auto(e.clone())), false);
                    self.resolve(&spec, &it.decl)
                }
                None => self.resolve(&d.spec, &it.decl),
            };
            if matches!(&d.spec.base, BaseTy::Typeof(arg, _) if matches!(**arg, TypeofArg::Auto(_))) {
                match (&auto_first, &resolved) {
                    (None, Some(r)) => auto_first = Some(r.clone()),
                    (Some(f), Some(r)) if f.0 != r.0 || !same_quals(f.1, r.1) => {
                        self.err("E-DECL", nspan, format!("'{name}': an 'auto' declaration gives all its names one type, but this is '{}' and the first is '{}'", r.0.name(), f.0.name()));
                        resolved = None;
                    }
                    _ => {}
                }
            }
            self.ee_allowed = false;
            self.bit_allowed = false;
            let align_refused = self.diags.error_count() > errors;
            self.vla_allowed = false;
            let Some((ty, q)) = resolved else {
                self.refuse(&name);
                continue;
            };
            self.span = nspan;
            if self.fid.is_none() {
                self.file_scope_storage(d.spec.storage, nspan);
            }
            if !d.spec.align.is_empty()
                && !align_refused
                && (d.spec.storage == Storage::Typedef
                    || d.spec.storage == Storage::Register
                    || matches!(ty, CTy::Func(_)))
            {
                self.err(
                    "E-ALIGN",
                    d.spec.span,
                    "_Alignas cannot be used on a typedef, a register object or a function",
                );
            }
            if q.space != Space::Any && d.spec.storage != Storage::Typedef {
                self.err("E-DECL", nspan, "'__rom' and '__ram' say where a pointer may point: they cannot qualify an object that is not a pointer");
            }
            if self.fid.is_some() && ty.is_vm() {
                // C99 6.7.5.2p2: a variably modified type is that of a name without linkage, and a variable length array
                // is an automatic object
                let linked = d.spec.storage == Storage::Extern || matches!(ty, CTy::Func(_));
                let kept = ty.is_vla() && d.spec.storage == Storage::Static;
                if linked || kept {
                    let why = if linked {
                        format!("'{name}' has linkage, so its type cannot be variably modified")
                    } else {
                        format!("the variable length array '{name}' cannot be 'static'")
                    };
                    self.err("E-VLA", nspan, why);
                    self.refuse(&name);
                    continue;
                }
                // a variable length array is noted where its storage is taken (`declare_vla`)
                if !ty.is_vla() || d.spec.storage == Storage::Typedef {
                    self.vm_name();
                }
            }
            if d.spec.storage == Storage::Typedef {
                self.refuse_persistent(&d.spec, "a typedef");
                if it.init.is_some() {
                    self.err("E-DECL", nspan, "a typedef cannot be initialised");
                    continue;
                }
                // a typedef may be repeated, but only for the same type (C11 6.7p3); it shares its scope's names with
                // every other ordinary identifier
                match self.scopes.last().and_then(|s| s.get(&name)) {
                    // (a variably modified typedef is declared once)
                    Some(Sym::Typedef(t, p)) if *t == ty && !ty.is_vm() && (p.is_restrict, p.space) == (q.is_restrict, q.space) && same_quals(*p, q) => {
                        if distinct(t, &ty) {
                            let message = format!("the typedef '{name}' was '{}' and is now '{}'", t.name(), ty.name());
                            self.diags.warn("W-REDECL-TYPE", nspan, message);
                        }
                    }
                    Some(Sym::Typedef(..)) => self.err("E-REDECL", nspan, format!("conflicting types for the typedef '{name}'")),
                    Some(_) => self.err("E-REDECL", nspan, format!("'{name}' redeclared as a different kind of symbol")),
                    None => self.define(&name, Sym::Typedef(ty, q)),
                }
                continue;
            }
            if self.fid.is_some() && d.spec.storage == Storage::Extern && it.init.is_some() {
                self.err("E-DECL", nspan, format!("'{name}': a block's 'extern' declaration cannot be initialised"));
                continue;
            }
            if self.fid.is_some() && d.spec.storage == Storage::Static && matches!(ty, CTy::Func(_)) {
                self.err("E-DECL", nspan, format!("'{name}': a function declared in a block cannot be 'static'"));
                continue;
            }
            // `extern` and a function give the name linkage: it cannot also be the block's own. It names what has that
            // linkage in the program (C99 6.2.2p4), whatever the file scope's typedef or constant of the name is
            if self.fid.is_some() && (d.spec.storage == Storage::Extern || matches!(ty, CTy::Func(_))) {
                if self.declared_unlinked_here(&name) {
                    self.err("E-REDECL", nspan, format!("redeclaration of '{name}' in the same scope"));
                    continue;
                }
                if matches!(self.scopes[0].get(&name), Some(Sym::Typedef(..) | Sym::EnumConst(..))) {
                    hidden = self.scopes[0].remove_entry(&name);
                }
            }
            if let CTy::Func(fty) = &ty {
                self.refuse_persistent(&d.spec, "a function");
                if it.init.is_some() {
                    self.err("E-DECL", nspan, "a function cannot be initialised");
                    continue;
                }
                let pn = Self::param_names(&it.decl);
                let link = self.function_linkage(d.spec.storage, nspan);
                if let Some(id) = self.declare_func(&name, fty, nspan, &pn, link) {
                    self.keep_attrs(id, &d.spec.attrs.or(&it.decl.attrs));
                    if !d.spec.inline || d.spec.storage == Storage::Extern {
                        self.not_inline.insert(id);
                    }
                    if self.fid.is_some() {
                        self.define(&name, Sym::Func(id));
                    }
                } else {
                    self.refuse(&name);
                }
                continue;
            }
            if let Some(sp) = d.spec.eeprom {
                if self.diags.error_count() > errors {
                    self.refuse(&name);
                } else if it.decl.at.is_some() || d.spec.base == BaseTy::Bit || d.spec.persistent.is_some() || q.space != Space::Any {
                    self.err("E-DECL", sp, format!("'{name}': '__eeprom' cannot be combined with '__at', '__bit' or '__persistent'"));
                } else {
                    self.declare_eeprom(&name, nspan, sp, ty, q, d.spec.storage, it.init.as_ref());
                }
                continue;
            }
            if let Some(at) = &it.decl.at {
                self.declare_at(
                    &name,
                    nspan,
                    ty,
                    q,
                    d.spec.storage,
                    d.spec.base == BaseTy::Bit,
                    at,
                    it.init.as_ref(),
                );
                continue;
            }
            if d.spec.base == BaseTy::Bit {
                self.declare_bit(&name, nspan, q, d.spec.storage, d.spec.persistent.is_some(), it.init.is_some());
                continue;
            }
            if self.fid.is_some() && ty.is_vla() {
                // C23 gives it one initialiser: `{}` (6.7.11)
                let empty = matches!(&it.init, Some(Init::List(items, _)) if items.is_empty());
                if it.init.is_some() && !(empty && self.opts.std == Std::C23) {
                    let why = if empty { "cannot be initialised before C23" } else { "can only be initialised with {} (C23)" };
                    self.err("E-VLA", nspan, format!("the variable length array '{name}' {why}"));
                    continue;
                }
                self.declare_vla(&name, nspan, ty, q, empty);
                continue;
            }
            // the initialiser of a type that lost a member would only be told that it does not fit
            let broken = it.init.is_some() && self.is_broken(&ty);
            let ty = match ty {
                // without its initialiser an array of such a type still needs a length
                CTy::Array(e, Len::Unknown) if broken => CTy::Array(e, Len::Known(1)),
                t => t,
            };
            let init = it.init.as_ref().filter(|_| !broken);
            let mut storage = d.spec.storage;
            let mut cexpr = None;
            let mut cagg = None;
            if d.spec.constexpr {
                // a `constexpr` object is `static` at file scope, as it has internal linkage (6.2.2)
                if self.fid.is_none() && storage == Storage::None {
                    storage = Storage::Static;
                }
                if matches!(ty, CTy::Array(..) | CTy::Agg(_)) {
                    match self.constexpr_aggregate(&name, nspan, &ty, q, init) {
                        Some(leaves) => cagg = Some(leaves),
                        None => {
                            self.refuse(&name);
                            continue;
                        }
                    }
                } else {
                    match self.constexpr_value(&name, nspan, &ty, q, init) {
                        Some(v) => cexpr = Some((ty.clone(), v)),
                        None => {
                            self.refuse(&name);
                            continue;
                        }
                    }
                }
            }
            self.declare_object(&name, nspan, ty, q, storage, init);
            let attrs = d.spec.attrs.or(&it.decl.attrs);
            if !attrs.is_empty()
                && let Some(Sym::Obj(o)) = self.lookup(&name)
            {
                let span = o.span;
                let kept = self.attr_objs.entry(span).or_default();
                *kept = kept.or(&attrs);
            }
            if let Some(c) = cexpr
                && let Some(Sym::Obj(o)) = self.lookup(&name)
            {
                let span = o.span;
                self.constexprs.insert(span, c);
            }
            if let Some(c) = cagg
                && let Some(Sym::Obj(o)) = self.lookup(&name)
            {
                let span = o.span;
                self.constexpr_aggs.insert(span, c);
            }
            self.note_persistent(&name, nspan, &d.spec, it.init.is_some());
        }
        if let Some((name, sym)) = hidden {
            self.scopes[0].insert(name, sym);
        }
    }

    /// What the attributes of a declaration of function `id` say, with what an earlier declaration said: once `deprecated`
    /// or `nodiscard`, always (C23 6.7.13.3, 6.7.13.4).
    fn keep_attrs(&mut self, id: FuncId, a: &Attrs) {
        if !a.is_empty() {
            let kept = self.attr_funcs.entry(id).or_default();
            *kept = kept.or(a);
        }
    }

    /// The value of the initialiser of a `constexpr` object (C23 6.7.2): a constant expression that the type holds exactly,
    /// so that a conversion that changes the value is an error. An integer, `bool`, floating or pointer type, the pointer
    /// null; floating values are their bits.
    pub(crate) fn constexpr_value(&mut self, name: &str, span: Span, ty: &CTy, q: Quals, init: Option<&Init>) -> Option<i128> {
        if q.is_volatile {
            self.err("E-DECL", span, format!("'{name}': a 'constexpr' object cannot be 'volatile'"));
            return None;
        }
        let e = match init {
            Some(Init::Expr(e)) => e,
            Some(Init::List(..)) => {
                self.unsupported(span, &format!("'{name}': a braced initialiser of a 'constexpr' object"));
                return None;
            }
            None => {
                self.err("E-DECL", span, format!("'{name}': a 'constexpr' object needs an initialiser"));
                return None;
            }
        };
        let scalar = matches!(ty, CTy::Int(..) | CTy::BitInt(..) | CTy::Bool | CTy::Float(_) | CTy::Ptr(..));
        if !scalar {
            self.unsupported(span, &format!("'{name}': 'constexpr' of {} (only a number or a null pointer is)", ty.name()));
            return None;
        }
        if matches!(ty, CTy::Ptr(..)) {
            let mark = self.cur.len();
            let v = self.rv(e)?;
            let evaluated = self.cur.len() != mark;
            self.cur.truncate(mark);
            if evaluated || v.k != Some(0) || v.ty.is_float() {
                self.err("E-CONST", e.span, format!("'{name}': the only constant a 'constexpr' pointer can have is null"));
                return None;
            }
            return Some(0);
        }
        self.constexpr_leaf(name, ty, e)
    }

    /// A scalar of a `constexpr` object: a constant expression the type `ty` holds exactly.
    fn constexpr_leaf(&mut self, name: &str, ty: &CTy, e: &Expr) -> Option<i128> {
        let v = self.const_arith(e)?;
        let k = v.k?;
        let bad = |s: &mut Self, why: String| {
            s.err("E-CONST", e.span, format!("'{name}': {why}, so a 'constexpr' {} cannot hold it exactly", ty.name()));
            None
        };
        match ty {
            CTy::Int(..) | CTy::BitInt(..) => {
                let (w, sg) = (&ty.value_width(), &ty.signed());
                let k = if v.ty.is_float() {
                    let f = f32::from_bits(k as u32);
                    if f.fract() != 0.0 || !f.is_finite() {
                        return bad(self, format!("the value {f} is not a whole number"));
                    }
                    f as i128
                } else if v.ty.is_integer() || v.ty.is_bitint() {
                    k
                } else {
                    self.err("E-CONST", e.span, format!("'{name}': this is not an arithmetic constant"));
                    return None;
                };
                let (lo, hi) = if *sg { (-(1i128 << (w - 1)), (1i128 << (w - 1)) - 1) } else { (0, (1i128 << w) - 1) };
                if k < lo || k > hi {
                    return bad(self, format!("the value {k} is outside {lo} to {hi}"));
                }
                Some(k)
            }
            CTy::Bool => {
                if v.ty.is_float() || !(0..=1).contains(&k) {
                    return bad(self, "the value is not 0 or 1".to_string());
                }
                Some(k)
            }
            CTy::Float(_) => {
                if v.ty.is_float() {
                    Some(k)
                } else if v.ty.is_integer() || v.ty.is_bitint() {
                    let f = k as f32;
                    if f as i128 != k {
                        return bad(self, format!("the value {k} has more significant bits than a float holds"));
                    }
                    Some(i128::from(f.to_bits()))
                } else {
                    self.err("E-CONST", e.span, format!("'{name}': this is not an arithmetic constant"));
                    None
                }
            }
            _ => None,
        }
    }

    /// `s.m`, `s.in.m` with `s` a `constexpr` structure (C23 6.6): the type and value of the scalar member, or `None`.
    pub(crate) fn constexpr_member(&mut self, e: &Expr) -> Option<(CTy, i128)> {
        fn walk(this: &Lower, e: &Expr) -> Option<(Span, CTy, u32)> {
            match &e.k {
                ExprK::Ident(n) => match this.lookup(n) {
                    Some(Sym::Obj(o)) if this.constexpr_aggs.contains_key(&o.span) => Some((o.span, o.ty.clone(), 0)),
                    _ => None,
                },
                ExprK::Member(b, f, false) => {
                    let (sp, ty, off) = walk(this, b)?;
                    let CTy::Agg(a) = &ty else { return None };
                    if a.is_union || a.def.borrow().as_ref()?.has_union {
                        return None;
                    }
                    let (o, mty, _, bits) = a.find(f)?;
                    if bits.is_some() {
                        return None;
                    }
                    Some((sp, mty, off + o))
                }
                _ => None,
            }
        }
        let (sp, ty, off) = walk(self, e)?;
        if !matches!(ty, CTy::Int(..) | CTy::BitInt(..) | CTy::Bool | CTy::Float(_)) {
            return None;
        }
        let k = self.constexpr_aggs[&sp].iter().find(|l| l.0 == off).map_or(0, |l| l.2);
        Some((ty, k))
    }

    /// The initialiser of a `constexpr` structure or array (C23 6.7.2, *Modern C* 5.6.5): every scalar in it is a constant
    /// that its type holds exactly, as for a scalar object. Gives the scalar members that are not zero, with their byte
    /// offsets, so that `s.m` can be a constant.
    pub(crate) fn constexpr_aggregate(&mut self, name: &str, span: Span, ty: &CTy, q: Quals, init: Option<&Init>) -> Option<Vec<(u32, CTy, i128)>> {
        if q.is_volatile {
            self.err("E-DECL", span, format!("'{name}': a 'constexpr' object cannot be 'volatile'"));
            return None;
        }
        let Some(init) = init else {
            self.err("E-DECL", span, format!("'{name}': a 'constexpr' object needs an initialiser"));
            return None;
        };
        let mut out = Vec::new();
        let ok = match init {
            Init::List(items, sp) => {
                let mut pos = 0;
                let r = self.cx_fill(name, ty, items, &mut pos, true, 0, &mut out);
                if r.is_some() && pos < items.len() {
                    self.err("E-INIT", *sp, format!("'{name}': too many initialisers"));
                    None
                } else {
                    r
                }
            }
            Init::Expr(e) => self.cx_scalar_or_string(name, ty, e, 0, &mut out),
        };
        ok.map(|()| out)
    }

    /// One initialiser expression for `ty`: a string for a character array, or a constant for a scalar.
    fn cx_scalar_or_string(&mut self, name: &str, ty: &CTy, e: &Expr, off: u32, out: &mut Vec<(u32, CTy, i128)>) -> Option<()> {
        match (ty, &e.k) {
            (CTy::Array(el, _), ExprK::Str(s) | ExprK::Str8(s)) if matches!(**el, CTy::Int(8, _, _)) => {
                let n = ty.size().unwrap_or(0) as usize;
                if s.len() > n {
                    self.err("E-INIT", e.span, format!("'{name}': a string of {} characters does not fit an array of {n}", s.len()));
                    return None;
                }
                for (i, b) in s.iter().enumerate() {
                    if *b != 0 {
                        out.push((off + i as u32, (**el).clone(), i128::from(*b)));
                    }
                }
                Some(())
            }
            (CTy::Int(..) | CTy::BitInt(..) | CTy::Bool | CTy::Float(_), _) => {
                let v = self.constexpr_leaf(name, ty, e)?;
                if v != 0 {
                    out.push((off, ty.clone(), v));
                }
                Some(())
            }
            (CTy::Ptr(..), _) => {
                let mark = self.cur.len();
                let v = self.rv(e)?;
                let evaluated = self.cur.len() != mark;
                self.cur.truncate(mark);
                if evaluated || v.k != Some(0) || v.ty.is_float() {
                    self.err("E-CONST", e.span, format!("'{name}': the only constant a 'constexpr' pointer can have is null"));
                    return None;
                }
                Some(())
            }
            _ => {
                self.unsupported(e.span, &format!("'{name}': 'constexpr' initialiser of {}", ty.name()));
                None
            }
        }
    }

    /// The items of a (braced, or with brace elision not) list for the structure, union or array `ty`, from `*pos` on.
    #[allow(clippy::too_many_arguments)]
    fn cx_fill(&mut self, name: &str, ty: &CTy, items: &[InitItem], pos: &mut usize, braced: bool, base: u32, out: &mut Vec<(u32, CTy, i128)>) -> Option<()> {
        // the members: byte offset, type, bit-field width
        let slots: Vec<(Option<String>, u32, CTy, Option<u8>)> = match ty {
            CTy::Array(el, len) => {
                let esz = el.size()?;
                let n = match len {
                    Len::Known(n) => *n,
                    // `int a[] = {...}`: the length is the initialiser's
                    _ => {
                        let sp = items.first().map_or_else(Span::default, |i| span_of(&i.init));
                        self.infer_len(el, &Init::List(items.to_vec(), sp))?
                    }
                };
                (0..n).map(|i| (None, i * esz, (**el).clone(), None)).collect()
            }
            CTy::Agg(a) => {
                let def = a.def.borrow();
                let def = def.as_ref()?;
                if def.flexible {
                    let sp = items.get(*pos).map_or_else(Span::default, |i| span_of(&i.init));
                    self.unsupported(sp, &format!("'{name}': 'constexpr' of a structure with a flexible array member"));
                    return None;
                }
                let n = if a.is_union { 1 } else { def.members.len() };
                def.members.iter().take(n).map(|m| (m.name.clone(), m.off, m.ty.clone(), m.bits.map(|b| b.1))).collect()
            }
            _ => return None,
        };
        let is_union = matches!(ty, CTy::Agg(a) if a.is_union);
        let mut idx = 0usize;
        while *pos < items.len() {
            let it = &items[*pos];
            if !it.desig.is_empty() {
                if !braced {
                    break;
                }
                if it.desig.len() > 1 {
                    self.unsupported(span_of(&it.init), &format!("'{name}': a nested designator in a 'constexpr' initialiser"));
                    return None;
                }
                idx = match &it.desig[0] {
                    Designator::Index(e) => {
                        let k = self.const_expr(e)?.k?;
                        if !matches!(ty, CTy::Array(..)) || k < 0 || k as usize >= slots.len() {
                            self.err("E-INIT", e.span, format!("'{name}': the index {k} is outside the array"));
                            return None;
                        }
                        k as usize
                    }
                    Designator::Field(f) => match slots.iter().position(|s| s.0.as_deref() == Some(f.as_str())) {
                        Some(i) if matches!(ty, CTy::Agg(a) if !a.is_union) => i,
                        _ if is_union => {
                            // a union takes the member it names: look it up in the whole definition
                            let CTy::Agg(a) = ty else { return None };
                            let Some((off, mty, _, bits)) = a.find(f) else {
                                self.err("E-INIT", span_of(&it.init), format!("'{name}': no member '{f}'"));
                                return None;
                            };
                            return self.cx_member(name, &mty, bits.map(|b| b.1), &it.init, items, pos, base + off, out);
                        }
                        _ => {
                            self.err("E-INIT", span_of(&it.init), format!("'{name}': no member '{f}'"));
                            return None;
                        }
                    },
                };
            }
            if idx >= slots.len() {
                if braced {
                    self.err("E-INIT", span_of(&it.init), format!("'{name}': too many initialisers"));
                    return None;
                }
                break;
            }
            let (_, off, mty, bw) = slots[idx].clone();
            self.cx_member(name, &mty, bw, &it.init, items, pos, base + off, out)?;
            idx += 1;
            if is_union && !braced && idx >= 1 {
                break;
            }
        }
        Some(())
    }

    /// One member's initialiser, at `items[*pos]`: braced, a single expression, or the start of an elided list.
    #[allow(clippy::too_many_arguments)]
    fn cx_member(&mut self, name: &str, mty: &CTy, bw: Option<u8>, init: &Init, items: &[InitItem], pos: &mut usize, off: u32, out: &mut Vec<(u32, CTy, i128)>) -> Option<()> {
        match init {
            Init::List(sub, _) => {
                *pos += 1;
                if matches!(mty, CTy::Array(..) | CTy::Agg(_)) {
                    let mut p = 0;
                    self.cx_fill(name, mty, sub, &mut p, true, off, out)?;
                    if p < sub.len() {
                        self.err("E-INIT", span_of(&sub[p].init), format!("'{name}': too many initialisers"));
                        return None;
                    }
                    Some(())
                } else {
                    // `int x = {1}` inside a list
                    if sub.len() != 1 {
                        self.err("E-INIT", span_of(init), format!("'{name}': a scalar takes one initialiser"));
                        return None;
                    }
                    let Init::Expr(e) = &sub[0].init else { return None };
                    self.cx_leaf_bits(name, mty, bw, e, off, out)
                }
            }
            Init::Expr(e) => {
                let whole = match mty {
                    CTy::Array(el, _) => matches!(e.k, ExprK::Str(_) | ExprK::Str8(_)) && matches!(**el, CTy::Int(8, _, _)),
                    _ => !matches!(mty, CTy::Agg(_)),
                };
                if whole {
                    *pos += 1;
                    self.cx_leaf_bits(name, mty, bw, e, off, out)
                } else if matches!(mty, CTy::Agg(_)) && self.is_object_of(e, mty) {
                    self.err("E-CONST", e.span, format!("'{name}': an object is not a constant in a 'constexpr' initialiser"));
                    None
                } else {
                    // brace elision: the nested aggregate takes as many items as it has members
                    self.cx_fill(name, mty, items, pos, false, off, out)
                }
            }
        }
    }

    fn cx_leaf_bits(&mut self, name: &str, mty: &CTy, bw: Option<u8>, e: &Expr, off: u32, out: &mut Vec<(u32, CTy, i128)>) -> Option<()> {
        if let Some(w) = bw {
            let v = self.constexpr_leaf(name, mty, e)?;
            if v < 0 || v >= (1i128 << w) {
                self.err("E-CONST", e.span, format!("'{name}': the value {v} does not fit a bit-field of {w} bits, so a 'constexpr' object cannot hold it exactly"));
                return None;
            }
            // bit-fields are not folded: `s.m` of one is read from the object
            return Some(());
        }
        self.cx_scalar_or_string(name, mty, e, off, out)
    }

    /// `__eeprom T name;` (XC8 DS-50002737L 5.4.5.1): an object in data EEPROM, one after another from byte 0 in the order
    /// declared. Its initial value, zeros without an initialiser, is in the hex file; start-up code leaves it alone.
    #[allow(clippy::too_many_arguments)]
    fn declare_eeprom(&mut self, name: &str, span: Span, at: Span, ty: CTy, q: Quals, storage: Storage, init: Option<&Init>) {
        // `__EEPROM_DATA` makes objects of this kind that nothing names: any part with data EEPROM takes their bytes
        let data_only = name.starts_with("__eeprom_data");
        let size = self.dev.memory.eeprom.size;
        if size == 0 || self.dev.device.family == "dspic33" || !data_only && self.dev.device.family != "pic16e" {
            self.err("E-UNSUPPORTED", at, "'__eeprom' is for the mid-range parts that have data EEPROM, as in XC8");
            self.refuse(name);
            return;
        }
        let global = self.fid.is_none();
        let linked = global || storage == Storage::Extern;
        let link = if linked { self.object_linkage(name, storage, span) } else { Linkage::Internal };
        if global && storage == Storage::Static && link == Linkage::Internal {
            self.internal.insert(name.to_string());
        }
        let defines = !(storage == Storage::Extern && init.is_none());
        if link != Linkage::Internal && !self.import_object(name, span, &ty, q, link, defines) {
            return;
        }
        let scope = if linked { 0 } else { self.scopes.len() - 1 };
        let prior = match self.scopes[scope].remove(name) {
            None => None,
            Some(Sym::Obj(o)) if linked && matches!(o.loc, Loc::Eeprom(_)) && redeclares(&o.ty, &ty) && same_quals(o.q, q) => Some(o),
            Some(other) => {
                self.scopes[scope].insert(name.to_string(), other);
                self.err("E-REDECL", span, format!("'{name}' is redeclared"));
                return;
            }
        };
        let (ty, bytes) = match init {
            Some(_) if ty.base_elem().is_wide() => {
                self.err("E-UNSUPPORTED", span, format!("'{name}': an initial value for a 'long long' or a complex number in EEPROM is not supported; write it from the program"));
                return;
            }
            Some(init) => {
                // the bytes are built as those of a constant table, then taken from it
                let errors = self.diags.error_count();
                let constant = Quals { is_const: true, is_volatile: false, ..q };
                self.declare_object_here(name, span, ty, constant, if global { Storage::None } else { Storage::Static }, Some(init));
                let made = self.scopes.last().unwrap().get(name).cloned();
                self.scopes.last_mut().unwrap().remove(name);
                if self.diags.error_count() > errors {
                    return;
                }
                match made {
                    Some(Sym::Obj(Obj { ty, loc: Loc::Flash(i), .. })) if !self.flash[i].has_addresses() => {
                        (ty, std::mem::take(&mut self.flash[i].bytes))
                    }
                    _ => {
                        self.err("E-CONST", span, format!("the initial value of '{name}' cannot be put in EEPROM (it must be constants: integers up to 32 bits and 'float', alone, in arrays or in structures, with no addresses)"));
                        return;
                    }
                }
            }
            None => {
                let Some(n) = ty.size() else {
                    self.err("E-TYPE", span, format!("'{name}' has incomplete type '{}': an '__eeprom' array needs its length or its initialiser here", ty.name()));
                    return;
                };
                (ty, vec![0; n as usize])
            }
        };
        let start = match &prior {
            Some(Obj { loc: Loc::Eeprom(a), .. }) => {
                let slot = self.ee.iter_mut().find(|e| e.1 == *a && e.0 == name);
                if let Some(e) = slot.filter(|_| init.is_some()) {
                    if e.3 {
                        self.err("E-REDECL", span, format!("'{name}' is defined twice"));
                        return;
                    }
                    e.2 = bytes;
                    e.3 = true;
                }
                *a
            }
            _ => {
                let start = self.ee.last().map_or(0, |e| e.1 + e.2.len() as u32);
                if u64::from(start) + bytes.len() as u64 > u64::from(size) {
                    self.err("E-CONST", span, format!("'{name}' does not fit in data EEPROM, which has {size} bytes on this part"));
                    return;
                }
                self.ee.push((name.to_string(), start, bytes, init.is_some()));
                start
            }
        };
        let ob = Obj { ty, q, loc: Loc::Eeprom(start), defined: defines, has_init: false, bits: None, span };
        self.scopes[scope].insert(name.to_string(), Sym::Obj(ob.clone()));
        if linked && !global {
            self.define(name, Sym::Obj(ob));
        }
        if link != Linkage::Internal {
            self.publish_object(name, span, link);
        }
    }

    /// `__bit name;` without `__at` (XC8 DS-50002737L 5.3.2.1): a bit of a byte the compiler allocates, eight bits to a byte,
    /// cleared at start-up unless `__persistent`. It is held as a one-bit unsigned field. A declaration takes the bit, so
    /// that code before the definition, in this file or another, refers to the same one.
    fn declare_bit(&mut self, name: &str, span: Span, q: Quals, storage: Storage, persistent: bool, has_init: bool) {
        if has_init {
            self.err("E-DECL", span, format!("'{name}' is a '__bit' object and cannot have an initialiser: it is 0 at start-up, and code must set it"));
            return;
        }
        let global = self.fid.is_none();
        let linked = global || storage == Storage::Extern;
        let link = if linked { self.object_linkage(name, storage, span) } else { Linkage::Internal };
        if global && storage == Storage::Static && link == Linkage::Internal {
            self.internal.insert(name.to_string());
        }
        let defines = storage != Storage::Extern;
        let ty = CTy::Int(8, false, Kind::Std);
        if link != Linkage::Internal && !self.import_object(name, span, &ty, q, link, defines) {
            return;
        }
        let found = if linked { self.scopes[0].get(name) } else { self.scopes.last().unwrap().get(name) };
        let ob = match found.cloned() {
            None => {
                let key = (q.is_volatile, persistent);
                let (v, bit) = match self.bit_bytes.get(&key) {
                    Some(&(v, bit)) if bit < 8 => (v, bit),
                    _ => {
                        let v = self.new_var("C___BITS".into(), "__bits", &ty, VarKind::Global, None, q.is_volatile);
                        if persistent {
                            self.persistent.insert(v);
                        }
                        (v, 0)
                    }
                };
                self.bit_bytes.insert(key, (v, bit + 1));
                Obj { ty, q, loc: Loc::Var(v), defined: defines, has_init: false, bits: Some((bit, 1)), span }
            }
            // the byte was chosen at the first declaration: one that says otherwise about start-up cannot be honoured
            Some(Sym::Obj(Obj { loc: Loc::Var(v), bits: Some(_), .. })) if linked && persistent != self.persistent.contains(&v) && (persistent || defines) => {
                self.err("E-REDECL", span, format!("'{name}' is '__persistent' in one declaration and not in another: write it on every declaration"));
                self.refuse(name);
                return;
            }
            // a second declaration of the same object
            Some(Sym::Obj(mut o)) if linked && o.bits.is_some() && matches!(o.loc, Loc::Var(_)) && same_quals(o.q, q) => {
                o.defined |= defines;
                o
            }
            Some(_) => {
                self.err("E-REDECL", span, format!("'{name}' is redeclared"));
                return;
            }
        };
        if linked {
            self.scopes[0].insert(name.to_string(), Sym::Obj(ob.clone()));
            if !global {
                self.define(name, Sym::Obj(ob));
            }
        } else {
            self.define(name, Sym::Obj(ob));
        }
        if link != Linkage::Internal {
            self.publish_object(name, span, link);
        }
    }

    /// After a declaration of the object `name`: what `__persistent` and an initialiser say about its start-up. XC8 allows
    /// the qualifier on objects with static storage duration, and ignores it, with a warning, on one that is given an
    /// initial value (DS-50002737L 5.3.9.5).
    fn note_persistent(&mut self, name: &str, span: Span, spec: &DeclSpec, has_init: bool) {
        let static_duration = self.fid.is_none() || matches!(spec.storage, Storage::Static | Storage::Extern);
        if spec.persistent.is_some() && !static_duration {
            self.err("E-DECL", span, format!("'{name}' is an automatic variable and cannot be '__persistent' (declare it 'static')"));
            return;
        }
        let found = if self.fid.is_none() { self.scopes[0].get(name) } else { self.scopes.last().unwrap().get(name) };
        let Some(Sym::Obj(Obj { loc: Loc::Var(v), .. })) = found else { return };
        let v = *v;
        if self.even_specs.contains(&spec.span) {
            self.even_vars.insert(v);
        }
        if has_init {
            self.initialised.insert(v);
        }
        if spec.persistent.is_some() {
            if has_init {
                self.diags.warn("W-PERSISTENT", span, format!("'{name}' has an initial value, so '__persistent' is ignored"));
            } else {
                self.persistent.insert(v);
            }
        }
    }

    /// `__persistent` where no object is declared.
    fn refuse_persistent(&mut self, spec: &DeclSpec, what: &str) {
        if let Some(sp) = spec.persistent {
            self.err("E-DECL", sp, format!("{what} cannot be '__persistent'"));
        }
    }

    /// `T name __at(addr);` (XC8): an object at a fixed address of data memory, which is where the device header puts every
    /// special function register. For a `__bit` the number is a bit address, `byte * 8 + bit`. The object is not allocated
    /// and takes no start-up code; it is the same memory under every name that gives the same address.
    #[allow(clippy::too_many_arguments)]
    fn declare_at(
        &mut self,
        name: &str,
        span: Span,
        ty: CTy,
        q: Quals,
        storage: Storage,
        is_bit: bool,
        at: &Expr,
        init: Option<&Init>,
    ) {
        let link = if self.fid.is_none() {
            self.object_linkage(name, storage, span)
        } else {
            Linkage::Internal
        };
        // any number of files may declare the same register
        if link != Linkage::Internal && !self.import_object(name, span, &ty, q, link, false) {
            return;
        }
        self.declare_at_here(name, span, ty, q, storage, is_bit, at, init);
        if link != Linkage::Internal {
            self.publish_object(name, span, link);
        }
    }

    /// `const T name __at(a) = ...;`: the object's bytes are built as those of any constant table, then taken from it
    /// and placed at `a`. Uses of the name read that address, as they do those of an `extern` one.
    #[allow(clippy::too_many_arguments)]
    fn place_const(&mut self, name: &str, span: Span, ty: CTy, q: Quals, a: u32, at_span: Span, storage: Storage, init: &Init) {
        // each file may have its own `static` of one name
        let owner = (storage == Storage::Static).then_some(self.unit);
        if !self.fixed_names.insert((name.to_string(), owner)) {
            self.err("E-REDECL", span, format!("'{name}' is defined twice"));
            return;
        }
        if self.dev.device.family == "dspic33" {
            self.unsupported(span, "an initialised object placed with '__at' on the dsPIC33");
            return;
        }
        let prior = self.scopes[0].remove(name);
        if let Some(Sym::Obj(o)) = &prior
            && !(matches!(o.loc, Loc::Rom(p) if p == a) && redeclares(&o.ty, &ty) && same_quals(o.q, q)) {
                let d = self.diags.error_with("E-REDECL", span, format!("'{name}' is redeclared with a different type or address"));
                d.note(o.span, "previous declaration is here");
                d.help("write '__at' on the earlier declaration too");
                self.failed = true;
                return;
            }
        let errors = self.diags.error_count();
        self.declare_object_here(name, span, ty, q, Storage::None, Some(init));
        if self.diags.error_count() > errors {
            return;
        }
        let Some(Sym::Obj(mut o)) = self.scopes[0].get(name).cloned() else { return };
        let Loc::Flash(i) = o.loc else {
            self.err("E-CONST", span, format!("'{name}' cannot be kept in program memory, so it cannot be placed with '__at'"));
            return;
        };
        if self.flash[i].has_addresses() {
            self.err("E-CONST", span, format!("'{name}' holds addresses of other objects, which is not supported with '__at'"));
            return;
        }
        let bytes = std::mem::take(&mut self.flash[i].bytes);
        let size = self.dev.memory.program.size;
        if u64::from(a) + bytes.len() as u64 > u64::from(size) {
            self.err("E-CONST", at_span, format!("'{name}' would end past program memory, whose size on this part is 0x{size:X}"));
            return;
        }
        self.fixed.push((name.to_string(), a, bytes));
        o.loc = Loc::Rom(a);
        self.scopes[0].insert(name.to_string(), Sym::Obj(o));
    }

    /// Whether every byte from `addr` is general-purpose RAM or a register of the part.
    pub(crate) fn in_data_memory(&self, addr: u32, bytes: u32) -> bool {
        let data = &self.dev.memory.data;
        (addr..addr.saturating_add(bytes)).all(|a| {
            data.gpr.iter().any(|g| g.start <= a && a < g.end)
                || data.sfr.iter().any(|r| r.contains(a))
                || self.dev.sfr.iter().any(|s| s.addr == a)
                // the core registers and the common RAM of the mid-range parts are seen in every bank
                || self.dev.device.family == "pic16e" && (a & 0x7F < 0x0C || a & 0x7F >= 0x70)
        })
    }

    /// The last address of data memory: the highest special function register or general-purpose byte of the part.
    fn data_end(&self) -> u32 {
        let gpr = self.dev.memory.data.gpr.iter().map(|g| g.end.saturating_sub(1)).max().unwrap_or(0);
        let sfr = self.dev.sfr.iter().map(|s| s.addr).max().unwrap_or(0);
        gpr.max(sfr)
    }

    #[allow(clippy::too_many_arguments)]
    fn declare_at_here(
        &mut self,
        name: &str,
        span: Span,
        ty: CTy,
        q: Quals,
        storage: Storage,
        is_bit: bool,
        at: &Expr,
        init: Option<&Init>,
    ) {
        if self.fid.is_some() {
            self.unsupported(span, "'__at' on an object inside a function");
            self.refuse(name);
            return;
        }
        // a `const` object with an initialiser is put in program memory at that address (XC8 DS-50002737L 5.4.4.2)
        if init.is_some() && !(q.is_const && !q.is_volatile && !is_bit) {
            self.err(
                "E-DECL",
                span,
                format!("'{name}' is placed with __at: only a 'const' object in program memory can also be initialised"),
            );
            self.refuse(name);
            return;
        }
        if !matches!(storage, Storage::None | Storage::Extern) && !(storage == Storage::Static && init.is_some()) {
            self.err(
                "E-DECL",
                span,
                "'__at' needs a plain or 'extern' declaration at file scope",
            );
            self.refuse(name);
            return;
        }
        // an array may take its length from its initialiser, and an `extern` declaration of one may leave it to the definition
        let sized_later = matches!(ty, CTy::Array(_, Len::Unknown)) && q.is_const && !is_bit && (init.is_some() || storage == Storage::Extern);
        if ty.size().is_none() && !sized_later || matches!(ty, CTy::Void | CTy::Func(_)) {
            self.err(
                "E-TYPE",
                span,
                format!("'{name}' has incomplete type '{}'", ty.name()),
            );
            self.refuse(name);
            return;
        }
        let Some(v) = self.const_expr(at) else {
            self.refuse(name);
            return;
        };
        let Some(a) = v.k.filter(|a| (0..=0xFF_FFFF).contains(a)) else {
            self.err(
                "E-CONST",
                at.span,
                "the address of '__at' must be a constant between 0 and 0xFFFFFF",
            );
            self.refuse(name);
            return;
        };
        // a `const` object placed with `__at` is in program memory, as XC8 has it (Microchip's device headers declare the
        // configuration words so): any address the table pointer reaches
        if q.is_const && !is_bit {
            // the object's last byte, as well as its first, must be in program memory
            let size = i128::from(ty.size().unwrap_or(1).max(1));
            if a + size - 1 > 0x3F_FFFF {
                self.err(
                    "E-CONST",
                    at.span,
                    "a 'const' object placed with '__at' is in program memory, whose addresses end at 0x3FFFFF",
                );
                self.refuse(name);
                return;
            }
            let a = a as u32;
            if let Some(Sym::Func(_) | Sym::Typedef(..) | Sym::EnumConst(..)) = self.scopes[0].get(name) {
                self.err("E-REDECL", span, format!("'{name}' redeclared as a different kind of symbol"));
                return;
            }
            if let Some(init) = init {
                self.place_const(name, span, ty, q, a, at.span, storage, init);
                return;
            }
            if let Some(Sym::Obj(o)) = self.scopes[0].get(name) {
                if !(matches!(o.loc, Loc::Rom(p) if p == a) && redeclares(&o.ty, &ty)) {
                    let d = self.diags.error_with(
                        "E-REDECL",
                        span,
                        format!("'{name}' is redeclared with a different type or address"),
                    );
                    d.note(o.span, "previous declaration is here");
                    self.failed = true;
                }
                return;
            }
            // above the program memory of the part and below the ID locations there is nothing to read
            let flash_end = self.dev.memory.program.start + self.dev.memory.program.size;
            let ids = self.dev.memory.user_id.start;
            if self.dev.device.family != "dspic33" && a < ids && a + size as u32 > flash_end {
                self.diags.warn(
                    "W-AT",
                    span,
                    format!(
                        "'{name}' is placed at {a:#X}, past the end of program memory, which is at {:#X} on the {}",
                        flash_end - 1,
                        self.dev.device.name
                    ),
                );
            }
            let ob = Obj { ty, q, loc: Loc::Rom(a), defined: true, has_init: false, bits: None, span };
            self.scopes[0].insert(name.to_string(), Sym::Obj(ob));
            return;
        }
        // data memory ends with the last register or general-purpose byte of the part: 0xFFF on the PIC18F27Q10 and the K22
        // parts, higher on the PIC18-Q41, whose addresses are 14 bits (DS40002214G figure 9-3)
        let data_end = self.data_end();
        if !is_bit && a > i128::from(data_end) {
            self.off_data.insert(name.to_string(), a as u32);
            return;
        }
        if !is_bit && a + i128::from(ty.size().unwrap_or(1).max(1)) - 1 > i128::from(data_end) {
            self.err(
                "E-CONST",
                at.span,
                format!("'{name}' would run past the end of data memory, which is at 0x{data_end:X} on this part"),
            );
            self.refuse(name);
            return;
        }
        if is_bit && a / 8 > i128::from(data_end) {
            self.err(
                "E-CONST",
                at.span,
                "the bit address of '__at' is outside data memory",
            );
            return;
        }
        let (addr, bits) = if is_bit {
            (
                u32::try_from(a / 8).unwrap_or(0),
                Some(((a % 8) as u8, 1u8)),
            )
        } else {
            (u32::try_from(a).unwrap_or(0), None)
        };
        if let Some(Sym::Obj(o)) = self.scopes[0].get(name) {
            let same =
                matches!(&o.loc, Loc::Abs(p, _) if *p == addr) && o.bits == bits && o.ty == ty;
            if !same {
                let d = self.diags.error_with(
                    "E-REDECL",
                    span,
                    format!("'{name}' is redeclared with a different type or address"),
                );
                d.note(o.span, "previous declaration is here");
                if matches!(o.loc, Loc::Var(_) | Loc::Flash(_)) {
                    d.help("write '__at' on the earlier declaration too (in the header the files share)");
                }
                self.failed = true;
            }
            return;
        }
        if let Some(Sym::Func(_) | Sym::Typedef(..) | Sym::EnumConst(..)) = self.scopes[0].get(name) {
            self.err(
                "E-REDECL",
                span,
                format!("'{name}' redeclared as a different kind of symbol"),
            );
            return;
        }
        // the assembler knows the register under its own name, not under the C alias (`LATBbits`, `ACC0`): name the byte
        // by the register at that address, or by the number when none is there
        let sym = if self
            .dev
            .sfr
            .iter()
            .any(|s| s.name == name && s.addr == addr)
        {
            name.to_string()
        } else if let Some(s) = self.dev.sfr.iter().find(|s| s.addr == addr) {
            s.name.clone()
        } else {
            format!("0x{addr:X}")
        };
        // address 0 is what a null data pointer holds: `&name` would compare equal to it (XC8 DS-50002737L 5.4.4.1 says
        // not to place an object there)
        // (not for a register the device really has there: INDF0 of the PIC16, which the device header declares)
        if addr == 0 && bits.is_none() && !self.dev.sfr.iter().any(|s| s.addr == 0 && (s.name == name || format!("{}bits", s.name) == name)) {
            self.diags.warn(
                "W-AT",
                span,
                format!("'{name}' is placed at address 0, so its address is a null pointer"),
            );
        }
        let bytes = if bits.is_some() { 1 } else { ty.size().unwrap_or(1).max(1) };
        if !self.in_data_memory(addr, bytes) {
            self.diags.warn(
                "W-AT",
                span,
                format!("'{name}' is placed at {addr:#X}, where the {} has no RAM or register", self.dev.device.name),
            );
        }
        // in general-purpose RAM the bytes are the program's, as XC8 has it (DS-50002737L 5.4.4.1): nothing else is put there
        let end = addr + bytes;
        if self.dev.memory.data.gpr.iter().any(|g| !g.system && addr < g.end && g.start < end) {
            self.at_ranges.push((addr, end));
        } else if self.dev.device.family == "pic16e" {
            // The common RAM (x70-x7F) is the same bytes in every bank; the description lists the one in bank 0.
            let (lo, hi) = (addr & 0x7F, (end - 1) & 0x7F);
            let common = |a: u32| (0x70..0x80).contains(&a);
            if addr >= 0x80 && addr >> 7 == (end - 1) >> 7 && common(lo) && common(hi) {
                self.at_ranges.push((lo, hi + 1));
            }
        }
        let ob = Obj {
            ty,
            q,
            loc: Loc::Abs(addr, sym),
            defined: true,
            has_init: false,
            bits,
            span,
        };
        self.scopes[0].insert(name.to_string(), Sym::Obj(ob));
    }

    pub(crate) fn static_assert(&mut self, e: &Expr, msg: &str, span: Span) {
        if let Some(v) = self.const_expr(e)
            && v.k == Some(0)
        {
            self.err(
                "E-STATIC-ASSERT",
                span,
                format!("static assertion failed: {msg}"),
            );
        }
    }

    pub fn run(&mut self, items: &[Item]) {
        for it in items {
            match it {
                Item::Decl(d) => self.decl(d),
                Item::Func(f) => self.function(f),
                Item::StaticAssert(e, m, s) => self.static_assert(e, m, *s),
            }
        }
    }

    /// A call through a function pointer calls the dispatcher of the signature, `d(number, arguments...)`. Its body is a chain
    /// of tests of the number against every function of that signature whose address is taken, each a direct call, so the
    /// call graph the back end sees is complete and exact. A number that names nothing (null) does nothing.
    pub(crate) fn dispatcher_for(&mut self, fty: &Rc<FnTy>, span: Span) -> FuncId {
        if let Some((_, d)) = self
            .dispatchers
            .iter()
            .find(|(t, _)| equivalent_signature(t, fty))
        {
            return *d;
        }
        let id = self.funcs.len();
        let asm = self.unique(format!("__icall{}", self.dispatchers.len()));
        let mut params = vec![self.new_var(
            format!("{asm}__fn"),
            "fn",
            &CTy::Int(8, false, Kind::Std),
            VarKind::Param,
            Some(id),
            false,
        )];
        for (i, pt) in fty.params.iter().enumerate() {
            params.push(self.new_var(
                format!("{asm}__a{i}"),
                "arg",
                pt,
                VarKind::Param,
                Some(id),
                false,
            ));
        }
        let result = (fty.ret != CTy::Void).then(|| {
            self.new_var(
                format!("{asm}__RESULT"),
                "Result",
                &fty.ret,
                VarKind::Result,
                Some(id),
                false,
            )
        });
        self.funcs.push(None);
        self.fsyms.push(FuncInfo {
            name: "(call through a pointer)".into(),
            ty: Rc::new(FnTy {
                ret: fty.ret.clone(),
                params: std::iter::once(CTy::Int(8, false, Kind::Std))
                    .chain(fty.params.iter().cloned())
                    .collect(),
                variadic: false,
                unspecified: false,
            }),
            params,
            result,
            ret_ptr: None,
            defined: true,
            called: true,
            span,
            asm,
            proto: None,
            def_ty: None,
            def_unit: 0,
            inline_def: None,
            va: None,
        });
        self.dispatchers.push((fty.clone(), id));
        id
    }

    /// Whether the program has to be lowered again with `ram_tables`: a table of addresses is in program memory, and a
    /// pointer to `const` is made into a data pointer or a number somewhere, or assembly names the table. In C the first may
    /// still read the object it points to, and which object that is, is not known. A function of the library's headers counts
    /// only when the program reaches it.
    pub fn tables_wanted_in_ram(&self) -> bool {
        if self.ram_tables || self.moved_tables.is_empty() {
            return false;
        }
        let ours = |f: FuncId| !self.builtin_files.contains(&self.fsyms[f].span.file);
        let root = |f: FuncId| ours(f) || self.fsyms[f].called && !self.call_edges.iter().any(|e| e.1 == f);
        let mut used: Vec<bool> = (0..self.fsyms.len()).map(root).collect();
        let mut todo: Vec<FuncId> = (0..used.len()).filter(|&f| used[f]).collect();
        while let Some(f) = todo.pop() {
            for &(a, b, _) in &self.call_edges {
                if a == f && !used[b] {
                    used[b] = true;
                    todo.push(b);
                }
            }
        }
        let named = |text: &str| self.moved_tables.iter().any(|t| text.contains(t.as_str()));
        self.const_lost.iter().any(|f| f.is_none_or(|f| used[f]))
            || self.va_ptrs.iter().any(|(f, _, u)| matches!(u, VaPtr::ReadData(_)) && used[*f])
            || self.asm_modules.iter().any(|m| named(&m.1))
            || self.asm_lines.iter().any(|l| named(l))
    }

    /// The variadic functions that are passed a string literal and may take a pointer as a data pointer, which cannot
    /// reach program memory: the literal needs a copy in RAM, and the call has to be lowered again with one (`va_copy`).
    /// The `va_arg`s that count are those that may read its list (`may_read_list`); a copy that turns out not to be needed
    /// costs only RAM.
    fn va_literals_to_copy(&self) -> HashSet<FuncId> {
        let reads: Vec<FuncId> = self.va_ptrs.iter().filter(|u| matches!(u.2, VaPtr::ReadData(_))).map(|u| u.0).collect();
        self.va_ptrs
            .iter()
            .filter(|(f, _, u)| matches!(u, VaPtr::Passed { literal: true, .. }) && reads.iter().any(|&g| self.may_read_list(*f, g)))
            .map(|u| u.0)
            .collect()
    }

    /// Whether a `va_arg` in `g` may read the variable arguments of `f`: it is `f`, or `f` reaches it and its list can be
    /// handed on to it, which for a function with `...` of its own takes a parameter of the type of a `va_list` (or of a
    /// pointer to one).
    fn may_read_list(&self, f: FuncId, g: FuncId) -> bool {
        let list = |t: &CTy| matches!(t, CTy::Ptr(c, q) if matches!(**c, CTy::Int(8, false, _)) && !q.is_const);
        let takes_list = |t: &CTy| list(t) || matches!(t, CTy::Ptr(p, _) if list(p));
        let info = &self.fsyms[g];
        g == f || (info.va.is_none() || info.ty.params.iter().any(takes_list)) && self.reaches(f, g)
    }

    /// A variable argument that is a pointer goes as a generic pointer, and `va_arg` of a data pointer converts it back
    /// (ADR 0006): right for a data address, but a program-memory address has no data form. Which `va_arg` takes which
    /// argument is not known, so this is decided for each function: a pointer to `const` passed to a function with a
    /// `va_arg` of a data pointer may be lost. Refused when the argument is known to be in program memory (a string
    /// literal, a `const` object) and every `va_arg` of a pointer in the function takes a data pointer; otherwise warned
    /// about, as converting a pointer to `const` to a data pointer without a cast is. A literal has a copy in RAM by now
    /// and is not here (`va_literals_to_copy`). A `va_list` may be handed on: the
    /// `va_arg`s of other functions that may read it (`may_read_list`) count too, for the warning only (they may read
    /// other lists).
    fn check_va_pointers(&mut self) {
        let uses = std::mem::take(&mut self.va_ptrs);
        let mut said = HashSet::new();
        for &(f, span, ref u) in &uses {
            let VaPtr::Passed { flash, .. } = *u else { continue };
            if !said.insert((f, span.file, span.line, span.col)) {
                continue;
            }
            // the reads of f itself, then those of the functions its list may be handed to
            let reads_of = |g: FuncId| self.may_read_list(f, g);
            let mut own_data = None;
            let mut other_data = None;
            let mut generic = false;
            for (g, s, u) in &uses {
                if !matches!(u, VaPtr::ReadData(_) | VaPtr::ReadGeneric) || !reads_of(*g) {
                    continue;
                }
                match u {
                    VaPtr::ReadData(t) if *g == f => own_data = own_data.or(Some((*s, t.clone()))),
                    VaPtr::ReadData(t) => other_data = other_data.or(Some((*s, t.clone()))),
                    _ => generic = true,
                }
            }
            let Some((at, ty)) = own_data.clone().or(other_data) else { continue };
            let name = self.fsyms[f].name.clone();
            if flash && !generic && own_data.is_some() {
                let d = self.diags.error_with(
                    "E-TYPE",
                    span,
                    format!(
                        "this argument is an address in program memory, and '{name}' takes its variable arguments with va_arg as '{ty}', a data pointer, which cannot reach it"
                    ),
                );
                d.note(at, "va_arg takes a data pointer here");
                d.help("take a pointer to const: va_arg(ap, const ...)");
                self.failed = true;
            } else {
                let d = self.diags.warn_with(
                    "W-PTR-QUAL",
                    span,
                    format!(
                        "a pointer to const passed to '{name}', where a variable argument is taken with va_arg as '{ty}': if this one is, the qualifier is discarded, and an address in program memory would be lost"
                    ),
                );
                d.note(at, "va_arg takes a data pointer here");
            }
        }
        self.va_ptrs = uses;
    }

    /// A pointer to a local of a recursive function is not valid in the next level (section 5.7.3 of the manual), which
    /// has its own object at the same address: refused where the address is handed to a call that can come back.
    fn check_recursive_addresses(&mut self) {
        let fsyms = &self.fsyms;
        let found = backend::opt::frame_addresses_into_recursion(&self.funcs, &self.vars, &|g| fsyms.get(g).is_some_and(|f| f.ty.ret.is_pointer()));
        let mut said = HashSet::new();
        for (f, span, v) in found {
            if !said.insert((span.file, span.line, span.col)) {
                continue;
            }
            let func = self.fsyms[f].name.clone();
            let var = &self.vars[v];
            // a temporary or a compound literal has no name to give
            let what = if var.kind == VarKind::Hidden { "a temporary object".to_string() } else { format!("'{}'", var.name) };
            let d = self.diags.error_with(
                "E-UNSUPPORTED",
                span,
                format!("the address of {what}, a local of the recursive function '{func}', may be passed or stored here where a call that can come back to '{func}' can use it"),
            );
            d.help("the next level has its own object at the same address (user's guide, section 5.7.3): make it 'static' or a global, or pass its value");
            self.failed = true;
        }
    }

    /// The result of a function that returns a structure is written through an address of a variable of the caller. When the
    /// call can come back round to the caller (recursion), the back end restores the caller's variables after the call and the
    /// result would be lost, so such a call is refused.
    /// Whether `from` can call `to`, directly or through other functions (or is it).
    pub(crate) fn reaches(&self, from: FuncId, to: FuncId) -> bool {
        let mut seen = vec![false; self.fsyms.len()];
        let mut todo = vec![from];
        seen[from] = true;
        while let Some(f) = todo.pop() {
            if f == to {
                return true;
            }
            for &(a, b, _) in &self.call_edges {
                if a == f && !seen[b] {
                    seen[b] = true;
                    todo.push(b);
                }
            }
        }
        false
    }

    /// What the assembly modules and the C program name of each other. The labels of the modules are kept for the check that
    /// no interrupt routine reaches one, made once the whole program is there. A routine a module defines as `_name:` is the body of
    /// the C function `name`, which takes no parameters and gives no result: the function calls it. An object a module names
    /// (`C_name`) is kept, and is `volatile`. A module cannot call a C function (its frame and stack depth would not be
    /// counted), nor can an interrupt routine reach a module (the registers it changes would not be saved).
    fn link_asm_modules(&mut self) {
        let modules = std::mem::take(&mut self.asm_modules);
        if modules.is_empty() {
            return;
        }
        let dspic = self.dev.device.family == "dspic33";
        let word = |c: char| c.is_ascii_alphanumeric() || c == '_' || c == '$' || c == '?';
        let mut labels = HashSet::new();
        let mut named = std::collections::BTreeMap::new();
        for (file, text) in &modules {
            for line in module_code(text).lines() {
                let code = line.split(';').next().unwrap_or("").trim();
                if let Some((label, _)) = code.split_once(':')
                    && label.chars().all(word)
                {
                    labels.insert(label.to_string());
                }
                for w in code.split(|c: char| !word(c)).filter(|w| w.starts_with("C_")) {
                    named.entry(w.to_string()).or_insert_with(|| file.clone());
                }
            }
        }
        self.module_labels = labels.clone();
        let mut kept = Vec::new();
        for (name, file) in &named {
            if let Some(f) = self.fsyms.iter().find(|f| f.asm == *name) {
                let (sp, f) = (f.span, f.name.clone());
                self.err("E-UNSUPPORTED", sp, format!("{file} names the C function '{f}': an assembly module cannot call C"));
            } else if let Some(v) = self.vars.iter().position(|v| v.asm == *name && v.owner.is_none()) {
                self.vars[v].volatile = true;
                kept.push(if dspic { format!(".global {name}") } else { format!("GLOBAL {name}") });
            }
        }
        if !kept.is_empty() {
            self.startup.push(S { st: St::Asm(kept), span: Span::default() });
        }
        for id in 0..self.fsyms.len() {
            let f = &self.fsyms[id];
            let routine = format!("_{}", f.name);
            if f.defined || !labels.contains(&routine) {
                continue;
            }
            let (sp, name, asm) = (f.span, f.name.clone(), f.asm.clone());
            if !f.params.is_empty() || f.result.is_some() || f.ty.ret != CTy::Void {
                self.err("E-UNSUPPORTED", sp, format!("'{name}' is defined in assembly, so it takes no parameters and gives no result (pass values in 'volatile' objects)"));
                continue;
            }
            self.fsyms[id].defined = true;
            if self.funcs.len() <= id {
                self.funcs.resize_with(id + 1, || None);
            }
            self.funcs[id] = Some(Func {
                asm,
                name,
                params: vec![],
                result: None,
                body: vec![
                    S { st: St::Asm(if dspic { vec![format!(".global {routine}"), format!("call {routine}")] } else { vec![format!("GLOBAL {routine}"), format!("call {routine}")] }), span: sp },
                    S { st: St::Return, span: sp },
                ],
                span: sp,
                reg: false,
                no_inline: false,
            });
        }
    }

    /// `<setjmp.h>`: `__setjmp_save` and `longjmp` stay routines of their own, and after each call of the first a line of
    /// assembly marks the place `longjmp` comes back to, so that the back end keeps nothing in a register, a bank or storage
    /// shared with another variable across it. Refused: a recursive routine that calls `setjmp` (the next level uses the
    /// same frame), and either function reached from an interrupt.
    fn setjmp_calls(&mut self, isrs: &[(FuncId, Level)]) {
        let ours = |name: &str| self.fsyms.iter().position(|f| f.name == name && self.builtin_files.contains(&f.span.file));
        let (Some(save), Some(jump)) = (ours("__setjmp_save"), ours("longjmp")) else { return };
        let reach_from = |from: FuncId| {
            let mut seen = vec![false; self.fsyms.len()];
            let mut todo = vec![from];
            while let Some(f) = todo.pop() {
                for &(a, b, _) in &self.call_edges {
                    if a == f && !seen[b] {
                        seen[b] = true;
                        todo.push(b);
                    }
                }
            }
            seen
        };
        let mut errors = Vec::new();
        for &(a, b, span) in &self.call_edges {
            if b == save && reach_from(a)[a] {
                errors.push((span, format!("'setjmp' in the recursive function '{}'", self.fsyms[a].name)));
            }
        }
        for &(isr, _) in isrs {
            let reached = reach_from(isr);
            if reached[save] || reached[jump] {
                errors.push((self.fsyms[isr].span, format!("'setjmp' or 'longjmp' in the interrupt function '{}' or a function it calls", self.fsyms[isr].name)));
            }
        }
        for (span, what) in errors {
            self.unsupported(span, &what);
        }
        for (id, f) in self.funcs.iter_mut().enumerate() {
            let Some(f) = f else { continue };
            f.no_inline |= id == save || id == jump;
            mark_setjmp(&mut f.body, save);
        }
    }

    /// `<stdio.h>` and `<assert.h>` have functions that call `putch`, which the program defines only if it writes something:
    /// that none of them is used is no call of a missing function.
    fn only_unused_output(&self, name: &str) -> bool {
        let Some(putch) = self.fsyms.iter().position(|f| f.name == name && name == "putch") else {
            return false;
        };
        // `__pf_out` writes to `putch` only for `printf`: for `sprintf` alone it writes to the buffer
        let skip = |a: FuncId, b: FuncId| b == putch && matches!(self.fsyms[a].name.as_str(), "__pf_out" | "__pf_out_n") && !self.printf_to_putch;
        let reaches = |from: FuncId| {
            let mut seen = vec![false; self.fsyms.len()];
            let mut todo = vec![from];
            seen[from] = true;
            while let Some(f) = todo.pop() {
                if f == putch {
                    return true;
                }
                for &(a, b, _) in &self.call_edges {
                    if a == f && !seen[b] && !skip(a, b) {
                        seen[b] = true;
                        todo.push(b);
                    }
                }
            }
            false
        };
        // its address taken is a use of it, and so is a call with no function around it to record
        !self.fn_ids.contains(&putch)
            && self.call_edges.iter().any(|e| e.1 == putch)
            && !(0..self.fsyms.len()).any(|g| g != putch && (!(self.builtin_files.contains(&self.fsyms[g].span.file) && of_header(&self.fsyms[g].name)) || self.fn_ids.contains(&g)) && reaches(g))
    }

    /// Fits the routines of `<stdio.h>` to what the program uses: the length check of `snprintf` and `vsnprintf` goes into
    /// `__pf_out` only in a program that has one of them, and what reads a format at run time is emptied where nothing
    /// calls it (the dsPIC33's code generator keeps routines nothing calls).
    fn finish_stdio(&mut self) {
        // a program may have functions of its own by these names, which are left alone
        let ours = |id: FuncId| self.builtin_files.contains(&self.fsyms[id].span.file);
        let used = |name: &str| {
            let is = |id: FuncId| ours(id) && self.fsyms[id].name == name;
            self.call_edges.iter().any(|&(a, b, _)| is(b) && !(ours(a) && of_header(&self.fsyms[a].name)))
                || self.fn_ids.iter().any(|&f| is(f))
        };
        let (vprintf, vsprintf, vsnprintf) = (used("vprintf"), used("vsprintf"), used("vsnprintf"));
        let bounded = self.printf_bounded || vsnprintf;
        let formats = vprintf || vsprintf || vsnprintf;
        let emptied: Vec<FuncId> = (0..self.fsyms.len())
            .filter(|&id| ours(id))
            .filter(|&id| match self.fsyms[id].name.as_str() {
                "__pf_out_n" | "__pf_begin_n" | "__pf_end_n" => !bounded,
                "__vpf" | "__vpf_int" => !formats,
                "__vpf_float" => !formats || !self.va_float,
                "vprintf" => !vprintf,
                "vsprintf" => !vsprintf,
                "vsnprintf" => !vsnprintf,
                _ => false,
            })
            .collect();
        self.printf_to_putch |= vprintf;
        self.printf_buffered |= vprintf || vsprintf || bounded;
        for &id in &emptied {
            // a caller that stays still writes the parameters; nothing else names them or the locals any more
            let called = self.call_edges.iter().any(|&(a, b, _)| b == id && !emptied.contains(&a));
            if let Some(Some(f)) = self.funcs.get_mut(id) {
                f.body = vec![S { st: St::Return, span: f.span }];
                for v in self.vars.iter_mut().filter(|v| v.owner == Some(id) && !(called && v.kind == VarKind::Param)) {
                    v.bytes = 0;
                }
            }
        }
        if !bounded {
            // what only the emptied routines of `snprintf` name
            let files = &self.builtin_files;
            let statics: Vec<VarId> = ["__pf_room", "__pf_none"]
                .iter()
                .filter_map(|n| match self.links.get(Linkage::Library, n) {
                    Some(Linked::Obj(Obj { loc: Loc::Var(v), span, .. }, _)) if files.contains(&span.file) => Some(v),
                    _ => None,
                })
                .collect();
            for v in statics {
                self.vars[v].bytes = 0;
                self.vars[v].init = None;
            }
        }
        if !bounded {
            return;
        }
        let find = |name: &str| (0..self.fsyms.len()).find(|&id| self.fsyms[id].name == name && self.builtin_files.contains(&self.fsyms[id].span.file));
        let (Some(out), Some(out_n)) = (find("__pf_out"), find("__pf_out_n")) else { return };
        let signed = !self.opts.unsigned_char;
        let place = |v: VarId| Place { base: Base::Var(v), off: 0, bit: None, idx: None, dbit: None, ty: Ty::Int(8, signed) };
        let c = Ex::new(ExK::Load(place(self.fsyms[out].params[0])), 8, signed);
        let to = place(self.fsyms[out_n].params[0]);
        let Some(Some(f)) = self.funcs.get_mut(out) else { return };
        let span = f.span;
        f.body = vec![S { st: St::Call(out_n, vec![(to, c)]), span }, S { st: St::Return, span }];
        self.call_edges.push((out, out_n, span));
    }

    /// When the program has no `sprintf` and uses no count of a `printf`, the text goes to `putch` and nowhere else:
    /// `__pf_out` is made a plain call of it and `__pf_begin` does nothing, so that the destination and the count take
    /// no code and no RAM. Each source file has its own copy of the `static` routines.
    fn direct_printf(&mut self) {
        // after an error `putch` may be anything
        if !self.printf_to_putch || self.printf_buffered || self.failed || self.diags.has_errors() {
            return;
        }
        let signed = !self.opts.unsigned_char;
        for id in 0..self.fsyms.len() {
            let name = self.fsyms[id].name.as_str();
            if name != "__pf_out" && name != "__pf_begin" {
                continue;
            }
            // the `putch` this `__pf_out` already calls: another file may have a `static` function of that name
            let callee = self.call_edges.iter().find(|&&(a, b, _)| a == id && self.fsyms[b].name == "putch").map(|e| e.1);
            let Some(Some(f)) = self.funcs.get_mut(id) else { continue };
            let span = f.span;
            let mut body = Vec::new();
            if self.fsyms[id].name == "__pf_out" {
                let Some(putch) = callee.filter(|&p| self.fsyms[p].defined) else { continue };
                let place = |v: VarId| Place { base: Base::Var(v), off: 0, bit: None, idx: None, dbit: None, ty: Ty::Int(8, signed) };
                let c = Ex::new(ExK::Load(place(self.fsyms[id].params[0])), 8, signed);
                let to = place(self.fsyms[putch].params[0]);
                body.push(S { st: St::Call(putch, vec![(to, c)]), span });
            }
            body.push(S { st: St::Return, span });
            f.body = body;
        }
    }

    /// A constant table is emitted whether or not anything reads it, so the tables of powers of ten in `<stdio.h>` are
    /// emptied here when no conversion uses them, along with the routine that reads each (which nothing then calls).
    fn drop_unused_powers(&mut self) {
        for (used, table, routine) in [
            (self.printf_decimal[0], "__pf_pow16", "__pf_pu"),
            (self.printf_decimal[1], "__pf_pow32", "__pf_pul"),
        ] {
            if used {
                continue;
            }
            for f in self.flash.iter_mut().filter(|f| f.asm.contains(table)) {
                f.bytes.clear();
            }
            for id in 0..self.fsyms.len() {
                if self.fsyms[id].name == routine
                    && let Some(Some(f)) = self.funcs.get_mut(id)
                {
                    f.body = vec![S { st: St::Return, span: f.span }];
                }
            }
        }
    }

    /// A declaration at file scope has neither of the storage classes of automatic objects (C99 6.9p2).
    fn file_scope_storage(&mut self, storage: Storage, span: Span) {
        let word = match storage {
            Storage::Register => "register",
            Storage::Auto => "auto",
            _ => return,
        };
        self.err("E-DECL", span, format!("'{word}' is not allowed at file scope (C99 6.9p2)"));
    }

    fn check_struct_results(&mut self) {
        let n = self.fsyms.len();
        // a 64-bit result is copied out of its variable straight after the call; in a cycle that variable must not be one of
        // the caller's, which are restored after the call
        for &(caller, callee, g) in &self.ll_results.clone() {
            if self.reaches(callee, caller) {
                self.vars[g].owner = None;
                self.vars[g].kind = VarKind::Global;
                // still the caller's alone: a copy of the caller for an interrupt routine takes a copy of it
                self.vars[g].name = backend::opt::OWN_RESULT.into();
            }
        }
        for &(caller, callee, span) in &self.call_edges.clone() {
            if self.fsyms[callee].ret_ptr.is_none() || self.fsyms[callee].ty.ret.is_wide() {
                continue;
            }
            // does `callee` reach `caller`?
            let mut seen = vec![false; n];
            let mut todo = vec![callee];
            seen[callee] = true;
            let mut cycle = false;
            while let Some(f) = todo.pop() {
                if f == caller {
                    cycle = true;
                    break;
                }
                for &(a, b, _) in &self.call_edges {
                    if a == f && !seen[b] {
                        seen[b] = true;
                        todo.push(b);
                    }
                }
            }
            if cycle {
                let d = self.diags.error_with(
                    "E-UNSUPPORTED",
                    span,
                    format!(
                        "'{}' returns a structure and calls itself, directly or through other functions",
                        self.fsyms[callee].name
                    ),
                );
                d.help("return the result through a pointer parameter, or pass the structure in as a parameter");
                self.failed = true;
            }
        }
    }

    fn build_dispatchers(&mut self) {
        for (fty, did) in self.dispatchers.clone() {
            let info = self.fsyms[did].clone();
            let var = |v: VarId, ty: &CTy| Place {
                base: Base::Var(v),
                off: 0,
                bit: None,
                idx: None,
                dbit: None,
                ty: ty.ir(),
            };
            let load = |p: Place, t: &CTy| Ex::new(ExK::Load(p), t.width(), t.signed());
            let mut tail: Vec<S> = vec![];
            for (k, &fid) in self.fn_ids.iter().enumerate().rev() {
                let c = &self.fsyms[fid];
                if !same_signature(&c.ty, &fty) {
                    continue;
                }
                let args: Vec<(Place, Ex)> = c
                    .params
                    .iter()
                    .zip(fty.params.iter())
                    .enumerate()
                    .map(|(i, (&cp, pt))| (var(cp, pt), load(var(info.params[i + 1], pt), pt)))
                    .collect();
                let call = if let Some(r) = info.result {
                    St::Assign(
                        var(r, &fty.ret),
                        Ex::new(ExK::Call(fid, args), fty.ret.width(), fty.ret.signed()),
                    )
                } else {
                    St::Call(fid, args)
                };
                self.call_edges.push((did, fid, info.span));
                let id_ex = load(
                    var(info.params[0], &CTy::Int(8, false, Kind::Std)),
                    &CTy::Int(8, false, Kind::Std),
                );
                let cond = compare(CmpKind::Eq, id_ex, konst((k + 1) as i128, 8, false));
                tail = vec![S {
                    st: St::If(
                        vec![(
                            cond,
                            vec![S {
                                st: call,
                                span: info.span,
                            }],
                        )],
                        tail,
                    ),
                    span: info.span,
                }];
            }
            tail.push(S {
                st: St::Return,
                span: info.span,
            });
            self.funcs[did] = Some(Func {
                asm: info.asm.clone(),
                name: info.name.clone(),
                params: info.params.clone(),
                result: info.result,
                body: tail,
                span: info.span,
                reg: false,
                no_inline: false,
            });
        }
    }

    /// The highest vector number of the device plus one, when it has a vectored interrupt controller.
    fn vector_count(&self) -> Option<u32> {
        let vic = self.dev.config.iter().any(|r| r.fields.iter().any(|f| f.name == "MVECEN")) && self.dev.find_sfr("IVTBASEL").is_some();
        let last = self.dev.macros.iter().filter(|m| m.name.starts_with("IRQ_")).filter_map(|m| m.value.trim().parse::<u32>().ok()).max();
        last.filter(|_| vic).map(|n| n + 1)
    }

    /// The `irq()` and `base()` of one routine, as numbers.
    fn read_vectors(&mut self, id: FuncId, v: &IsrVectors, at: Span) {
        if self.dev.device.family == "dspic33" {
            // a vector is a source or a trap, named: `irq(T1)` makes the routine the handler of `__T1Interrupt`
            match (v.irqs.as_slice(), v.bases.is_empty()) {
                ([(Some(Expr { k: ExprK::Ident(n), .. }), _)], true) => {
                    self.dspic_source.insert(id, n.clone());
                }
                _ => self.err("E-ISR", at, "on the dsPIC33 write `irq(SOURCE)` with one interrupt source or trap (T1, INT0, U1RX, AddressError, ...) and no base()".to_string()),
            }
            return;
        }
        let Some(count) = self.vector_count() else {
            self.unsupported(at, "'irq()' or 'base()' on a device without a vectored interrupt controller");
            return;
        };
        if v.irqs.is_empty() {
            self.unsupported(at, "'base()' without 'irq()'");
            return;
        }
        let mut irqs = Vec::new();
        for (e, span) in &v.irqs {
            let Some(e) = e else {
                irqs.push((None, *span));
                continue;
            };
            // a name of the device's list, with or without `IRQ_`; anything else is a constant expression
            let named = match &e.k {
                ExprK::Ident(n) => {
                    let full = if n.starts_with("IRQ_") { n.clone() } else { format!("IRQ_{n}") };
                    self.dev.macros.iter().find(|m| m.name == full).and_then(|m| m.value.trim().parse::<u32>().ok())
                }
                _ => None,
            };
            let n = match named {
                Some(n) => i128::from(n),
                None => {
                    let Some(x) = self.const_expr(e) else { continue };
                    let Some(k) = x.k else {
                        self.err("E-ISR", *span, "an interrupt source is a name or a constant number".to_string());
                        continue;
                    };
                    k
                }
            };
            if n < 0 || n >= i128::from(count) {
                self.err("E-ISR", *span, format!("the device has the interrupt vectors 0 to {}, not {n}", count - 1));
                continue;
            }
            irqs.push((Some(n as u32), *span));
        }
        let mut bases = Vec::new();
        for e in &v.bases {
            let Some(x) = self.const_expr(e) else { continue };
            let flash = i128::from(self.dev.memory.program.size);
            match x.k {
                Some(k) if k >= 8 && k % 2 == 0 && k + i128::from(2 * count) <= flash => bases.push((k as u32, e.span)),
                _ => self.err("E-ISR", e.span, format!("a vector table starts at an even program address, 8 or above, with its {} bytes inside the program memory", 2 * count)),
            }
        }
        if v.bases.is_empty() {
            bases.push((8, at));
        }
        self.vectors.insert(id, (irqs, bases));
    }

    /// The vector tables of the routines that give `irq()`; `isrs` is the finished list, whose indices the tables hold.
    fn vector_tables(&mut self, isrs: &[(FuncId, Level)]) -> Vec<VectorTable> {
        let Some(count) = self.vector_count() else { return Vec::new() };
        // for each table address: the routine of each vector, and the default routine
        let mut tables: std::collections::BTreeMap<u32, TableUse> = Default::default();
        for (k, &(id, _)) in isrs.iter().enumerate() {
            let Some((irqs, bases)) = self.vectors.get(&id).cloned() else { continue };
            for (base, at) in bases {
                let t = tables.entry(base).or_insert_with(|| (vec![None; count as usize], None, at));
                let mut taken = Vec::new();
                for &(n, span) in &irqs {
                    let slot = match n {
                        Some(n) => &mut t.0[n as usize],
                        None => &mut t.1,
                    };
                    if slot.replace(k).is_some_and(|old| old != k) {
                        let what = n.map_or("the default".to_string(), |n| format!("vector {n}"));
                        taken.push((span, format!("two interrupt routines for {what} of the table at {base:#X}")));
                    }
                }
                for (span, msg) in taken {
                    self.err("E-ISR", span, msg);
                }
            }
        }
        let mut out: Vec<VectorTable> = Vec::new();
        for (base, (entries, default, at)) in tables {
            if out.last().is_some_and(|t| t.base + 2 * count > base) {
                self.err("E-ISR", at, format!("the vector table at {base:#X} overlaps the one before it, which takes {} bytes", 2 * count));
            }
            out.push(VectorTable { base, entries: entries.into_iter().map(|e| e.or(default)).collect() });
        }
        out
    }

    /// The priority level each interrupt routine serves (XC8 DS-50002737L 5.9.1.1, 5.9.1.2): with no priority named anywhere
    /// there is one routine for the single vector; otherwise a routine without one is the high-priority routine, and there
    /// is at most one routine per level. An interrupt routine is not called from C code (it returns with `retfie`).
    fn interrupt_levels(&mut self) -> Vec<(FuncId, Level)> {
        let named = self.isrs.iter().any(|x| x.1 != IsrPrio::Unspecified);
        let mut out: Vec<(FuncId, Level)> = Vec::new();
        for (id, prio, span) in std::mem::take(&mut self.isrs) {
            let level = match prio {
                IsrPrio::Low => Level::Low,
                IsrPrio::High => Level::High,
                IsrPrio::Unspecified if named => Level::High,
                IsrPrio::Unspecified => Level::Single,
            };
            // On the dsPIC33 a vector is the interrupt source named by the routine, not a priority level.
            let dspic = self.dev.device.family == "dspic33";
            // with vector tables each source has its own entry, so any number of routines may share a priority; but then
            // every routine must say which sources are its own
            if !self.vectors.is_empty() && !self.vectors.contains_key(&id) {
                self.err("E-ISR", span, format!("'{}' names no irq(), which every interrupt routine must when one does", self.fsyms[id].name));
                continue;
            }
            if let Some(prev) = out.iter().find(|x| x.1 == level && !dspic && self.vectors.is_empty()) {
                let first = self.fsyms[prev.0].span;
                let d = self.diags.error_with(
                    "E-ISR",
                    span,
                    format!(
                        "a second interrupt routine for the same vector ('{}' and '{}')",
                        self.fsyms[prev.0].name, self.fsyms[id].name
                    ),
                );
                d.note(first, "the first is here");
                self.failed = true;
                continue;
            }
            if self.fsyms[id].called {
                let name = self.fsyms[id].name.clone();
                self.diags.error(
                    "E-ISR",
                    span,
                    format!(
                        "the interrupt routine '{name}' cannot be called: it returns with retfie"
                    ),
                );
                self.failed = true;
            }
            out.push((id, level));
        }
        out
    }

    /// The finished program, or `None` when anything was reported.
    /// `va_copy` is given the functions for which the program has to be lowered again (the field of that name); the
    /// program and the diagnostics of this time then count for nothing.
    pub fn finish(mut self, device: &str, va_copy: &mut HashSet<FuncId>) -> Option<Program> {
        // from here on a function has the type of its definition, not of whatever the last file declared
        for f in &mut self.fsyms {
            if let Some(t) = &f.def_ty {
                f.ty = t.clone();
            }
        }
        let Some(main_id) = self.main_function() else {
            self.err(
                "E-MAIN",
                Span::default(),
                "the program has no 'main' function",
            );
            return None;
        };
        if !self.fsyms[main_id].defined {
            self.err(
                "E-MAIN",
                self.fsyms[main_id].span,
                "'main' is declared but not defined",
            );
        }
        self.link_asm_modules();
        self.finish_stdio();
        for f in &self.fsyms {
            if f.called && !f.defined && !self.rejected.contains(&f.name) && !self.only_unused_output(&f.name) {
                let sp = f.span;
                let name = f.name.clone();
                let d = self.diags.error_with("E-UNDEF", sp, format!("function '{name}' is called but never defined (the whole program is compiled at once)"));
                d.help("define it, or add the source file that does to the command line");
                self.failed = true;
            }
        }
        if !self.failed {
            self.check_declarations();
        }
        self.check_struct_results();
        self.direct_printf();
        self.drop_unused_powers();
        self.build_dispatchers();
        // after the dispatchers: a routine reached through a pointer counts as well
        va_copy.extend(self.va_literals_to_copy());
        self.check_va_pointers();
        self.check_vla_interrupts();
        self.check_recursive_addresses();
        self.check_undefined_objects();
        let isrs = self.interrupt_levels();
        self.setjmp_calls(&isrs);
        let ivt = self.vector_tables(&isrs);
        let pragmas = std::mem::take(&mut self.pragmas);
        let ends = std::mem::take(&mut self.pragma_ends);
        let config = self.config_words(&pragmas, &ends, (!isrs.is_empty()).then_some(!ivt.is_empty()));
        if self.failed || self.diags.has_errors() {
            return None;
        }
        let mut funcs = Vec::new();
        for (i, f) in std::mem::take(&mut self.funcs).into_iter().enumerate() {
            let info = &self.fsyms[i];
            funcs.push(f.unwrap_or_else(|| Func {
                asm: info.asm.clone(),
                name: info.name.clone(),
                params: info.params.clone(),
                result: info.result,
                body: vec![S {
                    st: St::Return,
                    span: info.span,
                }],
                span: info.span,
                reg: false,
                no_inline: false,
            }));
        }
        for &v in &self.even_vars {
            self.vars[v].even = true;
        }
        for &v in self.persistent.difference(&self.initialised) {
            self.vars[v].persistent = true;
            self.vars[v].volatile = true;
        }
        // On the 8-bit cores the addition, multiplication and division of `include/__float.h` are assembly of the code
        // generators' own, which takes its operands in `__A` and `__B` and leaves the result in `__A`; the C bodies serve
        // the dsPIC33.
        if self.dev.device.family != "dspic33" && funcs.iter().any(|f| f.name == "__f_pack") {
            for f in funcs.iter_mut().filter(|f| matches!(f.name.as_str(), "__fadd" | "__fmul" | "__fdiv" | "__fmulerr")) {
                f.reg = true;
                f.body = vec![S { st: St::Return, span: f.span }];
            }
        }
        let mut body = std::mem::take(&mut self.startup);
        body.append(&mut self.held);
        let sp = self.fsyms[main_id].span;
        body.push(S {
            st: St::Call(main_id, vec![]),
            span: sp,
        });
        let main = Func {
            asm: "__main".into(),
            name: "main".into(),
            params: vec![],
            result: None,
            body,
            span: sp,
            reg: false,
            no_inline: false,
        };
        if let Some(span) = self.ee_misuse.get() {
            self.diags.error_with("E-UNSUPPORTED", span, "an '__eeprom' object is used here in a way that is not supported: read or write it a number at a time");
            return None;
        }
        let start = self.dev.memory.eeprom.start;
        let edata = self.ee.iter().map(|(_, at, bytes, _)| (start + at, bytes.clone())).collect();
        let mut program = Program {
            reserved: self.at_ranges,
            has_int24: self.has_int24,
            odd_elems: self.odd_elems,
            core_pointers: self.core_pointers,
            flash_small: false, narrowed: Vec::new(), flash_pool: false, seek_sum: false,
            exported: self.links.external_vars(),
            structs: Default::default(),
            vars: self.vars,
            funcs,
            flash: self.flash,
            fixed: self.fixed,
            powerup: self.module_labels.contains("powerup") && self.dev.device.family != "dspic33",
            main,
            label_names: self.label_names,
            device: device.to_string(),
            clock_mhz: self.clock_hz.map_or(0.0, |h| h as f64 / 1e6),
            config,
            edata,
            isrs,
            ivt,
            n_saves: 0,
            isr_shadow: true,
            isr_callees: true,
            fetch_nop: true,
            speed: false,
        };
        // the registers a module changes are not saved by a handler, however it gets there: by a call, through a pointer or
        // by an instruction in `asm`
        if let Some((span, name, label)) = backend::opt::asm_name_from_interrupt(&program, &self.module_labels) {
            self.diags.error_with("E-UNSUPPORTED", span, format!("'{name}' runs '{label}' of an assembly module and cannot be reached from an interrupt routine"));
            return None;
        }
        // each interrupt routine gets its own copy of what the main line also runs
        if let Err((span, msg)) = backend::opt::duplicate_for_interrupts(&mut program) {
            self.diags.error_with("E-UNSUPPORTED", span, msg);
            return None;
        }
        backend::opt::drop_unused_literals(&mut program, &self.literals);
        Some(program)
    }

    // ---- statements -----------------------------------------------------------------------------

    pub(crate) fn block_item(&mut self, it: &BlockItem) {
        match it {
            BlockItem::Decl(d) => self.decl(d),
            BlockItem::StaticAssert(e, m, s) => self.static_assert(e, m, *s),
            BlockItem::Stmt(s) => self.stmt(s),
        }
    }

    fn block(&mut self, items: &[BlockItem]) {
        self.scopes.push(HashMap::new());
        self.vla_scope(|l| {
            for it in items {
                l.block_item(it);
            }
        });
        self.scopes.pop();
    }

    /// The statements `s` lowers to, in a scope of their own.
    fn body(&mut self, s: &Stmt) -> Vec<S> {
        self.scopes.push(HashMap::new());
        let ((), v) = self.capture(|l| l.stmt(s));
        self.scopes.pop();
        v
    }

    fn label_id(&mut self, name: &str) -> LabelId {
        if let Some((id, _)) = self.labels.get(name) {
            return *id;
        }
        let id = self.new_label();
        self.labels.insert(name.to_string(), (id, None));
        id
    }

    pub(crate) fn stmt(&mut self, s: &Stmt) {
        self.span = s.span;
        match &s.k {
            StmtK::Expr(None) => {}
            StmtK::Expr(Some(e)) => self.effect(e),
            StmtK::Block(items) => self.block(items),
            StmtK::If(c, t, e) => self.if_stmt(c, t, e.as_deref()),
            StmtK::While(c, b) => self.while_stmt(c, b),
            StmtK::DoWhile(b, c) => self.do_stmt(b, c),
            StmtK::For(i, c, st, b) => self.for_stmt(i, c.as_ref(), st.as_ref(), b),
            StmtK::Switch(e, b) => self.switch_stmt(e, b),
            StmtK::Case(_, inner) | StmtK::Default(inner) => {
                if self.switches.last().is_some_and(|w| self.vm_live.len() > w.vm) {
                    self.err("E-VLA", s.span, "the switch jumps to this label, into the scope of a variably modified name");
                }
                match self.switches.last_mut().and_then(|s| s.labels.pop_front()) {
                    Some(l) => self.emit(St::Label(l)),
                    None => self.err("E-STMT", s.span, "a case or default label outside a switch"),
                }
                self.stmt(inner);
            }
            StmtK::Label(name, inner) => {
                let id = self.label_id(name);
                let e = self.labels.get_mut(name).unwrap();
                if let Some(prev) = e.1 {
                    let d = self.diags.error_with(
                        "E-LABEL",
                        s.span,
                        format!("label '{name}' is defined twice"),
                    );
                    d.note(prev, "first defined here");
                    self.failed = true;
                } else {
                    e.1 = Some(s.span);
                    self.vm_labels.insert(name.clone(), self.vm_live.clone());
                }
                self.emit(St::Label(id));
                self.stmt(inner);
            }
            StmtK::Goto(name) => {
                let id = self.label_id(name);
                // with arrays in scope the jump may leave one: it is filled in once the label has been seen
                let stand_in = (!self.vm_live.is_empty()).then(|| self.new_label());
                self.vm_gotos.push(VmGoto {
                    name: name.clone(),
                    live: self.vm_live.clone(),
                    span: s.span,
                    stand_in,
                });
                self.emit(St::Goto(stand_in.unwrap_or(id)));
            }
            StmtK::Break => match self.brk.last() {
                None => self.err("E-STMT", s.span, "'break' outside a loop or switch"),
                Some(b) if b.switch => {
                    let (l, depth) = (b.brk, b.vla);
                    self.vla_release(depth);
                    self.emit(St::Goto(l));
                }
                Some(b) => {
                    let depth = b.vla;
                    self.vla_release(depth);
                    self.emit(St::Break);
                }
            },
            StmtK::Continue => match self.brk.iter().rev().find(|b| !b.switch) {
                None => self.err("E-STMT", s.span, "'continue' outside a loop"),
                Some(b) => {
                    let (cont, depth) = (b.cont, b.vla);
                    self.vla_release(depth);
                    match cont {
                        Some(l) => self.emit(St::Goto(l)),
                        None => self.emit(St::Continue),
                    }
                }
            },
            StmtK::Return(e) => self.return_stmt(e.as_ref(), s.span),
            StmtK::Asm(text) => {
                let lines: Vec<String> = text
                    .split('\n')
                    .map(|l| l.trim().to_string())
                    .filter(|l| !l.is_empty())
                    .collect();
                self.asm_lines.extend(lines.iter().cloned());
                self.emit(St::Asm(lines));
            }
        }
    }

    fn return_stmt(&mut self, e: Option<&Expr>, span: Span) {
        match (e, self.ret_ty.clone()) {
            (None, CTy::Void) => {}
            (None, _) => {
                self.diags.warn(
                    "W-RETURN",
                    span,
                    "'return' with no value in a function that returns a value",
                );
            }
            (Some(e), CTy::Void) => {
                self.err(
                    "E-TYPE",
                    e.span,
                    "'return' with a value in a function that returns void",
                );
                return;
            }
            (Some(e), rt) if rt.is_wide() => {
                let Some(v) = self.rv(e) else { return };
                let Some(v) = self.assign_conv(v, &rt, e.span) else {
                    return;
                };
                let Some(rp) = self.ret_ptr else { return };
                let dst = Place {
                    base: Base::Ptr(rp),
                    off: 0,
                    bit: None,
                    idx: None,
                    dbit: None,
                    ty: rt.ir(),
                };
                let src = self.ll_place(&v, span);
                self.span = span;
                self.emit(St::Copy { dst, src, bytes: 8 });
            }
            (Some(e), rt @ CTy::Agg(_)) => {
                let Some(lv) = self.lval(e) else { return };
                if lv.ty != rt {
                    self.err(
                        "E-TYPE",
                        e.span,
                        format!(
                            "cannot return '{}' from a function that returns '{}'",
                            lv.ty.name(),
                            rt.name()
                        ),
                    );
                    return;
                }
                let (Some(rp), Some(bytes)) = (self.ret_ptr, rt.size()) else {
                    return;
                };
                if bytes > 255 {
                    self.unsupported(
                        e.span,
                        "returning a structure larger than 255 bytes"
                    );
                    return;
                }
                let dst = Place {
                    base: Base::Ptr(rp),
                    off: 0,
                    bit: None,
                    idx: None,
                    dbit: None,
                    ty: rt.ir(),
                };
                let lv = match lv.loc {
                    Loc::DerefGen(_) => {
                        let Some(t) = self.agg_snapshot(&lv, e.span) else { return };
                        t
                    }
                    _ => lv,
                };
                self.span = span;
                let src = self.place_of(&lv);
                self.emit(St::Copy { dst, src, bytes });
            }
            (Some(e), rt) => {
                let Some(v) = self.rv(e) else { return };
                let Some(v) = self.assign_conv(v, &rt, e.span) else {
                    return;
                };
                if rt.is_pointer()
                    && let Some(n) = automatic_address(&v.ex, &self.vars) {
                        self.diags.warn("W-RETURN-LOCAL", e.span, format!("returning the address of the local '{n}', which no longer exists when the function returns"));
                    }
                let mut ex = self.full(&v);
                if self.ret_bit {
                    ex = Ex::new(ExK::Bin(BinKind::And, Box::new(ex), Box::new(Ex::konst(1, 8, false))), 8, false);
                }
                let Some(r) = self.result else { return };
                let place = Place {
                    base: Base::Var(r),
                    off: 0,
                    bit: None,
                    idx: None,
                    dbit: None,
                    ty: rt.ir(),
                };
                self.span = span;
                self.emit(St::Assign(place, ex));
            }
        }
        self.vla_release(0);
        self.span = span;
        self.emit(St::Return);
    }

    /// A condition as a Boolean `Ex`, with whatever statements it needs emitted first.
    fn condition(&mut self, e: &Expr) -> Option<Ex> {
        let v = self.rv(e)?;
        if !v.ty.is_scalar() {
            self.err(
                "E-TYPE",
                e.span,
                format!("a condition must be a number, not '{}'", v.ty.name()),
            );
            return None;
        }
        Some(self.truth(&v))
    }

    fn if_stmt(&mut self, c: &Expr, t: &Stmt, e: Option<&Stmt>) {
        let Some(cond) = self.condition(c) else {
            return;
        };
        let span = c.span;
        let then = self.body(t);
        let els = e.map(|e| self.body(e)).unwrap_or_default();
        self.span = span;
        if let Some(k) = const_value(&cond) {
            // a branch that cannot run is dropped unless a label in it could be jumped to
            let dead_ast = if k != 0 { e } else { Some(t) };
            if !dead_ast.is_some_and(contains_label) {
                self.cur.extend(if k != 0 { then } else { els });
                return;
            }
        }
        let arms = vec![(cond, then)];
        self.emit(St::If(arms, els));
    }

    fn while_stmt(&mut self, c: &Expr, b: &Stmt) {
        let span = c.span;
        let ((cond,), pre) = self.capture(|l| (l.condition(c),));
        let Some(cond) = cond else { return };
        self.brk.push(Breakable {
            vla: self.vla_save.len(),
            switch: false,
            brk: 0,
            cont: None,
        });
        let body = self.body(b);
        self.brk.pop();
        self.span = span;
        if pre.is_empty() {
            self.emit(St::While(cond, body));
        } else {
            let mut all = pre;
            all.push(S {
                st: St::If(
                    vec![(
                        not_b(cond),
                        vec![S {
                            st: St::Break,
                            span,
                        }],
                    )],
                    vec![],
                ),
                span,
            });
            all.extend(body);
            self.emit(St::While(Ex::konst(1, 8, false), all));
        }
    }

    fn do_stmt(&mut self, b: &Stmt, c: &Expr) {
        let span = c.span;
        let (cond, pre) = self.capture(|l| l.condition(c));
        let Some(cond) = cond else { return };
        let cont = (!pre.is_empty() && has_continue(b)).then(|| self.new_label());
        self.brk.push(Breakable {
            vla: self.vla_save.len(),
            switch: false,
            brk: 0,
            cont,
        });
        let mut body = self.body(b);
        self.brk.pop();
        self.span = span;
        if pre.is_empty() {
            self.emit(St::Repeat(body, not_b(cond)));
        } else {
            if let Some(l) = cont {
                body.push(S {
                    st: St::Label(l),
                    span,
                });
            }
            body.extend(pre);
            body.push(S {
                st: St::If(
                    vec![(
                        not_b(cond),
                        vec![S {
                            st: St::Break,
                            span,
                        }],
                    )],
                    vec![],
                ),
                span,
            });
            self.emit(St::While(Ex::konst(1, 8, false), body));
        }
    }

    fn for_stmt(&mut self, init: &ForInit, c: Option<&Expr>, step: Option<&Expr>, b: &Stmt) {
        // a variable length array declared in the first clause ends with the loop
        self.vla_scope(|l| l.for_loop(init, c, step, b));
    }

    fn for_loop(&mut self, init: &ForInit, c: Option<&Expr>, step: Option<&Expr>, b: &Stmt) {
        let span = b.span;
        self.scopes.push(HashMap::new());
        match init {
            ForInit::None => {}
            ForInit::Expr(e) => self.effect(e),
            ForInit::Decl(d) => self.decl(d),
        }
        let (cond, pre) = match c {
            Some(c) => {
                let (r, pre) = self.capture(|l| l.condition(c));
                match r {
                    Some(r) => (r, pre),
                    None => {
                        self.scopes.pop();
                        return;
                    }
                }
            }
            None => (Ex::konst(1, 8, false), vec![]),
        };
        let ((), step_stmts) = self.capture(|l| {
            if let Some(s) = step {
                l.effect(s);
            }
        });
        let cont = (!step_stmts.is_empty() && has_continue(b)).then(|| self.new_label());
        self.brk.push(Breakable {
            vla: self.vla_save.len(),
            switch: false,
            brk: 0,
            cont,
        });
        let mut body = self.body(b);
        self.brk.pop();
        self.scopes.pop();
        self.span = span;
        if let Some(l) = cont {
            body.push(S {
                st: St::Label(l),
                span,
            });
        }
        body.extend(step_stmts);
        if pre.is_empty() {
            self.emit(St::While(cond, body));
        } else {
            let mut all = pre;
            all.push(S {
                st: St::If(
                    vec![(
                        not_b(cond),
                        vec![S {
                            st: St::Break,
                            span,
                        }],
                    )],
                    vec![],
                ),
                span,
            });
            all.extend(body);
            self.emit(St::While(Ex::konst(1, 8, false), all));
        }
    }

    fn switch_stmt(&mut self, e: &Expr, body: &Stmt) {
        let span = e.span;
        let Some(v) = self.rv(e) else { return };
        let v = self.demote(v);
        let wide = v.ty.is_ll();
        if !v.ty.is_integer() && !wide {
            self.err(
                "E-TYPE",
                span,
                format!("a switch needs an integer, not '{}'", v.ty.name()),
            );
            return;
        }
        let pt = if wide { v.ty.clone() } else { promote(&v.ty) };
        // a byte subject that is not a plain variable is copied as a byte: a case value outside its range cannot match
        let byte_ty = if let CTy::Int(8, sg, _) = v.ty { Some(sg) } else { None };
        let byte_v = byte_ty.as_ref().map(|_| v.clone());
        let Some(v) = self.convert(v, &pt, span, false) else {
            return;
        };
        // a 64-bit subject is compared as two words of a copy taken once; `high` is its upper word
        let (subject, high) = if wide {
            let t = self.ll_temp(&pt);
            let (dst, src) = (self.ll_place_pub(&t), self.ll_place(&v, span));
            self.span = span;
            self.emit(St::Copy { dst, src, bytes: 8 });
            let copy = self.ll_val(&t);
            let (lo, hi) = self.ll_words(&copy, span);
            (lo, Some(hi))
        } else {
            (self.full(&v), None)
        };
        // compare the variable itself when it is one, otherwise a copy taken once
        let mut core = &subject;
        while let ExK::Conv(inner) = &core.k {
            core = inner;
        }
        let simple = matches!(&core.k, ExK::Load(p) if matches!(p.base, Base::Var(i) if !self.vars[i].volatile) && p.idx.is_none())
            || core.as_const().is_some();
        let mut byte_range = None;
        let subject = if simple || wide {
            subject
        } else if let (Some(sg), Some(bv)) = (byte_ty, byte_v) {
            let full = self.full(&bv);
            let t = self.temp(8, sg);
            let place = Place {
                base: Base::Var(t),
                off: 0,
                bit: None,
                idx: None,
                dbit: None,
                ty: Ty::Int(8, sg),
            };
            self.emit(St::Assign(place.clone(), full));
            byte_range = Some(if sg { (-128i128, 127i128) } else { (0, 255) });
            Ex::new(ExK::Load(place), 8, sg)
        } else {
            let t = self.temp(subject.w, subject.signed);
            let place = Place {
                base: Base::Var(t),
                off: 0,
                bit: None,
                idx: None,
                dbit: None,
                ty: Ty::Int(subject.w, subject.signed),
            };
            self.emit(St::Assign(place.clone(), subject.clone()));
            Ex::new(ExK::Load(place), subject.w, subject.signed)
        };
        // every case label in the body, in order
        let mut cases: Vec<(Case, LabelId, Span)> = Vec::new();
        self.scan_cases(body, true, &pt, &mut cases);
        let mut seen = HashSet::new();
        let mut default = None;
        for (val, l, sp) in &cases {
            match val {
                Case::Refused => {}
                Case::Value(k) => {
                    if !seen.insert(*k) {
                        self.err("E-CASE", *sp, format!("duplicate case value {k}"));
                    }
                }
                Case::Default => {
                    if default.is_some() {
                        self.err("E-CASE", *sp, "more than one default label in a switch");
                    }
                    default = Some(*l);
                }
            }
        }
        let end = self.new_label();
        self.span = span;
        let jump = |l: LabelId| vec![S { st: St::Goto(l), span }];
        let arms: Vec<(Ex, Vec<S>)> = cases
            .iter()
            .filter_map(|(v, l, _)| {
                let Case::Value(k) = *v else { return None };
                if let Some((lo, hi)) = byte_range
                    && (k < lo || k > hi) {
                        return None;
                    }
                Some({
                    let low = if wide { i128::from(k as u32) } else { k };
                    let test = compare(
                        CmpKind::Eq,
                        subject.clone(),
                        konst(low, subject.w, subject.signed),
                    );
                    match &high {
                        None => (test, jump(*l)),
                        Some(h) => {
                            let upper = compare(CmpKind::Eq, h.clone(), konst(i128::from((k >> 32) as u32), h.w, h.signed));
                            (test, vec![S { st: St::If(vec![(upper, jump(*l))], vec![]), span }])
                        }
                    }
                })
            })
            .collect();
        let fallback = jump(default.unwrap_or(end));
        if wide {
            // each case on its own: a match of the lower word alone must go on to the next case
            for arm in arms {
                self.emit(St::If(vec![arm], vec![]));
            }
            self.cur.extend(fallback);
        } else if arms.is_empty() {
            self.cur.extend(fallback);
        } else {
            self.emit(St::If(arms, fallback));
        }
        self.switches.push(SwitchCtx {
            labels: cases.iter().map(|c| c.1).collect(),
            vm: self.vm_live.len(),
        });
        self.brk.push(Breakable {
            vla: self.vla_save.len(),
            switch: true,
            brk: end,
            cont: None,
        });
        self.scopes.push(HashMap::new());
        self.stmt(body);
        self.scopes.pop();
        self.brk.pop();
        self.switches.pop();
        self.span = span;
        self.emit(St::Label(end));
    }

    /// Collects the case labels of a switch body in source order; one that is not directly in the body is an error.
    fn scan_cases(
        &mut self,
        s: &Stmt,
        top: bool,
        pt: &CTy,
        out: &mut Vec<(Case, LabelId, Span)>,
    ) {
        match &s.k {
            StmtK::Case(e, inner) => {
                if !top {
                    self.unsupported(
                        s.span,
                        "a case label inside a nested statement of the switch"
                    );
                }
                self.span = s.span;
                // a refused value keeps its place, so that the labels still match their statements
                let case = match self.const_expr(e) {
                    Some(v) => Case::Value(wrap(v.k.unwrap(), pt.width(), pt.signed())),
                    None => Case::Refused,
                };
                let l = self.new_label();
                out.push((case, l, s.span));
                self.scan_cases(inner, top, pt, out);
            }
            StmtK::Default(inner) => {
                if !top {
                    self.unsupported(
                        s.span,
                        "a default label inside a nested statement of the switch"
                    );
                }
                let l = self.new_label();
                out.push((Case::Default, l, s.span));
                self.scan_cases(inner, top, pt, out);
            }
            StmtK::Label(_, inner) => self.scan_cases(inner, top, pt, out),
            StmtK::Block(items) => {
                for it in items {
                    if let BlockItem::Stmt(st) = it {
                        self.scan_cases(st, top, pt, out);
                    }
                }
            }
            StmtK::If(_, a, b) => {
                self.scan_cases(a, false, pt, out);
                if let Some(b) = b {
                    self.scan_cases(b, false, pt, out);
                }
            }
            StmtK::While(_, b) | StmtK::DoWhile(b, _) | StmtK::For(_, _, _, b) => {
                self.scan_cases(b, false, pt, out)
            }
            // a nested switch owns its own labels
            _ => {}
        }
    }
}

fn refused_key(name: &str) -> String {
    format!("refused:{name}")
}

/// A `case` or `default` label of a switch.
#[derive(Clone, Copy)]
enum Case {
    Value(i128),
    Default,
    /// A `case` whose value was refused.
    Refused,
}

/// What a function definition says, without its places in the source and the numbering of its `struct` and `enum`
/// specifiers: equal for the one definition of a header that two files include, under the same macros.
fn fingerprint(f: &FuncDef) -> String {
    let text = format!("{:?} {:?}", f.decl, f.body);
    let mut out = String::with_capacity(text.len());
    let mut rest = text.as_str();
    // `Span { file: N, line: N, col: N }` and `id: N`
    while let Some(at) = ["file: ", "line: ", "col: ", "id: "]
        .iter()
        .filter_map(|k| rest.find(k))
        .min()
    {
        let digits = at + rest[at..].find(' ').unwrap_or(0) + 1;
        out.push_str(&rest[..digits]);
        rest = rest[digits..].trim_start_matches(|c: char| c.is_ascii_digit());
    }
    out.push_str(rest);
    out
}

/// The bytes of a table of integers in program memory.
fn flash_bytes(ty: &CTy, vals: &[Option<Slot>]) -> Vec<u8> {
    let esz = ty.base_elem().size().unwrap_or(1) as usize;
    let mut bytes = Vec::with_capacity(vals.len() * esz);
    for v in vals {
        let v = match v {
            Some(Slot::Const(k)) => *k,
            _ => 0,
        };
        for i in 0..esz {
            bytes.push((v >> (8 * i)) as u8);
        }
    }
    bytes
}

/// Puts the line that marks a return of `setjmp` after each call of `save`.
fn mark_setjmp(body: &mut Vec<S>, save: FuncId) {
    let mut i = 0;
    while i < body.len() {
        match &mut body[i].st {
            St::If(arms, other) => {
                arms.iter_mut().for_each(|(_, b)| mark_setjmp(b, save));
                mark_setjmp(other, save);
            }
            St::While(_, b) | St::Repeat(b, _) | St::For { body: b, .. } | St::Count { body: b, .. } | St::Save { body: b, .. } => mark_setjmp(b, save),
            _ => {}
        }
        if matches!(body[i].st, St::Call(f, _) if f == save) {
            let span = body[i].span;
            i += 1;
            body.insert(i, S { st: St::Asm(vec!["; setjmp returns here".into()]), span });
        }
        i += 1;
    }
}

/// Whether a function of this name is one of the library's that write through `putch`.
fn of_header(n: &str) -> bool {
    n.starts_with("__pf_") || n.starts_with("__vpf") || matches!(n, "puts" | "putchar" | "putwchar" | "vprintf" | "vsprintf" | "vsnprintf" | "__assert_fail")
}

/// Writes the constant `k` of one scalar of an initialiser into the image of its object.
fn put_const(image: &mut [u8], l: &Leaf, k: i128) {
    if let Some((shift, width)) = l.bits {
        let mask = ((1u64 << width) - 1) << shift;
        let v = (k as u64) << shift & mask;
        for i in 0..u32::from(field_storage(shift, width) / 8) {
            let b = &mut image[(l.off + i) as usize];
            *b = *b & !((mask >> (8 * i)) as u8) | (v >> (8 * i)) as u8;
        }
    } else {
        for i in 0..l.ty.size().unwrap_or(1) {
            image[(l.off + i) as usize] = (k >> (8 * i)) as u8;
        }
    }
}

/// The table and offset that a generic pointer to program memory points to.
fn flash_target(ex: &Ex) -> Option<(usize, u32)> {
    match &ex.k {
        ExK::FlashAddr(t, off) => Some((*t, *off)),
        ExK::Conv(x) => flash_target(x),
        _ => None,
    }
}

/// What a constant object in program memory holds: its bytes, the addresses of other tables among them
/// (`FlashObj::relocs`), and those of variables, as (byte offset, variable, offset in it).
#[derive(Default)]
struct TableImage {
    bytes: Vec<u8>,
    relocs: Vec<(u32, usize, u32)>,
    held: Vec<(u32, VarId, u32)>,
}

/// The static object and the offset in it that a data address names, and whether it is in the generic form (24 bits, bit 23
/// set). The offset is in the object or just past its end.
fn data_target(ex: &Ex, vars: &[Var]) -> Option<(VarId, u32, bool)> {
    fn at(ex: &Ex) -> Option<(VarId, i64, bool)> {
        match &ex.k {
            ExK::Addr(p) if p.idx.is_none() && p.bit.is_none() && p.dbit.is_none() => match p.base {
                Base::Var(v) => Some((v, i64::from(p.off), false)),
                _ => None,
            },
            ExK::Conv(x) if ex.w >= 16 => at(x),
            ExK::Bin(BinKind::Or, a, b) if ex.w == 24 && b.as_const() == Some(0x80_0000) => at(a).map(|(v, off, _)| (v, off, true)),
            ExK::Bin(op @ (BinKind::Add | BinKind::Sub), a, b) => {
                let k = i64::from(b.as_const()? as u16 as i16);
                at(a).map(|(v, off, g)| (v, if *op == BinKind::Add { off + k } else { off - k }, g))
            }
            _ => None,
        }
    }
    let (v, off, generic) = at(ex)?;
    let var = &vars[v];
    (var.kind == VarKind::Global && ex.w == if generic { 24 } else { 16 } && (0..=i64::from(var.bytes)).contains(&off)).then_some((v, off as u32, generic))
}

/// Whether a `const` object of this type can be in program memory: integers, `float`, and arrays, structures and unions of
/// them, with pointers among them when `pointers` is set. A `long long` or complex number cannot, nor can a `volatile` member.
fn flash_ok(ty: &CTy, pointers: bool) -> bool {
    match ty {
        CTy::Int(..) | CTy::Bool | CTy::Float(_) => true,
        CTy::Array(el, _) => flash_ok(el, pointers),
        CTy::Agg(a) => !ty.is_wide() && a.def.borrow().as_ref().is_some_and(|d| d.members.iter().all(|m| !m.q.is_volatile && flash_ok(&m.ty, pointers))),
        CTy::Ptr(..) => pointers,
        _ => false,
    }
}

/// The type a parameter has in the generated code: a structure or union passed by value is the address of the caller's copy.
pub(crate) fn abi_ty(t: &CTy) -> CTy {
    match t {
        CTy::Agg(_) => CTy::Ptr(Box::new(t.clone()), Quals::default()),
        t => t.clone(),
    }
}

/// The negation of a Boolean expression.
pub(crate) fn not_b(e: Ex) -> Ex {
    if let Some(v) = const_value(&e) {
        return Ex::konst(u32::from(v == 0), 8, false);
    }
    match e.k {
        ExK::Cmp(k, a, b) => Ex::boolean(ExK::Cmp(k.negate(), a, b)),
        ExK::NotB(x) => *x,
        k => Ex::boolean(ExK::NotB(Box::new(Ex { k, ..e }))),
    }
}

/// True when a `continue` in the statement belongs to the loop that holds it (not to a loop inside it).
fn has_continue(s: &Stmt) -> bool {
    match &s.k {
        StmtK::Continue => true,
        StmtK::Block(items) => items
            .iter()
            .any(|i| matches!(i, BlockItem::Stmt(s) if has_continue(s))),
        StmtK::If(_, a, b) => has_continue(a) || b.as_ref().is_some_and(|b| has_continue(b)),
        StmtK::Switch(_, b) | StmtK::Case(_, b) | StmtK::Default(b) | StmtK::Label(_, b) => {
            has_continue(b)
        }
        _ => false,
    }
}

fn contains_label(s: &Stmt) -> bool {
    match &s.k {
        StmtK::Label(..) | StmtK::Case(..) | StmtK::Default(..) => true,
        StmtK::Block(items) => items
            .iter()
            .any(|i| matches!(i, BlockItem::Stmt(s) if contains_label(s))),
        StmtK::If(_, a, b) => contains_label(a) || b.as_ref().is_some_and(|b| contains_label(b)),
        StmtK::While(_, b)
        | StmtK::DoWhile(b, _)
        | StmtK::For(_, _, _, b)
        | StmtK::Switch(_, b) => contains_label(b),
        _ => false,
    }
}

/// The qualifiers of the object a declarator declares: the nearest `*` that is not inside an array's element, else the base type's.
fn obj_quals(derive: &[Derive], base: Quals) -> Quals {
    for d in derive {
        match d {
            Derive::Array(..) => continue,
            Derive::Ptr(pq) => {
                return Quals {
                    is_const: pq.is_const,
                    is_volatile: pq.is_volatile,
                    is_restrict: false,
                    space: pq.space,
                };
            }
            Derive::Func { .. } => return Quals::default(),
        }
    }
    base
}

/// A constant, or the address of a static object plus or minus a constant: a value known when the program is linked.
/// An automatic object has no fixed address, so its address is not one.
fn address_constant(ex: &Ex, vars: &[Var]) -> bool {
    match &ex.k {
        ExK::Const(_) => true,
        ExK::Addr(p) => {
            matches!(p.base, Base::Var(v) if vars[v].kind == VarKind::Global) && p.idx.is_none()
        }
        ExK::FlashAddr(..) => true,
        ExK::Conv(x) => address_constant(x, vars),
        // the generic form of a data address: the address with bit 23 set
        ExK::Bin(BinKind::Or, a, b) => address_constant(a, vars) && matches!(b.k, ExK::Const(_)),
        ExK::Bin(BinKind::Add | BinKind::Sub, a, b) => {
            address_constant(a, vars) && matches!(b.k, ExK::Const(_))
                || matches!(a.k, ExK::Const(_)) && address_constant(b, vars)
        }
        _ => false,
    }
}

/// The automatic object whose address an expression is (plus or minus an offset), if it is one.
fn automatic_address(ex: &Ex, vars: &[Var]) -> Option<String> {
    match &ex.k {
        ExK::Addr(p) => match p.base {
            Base::Var(v) if matches!(vars[v].kind, VarKind::Local | VarKind::Param) => {
                Some(vars[v].name.clone())
            }
            _ => None,
        },
        ExK::Conv(x) => automatic_address(x, vars),
        ExK::Bin(BinKind::Add | BinKind::Sub | BinKind::Or, a, b) => {
            automatic_address(a, vars).or_else(|| automatic_address(b, vars))
        }
        _ => None,
    }
}

/// `char s[] = {"abc"}`: the braces around the string that initialises a character array are optional (C99 6.7.8p14-15).
fn unbraced<'a>(elem: &CTy, init: &'a Init) -> &'a Init {
    if let Init::List(items, _) = init
        && let [InitItem { desig, init: inner @ Init::Expr(e) }] = items.as_slice()
        && desig.is_empty()
        && match &e.k {
            // `__func__` as well, to be refused as an array's initialiser rather than taken for its first element
            ExprK::Str(_) | ExprK::Str8(_) | ExprK::FuncName(_) => matches!(elem, CTy::Int(8, _, _)),
            ExprK::WStr(_, w) => *elem == wide_ty(*w),
            _ => false,
        }
    {
        return inner;
    }
    init
}

/// The text of an assembly module without its comments (`;`, and the `/* */` and `//` of a preprocessed one) and without
/// what `#if 0` leaves out.
fn module_code(text: &str) -> String {
    let mut plain = String::with_capacity(text.len());
    let mut rest = text.chars().peekable();
    let mut quote = None;
    while let Some(c) = rest.next() {
        match (quote, c) {
            (Some(q), _) => {
                plain.push(c);
                if c == q || c == '\n' {
                    quote = None;
                }
            }
            (None, '"' | '\'') => {
                quote = Some(c);
                plain.push(c);
            }
            (None, '/') if rest.peek() == Some(&'*') => {
                rest.next();
                let mut star = false;
                for c in rest.by_ref() {
                    if star && c == '/' {
                        break;
                    }
                    star = c == '*';
                    if c == '\n' {
                        plain.push(c);
                    }
                }
                plain.push(' ');
            }
            (None, ';') => {
                while rest.peek().is_some_and(|&c| c != '\n') {
                    rest.next();
                }
            }
            (None, '/') if rest.peek() == Some(&'/') => {
                while rest.peek().is_some_and(|&c| c != '\n') {
                    rest.next();
                }
            }
            _ => plain.push(c),
        }
    }
    let mut out = String::with_capacity(plain.len());
    // how many conditionals are open inside an `#if 0`, itself included
    let mut off = 0u32;
    for line in plain.lines() {
        let words: Vec<&str> = line.trim().trim_start_matches('#').split_whitespace().collect();
        let directive = if line.trim().starts_with('#') { words.first().copied().unwrap_or("") } else { "" };
        match directive {
            "if" | "ifdef" | "ifndef" if off > 0 => off += 1,
            "if" if words.get(1) == Some(&"0") => off = 1,
            "endif" if off > 0 => off -= 1,
            "else" | "elif" if off == 1 => off = 0,
            _ if off == 0 => out.push_str(line),
            _ => {}
        }
        out.push('\n');
    }
    out
}

fn span_of(i: &Init) -> Span {
    match i {
        Init::Expr(e) => e.span,
        Init::List(_, sp) => *sp,
    }
}
