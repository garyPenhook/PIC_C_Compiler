//! The enhanced mid-range PIC16 parts: every part of the family builds and runs programs in the simulator, and the
//! results are checked against hand-computed values and, for the larger programs, against the vendor compiler.

mod common;

use std::path::PathBuf;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

/// Every enhanced mid-range part that has a description (`devices/16*.toml`).
fn all_devices() -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir(common::root().join("devices"))
        .unwrap()
        .filter_map(|e| e.ok())
        .filter_map(|e| e.file_name().into_string().ok())
        .filter(|n| n.ends_with(".toml") && !n.ends_with(".expect.toml"))
        .map(|n| n.trim_end_matches(".toml").to_string())
        .filter(|n| common::is_pic16(n))
        .collect();
    v.sort();
    v
}

fn program(name: &str) -> PathBuf {
    let own = common::root().join("tests/c16").join(format!("{name}.c"));
    if own.exists() { own } else { common::root().join("tests/c").join(format!("{name}.c")) }
}

/// Runs `(program, device)` pairs on several threads and reports every one that does not agree.
fn run(jobs: Vec<(String, String)>, oracle: bool) {
    if !common::require_sim("the PIC16 programs") {
        return;
    }
    let next = AtomicUsize::new(0);
    let failures = Mutex::new(Vec::new());
    let threads = std::thread::available_parallelism().map_or(2, |n| n.get()).min(8);
    std::thread::scope(|s| {
        for _ in 0..threads {
            s.spawn(|| {
                loop {
                    let i = next.fetch_add(1, Ordering::Relaxed);
                    let Some((name, device)) = jobs.get(i) else { break };
                    let r = std::panic::catch_unwind(|| common::compare_on_with(name, &program(name), device, oracle));
                    let bad = match r {
                        Ok(Ok(())) => continue,
                        Ok(Err(e)) => e,
                        Err(_) => "the test harness panicked (the program did not stop?)".to_string(),
                    };
                    failures.lock().unwrap().push(format!("{name} on {device}: {bad}"));
                }
            });
        }
    });
    let mut failures = failures.into_inner().unwrap();
    failures.sort();
    assert!(failures.is_empty(), "{} of {} runs failed:\n{}", failures.len(), jobs.len(), failures.join("\n"));
}

fn cross(programs: &[&str], devices: &[String]) -> Vec<(String, String)> {
    devices.iter().flat_map(|d| programs.iter().map(move |p| (p.to_string(), d.clone()))).collect()
}

/// What every part must do, whatever its size (the smallest has 2K words and 256 bytes of RAM): arithmetic, structures,
/// pointers and function pointers, constant data in flash, `__at` objects, `__persistent`, an interrupt routine, and an
/// assembly module.
const CORE: &[&str] = &["smoke", "structs", "fnptr", "pointers", "enums", "place_qualifiers", "isr", "at_ram", "flash", "asm_module"];

#[test]
fn every_part_runs_the_core_programs() {
    run(cross(CORE, &all_devices()), false);
}

/// One part from each data sheet runs every program of tests/c that fits the smallest part and has hand-computed results.
const WIDE: &[&str] = &[
    "alias",
    "arg_order",
    "arrays",
    "bit_assign",
    "bitfields",
    "conf_c11",
    "conf_constexpr",
    "conf_decl",
    "conf_expr",
    "conf_func",
    "conf_lex",
    "conf_pp",
    "conf_stmt",
    "di_race",
    "dialect",
    "div_pow2",
    "enums",
    "extern_complete",
    "flexible",
    "fnptr",
    "fnptr_cast",
    "fnptr_mismatch",
    "fnptr_rec",
    "generic",
    "globals",
    "goto_dead",
    "order",
    "pointers",
    "printf_length",
    "ptr_params",
    "ptr_recursion",
    "ptr_table",
    "result_param",
    "table_negate",
    "smoke",
    "sprintf_only",
    "stack_overflow",
    "stdlib_conv",
    "stdlib_div",
    "structinit",
    "structs",
    "structval",
    "structval_rec",
    "tentative_array",
    "tentative_struct",
    "wide",
    "assert",
    "xcmacros",
    "flash_ptr_table",
    "const_agg",
    "const_copy",
    "xc8_bits",
    "xc8_const_at",
    "xc8_powerup",
    "ptr_narrow",
    "flash_reread",
    "ptr_index",
    "direct_copy",
    "div_pair_gap",
    "post_step",
    "flash_narrow",
    "bit_store",
    "either_space",
];

