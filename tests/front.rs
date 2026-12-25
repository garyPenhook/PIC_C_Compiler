//! The front end on its own: diagnostics, the dialect facts of docs/DIALECT.md that are decided at compile time,
//! and the messages for unsupported features. No assembler or simulator needed.

use cpic::front::{FrontOptions, Output, compile_text};
use cpic::pp::Std;
use std::path::PathBuf;

fn device() -> devdesc::Device {
    let dir = std::env::var_os("CPIC_DEVICES")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("devices")
        });
    devdesc::Device::load(&dir.join("18F27Q10.toml")).expect("the 18F27Q10 device description")
}

fn build(src: &str) -> Output {
    compile_text("t.c", src, &device(), &FrontOptions::default())
}

fn build_with(src: &str, f: impl FnOnce(&mut FrontOptions)) -> Output {
    let mut o = FrontOptions::default();
    f(&mut o);
    compile_text("t.c", src, &device(), &o)
}

/// The source is accepted.
fn accepts(src: &str) {
    let o = build(src);
    assert!(o.program.is_some() && o.errors == 0, "{src}\n{}", o.report);
}

/// The source is rejected and one of the diagnostics has this code.
fn rejects(src: &str, code: &str) -> Output {
    let o = build(src);
    assert!(
        o.program.is_none() && o.codes.contains(&code),
        "expected {code} for:\n{src}\ngot {:?}\n{}",
        o.codes,
        o.report
    );
    o
}

/// The source is accepted but warns with this code.
fn warns(src: &str, code: &str) {
    let o = build(src);
    assert!(
        o.program.is_some() && o.codes.contains(&code),
        "expected warning {code} for:\n{src}\ngot {:?}\n{}",
        o.codes,
        o.report
    );
}

fn main_of(body: &str) -> String {
    format!("int main(void) {{ {body} return 0; }}")
}

#[test]
fn an_empty_main_builds() {
    accepts("int main(void) { }");
    accepts("void main(void) { }");
    accepts("int main() { return 0; }");
}

#[test]
fn main_is_required_and_has_a_fixed_shape() {
    rejects("int x;", "E-MAIN");
    rejects("long main(void) { return 0; }", "E-TYPE");
    rejects("int main(int argc) { return 0; }", "E-TYPE");
}

#[test]
fn undeclared_names_are_reported_with_a_suggestion() {
    let o = rejects(&main_of("int counter = 0; return countr;"), "E-DECL");
    assert!(o.report.contains("did you mean 'counter'"), "{}", o.report);
    rejects(&main_of("undeclared_function(1);"), "E-DECL");
}

#[test]
fn calls_are_checked() {
    rejects(
        "int f(int a, int b) { return a; } int main(void) { return f(1); }",
        "E-ARGS",
    );
    rejects(
        "void f(void) {} int main(void) { int x = f(); return x; }",
        "E-TYPE",
    );
    rejects("int g; int main(void) { g(); return 0; }", "E-TYPE");
    rejects("int f(int a); int main(void) { return f(1); }", "E-UNDEF");
    accepts("int f(int a); int main(void) { return 0; }");
}

#[test]
fn declarations_are_checked() {
    rejects(
        "int f(void) { return 0; } int f(void) { return 1; } int main(void) { return 0; }",
        "E-REDECL",
    );
    rejects(
        "int f(void); long f(void); int main(void) { return 0; }",
        "E-REDECL",
    );
    rejects("int x; long x; int main(void) { return 0; }", "E-REDECL");
    rejects(&main_of("int a; int a;"), "E-REDECL");
    accepts("int x; int x; int main(void) { return x; }");
    accepts("extern int x; int x = 3; int main(void) { return x; }");
    rejects(
        "int f(void); int f; int main(void) { return 0; }",
        "E-REDECL",
    );
    rejects(
        "int v; int v(void); int main(void) { return 0; }",
        "E-REDECL",
    );
    rejects(
        "typedef int t; int t; int main(void) { return 0; }",
        "E-REDECL",
    );
    rejects("void v; int main(void) { return 0; }", "E-TYPE");
    rejects("int a[0]; int main(void) { return 0; }", "E-TYPE");
    rejects("static int a[]; int main(void) { return 0; }", "E-TYPE");
    accepts("int a[]; int main(void) { return 0; }");
}

#[test]
fn array_indices_are_checked() {
    rejects("int a[4]; int main(void) { return a[-1]; }", "E-INDEX");
    rejects("int a[4]; int main(void) { return a[40000]; }", "E-INDEX");
    warns("int a[4]; int main(void) { return a[4]; }", "W-BOUNDS");
    accepts("int a[4]; int main(void) { return a[3] + 2[a]; }");
}

#[test]
fn a_bad_cast_is_reported_once() {
    let o = rejects(
        "int main(void) { struct s { int x; } v = {0}; (int)v; return 0; }",
        "E-TYPE",
    );
    assert_eq!(
        o.codes.iter().filter(|c| **c == "E-TYPE").count(),
        1,
        "{}",
        o.report
    );
    accepts("int main(void) { int x = 1; (void)x; (void)(x + 1); return 0; }");
}

#[test]
fn lvalues_and_const() {
    rejects(
        "const int c = 1; int main(void) { c = 2; return 0; }",
        "E-LVALUE",
    );
    rejects(&main_of("3 = 4;"), "E-LVALUE");
    rejects(&main_of("int a[2]; int b[2]; a = b;"), "E-LVALUE");
    rejects(
        "const unsigned char t[2] = {1, 2}; int main(void) { t[0] = 5; return 0; }",
        "E-LVALUE",
    );
    rejects(&main_of("int x; (x + 1)++;"), "E-LVALUE");
}

#[test]
fn statements_are_checked() {
    rejects(&main_of("break;"), "E-STMT");
    rejects(&main_of("continue;"), "E-STMT");
    rejects(&main_of("goto nowhere;"), "E-LABEL");
    rejects(&main_of("a: ; a: ;"), "E-LABEL");
    rejects(&main_of("switch (1) { case 1: ; case 1: ; }"), "E-CASE");
    rejects(&main_of("switch (1) { default: ; default: ; }"), "E-CASE");
    rejects(&main_of("int x = 1; switch (x) { case x: ; }"), "E-CONST");
    rejects(&main_of("case 1: ;"), "E-STMT");
    rejects(
        "void f(void) { return 1; } int main(void) { return 0; }",
        "E-TYPE",
    );
    accepts(
        "int main(void) { int i; for (i = 0; i < 3; i++) { switch (i) { case 0: continue; case 1: break; } } return 0; }",
    );
}

#[test]
fn constant_expressions() {
    rejects(
        "int n = 3; int a[n]; int main(void) { return 0; }",
        "E-CONST",
    );
    rejects(
        "int f(void); static int x = 1 + 2 * 3 + f(); int main(void) { return 0; }",
        "E-CONST",
    );
    rejects(
        "int y = 4; int x = y; int main(void) { return 0; }",
        "E-CONST",
    );
    rejects(
        "_Static_assert(1 == 2, \"no\"); int main(void) { return 0; }",
        "E-STATIC-ASSERT",
    );
    accepts(
        "_Static_assert(2 + 2 == 4, \"yes\"); int a[2 * 3]; int main(void) { return sizeof a; }",
    );
    rejects(
        "_Static_assert(sizeof(int) == 4, \"int must be 32 bits\"); int main(void) { return 0; }",
        "E-STATIC-ASSERT",
    );
}

#[test]
fn unsupported_features_are_named() {
    for (src, ms) in [
        ("_Alignas(4) int x; int main(void) { return 0; }", "_Alignas(4)"),
        (
            "int f(int a, ...); int (*p)(int, ...) = f; int main(void) { return p(1, 2); } int f(int a, ...) { return a; }",
            "variadic function",
        ),
    ] {
        let o = build(src);
        assert!(
            o.program.is_none() && o.codes.contains(&"E-UNSUPPORTED"),
            "{src}\n{}",
            o.report
        );
        assert!(
            o.report.contains(ms),
            "{src} should mention {ms}:\n{}",
            o.report
        );
    }
}

#[test]
fn floating_point_is_accepted_and_misuse_is_reported() {
    for src in [
        "float f; int main(void) { return 0; }",
        "double d = 1.5; int main(void) { return (int)d; }",
        "long double q; int main(void) { return 0; }",
        "int main(void) { return 1.5; }",
        "int main(void) { int x = 1; float f = (float)x; return f > 0.5f; }",
        "float f = 2 * 3.0f; int main(void) { return 0; }",
    ] {
        accepts(src);
    }
    rejects("float f; int main(void) { return (int)f % 2 + (int)(f % 2); }", "E-TYPE");
    rejects("float f; int main(void) { return f << 1; }", "E-TYPE");
    rejects("float f; int main(void) { return ~f; }", "E-TYPE");
    rejects("float f; int *p; int main(void) { p = f; return 0; }", "E-TYPE");
    rejects("float f; int main(void) { int a[2]; return a[f]; }", "E-TYPE");
    rejects("int main(void) { int a[1.5]; return 0; }", "E-CONST");
    for fmt in ["%a", "%n", "%.2d", "%.*d"] {
        rejects(
            &format!("#include <stdio.h>\nfloat f; int main(void) {{ printf(\"{fmt}\", f); return 0; }}"),
            "E-UNSUPPORTED",
        );
    }
    accepts("#include <stdio.h>\nvoid putch(char c) { (void)c; }\nfloat f; int main(void) { printf(\"%f %.3f %8.0f\", f, f, 2.5); return 0; }");
    rejects("#include <stdio.h>\nint main(void) { printf(\"%f\", 1); return 0; }", "E-PRINTF");
    accepts("#include <stdio.h>\nvoid putch(char c) { (void)c; }\nfloat f; int n; int main(void) { printf(\"%*d %-*.*e %.*G %p %*s\", n, n, n, n, f, n, f, (void *)&n, n, \"a\"); return 0; }");
    for body in ["printf(\"%*d\", 1);", "printf(\"%e\", 1);", "printf(\"%p\", 1);", "printf(\"%p\", main);", "printf(\"%*%\", 1);", "printf(\"%.10g\", 1.0f);", "printf(\"%99999999999d\", 1);"] {
        rejects(&format!("#include <stdio.h>\nint main(void) {{ {body} return 0; }}"), "E-PRINTF");
    }
    rejects("#include <stdio.h>\nfloat f; int main(void) { printf(\"%.10f\", f); return 0; }", "E-PRINTF");
}

#[test]
fn structure_values_are_not_lvalues_and_void_casts_are_silent() {
    let s = "struct S { int a; } x, y; int c; ";
    for body in ["(c ? x : y) = x;", "(x = y) = x;", "(c, x) = y;", "(c ? x : y).a = 1;", "(c, x).a = 1;", "struct S *p = &(c ? x : y);", "struct S *p = &(x = y);", "struct S *p = &(c, x);"] {
        rejects(&format!("{s}int main(void) {{ {body} return 0; }}"), "E-LVALUE");
    }
    // `(void)x` says the value is meant to be unused; a structure may be named that way too
    let out = build("#include <stdlib.h>\nstruct S { int a; } s; int c(void); int c(void) { return 0; } void f(int x) { (void)x; (void)(c(), x); (void)s; }\nint main(void) { f(1); exit(0); }");
    assert!(out.program.is_some() && !out.codes.contains(&"W-UNUSED"), "{}", out.report);
    warns(&main_of("int x = 1; x + 1;"), "W-UNUSED");
}

#[test]
fn the_64_bit_library_is_found_however_the_type_arises() {
    accepts("long int long a; int main(void) { a = a * a; return 0; }");
    accepts("long unsigned long a; int main(void) { a = a * a; return 0; }");
    accepts("volatile long x; int main(void) { return x * 10000000000 > 0; }");
    accepts("volatile long x; int main(void) { return x * 3000000000 > 0; }");
    accepts("volatile long x; int main(void) { return x * 0x100000000 > 0; }");
}

#[test]
fn long_long_is_accepted() {
    accepts("long long x; int main(void) { return 0; }");
    accepts("unsigned long long x = 0xFFFFFFFFFFFFFFFFULL; int main(void) { return (int)(x >> 60); }");
    accepts("int main(void) { return 3000000000000LL > 0; }");
    accepts("#include <stdint.h>\nint64_t a; uint64_t b = UINT64_MAX; int main(void) { a = INT64_MIN; return (int)(a + b); }");
    // the 64-bit types are not integers for the places that need a number of a known width
    accepts("long long x; int main(void) { int a[2]; int *p = a; p += x; return a[x] + *(p - x); }");
    accepts("long long x; int main(void) { switch (x) { case 1: return 1; case 0x100000001LL: return 2; } return 0; }");
    rejects("long long x; int main(void) { switch (x) { case 1: case 1LL: return 1; } return 0; }", "E-CASE");
    rejects("long long x; int main(void) { int *p = (int *)x; return 0; }", "E-TYPE");
    rejects("long long x; int main(void) { return x[0]; }", "E-TYPE");
    rejects("long long x; struct S { long long b : 3; }; int main(void) { return 0; }", "E-TYPE");
    rejects("int main(void) { return 18446744073709551616; }", "E-SYNTAX");
}

#[test]
fn warnings() {
    warns(
        "unsigned char c = 300; int main(void) { return c; }",
        "W-OVERFLOW",
    );
    warns(&main_of("volatile unsigned char c; c = 256;"), "W-OVERFLOW");
    warns(&main_of("volatile int x; x = x << 20;"), "W-SHIFT");
    warns(&main_of("volatile int x; x = x >> -1;"), "W-SHIFT");
    warns(&main_of("volatile int x; x = 5 / 0;"), "W-DIV0");
    warns("int a[3]; int main(void) { return a[3]; }", "W-BOUNDS");
    warns(
        "int f(void) { return; } int main(void) { return f(); }",
        "W-RETURN",
    );
    warns(&main_of("int x = 1; x + 1;"), "W-UNUSED");
    warns(
        "int main(void) { return 0; }\n#warning careful\n",
        "W-PP-WARNING",
    );
    // casts and exact fits are silent
    let o = build(
        "unsigned char c = (unsigned char)300; signed char d = -128; int main(void) { return c + d; }",
    );
    assert!(o.codes.is_empty(), "{:?}", o.codes);
}

#[test]
fn literal_types() {
    // C99 6.4.4.1 with a 16-bit int
    accepts(concat!(
        "_Static_assert(sizeof(1) == 2 && sizeof(32767) == 2, \"int\");",
        "_Static_assert(sizeof(32768) == 4, \"decimal that does not fit int is long\");",
        "_Static_assert(sizeof(0x8000) == 2 && sizeof(0xFFFF) == 2, \"hex that fits unsigned int\");",
        "_Static_assert(sizeof(0x10000) == 4, \"hex long\");",
        "_Static_assert(sizeof(1L) == 4 && sizeof(1UL) == 4 && sizeof(1u) == 2, \"suffixes\");",
        "_Static_assert(0x8000 > 0, \"0x8000 is unsigned\");",
        "_Static_assert(-32768 < 0, \"-32768 is a long\");",
        "_Static_assert(sizeof(-32768) == 4, \"negation of a long\");",
        "_Static_assert(sizeof('a') == 2 && 'a' == 97, \"character constants are int\");",
        "int main(void) { return 0; }"
    ));
}

#[test]
fn integer_rules() {
    accepts(concat!(
        "_Static_assert(sizeof((unsigned char)1 + (unsigned char)1) == 2, \"promotion\");",
        "_Static_assert(-1 < 1u == 0, \"usual conversions make -1 unsigned\");",
        "_Static_assert((0u - 1) == 65535u, \"unsigned int wraps at 16 bits\");",
        "_Static_assert((-1 >> 1) == -1, \"arithmetic shift\");",
        "_Static_assert(sizeof(1 == 1) == 2, \"comparisons are int\");",
        "_Static_assert(sizeof(char) == 1 && sizeof(short) == 2 && sizeof(int) == 2 && sizeof(long) == 4, \"sizes\");",
        "_Static_assert(-7 / 2 == -3 && -7 % 3 == -1, \"division truncates toward zero\");",
        "_Static_assert((unsigned char)(200 + 100) == 44, \"conversion wraps\");",
        "_Static_assert((1 << 3) == 8 && (1L << 20) == 1048576L, \"shifts\");",
        "int main(void) { return 0; }"
    ));
}

#[test]
fn plain_char_signedness_follows_the_option() {
    let src = "_Static_assert((char)-1 > 0, \"unsigned\"); int main(void) { return 0; }";
    assert!(build(src).program.is_some());
    let o = build_with(src, |o| o.unsigned_char = false);
    assert!(o.program.is_none() && o.codes.contains(&"E-STATIC-ASSERT"));
    let o = build_with(
        "_Static_assert((char)-1 < 0, \"signed\"); int main(void) { return 0; }",
        |o| o.unsigned_char = false,
    );
    assert!(o.program.is_some(), "{}", o.report);
}

#[test]
fn std_macros() {
    let c11 = "_Static_assert(__STDC_VERSION__ == 201112L && __STDC_HOSTED__ == 0 && __STDC__ == 1, \"c11\"); int main(void) { return 0; }";
    assert!(build(c11).program.is_some());
    let c99 = "_Static_assert(__STDC_VERSION__ == 199901L, \"c99\"); int main(void) { return 0; }";
    assert!(build_with(c99, |o| o.std = Std::C99).program.is_some());
    assert!(build_with(c99, |o| o.std = Std::C11).program.is_none());
}

#[test]
fn c23_keywords() {
    let c23 = |src: &str| build_with(src, |o| o.std = Std::C23);
    let ok = |src: &str| {
        let o = c23(src);
        assert!(o.program.is_some(), "{src}\n{}", o.report);
    };
    ok("static_assert(__STDC_VERSION__ == 202311L, \"c23\"); int main(void) { return 0; }");
    ok("bool b = true; static_assert(sizeof true == 1 && true + false == 1, \"bool\"); static_assert(_Generic(true, bool: 1, default: 0), \"type\"); int main(void) { return b; }");
    ok("alignas(1) char c; static_assert(alignof(int) == 1, \"align\"); int main(void) { int a[true + 1]; a[true] = c; return a[1]; }");
    ok("#if !true || false\n#error\n#endif\n#ifdef bool\n#error\n#endif\nint main(void) { return 0; }");
    // the headers that gave these as macros give them no longer
    ok("#include <stdbool.h>\n#include <stdalign.h>\n#include <assert.h>\n#if defined(bool) || defined(true) || defined(alignof) || defined(static_assert)\n#error\n#endif\nstatic_assert(__bool_true_false_are_defined, \"b\"); int main(void) { bool b = false; assert(!b); return 0; }\nvoid putch(char c) { (void)c; }");
    // every built-in header reads
    for h in ["ctype", "errno", "float", "inttypes", "iso646", "limits", "locale", "math", "stddef", "stdint", "stdio", "stdlib", "stdnoreturn", "string", "tgmath", "uchar", "xc"] {
        ok(&format!("#include <{h}.h>\nint main(void) {{ return 0; }}"));
    }
    // a keyword is no name
    for name in ["bool", "true", "false", "nullptr", "typeof", "typeof_unqual", "constexpr", "alignof", "static_assert"] {
        let src = format!("int main(void) {{ int {name} = 0; return 0; }}");
        assert!(c23(&src).program.is_none(), "{src}");
        // and under C11 it is one
        accepts(&src);
    }
}

#[test]
fn preprocessor_diagnostics_reach_the_user() {
    rejects("#error stop\nint main(void) { return 0; }", "E-PP-ERROR");
    rejects(
        "#include <no_such_header.h>\nint main(void) { return 0; }",
        "E-PP-INCLUDE",
    );
    rejects("#if 1\nint main(void) { return 0; }", "E-PP");
    // a syntax error stops before the checker runs
    rejects("int main(void) { int x = ; }", "E-SYNTAX");
}

#[test]
fn device_registers_are_known_until_xc_h_compiles() {
    accepts("int main(void) { TRISB = 0; LATB = 0x55; return PORTB; }");
    rejects("int main(void) { return NOT_A_REGISTER; }", "E-DECL");
    let o = build_with("int main(void) { TRISB = 0; return 0; }", |o| {
        o.sfr_fallback = false
    });
    assert!(o.program.is_none());
}

