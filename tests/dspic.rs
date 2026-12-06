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

fn run(names: Vec<String>) -> Vec<String> {
    let next = AtomicUsize::new(0);
    let failures = Mutex::new(Vec::new());
    let threads = std::thread::available_parallelism().map_or(2, |n| n.get()).min(8);
    std::thread::scope(|s| {
        for _ in 0..threads {
            s.spawn(|| {
                loop {
                    let i = next.fetch_add(1, Ordering::Relaxed);
                    let Some(name) = names.get(i) else { break };
                    let r = std::panic::catch_unwind(|| common::compare_on_with(name, &program(name), DEVICE, !WITHOUT_ORACLE.contains(&name.as_str())));
                    let msg = match r {
                        Ok(Ok(())) => continue,
                        Ok(Err(e)) => e,
                        Err(e) => e.downcast_ref::<String>().cloned().or_else(|| e.downcast_ref::<&str>().map(|s| s.to_string())).unwrap_or_default(),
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
    "asm_module", "at_ram_q41", "at_rom", "config", "ivt", "regptr", "stack_overflow", "xcmacros", "di_race", "eidi", "isr", "isr1",
    "isr_calls", "isr_shared", "isr_shared2", "priorities",
];

/// Programs whose results XC-DSC does not give, because cpic follows XC8 where the two differ (the size of an enumeration,
/// the layout of bit-fields, `__STDC_HOSTED__`, the wide character and `<stdint.h>` limits), or because they use XC8's own
/// syntax (`__at`, `__bit`, `__persistent`, `__uint24`) or its library (`printf` to `putch`). Their hand-computed values
/// are checked.
const WITHOUT_ORACLE: &[&str] = &[
    "at", "bit_assign", "place_qualifiers", "div_pow2", "blink", "bitfields", "bitfields2", "conf_consts", "conf_limits", "conf_pp",
    "enums", "printf", "printf_eg", "printf_float", "printf_length", "printf_ll", "sprintf_only", "conf_c11", "conf_constexpr",
    "conf_decl", "flexible", "structs", "init", "isr_trap", "at_ram",
];

fn run_set(names: Vec<String>) {
    let f = run(names.clone());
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