/// The part named first in each data sheet's list, and an LF part of a family that has them.
const ONE_PER_DATA_SHEET: &[&str] = &[
    "16F13113",
    "16F13214",
    "16F15213",
    "16F15313",
    "16LF15324",
    "16F15325",
    "16F15354",
    "16F15356",
    "16F17126",
    "16F18056",
    "16F18313",
    "16LF18324",
    "16F18325",
    "16F18326",
];

#[test]
fn one_part_of_each_data_sheet_runs_the_wide_set() {
    let devices: Vec<String> = ONE_PER_DATA_SHEET.iter().map(|s| s.to_string()).collect();
    run(cross(WIDE, &devices), false);
}

/// The largest parts (2 KB of RAM, 16K words) run the rest of the C programs too, and their results are compared with
/// the vendor compiler's where the program has no hand-computed values.
const LARGE: &[&str] = &[
    "arith",
    "control",
    "shifts",
    "effects",
    "funcs",
    "init",
    "delay",
    "eidi",
    "isr1",
    "isr_calls",
    "critical",
    "snprintf",
    "vsnprintf_int",
    "own_vprintf",
    "regptr",
    "xchdr",
    "blink",
    "complit",
    "conf_consts",
    "conf_limits",
    "conf_types",
    "float",
    "float2",
    "for_loops",
    "narrow_opts",
    "float_alias",
    "float_chain",
    "ll",
    "ll2",
    "ll_const",
    "ll_float",
    "printf",
    "printf_eg",
    "printf_float",
    "printf_ll",
    "recursion",
    "float_recursion",
    "review_misc",
    "stdlib",
    "stdlib_end",
    "string",
    "strings",
    "printf_long_string",
    "printf_order",
    "printf_plain",
    "printf_direct",
    "printf_putch",
    "varargs",
    "varargs_ptr",
    "vla",
    "vla_goto",
    "vla_pool",
    "vla_trap",
    "vla_trap_long",
    "bitfields2",
    "memmove16",
    "lean_runs",
    "elem_addr",
    "table_addr",
    "tight_code",
    "result_place",
    "result_local",
    "result_arg",
    "shared_byte",
    "byte_rows",
    "table_unconst",
    "image_union",
    "literal_char_ptr",
    "func_name",
    "byte_offset",
    "signed_const_cmp",
    "byte_range",
    "mask_index",
    "vm_types",
    "ptr_elem",
];

#[test]
fn the_largest_parts_run_the_larger_programs() {
    let devices: Vec<String> = ["16F18076", "16F15386"].iter().map(|s| s.to_string()).collect();
    run(cross(LARGE, &devices), true);
    run(cross(WIDE, &devices), true);
}

/// A program of several pages with float routines moved into their calls gives the right results, and the pages
/// are still followed through them.
#[test]
fn float_routines_keep_page_tracking() {
    let path = program("float_paged");
    run(vec![("float_paged".into(), "16F18076".into())], false);
    let dir = common::scratch("pic16-float-paged");
    let hex = common::cpic_build_for("16F18076", &path, &dir, &[]).unwrap();
    let text = std::fs::read_to_string(hex.with_extension("S")).unwrap();
    let count = |ops: &[&str]| text.lines().filter(|l| l.split_whitespace().next().is_some_and(|w| ops.contains(&w))).count();
    let (selects, transfers) = (count(&["movlp"]), count(&["call", "goto"]));
    assert!(count(&["goto"]) + count(&["call"]) > 0 && selects * 2 < transfers, "{selects} movlp for {transfers} call and goto");
}

/// Initial values of arrays are copied from one table, its pointer loaded once, and every byte arrives.
#[test]
fn initial_values_are_copied_from_one_table() {
    run(["16F18076", "16F18345"].map(|d| ("init_table".to_string(), d.to_string())).to_vec(), false);
    let dir = common::scratch("pic16-init-table");
    let hex = common::cpic_build_for("16F18076", &program("init_table"), &dir, &[]).unwrap();
    let text = std::fs::read_to_string(hex.with_extension("S")).unwrap();
    assert_eq!(text.matches("movlw low __IVALS").count(), 1);
    // the arrays without the zeros at their ends are 288 + 256 + 42 + 40 + 40 bytes; a few single variables may join them
    let words = text.lines().skip_while(|l| !l.starts_with("__IVALS:")).skip(1).take_while(|l| l.trim().starts_with("retlw")).count();
    assert!((666..690).contains(&words), "{words} words in the table");
}