#[test]
fn cpic_h_declares_the_registers_of_every_part() {
    // names the part's description gives, with no device pack and no look-up of registers by name
    let src = "#include <cpic.h>\nint main(void) { WREG = PORTA; PORTAbits.RA0 = 1; return PORTAbits.RA0; }";
    for (part, _) in cpic::devices::DEVICES.iter().filter(|(n, _)| n.starts_with("18")) {
        let dev = cpic::devices::load(part, None).unwrap();
        let o = compile_text("t.c", src, &dev, &FrontOptions { sfr_fallback: false, ..Default::default() });
        assert!(o.program.is_some() && o.errors == 0, "{part}\n{}", o.report);
    }
}

#[test]
fn cpic_h_and_xc_h() {
    accepts("#include <cpic.h>\n#ifdef __XC8\n#error not for <cpic.h>\n#endif\nint main(void) { NOP(); INTCONbits.GIEH = 1; GIEL = 0; return TMR1; }");
    accepts("#include <xc.h>\n#ifndef __XC8\n#error missing\n#endif\n#include <cpic.h>\nint main(void) { NOP(); return LATBbits.LATB0 + _LATB_LATB0_MASK; }");
    accepts("#include <cpic.h>\nint main(void) { return BANKMASK(0xF83) + (IDLOC1_ADDRESS > 0); }");
    rejects("#include <cpic.h>\nint main(void) { LATBbits.NOT_A_BIT = 1; return 0; }", "E-TYPE");
}

#[test]
fn a_defined_name_hides_a_register() {
    accepts("int LATB; int main(void) { LATB = 3; return LATB; }");
}

#[test]
fn diagnostics_show_the_source_line() {
    let o = rejects("int main(void) {\n    return missing;\n}\n", "E-DECL");
    assert!(o.report.contains("t.c:2:12: error[E-DECL]"), "{}", o.report);
    assert!(o.report.contains("return missing;"), "{}", o.report);
}

#[test]
fn macros_work_through_the_whole_pipeline() {
    accepts(
        "#define SQUARE(x) ((x) * (x))\n#define N SQUARE(3)\nint a[N]; _Static_assert(sizeof a == 18, \"9 ints\"); int main(void) { return 0; }",
    );
}

#[test]
fn a_function_called_but_never_defined_is_an_error_a_declared_unused_one_is_not() {
    rejects("void f(void); int main(void) { f(); return 0; }", "E-UNDEF");
    accepts("void f(void); int main(void) { return 0; }");
    accepts("int f(void); int main(void) { return sizeof(f()); }");
}

#[test]
fn a_stray_quote_in_skipped_text_or_an_error_message_is_not_a_lexical_error() {
    accepts("#if 0\ndon't compile this\n#endif\nint main(void) { return 0; }");
    let o = rejects(
        "#error Don't do this\nint main(void) { return 0; }",
        "E-PP-ERROR",
    );
    assert!(!o.codes.contains(&"E-LEX"), "{:?}", o.codes);
    // in text that is compiled it is an error
    rejects("char c = 'x;\nint main(void) { return 0; }", "E-LEX");
    rejects("int main(void) { char *s = \"abc; return 0; }", "E-LEX");
}

#[test]
fn a_long_else_if_ladder_is_not_nesting() {
    let mut src = String::from("volatile int r; int main(void) { int x = r; if (x == 0) r = 1;");
    for k in 1..400 {
        src.push_str(&format!(" else if (x == {k}) r = {};", k + 1));
    }
    src.push_str(" else r = 0; return 0; }");
    accepts(&src);
}

#[test]
fn empty_parentheses_declare_no_prototype() {
    accepts("void f(); void f(int a) { } int main(void) { f(3); return 0; }");
    accepts("void f(); int main(void) { f(); return 0; } void f(void) { }");
    accepts("int f(); int f(int a); int main(void) { return f(1); } int f(int a) { return a; }");
    rejects(
        "void f(); int main(void) { f(3); return 0; } void f(int a) { }",
        "E-ARGS",
    );
    rejects(
        "int f(int); long f(); int main(void) { return 0; }",
        "E-REDECL",
    );
    // a definition with () takes no parameters
    accepts("int f() { return 1; } int main(void) { return f(); }");
    rejects(
        "int f() { return 1; } int main(void) { return f(2); }",
        "E-ARGS",
    );
}

#[test]
fn parameter_qualifiers_are_kept() {
    rejects(
        "void f(const unsigned char p) { p = 3; } int main(void) { f(1); return 0; }",
        "E-LVALUE",
    );
    accepts(
        "volatile unsigned char r; void f(unsigned char p) { p = 3; r = p; } int main(void) { f(1); return 0; }",
    );
}

#[test]
fn automatic_objects_take_run_time_initialisers() {
    accepts(
        "volatile int r; int main(void) { int a = r; const int n = a + 1; int v[3] = { a, n, a + n }; return v[2]; }",
    );
    accepts(
        "volatile int r; int main(void) { int a = r; int m[2][2] = { { a, 1 }, { 2, a } }; return m[1][1]; }",
    );
    // a static or file-scope object still needs constants
    rejects(
        "volatile int r; int main(void) { int a = r; static int v[2] = { 1, 2 }; static int w[2] = { 1, 2 + a }; return v[0] + w[0]; }",
        "E-CONST",
    );
    rejects(
        "volatile int r; int v[2] = { 1, r }; int main(void) { return 0; }",
        "E-CONST",
    );
    // a const automatic array of constants is still a table in program memory
    accepts("int main(void) { const unsigned char t[3] = { 1, 2, 3 }; return t[1]; }");
}

#[test]
fn redeclared_objects_are_one_object() {
    accepts(
        "extern int x; int get(void) { return x; } int x = 5; int main(void) { return get(); }",
    );
    accepts("extern int a[]; int a[3] = { 1, 2, 3 }; int main(void) { return a[1]; }");
    rejects(
        "int x = 1; int x = 2; int main(void) { return x; }",
        "E-REDECL",
    );
    rejects(
        "int x = 1; extern int x; int x = 3; int main(void) { return x; }",
        "E-REDECL",
    );
}

#[test]
fn the_left_side_of_a_logical_statement_keeps_its_effect() {
    // `f() && 0;` and `f() || x;` still call f
    let o = build(
        "int h; int f(void) { h = 1; return 1; } int main(void) { f() && 0; f() || h; return 0; }",
    );
    let p = o.program.expect("builds");
    let calls = p
        .funcs
        .iter()
        .chain(std::iter::once(&p.main))
        .flat_map(|f| f.body.iter())
        .filter(|s| matches!(&s.st, backend::ir::St::Call(..)))
        .count();
    let in_ex = format!("{:?}", p.funcs.iter().map(|f| &f.body).collect::<Vec<_>>())
        .matches("Call(")
        .count();
    assert!(
        calls + in_ex >= 2,
        "both calls must survive: {calls} + {in_ex}"
    );
}

#[test]
fn deep_expressions_are_refused_not_crashed() {
    let chain = |n: usize| {
        format!(
            "volatile int r; int main(void) {{ int c = r; r = c{}; return 0; }}",
            " + c".repeat(n)
        )
    };
    accepts(&chain(1500));
    let o = rejects(&chain(5000), "E-DEPTH");
    assert!(o.report.contains("nested more than"), "{}", o.report);
    let parens = format!(
        "int main(void) {{ return {}1{}; }}",
        "(".repeat(150),
        ")".repeat(150)
    );
    accepts(&parens);
    rejects(
        &format!(
            "int main(void) {{ return {}1{}; }}",
            "(".repeat(500),
            ")".repeat(500)
        ),
        "E-SYNTAX",
    );
}

// ---- data pointers (ADR 0003, M3) ---------------------------------------------------------------

#[test]
fn data_pointers_are_accepted() {
    accepts("int x; int *p = &x; int main(void) { *p = 1; return *p; }");
    accepts(
        &main_of("int a[4]; int *p = a; p[1] = 2; p++; *p = 3; return;").replace("return;", ""),
    );
    accepts("void f(int a[], int n) { a[n] = 0; } int main(void) { int t[3]; f(t, 1); return 0; }");
    accepts(
        "int main(void) { unsigned char c; unsigned char *p = &c; unsigned char **pp = &p; **pp = 1; return 0; }",
    );
    accepts("int main(void) { int a[3]; int *p = &a[2]; int *q = a; return (int)(p - q); }");
    accepts("int main(void) { int *p = 0; return p == 0 && !p; }");
    accepts("int main(void) { void *v = 0; int x; v = &x; return v != 0; }");
}

#[test]
fn pointer_conversions_follow_adr_0003() {
    // different pointee types do not convert implicitly, a cast does
    rejects(
        "int main(void) { int x; long *p = &x; return 0; }",
        "E-TYPE",
    );
    accepts("int main(void) { int x; long *p = (long *)&x; return 0; }");
    // void * converts both ways without a cast
    accepts("int main(void) { int x; void *v = &x; int *p = v; return *p; }");
    // an integer other than 0 converts only with a warning (XC8 5.3.6.5); a cast is silent
    warns("int main(void) { int *p = 5; return 0; }", "W-PTR-INT");
    accepts("int main(void) { int *p = (int *)5; return 0; }");
    // signedness differences warn
    warns(
        "int main(void) { unsigned char c; signed char *p = &c; return 0; }",
        "W-PTR-SIGN",
    );
    // discarding const warns
    warns(
        "int main(void) { const int x = 1; int *p = (const int *)&x; return 0; }",
        "W-PTR-QUAL",
    );
}

#[test]
fn pointer_misuse_is_diagnosed() {
    rejects("int main(void) { int x; return *x; }", "E-TYPE");
    rejects("int main(void) { void *v = 0; return *v; }", "E-TYPE");
    rejects(
        "int main(void) { int *p = 0; int *q = 0; return p + q == 0; }",
        "E-TYPE",
    );
    rejects("int main(void) { int *p = 0; return p * 2; }", "E-TYPE");
    rejects(
        "int main(void) { int *p = 0; long *q = 0; return p - q; }",
        "E-TYPE",
    );
    rejects("int main(void) { int x; return &x[0]; }", "E-TYPE");
    rejects("int main(void) { return *&1; }", "E-LVALUE");
    // the address of a register and of a table in program memory arrive later
    // program memory is out of reach of a data pointer; a `const T *` reaches both
    accepts("const int t[2] = { 1, 2 }; int main(void) { const int *p = t; return *p; }");
    rejects(
        "const int t[2] = { 1, 2 }; int main(void) { int *p = (int *)t; return *p; }",
        "E-TYPE",
    );
    // a string literal is `char[]` in C: given to a `char *` it gets a copy in RAM, with no diagnostic
    for body in [
        "int main(void) { char *s = \"abc\"; return *s; }",
        "char *s = \"abc\"; int main(void) { return *s; }",
        "volatile int x; int main(void) { char *s = 1 + (x ? \"abc\" : \"de\"); return *s; }",
        "volatile int x; char b[2]; int main(void) { char *s = x ? b : x ? \"de\" : 0; return *s; }",
    ] {
        let o = build(body);
        assert!(o.program.is_some() && o.errors == 0 && !o.codes.contains(&"W-PTR-QUAL"), "{}", o.report);
    }
    // not so once it is held as a pointer to const, or chosen along with another address in program memory
    warns("int main(void) { const char *c = \"abc\"; char *s = c; return *s; }", "W-PTR-QUAL");
    // `__func__` is a `const char` array, also next to a literal of the same text
    warns("int main(void) { char *s = \"main\"; char *t = __func__; return *s + *t; }", "W-PTR-QUAL");
    warns("volatile int x; int main(void) { char *s = x ? __func__ : \"c\"; return *s; }", "W-PTR-QUAL");
    accepts("int main(void) { _Static_assert(_Generic(__func__, const char *: 1, default: 0), \"\"); return 0; }");
    rejects("int main(void) { char s[] = __func__; return s[0]; }", "E-INIT");
    rejects("int main(void) { char s[8] = {__func__}; return s[0]; }", "E-INIT");
    rejects("struct S { char n[8]; int k; }; int main(void) { struct S s = { __func__, 3 }; return s.k; }", "E-INIT");
    rejects("struct S { char n[8]; int k; }; int main(void) { static struct S s = { __func__, 3 }; return s.k; }", "E-INIT");
    rejects("int main(void) { char s[2][8] = { __func__ }; return s[0][0]; }", "E-INIT");
    accepts("struct S { const char *n; int k; }; int main(void) { struct S s = { __func__, 3 }; return s.k + *s.n; }");
    warns("static const char t[] = \"ab\"; volatile int x; int main(void) { char *s = x ? t : \"c\"; return *s; }", "W-PTR-QUAL");
}

#[test]
fn a_const_pointer_and_a_pointer_to_const_differ() {
    accepts("int main(void) { int a, b; int *const p = &a; *p = 1; return 0; }");
    rejects(
        "int main(void) { int a, b; int *const p = &a; p = &b; return 0; }",
        "E-LVALUE",
    );
    accepts("int main(void) { int a, b; const int *p = &a; p = &b; return 0; }");
    // nothing may be stored through a pointer to const
    rejects(
        "int main(void) { int a; const int *p = &a; *p = 1; return 0; }",
        "E-LVALUE",
    );
    rejects(
        "int main(void) { int a[2]; const int *p = a; p[1] = 1; return 0; }",
        "E-LVALUE",
    );
}

#[test]
fn an_address_taken_object_is_volatile_for_the_optimiser() {
    let o = build("int g; int h; int main(void) { int *p = &g; *p = 1; h = 2; return 0; }");
    let prog = o.program.expect("accepted");
    let vol = |name: &str| {
        prog.vars
            .iter()
            .find(|v| v.name == name)
            .unwrap_or_else(|| panic!("no variable {name}"))
            .volatile
    };
    assert!(vol("g"), "g has its address taken");
    assert!(!vol("h"), "h does not");
}

#[test]
fn qualifiers_follow_the_right_object() {
    // an array decays to a pointer to its (qualified) elements
    warns(
        "int main(void) { volatile unsigned char r[4]; unsigned char *p = r; return 0; }",
        "W-PTR-QUAL",
    );
    warns(
        "int main(void) { char b[2]; const char c[2]; char *p = c; return b[0] + *p; }",
        "W-PTR-QUAL",
    );
    // `const char s[]` as a parameter is a modifiable pointer to const char
    accepts(
        "int f(const char s[]) { int n = 0; while (*s) { s++; n++; } return n; } int main(void) { char b[2]; return f(b); }",
    );
    rejects(
        "void f(const char s[]) { s[0] = 1; } int main(void) { return 0; }",
        "E-LVALUE",
    );
    // an array of pointers to const: the elements can be assigned
    accepts(
        "int main(void) { const int a = 1; const int *names[2]; names[0] = &a; names[1] = names[0]; return *names[1]; }",
    );
}

#[test]
fn a_static_pointer_needs_an_address_constant() {
    accepts(
        "int x[4]; static int *p = x; static int *q = &x[2]; static int *r = x + 1; int main(void) { return *p + *q + *r; }",
    );
    rejects(
        "int x; int *a = &x; static int *b = a; int main(void) { return 0; }",
        "E-INIT",
    );
    // an automatic object has no fixed address
    rejects(
        "int main(void) { int local; static int *q = &local; return q != 0; }",
        "E-INIT",
    );
    accepts("int main(void) { static int s; static int *q = &s; return q != 0; }");
    rejects(
        "int x; int *a = &x; int **pp = &a; int *b = *pp; int main(void) { return 0; }",
        "E-INIT",
    );
}

#[test]
fn structures_and_unions() {
    accepts("struct p { int x, y; }; struct p a; int main(void) { a.x = 1; return a.y; }");
    accepts(
        "struct n { struct n *next; int v; }; int main(void) { struct n a, b; a.next = &b; b.v = 2; return a.next->v; }",
    );
    accepts("typedef struct { int a; } T; T t; int main(void) { t.a = 1; return t.a; }");
    accepts("union u { char c; long l; }; union u v; int main(void) { v.l = 1; return v.c; }");
    accepts(
        "struct s { int a; union { char b; int c; }; }; struct s v; int main(void) { v.c = 1; return v.b; }",
    );
    accepts(
        "struct s { int a; }; struct s x, y; int main(void) { x = y; return sizeof(struct s) + sizeof x; }",
    );
    accepts("struct s; struct s *p; struct s { int a; }; int main(void) { return p->a; }");
    accepts("struct a { int x; }; int main(void) { struct a { char y; } v; v.y = 1; return v.y; }");
    accepts(
        "struct s { int a; }; unsigned char buf[4]; int main(void) { struct s *p = (struct s *)buf; p->a = 1; return sizeof(struct s *) + ((struct s *)buf)->a; }",
    );
    rejects(
        "struct s { int a; }; int main(void) { struct s v; return v.b; }",
        "E-TYPE",
    );
    rejects(
        "struct s { int a; int a; }; int main(void) { return 0; }",
        "E-DECL",
    );
    rejects(
        "struct s { int a; }; struct s { int b; }; int main(void) { return 0; }",
        "E-DECL",
    );
    rejects(
        "struct s { struct s x; }; int main(void) { return 0; }",
        "E-TYPE",
    );
    rejects(
        "struct s; int main(void) { struct s v; return 0; }",
        "E-TYPE",
    );
    rejects(
        "struct s { int a; }; int main(void) { struct s *p = 0; return p.a; }",
        "E-TYPE",
    );
    rejects(
        "struct s { int a; }; int main(void) { struct s v; return v->a; }",
        "E-TYPE",
    );
    rejects(
        "struct s { int a; }; union s { int b; }; int main(void) { return 0; }",
        "E-TYPE",
    );
    rejects(
        "struct s { int a; }; struct t { int a; }; struct s x; struct t y; int main(void) { x = y; return 0; }",
        "E-TYPE",
    );
    rejects(
        "struct s { int a; }; const struct s c; int main(void) { c.a = 1; return 0; }",
        "E-LVALUE",
    );
    rejects(
        "struct s { void f(void); }; int main(void) { return 0; }",
        "E-TYPE",
    );
    rejects(
        "struct s { int a; }; int main(void) { struct s v; return v + 1; }",
        "E-TYPE",
    );
}

#[test]
fn what_structures_cannot_do_yet_is_named() {
    let src = "struct s { char a[200]; }; int f(struct s v) { return v.a[0]; } int main(void) { struct s x; return f(x); }";
    let o = build(src);
    assert!(
        o.program.is_none() && o.codes.contains(&"E-UNSUPPORTED"),
        "{}",
        o.report
    );
    assert!(o.report.contains("larger than 128 bytes"), "{}", o.report);
}

#[test]
fn bit_fields() {
    accepts(
        "struct s { unsigned a : 3; unsigned : 2; unsigned b : 3; unsigned : 0; unsigned c : 8; _Bool d : 1; }; int main(void) { struct s v; v.a = 1; v.b = v.a + 1; v.c++; return v.b; }",
    );
    accepts(
        "struct s { unsigned a : 5; unsigned b : 5; }; struct s v; int main(void) { return sizeof(v) == 2 ? v.b : v.a; }",
    );
    accepts("struct s { int a : 3; }; int main(void) { struct s v; v.a = 1; return v.a; }");
    accepts(
        "union u { unsigned char b; struct { unsigned lo : 4; unsigned hi : 4; }; } v; int main(void) { v.hi = 3; return v.b; }",
    );
    accepts("enum { N = 4 }; struct s { unsigned a : N; }; int main(void) { return 0; }");
    // a field is as wide as its type at most (ADR 0012)
    accepts("struct s { unsigned a : 16; long b : 32; unsigned char c : 8; signed d : 9; }; int main(void) { struct s v; v.a = 1; return v.d; }");
    for wide in ["unsigned a : 17", "unsigned char a : 9", "long a : 33", "signed char a : 9"] {
        rejects(&format!("struct s {{ {wide}; }}; int main(void) {{ return 0; }}"), "E-TYPE");
    }
    // a constant that a signed field cannot hold is cut, with a warning; one it can is not
    warns(&main_of("struct { signed a : 4; } v; v.a = 8;"), "W-OVERFLOW");
    warns("struct { signed a : 4; } v = { -9 }; int main(void) { return v.a; }", "W-OVERFLOW");
    let ll = build(&main_of("struct { unsigned u : 4; } m; m.u = 300LL;"));
    assert!(ll.report.contains("the 4-bit field 'm.u' and is cut to 12"), "{}", ll.report);
    let quiet = build(&main_of("struct { signed a : 4; unsigned b : 12; } v = { -8, 4095 }; v.a = -1; v.b = 4000;"));
    assert!(!quiet.codes.contains(&"W-OVERFLOW"), "{}", quiet.report);
    rejects(
        "struct s { unsigned a : -1; }; int main(void) { return 0; }",
        "E-TYPE",
    );
    rejects(
        "struct s { unsigned a : 0; }; int main(void) { return 0; }",
        "E-TYPE",
    );
    rejects(
        "struct s { _Bool a : 2; }; int main(void) { return 0; }",
        "E-TYPE",
    );
    rejects(
        "struct s { int *a : 2; }; int main(void) { return 0; }",
        "E-TYPE",
    );
    rejects(
        "int n; struct s { unsigned a : n; }; int main(void) { return 0; }",
        "E-CONST",
    );
    rejects(
        "struct s { unsigned a : 2; unsigned a : 2; }; int main(void) { return 0; }",
        "E-DECL",
    );
    rejects(
        "struct s { unsigned a : 2; }; int main(void) { struct s v; return &v.a != 0; }",
        "E-LVALUE",
    );
    rejects(
        "struct s { unsigned a : 2; }; int main(void) { struct s v; return sizeof(v.a); }",
        "E-TYPE",
    );
    rejects(
        "struct s { unsigned a : 2; }; const struct s c; int main(void) { c.a = 1; return 0; }",
        "E-LVALUE",
    );
}

