//! Programs built by cpic and run in the headless simulator. Each program lives in `tests/c/`, names its result
//! variables in a header, and is checked against hand-computed values and against the target's own compiler.

mod common;

macro_rules! exec_tests {
    ($($name:ident),* $(,)?) => { $( #[test] fn $name() { common::check(stringify!($name)); } )* };
}

exec_tests!(
    smoke,
    bench,
    result_param,
    operand_b,
    operand_b2,
    literal_char_ptr,
    table_negate,
    ring_cmd,
    init_image,
    init_vars,
    div_byte,
    loop_narrow,
    mem_fns,
    addr_idx,
    branch_temp,
    skip_branch,
    scaled_idx,
    byte_work,
    mask_index,
    ptr_copy,
    ptr_store,
    store_value,
    bit_store,
    either_space,
    lean_runs,
    elem_addr,
    table_addr,
    tight_code,
    result_place,
    result_local,
    result_arg,
    shared_byte,
    byte_rows,
    table_unconst,
    image_union,
    loop_after,
    // one program for each row of docs/CONFORMANCE.md
    conf_lex,
    conf_limits,
    conf_types,
    conf_consts,
    conf_expr,
    conf_constexpr,
    conf_decl,
    conf_stmt,
    conf_func,
    conf_pp,
    conf_c11,
    vla_goto,
    vla_pool,
    vla_trap,
    vla_trap_long,
    vla,
    wide,
    complit,
    generic,
    arith,
    shifts,
    shift_counts,
    shift_over,
    control,
    func_name,
    funcs,
    effects,
    arrays,
    postinc_acc,
    flash_reread,
    ptr_narrow,
    flash_ptr_table,
    const_agg,
    const_copy,
    xc8_bits,
    xc8_const_at,
    xc8_powerup,
    strfuncs,
    stdlib_ll,
    hdr_misc,
    hdr_time,
    hdr_wchar,
    sig_abort,
    setjmp,
    setjmp_isr,
    complex,
    complex_lib,
    complex_use,
    malloc,
    inttypes,
    locale_tg,
    strtod,
    critical,
    snprintf,
    vsnprintf_int,
    own_vprintf,
    snprintf_isr,
    ptr_index,
    init,
    recursion,
    float_recursion,
    stack_overflow,
    blink,
    dialect,
    order,
    globals,
    pointers,
    ptr_table,
    alias,
    ptr_recursion,
    strings,
    enums,
    structs,
    bitfields,
    bitfields2,
    flexible,
    varargs,
    varargs_ptr,
    conf23_varargs,
    conf23_literals,
    conf23_vla,
    conf23_typeof,
    conf23_auto,
    conf23_enum,
    conf23_constexpr,
    conf23_constexpr_agg,
    conf23_constexpr_lit,
    conf23_bitint_field,
    conf23_bitint,
    conf23_ident,
    conf23_stdbit,
    conf23_string,
    conf23_memalign,
    conf23_strconst,
    conf23_widths,
    conf23_ckdint,
    at,
    xchdr,
    isr,
    isr1,
    config,
    regptr,
    xcmacros,
    isr_calls,
    fnptr,
    fnptr_rec,
    fnptr_cast,
    fnptr_mismatch,
    string,
    stdlib,
    stdlib_conv,
    stdlib_end,
    stdlib_div,
    bit_assign,
    at_rom,
    at_ram,
    place_qualifiers,
    div_pow2,
    ptr_elem,
    direct_copy,
    post_step,
    flash_narrow,
    printf_length,
    printf_long_string,
    printf_order,
    printf_plain,
    printf_direct,
    printf_putch,
    goto_dead,
    printf_eg,
    isr_shared,
    isr_shared2,
    asm_module,
    sprintf_only,
    review_misc,
    arg_order,
    ptr_params,
    ptr_index16,
    pointer_spaces,
    int24_not_pointer,
    printf,
    delay,
    structinit,
    structval,
    structval_rec,
    float,
    float2,
    for_loops,
    narrow_opts,
    float_chain,
    float_ident,
    float_alias,
    printf_float,
    printf_ll,
    ll_float,
    ll_const,
    ll,
    ll2,
    ll_rec,
    extern_complete,
    tentative_array,
    tentative_struct,
    di_race,
    assert,
    fmulerr,
    byte_range,
    vm_types
);

/// The programs again, built with `-O2`: those with loops, switches, arithmetic and copies, which that option compiles
/// differently.
mod speed {
    macro_rules! speed_tests {
        ($($name:ident),* $(,)?) => { $( #[test] fn $name() { super::common::check_speed(stringify!($name), "16F18345"); } )* };
    }

    speed_tests!(
        arith, shifts, shift_over, control, arrays, ptr_index, structs, bitfields, strings, wide, funcs, fnptr, fnptr_cast, byte_range
    );

    /// On a PIC18: the recursion and the arrays need more RAM than the PIC16 above has to spare.
    #[test]
    fn vm_types() {
        super::common::check_speed("vm_types", "18F46K22");
    }

    /// On two PIC18: the program is larger than the flash of the PIC16 above.
    #[test]
    fn shift_counts() {
        super::common::check_speed("shift_counts", "18F46K22");
    }

    /// On two PIC18: the program recurses deeper than the RAM of the PIC16 above holds.
    #[test]
    fn recursion() {
        super::common::check_speed("recursion", "18F46K22");
    }
}

#[test]
fn several_source_files() {
    common::check_path("several_source_files", &common::root().join("tests/c/multi/main.c"));
}

#[test]
fn an_inline_function_of_a_shared_header() {
    common::check_path("multi_inline", &common::root().join("tests/c/multi_inline/main.c"));
}

#[test]
fn two_files_with_the_device_header_and_an_interrupt_routine() {
    common::check_path("multi_xc", &common::root().join("tests/c/multi_xc/main.c"));
}

#[test]
fn function_pointers_across_files_with_their_own_structures() {
    common::check_path("multi_fnptr", &common::root().join("tests/c/multi_fnptr/main.c"));
}

#[test]
fn block_extern_behind_a_file_scope_name() {
    common::check_path("block_extern", &common::root().join("tests/c/block_extern/main.c"));
}

/// Programs on each kind of interrupt controller: the Q10's, the K22's (IPEN in RCON) and the Q41's.
#[test]
fn ei_and_di() {
    for device in ["18F27Q10", "18F46K22", "18F16Q41"] {
        common::check_on("eidi", device);
        common::check_on("priorities", device);
    }
}

/// The vector table of the PIC18-Q41: `__interrupt(irq(...), base(...))`.
#[test]
fn vector_tables() {
    common::check_on("ivt", "18F16Q41");
}

/// On the PIC18-Q41, whose data addresses are 14 bits, objects placed with `__at` above 0xFFF are RAM.
#[test]
fn at_above_0xfff_on_the_q41() {
    common::check_on("at_ram_q41", "18F16Q41");
}

/// The ID locations and configuration words lie above 0xFFFF: a pointer to them keeps three bytes even where the
/// program memory of the part ends below that.
#[test]
fn const_at_above_the_flash_of_a_small_part() {
    common::check_on("at_rom", "18F16Q41");
}

/// `_Complex` on each of the cores.
#[test]
fn complex_on_every_core() {
    for part in ["18F46K22", "16F18076", "DSPIC33CK64MC105"] {
        common::check_on("complex", part);
    }
    common::check_on("complex_lib", "DSPIC33CK64MC105");
    common::check_speed("complex", "16F18076");
    common::check_on_unoptimised("complex", "DSPIC33CK64MC105");
}

/// `<setjmp.h>` is written by the code generator of each core, and works on the stacks of the part.
#[test]
fn setjmp_on_every_core() {
    for part in ["18F46K22", "18F16Q41", "16F18076", "DSPIC33CK64MC105"] {
        common::check_on("setjmp", part);
    }
    for part in ["18F46K22", "18F16Q41"] {
        common::check_on("setjmp_isr", part);
    }
    common::check_speed("setjmp", "16F18076");
    common::check_on_unoptimised("setjmp", "16F18076");
}

/// On a part with at most 64 KB of program memory a pointer that only holds program-memory addresses takes two bytes
/// (or one, with the tables in one page: the second of each pair keeps them whatever the size).
macro_rules! narrow_tests {
    ($($name:ident: $prog:literal, $dev:literal, $forced:literal;)*) => {
        $( #[test] fn $name() { if $forced { common::check_on_forced($prog, $dev) } else { common::check_on($prog, $dev) } } )*
    };
}

narrow_tests! {
    narrow_ptr_k22: "ptr_narrow", "18F46K22", false;
    narrow_ptr_q41: "ptr_narrow", "18F16Q41", false;
    narrow_reread_k22: "flash_reread", "18F46K22", false;
    narrow_reread_q41: "flash_reread", "18F16Q41", false;
    table_k22: "flash_ptr_table", "18F46K22", false;
    table_q41: "flash_ptr_table", "18F16Q41", false;
    table_byte_k22: "flash_ptr_table", "18F46K22", true;
    index_k22: "ptr_index", "18F46K22", false;
    index_q41: "ptr_index", "18F16Q41", false;
    byte_ptr_k22: "ptr_narrow", "18F46K22", true;
    byte_ptr_q41: "ptr_narrow", "18F16Q41", true;
    byte_reread_k22: "flash_reread", "18F46K22", true;
    byte_reread_q41: "flash_reread", "18F16Q41", true;
}

/// The initial values copied from program memory (PIC18), and a byte divided on bytes, on other parts.
#[test]
fn init_image_k22() {
    common::check_on("init_image", "18F46K22");
}

#[test]
fn init_image_q41() {
    common::check_on("init_image", "18F16Q41");
}

/// Single variables are copied from the same table as arrays: TBLPTR is loaded once, and none is stored by itself.
#[test]
fn init_vars_k22() {
    common::check_on("init_vars", "18F46K22");
    let dir = common::scratch("init-vars-table");
    let hex = common::cpic_build_for("18F46K22", &common::root().join("tests/c/init_vars.c"), &dir, &[]).unwrap();
    let text = std::fs::read_to_string(hex.with_extension("S")).unwrap();
    assert_eq!(text.matches("movlw low(__IVALS)").count(), 1);
    assert!(!text.contains("movwf C_c,") && !text.contains("movwf C_j,"), "a variable is stored by itself");
}

#[test]
fn ptr_store_others() {
    for device in ["18F46K22", "18F16Q41", "16F18345"] {
        common::check_on("ptr_store", device);
    }
}

#[test]
fn store_value_others() {
    for device in ["18F46K22", "18F16Q41", "16F18345", "DSPIC33CK64MC105"] {
        common::check_on("store_value", device);
    }
    common::check_on_unoptimised("store_value", "18F27Q10");
}

#[test]
fn init_image_pic16() {
    common::check_on("init_image", "16F18345");
}

#[test]
fn div_byte_k22() {
    common::check_on("div_byte", "18F46K22");
}

#[test]
fn div_byte_pic16() {
    common::check_on("div_byte", "16F18345");
}

/// Counters kept in a byte, and the library's fill and copy routines, on other parts.
#[test]
fn loop_narrow_k22() {
    common::check_on("loop_narrow", "18F46K22");
}

#[test]
fn loop_narrow_pic16() {
    common::check_on("loop_narrow", "16F18345");
}

#[test]
fn mem_fns_k22() {
    common::check_on("mem_fns", "18F46K22");
}

#[test]
fn mem_fns_pic16() {
    common::check_on("mem_fns", "16F18345");
}

#[test]
fn addr_idx_k22() {
    common::check_on("addr_idx", "18F46K22");
}

#[test]
fn addr_idx_q41() {
    common::check_on("addr_idx", "18F16Q41");
}

#[test]
fn addr_idx_pic16() {
    common::check_on("addr_idx", "16F18345");
}

#[test]
fn branch_temp_k22() {
    common::check_on("branch_temp", "18F46K22");
}

#[test]
fn branch_temp_q41() {
    common::check_on("branch_temp", "18F16Q41");
}

#[test]
fn branch_temp_pic16() {
    common::check_on("branch_temp", "16F18345");
}

#[test]
fn skip_branch_k22() {
    common::check_on("skip_branch", "18F46K22");
}

#[test]
fn skip_branch_q41() {
    common::check_on("skip_branch", "18F16Q41");
}

#[test]
fn skip_branch_pic16() {
    common::check_on("skip_branch", "16F18345");
}

#[test]
fn scaled_idx_k22() {
    common::check_on("scaled_idx", "18F46K22");
}

#[test]
fn scaled_idx_q41() {
    common::check_on("scaled_idx", "18F16Q41");
}

#[test]
fn scaled_idx_pic16() {
    common::check_on("scaled_idx", "16F18345");
}

#[test]
fn ptr_copy_k22() {
    common::check_on("ptr_copy", "18F46K22");
}

#[test]
fn ptr_copy_q41() {
    common::check_on("ptr_copy", "18F16Q41");
}

#[test]
fn ptr_copy_pic16() {
    common::check_on("ptr_copy", "16F18345");
}

#[test]
fn loop_after_k22() {
    common::check_on("loop_after", "18F46K22");
}

#[test]
fn loop_after_q41() {
    common::check_on("loop_after", "18F16Q41");
}

#[test]
fn loop_after_pic16() {
    common::check_on("loop_after", "16F18345");
}

/// Constant structures in program memory built without the optimiser and for speed, on both 8-bit families.
#[test]
fn const_aggregates_at_every_level() {
    if !common::require_sim("const_agg at -O0 and -O2") {
        return;
    }
    // no table takes RAM, the one declared `extern` before its definition included
    let dir = common::scratch("const-agg-ram");
    let hex = common::cpic_build("tests/c/const_agg.c".as_ref(), &dir, &["tests/c/const_agg_b.c"]).unwrap();
    let listing = std::fs::read_to_string(hex.with_extension("S")).unwrap();
    for table in ["C_tbl", "C_w", "C_cal", "C_cmds", "C_other", "C_gain"] {
        assert!(!listing.lines().any(|l| l.starts_with(&format!("{table} equ "))), "{table} is in RAM");
    }
    common::check_speed("const_agg", "16F18076");
    common::check_on_unoptimised("const_agg", "18F27Q10");
    common::check_on_unoptimised("const_agg", "16F18076");
    common::check_on_forced("const_agg", "18F27Q10");
}

#[test]
fn ptr_field_unoptimised() {
    common::check_on_unoptimised("ptr_field", "18F27Q10");
    common::check_on_unoptimised("ptr_field", "18F16Q41");
}

#[test]
fn ptr_field_q41() {
    common::check_on("ptr_field", "18F16Q41");
}

#[test]
fn ptr_field_for_speed() {
    common::check_speed("ptr_field", "16F18345");
}

#[test]
fn lean_runs_other_builds() {
    common::check_speed("lean_runs", "16F18076");
    common::check_on_unoptimised("lean_runs", "18F27Q10");
    common::check_on_unoptimised("lean_runs", "16F18076");
    common::check_on("lean_runs", "18F16Q41");
}

#[test]
fn table_addr_other_builds() {
    common::check_speed("table_addr", "16F18076");
    common::check_on_unoptimised("table_addr", "18F27Q10");
    common::check_on_unoptimised("table_addr", "16F18076");
    common::check_on("table_addr", "18F16Q41");
    common::check_on("table_addr", "18F46K22");
}

#[test]
fn tight_code_other_builds() {
    common::check_speed("tight_code", "16F18076");
    common::check_on_unoptimised("tight_code", "18F27Q10");
    common::check_on_unoptimised("tight_code", "16F18076");
    common::check_on("tight_code", "18F16Q41");
    common::check_on("tight_code", "18F46K22");
}

#[test]
fn result_place_other_builds() {
    common::check_speed("result_place", "16F18076");
    common::check_on_unoptimised("result_place", "18F27Q10");
    common::check_on_unoptimised("result_place", "16F18076");
    for part in ["18F16Q41", "18F46K22"] {
        for name in ["result_place", "result_local", "result_arg"] {
            common::check_on(name, part);
        }
    }
}

#[test]
fn elem_addr_other_builds() {
    common::check_speed("elem_addr", "16F18076");
    common::check_on_unoptimised("elem_addr", "18F27Q10");
    common::check_on("elem_addr", "18F16Q41");
}