/// A program of several pages that goes through pointers, a jump table, a 32-bit signed division and an interrupt routine
/// has its pages followed. One with a pointer that may
/// reach `PCLATH` selects the page at every call.
#[test]
fn pointers_keep_page_tracking_unless_one_may_reach_pclath() {
    let path = program("paged_ptr");
    run(vec![("paged_ptr".into(), "16F18076".into())], false);
    let dir = common::scratch("pic16-paged-ptr");
    let built = |extra: &[&str]| {
        let hex = common::cpic_build_for("16F18076", &path, &dir, extra).unwrap();
        let text = std::fs::read_to_string(hex.with_extension("S")).unwrap();
        let count = |ops: &[&str]| text.lines().filter(|l| l.split_whitespace().next().is_some_and(|w| ops.contains(&w))).count();
        assert_eq!(count(&["brw"]), 1, "{extra:?}: the jump table");
        (count(&["movlp"]), count(&["call", "goto"]))
    };
    for extra in [&[][..], &["-DNAMED"]] {
        let (selects, transfers) = built(extra);
        assert!(selects > 0 && selects * 4 < transfers, "{extra:?}: {selects} movlp for {transfers} call and goto");
    }
    for extra in ["-DCORE", "-DSHADOW", "-DNUMBER", "-DCAST", "-DPEEK", "-DSUM", "-DFIXED", "-DOVERLAY", "-DPUN"] {
        let (selects, transfers) = built(&[extra]);
        assert_eq!(selects, transfers, "{extra}: a pointer that may reach PCLATH");
    }
}

/// `#pragma config` writes the configuration words, from 8007h on (a word is two bytes of the hex file at twice its
/// address, 1000Eh): PIC16F15313 with `FEXTOSC = OFF` (100), `RSTOSC = HFINT1` (110) and `WDTE = OFF` (00) has
/// CONFIG1 = 3FECh and CONFIG3 = 3F9Fh, every other bit being 1 (DS40001897C registers 5-1 to 5-3, pages 76-78).
#[test]
fn configuration_words_are_written_as_the_data_sheet_has_them() {
    let dir = common::scratch("pic16-config");
    let src = dir.join("c.c");
    std::fs::write(&src, "#pragma config FEXTOSC = OFF, RSTOSC = HFINT1, WDTE = OFF\nint main(void) { return 0; }\n").unwrap();
    let hex = common::cpic_build_for("16F15313", &src, &dir, &[]).unwrap();
    let text = std::fs::read_to_string(hex).unwrap();
    assert!(text.contains(":0A000E00EC3FFF3F9F3FFF3FFF3F25"), "{text}");
}

/// `eeprom_read`, `eeprom_write`, `__EEPROM_DATA` and `__eeprom`, on a part of each generation of mid-range EEPROM.
#[test]
fn data_eeprom() {
    let devices = ["16F18076".to_string(), "16F18326".to_string()];
    run(cross(&["eeprom_fn", "eeprom_obj", "eeprom_flow"], &devices), true);
}

/// `a[i] op= x` works the address out once, so a volatile index is read once; `a[i] = a[i] op x` reads it twice. (Built for
/// speed: the code for the address would be a shared block, called twice.)
#[test]
fn a_volatile_index_is_read_as_often_as_it_is_written_in_the_program() {
    let dir = common::scratch("pic16-volatile-index");
    let src = dir.join("v.c");
    for part in ["16F18076", "18F27Q10"] {
        for (statement, reads) in
            [("a[vi] += 3;", 1), ("a[vi]++;", 1), ("w[vi] ^= 0x1234;", 1), ("a[vi] = a[vi] + 3;", 2), ("w[vi] = w[vi] + 1;", 2)]
        {
            std::fs::write(&src, format!("volatile unsigned char vi;\nstatic unsigned char a[8];\nstatic unsigned int w[8];\nvolatile unsigned int out;\nint main(void)\n{{\n    {statement}\n    out = a[2] + w[3];\n    return 0;\n}}\n")).unwrap();
            let hex = common::cpic_build_for(part, &src, &dir, &["-O2"]).unwrap();
            let text = std::fs::read_to_string(hex.with_extension("S")).unwrap();
            let main: Vec<&str> = text
                .lines()
                .filter(|l| {
                    l.starts_with(char::is_whitespace) && l.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_')).any(|w| w == "C_vi")
                })
                .collect();
            assert_eq!(main.len(), reads, "{part}: {statement}\n{text}");
        }
    }
}