#[test]
fn enumerations() {
    // an enumeration constant is an int value, whatever the type of its enumeration
    accepts("enum e { A }; _Static_assert(sizeof(A) == 2 && sizeof A == sizeof(int) && sizeof(enum e) == 1, \"\");\nint main(void) { return _Generic(A, int: 0, default: 1); }");
    accepts("enum e { A, B = 4, C }; enum e v = C; int main(void) { return v + A + B; }");
    accepts("typedef enum { X = -3, Y } t; int main(void) { t v = Y; return v; }");
    accepts("enum { A = 2, B = A * 3 }; int t[B]; int main(void) { return sizeof(t); }");
    accepts(
        "enum e { A }; int main(void) { enum e x = A; { enum e { B }; enum e y = B; return x + y; } }",
    );
    rejects("enum e { A, A }; int main(void) { return 0; }", "E-DECL");
    rejects(
        "enum e { A }; enum e { B }; int main(void) { return 0; }",
        "E-DECL",
    );
    rejects("int main(void) { enum nope x; return 0; }", "E-TYPE");
    rejects(
        "enum e { A }; int main(void) { A = 3; return 0; }",
        "E-LVALUE",
    );
    rejects(
        "enum { A = 3000000000u }; int main(void) { return 0; }",
        "E-CONST",
    );
    rejects(
        "int x; enum { A = x }; int main(void) { return 0; }",
        "E-CONST",
    );
}

#[test]
fn arrays_of_pointers_take_addresses() {
    accepts(
        "int a; int b; static int *p[2] = { &a, &b }; const char *n[2] = { \"x\", \"yz\" }; int main(void) { return *p[0] + n[1][1]; }",
    );
    accepts("int main(void) { const char *n[2] = { \"x\", \"yz\" }; return n[1][1]; }");
    rejects(
        "int main(void) { int l; static int *p[1] = { &l }; return *p[0]; }",
        "E-INIT",
    );
    rejects(
        "int g(void); static int *p[1] = { g() }; int main(void) { return 0; }",
        "E-INIT",
    );
}

#[test]
fn conditional_arms_may_be_different_pointer_types() {
    accepts(
        "int main(void) { char b[2]; const char c[2]; int f = 1; const char *s = f ? c : b; return *s; }",
    );
    accepts("int main(void) { int x; void *v = 0; void *r = x ? v : &x; return r != 0; }");
    rejects(
        "int main(void) { int x; long y; return (x ? &x : &y) != 0; }",
        "E-TYPE",
    );
}

#[test]
fn returning_the_address_of_a_local_warns() {
    warns(
        "int *f(void) { int local = 1; return &local; } int main(void) { return f() != 0; }",
        "W-RETURN-LOCAL",
    );
    warns(
        "int *f(int p) { return &p; } int main(void) { return f(1) != 0; }",
        "W-RETURN-LOCAL",
    );
    accepts(
        "int g; int *f(void) { static int s; return g ? &g : &s; } int main(void) { return f() != 0; }",
    );
    accepts("int *f(int *p) { return p; } int main(void) { int x; return f(&x) != 0; }");
}

#[test]
fn indexing_may_be_written_backwards() {
    accepts("int t[4]; int *f(void) { return t; } int main(void) { return 2[f()]; }");
    accepts("int main(void) { int a[4]; return 2[a]; }");
}

#[test]
fn at_bit_and_uint24() {
    accepts(&main_of("") .replace("int main", "extern volatile unsigned char R __at(0xC00);\nextern volatile __bit B __at(0x6000);\nextern volatile __uint24 W __at(0xC04);\nextern const unsigned char CFG __at(0x300000);\nint main"));
    // a __bit that is not placed, __at inside a function, a clash of addresses, an initialiser, a non-constant address
    accepts("__bit b;\nint main(void){ b = 1; return b; }");
    rejects(
        "int main(void){ extern char c __at(0xC00); return 0; }",
        "E-UNSUPPORTED",
    );
    rejects(
        "extern char c __at(0xC00);\nextern char c __at(0xC01);\nint main(void){return 0;}",
        "E-REDECL",
    );
    rejects(
        "char c __at(0xC00) = 1;\nint main(void){return 0;}",
        "E-DECL",
    );
    rejects(
        "int n;\nextern char c __at(n);\nint main(void){return 0;}",
        "E-CONST",
    );
    // the address of a __bit object is an error
    rejects(
        "extern __bit B __at(0x6000);\nint main(void){ return &B != 0; }",
        "E-LVALUE",
    );
    // a `const` object placed with `__at` is in program memory (tests/c/at_rom.c): readable, its address a `const T *`, not
    // writable; past what the table pointer reaches is an error; a non-const object above data memory cannot be read
    accepts("extern const unsigned char CFG __at(0x300000);\nint main(void){ const unsigned char *p = &CFG; return CFG + *p; }");
    rejects("extern const unsigned char CFG __at(0x300000);\nint main(void){ *(unsigned char *)&CFG = 1; CFG = 2; return 0; }", "E-LVALUE");
    rejects("extern const unsigned char X __at(0x400000);\nint main(void){ return X; }", "E-CONST");
    rejects("extern const unsigned char X __at(0x400);\nextern const unsigned char X __at(0x401);\nint main(void){ return X; }", "E-REDECL");
    rejects("extern unsigned char CFG __at(0x300000);\nint main(void){ return CFG; }", "E-UNSUPPORTED");
    // `__bit` is the type of a placed file-scope object and nothing else (XC8 also refuses parameters and pointers; it allows
    // allocated bits and results): one error each, the name stays declared
    errors("int main(void){ __bit l; l = 1; return l; }", &["E-UNSUPPORTED"]);
    accepts("int main(void){ static __bit s; s = 1; return s; }");
    errors("void g(__bit x) {}\nint main(void){ g(1); return 0; }", &["E-UNSUPPORTED"]);
    accepts("__bit f(void) { return 1; }\nint main(void){ return f(); }");
    // one name is one object: not a bit and a byte, nor `__persistent` in one place only
    errors("__bit f;\nunsigned char f = 7;\nint main(void){ return f; }", &["E-REDECL"]);
    errors("extern __bit f;\n__persistent __bit f;\nint main(void){ return f; }", &["E-REDECL"]);
    errors("__bit b = 1;\nint main(void){ return 0; }", &["E-DECL"]);
    errors("extern __bit B __at(0x6000);\nint main(void){ __bit *p; p = 0; return p != 0; }", &["E-UNSUPPORTED"]);
    errors("typedef __bit flag;\nint main(void){ return 0; }", &["E-UNSUPPORTED"]);
    errors("struct s { __bit a; };\nint main(void){ return 0; }", &["E-UNSUPPORTED"]);
    errors("extern __bit B[2] __at(0x6000);\nint main(void){ return 0; }", &["E-UNSUPPORTED"]);
    errors("void f(void){ static unsigned char s __at(0x60); s = 1; }\nint main(void){ f(); return 0; }", &["E-UNSUPPORTED"]);
    // an object at address 0 has a null address
    warns("volatile unsigned char z[2] __at(0);\nint main(void){ return z[0]; }", "W-AT");
    // `__at` may come before the name, as XC8 allows, but only once
    accepts("volatile unsigned char __at(0xC00) R2;\nextern volatile __bit __at(0x6001) B2;\nint main(void){ R2 = B2; return 0; }");
    rejects("volatile unsigned char __at(0xC00) R3 __at(0xC01);\nint main(void){ return 0; }", "E-SYNTAX");
    // a value stored in a `__bit` keeps its lowest bit, as a one-bit field does; a constant that does not fit says so
    warns(&main_of("B = 2;").replace("int main", "extern volatile __bit B __at(0x6000);\nint main"), "W-OVERFLOW");
    // file-scope assembler text: only the `equ` form of the device headers
    accepts(&main_of("").replace("int main", "asm(\"X equ 0E1Fh\");\nint main"));
    rejects("asm(\"nop\");\nint main(void){return 0;}", "E-UNSUPPORTED");
}

#[test]
fn at_object_cannot_be_redefined_with_an_initialiser() {
    rejects(
        "extern char c __at(0xC00);\nchar c = 1;\nint main(void){return 0;}",
        "E-DECL",
    );
    accepts("extern char c __at(0xC00);\nchar c;\nint main(void){c = 1; return 0;}");
}

#[test]
fn interrupt_routines() {
    accepts("void __interrupt() isr(void) {}\nint main(void){return 0;}");
    accepts(
        "void __interrupt(high_priority) a(void) {}\nvoid __interrupt(__low_priority) b(void) {}\nint main(void){return 0;}",
    );
    // a routine without a priority is the high one when another names one
    rejects(
        "void __interrupt() a(void) {}\nvoid __interrupt(high_priority) b(void) {}\nint main(void){return 0;}",
        "E-ISR",
    );
    rejects(
        "void __interrupt() a(void) {}\nvoid __interrupt() b(void) {}\nint main(void){return 0;}",
        "E-ISR",
    );
    rejects(
        "void __interrupt() isr(void) {}\nint main(void){ isr(); return 0; }",
        "E-ISR",
    );
    rejects(
        "void __interrupt(base(0x100)) isr(void) {}\nint main(void){return 0;}",
        "E-UNSUPPORTED",
    );
    rejects(
        "int __interrupt() isr(void) { return 0; }\nint main(void){return 0;}",
        "E-UNSUPPORTED",
    );
    rejects(
        "static void __interrupt() isr(void) {}\nint main(void){return 0;}",
        "E-DECL",
    );
}

/// `irq()` and `base()`: the vector table of a vectored interrupt controller (tests/c/ivt.c runs one).
#[test]
fn vector_table_routines() {
    let part = devdesc::Device::load(&PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("devices/18F16Q41.toml")).unwrap();
    let q41 = |body: &str| compile_text("t.c", &format!("{body}\nint main(void){{return 0;}}"), &part, &FrontOptions::default());
    for ok in [
        "void __interrupt(irq(TMR0)) a(void) {}\nvoid __interrupt(irq(TMR1, IRQ_TMR2, 40)) b(unsigned char n) { (void)n; }",
        "void __interrupt(__irq(default), __base(0x100, 0x200), low_priority) d(void) {}",
        "#pragma config MVECEN = ON\nvoid __interrupt(irq(TMR0), base(8)) a(void) {}",
    ] {
        let o = q41(ok);
        assert!(o.program.is_some() && o.errors == 0, "{ok}\n{}", o.report);
    }
    for (bad, code) in [
        ("void __interrupt(irq(TMR0)) a(void) {}\nvoid __interrupt() b(void) {}", "E-ISR"),
        ("void __interrupt(irq(TMR0)) a(void) {}\nvoid __interrupt(irq(31)) b(void) {}", "E-ISR"),
        ("void __interrupt(irq(default)) a(void) {}\nvoid __interrupt(irq(default)) b(void) {}", "E-ISR"),
        ("void __interrupt(irq(88)) a(void) {}", "E-ISR"),
        ("void __interrupt(irq(TMR0), base(0x101)) a(void) {}", "E-ISR"),
        ("void __interrupt(irq(TMR0), base(4)) a(void) {}", "E-ISR"),
        ("void __interrupt(irq(TMR0), base(0x100)) a(void) {}\nvoid __interrupt(irq(TMR1), base(0x180)) b(void) {}", "E-ISR"),
        ("void __interrupt(base(0x100)) a(void) {}", "E-UNSUPPORTED"),
        ("void __interrupt(irq(TMR0)) a(int n) { (void)n; }", "E-UNSUPPORTED"),
        ("void __interrupt(__flags(TMR0IE, TMR0IF)) a(void) {}", "E-UNSUPPORTED"),
        ("#pragma config MVECEN = OFF\nvoid __interrupt(irq(TMR0)) a(void) {}", "E-CONFIG"),
        ("void __interrupt(irq(NOSUCH)) a(void) {}", "E-DECL"),
    ] {
        let o = q41(bad);
        assert!(o.program.is_none() && o.codes.contains(&code), "expected {code} for:\n{bad}\ngot {:?}\n{}", o.codes, o.report);
    }
    // fixed vectors: nothing to fill
    rejects("void __interrupt(irq(1)) a(void) {}\nint main(void){return 0;}", "E-UNSUPPORTED");
}

#[test]
fn config_pragma() {
    accepts(
        "#pragma config FEXTOSC = OFF, RSTOSC = HFINTOSC_64MHZ\n#pragma config \"WDTE = OFF\"\n#pragma config CONFIG1H = 0xFF\nint main(void){return 0;}",
    );
    rejects(
        "#pragma config NOSUCH = ON\nint main(void){return 0;}",
        "E-CONFIG",
    );
    rejects(
        "#pragma config FEXTOSC = NOPE\nint main(void){return 0;}",
        "E-CONFIG",
    );
    rejects(
        "#pragma config FEXTOSC = 99\nint main(void){return 0;}",
        "E-CONFIG",
    );
    rejects(
        "#pragma config FEXTOSC\nint main(void){return 0;}",
        "E-CONFIG",
    );
    accepts("#pragma config IDLOC0 = 1, IDLOC1 = 0x1234\nint main(void){return 0;}");
    rejects(
        "#pragma config IDLOC128 = 1\nint main(void){return 0;}",
        "E-CONFIG",
    );
    rejects(
        "#pragma config IDLOC0 = 0b11\nint main(void){return 0;}",
        "E-CONFIG",
    );
    warns(
        "#pragma config IDLOC0 = 0x12345\nint main(void){return 0;}",
        "W-CONFIG",
    );

    // other pragmas are ignored
    accepts("#pragma something else\nint main(void){return 0;}");
    let o = build(
        "#pragma config FEXTOSC = OFF\n#pragma config FEXTOSC = ECM\nint main(void){return 0;}",
    );
    let words = &o.program.unwrap().config;
    assert_eq!(
        words.iter().find(|w| w.0 == "CONFIG1L").map(|w| w.2),
        Some(0xFE),
        "{words:?}"
    );
}

#[test]
fn function_pointers() {
    let pre = "static int f(int a) { return a; }\nstatic void g(void) {}\n";
    accepts(&format!(
        "{pre}int main(void){{ int (*p)(int) = f; void (*q)(void) = &g; q(); (*q)(); return p(1) + (p != 0); }}"
    ));
    accepts(&format!(
        "{pre}int main(void){{ int (*p)(int) = 0; return p == 0; }}"
    ));
    accepts(&format!(
        "{pre}typedef int (*fn)(int);\nfn tab[2] = {{ f, 0 }};\nint main(void){{ return tab[0](3); }}"
    ));
    // a cast makes a pointer to a function of any type, and back
    accepts(&format!(
        "{pre}typedef void (*any)(void);\nstatic const any tab[] = {{ (any)f, g }};\n\
         int main(void){{ static any s = (any)f; any q = (any)f; q = (any)f; return ((int (*)(int))tab[0])(1) + ((int (*)(int))q)(2) + (s != 0); }}"
    ));
    // without one they must have one type
    for body in [
        "void (*q)(void) = f; return !q;",
        "static void (*q)(void) = f; return !q;",
        "void (*q)(void); q = f; return !q;",
        "void (*t[1])(void) = { f }; return !t[0];",
        "struct { void (*q)(void); } s = { f }; return !s.q;",
        "void (*q)(void) = g; int on = 1; return !(on ? f : q);",
    ] {
        rejects(&format!("{pre}int main(void){{ {body} }}"), "E-TYPE");
    }
    rejects(&format!("{pre}static void h(void (*q)(void)) {{ q(); }}\nint main(void){{ h(f); return 0; }}"), "E-TYPE");
    rejects(&format!("{pre}static void (*h(void))(void) {{ return f; }}\nint main(void){{ h()(); return 0; }}"), "E-TYPE");
    // a cast gives no address and no number
    for body in ["return (int)f;", "void *v = (void *)f; return !v;", "char *v = (char *)f; return !v;",
                 "int x = 0; void (*q)(void) = (void (*)(void))&x; return !q;", "int n = 1; void (*q)(void) = (void (*)(void))n; return !q;"] {
        rejects(&format!("{pre}int main(void){{ {body} }}"), "E-TYPE");
    }
    // different types, an integer, arithmetic, wrong argument counts, a pointer that is not to a function
    rejects(
        &format!("{pre}int main(void){{ void (*q)(void) = f; return 0; }}"),
        "E-TYPE",
    );
    rejects(
        &format!("{pre}int main(void){{ int (*p)(int) = 5; return 0; }}"),
        "E-TYPE",
    );
    rejects(
        &format!("{pre}int main(void){{ int (*p)(int) = f; p++; return 0; }}"),
        "E-TYPE",
    );
    rejects(
        &format!("{pre}int main(void){{ int (*p)(int) = f; return p(1, 2); }}"),
        "E-ARGS",
    );
    rejects(
        &format!("{pre}int main(void){{ int x = 0; return x(1); }}"),
        "E-TYPE",
    );
    // a function whose address is taken but never defined is an error, as a call would be
    rejects(
        "int h(void);\nint main(void){ int (*p)(void) = h; return p(); }",
        "E-UNDEF",
    );
    // a pointer is one byte: the number that names the function
    accepts(
        "static void g(void) {}\n_Static_assert(sizeof(void (*)(void)) == 1, \"one byte\");\nint main(void){return 0;}",
    );
}

#[test]
fn structure_initialisers_are_checked() {
    accepts(
        "struct s { int a; char b[3]; }; static struct s g = { 1, \"hi\" }; int main(void) { struct s v = { .b = \"x\", .a = 2 }; return v.a + g.a; }",
    );
    accepts(
        "struct p { int x, y; }; struct p t[] = { { 1, 2 }, { 3, 4 } }; int main(void) { return sizeof t; }",
    );
    rejects(
        "struct s { int a; }; struct s g = { .nope = 1 }; int main(void) { return 0; }",
        "E-INIT",
    );
    rejects(
        "int f(void); struct s { int a; }; struct s g = { 1 + 1 }; struct s h = { 0 }; int k; struct s m = { k }; int main(void) { return 0; }",
        "E-CONST",
    );
    accepts(
        "struct p { int x, y; }; struct p t[] = { 1, 2, 3, 4 }; int main(void) { _Static_assert(sizeof t == 8, \"two\"); return 0; }",
    );
    rejects("int a[] = { [-1] = 1 }; int main(void) { return 0; }", "E-INIT");
    // a designator after elements whose braces are left out moves on (this once did not end)
    accepts(
        "struct p { int x, y; }; struct p t[4] = { 1, 2, [3] = 5, 6 }; struct p u[] = { 1, [2] = 3 }; int main(void) { _Static_assert(sizeof u == 12, \"three\"); return t[3].y; }",
    );
    rejects(
        "struct s { int a; char b[2]; }; struct s g = { 1, \"abc\" }; int main(void) { return 0; }",
        "E-INIT",
    );
    warns(
        "struct s { int a; }; struct s g = { 1, 2 }; int main(void) { return 0; }",
        "W-INIT",
    );
    warns(
        "struct f { unsigned char a : 2; }; struct f g = { 9 }; int main(void) { return 0; }",
        "W-OVERFLOW",
    );
}

