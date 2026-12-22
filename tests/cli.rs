//! Command-line behaviour that needs no assembler: assembly output (-S) and rejections.

use std::process::Command;

mod common;
use common::{root, scratch};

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

/// Each part gets the family macro of its own family and no other, and the macros MPLAB XC8 v4.00 defines for it
/// (`xc8-cc -E` on each part: `_PIC14E` on the 32-bank PIC16 parts, `_PIC14EX` on the 64-bank ones, `__PICC__` and
/// `__PICCPRO__` on the PIC16, `_PIC18` and `__PICC18__` on the PIC18; none of them on the dsPIC33).
#[test]
fn each_family_defines_its_own_macros() {
    let dir = scratch("family");
    let src = dir.join("f.c");
    std::fs::write(
        &src,
        "#include <xc.h>\n\
         #if defined(__PIC18__) + defined(__PIC16__) + defined(__dsPIC33__) != 1\n#error one family macro\n#endif\n\
         #if defined(__PIC16__) != (defined(__PICC__) && defined(__PICCPRO__))\n#error __PICC__\n#endif\n\
         #if defined(__PIC18__) != (defined(_PIC18) && defined(__PICC18__))\n#error _PIC18\n#endif\n\
         #if defined(_PIC14E) && defined(_PIC14EX) || defined(__PIC16__) != (defined(_PIC14E) || defined(_PIC14EX))\n#error _PIC14E\n#endif\n\
         #if defined(__dsPIC33__) && defined(__XC8)\n#error __XC8\n#endif\n\
         #if !defined(__dsPIC33__) && (__XC8_VERSION != 40000 || __XC != 1 || defined(_XC8_VERSION))\n#error __XC8_VERSION\n#endif\n\
         #ifdef _PIC14EX\n#error extended\n#endif\n\
         int main(void) { return 0; }\n",
    )
    .unwrap();
    let out = dir.join("f.hex");
    for (part, extended) in [
        ("18F27Q10", false),
        ("18F16Q41", false),
        ("18F46K22", false),
        ("16F18345", false),
        ("16LF18313", false),
        ("16F15356", true),
        ("16F13145", true),
        ("16F18056", true),
        ("dsPIC33CK64MC105", false),
    ] {
        let (ok, err) = cpic(&[src.to_str().unwrap(), "--device", part, "-S", "-o", out.to_str().unwrap()]);
        if extended {
            assert!(!ok && err.contains("#error extended") && !err.contains("E-PP-ERROR]: #error _") && err.contains("1 error"), "{part}: {err}");
        } else {
            assert!(ok, "{part}: {err}");
        }
    }
}

