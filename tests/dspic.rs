//! The dsPIC33 (DSPIC33CK64MC105): programs of `tests/c` are built for the part and run in the simulator, and their
//! results are checked against hand-computed values.

mod common;

use std::path::PathBuf;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

const DEVICE: &str = "DSPIC33CK64MC105";

fn program(name: &str) -> PathBuf {
    let own = common::root().join("tests/cdspic").join(format!("{name}.c"));
    if own.exists() { own } else { common::root().join("tests/c").join(format!("{name}.c")) }
}

fn all_programs() -> Vec<String> {
    let mut v: Vec<String> = ["tests/c", "tests/cdspic"]
        .iter()
        .flat_map(|d| std::fs::read_dir(common::root().join(d)).unwrap())
        .filter_map(|e| e.ok())
        .filter_map(|e| e.file_name().into_string().ok())
        .filter(|n| n.ends_with(".c"))
        .map(|n| n.trim_end_matches(".c").to_string())
        .filter(|n| std::fs::read_to_string(program(n)).is_ok_and(|s| s.lines().take(12).any(|l| l.starts_with("// results:"))))
        .collect();
    v.sort();
    v.dedup();
    v
}

fn run(names: Vec<String>, device: &str) -> Vec<String> {
    let next = AtomicUsize::new(0);
    let failures = Mutex::new(Vec::new());
    let threads = std::thread::available_parallelism().map_or(2, |n| n.get()).min(8);
    std::thread::scope(|s| {
        for _ in 0..threads {
            s.spawn(|| {
                loop {
                    let i = next.fetch_add(1, Ordering::Relaxed);
                    let Some(name) = names.get(i) else { break };
                    let r = std::panic::catch_unwind(|| {
                        common::compare_on_with(name, &program(name), device, !WITHOUT_ORACLE.contains(&name.as_str()))
                    });
                    let msg = match r {
                        Ok(Ok(())) => continue,
                        Ok(Err(e)) => e,
                        Err(e) => e
                            .downcast_ref::<String>()
                            .cloned()
                            .or_else(|| e.downcast_ref::<&str>().map(|s| s.to_string()))
                            .unwrap_or_default(),
                    };
                    failures.lock().unwrap().push(format!("{name}: {}", msg.lines().take(4).collect::<Vec<_>>().join(" | ")));
                }
            });
        }
    });
    let mut f = failures.into_inner().unwrap();
    f.sort();
    f
}

/// Programs that name PIC18 or PIC16 registers, vectors or configuration bits, which this part does not have. Where the
/// feature matters here it has a program of its own in `tests/cdspic`.
const NOT_FOR_THIS_PART: &[&str] = &[
    "at_ram_q41",
    "at_rom",
    "config",
    "ivt",
    "regptr",
    "stack_overflow",
    "xcmacros",
    "di_race",
    "byte_rows",
    "eidi",
    "isr1",
    "isr_calls",
    "isr_shared",
    "isr_shared2",
    "priorities",
    "snprintf_isr",
    "complex_use",
    "setjmp_isr",
    // XC8's `powerup` in PIC18 assembly
    "xc8_powerup",
    // initialised `__at` tables, which the dsPIC33 refuses
    "xc8_const_at",
    // checks the PIC18's assembly routine for a product's rounding error against the C that every other target uses
    "fmulerr",
];

/// Programs whose results XC-DSC does not give, because cpic follows XC8 where the two differ (the size of an enumeration,
/// the layout of bit-fields, `__STDC_HOSTED__`, the wide character and `<stdint.h>` limits), or because they use XC8's own
/// syntax (`__at`, `__bit`, `__persistent`, `__uint24`) or its library (`printf` to `putch`). Their hand-computed values
/// are checked.
const WITHOUT_ORACLE: &[&str] = &[
    "at",
    "bit_assign",
    "odd_elements",
    "strtod",
    "malloc",
    "inttypes",
    "locale_tg",
    "place_qualifiers",
    "div_pow2",
    "blink",
    "bitfields",
    "bitfields2",
    "conf_consts",
    "conf_limits",
    "conf_pp",
    "enums",
    "printf",
    "printf_eg",
    "printf_float",
    "printf_length",
    "printf_ll",
    "printf_order",
    "printf_plain",
    "printf_direct",
    "printf_putch",
    "sprintf_only",
    "conf_c11",
    "conf_constexpr",
    "conf_decl",
    "flexible",
    "structs",
    "init",
    "shift_counts",
    "isr_trap",
    "isr",
    "isr_irq",
    "alignas",
    "at_ram",
    "asm_module",
    // XC-DSC (-O1) answers `(int8_t)(x / 2 + 1) < 0`, `<= 0`, `> 0` and `>= 0` inconsistently (for x = -128 the first and
    // the last two all hold); the values a host compiler gives are checked
    "signed_const_cmp",
    // XC8's `__bit`, `__rom` and `__ram`, and `__at` tables
    "xc8_bits",
];