#[test]
fn structures_by_value_are_checked() {
    accepts(
        "struct p { int x, y; }; int sum(struct p v) { return v.x + v.y; } struct p mk(int a) { struct p r = { a, 1 }; return r; } int main(void) { struct p q = mk(2); return sum(q) + sum(mk(3)) + mk(4).y; }",
    );
    rejects(
        "struct p { int x; }; struct p a; struct q { int y; }; struct q b; int f(struct p v) { return v.x; } int main(void) { return f(b); }",
        "E-TYPE",
    );
    rejects(
        "struct p { int x; }; struct p f(struct p v) { if (v.x) return f(v); return v; } int main(void) { struct p a = { 1 }; a = f(a); return 0; }",
        "E-UNSUPPORTED",
    );
    rejects(
        "struct p { int x; }; struct p f(void) { struct p r = { 1 }; return r; } int main(void) { return f(); }",
        "E-TYPE",
    );
    rejects(
        "struct p { int x; }; int f(struct p v) { return v.x; } int main(void) { int (*g)(struct p) = f; return 0; }",
        "E-UNSUPPORTED",
    );
}

#[test]
fn generic_selection_is_checked() {
    accepts("int main(void) { int i = 0; return _Generic(i, int: 1, long: 2, default: 3); }");
    // a `default` is not needed when a type matches, and a type that matches is chosen over `default`
    accepts("int main(void) { return _Generic(1L, long: 1); }");
    rejects("int main(void) { return _Generic(1, long: 1); }", "E-GENERIC");
    rejects(
        "int main(void) { return _Generic(1, int: 1, int: 2); }",
        "E-GENERIC",
    );
    rejects(
        "int main(void) { return _Generic(1, default: 1, default: 2); }",
        "E-GENERIC",
    );
    // types with one representation are still different types, so both may be named
    for pair in ["short: 1, int: 2", "char: 1, unsigned char: 2", "float: 1, double: 2"] {
        accepts(&format!("int main(void) {{ return _Generic(1, {pair}, default: 3); }}"));
    }
    let o = rejects("int main(void) { return _Generic(1, short: 1, short int: 2, default: 3); }", "E-GENERIC");
    assert!(o.report.contains("same type"), "{}", o.report);
    // a qualified association never matches (the controlling type has no qualifiers)
    accepts("int main(void) { return _Generic(1, const int: 1, int: 2); }");
    rejects("int main(void) { return _Generic(1); }", "E-SYNTAX");
    // the expression that is not chosen is not evaluated, so it is not even looked at for its value
    accepts("int f(void); int main(void) { return _Generic(1, int: 2, default: f()); }");
    rejects("int main(void) { return _Generic(1, int: 1, default: 2) + g(); }", "E-DECL");
}

#[test]
fn compound_literals_are_checked() {
    accepts("int main(void) { int *p = (int[]){1, 2, 3}; return p[1]; }");
    accepts("struct S { int a; int b; }; int main(void) { return (struct S){ .b = 4 }.b; }");
    accepts("int *p = (int[]){1, 2}; int main(void) { return p[0]; }");
    accepts("int main(void) { return sizeof((int[]){1, 2, 3}) + sizeof (char){1}; }");
    rejects("int main(void) { return (void){0}; }", "E-TYPE");
    warns("int main(void) { int a = (int[2]){1, 2, 3}[0]; return a; }", "W-INIT");
    rejects("int main(void) { return (int){1, 2}; }", "E-INIT");
    rejects("int main(void) { return (int[]){}[0]; }", "E-TYPE");
    // a compound literal that is const is read only
    rejects("int main(void) { (const int){1} = 2; return 0; }", "E-LVALUE");
}

#[test]
fn alignas_is_checked() {
    accepts("_Alignas(1) int a; _Alignas(0) int b; _Alignas(int) char c; int main(void) { return _Alignof(int); }");
    accepts("#include <stdalign.h>\nalignas(char) int a; int main(void) { alignas(1) int b = 2; return a + b; }");
    rejects("_Alignas(3) int a; int main(void) { return 0; }", "E-ALIGN");
    rejects("_Alignas(-1) int a; int main(void) { return 0; }", "E-ALIGN");
    rejects("_Alignas(2) int a; int main(void) { return 0; }", "E-UNSUPPORTED");
    rejects("_Alignas(1) typedef int T; int main(void) { return 0; }", "E-ALIGN");
    rejects("_Alignas(1) void f(void); int main(void) { return 0; }", "E-ALIGN");
    rejects("int main(void) { return sizeof(_Alignas(1) int); }", "E-SYNTAX");
    rejects("int n; _Alignas(n) int a; int main(void) { return 0; }", "E-CONST");
}

#[test]
fn wide_and_utf_literals_are_checked() {
    accepts("#include <stddef.h>\n_Static_assert(sizeof(L'a') == 4 && sizeof(L\"ab\") == 12, \"wchar_t is 32 bits\");\nint main(void) { return 0; }");
    accepts("_Static_assert(sizeof(u'a') == 2 && sizeof(u\"ab\") == 6 && sizeof(U'a') == 4 && sizeof(U\"ab\") == 12, \"sizes\");\nint main(void) { return 0; }");
    accepts("#include <uchar.h>\nchar16_t a[] = u\"x\\u00e9\"; char32_t b[3] = U\"\\U0001F600\"; int main(void) { return sizeof a + sizeof b; }");
    accepts("_Static_assert(sizeof(u8\"é\") == 3, \"u8 is UTF-8\"); int main(void) { return 0; }");
    accepts("_Static_assert(sizeof(\"\\u00e9\") == 3, \"a UCN in a narrow string is UTF-8\"); int main(void) { return 0; }");
    accepts("#if L'a' == 97 && U'\\x10000' == 65536\nint ok;\n#endif\nint main(void) { return ok; }");
    rejects("int main(void) { return u'\\U0001F600'; }", "E-LEX");
    warns("int main(void) { return u'ab' ; }", "W-MULTICHAR");
    rejects("const void *p = L\"a\" u\"b\"; int main(void) { return 0; }", "E-SYNTAX");
    rejects("const void *p = L\"a\" u8\"b\"; int main(void) { return 0; }", "E-SYNTAX");
    rejects("char a[] = L\"abc\"; int main(void) { return 0; }", "E-INIT");
    rejects("long a[2] = L\"abc\"; int main(void) { return 0; }", "E-INIT");
    rejects("int main(void) { return \"\\u12\"[0]; }", "E-LEX");
    rejects("int main(void) { return \"\\ud800\"[0]; }", "E-LEX");
    rejects("int main(void) { return u'\\x10000'; }", "E-LEX");
    rejects("int main(void) { asm(L\"nop\"); return 0; }", "E-SYNTAX");
}

#[test]
fn variable_length_arrays_are_checked() {
    accepts("int main(void) { int n = 3; int a[n]; a[0] = 1; return a[0] + sizeof a + sizeof(int[n]); }");
    accepts("int f(int n, int a[n], int b[*]); int main(void) { return 0; }");
    accepts("int f(int n, int a[n]) { return a[n - 1]; } int main(void) { int a[2] = {1, 2}; return f(2, a); }");
    accepts("int main(void) { int n = 2; int a[n][3]; a[1][2] = 4; return a[1][2]; }");
    accepts("int g(void) { return 2; } int main(void) { int a[g()]; a[1] = 1; return a[1]; }");
    // each case below is refused with the code that says why
    rejects("int n = 3; int a[n]; int main(void) { return 0; }", "E-CONST");
    rejects("int main(void) { int n = 3; static int a[n]; return 0; }", "E-VLA");
    rejects("int main(void) { int n = 3; extern int a[n]; return 0; }", "E-VLA");
    rejects("int main(void) { int n = 3; struct { int a[n]; } s; return 0; }", "E-VLA");
    rejects("int main(void) { int n = 3; int a[n] = {1}; return 0; }", "E-VLA");
    accepts("int main(void) { int n = 3; float a[n]; a[0] = 1; return a[0] > 1; }");
    rejects("int main(void) { int a[1.5]; return 0; }", "E-CONST");
    rejects("int main(void) { int n = 2; float f = 1; int a[f]; return 0; }", "E-CONST");
    rejects("char big[1]; int main(void) { int n = 2; struct { char c[300]; } a[n]; return 0; }", "E-VLA");
    // an interrupt routine cannot take from the pool the main line takes from
    // (a pointer to a variable length array takes nothing from it)
    accepts("int x[3]; void __interrupt() isr(void) { int n = 3; int (*p)[n] = &x; (*p)[0] = 1; } int main(void) { return 0; }");
    rejects("void __interrupt() isr(void) { int n = 2; int a[n]; a[0] = 1; } int main(void) { return 0; }", "E-VLA");
    rejects("void h(int n) { int a[n]; a[0] = 1; } void __interrupt() isr(void) { h(2); } int main(void) { h(3); return 0; }", "E-VLA");
}

#[test]
fn variably_modified_types_are_checked() {
    let main = |body: &str| format!("int main(void) {{ int n = 3; {body} return 0; }}");
    for body in [
        "typedef int T[n]; T t; t[0] = 1;",
        "int a[3][n]; a[2][1] = 1;",
        "int x[3] = {0}; int (*p)[n] = &x; (*p)[0] = 1;",
        "int a[n]; int (*p)[n] = &a; (*p)[0] = 1;",
        "static int (*p)[n]; (void)sizeof *p;",
        "register int a[n]; (void)sizeof a;",
        "int x[3]; int (*p)[n] = &x; int (*q)[3] = p; p = q; (void)p;",
        "int k = 0; l: ; typedef int T[n]; if (k++ < 2) goto l;",
    ] {
        accepts(&main(body));
    }
    accepts("int f(int n, int m, int a[n][m]); int f(int n, int m, int a[n][m]) { return a[1][1]; } int main(void) { int x[2][2] = {{1, 2}, {3, 4}}; return f(2, 2, x); }");
    accepts("int f(int, int a[*][*]); int f(int n, int a[][n]) { return a[1][1]; } int main(void) { int x[2][2] = {{0}}; return f(2, x); }");
    for (body, code) in [
        // no jump into the scope of such a name (C99 6.8.6.1, 6.8.4.2)
        ("goto l; typedef int T[n]; l: ;", "E-VLA"),
        ("goto l; int (*p)[n]; l: ;", "E-VLA"),
        ("switch (n) { int (*p)[n]; case 3: return 1; }", "E-VLA"),
        // only a name without linkage, and an array only if automatic (C99 6.7.5.2p2)
        ("extern int (*p)[n];", "E-VLA"),
        ("static int a[n];", "E-VLA"),
        ("int (*f(void))[n];", "E-VLA"),
        ("struct { int (*p)[n]; } s;", "E-VLA"),
        ("int a[2][n] = {0};", "E-VLA"),
        ("typedef int T[n]; typedef int T[n];", "E-REDECL"),
        ("float m = 3; int (*p)[m];", "E-CONST"),
        ("(void)_Generic(0, int (*)[n]: 1, default: 2);", "E-VLA"),
    ] {
        rejects(&main(body), code);
    }
    rejects("int n = 3; int (*p)[n]; int main(void) { return 0; }", "E-CONST");
    rejects("int f(int a[][1.5]); int main(void) { return 0; }", "E-CONST");
    rejects("int f(int a[][*]) { return a[1][0]; } int main(void) { return 0; }", "E-TYPE");
    rejects("int f(int a[][]) { return a[1][0]; } int main(void) { return 0; }", "E-TYPE");
    accepts("int f(int (*tbl[])[]) { return tbl != 0; } int main(void) { return 0; }");
    // `[*]` is for the parameters of a prototype only
    for src in ["int (*p)[*];", "struct s { int (*p)[*]; } v;", "void g(void) { int a[3][*]; }"] {
        rejects(&format!("{src} int main(void) {{ return 0; }}"), "E-TYPE");
    }
    // in a later parameter's sizes an earlier one's name is that parameter's, whatever it is outside
    for outer in ["float n;", "int n[2];", "enum { n = 5 };"] {
        accepts(&format!("{outer} int f(int n, int a[][n]); int f(int n, int a[][n]) {{ return a[1][0]; }} int x[2][3]; int main(void) {{ return f(3, x); }}"));
    }
    // a function named in a prototype's size is not called by it
    accepts("int h(void); int g(int a[][h()]); int main(void) { return 0; }");
    rejects(&main("typedef int T[n]; struct { T *p; } s;"), "E-VLA");
}

/// The source is rejected with exactly these errors: what follows from a refused declaration is not reported again.
fn errors(src: &str, codes: &[&str]) {
    let o = build(src);
    let got: Vec<_> = o.codes.iter().filter(|c| c.starts_with("E-")).copied().collect();
    assert!(o.program.is_none() && got == codes, "{src}\nexpected {codes:?}, got {got:?}\n{}", o.report);
}

#[test]
fn one_fault_is_one_error() {
    errors("_Alignas(4) int x;\nint main(void) { return x; }", &["E-UNSUPPORTED"]);
    errors("typedef int T[-1]; T t;\nint main(void) { return t[0]; }", &["E-TYPE"]);
    errors("int n; int a[n];\nint main(void) { return a[0]; }", &["E-CONST"]);
    errors("int f(void x, int y) { return y; }\nint main(void) { return f(1, 2); }", &["E-TYPE"]);
    // a structure that loses a member is still complete, and its initialisers are left alone
    errors("struct s { int v; int v; }; struct s x = { 1, 2 };\nint main(void) { return x.v; }", &["E-DECL"]);
    errors("struct s { void bad; int w; }; struct s x = { .bad = 1 };\nint main(void) { return x.w + x.bad; }", &["E-TYPE"]);
    errors("struct s { int a : 20; int b; } x = { 1, 2 };\nint main(void) { return x.a + x.b; }", &["E-TYPE"]);
    errors("struct t; struct s { struct t in; int b; }; struct o { struct s s; int z; };\nstruct o x = { { 1, 2 }, 3 };\nint main(void) { return x.z + x.s.in.q; }", &["E-TYPE"]);
    // a refused case value: the label is still in its switch, and the others still match their statements
    errors("int main(void) { int n = 3; switch (n) { case 1: return 4; case n: return 1; default: return 2; } return 0; }", &["E-CONST"]);
    errors("enum e { A = 1 / 0, B, B, C };\nint main(void) { return A + B + C; }", &["E-CONST", "E-DECL"]);
    errors("int main(void) { int y; y = x[0]; return y; }", &["E-DECL"]);
    errors("int main(void) { return 0[x]; }", &["E-DECL"]);
    // what a declaration got wrong is told also when it is met while trying something that is then given up
    errors("int main(void) { int n = 3; int a[n + sizeof(struct { int x; int x; })]; return a[0]; }", &["E-DECL"]);
    errors("int main(void) { int n = 3; int a[n + sizeof(enum { A, A })]; return a[0]; }", &["E-DECL"]);
    errors("volatile int n; int main(void) { int a[2] = { n + sizeof(enum { A, A }), 0 }; return a[0]; }", &["E-DECL"]);
    errors("volatile int n; int main(void) { return n + sizeof(struct { void bad; int a; }); }", &["E-TYPE"]);
    // a tag defined again inside its own body
    errors("struct s { struct s { int x; } in; }; struct s v;\nint main(void) { return 0; }", &["E-DECL"]);
    // unsized arrays and compound literals of a type that lost a member
    errors("struct s { int v; int v; }; struct s x[] = { { 1, 2 } };\nint main(void) { struct s w = (struct s){ 1, 2 }; return x[0].v; }", &["E-DECL"]);
    // a refused alignment, and one in the wrong place: the name is declared all the same
    errors("_Alignas(4) typedef int T; T t;\nint main(void) { return t; }", &["E-UNSUPPORTED"]);
    errors("_Alignas(1) typedef int T; T t;\nint main(void) { return t; }", &["E-ALIGN"]);
    // a refused name is silenced only where it would have been visible
    errors("void f(void) { int x[-1]; }\nint main(void) { return x; }", &["E-TYPE", "E-DECL"]);
    // a name that was never declared is still told
    errors("int v[-1];\nint main(void) { v[0] = 1; return w; }", &["E-TYPE", "E-DECL"]);
}

#[test]
fn settings_the_code_depends_on() {
    let build_for = |part: &str, src: &str| {
        let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(format!("devices/{part}.toml"));
        compile_text("t.c", src, &devdesc::Device::load(&path).unwrap(), &FrontOptions::default())
    };
    let config = |part: &str, src: &str, register: &str| {
        let o = build_for(part, src);
        let p = o.program.unwrap_or_else(|| panic!("{src}\n{}", o.report));
        p.config.iter().find(|c| c.0 == register).map(|c| c.2)
    };
    let isr = "void __interrupt() i(void) { }\nint main(void) { return 0; }";
    let plain = "int main(void) { return 0; }";
    // MVECEN (CONFIG3 bit 3) is on when unprogrammed (DS40002214G p.46): a program with a handler turns it off
    assert_eq!(config("18F16Q41", isr, "CONFIG3"), Some(0xF7));
    assert_eq!(config("18F16Q41", &format!("#pragma config MCLRE = INTMCLR\n{isr}"), "CONFIG3").map(|v| v & 8), Some(0));
    assert_eq!(config("18F16Q41", plain, "CONFIG3"), None);
    // nothing is added where the part has no such bit
    assert_eq!(config("18F27Q10", isr, "CONFIG3"), None);
    for (part, src) in [
        ("18F16Q41", format!("#pragma config MVECEN = ON\n{isr}")),
        ("18F16Q41", format!("#pragma config CONFIG3 = 0xFF\n{isr}")),
        ("18F27Q10", format!("#pragma config XINST = ON\n{plain}")),
        ("18F46K22", format!("#pragma config XINST = ON\n{plain}")),
        ("18F16Q41", format!("#pragma config XINST = ON\n{plain}")),
    ] {
        let o = build_for(part, &src);
        assert!(o.program.is_none() && o.codes == ["E-CONFIG"], "{part}\n{src}\n{:?}\n{}", o.codes, o.report);
    }
    // the last line of a file wins, and without a handler the vector table is the program's business
    assert!(build_for("18F46K22", &format!("#pragma config XINST = ON\n#pragma config XINST = OFF\n{plain}")).program.is_some());
    assert!(build_for("18F16Q41", &format!("#pragma config MVECEN = ON\n{plain}")).program.is_some());
}

#[test]
fn nested_types_are_cheap() {
    // asking whether a type lost a member must not walk the members: thirty levels would be 2^30 visits
    let mut src = String::from("struct s0 { char a; };\n");
    for n in 1..=30 {
        src += &format!("struct s{n} {{ union {{ struct s{m} a; struct s{m} b; }} u; }};\n", m = n - 1);
    }
    accepts(&(src + "struct s30 v;\nint main(void) { return 0; }"));
}

#[test]
fn what_is_not_provided_says_so() {
    for q in ["__eeprom int x;", "int __eeprom x;"] {
        errors(&format!("{q}\nint main(void) {{ return 0; }}"), &["E-UNSUPPORTED"]);
    }
    // the moment of translation: "Mmm dd yyyy" and "hh:mm:ss" (C99 6.10.8)
    accepts("_Static_assert(sizeof __DATE__ == 12 && sizeof __TIME__ == 9, \"\");\nconst char d[] = \"built \" __DATE__;\nint main(void) { return 0; }");
    accepts("#define ID(x) x\n#include <stdio.h>\nvoid putch(char c) {}\nint main(void) { printf(ID(__DATE__)); printf(__TIME__); return 0; }");
    let once = "#define _XTAL_FREQ (64000000L + (1 << 40) * 0)\n#include <cpic.h>\nint main(void) { __delay_ms(1); return 0; }";
    let report = build(once).report;
    assert!(report.matches("W-SHIFT").count() <= 1, "{report}");
    errors("#include <cpic.h>\nint main(void) { __delay_ms(1); return 0; }", &["E-DELAY"]);
    errors("#define _XTAL_FREQ 64000000.0\n#include <cpic.h>\nint main(void) { __delay_ms(1); return 0; }", &["E-DELAY"]);
    accepts("#line 100 \"gen.y\"\n_Static_assert(__LINE__ == 100, \"line\");\nint main(void) { return 0; }");
}

