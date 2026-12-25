//! The debugging information of the `.elf` file: the C source and its lines, and the variables. Built with the built-in
//! assembler, so no tool is needed.

mod common;

use std::process::Command;

const PROGRAM: &str = "struct point { unsigned char x; int y; } origin;
float ratio = 1.5f;
static int twice(int value) { return value * 2; }
int main(void)
{
    origin.y = twice(origin.x) + ratio;
    return 0;
}
";

#[test]
fn the_elf_file_names_the_c_source_and_its_variables() {
    let dir = common::scratch("debuginfo");
    let source = dir.join("typed.c");
    std::fs::write(&source, PROGRAM).unwrap();
    for device in ["18F27Q10", "16F18346"] {
        let hex = dir.join(device).join("typed.hex");
        let out = Command::new(env!("CARGO_BIN_EXE_cpic"))
            .arg(&source)
            .args(["--device", device, "--builtin-assembler", "--save-temps", "-o"])
            .arg(&hex)
            .output()
            .unwrap();
        let said = String::from_utf8_lossy(&out.stderr);
        assert!(out.status.success() && !said.contains("warning"), "{said}");
        let elf = std::fs::read(hex.with_extension("elf")).unwrap();
        let holds = |name: &str| elf.windows(name.len() + 1).any(|w| w[..name.len()] == *name.as_bytes() && w[name.len()] == 0);
        for name in [source.to_str().unwrap(), "origin", "point", "ratio", "float", "value", "main"] {
            assert!(holds(name), "{device}: the ELF file has no '{name}'");
        }
        let asm = std::fs::read_to_string(hex.with_extension("S")).unwrap();
        // the marks the assembler was given are not left in the file that is kept
        assert!(!asm.contains("#line") && asm.contains(";SYM "), "{device}");
    }
}