/// `-O2` builds for speed, `-Os` and `-O1` are the default, and the last `-O` option counts.
#[test]
fn the_last_optimisation_option_counts() {
    let dir = scratch("levels");
    let src = dir.join("l.c");
    std::fs::write(
        &src,
        "volatile unsigned int r[8]; unsigned int a[8];\n\
         int main(void) { unsigned char i; for (i = 0; i < 8; i++) a[i] = i * 100u; for (i = 0; i < 8; i++) r[i] = a[i] / 7u + (a[i] << 5); return 0; }\n",
    )
    .unwrap();
    let build = |options: &[&str]| {
        let out = dir.join("l.hex");
        let mut args = vec![src.to_str().unwrap(), "--device", "18F27Q10", "-S", "-o", out.to_str().unwrap()];
        args.extend(options);
        let (ok, err) = cpic(&args);
        assert!(ok, "{options:?}: {err}");
        std::fs::read_to_string(out.with_extension("S")).unwrap()
    };
    let size = build(&[]);
    let speed = build(&["-O2"]);
    assert_ne!(speed, size, "-O2 built the same code as no option");
    for same in [&["-Os"][..], &["-O1"], &["-O2", "-Os"], &["-O0", "-Os"]] {
        assert!(build(same) == size, "{same:?}");
    }
    assert!(build(&["-Os", "-O2"]) == speed);
    assert!(build(&["-O2", "-O0"]) == build(&["-O0"]));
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
fn the_dspic33_is_accepted() {
    let out = scratch("core").join("y.hex");
    let (ok, err) = cpic(&[root().join("examples/empty.c").to_str().unwrap(), "--device", "DSPIC33CK64MC105", "-S", "-o", out.to_str().unwrap()]);
    assert!(ok, "{err}");
    assert!(out.with_extension("S").exists());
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

/// A function that an interrupt routine and the main line both run is written once for each (tests/c/isr_shared.c runs them);
/// only a label in its assembly, which cannot be written twice, stops that.
#[test]
fn a_function_used_by_an_interrupt_routine_and_the_main_line_is_copied() {
    let d = scratch("isrshared");
    let src = d.join("x.c");
    let out = d.join("x.hex");
    let build = |text: &str| {
        std::fs::write(&src, text).unwrap();
        cpic(&[src.to_str().unwrap(), "--device", "18F27Q10", "-S", "-O0", "-o", out.to_str().unwrap()])
    };
    let (ok, err) = build("volatile unsigned char t;\nstatic void bump(void) { t++; }\nvoid __interrupt() isr(void) { bump(); }\nint main(void) { for (;;) bump(); }\n");
    assert!(ok, "{err}");
    let asm = std::fs::read_to_string(out.with_extension("S")).unwrap();
    assert!(asm.contains("C_bump_I0:") && asm.contains("C_bump:"), "{asm}");

    // `sprintf` on both sides gets its own formatting state as well as its own routines
    let (ok, err) = build("#include <stdio.h>\nchar a[8], b[8];\nvolatile int v = 5;\nvoid __interrupt() isr(void) { sprintf(a, \"%d\", v); }\nint main(void) { sprintf(b, \"%d\", v); for (;;) ; }\n");
    assert!(ok, "{err}");
    let asm = std::fs::read_to_string(out.with_extension("S")).unwrap();
    assert!(asm.contains("C___pf_sink_I0 equ"), "{asm}");

    // a colon that is not after a label
    let (ok, err) = build("static void sep(void) { asm(\"movlw ':'\"); }\nvoid __interrupt() isr(void) { sep(); }\nint main(void) { for (;;) sep(); }\n");
    assert!(ok, "{err}");
    let (ok, err) = build("static void spin(void) { asm(\"here: nop\"); }\nvoid __interrupt() isr(void) { spin(); }\nint main(void) { for (;;) spin(); }\n");
    assert!(!ok && err.contains("E-UNSUPPORTED") && err.contains("cannot be written twice"), "{err}");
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

/// The K22's ID locations are a byte each, eight of them.
#[test]
fn byte_wide_id_locations() {
    let d = scratch("idloc-k22");
    let src = d.join("x.c");
    std::fs::write(&src, "#pragma config IDLOC0 = 0x15, IDLOC1 = 0x34, IDLOC7 = 0x5A\nint main(void) { return 0; }\n").unwrap();
    let hex = d.join("x.hex");
    let args = [src.to_str().unwrap(), "--device", "18F46K22", "-o", hex.to_str().unwrap()];
    let (ok, err) = cpic(&args);
    assert!(ok, "{err}");
    let text = std::fs::read_to_string(&hex).unwrap();
    // 15 34 at 200000h, 5A at 200007h
    assert!(text.contains(":02000000153"), "{text}");
    assert!(text.contains(":010007005A9E"), "{text}");
    std::fs::write(&src, "#pragma config IDLOC8 = 1\nint main(void) { return 0; }\n").unwrap();
    let (ok, err) = cpic(&args);
    assert!(!ok && err.contains("E-CONFIG"), "{err}");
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
    // with `pic-as` where there is one, which warns of a configuration word it is not given
    let pic_as = backend::driver::find_pic_as().map(|p| p.display().to_string());
    let mut args = vec![src.to_str().unwrap(), "--device", "18F27Q10", "--save-temps", "-o", hex.to_str().unwrap()];
    if let Some(pic_as) = &pic_as {
        args.extend(["--pic-as", pic_as]);
    }
    let (ok, err) = cpic(&args);
    assert!(ok, "{err}");
    assert!(!err.contains("pic-as:"), "the assembler had something to say:\n{err}");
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

/// The PIC18F46K22 has two settings `FOSC = RC`: the one XC8 takes is the later, 6 (26h with the other fields'
/// defaults), not the earlier, 14.
#[test]
fn the_later_of_two_settings_with_one_name_is_taken() {
    let d = scratch("config-duplicate");
    let src = d.join("x.c");
    std::fs::write(&src, "#pragma config FOSC = RC\nint main(void) { return 0; }\n").unwrap();
    let hex = d.join("x.hex");
    let (ok, err) = cpic(&[src.to_str().unwrap(), "--device", "18F46K22", "--save-temps", "-S", "-o", hex.to_str().unwrap()]);
    assert!(ok, "{err}");
    let asm = std::fs::read_to_string(d.join("x.S")).unwrap();
    assert!(asm.contains("CONFIG CONFIG1H = 0x26"), "{asm}");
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
    let dir = scratch("globals-module");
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

/// What an assembly module on the command line may and may not do (tests/c/asm_module.c runs one).
#[test]
fn assembly_modules_are_checked() {
    let d = scratch("asmfile");
    let file = |name: &str, text: &str| {
        let p = d.join(name);
        std::fs::write(&p, text).unwrap();
        p.to_str().unwrap().to_string()
    };
    let out = d.join("x.hex").to_str().unwrap().to_string();
    let run = |files: &[&str]| {
        let mut args = files.to_vec();
        args.extend(["--device", "18F27Q10", "-S", "-o", &out]);
        cpic(&args)
    };
    let module = file("m.s", "PSECT t,class=CODE,reloc=2\n_go:\n    return\n    END\n");
    let main = file("a.c", "void go(void);\nint main(void) { go(); return 0; }\n");
    let (ok, err) = run(&[&main, &module]);
    assert!(ok, "{err}");
    assert!(std::fs::read_to_string(d.join("x.S")).unwrap().contains("call _go"));
    for (name, text, want) in [
        ("p.c", "void go(int);\nint main(void) { go(1); return 0; }\n", "takes no parameters"),
        ("r.c", "char go(void);\nint main(void) { return go(); }\n", "takes no parameters"),
        ("i.c", "void go(void);\nvoid __interrupt() isr(void) { go(); }\nint main(void) { return 0; }\n", "reached from an interrupt routine"),
        ("u.c", "void gone(void);\nint main(void) { gone(); return 0; }\n", "E-UNDEF"),
    ] {
        let c = file(name, text);
        let (ok, err) = run(&[&c, &module]);
        assert!(!ok && err.contains(want), "{name}: {err}");
    }
    let calls_c = file("c.s", "_go:\n    call C_helper\n    return\n");
    let helper = file("h.c", "void go(void);\nvoid helper(void) {}\nint main(void) { go(); helper(); return 0; }\n");
    let (ok, err) = run(&[&helper, &calls_c]);
    assert!(!ok && err.contains("cannot call C"), "{err}");
    // the generated assembly would be written over a module of the output's name
    let clash = file("x.S", "_go:\n    return\n");
    let (ok, err) = run(&[&main, &clash]);
    assert!(!ok && err.contains("same name"), "{err}");
    assert!(std::fs::read_to_string(&clash).unwrap().starts_with("_go:"));
    // comments are no code: neither a C function nor a routine is named by one
    let said = file("k.S", "/* do not call C_helper from here:\n   _gone: */\n#if 0\n    call C_helper\n#endif\n_go:\n    return // C_helper\n");
    let (ok, err) = run(&[&helper, &said]);
    assert!(ok, "{err}");
    // what a module includes is part of it
    file("body.inc", "_go:\n    movff C_shared, WREG\n    return\n");
    let whole = file("w.S", "#include \"body.inc\"\n");
    let user = file("w.c", "volatile char shared;\nvoid go(void);\nint main(void) { go(); return 0; }\n");
    let (ok, err) = run(&[&user, &whole]);
    assert!(ok, "{err}");
    assert!(std::fs::read_to_string(d.join("x.S")).unwrap().contains("GLOBAL C_shared"));
    // an interrupt routine cannot get there by an instruction either
    let raw = file("raw.c", "void go(void);\nvoid __interrupt() isr(void) { asm(\"call _go\"); }\nint main(void) { return 0; }\n");
    let (ok, err) = run(&[&raw, &module]);
    assert!(!ok && err.contains("cannot be reached from an interrupt routine"), "{err}");
    let through = file("via.c", "void go(void);\nvoid __interrupt() isr(void) { asm(\"call C_go\"); }\nint main(void) { go(); return 0; }\n");
    let (ok, err) = run(&[&through, &module]);
    assert!(!ok && err.contains("cannot be reached from an interrupt routine"), "{err}");
    let inc = file("defs.inc", "\n");
    let (ok, err) = run(&[&main, &inc]);
    assert!(!ok && err.contains("include file"), "{err}");
}

/// An object whose address is taken is never placed at data address 0, where its address would equal the null pointer: on
/// the K22, whose Access Bank starts at 0, the most used variable would otherwise go there.
#[test]
fn an_object_whose_address_is_taken_is_not_at_address_0() {
    let dir = scratch("addr0");
    let src = dir.join("z.c");
    std::fs::write(
        &src,
        "volatile unsigned char x, y;\nvoid f(volatile unsigned char *p) { if (p) *p = 3; }\n\
         int main(void) { for (;;) { x++; x++; x++; f(y ? &x : 0); } }\n",
    )
    .unwrap();
    let out = dir.join("z.hex");
    let (ok, err) = cpic(&[src.to_str().unwrap(), "--device", "18F46K22", "-S", "-o", out.to_str().unwrap()]);
    assert!(ok, "{err}");
    let asm = std::fs::read_to_string(out.with_extension("S")).unwrap();
    let line = asm.lines().find(|l| l.starts_with("C_x equ")).expect("C_x is placed");
    assert!(!line.starts_with("C_x equ 0x000 "), "{line}");
}

/// An address the part has no memory at is warned about (XC8 is silent), and every address it does have is not.
#[test]
fn an_address_the_part_does_not_have_is_warned_about() {
    let d = scratch("missing-address");
    let src = d.join("x.c");
    let out = d.join("x.hex");
    let out = out.to_str().unwrap();
    let build = |text: &str, device: &str| {
        std::fs::write(&src, format!("#include <xc.h>\nvolatile unsigned char w;\n{text}\n")).unwrap();
        let (ok, err) = cpic(&[src.to_str().unwrap(), "--device", device, "-o", out]);
        assert!(ok, "{err}");
        err.matches("warning[W-AT]").count()
    };
    for text in [
        "volatile char v __at(0x500); int main(void) { v = 1; return 0; }",
        "volatile char v[4] __at(0x1FE); int main(void) { v[0] = 1; return 0; }",
        "volatile __bit b __at(0x500 * 8); int main(void) { b = 1; return 0; }",
        "const char k __at(0x5000); int main(void) { w = k; return 0; }",
        "const char k[4] __at(0x1FFE); int main(void) { w = k[0]; return 0; }",
        "int main(void) { *(volatile char *)0x500 = 1; return 0; }",
        "int main(void) { ((volatile char *)0x500)[2] |= 4; return 0; }",
    ] {
        assert_eq!(build(text, "18F23K22"), 1, "{text}");
    }
    // the last RAM byte, registers, the configuration words and the device ID are all there
    let there = "volatile char v __at(0x1FF); extern const unsigned char c __at(0x300000); extern const unsigned int id __at(0x3FFFFE);\n\
                 int main(void) { v = 1; w = c; *(volatile char *)0xF81 = 1; *(volatile int *)0x0FE = 2; return (int)id; }";
    assert_eq!(build(there, "18F23K22"), 0);
    // mid-range: the common RAM is in every bank, and linear data memory starts at 0x2000
    let there = "volatile char v __at(0xF0); int main(void) { v = 1; *(volatile char *)0x2000 = 1; return 0; }";
    assert_eq!(build(there, "16F18076"), 0);
    assert_eq!(build("const char k __at(0x5000); int main(void) { w = k; return 0; }", "16F18076"), 1);
}

/// A data address converted to a generic pointer is used twice (the address, and whether it is null); when it comes from a
/// volatile object it is read once, into a temporary, and the same for a variable argument (which goes as a generic pointer).
#[test]
fn a_volatile_data_pointer_made_generic_is_read_once() {
    let d = scratch("volgeneric");
    let src = d.join("x.c");
    let out = d.join("x.hex");
    for body in [
        "const char *g = vp; r = g[0];",
        "r = f(0, vp);",
    ] {
        let text = format!(
            "#include <stdarg.h>\nchar buf[2];\nchar * volatile vp = buf;\nvolatile char r;\n\
             char f(int n, ...) {{ va_list a; const char *p; va_start(a, n); p = va_arg(a, const char *); va_end(a); return p[0]; }}\n\
             int main(void) {{ {body} return 0; }}\n"
        );
        std::fs::write(&src, &text).unwrap();
        let (ok, err) = cpic(&[src.to_str().unwrap(), "--device", "18F27Q10", "-S", "-o", out.to_str().unwrap()]);
        assert!(ok, "{err}");
        let asm = std::fs::read_to_string(out.with_extension("S")).unwrap();
        // reads of the low byte: everything naming C_vp but its definition, its initialisation (movwf) and the symbol lines
        let reads = asm
            .lines()
            .filter(|l| l.contains("C_vp") && !l.contains("C_vp+1") && !l.contains("equ") && !l.contains("GLOBAL")
                && !l.starts_with(";") && !l.contains("movwf C_vp"))
            .count();
        assert_eq!(reads, 1, "{body}\n{asm}");
    }
}

#[test]
fn version_is_printed() {
    let out = std::process::Command::new(env!("CARGO_BIN_EXE_cpic")).arg("--version").output().unwrap();
    assert!(out.status.success());
    assert_eq!(String::from_utf8_lossy(&out.stdout), format!("cpic {}\n", env!("CARGO_PKG_VERSION")));
}

/// A `printf` sent straight to `putch` goes to the program's own, not to a `static` function of that name in another file.
#[test]
fn printf_does_not_write_to_another_files_static_putch() {
    let d = scratch("two-putch");
    let (a, b, out) = (d.join("a.c"), d.join("b.c"), d.join("x.hex"));
    std::fs::write(&a, "volatile char other;\nstatic void putch(char c) { other = c; }\nvoid keep(void) { putch('x'); }\n").unwrap();
    std::fs::write(&b, "#include <xc.h>\n#include <stdio.h>\nvoid keep(void);\nvoid putch(char c) { TX1REG = c; }\nint main(void) { keep(); printf(\"A\"); return 0; }\n").unwrap();
    let (ok, err) = cpic(&[a.to_str().unwrap(), b.to_str().unwrap(), "--device", "18F27Q10", "-S", "-o", out.to_str().unwrap()]);
    assert!(ok, "{err}");
    let asm = std::fs::read_to_string(out.with_extension("S")).unwrap();
    assert!(asm.contains("movwf TX1REG"), "{asm}");
}

/// Cases of XC8's `__eeprom`, `__at` tables and `powerup` that need a mid-range part, several files or many pages of code.
#[test]
fn xc8_extensions_across_parts_and_files() {
    let d = scratch("xc8-ext");
    let build = |name: &str, device: &str, files: &[(&str, String)]| {
        let mut args: Vec<String> = files
            .iter()
            .map(|(f, text)| {
                let p = d.join(format!("{name}-{f}"));
                std::fs::write(&p, text).unwrap();
                p.display().to_string()
            })
            .collect();
        args.extend(["--device".into(), device.into(), "-S".into(), "-o".into(), d.join(format!("{name}.hex")).display().to_string()]);
        cpic(&args.iter().map(String::as_str).collect::<Vec<_>>())
    };
    let one = |name: &str, device: &str, text: &str| build(name, device, &[("a.c", text.to_string())]);
    for (name, code, text) in [
        ("undefined", "E-UNDEF", "extern __eeprom int n; volatile int r; int main(void){r = n; return 0;}"),
        ("twice", "E-REDECL", "__eeprom int c = 3; int c = 7; int main(void){return c;}"),
        ("wide", "E-UNSUPPORTED", "__eeprom long long x = 5; int main(void){return 0;}"),
    ] {
        let (ok, err) = one(name, "16F18076", &format!("#include <xc.h>\n{text}"));
        assert!(!ok && err.contains(code), "{name}: {err}");
    }
    // a program's own `eeprom_read` beside <cpic.h>
    let (ok, err) = one("own", "16F18076", "#include <cpic.h>\nunsigned char eeprom_read(unsigned char a){return a;}\nint main(void){return eeprom_read(1);}");
    assert!(ok, "{err}");
    // two files, each with a `static` table of one name
    let table = |at: &str, rest: &str| format!("static const char t[] __at({at}) = \"a\";\n{rest}");
    let (ok, err) = build("tables", "18F27Q10", &[("a.c", table("0x600", "char f(void){return t[0];}")), ("b.c", table("0x700", "char f(void); int main(void){return f() + t[0];}"))]);
    assert!(ok, "{err}");
    // `powerup` with the fetch NOP, an interrupt and more than a page of code still fits below the vector
    let sums: String = (1..=90).map(|i| format!("a = b * {i} + c / {};\n", i + 1)).collect();
    let big = format!("#include <xc.h>\n#define _XTAL_FREQ 32000000\nvolatile long a, b, c; volatile char n;\nvoid __interrupt() isr(void){{ n++; }}\nint main(void){{ __delay_us(1);\n{sums}return n; }}");
    let module = std::fs::read_to_string(root().join("tests/c16/xc8_powerup_boot.S")).unwrap();
    let (ok, err) = build("big", "16F13145", &[("a.c", big), ("boot.S", module)]);
    assert!(ok, "{err}");
}

/// The listing has each source line above its instructions; the `.S` kept beside it has no line marks.
#[test]
fn lst_lists_source_over_instructions() {
    let d = scratch("lst");
    let source = d.join("l.c");
    std::fs::write(&source, "const char t[] __at(0x800) = { 1, 2 };\nvolatile int n;\nint main(void) {\n    n = n + t[0];\n    return 0;\n}\n").unwrap();
    for device in ["18F27Q10", "16F18076"] {
        let out = d.join(format!("{device}.hex"));
        let (ok, err) = cpic(&[source.to_str().unwrap(), "--device", device, "-S", "-o", out.to_str().unwrap()]);
        assert!(ok, "{err}");
        let lst = std::fs::read_to_string(out.with_extension("lst")).unwrap();
        assert!(lst.contains("l.c:4  n = n + t[0];") && lst.contains("0000  __reset:") && lst.contains("0800      DB      0x01,0x02"), "{lst}");
        let asm = std::fs::read_to_string(out.with_extension("S")).unwrap();
        assert!(!asm.contains("#line") && asm.contains(";SYM __halt "), "{asm}");
    }
}

/// A build keeps the hex, assembly, ELF, map and listing files; the intermediates only with `--save-temps`, and those an earlier build left
/// go, as a simulator would read them over the ELF file.
#[test]
fn a_build_keeps_the_intermediates_only_on_request() {
    let d = scratch("temps");
    let source = d.join("t.c");
    std::fs::write(&source, "int main(void) { return 0; }\n").unwrap();
    let out = d.join("t.hex");
    let args = [source.to_str().unwrap(), "--device", "18F27Q10", "--builtin-assembler", "-o", out.to_str().unwrap()];
    let kept = |ext: &str| out.with_extension(ext).exists();
    let (ok, err) = cpic(&[&args[..], &["--save-temps"]].concat());
    assert!(ok && ["hex", "elf", "map", "S", "sym"].iter().all(|e| kept(e)), "{err}");
    let asm = std::fs::read_to_string(out.with_extension("S")).unwrap();
    assert!(asm.contains(";SYM __halt ") && !asm.contains("#line"), "{asm}");
    let (ok, err) = cpic(&args);
    assert!(ok && ["hex", "S", "elf", "map", "lst"].iter().all(|e| kept(e)) && !kept("sym"), "{err}");
}

/// An optimised build leaves out data nothing reads, and still does every read of what is `volatile`.
#[test]
fn data_nothing_reads_is_left_out() {
    let dir = common::scratch("unused-data");
    let source = dir.join("u.c");
    std::fs::write(
        &source,
        "#include <cpic.h>\n\
         volatile unsigned char in, out;\n\
         struct { volatile unsigned char f; unsigned char g; } vs;\n\
         const unsigned char never_read[32] = {1};\n\
         const unsigned char folded[4] = {4,3,2,1};\n\
         const unsigned char by_asm[2] = {5,6};\n\
         static unsigned char scalar, array[16], counter, ping, pong, step, sum;\n\
         unsigned char watched;\n\
         int main(void) {\n\
             unsigned char x = in * 7, local[8];\n\
             local[in & 7] = 1; scalar = vs.f; array[in & 15] = in; counter++;\n\
             ping = pong + 1; pong = ping + 1; out = folded[2] + 1; step = in; sum = step + 1; watched = sum;\n\
             asm(\"movlw low(C_by_asm)\");\n\
             for (;;) ;\n\
         }\n",
    )
    .unwrap();
    let build = |name: &str, extra: &[&str]| {
        let asm = dir.join(name);
        let out = Command::new(env!("CARGO_BIN_EXE_cpic")).arg(&source).args(["--device", "18F27Q10", "-S", "-o"]).arg(&asm).args(extra).output().unwrap();
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
        std::fs::read_to_string(&asm).unwrap()
    };
    let asm = build("u.S", &[]);
    for gone in ["C_never_read", "C_folded", "C_scalar", "C_array", "C_counter", "C_ping", "C_pong"] {
        assert!(!asm.contains(gone), "{gone}: {asm}");
    }
    assert!(asm.contains("C_by_asm:") && !asm.contains("tblrd"), "{asm}");
    // `in` is read for `x`, for both indexes and for the element stored; `vs.f` once
    let reads = |name: &str| asm.lines().filter(|l| l.contains(name) && l.trim_start().starts_with("mov")).count();
    assert!(reads("C_in") >= 4 && reads("C_vs") == 1, "{asm}");
    // a variable of external linkage may be read from outside the program
    assert!(asm.contains("C_watched") && asm.contains("C_step") && asm.contains("C_sum"), "{asm}");
    let plain = build("u0.S", &["-O0"]);
    assert!(plain.contains("C_never_read") && plain.contains("C_scalar"), "{plain}");
    // what is left of a removed store, a call or a read, keeps the variables it works with
    std::fs::write(
        &source,
        "#include <cpic.h>\n\
         volatile unsigned char in, out;\n\
         volatile unsigned char tab[8];\n\
         struct S; extern struct S e; struct S { volatile unsigned char f; }; struct S e;\n\
         static unsigned char f(unsigned char a) { out = a; return a; }\n\
         static void g(struct S s) { s.f; }\n\
         int main(void) {\n\
             unsigned char arg = in + 1, idx = in & 7;\n\
             unsigned char x = f(arg), y = tab[idx], z = e.f;\n\
             g(e);\n\
             for (;;) ;\n\
         }\n",
    )
    .unwrap();
    let kept = build("k.S", &[]);
    for name in ["C_main__arg", "C_main__idx"] {
        let stored = kept.lines().any(|l| l.contains("movwf") && l.contains(name) || l.contains("movff") && l.split(',').nth(1).is_some_and(|to| to.contains(name)));
        assert!(stored, "{name}: {kept}");
    }
    assert!(kept.contains("movff C_e,") && kept.contains("movff C_g__s,"), "{kept}");
}