/// The rows of docs/CONFORMANCE.md: what the table calls refused is refused, and by name where the table says so.
#[test]
fn what_the_conformance_table_refuses_is_refused() {
    let named = [
        "_Atomic int x;",
        "_Atomic(int) x;",
        "int _Imaginary x;",
        "float _Imaginary x;",
        "_Thread_local int x;",
        "_Alignas(2) int x;",
        "int f(int n, ...); int (*p)(int, ...) = f; int g(void) { return p(1, 2); } int f(int n, ...) { return n; }",
    ];
    for q in named {
        errors(&format!("{q}\nint main(void) {{ return 0; }}"), &["E-UNSUPPORTED"]);
    }
    rejects(&main_of("int i = 0; switch (i) { case 0: if (i) { case 1: i++; } }"), "E-UNSUPPORTED");
    // K&R parameter lists
    rejects("int f(a) int a; { return a; } int main(void) { return 0; }", "E-SYNTAX");
    rejects("float x = 0x1.8; int main(void) { return 0; }", "E-SYNTAX");
    // `_Complex`: a type of `float` or `double`, with no order, remainder or bits
    accepts("#include <complex.h>\nstatic const double complex z = 2 + 3 * I;\nint main(void) { return creal(z * conj(z)) != 13; }");
    accepts("float _Complex z; int main(void) { return z == 0; }");
    for bad in ["_Complex z;", "int _Complex z;", "long _Complex z;"] {
        rejects(&format!("{bad}\nint main(void) {{ return 0; }}"), "E-SYNTAX");
    }
    for bad in ["z < z", "z % 2", "~z", "z++", "z & z", "z << 1"] {
        rejects(&format!("float _Complex z; int main(void) {{ {bad}; return 0; }}"), "E-TYPE");
    }
    // `setjmp` needs a frame of its own, and neither it nor `longjmp` works from an interrupt
    accepts("#include <setjmp.h>\njmp_buf e;\nint main(void) { if (!setjmp(e)) longjmp(e, 1); return 0; }");
    rejects("#include <setjmp.h>\njmp_buf e;\nvoid f(int n) { if (!setjmp(e) && n) f(n - 1); }\nint main(void) { f(2); return 0; }", "E-UNSUPPORTED");
    rejects("#include <setjmp.h>\njmp_buf e;\nvoid __interrupt() h(void) { longjmp(e, 1); }\nint main(void) { return setjmp(e); }", "E-UNSUPPORTED");
}

/// The freestanding headers, array parameters, flexible array members, variadic functions and the comma operator in a
/// constant expression: what is accepted, and what the standard's constraints refuse.
#[test]
fn the_rest_of_c99_is_checked() {
    accepts("#include <float.h>\n#include <stdarg.h>\n_Static_assert(FLT_MANT_DIG == 24 && DBL_DIG == 6 && FLT_RADIX == 2, \"\");\nint main(void) { return 0; }");
    // a C11 name is not defined in C99
    let c99 = build_with("#include <float.h>\n#ifdef FLT_TRUE_MIN\n#error\n#endif\nint main(void) { return 0; }", |o| o.std = cpic::pp::Std::C99);
    assert!(c99.program.is_some(), "{}", c99.report);
    // inside the brackets of an array parameter
    accepts("void f(int a[static 3], int b[const], int c[restrict volatile 2], int d[const static 4]) { a = 0; } int main(void) { return 0; }");
    rejects("void f(int a[const]) { a = 0; } int main(void) { return 0; }", "E-LVALUE");
    for bad in ["int a[static 3];", "void f(int a[2][static 3]);", "void f(int (*a)[const 3]);", "struct { int a[const 2]; } s;"] {
        rejects(&format!("{bad}\nint main(void) {{ return 0; }}"), "E-DECL");
    }
    rejects("void f(int a[static]); int main(void) { return 0; }", "E-SYNTAX");
    // flexible array members
    accepts("struct s { int n; char d[]; } *p; int main(void) { return sizeof(struct s) == 2 ? p->d[0] : 0; }");
    accepts("struct s { int n; char d[]; }; union u { struct s a; int b; }; int main(void) { return sizeof(union u); }");
    for bad in [
        "struct s { char d[]; };",
        "struct s { char d[]; int n; };",
        "union u { int n; char d[]; };",
        "struct s { int n; char d[]; }; struct t { struct s a; int m; };",
        "struct s { int n; char d[]; }; struct s arr[2];",
        "struct s { int n; char d[]; }; union u { struct s a; }; struct t { union u x; };",
        "struct s { int n; char d[]; struct { int x; }; };",
    ] {
        rejects(&format!("{bad}\nint main(void) {{ return 0; }}"), "E-TYPE");
    }
    rejects("struct s { int n; char d[]; } v = { 1, { 2 } }; int main(void) { return 0; }", "E-INIT");
    rejects("struct s { int n; char d[]; } *p; int main(void) { return sizeof p->d; }", "E-TYPE");
    // the comma operator: not in a constant expression, unless where nothing is evaluated (C99 6.6p3)
    for bad in ["int a[(1, 2)];", "enum { E = (1, 2) };", "_Static_assert((0, 1), \"\");", "struct { unsigned b : (1, 2); } s;", "int v = (1, 2);", "int w = 1 ? (1, 2) : 3;", "int x = 1 && (1, 2);"] {
        rejects(&format!("{bad}\nint main(void) {{ return 0; }}"), "E-CONST");
    }
    rejects(&main_of("int i = 0; switch (i) { case (1, 2): break; }"), "E-CONST");
    accepts("int x = 1 ? 2 : (3, 4); int y = 0 && (1, 2); int z = sizeof (1, 2); int w = 1 || (1, 2);\nint main(void) { return 0; }");
    // in a block, such a size makes a variable length array
    accepts(&main_of("int n = 1; int a[(n, 3)]; a[2] = 0;"));
    // variadic functions
    let va = "#include <stdarg.h>\n";
    accepts(&format!("{va}int f(int n, ...) {{ va_list a, b; va_start(a, n); va_copy(b, a); n = va_arg(a, int) + va_arg(b, long); va_end(a); va_end(b); return n; }}\nint main(void) {{ return f(2, 1, 2L) + f(0); }}"));
    rejects("int f(...); int main(void) { return 0; }", "E-DECL");
    rejects("int f(int, ...); int f(int); int main(void) { return 0; }", "E-REDECL");
    rejects("int f(); int f(int, ...); int main(void) { return 0; }", "E-REDECL");
    rejects(&format!("{va}int f(int n, ...) {{ return n; }}\nint main(void) {{ return f(); }}"), "E-ARGS");
    rejects(&format!("{va}int g(int n) {{ va_list a; va_start(a, n); return 0; }}\nint main(void) {{ return g(1); }}"), "E-VA");
    for t in ["char", "signed char", "_Bool", "unsigned char"] {
        rejects(&format!("{va}int f(int n, ...) {{ va_list a; va_start(a, n); return va_arg(a, {t}); }}\nint main(void) {{ return f(1, 2); }}"), "E-TYPE");
    }
    rejects(&format!("{va}int f(int n, ...) {{ int x; return *__builtin_va_arg(&x, (int *)0); }}\nint main(void) {{ return f(1, 2); }}"), "E-TYPE");
    warns(&format!("{va}int f(int n, int m, ...) {{ va_list a; va_start(a, n); return va_arg(a, int); }}\nint main(void) {{ return f(1, 2, 3); }}"), "W-VA");
    // a pointer to const among variable arguments that va_arg takes as a data pointer: refused when it is known to be in
    // program memory and the function takes no pointer to const; warned about otherwise; silent when nothing reads one
    let data = format!("{va}char f(int n, ...) {{ va_list a; char *p; va_start(a, n); p = va_arg(a, char *); return *p; }}\n");
    // a literal is `char[]` in C: it gets a copy in RAM, with no diagnostic, also when the list is handed on
    let quiet = |src: String| {
        let o = build(&src);
        assert!(o.program.is_some() && o.errors == 0 && !o.codes.contains(&"W-PTR-QUAL"), "{src}\n{}", o.report);
    };
    quiet(format!("{data}volatile int x; int main(void) {{ return f(0, \"abc\") + f(0, \"abc\" + 1) + f(0, x ? \"a\" : \"b\"); }}"));
    quiet(format!("{va}char g(va_list *a) {{ return *va_arg(*a, char *); }} char f(int n, ...) {{ va_list a; va_start(a, n); return g(&a); }}\nint main(void) {{ return f(0, \"abc\"); }}"));
    rejects(&format!("{data}int main(void) {{ return f(0, __func__); }}"), "E-TYPE");
    rejects(&format!("{data}static const char t[] = \"abc\";\nint main(void) {{ return f(0, t); }}"), "E-TYPE");
    warns(&format!("{data}char b[2]; int main(void) {{ const char *c = b; return f(0, c); }}"), "W-PTR-QUAL");
    warns(
        &format!("{va}char f(int n, ...) {{ va_list a; char *p; const char *q; va_start(a, n); p = va_arg(a, char *); q = va_arg(a, const char *); return *p + *q; }}\nstatic const char t[] = \"abc\"; char b[2]; int main(void) {{ return f(0, b, t); }}"),
        "W-PTR-QUAL",
    );
    let o = build(&format!("{data}char b[2]; int main(void) {{ return f(0, b); }}"));
    assert!(o.program.is_some() && o.errors == 0 && !o.codes.contains(&"W-PTR-QUAL"), "{}", o.report);
    let o = build(&format!("{va}char f(int n, ...) {{ va_list a; const char *p; va_start(a, n); p = va_arg(a, const char *); return *p; }}\nint main(void) {{ return f(0, \"abc\"); }}"));
    assert!(o.program.is_some() && o.errors == 0 && !o.codes.contains(&"W-PTR-QUAL"), "{}", o.report);
    // a va_list handed to a function that reads a data pointer from it: a `const` object is warned about (that function may
    // read other lists), a literal is copied
    let handed = format!("{va}char vf(va_list ap) {{ char *p = va_arg(ap, char *); return *p; }}\nchar f(int n, ...) {{ va_list a; char c; va_start(a, n); c = vf(a); va_end(a); return c; }}\n");
    warns(&format!("{handed}static const char t[] = \"abc\";\nint main(void) {{ return f(0, t); }}"), "W-PTR-QUAL");
    quiet(format!("{handed}int main(void) {{ return f(0, \"abc\"); }}"));
    // another variadic function reading its own list does not make a literal be copied; one that is handed the list does
    let copies = |src: String| {
        let o = build(&src);
        let p = o.program.unwrap_or_else(|| panic!("{src}\n{}", o.report));
        p.vars.iter().filter(|v| v.asm.starts_with("C_STRRAM")).count()
    };
    let own = format!("{va}int *get(int n, ...) {{ va_list a; va_start(a, n); return va_arg(a, int *); }}\nint f(int n, ...) {{ va_list a; int v; va_start(a, n); return *va_arg(a, const char *) + (get(1, &v) != 0); }}\nint main(void) {{ return f(0, \"abc\"); }}");
    assert_eq!(copies(own), 0);
    let to_variadic = format!("{va}char g(va_list *p, ...) {{ return *va_arg(*p, char *); }}\nchar f(int n, ...) {{ va_list a; va_start(a, n); return g(&a); }}\nint main(void) {{ return f(0, \"abc\"); }}");
    assert_eq!(copies(to_variadic), 1);
    // a literal through ?: with an arm that is a `const` object is not copied
    warns(&format!("{data}static const char t[] = \"abc\"; volatile int x; int main(void) {{ return f(0, x ? t : \"de\"); }}"), "W-PTR-QUAL");
    // inside sizeof the call is not made, and is not checked
    let o = build(&format!("{data}int main(void) {{ return (int)sizeof(f(0, \"abc\")); }}"));
    assert!(o.program.is_some() && o.errors == 0 && !o.codes.contains(&"W-PTR-QUAL"), "{}", o.report);
    // a warning of a variable argument is given once
    let once = build(&format!("{va}int f(int n, ...) {{ return n; }}\nint main(void) {{ int x = 1; return f(1, x << 20); }}"));
    assert_eq!(once.codes.iter().filter(|c| **c == "W-SHIFT").count(), 1, "{}", once.report);
}

#[test]
fn constraints_the_conformance_check_found_unchecked() {
    rejects(&main_of("register int r = 0; int *p = &r;"), "E-LVALUE");
    rejects(&main_of("register struct { int a; } s; int *p = &s.a;"), "E-LVALUE");
    rejects("int f(register int r) { return *&r; } int main(void) { return f(1); }", "E-LVALUE");
    rejects("register int r; int main(void) { return 0; }", "E-DECL");
    accepts(&main_of("register int r = 1; return r;"));
    for body in [
        "int n = 3; goto l; { int a[n]; l: a[0] = 0; }",
        "int n = 3; { int a[n]; a[0] = 0; l: ; } goto l;",
        "int n = 3; switch (n) { int a[n]; case 3: a[0] = 1; }",
    ] {
        rejects(&main_of(body), "E-VLA");
    }
    accepts(&main_of("int n = 3, i = 0; { int a[n]; l: a[0] = i; if (i++ < 2) goto l; if (i) goto out; } out: ;"));
    accepts(&main_of("int n = 3, i = 0; again: ; int a[n]; a[0] = i; if (i++ < 2) goto again;"));
    accepts(&main_of("int n = 3; switch (n) { case 3: { int a[n]; a[0] = 1; } break; default: break; }"));
    for lit in ["1lL", "1Ll", "1uLl"] {
        rejects(&main_of(&format!("long long v = {lit};")), "E-SYNTAX");
    }
    rejects("struct s { int a; _Static_assert(0, \"no\"); }; int main(void) { return 0; }", "E-STATIC-ASSERT");
    rejects("int main(void) { return 0; } const char *n = __func__;", "E-DECL");
    rejects("char s[2] = {\"abc\"}; int main(void) { return 0; }", "E-INIT");
}

/// A `putch` that conflicts with the header's is reported, whatever its parameters, and `printf` is not lowered to it.
#[test]
fn a_conflicting_putch_is_an_error() {
    for putch in ["void putch(void) {}", "void putch() {}"] {
        rejects(&format!("{putch}\n#include <stdio.h>\nint main(void) {{ printf(\"%d\", 1); return 0; }}"), "E-REDECL");
    }
}

#[test]
fn stdio_alone_needs_no_putch() {
    accepts("#include <stdio.h>\nint main(void) { return 0; }");
    for body in ["puts(\"a\");", "putchar('a');", "printf(\"a\");", "void (*p)(char) = putch; p(1);"] {
        rejects(&format!("#include <stdio.h>\nint main(void) {{ {body} return 0; }}"), "E-UNDEF");
    }
    rejects("#include <stdio.h>\nint (*p)(const char *) = puts; int main(void) { return p(\"a\"); }", "E-UNDEF");
    rejects("#include <stdio.h>\nvoid unused(void) { puts(\"a\"); } int main(void) { return 0; }", "E-UNDEF");
    // sprintf writes to its buffer, never to putch; printf beside it still needs putch
    accepts("#include <stdio.h>\nchar b[8];\nint main(void) { return sprintf(b, \"%d\", 5); }");
    rejects("#include <stdio.h>\nchar b[8];\nint main(void) { printf(\"x\"); return sprintf(b, \"%d\", 5); }", "E-UNDEF");
    rejects("#include <stdio.h>\nchar b[8];\nint main(void) { putchar('x'); return sprintf(b, \"%d\", 5); }", "E-UNDEF");
}

#[test]
fn a_byte_order_mark_is_passed_over() {
    accepts("\u{feff}int main(void) { return 0; }");
}

#[test]
fn a_variable_length_array_is_not_reached_from_an_interrupt() {
    let array = "#include <cpic.h>\n#include <stdio.h>\nvoid f(void) { int n = 3; int a[n]; a[0] = 1; }\n";
    for q in [
        "void putch(char c) {} void __interrupt() isr(void) { f(); }",
        "void putch(char c) {} void (*volatile p)(void) = f; void __interrupt() isr(void) { p(); }",
        "void putch(char c) { f(); } void __interrupt() isr(void) { printf(\"x\"); }",
    ] {
        rejects(&format!("{array}{q}\nint main(void) {{ return 0; }}"), "E-VLA");
    }
}

#[test]
fn a_call_that_is_not_evaluated_is_no_call() {
    // through a pointer, in `sizeof` and in the controlling expression of `_Generic`
    for q in ["sizeof((q(), 1))", "_Generic((q(), 1), int: 1)"] {
        accepts(&format!(
            "void f(void) {{ int n = 3; int a[n]; a[0] = 1; }} void (*volatile q)(void) = f;\nvoid __interrupt() isr(void) {{ volatile int s = {q}; }}\nint main(void) {{ f(); return 0; }}"
        ));
    }
    accepts("#include <stdio.h>\nint main(void) { return sizeof((putchar(1), 1)); }");
}

#[test]
fn storage_classes_addresses_of_literals_and_trigraph_warnings() {
    for q in ["register void f(void) {}", "auto void f(void) {}", "auto int x;"] {
        rejects(&format!("{q}\nint main(void) {{ return 0; }}"), "E-DECL");
    }
    accepts("const char (*p)[3] = &\"ab\"; _Static_assert(sizeof *&\"ab\" == 3, \"\"); int main(void) { return (*p)[1] + sizeof *&__func__; }");
    warns("const char *s = \"what??!\"; int main(void) { return 0; }", "W-TRIGRAPH");
    warns("// why??/\nint x;\nint main(void) { return 0; }", "W-TRIGRAPH");
    let quiet = build("??=define A 1\nconst char *s = \"?\\?!\"; int main(void) { return A; }");
    assert!(!quiet.codes.contains(&"W-TRIGRAPH"), "{}", quiet.report);
    accepts("#include <stdint.h>\n_Static_assert(_Generic(WINT_MIN, unsigned: 1, default: 0), \"\"); int main(void) { return 0; }");
}

#[test]
fn a_pointer_to_a_const_array_keeps_the_const() {
    let o = build("const int a[3] = {1, 2, 3}; int main(void) { const int (*p)[3] = &a; return (*p)[1]; }");
    assert!(o.errors == 0 && o.codes.is_empty(), "{}", o.report);
    rejects("const int a[3] = {1}; int main(void) { const int (*p)[3] = &a; (*p)[0] = 2; return 0; }", "E-LVALUE");
}

/// An integer argument wider than its `printf` conversion is printed cut short; a `float` given to `%d` is converted.
#[test]
fn printf_argument_wider_than_its_conversion_warns() {
    let pre = "#include <stdio.h>\nvoid putch(char c) { (void)c; }\n";
    warns(&format!("{pre}{}", main_of("long v = 1; printf(\"%d\", v);")), "W-PRINTF");
    warns(&format!("{pre}{}", main_of("long long v = 1; printf(\"%lu\", v);")), "W-PRINTF");
    warns(&format!("{pre}{}", main_of("float v = 1; printf(\"%x\", v);")), "W-PRINTF");
    // `%hhd` takes an int and prints its low 8 bits: the message says so, and names the conversion as written
    let o = build(&format!("{pre}{}", main_of("long v = 1; printf(\"%hhd\", v);")));
    assert!(o.report.contains("'%hhd' takes 16 bits") && o.report.contains("cut to 8 bits"), "{}", o.report);
    // `h` and `l` together mean nothing
    for f in ["%hld", "%lhd", "%hhld", "%hlld"] {
        rejects(&format!("{pre}{}", main_of(&format!("long v = 1; printf(\"{f}\", v);"))), "E-PRINTF");
    }
    let ok = build(&format!("{pre}{}", main_of("long v = 1; unsigned char c = 2; printf(\"%ld %d %hhu %lld\", v, c, c, 1LL);")));
    assert!(ok.program.is_some() && !ok.codes.contains(&"W-PRINTF"), "{:?}\n{}", ok.codes, ok.report);
}

/// A declaration with `__at` that is refused is one error: the uses of its name after it are not reported as undeclared.
#[test]
fn a_refused_at_declaration_is_one_error() {
    for (decl, code) in [
        ("int t[2] __at(0x1000000);", "E-CONST"),
        ("static int t[2] __at(0x100);", "E-DECL"),
        ("const int t[2] __at(0x400000);", "E-CONST"),
        // the last byte is past the end of program memory, though the first is not
        ("extern const unsigned char t[16] __at(0x3FFFF8);", "E-CONST"),
        // data memory ends at 0xFFF on the PIC18F27Q10: the array would run past it
        ("volatile unsigned char t[16] __at(0xFF8);", "E-CONST"),
        // a `const` object in program memory names what is there: a later definition cannot give it a value
        ("extern const int t[2] __at(0x200000);\nconst int t[2] = { 1, 2 };", "E-DECL"),
    ] {
        let o = rejects(&format!("{decl}\nint main(void) {{ return t[1]; }}"), code);
        assert_eq!(o.codes.len(), 1, "{decl}: {:?}\n{}", o.codes, o.report);
    }
    accepts("extern const unsigned char t[8] __at(0x3FFFF8);\nint main(void) { return t[7]; }");
    // such an array keeps its type for `sizeof`, and its name, or its address, initialises a static pointer
    accepts(
        "extern const unsigned char t[4] __at(0x200000);\n_Static_assert(sizeof t == 4, \"array\");\n\
         static const unsigned char *p = t, *q = t + 2, *r = &t[1];\nint main(void) { return *p + *q + *r; }",
    );
    // a typedef of the name is not replaced by an object in program memory
    rejects("typedef int t;\nextern const int t __at(0x300000);\nint main(void) { return 0; }", "E-REDECL");
}

