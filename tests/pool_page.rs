//! Pointers of one byte (`opt::narrow_bytes`) hold the low byte of an address, so every constant table and string must lie
//! in one 256-byte page. Programs of many sizes put the tables at many places; none may cross a page boundary, and with
//! the code in front growing by a statement at a time the padding (`codegen`: `Program::flash_pool`) is met. The size
//! comparison that keeps the two-byte form when the padding costs more is switched off (`CPIC_FORCE_BYTE_PTR`).

use std::process::Command;

fn program(filler: usize) -> String {
    let mut s = String::from(
        "volatile unsigned char sink;\nvolatile unsigned int out[3];\n\
         static unsigned int sum(const char *s) { unsigned int t = 0; while (*s) t += (unsigned char)*s++; return t; }\n\
         int main(void) {\n",
    );
    for i in 0..filler {
        s.push_str(&format!("    sink = (unsigned char)(sink + {});\n", i % 7 + 1));
    }
    s.push_str("    out[0] = sum(\"alpha-beta-gamma-delta-epsilon-zeta-eta-theta-iota-kappa\");\n");
    s.push_str("    out[1] = sum(\"lambda-mu-nu-xi-omicron-pi-rho-sigma-tau-upsilon-phi-chi\");\n");
    s.push_str("    out[2] = sum(\"psi-omega\");\n    return 0;\n}\n");
    s
}

#[test]
fn the_tables_never_cross_a_page() {
    let dir = std::env::temp_dir().join(format!("cpic-pool-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mut narrowed = 0;
    let mut padded = 0;
    for filler in 0..300 {
        let c = dir.join(format!("p{filler}.c"));
        std::fs::write(&c, program(filler)).unwrap();
        let hex = dir.join(format!("p{filler}.hex"));
        let r = Command::new(env!("CARGO_BIN_EXE_cpic"))
            .args([c.to_str().unwrap(), "--device", "18F46K22", "-S", "--lst", "-o", hex.to_str().unwrap()])
            .env("CPIC_FORCE_BYTE_PTR", "1")
            .output()
            .expect("run cpic");
        assert!(r.status.success(), "{}", String::from_utf8_lossy(&r.stderr));
        let asm = std::fs::read_to_string(hex.with_extension("S")).unwrap();
        if !asm.contains("movwf TBLPTRH") {
            continue;
        }
        narrowed += 1;
        // the labels of the tables: the string literals `C_STR`, `C_STR_2`, ...
        let at: Vec<u32> = std::fs::read_to_string(hex.with_extension("lst"))
            .unwrap()
            .lines()
            .filter_map(|l| l.split_once("  C_STR"))
            .filter(|(_, l)| l.ends_with(':'))
            .filter_map(|(a, _)| u32::from_str_radix(a, 16).ok())
            .collect();
        assert_eq!(at.len(), 3, "filler {filler}: {at:?}");
        let lo = *at.iter().min().unwrap();
        // the three strings with their Null, each to a whole word
        let total: u32 = ["alpha-beta-gamma-delta-epsilon-zeta-eta-theta-iota-kappa", "lambda-mu-nu-xi-omicron-pi-rho-sigma-tau-upsilon-phi-chi", "psi-omega"]
            .iter()
            .map(|t| (t.len() as u32 + 2) & !1)
            .sum();
        assert_eq!(lo >> 8, (lo + total - 1) >> 8, "filler {filler}: tables at {at:x?} ({total} bytes) cross a page");
        if lo & 0xFF == 0 {
            padded += 1;
        }
    }
    assert!(narrowed > 20, "the programs should use one-byte pointers (got {narrowed})");
    assert!(padded > 0, "some program should have needed padding");
}
