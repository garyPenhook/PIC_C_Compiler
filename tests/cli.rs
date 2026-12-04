//! Command-line behaviour that needs no assembler: assembly output (-S) and rejections.

use std::path::PathBuf;
use std::process::Command;

fn cpic(args: &[&str]) -> (bool, String) {
    let r = Command::new(env!("CARGO_BIN_EXE_cpic"))
        .args(args)
        .output()
        .expect("run cpic");
    (
        r.status.success(),
        String::from_utf8_lossy(&r.stderr).into_owned(),
    )
}

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

fn scratch(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("cpic-test-{}-{name}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    d
}

#[test]
fn empty_main_writes_assembly() {
    let out = scratch("asm").join("empty.hex");
    let (ok, err) = cpic(&[
        root().join("examples/empty.c").to_str().unwrap(),
        "--device",
        "18F27Q10",
        "-S",
        "-o",
        out.to_str().unwrap(),
    ]);
    assert!(ok, "{err}");
    let asm = std::fs::read_to_string(out.with_extension("S")).unwrap();
    assert!(asm.contains("bra __halt"), "{asm}");
}

#[test]
fn unsupported_c_is_rejected_not_ignored() {
    let out = scratch("rej").join("x.hex");
    let (ok, err) = cpic(&[
        root().join("tests/c/reject_alignas.c").to_str().unwrap(),
        "--device",
        "18F27Q10",
        "-S",
        "-o",
        out.to_str().unwrap(),
    ]);
    assert!(!ok);
    assert!(
        err.contains("error[E-UNSUPPORTED]") && err.contains("_Alignas(4)"),
        "{err}"
    );
    assert!(
        err.contains("reject_alignas.c:1:"),
        "the message names the file and line: {err}"
    );
    assert!(
        !out.with_extension("S").exists(),
        "nothing is written after an error"
    );
}

#[test]
fn a_program_with_globals_and_calls_writes_assembly() {
    let dir = scratch("globals");
    let src = dir.join("g.c");
    std::fs::write(&src, "volatile int x; int twice(int v) { return v + v; } int main(void) { x = twice(21); return 0; }").unwrap();
    let out = dir.join("g.hex");
    let (ok, err) = cpic(&[
        src.to_str().unwrap(),
        "--device",
        "18F27Q10",
        "-S",
        "-o",
        out.to_str().unwrap(),
    ]);
    assert!(ok, "{err}");
    let asm = std::fs::read_to_string(out.with_extension("S")).unwrap();
    assert!(asm.contains("C_x equ"), "{asm}");
}

#[test]
fn include_paths_defines_and_the_standard_are_options() {
    let dir = scratch("opts");
    std::fs::create_dir_all(dir.join("inc")).unwrap();
    std::fs::write(dir.join("inc/size.h"), "#define SIZE 4\n").unwrap();
    let src = dir.join("o.c");
    std::fs::write(&src, "#include \"size.h\"\n_Static_assert(SIZE * SCALE == 12, \"-I and -D\");\n_Static_assert(__STDC_VERSION__ == 199901L, \"-std\");\nint main(void) { return 0; }\n").unwrap();
    let out = dir.join("o.hex");
    let args = [
        src.to_str().unwrap(),
        "--device",
        "18F27Q10",
        "-S",
        "-o",
        out.to_str().unwrap(),
    ];
    let inc = format!("-I{}", dir.join("inc").display());
    let (ok, err) = cpic(&[
        args[0],
        args[1],
        args[2],
        args[3],
        args[4],
        args[5],
        &inc,
        "-DSCALE=3",
        "-std=c99",
    ]);
    assert!(ok, "{err}");
    // without them the same file is rejected
    let (ok, err) = cpic(&args);
    assert!(!ok && err.contains("cannot find the include file"), "{err}");
}

#[test]
fn a_syntax_error_is_reported_at_its_place() {
    let dir = scratch("syntax");
    let src = dir.join("s.c");
    std::fs::write(&src, "int main(void)\n{\n    int x = ;\n    return x;\n}\n").unwrap();
    let (ok, err) = cpic(&[
        src.to_str().unwrap(),
        "--device",
        "18F27Q10",
        "-S",
        "-o",
        dir.join("s.hex").to_str().unwrap(),
    ]);
    assert!(!ok);
    assert!(err.contains("s.c:3:13: error[E-SYNTAX]"), "{err}");
    assert!(err.contains("1 error;"), "{err}");
}

#[test]
fn the_ir_can_be_printed() {
    let dir = scratch("ir");
    let out = Command::new(env!("CARGO_BIN_EXE_cpic"))
        .arg(root().join("examples/empty.c"))
        .args(["--device", "18F27Q10", "-S", "--ir", "-o"])
        .arg(dir.join("e.hex"))
        .output()
        .unwrap();
    assert!(out.status.success());
    assert!(String::from_utf8_lossy(&out.stdout).contains("fn main"));
}

#[test]
fn unknown_options_are_refused() {
    assert!(
        cpic(&["--frobnicate", "--device", "18F27Q10"])
            .1
            .contains("unknown option")
    );
}

#[test]
fn several_source_files_make_one_program() {
    let dir = scratch("two");
    let (a, b) = (dir.join("a.c"), dir.join("b.c"));
    std::fs::write(&a, "int twice(int); volatile int x; int main(void) { x = twice(x); return 0; }").unwrap();
    std::fs::write(&b, "int twice(int v) { return v + v; }").unwrap();
    let args = |out: &str| {
        [a.to_str().unwrap(), b.to_str().unwrap(), "--device", "18F27Q10", "-S", out].map(String::from)
    };
    let (ok, err) = cpic(&args("--report").iter().map(String::as_str).collect::<Vec<_>>());
    assert!(ok, "{err}");
    // without `-o` the output is named after the first file
    assert!(dir.join("a.S").exists(), "{err}");
    let (ok, err) = cpic(&[a.to_str().unwrap(), "missing.c", "--device", "18F27Q10", "-S"]);
    assert!(!ok && err.contains("cannot read missing.c"), "{err}");
}

#[test]
fn other_cores_are_refused_for_now() {
    let out = scratch("core").join("y.hex");
    let (ok, err) = cpic(&[
        root().join("examples/empty.c").to_str().unwrap(),
        "--device",
        "16F17146",
        "-S",
        "-o",
        out.to_str().unwrap(),
    ]);
    assert!(!ok);
    assert!(err.contains("only pic18"), "{err}");
}

#[test]
fn missing_device_and_file_are_reported() {
    assert!(cpic(&["examples/empty.c"]).1.contains("no --device"));
    assert!(
        cpic(&["--device", "18F27Q10"])
            .1
            .contains("no source file")
    );
}

#[test]
fn a_very_long_expression_builds_and_a_longer_one_is_refused() {
    let dir = scratch("chain");
    let build = |terms: usize, name: &str| {
        let src = dir.join(format!("{name}.c"));
        std::fs::write(
            &src,
            format!(
                "volatile int r; int main(void) {{ int c = r; r = c{}; return 0; }}\n",
                " + c".repeat(terms)
            ),
        )
        .unwrap();
        cpic(&[
            src.to_str().unwrap(),
            "--device",
            "18F27Q10",
            "-S",
            "-o",
            dir.join(format!("{name}.hex")).to_str().unwrap(),
        ])
    };
    let (ok, err) = build(1500, "ok");
    assert!(ok, "{err}");
    let (ok, err) = build(5000, "toolong");
    assert!(!ok && err.contains("E-DEPTH"), "{err}");
}

/// The software stack of recursive routines: by default it takes the RAM left free; `--stack-size` fixes it, and a size
/// too small for one level of a routine is refused at build time rather than left to the run-time check.
#[test]
fn stack_size_sets_the_software_stack() {
    let dir = scratch("stack");
    let src = root().join("tests/c/recursion.c");
    let asm = |name: &str, extra: &[&str]| {
        let out = dir.join(format!("{name}.hex"));
        let mut args = vec![
            src.to_str().unwrap(),
            "--device",
            "18F27Q10",
            "-S",
            "--report",
            "-o",
            out.to_str().unwrap(),
        ];
        args.extend_from_slice(extra);
        let r = Command::new(env!("CARGO_BIN_EXE_cpic"))
            .args(&args)
            .output()
            .expect("run cpic");
        (
            r.status.success(),
            String::from_utf8_lossy(&r.stdout).into_owned() + &String::from_utf8_lossy(&r.stderr),
        )
    };
    let swstk = |report: &str| {
        report
            .lines()
            .find(|l| l.trim_end().ends_with("__SWSTK"))
            .and_then(|l| l.split_whitespace().nth(1))
            .and_then(|n| n.parse::<u32>().ok())
    };
    let (ok, text) = asm("free", &[]);
    assert!(ok, "{text}");
    let free = swstk(&text).expect("the report lists __SWSTK");
    assert!(
        free > 1000,
        "the stack takes the free RAM of the 27Q10: {text}"
    );
    let (ok, text) = asm("fixed", &["--stack-size", "300"]);
    assert!(ok, "{text}");
    assert_eq!(swstk(&text), Some(300), "{text}");
    let (ok, text) = asm("small", &["--stack-size", "4"]);
    assert!(!ok && text.contains("has no room for one level"), "{text}");
    let (ok, text) = asm("bad", &["--stack-size", "lots"]);
    assert!(
        !ok && text.contains("--stack-size needs a positive number"),
        "{text}"
    );
}

#[test]
fn a_function_used_by_an_interrupt_routine_and_the_main_line_is_refused() {
    let d = scratch("isrshared");
    let src = d.join("x.c");
    std::fs::write(
        &src,
        "volatile unsigned char t;\nstatic void bump(void) { t++; }\nvoid __interrupt() isr(void) { bump(); }\nint main(void) { for (;;) bump(); }\n",
    )
    .unwrap();
    let (ok, err) = cpic(&[
        src.to_str().unwrap(),
        "--device",
        "18F27Q10",
        "-S",
        "-o",
        d.join("x.hex").to_str().unwrap(),
    ]);
    assert!(!ok, "{err}");
    assert!(
        err.contains("'bump' is called from an interrupt routine and the main line"),
        "{err}"
    );
}

#[test]
fn id_locations_reach_the_hex_file() {
    let d = scratch("idloc");
    let src = d.join("x.c");
    std::fs::write(
        &src,
        "#pragma config IDLOC0 = 0x15, IDLOC1 = 0x1234\nint main(void) { return 0; }\n",
    )
    .unwrap();
    let hex = d.join("x.hex");
    let (ok, err) = cpic(&[
        src.to_str().unwrap(),
        "--device",
        "18F27Q10",
        "-o",
        hex.to_str().unwrap(),
    ]);
    assert!(ok, "{err}");
    let text = std::fs::read_to_string(&hex).unwrap();
    // extended linear address 0x0020, then 15 00 34 12 at offset 0
    assert!(text.contains(":020000040020"), "{text}");
    assert!(text.contains(":0400000015003412A1"), "{text}");
}

/// The compiler needs nothing beside it: the chip descriptions are inside the program, so it works from any folder.
#[test]
fn builds_from_another_folder_with_the_built_in_devices() {
    let dir = scratch("alone");
    std::fs::write(dir.join("a.c"), "int main(void) { return 0; }\n").unwrap();
    let r = std::process::Command::new(env!("CARGO_BIN_EXE_cpic"))
        .current_dir(&dir)
        .env_remove("CPIC_DEVICES")
        .args(["a.c", "--device", "PIC18F27Q10", "-S", "-o", "a.hex"])
        .output()
        .unwrap();
    assert!(r.status.success(), "{}", String::from_utf8_lossy(&r.stderr));
    assert!(dir.join("a.S").exists());
}

/// `SOURCE_DATE_EPOCH` fixes `__DATE__` and `__TIME__`; a value that cannot be used is one error, however many files there are.
#[test]
fn source_date_epoch_fixes_the_date() {
    let dir = scratch("epoch");
    let a = dir.join("a.c");
    let b = dir.join("b.c");
    std::fs::write(&a, "int f(void);\nint main(void) { return f(); }\n").unwrap();
    std::fs::write(&b, "const char when[] = __DATE__ \" \" __TIME__;\n_Static_assert(sizeof when == 21, \"\");\nint f(void) { return when[0]; }\n").unwrap();
    let run = |epoch: &str| {
        let r = Command::new(env!("CARGO_BIN_EXE_cpic"))
            .args([a.to_str().unwrap(), b.to_str().unwrap(), "--device", "18F27Q10", "-S", "-o"])
            .arg(dir.join("o.hex"))
            .env("SOURCE_DATE_EPOCH", epoch)
            .output()
            .expect("run cpic");
        (r.status.success(), String::from_utf8_lossy(&r.stderr).into_owned())
    };
    // the text for a given moment is checked in `pp::tests::date_and_time_of_translation`
    let (ok, err) = run("1796428799");
    assert!(ok, "{err}");
    let (ok, err) = run("tomorrow");
    assert!(!ok && err.matches("SOURCE_DATE_EPOCH").count() == 1, "{err}");
}

/// Once one configuration setting is named, every other configuration register is written at its default, so the assembler
/// has none to fill in and warns about none (message 1311). The image is the one the assembler would make, and a register
/// with no implemented bit is left to it.
#[test]
fn configuration_words_left_out_are_written_at_their_defaults() {
    let d = scratch("config-defaults");
    let src = d.join("x.c");
    std::fs::write(&src, "#pragma config WDTE = OFF\nint main(void) { return 0; }\n").unwrap();
    let hex = d.join("x.hex");
    let (ok, err) = cpic(&[src.to_str().unwrap(), "--device", "18F27Q10", "-o", hex.to_str().unwrap()]);
    assert!(ok, "{err}");
    assert!(!err.contains("pic-as"), "the assembler had something to say:\n{err}");
    let asm = std::fs::read_to_string(d.join("x.S")).unwrap();
    assert!(asm.contains("CONFIG CONFIG1L = 0xFF") && asm.contains("CONFIG CONFIG6H = 0xFF"), "{asm}");
    assert!(!asm.contains("CONFIG5H"), "CONFIG5H has no implemented bit:\n{asm}");
    // CONFIG3L is 9Fh (WDTE off); CONFIG5H is the assembler's FFh
    let text = std::fs::read_to_string(&hex).unwrap();
    assert!(text.contains(":0C000000FFFFFFFF9FFFFFFFFFFFFFFF60"), "{text}");
    // no setting named: no configuration word at all
    std::fs::write(&src, "int main(void) { return 0; }\n").unwrap();
    let (ok, err) = cpic(&[src.to_str().unwrap(), "--device", "18F27Q10", "-S", "-o", hex.to_str().unwrap()]);
    assert!(ok, "{err}");
    assert!(!std::fs::read_to_string(d.join("x.S")).unwrap().contains("CONFIG "));
}

/// `--help` names every option the driver accepts (the list is that of `src/main.rs`), on standard output, and succeeds.
#[test]
fn help_lists_every_option() {
    let r = Command::new(env!("CARGO_BIN_EXE_cpic")).arg("--help").output().expect("run cpic");
    assert!(r.status.success());
    let out = String::from_utf8_lossy(&r.stdout);
    let main = std::fs::read_to_string(root().join("src/main.rs")).unwrap();
    let body = &main[main.find("let r: Result<(), String> = match a.as_str()").unwrap()..];
    let mut names = Vec::new();
    for line in body.lines().take_while(|l| !l.contains("s if s.starts_with('-') =>")) {
        let l = line.trim_start();
        if !l.starts_with('"') || !l.contains("=>") {
            continue;
        }
        for alt in l.split("=>").next().unwrap().split('|') {
            names.push(alt.trim().trim_matches('"').to_string());
        }
    }
    assert!(names.len() > 15, "{names:?}");
    for n in names {
        assert!(out.contains(&n), "--help does not mention {n}");
    }
}

/// The functions, constant tables and RAM objects of the program are declared `GLOBAL`, so that `pic-as` puts their names
/// in the ELF symbol table and the map; local labels and the scratch bytes are not.
#[test]
fn program_symbols_are_global() {
    let dir = scratch("globals");
    let src = dir.join("g.c");
    std::fs::write(
        &src,
        "const unsigned char tab[2] = {1, 2};\nvolatile unsigned char i, v;\n\
         static unsigned char get(unsigned char k) { return tab[k & 1]; }\n\
         int main(void) { v = get(i) + get(i + 1); return 0; }\n",
    )
    .unwrap();
    let out = dir.join("g.hex");
    let (ok, err) = cpic(&[src.to_str().unwrap(), "--device", "18F27Q10", "-S", "-o", out.to_str().unwrap()]);
    assert!(ok, "{err}");
    let asm = std::fs::read_to_string(out.with_extension("S")).unwrap();
    let globals: Vec<&str> = asm
        .lines()
        .filter_map(|l| l.strip_prefix("GLOBAL "))
        .flat_map(|l| l.split(", "))
        .collect();
    for want in ["C_get", "C_tab", "C_i", "C_v", "__reset", "__halt"] {
        assert!(globals.contains(&want), "{want} is not global: {globals:?}");
    }
    assert!(!globals.iter().any(|g| g.starts_with("_L") || g.starts_with("__A")), "{globals:?}");
    // the declarations come before the code
    assert!(asm.find("GLOBAL ").unwrap() < asm.find("PSECT code").unwrap());
}

/// `float` arithmetic in an interrupt routine and in the main line is refused once, for what it is, and not once for each of
/// the compiler's routines that do it (whose names the program never wrote); integer arithmetic routines may be shared.
#[test]
fn float_arithmetic_on_both_sides_of_an_interrupt_is_one_clear_error() {
    let d = scratch("isrfloat");
    let src = d.join("x.c");
    std::fs::write(
        &src,
        "volatile float a = 1.5f, b = 2.0f, r, q;\nvolatile unsigned long x = 7, y = 3, u, v;\n\
         void __interrupt() isr(void) { q = a * b + a / b; v = x / y; }\n\
         int main(void) { r = a * b + a / b; u = x / y; for (;;) ; }\n",
    )
    .unwrap();
    let (ok, err) = cpic(&[src.to_str().unwrap(), "--device", "18F27Q10", "-S", "-o", d.join("x.hex").to_str().unwrap()]);
    assert!(!ok, "{err}");
    assert_eq!(err.matches("error:").count(), 1, "{err}");
    assert!(err.contains("`float` arithmetic is done in an interrupt routine and the main line"), "{err}");
    assert!(!err.contains("__f"), "{err}");

    std::fs::write(
        &src,
        "volatile unsigned long x = 7, y = 3, u, v;\n\
         void __interrupt() isr(void) { v = x / y * x; }\nint main(void) { u = x / y * y; for (;;) ; }\n",
    )
    .unwrap();
    let (ok, err) = cpic(&[src.to_str().unwrap(), "--device", "18F27Q10", "-S", "-o", d.join("x.hex").to_str().unwrap()]);
    assert!(ok, "{err}");

    // `sprintf` on both sides is named as what it is: the routines are those of `printf`
    std::fs::write(
        &src,
        "#include <stdio.h>\nchar a[8], b[8];\nvolatile int v = 5;\n\
         void __interrupt() isr(void) { sprintf(a, \"%d\", v); }\nint main(void) { sprintf(b, \"%d\", v); for (;;) ; }\n",
    )
    .unwrap();
    let (ok, err) = cpic(&[src.to_str().unwrap(), "--device", "18F27Q10", "-S", "-o", d.join("x.hex").to_str().unwrap()]);
    assert!(!ok, "{err}");
    assert!(err.contains("`printf` or `sprintf` formatting is done in an interrupt routine and the main line"), "{err}");
}

/// An assembly file on the command line is refused for what it is, not read as C.
#[test]
fn an_assembly_file_is_refused_plainly() {
    let d = scratch("asmfile");
    let src = d.join("start.S");
    std::fs::write(&src, " nop\n").unwrap();
    let (ok, err) = cpic(&[src.to_str().unwrap(), "--device", "18F27Q10", "-S", "-o", d.join("x.hex").to_str().unwrap()]);
    assert!(!ok);
    assert!(err.contains("is an assembly file") && !err.contains("E-SYNTAX"), "{err}");
}

/// An object whose address is taken is never placed at data address 0, where its address would equal the null pointer: on
/// the K22, whose Access Bank starts at 0, the most used variable would otherwise go there.
#[test]
fn an_object_whose_address_is_taken_is_not_at_address_0() {
    let dir = scratch("addr0");
    let src = dir.join("z.c");
    std::fs::write(
        &src,
        "volatile unsigned char x;\nvoid f(volatile unsigned char *p) { if (p) *p = 3; }\n\
         int main(void) { for (;;) { x++; x++; x++; f(&x); } }\n",
    )
    .unwrap();
    let out = dir.join("z.hex");
    let (ok, err) = cpic(&[src.to_str().unwrap(), "--device", "18F46K22", "-S", "-o", out.to_str().unwrap()]);
    assert!(ok, "{err}");
    let asm = std::fs::read_to_string(out.with_extension("S")).unwrap();
    let line = asm.lines().find(|l| l.starts_with("C_x equ")).expect("C_x is placed");
    assert!(!line.starts_with("C_x equ 0x000 "), "{line}");
}