/// A delay by a count known only at run time needs a whole number of instruction cycles per unit at `_XTAL_FREQ`: refused at
/// the call, with its place, when it does not have one.
#[test]
fn a_variable_delay_needs_whole_cycles() {
    let prog = |hz: &str, call: &str| format!("#include <cpic.h>\n#define _XTAL_FREQ {hz}\nvolatile unsigned char n = 5;\nint main(void) {{ {call}; return 0; }}");
    rejects(&prog("1000000", "__delay_us(n)"), "E-DELAY");
    rejects(&prog("1000000", "__delay_ms(n)").replace("1000000", "1000002"), "E-DELAY");
    accepts(&prog("1000000", "__delay_ms(n)"));
    accepts(&prog("1000000", "__delay_us(3)"));
    accepts(&prog("64000000", "__delay_us(n)"));
}

/// A function pointer is one byte holding the function's number, 0 being null: the address of at most 255 functions may be
/// taken, and a 256th is refused rather than numbered 0.
#[test]
fn at_most_255_functions_have_their_address_taken() {
    let prog = |n: usize| {
        let mut s = String::new();
        for i in 0..n {
            s.push_str(&format!("static void f{i}(void) {{}}\n"));
        }
        s.push_str(&format!("void (*const t[{n}])(void) = {{"));
        for i in 0..n {
            s.push_str(&format!("f{i}, "));
        }
        s.push_str("};\nvolatile unsigned char k;\nint main(void) { t[k](); return 0; }\n");
        s
    };
    accepts(&prog(255));
    let o = rejects(&prog(256), "E-UNSUPPORTED");
    assert!(o.report.contains("more than 255 functions"), "{}", o.report);
}

/// A structure used as a number is refused with a message that says what a structure can do, all of which works.
#[test]
fn a_structure_used_as_a_number_is_explained() {
    let o = rejects("struct S { int v; } a; volatile int k;\nint main(void) { k = a + 1; return 0; }\n", "E-TYPE");
    assert!(o.report.contains("is not a number or a pointer"), "{}", o.report);
    assert!(!o.report.contains("M4"), "{}", o.report);
    accepts(
        "struct S { int v; } a, b, x; volatile int k;\nvoid f(struct S s) { (void)s; }\nstruct S g(void) { return a; }\n\
         int main(void) { x = (a = b); x = k ? a : b; f(a); x = g(); return a.v; }\n",
    );
}

#[test]
fn qualifiers_that_place_objects() {
    accepts("__near int a; int __far b; __bank(2) char c; char * __near p; int main(void) { __near int d = 1; return d; }");
    for q in ["int x __section(\"a\");", "int __section(\"a\") x;", "void __section(\"a\") f(void) {}"] {
        let report = build(&format!("{q}\nint main(void) {{ return 0; }}")).report;
        assert!(report.contains("W-SECTION"), "{q}: {report}");
    }
    let report = build("__persistent int x = 3; int main(void) { return x; }").report;
    assert!(report.contains("W-PERSISTENT"), "{report}");
    accepts("extern __persistent int x; __persistent int x; int main(void) { static __persistent char c; return x + c; }");
    for q in [
        "int main(void) { __persistent int x; x = 1; return x; }",
        "typedef __persistent int t; int main(void) { return 0; }",
        "__persistent void f(void) {} int main(void) { return 0; }",
        "void f(__persistent int a) {} int main(void) { return 0; }",
        "struct s { __persistent int a; }; int main(void) { return 0; }",
    ] {
        errors(q, &["E-DECL"]);
    }
    errors("int main(void) { return (__persistent int)1; }", &["E-SYNTAX"]);
}

#[test]
fn the_address_of_a_local_is_not_passed_round_a_recursion() {
    const END: &str = "int main(void) { return f(3, 0); }";
    // the next level has its own `x` at the same address
    for body in [
        "int f(int n, int *y) { int x = n; if (!n) return *y; return f(n - 1, &x); }",
        "int f(int n, int *y) { int a[2]; int *p = a + 1; a[1] = n; if (!n) return *y; return f(n - 1, p); }",
        "int f(int n, const int *y) { int x = n; if (!n) return *y; return f(n - 1, &x); }",
        "int g; int f(int n, int *y) { int x = n; if (!n) return *y; return f(n - 1, n & 1 ? &x : &g); }",
        "int f(int n, int *y) { if (!n) return *y; return f(n - 1, &(int){n}); }",
        "int *id(int *p) { return p; } int f(int n, int *y) { int x = n; if (!n) return *y; return f(n - 1, id(&x)); }",
        "int f(int n, int *y); int h(int *y) { return f(*y - 1, y); } int f(int n, int *y) { int x = n; return n ? h(&x) : *y; }",
        "int f(int n, int *y); int (*fp)(int, int *) = f; int f(int n, int *y) { int x = n; return n ? fp(n - 1, &x) : *y; }",
    ] {
        rejects(&format!("{body} {END}"), "E-UNSUPPORTED");
    }
    // in a member of a structure, small (passed as one value) and large (copied)
    for pad in ["int k;", "int k[6];"] {
        rejects(
            &format!("struct s {{ {pad} int *p; }}; int f(int n, struct s v) {{ int x = n; struct s w, z; if (!n) return *v.p; w = v; w.p = &x; z = w; return f(n - 1, z); }} int main(void) {{ struct s v = {{0}}; return f(3, v); }}"),
            "E-UNSUPPORTED",
        );
    }
    // stored where the next level can find it, by the function or by one it calls
    for body in [
        "int *g; int f(int n) { int x = n; if (!n) return *g; g = &x; return f(n - 1); }",
        "int f(int n) { static int *s; int x = n; if (!n) return *s; s = &x; return f(n - 1); }",
        "int *g[2]; int f(int n) { int x = n; if (!n) return *g[1]; g[n & 1] = &x; return f(n - 1); }",
        "struct s { int *p; } g; int f(int n) { int x = n; struct s w; if (!n) return *g.p; w.p = &x; g = w; return f(n - 1); }",
        "int *g; void put(int **to) { *to = g; } int f(int n) { int x = n; int *p = &x; int **pp = &g; if (!n) return *g; *pp = p; return f(n - 1); }",
        "int *g; void keep(int *p) { g = p; } int f(int n) { int x = n; if (!n) return *g; keep(&x); return f(n - 1); }",
        "int *g; void keep(int *p) { int *q = p + 0; g = q; } void via(int *p) { keep(p); } int f(int n) { int x = n; if (!n) return *g; via(&x); return f(n - 1); }",
        "void set(int **to, int *p) { *to = p; } int f(int n, int *y) { int x = n; int *q = y; if (!n) return *y; set(&q, &x); return f(n - 1, q); }",
        "int *g; void keep(int **pp) { g = *pp; } int f(int n) { int x = n; int *p = &x; if (!n) return *g; keep(&p); return f(n - 1); }",
        "struct s { int *p; int k[6]; }; struct s wrap(int *p) { struct s w; w.p = p; return w; } int f(int n, int *y) { int x = n; struct s w; if (!n) return *y; w = wrap(&x); return f(n - 1, w.p); }",
        "struct s { int *p; }; struct s wrap(int *p) { struct s w; w.p = p; return w; } int f(int n, int *y) { int x = n; struct s w; if (!n) return *y; w = wrap(&x); return f(n - 1, w.p); }",
        // the callee reaches what it was given through the address of one of its own locals
        "struct s { int *p; }; int *g; void save(struct s *s) { g = s->p; } void k(int *p) { struct s s; s.p = p; save(&s); } int f(int n) { int x = n; if (!n) return *g; k(&x); return f(n - 1); }",
        "int *g; void k(int *p) { int *q = p, **qq = &q; g = *qq; } int f(int n) { int x = n; if (!n) return *g; k(&x); return f(n - 1); }",
        // the second of two objects a pointer may point to
        "int *g, v; void keep(int **pp) { g = *pp; } int f(int n) { int x = n; int *a = &v, *b = &x; int **pp = &a; if (n & 1) pp = &b; if (!n) return *g; keep(pp); return f(n - 1); }",
        // behind any number of pointers, returned from behind one, a variable argument, a parameter's own address
        "int *g; void k(int ***ppp) { g = **ppp; } int f(int n) { int x = n; int *p = &x; int **pp = &p; if (!n) return *g; k(&pp); return f(n - 1); }",
        "int *g; void k(int ****q) { g = ***q; } int f(int n) { int x = n; int *p = &x; int **pp = &p; int ***ppp = &pp; if (!n) return *g; k(&ppp); return f(n - 1); }",
        "struct n { struct n *next; int *v; }; int *g; void walk(struct n *h) { while (h->next) h = h->next; g = h->v; } int f(int n) { int x = n; struct n a, b, c; a.next = &b; b.next = &c; c.next = 0; c.v = &x; if (!n) return *g; walk(&a); return f(n - 1); }",
        "int *g; void k(const int * const * const *q) { g = (int *)**q; } int f(int n) { int x = n; int *p = &x; int **pp = &p; if (!n) return *g; k((const int * const * const *)&pp); return f(n - 1); }",
        "int *g; int *get(int **pp) { return *pp; } void k(int *p) { int *t = p; g = get(&t); } int f(int n) { int x = n; if (!n) return *g; k(&x); return f(n - 1); }",
        "#include <stdarg.h>\nint *g; void k(int n, ...) { va_list ap; va_start(ap, n); g = va_arg(ap, int *); va_end(ap); } int f(int n) { int x = n; if (!n) return *g; k(1, &x); return f(n - 1); }",
        "struct s { int *p; int k[6]; }; int *g; void k(struct s v) { struct s *ps = &v; g = ps->p; } int f(int n) { int x = n; struct s w; w.p = &x; if (!n) return *g; k(w); return f(n - 1); }",
        "int *g; void deep(int ***q) { g = **q; } void mid(int ***q) { deep(q); } int f(int n) { int x = n; int *p = &x; int **pp = &p; if (!n) return *g; mid(&pp); return f(n - 1); }",
        // a structure copied from behind a pointer
        "struct s { int *p; int k[6]; }; int f(int n, int *y) { int x = n; struct s a, b, *pa = &a; a.p = &x; if (!n) return *y; b = *pa; return f(n - 1, b.p); }",
        "struct s { int *p; int k[6]; }; int *g; void k(struct s *ps) { struct s t = *ps; g = t.p; } int f(int n) { int x = n; struct s w; w.p = &x; if (!n) return *g; k(&w); return f(n - 1); }",
        "struct s { int *p; int k[6]; }; struct s get(struct s *v) { struct s t = *v; return t; } int f(int n, int *y) { int x = n; struct s w, r; w.p = &x; if (!n) return *y; r = get(&w); return f(n - 1, r.p); }",
        "int f(int n, int *y) { int x = n; int *p = &x; int **pp = &p; if (!n) return *y; return f(n - 1, *pp); }",
    ] {
        rejects(&format!("{body} int main(void) {{ return f(3{}); }}", if body.contains("f(int n, int *y)") { ", 0" } else { "" }), "E-UNSUPPORTED");
    }
    // the pointer stays in its own level, or goes to a function that does not come back, or is not what is passed
    for body in [
        "void set(int *p) { *p = 1; } int f(int n, int *y) { int x; set(&x); return n ? x + f(n - 1, y) : x; }",
        "int f(int n, int *y) { int x = n; int *p = &x; int r = n ? f(n - 1, y) : 0; return r + *p; }",
        "int f(int n, int *y) { static int s; int g = n; if (!n) return *y + g; return f(n - 1, &s); }",
        "int f(int n, int *y) { int a[3]; int *p = a; a[0] = n; return n ? f(*p - 1, y) + f(a[0] - 1, y) : 0; }",
        "int f(int n, int *y) { char b[4]; char *e = b + 3; return n ? f((int)(e - b) - 3, y) : 0; }",
        "struct s { int k; int *p; }; int f(int n, int *y) { int x = n; struct s w; w.k = n - 1; w.p = &x; return n ? f(w.k, y) + *w.p : 0; }",
        "int sum(int *p, int n) { return n ? *p + sum(p, n - 1) : 0; } int f(int n, int *y) { int x = n; return n ? sum(&x, 2) + f(n - 1, y) : 0; }",
        // a 64-bit result is written through a hidden address, which is not one of these, used or not
        "long long g(int n) { if (n) g(n - 1); return n; } int f(int n, int *y) { return (int)g(n); }",
        // a structure assigned to a parameter is not passed anywhere by that
        "int g; struct s { int *p; int k[6]; }; int h(int n, struct s v) { int x = n; struct s w = v; w.p = &x; v = w; *v.p += 1; struct s other = {&g}; return n ? h(n - 1, other) : x; } int f(int n, int *y) { struct s v = {&g}; return h(n, v); }",
        // the library's conversions and `sprintf` are done with a pointer when they return
        "#include <stdio.h>\n#include <stdlib.h>\nint f(int n, int *y) { char b[8]; if (!n) return *y; sprintf(b, \"%d\", n); return atoi(b) + (int)atol(b) + f(n - 1, y); }",
        // pointers followed any distance without keeping what is at the end
        "int g; void k(int **q) { g = **q; **q = g + 1; } void k3(int ***q) { ***q = 7; } int f(int n, int *y) { int x = n; int *p = &x; int **pp = &p; k(pp); k3(&pp); return n ? f(n - 1, y) + g : g; }",
        // callees that only use what they are given, and an object whose value (not address) is stored
        "int g; void set(int *p) { *p = 1; } void get(const int *p) { g = *p; } void both(int *p) { set(p); get(p); } int f(int n, int *y) { int x = n; both(&x); g = x; return n ? f(n - 1, y) : g; }",
        "int *g; int v; void keep(int *p) { g = p; } int f(int n, int *y) { int x = n; keep(&v); return n ? f(n - 1, y) + x : x; }",
    ] {
        accepts(&format!("{body} {END}"));
    }
}

/// An ordinary identifier has one meaning in a scope: only a typedef may be repeated, and only for the same type
/// (C11 6.7p3).
#[test]
fn redeclared_names_are_refused() {
    for src in [
        "typedef int t; typedef long t;",
        "typedef int t; typedef const int t;",
        "typedef int *t; typedef const int *t;",
        "typedef int t[]; typedef int t[3];",
        "typedef struct { int a; } t; typedef struct { int a; } t;",
        "int t; typedef int t;",
        "extern int t[]; typedef int t;",
        "void t(void); typedef int t;",
        "enum { t }; typedef int t;",
        "enum { t }; int t;",
        "enum { t }; extern int t;",
        "enum { t }; int t __at(0x500);",
        "enum { t }; __bit t;",
        "void f(int a, int a) { (void)a; }",
        "void f(int a, int a);",
    ] {
        let o = rejects(&format!("{src}\nint main(void) {{ return 0; }}"), "E-REDECL");
        assert_eq!(o.codes.len(), 1, "{src}: {:?}\n{}", o.codes, o.report);
    }
    for body in ["typedef int t; typedef char t;", "int t; typedef int t;"] {
        rejects(&main_of(body), "E-REDECL");
    }
    rejects("void f(int t) { typedef int t; } int main(void) { return 0; }", "E-REDECL");
    // `extern` and a function declaration give a name linkage: the block cannot also have it without (C99 6.7p3)
    for src in [
        "int main(void) { int t = 3; extern int t; return t; } int t = 7;",
        "int main(void) { static int t; extern int t; return t; } int t;",
        "int main(void) { int t; void t(void); return 0; }",
        "int main(void) { enum { t }; void t(void); return 0; }",
        "int main(void) { typedef int t; void t(void); return 0; }",
        "void f(int t) { extern int t; } int main(void) { return 0; }",
        "void f(int t) { void t(void); } int main(void) { return 0; }",
        "int main(void) { int t; extern __bit t; return 0; }",
        // two `__bit` objects share a byte
        "__bit t; int main(void) { static __bit t; extern __bit t; return t; }",
    ] {
        let o = rejects(src, "E-REDECL");
        assert_eq!(o.codes.len(), 1, "{src}: {:?}\n{}", o.codes, o.report);
    }
    // C99 6.7.8p5, 6.7.1p5
    for src in [
        "enum { t = 5 }; int main(void) { extern int t = 1; return t; }",
        "int main(void) { extern int u = 1; return u; }",
        "enum { f }; int main(void) { static void f(void); return 0; }",
        "int main(void) { static void g(void); return 0; }",
    ] {
        rejects(src, "E-DECL");
    }
    // declarations with linkage repeat, and an inner block's `extern` reaches past an outer block's own object
    accepts(
        "int t = 7; void g(void) {} extern const int c[2]; extern __bit b;\n\
         int main(void) { extern int t; extern int t; void g(void); void g(void); extern __bit b; extern __bit b;\n\
         extern const int c[2]; extern const int c[2]; { int t = 1; (void)t; { extern int t; return t - 7 + c[0] + b; } } }\n\
         const int c[2] = { 0, 1 }; __bit b;",
    );
    accepts(
        "typedef int t; typedef int t; struct s; typedef struct s u; typedef struct s u;\n\
         typedef int (*p)(int); typedef int (*p)(int x);\n\
         int main(void) { typedef char t; typedef char t; t x = 1; return x; }",
    );
}