fn run_set(names: Vec<String>) {
    run_set_on(names, DEVICE);
}

fn run_set_on(names: Vec<String>, device: &str) {
    let f = run(names.clone(), device);
    assert!(f.is_empty(), "{} of {} programs failed:\n{}", f.len(), names.len(), f.join("\n"));
}

#[test]
fn programs_of_the_c_tests_run() {
    if !common::require_sim("the dsPIC33 programs") {
        return;
    }
    let names: Vec<String> = all_programs().into_iter().filter(|n| !NOT_FOR_THIS_PART.contains(&n.as_str())).collect();
    run_set(names);
}

/// Every part of the family (DS70005399D Table 1, p.3) has a description, and runs what does not depend on its peripherals.
#[test]
fn every_part_of_the_family_runs_the_core_programs() {
    if !common::require_sim("the dsPIC33 parts") {
        return;
    }
    let core: Vec<String> = [
        "smoke",
        "structs",
        "fnptr",
        "fnptr_cast",
        "fnptr_mismatch",
        "pointers",
        "isr",
        "isr_irq",
        "alignas",
        "at_ram",
        "asm_module",
        "flexible",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();
    for part in ["DSPIC33CK32MC102", "DSPIC33CK32MC103", "DSPIC33CK32MC105", "DSPIC33CK64MC102", "DSPIC33CK64MC103"] {
        run_set_on(core.clone(), part);
    }
}

/// `*l ^ *r * k` through pointers to volatile data reads `*l` first (DIALECT.md, evaluation order): either may be a
/// register whose read has an effect.
#[test]
fn operands_through_pointers_are_read_left_first() {
    if !common::require_sim("the dsPIC33 read order test") {
        return;
    }
    let dir = common::scratch("dspic-read-order");
    let hex = common::cpic_build_for(DEVICE, &program("read_order"), &dir, &[]).unwrap();
    let text = std::fs::read_to_string(hex.with_extension("S")).unwrap();
    let address = |name: &str| {
        let line = text.lines().find_map(|l| l.trim().strip_prefix(&format!(".equ C_mixed__{name}, "))).unwrap();
        line.split_whitespace().next().unwrap().to_string()
    };
    let code: Vec<&str> = text.lines().skip_while(|l| !l.starts_with("C_mixed:")).take_while(|l| l.trim() != "return").collect();
    let load = |name: &str| {
        code.iter().position(|l| l.trim() == format!("mov {},W3", address(name))).unwrap_or_else(|| panic!("no load of {name}: {code:?}"))
    };
    assert!(load("l") < load("r"), "{code:?}");
}

/// A module that keeps more data than the linker has left is refused with the linker's own message, not linked over the
/// program's objects.
#[test]
fn a_module_with_too_much_data_does_not_link() {
    if !common::require_sim("the dsPIC33 link test") {
        return;
    }
    let dir = common::scratch("dspic-bigmod");
    let c = dir.join("m.c");
    let s = dir.join("big_mod.S");
    std::fs::write(&c, "void big(void);\nint main(void) { big(); return 0; }\n").unwrap();
    std::fs::write(&s, "\t.section .bss,bss\nbig:\t.space 400\n\t.text\n\t.global _big\n_big:\n\treturn\n").unwrap();
    let err = common::cpic_build_for(DEVICE, &c, &dir, &[s.to_str().unwrap()]).unwrap_err();
    assert!(err.contains("the assembler or linker failed"), "{err}");
}