#[test]
fn c23_small_changes() {
    let c23 = |src: &str| build_with(src, |o| o.std = Std::C23);
    let ok = |src: &str| {
        let o = c23(src);
        assert!(o.program.is_some(), "{src}\n{}", o.report);
    };
    let no = |src: &str| assert!(c23(src).program.is_none(), "{src}");
    // deprecated and nodiscard
    let w = |src: &str, code: &str, n: usize| {
        let o = c23(src);
        assert!(o.program.is_some(), "{src}\n{}", o.report);
        assert_eq!(o.codes.iter().filter(|c| **c == code).count(), n, "{src}\n{}", o.report);
    };
    w("[[deprecated]] int f(void); int f(void) { return 0; } int main(void) { return f(); }", "W-DEPRECATED", 1);
    w("[[deprecated(\"use g\")]] int v; int main(void) { return v + v; }", "W-DEPRECATED", 2);
    w("int v [[deprecated]]; int main(void) { return v; }", "W-DEPRECATED", 1);
    w("[[deprecated]] int f(void); int f(void) { return 0; } int main(void) { return f(); }", "W-DEPRECATED", 1);
    w("[[deprecated]] int f(void) { return 0; } int main(void) { return 0; }", "W-DEPRECATED", 0);
    w("[[nodiscard]] int f(void) { return 1; } int main(void) { f(); return 0; }", "W-NODISCARD", 1);
    w("[[nodiscard(\"why\")]] int f(void) { return 1; } int main(void) { (void)f(); int x = f(); return x + f(); }", "W-NODISCARD", 0);
    w("int f [[nodiscard]] (void) { return 1; } int main(void) { f(); f(); return 0; }", "W-NODISCARD", 2);
    w("[[deprecated]] int a; int b; int main(void) { return b; }", "W-DEPRECATED", 0);
    w("enum [[deprecated]] E { A }; enum E x; int main(void) { return x; }", "W-DEPRECATED", 0);
    w("[[maybe_unused]] int f(void) { return 0; } [[fallthrough]] int g; int main(void) { return f(); }", "W-NODISCARD", 0);
    // _BitInt
    ok("_BitInt(7) a; unsigned _BitInt(1) b; signed _BitInt(2) c; _BitInt(32) d; static_assert(sizeof(a) == 1 && sizeof(_BitInt(12)) == 2 && sizeof(_BitInt(20)) == 3 && sizeof(d) == 4); int main(void) { return 0; }");
    ok("typedef unsigned _BitInt(3) u3; static_assert(sizeof(u3) == 1); int main(void) { u3 x = 7; x++; return x; }");
    ok("static_assert(5wb == 5 && sizeof(5wb) == 1 && sizeof(300uwb) == 2 && 0x1FFuwb == 511 && 0b101wb == 5); int main(void) { return 0; }");
    ok("static_assert(_Generic(1wb + 1wb, _BitInt(2): 1, default: 0) && _Generic((unsigned _BitInt(3))1 + 1, int: 1, default: 0)); int main(void) { return 0; }");
    ok("constexpr unsigned _BitInt(4) m = 15; int a[m]; int main(void) { return 0; }");
    ok("int main(void) { unsigned _BitInt(2) i = 1; char s[4] = \"abc\"; switch (i) { case 1: return s[i] - 'b'; } return 0; }");
    no("_BitInt(1) a; int main(void) { return 0; }");
    no("unsigned _BitInt(0) a; int main(void) { return 0; }");
    assert!(c23("_BitInt(33) a; int main(void) { return 0; }").codes.contains(&"E-UNSUPPORTED"));
    no("short _BitInt(3) a; int main(void) { return 0; }");
    no("long unsigned _BitInt(3) a; int main(void) { return 0; }");
    ok("struct s { _BitInt(5) f : 3; }; int main(void) { return 0; }");
    no("struct s { _BitInt(5) f : 6; }; int main(void) { return 0; }");
    no("constexpr unsigned _BitInt(4) m = 16; int main(void) { return 0; }");
    no("int n = 3; _BitInt(n) a; int main(void) { return 0; }");
    no("int main(void) { return 5000000000wb; }");
    rejects("int main(void) { _BitInt(3) x; return 0; }", "E-SYNTAX");
    // constexpr
    ok("constexpr int n = 3; int a[n]; enum { E = n }; static_assert(n == 3); int main(void) { switch (3) { case n: return 0; } return 0; }");
    ok("constexpr double d = 1.5; constexpr float f = 16777216; constexpr unsigned char c = 'a'; constexpr bool b = 1; int main(void) { return 0; }");
    ok("int main(void) { constexpr int k = 2; static constexpr int s = k + 1; register constexpr int r = 1; const int *p = &k; return k + s + r + *p - 7; }");
    ok("constexpr auto q = 2L; static_assert(sizeof(q) == 4); int main(void) { return 0; }");
    no("constexpr unsigned char c = 256; int main(void) { return 0; }");
    no("constexpr unsigned c = -1; int main(void) { return 0; }");
    no("constexpr unsigned u = 3.5; int main(void) { return 0; }");
    no("constexpr float f = 16777217; int main(void) { return 0; }");
    no("constexpr bool b = 2; int main(void) { return 0; }");
    no("constexpr int n; int main(void) { return 0; }");
    no("int g; constexpr int n = g; int main(void) { return 0; }");
    no("constexpr volatile int n = 1; int main(void) { return 0; }");
    no("constexpr int n = 1; int main(void) { n = 2; return 0; }");
    no("constexpr int *p = (int *)4; int main(void) { return 0; }");
    ok("constexpr int a[2] = {1, 2}; constexpr char s[4] = \"abc\"; struct p { int x, y; }; constexpr struct p q = {.y = 2}; int z[q.y]; int main(void) { return a[1] + s[0] + q.x; }");
    ok("struct p { int x; unsigned b : 3; }; constexpr struct p q = {1, 7}; int main(void) { return q.x; }");
    no("constexpr int a[2] = {1, 2, 3}; int main(void) { return 0; }");
    no("constexpr unsigned char a[2] = {1, 256}; int main(void) { return 0; }");
    no("int g; constexpr int a[2] = {1, g}; int main(void) { return 0; }");
    no("struct p { int x; }; constexpr struct p q = {1.5}; int main(void) { return 0; }");
    no("struct p { unsigned b : 3; }; constexpr struct p q = {8}; int main(void) { return 0; }");
    no("constexpr int a[2]; int main(void) { return 0; }");
    no("constexpr int a[2] = {1, 2}; int main(void) { a[0] = 3; return 0; }");
    no("constexpr int a[2] = {1, 2}; int z[a[1]]; int main(void) { return 0; }");
    no("struct p { int x; }; constexpr struct p q = {1}; int main(void) { q.x = 2; return 0; }");
    no("extern constexpr int n = 1; int main(void) { return 0; }");
    no("int f(constexpr int x) { return x; } int main(void) { return 0; }");
    ok("int main(void) { const int *p = &(constexpr int){1}; return *p; }");
    ok("struct s { int a, b; }; const struct s *const p = &(constexpr struct s){ .b = 2 }; int main(void) { return p->b; }");
    ok("int main(void) { const char (*n)[4] = (constexpr char[2][4]){ \"ab\", \"cd\" }; return n[1][0]; }");
    ok("int main(void) { const int *a = (constexpr static int[]){1, 2}; return a[1] + sizeof((constexpr int){1}); }");
    no("int main(void) { const int *p = &(constexpr unsigned char){300}; return *p; }");
    no("int main(void) { const unsigned char *p = (constexpr unsigned char[]){1, 256}; return *p; }");
    no("int g; int main(void) { const int *p = (constexpr int[]){1, g}; return *p; }");
    no("struct s { int a; }; int main(void) { const struct s *p = &(constexpr struct s){ 1.5 }; return p->a; }");
    no("int main(void) { ((constexpr int[]){1, 2})[0] = 3; return 0; }");
    no("int main(void) { return (constexpr int)3; }");
    no("int main(void) { return sizeof(constexpr int); }");
    no("constexpr int a = (constexpr int)1; int main(void) { return 0; }");
    // enumerations with a type of their own
    // enumerations with a type of their own
    ok("enum e : unsigned char { A, B = 255 }; static_assert(sizeof(enum e) == 1 && sizeof(B) == 1, \"e\"); int main(void) { return 0; }");
    ok("enum f : long { A = -70000 }; static_assert(sizeof(A) == 4 && sizeof(enum f) == 4, \"f\"); int main(void) { return 0; }");
    ok("enum g : int; enum g : int { A }; enum g x; int main(void) { return x; }");
    ok("enum { A = 70000 }; static_assert(sizeof(A) == 4, \"wide\"); int main(void) { return 0; }");
    ok("struct s { enum e : short { A } m; unsigned b : 3; }; int main(void) { return 0; }");
    no("enum e : unsigned char { A = 256 }; int main(void) { return 0; }");
    no("enum e : unsigned char { A = -1 }; int main(void) { return 0; }");
    no("enum e : float { A }; int main(void) { return 0; }");
    no("enum e : int; enum e : long { A }; int main(void) { return 0; }");
    no("enum e : int { A }; enum e : int { B }; int main(void) { return 0; }");
    no("enum { A = 5000000000 }; int main(void) { return 0; }");
    rejects("enum e : int { A }; int main(void) { return 0; }", "E-SYNTAX");
    // auto
    ok("int main(void) { auto x = 1; auto y = x + 1L; static auto z = 2; const auto w = 3; return x + y + z + w - 8; }");
    ok("int main(void) { int a[2] = {0}; auto p = a; return *p; }");
    ok("static auto g = 4; int main(void) { return g - 4; }");
    ok("int main(void) { for (auto i = 0; i < 2; i++) { } return 0; }");
    no("int main(void) { auto x; return 0; }");
    no("int main(void) { auto x = {1}; return 0; }");
    no("int main(void) { auto *p = 0; return 0; }");
    ok("int main(void) { auto a = 1, b = 2, c = a + b; static_assert(sizeof(c) == 2); return c - 3; }");
    no("int main(void) { auto a = 1, b = 2.0f; return 0; }");
    no("int main(void) { auto a = 1, b = 2L; return 0; }");
    no("int main(void) { auto a = 1, b; return 0; }");
    no("int main(void) { auto a = 1, *b = 0; return 0; }");
    no("int f(auto x) { return 0; } int main(void) { return 0; }");
    no("int main(void) { const int c = 1; auto x = c; x = 1; c = 2; return 0; }");
    // the same tag defined again in an inner scope with the same members is the same type (6.2.7)
    ok("struct S { int a; char b; }; struct S g; struct S *o = &g; int main(void) { struct S { int a; char b; }; struct S l = {1, 2}; struct S *p = o; o = &l; return p->a + l.b; }");
    no("struct S { int a; char b; }; struct S *o; int main(void) { struct S { int a; int b; }; struct S l = {1, 2}; o = &l; return 0; }");
    no("struct S { int a; char b; }; struct S *o; int main(void) { struct S { int b; char a; }; struct S l = {1, 2}; o = &l; return 0; }");
    // `_BitInt` bit-fields
    ok("struct F { unsigned _BitInt(3) a : 3; _BitInt(12) b : 10; }; static_assert(sizeof(struct F) == 3); int main(void) { struct F f = {1, -2}; return f.a + f.b + 1; }");
    no("struct F { unsigned _BitInt(3) a : 4; }; int main(void) { return 0; }");
    no("struct F { _BitInt(3) a : -1; }; int main(void) { return 0; }");
    // auto is C23 only: C11 has no implicit int
    rejects("int main(void) { auto x = 1; return x; }", "E-SYNTAX");
    // typeof and typeof_unqual
    ok("int g; typeof(g) h; typeof(int[3]) a; typeof(&g) p = &g; typeof(g + 1L) w; static_assert(sizeof(w) == 4 && sizeof(a) == 6, \"t\"); int main(void) { return 0; }");
    ok("const int c = 1; typeof(c) d = 2; typeof_unqual(c) e; int main(void) { e = 1; return 0; }");
    no("const int c = 1; typeof(c) d = 2; int main(void) { d = 3; return 0; }");
    no("int main(void) { typeof(undeclared) x; return 0; }");
    ok("int f(int); typeof(f) g; int main(void) { return 0; }");
    ok("int main(void) { int n = 3; typeof(n++) m = 0; return n - 3 + m; }");
    // digit separators
    ok("static_assert(1'000 == 1000 && 0x1'F == 31 && 0b1'01 == 5 && 1'0.5'0 > 10.4 && 0'7 == 7, \"sep\"); int main(void) { return 0; }");
    ok("#if 1'000 != 1000\n#error\n#endif\nint main(void) { return 0; }");
    ok("#define S(x) #x\nstatic_assert(sizeof S(1'000) == 6, \"spelling kept\"); int main(void) { return 0; }");
    no("int main(void) { return 1'; }");
    no("int main(void) { return 1''0; }");
    rejects("int main(void) { return 1'0; }", "E-LEX");
    // `int f()` is `int f(void)`
    ok("int f() { return 1; } int main(void) { return f(); }");
    no("int f(); int main(void) { return f(1); }");
    rejects("int f(); int main(void) { return f(1); } int f(int a) { return a; }", "E-ARGS");
    ok("int f(); int main(void) { return f(); } int f(void) { return 0; }");
    // `static_assert` with no message
    ok("static_assert(1); int main(void) { static_assert(sizeof(int) == 2); return 0; }");
    // a label before a declaration
    ok("int main(void) { goto l; l: int x = 1; return x - 1; }");
    ok("int main(void) { int i = 0; again: static_assert(1, \"\"); i++; if (i < 2) goto again; return 0; }");
    rejects("int main(void) { l: int x = 1; return x; }", "E-SYNTAX");
    // nullptr is of type nullptr_t, a type of its own
    ok("#include <stddef.h>\nint g; int h(int *p) { return p == nullptr; } int main(void) { int *p = nullptr; void (*f)(void) = nullptr; const char *c = nullptr; nullptr_t n = nullptr; bool b = nullptr; static_assert(sizeof nullptr == sizeof(void *) && sizeof(nullptr_t) == sizeof(void *)); if (p != nullptr || nullptr != f || n || b || c || !(n == nullptr) || (p == n) != 1 || h(nullptr)==0) return 1; p = &g; p = n; return p == nullptr ? 1 : (p ? 0 : 2); }");
    ok("int *const q = nullptr; char *r[2] = { nullptr, 0 }; struct S { int *p; void (*f)(void); } s = { nullptr, nullptr }; int main(void) { return q != nullptr || r[0] || r[1] || s.p || s.f; }");
    ok("#include <stddef.h>\nnullptr_t f(void) { return nullptr; } int main(void) { int *p = 1 ? nullptr : (int *)0; int *q = 0 ? &*p : nullptr; nullptr_t n = 1 ? nullptr : f(); return (p || q || n) + (f() == nullptr ? 0 : 1); }");
    ok("#include <stddef.h>\nstatic_assert(_Generic(nullptr, nullptr_t: 1, void *: 2, int *: 3, default: 4) == 1); static_assert(_Generic((void *)0, nullptr_t: 1, void *: 2, default: 4) == 2); static_assert(_Generic((nullptr_t){0}, nullptr_t: 1, default: 0) == 1 || 1); int main(void) { return 0; }");
    ok("#include <stddef.h>\n#define K(S) _Generic((S), nullptr_t: 1, default: 2)\nint main(void) { int a[4]; static_assert(K(nullptr) == 1 && K(a) == 2 && K((char *)0) == 2); return 0; }");
    // comparing it with a pointer is no cause for a warning
    let quiet = c23("int main(void) { int *p = 0; return p == nullptr || nullptr != p; }");
    assert!(quiet.program.is_some() && !quiet.report.contains("warning"), "{}", quiet.report);
    no("#include <stddef.h>\nint main(void) { int x = 0; nullptr_t n = &x; return 0; }");
    no("#include <stddef.h>\nint main(void) { int x = 0; nullptr_t n = nullptr; n = &x; return 0; }");
    no("#include <stddef.h>\nint main(void) { nullptr_t n = 0; return 0; }");
    no("int main(void) { int x = nullptr; return x; }");
    no("int main(void) { return nullptr + 1; }");
    no("int main(void) { return *nullptr; }");
    // `(void *)0` is a null pointer constant for a function pointer too, in C11 as well
    accepts("#include <stddef.h>\nvoid (*f)(void) = NULL; int main(void) { f = (void *)0; return f == NULL; }");
    // u8'x': a char8_t, which is unsigned char
    ok("#include <uchar.h>\nstatic_assert(u8'a' == 97 && u8'\\xFF' == 255 && sizeof u8'a' == 1 && _Generic(u8'a', unsigned char: 1, default: 0) && _Generic(u8'a', char8_t: 1, default: 0), \"u8\"); int main(void) { return 0; }");
    ok("#if u8'a' != 97\n#error\n#endif\nint main(void) { unsigned char c = u8'z'; return c - 122; }");
    no("int main(void) { return u8'\\u00e9'; }");
    no("int main(void) { return u8''; }");
    rejects("int main(void) { return u8'a'; }", "E-SYNTAX");
    // va_start without its second argument, and a variadic function with no named parameter
    ok("#include <stdarg.h>\nint sum(int n, ...) { va_list ap; va_start(ap); int t = 0; while (n--) t += va_arg(ap, int); va_end(ap); return t; } int first(...) { va_list ap; va_start(ap); int t = va_arg(ap, int); va_end(ap); return t; } int old(int n, ...) { va_list ap; va_start(ap, n); int t = va_arg(ap, int); va_end(ap); return t + n; } int main(void) { return sum(2, 1, 2) + first(3) + old(1, 2); }");
    // an extra argument of va_start is not used, so it need not be a name
    ok("#include <stdarg.h>\nint f(int n, ...) { va_list ap; va_start(ap, n, 0); int t = va_arg(ap, int); va_end(ap); return t; } int main(void) { return f(1, 2); }");
    // C11 keeps the second argument, and wants a named parameter
    rejects("#include <stdarg.h>\nint f(int n, ...) { va_list ap; va_start(ap); return 0; } int main(void) { return f(1, 2); }", "E-PP");
    rejects("int f(...) { return 0; } int main(void) { return f(1); }", "E-DECL");
    no("#include <stdarg.h>\nint f(int n) { va_list ap; va_start(ap); return 0; } int main(void) { return f(1); }");
    // a storage class in a compound literal
    ok("int *p = &(static int){ 7 }; int main(void) { int *q = &(static int){ 1 }; (*q)++; int *r = (static int[]){ 1, 2, 3 }; return *p + r[2] + *q; }");
    ok("struct S { int a, b; }; int f(void) { struct S *s = &(static struct S){ .b = 2 }; s->a++; return s->a; } int main(void) { return f() + f(); }");
    ok("int main(void) { int x = (register int){ 3 }; return x - 3 + sizeof(int); }");
    no("int main(void) { int n = 2; int *p = &(static int){ n }; return *p; }");
    no("int main(void) { return (extern int){ 1 }; }");
    no("int main(void) { return (typedef int){ 1 }; }");
    no("int main(void) { return sizeof(static int); }");
    no("int main(void) { return (static int)1; }");
    no("int main(void) { int *p = &(register int){ 1 }; return *p; }");
    // C11: a type name takes no storage class
    rejects("int main(void) { int *q = &(static int){ 1 }; return *q; }", "E-SYNTAX");
    // a variable length array may be initialised with {} only
    ok("int f(int n) { int a[n] = {}; return a[0]; } int main(void) { return f(2); }");
    ok("int f(int n, int m) { int a[n][m] = {}; return a[0][0]; } int main(void) { return f(2, 3); }");
    no("int f(int n) { int a[n] = { 1 }; return a[0]; } int main(void) { return f(2); }");
    no("int f(int n) { int a[n] = 0; return a[0]; } int main(void) { return f(2); }");
    rejects("int f(int n) { int a[n] = {}; return a[0]; } int main(void) { return f(2); }", "E-VLA");
    // a tag defined again with the same members is the same type
    ok("struct S { int a; char b; }; struct S { int a; char b; }; int main(void) { struct S x = { 1, 2 }; return x.a - 1; }");
    ok("struct N { struct N *next; int v; }; struct N { struct N *next; int v; }; static_assert(sizeof(struct N) == sizeof(struct N)); int main(void) { struct N a = { 0, 1 }; return a.next != nullptr; }");
    ok("union U { int i; char c[2]; }; union U { int i; char c[2]; }; int main(void) { union U u = { 3 }; return u.i - 3; }");
    ok("struct S { int a; }; void f(struct S *p) { p->a = 1; } struct S { int a; }; int main(void) { struct S s; f(&s); return s.a - 1; }");
    ok("struct B { int x : 3; unsigned y : 5; }; struct B { int x : 3; unsigned y : 5; }; int main(void) { struct B b = { 1, 2 }; return b.y - 2; }");
    ok("int main(void) { struct S { int a; }; struct S { int a; }; struct S s = { 1 }; return s.a - 1; }");
    no("struct S { int a; }; struct S { int a; int b; }; int main(void) { return 0; }");
    no("struct S { int a; char b; }; struct S { char b; int a; }; int main(void) { return 0; }");
    no("struct S { int a; }; struct S { long a; }; int main(void) { return 0; }");
    no("struct S { int a; }; struct S { int b; }; int main(void) { return 0; }");
    no("struct S { int a; }; union S { int a; }; int main(void) { return 0; }");
    // C11 still refuses it
    rejects("struct S { int a; }; struct S { int a; }; int main(void) { return 0; }", "E-DECL");
    // identifiers of UTF-8 letters or universal character names: one character, one identifier
    ok("int π = 3; int größe(int ä) { return ä + π; } int main(void) { return größe(1) - 4; }");
    ok("int caf\\u00e9 = 2; int main(void) { return café - 2; }");
    ok("int x\\U0001D7D8; int main(void) { int a\\u0301 = 1; return a\\u0301 - 1; }");
    ok("#define 名前 7\nint main(void) { return 名前 - 7; }");
    ok("struct 点 { int x; } p = { 1 }; static int 値(void) { return p.x; } int main(void) { return 値() - 1; }");
    no("int main(void) { int 1é = 0; return 0; }");
    no("int main(void) { int a = 0; return a€; }");
    no("int main(void) { int \\u0041 = 0; return 0; }");
    // the same under C11, where they are implementation-defined
    accepts("int π = 3; int main(void) { return π - 3; }");
    // u8"..." is an array of char8_t, which is unsigned char, whatever plain char is
    let signed = |src: &str| build_with(src, |o| { o.std = Std::C23; o.unsigned_char = false; });
    let types = "#include <uchar.h>\nstatic_assert(_Generic(u8\"a\", char8_t *: 1, default: 3) == 1 && sizeof u8\"ab\" == 3 && sizeof(u8\"é\") == 3 && _Generic(\"a\" u8\"b\", unsigned char *: 1, default: 2) == 1); int main(void) { char8_t s[] = u8\"ab\"; char c[] = u8\"é\"; unsigned char u[3] = u8\"é\"; return s[1] - 98 + (c[0] != u[0]); }";
    ok(types);
    let o = signed(types);
    assert!(o.program.is_some(), "{}", o.report);
    ok("int main(void) { const unsigned char *p = u8\"x\"; return p[0] - 120; }");
    // plain char strings stay char: signed when plain char is
    assert!(signed("static_assert(_Generic(\"a\", char *: 1, unsigned char *: 3, default: 2) == 1 && _Generic(u8\"a\", char *: 1, unsigned char *: 3, default: 2) == 3); int main(void) { return 0; }").program.is_some());
    // attributes: read wherever 6.7.13.2 allows them, and ignored but `noreturn`
    ok("[[deprecated(\"old\")]] int old(void); [[nodiscard]] int f(int a [[maybe_unused]], [[maybe_unused]] int b) [[unsequenced]] { return a; } [[noreturn]] void stop(void); [[noreturn]] void stop(void) { for (;;) { } } int main(void) { return f(0, 0); }");
    ok("struct [[deprecated]] S { int [[gnu::unused]] a [[x]]; [[maybe_unused]] int b; } s; enum [[a]] E { A [[deprecated]] = 1, B [[deprecated(\"b\")]] } e; int main(void) { return s.a; }");
    ok("int *[[a]] p; int a[3] [[x]]; int (*f [[y]])(void); int main(void) { return 0; }");
    ok("int main(void) { int i = 0; switch (i) { case 0: i++; [[fallthrough]]; case 1: i++; break; [[likely]] default: break; } [[maybe_unused]] int u = 1; [[a, b::c, d::e(1, (2), [3], {4})]] i++; [[]] ; [[a,]] ; return i - 2; }");
    ok("int main(void) { [[a]] label: return 0; goto label; }");
    ok("int main(void) { for (int i = 0; i < 2; i++) [[a]] { } [[b]] if (1) { } [[c]] while (0) ; return 0; }");
    // attribute names are not keywords, so macros reach them; the double-underscore forms do not
    ok("#define deprecated 1\n[[__deprecated__]] int f(void); int main(void) { return 0; }");
    ok("#define noreturn_x\n[[__noreturn__]] void g(void); int main(void) { return 0; }");
    no("[[a int x; int main(void) { return 0; }");
    no("[[a(]] int x; int main(void) { return 0; }");
    no("[[1]] int x; int main(void) { return 0; }");
    // and __has_c_attribute says which are applied
    ok("#if __has_c_attribute(noreturn) != 202202L || __has_c_attribute(__noreturn__) != 202202L || __has_c_attribute(maybe_unused) != 201904L || __has_c_attribute(fallthrough) != 201910L || __has_c_attribute(deprecated) != 201904L || __has_c_attribute(nodiscard) != 202003L || __has_c_attribute(gnu::used) || __has_c_attribute(nosuch)\n#error\n#endif\nint main(void) { return 0; }");
    // C11 does not read them
    rejects("[[maybe_unused]] int x; int main(void) { return 0; }", "E-SYNTAX");
}

/// The source is accepted and none of `codes` is reported.
fn quiet_about(src: &str, codes: &[&str]) {
    let o = build(src);
    assert!(o.program.is_some() && !o.codes.iter().any(|c| codes.contains(c)), "{src}\ngot {:?}\n{}", o.codes, o.report);
}

const IDENTITY_CODES: &[&str] = &["W-PTR-TYPE", "W-PTR-CMP", "W-REDECL-TYPE", "W-PTR-SIGN"];

#[test]
fn types_with_one_representation_stay_distinct_in_generic() {
    // each assertion holds only if the selected association is the one of the expression's own C type
    let src = r#"
#include <stdint.h>
#define C(x) _Generic((x), char: 1, signed char: 2, unsigned char: 3, default: 0)
#define S(x) _Generic((x), short: 1, int: 2, unsigned short: 3, unsigned int: 4, default: 0)
#define F(x) _Generic((x), float: 1, double: 2, long double: 3, default: 0)
char c; signed char sc; unsigned char uc; short s; unsigned short us; int i; float f; double d; long double ld;
struct { char c; short s; double d; } m;
short fs(void); double fd(void);
typedef short word;
_Static_assert(C(c) == 1 && C(sc) == 2 && C(uc) == 3, "characters");
_Static_assert(C((char)0) == 1 && C("a"[0]) == 1 && C((uint8_t)0) == 3 && C((int8_t)0) == 2 && C(m.c) == 1, "more characters");
_Static_assert(S(s) == 1 && S(i) == 2 && S(us) == 3 && S(0u) == 4 && S((word)0) == 1 && S(m.s) == 1 && S(fs()) == 1, "shorts");
_Static_assert(S(s + s) == 2 && S(+s) == 2 && S(-s) == 2 && S(~s) == 2 && S(c + c) == 2 && S(c << 1) == 0 + 2, "promotion");
_Static_assert(S(us + us) == 4 && S(1 ? s : s) == 2, "promotion of unsigned short, and ?:");
_Static_assert(F(f) == 1 && F(d) == 2 && F(ld) == 3 && F(1.0f) == 1 && F(1.0) == 2 && F(1.0L) == 3 && F(fd()) == 2, "floating");
_Static_assert(F(f + f) == 1 && F(f + 1) == 1 && F(f + 1.0) == 2 && F(d + ld) == 3 && F(-d) == 2 && F(1 ? f : d) == 2 && F(m.d) == 2, "floating results");
_Static_assert(_Generic((short *)0, short *: 1, int *: 2) == 1 && _Generic(&d, float *: 1, double *: 2) == 2, "pointers");
int n; long long wide;
_Static_assert(F((double)n) == 2 && F((double)wide) == 2 && F((float)wide) == 1 && F((long double)1) == 3 && F((double)n * 2) == 2 && F((double)1LL) == 2, "conversions from integers");
_Static_assert(sizeof(short) == sizeof(int) && sizeof(double) == 4 && sizeof(long double) == 4, "sizes are unchanged");
int main(void) { return 0; }
"#;
    accepts(src);
    // `-fsigned-char` changes the range of plain `char`, not which type it is
    let o = build_with(src, |o| o.unsigned_char = false);
    assert!(o.program.is_some() && o.errors == 0, "{}", o.report);
    rejects("int main(void) { short s = 0; return _Generic(s, int: 1); }", "E-GENERIC");
}

#[test]
fn the_three_complex_types_stay_distinct() {
    // gcc -std=c11 accepts both of these; only the types are asked about
    accepts(r#"
#include <complex.h>
#define C(x) _Generic((x), float _Complex: 1, double _Complex: 2, long double _Complex: 3, default: 0)
#define F(x) _Generic((x), float: 1, double: 2, long double: 3, default: 0)
float f; double d; long double ld; long long w;
float _Complex fz; double _Complex dz; long double _Complex lz;
struct { float _Complex a; double _Complex b; } m;
_Static_assert(C(fz) == 1 && C(dz) == 2 && C(lz) == 3 && C(m.a) == 1 && C(m.b) == 2, "objects");
_Static_assert(C(I) == 1 && C(_Complex_I) == 1 && C(CMPLXF(1, 2)) == 1 && C(CMPLX(1, 2)) == 2 && C(CMPLXL(f, d)) == 3, "constants");
_Static_assert(C(fz + fz) == 1 && C(fz + f) == 1 && C(fz * 2) == 1 && C(fz - w) == 1 && C(-fz) == 1 && C(2 + 3 * I) == 1, "float results");
_Static_assert(C(fz + 1.0) == 2 && C(f + dz) == 2 && C(d * fz) == 2 && C(fz / dz) == 2 && C(1 ? fz : dz) == 2 && C((double _Complex)f) == 2, "double results");
_Static_assert(C(dz + ld) == 3 && C(lz - fz) == 3 && C(ld / fz) == 3, "long double results");
_Static_assert(F((double)fz) == 2 && F((float)lz) == 1, "the real part");
_Static_assert(F(creal(fz)) == 2 && F(crealf(dz)) == 1 && F(creall(fz)) == 3 && F(cimagf(lz)) == 1 && F(cabsl(fz)) == 3 && F(carg(fz)) == 2, "parts");
_Static_assert(C(conj(fz)) == 2 && C(conjf(dz)) == 1 && C(conjl(fz)) == 3 && C(cprojf(lz)) == 1 && C(cpowf(dz, lz)) == 1 && C(csqrtl(fz)) == 3 && C(cexp(fz)) == 2 && C(catanhf(fz)) == 1, "functions");
int main(void) { return 0; }
"#);
    accepts(r#"
#include <tgmath.h>
#define C(x) _Generic((x), float _Complex: 1, double _Complex: 2, long double _Complex: 3, default: 0)
#define F(x) _Generic((x), float: 1, double: 2, long double: 3, default: 0)
float f; double d; long double ld;
float _Complex fz; double _Complex dz; long double _Complex lz;
_Static_assert(C(sqrt(fz)) == 1 && C(sqrt(dz)) == 2 && C(sqrt(lz)) == 3 && C(atanh(fz)) == 1 && C(exp(lz)) == 3, "one complex argument");
_Static_assert(F(sqrt(f)) == 1 && F(sqrt(d)) == 2 && F(sqrt(ld)) == 3 && F(sqrt(2)) == 2, "one real argument");
_Static_assert(F(fabs(fz)) == 1 && F(fabs(dz)) == 2 && F(fabs(lz)) == 3 && F(fabs(f)) == 1, "fabs");
_Static_assert(C(pow(fz, f)) == 1 && C(pow(f, fz)) == 1 && C(pow(fz, d)) == 2 && C(pow(dz, lz)) == 3 && F(pow(f, f)) == 1, "pow");
_Static_assert(F(creal(fz)) == 1 && F(creal(dz)) == 2 && F(creal(lz)) == 3 && F(creal(f)) == 1 && F(cimag(fz)) == 1 && F(cimag(2)) == 2 && F(carg(lz)) == 3 && F(carg(f)) == 1, "parts");
_Static_assert(C(conj(fz)) == 1 && C(conj(dz)) == 2 && C(conj(lz)) == 3 && C(conj(f)) == 1 && C(conj(1)) == 2 && C(cproj(fz)) == 1 && C(cproj(ld)) == 3, "conj and cproj");
int main(void) { return 0; }
"#);
    rejects("int main(void) { float _Complex z = 0; return _Generic(z, double _Complex: 1); }", "E-GENERIC");
    for src in [
        "int main(void) { float _Complex z = 0; double _Complex *p = &z; return !p; }",
        "double _Complex z; long double _Complex *p = &z; int main(void) { return !p; }",
    ] {
        warns(src, "W-PTR-TYPE");
    }
    warns("float _Complex z; double _Complex z; int main(void) { return 0; }", "W-REDECL-TYPE");
}

#[test]
fn mixing_pointers_to_distinct_types_warns() {
    for src in [
        "int main(void) { unsigned char u = 0; char *p = &u; return *p; }",
        "int main(void) { short s = 0; int *p = &s; return *p; }",
        "int main(void) { short s = 0; int *p; p = &s; return *p; }",
        "int main(void) { float f = 0; double *p = &f; return (int)*p; }",
        "int main(void) { double d = 0; long double *p = &d; return (int)*p; }",
        "void g(int *p) { *p = 1; } int main(void) { short s; g(&s); return s; }",
        "short s; int *g(void) { return &s; } int main(void) { return *g(); }",
        "short s; int *p = &s; int main(void) { return *p; }",
        "short s; int main(void) { static int *p = &s; return *p; }",
        "short a[2]; struct { int *p; } m = { a }; int main(void) { return *m.p; }",
        "int main(void) { char *c = 0; unsigned char **p = &c; return !p; }",
        "int main(void) { unsigned char *p = \"abc\"; return *p; }",
        "int main(void) { short s; int i; int *p = 1 ? &i : &s; return *p; }",
        "void f(short x) { (void)x; } int main(void) { void (*g)(int) = f; g(1); return 0; }",
    ] {
        warns(src, "W-PTR-TYPE");
    }
    warns("int main(void) { short s; int i; return &s == &i; }", "W-PTR-CMP");
    warns("int main(void) { char *a = 0; unsigned char *b = 0; return a < b; }", "W-PTR-CMP");
    warns("int main(void) { short s; int *p = &s; return (int)(p - &s); }", "W-PTR-TYPE");
    // the same type under another name, `void *`, and a cast are fine
    for src in [
        "#include <stdint.h>\nint main(void) { unsigned char u = 0; uint8_t *p = &u; return *p; }",
        "typedef short word; int main(void) { short s = 0; word *p = &s; return *p; }",
        "int main(void) { short s = 0; void *v = &s; int *p = v; return *p; }",
        "int main(void) { short s = 0; int *p = (int *)&s; return *p; }",
        "int main(void) { const char *p = \"abc\"; char *q = \"x\"; char a[] = \"y\"; char *r = a; return *p + *q + *r; }",
        "double d; double *p = &d; int main(void) { return (int)*p; }",
    ] {
        quiet_about(src, IDENTITY_CODES);
    }
}

#[test]
fn redeclaring_with_a_distinct_type_warns() {
    for src in [
        "short f(void); int f(void) { return 0; } int main(void) { return f(); }",
        "void g(char); void g(unsigned char c) { (void)c; } int main(void) { g(1); return 0; }",
        "extern short x; int x; int main(void) { return x; }",
        "double d; extern float d; int main(void) { return (int)d; }",
        "static short f(void); static int f(void) { return 0; } int main(void) { return f(); }",
        "static short x; static int x; int main(void) { return x; }",
        "extern short x; int main(void) { extern int x; return x; } short x;",
        "typedef short T; typedef int T; int main(void) { T x = 0; return x; }",
    ] {
        warns(src, "W-REDECL-TYPE");
    }
    quiet_about("short f(short); short f(short x) { return x; } extern double d; double d; int main(void) { return f((short)d); }", IDENTITY_CODES);
    quiet_about("extern int a[]; int a[3]; int main(void) { return a[0]; }", IDENTITY_CODES);
}

#[test]
fn empty_braces_warn_before_c23() {
    for src in ["int main(void) { int a[2] = {}; return a[0]; }", "struct { int a; } s = {}; int main(void) { return s.a; }"] {
        warns(src, "W-C23");
        let o = build_with(src, |o| o.std = Std::C23);
        assert!(o.program.is_some() && !o.codes.contains(&"W-C23"), "{}", o.report);
    }
    quiet_about("int main(void) { int a[2] = {0}; return a[0]; }", &["W-C23"]);
}

#[test]
fn an_external_inline_function_that_uses_internal_names_warns() {
    for src in [
        "static int g; inline int f(void) { return g; } int main(void) { return f(); }",
        "static int g; inline void f(void) { g = 1; } int main(void) { f(); return 0; }",
        "static int h(void) { return 1; } inline int f(void) { return h(); } int main(void) { return f(); }",
        "inline int f(void) { static int n; return n++; } int main(void) { return f(); }",
        "static int g; inline int f(void) { extern int g; return g; } int main(void) { return f(); }",
    ] {
        warns(src, "W-INLINE");
    }
    for src in [
        "static int g; static inline int f(void) { return g; } int main(void) { return f(); }",
        "static int g; extern inline int f(void) { return g; } int main(void) { return f(); }",
        "static int g; inline int f(void) { return g; } extern int f(void); int main(void) { return f(); }",
        "static int g; int f(void); inline int f(void) { return g; } int main(void) { return f(); }",
        "static int g; int f(void) { return g; } int main(void) { return f(); }",
        "inline int f(int g) { static const int k = 2; return g + k; } static int g; int main(void) { return f(g); }",
        "static int g; inline int f(void) { int g = 3; return g; } int main(void) { return f() + g; }",
        "static int g; static inline int f(void); inline int f(void) { return g; } int main(void) { return f(); }",
    ] {
        quiet_about(src, &["W-INLINE"]);
    }
}

/// The built-in headers mix none of these types themselves, whichever way plain `char` is.
#[test]
fn the_built_in_headers_are_quiet_about_type_identity() {
    let src = r#"
#include <assert.h>
#include <complex.h>
#include <ctype.h>
#include <errno.h>
#include <fenv.h>
#include <float.h>
#include <inttypes.h>
#include <locale.h>
#include <math.h>
#include <setjmp.h>
#include <signal.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <tgmath.h>
#include <time.h>
#include <uchar.h>
#include <wchar.h>
#include <wctype.h>
#if __STDC_VERSION__ >= 202311L
#include <stdbit.h>
#include <stdckdint.h>
#endif
void putch(char c) { (void)c; }
char buf[24]; unsigned char ub[4]; signed char sb[4]; short sh; volatile int r;
int main(void) {
    printf("%d %u %ld %f %s %c", 1, 2u, 3L, 1.5, buf, 'x');
    snprintf(buf, sizeof buf, "%hhd %hd %lld %g", 1, 2, 3LL, 2.5);
    r = atoi("1") + (int)atol("2") + (int)strtol(buf, 0, 10) + (int)strtod(buf, 0) + (int)strtoll(buf, 0, 10);
    memcpy(ub, sb, 2); memset(sb, 0, 2);
    r += memchr(ub, 1, 2) != 0; r += memchr(sb, 1, 2) != 0; r += memchr(&sh, 1, 2) != 0;
    r += strchr(buf, 'a') != 0;
    r += (int)sqrt(2.0) + (int)pow(2.0, 3.0) + isalpha('a');
#if __STDC_VERSION__ >= 202311L
    unsigned short us = 1; unsigned char uc = 1; int out; short sout;
    r += stdc_leading_zeros(us) + stdc_count_ones(uc) + stdc_bit_width(1u);
    r += ckd_add(&out, 1, 2) + ckd_mul(&sout, (short)3, 4u);
    char *found = strchr(buf, 'b'); r += found != 0;
#endif
    return 0;
}
"#;
    for (std, unsigned_char) in [(Std::C11, true), (Std::C11, false), (Std::C23, true), (Std::C23, false)] {
        let o = build_with(src, |o| {
            o.std = std;
            o.unsigned_char = unsigned_char;
        });
        let bad: Vec<_> = o.codes.iter().filter(|c| IDENTITY_CODES.contains(c) || matches!(**c, "W-C23" | "W-INLINE" | "W-PTR-QUAL" | "W-PP-REDEF")).collect();
        assert!(o.program.is_some() && bad.is_empty(), "{:?} {unsigned_char}\n{}", bad, o.report);
    }
}

/// The library's floating functions have the types the standard gives them, under each of the three names and in
/// `<tgmath.h>`, which takes the type from the arguments.
#[test]
fn library_floating_types_are_the_standard_ones() {
    let math = r#"
#include <math.h>
#include <complex.h>
#include <stdlib.h>
#include <wchar.h>
#define F(x) _Generic((x), float: 1, double: 2, long double: 3, default: 0)
float x, part; double y; long double z; double _Complex w; int e;
_Static_assert(F(sqrt(y)) == 2 && F(sqrtf(x)) == 1 && F(sqrtl(z)) == 3, "sqrt");
_Static_assert(F(powf(x, x)) == 1 && F(fmaf(x, x, x)) == 1 && F(modff(x, &part)) == 1 && F(frexpl(z, &e)) == 3 && F(nanf("")) == 1, "others");
_Static_assert(F(nexttowardf(x, z)) == 1 && F(nexttoward(y, z)) == 2, "nexttoward");
_Static_assert(F(atof("1")) == 2 && F(strtod("1", 0)) == 2 && F(strtof("1", 0)) == 1 && F(wcstod(L"1", 0)) == 2, "conversions");
_Static_assert(F(creal(w)) == 2 && F(crealf(w)) == 1 && F(cabsl(w)) == 3, "complex parts");
_Static_assert(F((float_t)0) == 1 && F((double_t)0) == 2, "evaluation types");
double (*pd)(double) = cos; float (*pf)(float) = cosf; long double (*pl)(long double) = cosl;
int main(void) {
    float (*local)(float) = &sinf;
    float (*mod)(float, float *) = modff;
    y = pd(y) + pf(x) + local(x) + mod(x, &part) + modff(x, &part) + lrintf(x) + ilogbl(z);
    return 0;
}
"#;
    quiet_about(math, IDENTITY_CODES);
    let generic = r#"
#include <tgmath.h>
#define F(x) _Generic((x), float: 1, double: 2, long double: 3, float _Complex: 4, default: 0)
float x, y; double d; long double l; float _Complex w; int n;
_Static_assert(F(sqrt(x)) == 1 && F(sqrt(d)) == 2 && F(sqrt(l)) == 3 && F(sqrt(n)) == 2 && F(sqrt(w)) == 4, "one argument");
_Static_assert(F(floor(x)) == 1 && F(fabs(x)) == 1 && F(fabs(w)) == 1 && F(fabs(l)) == 3, "real results");
_Static_assert(F(pow(x, x)) == 1 && F(pow(x, d)) == 2 && F(pow(x, n)) == 2 && F(atan2(x, y)) == 1 && F(fmax(x, l)) == 3, "two");
_Static_assert(F(sqrt(sqrt(sqrt(x)))) == 1 && F(fma(x, x, x)) == 1, "nested");
int main(void) { x = sqrt(x) + floor(x) + pow(x, y) + sinf(x); return (int)lrint(x); }
"#;
    quiet_about(generic, IDENTITY_CODES);
}
