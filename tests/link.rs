//! Linking the source files of one program (src/link.rs): what the files share, what stays a file's own, and what is
//! refused. No assembler or simulator needed; tests/c/multi runs such a program.

use cpic::front::{FrontOptions, Output, compile_files};
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};

fn device() -> devdesc::Device {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("devices");
    devdesc::Device::load(&dir.join("18F27Q10.toml")).expect("the 18F27Q10 device description")
}

/// Compiles the sources as the files `f0.c`, `f1.c`, ... of one program.
fn build(files: &[&str]) -> Output {
    static N: AtomicUsize = AtomicUsize::new(0);
    let dir = std::env::temp_dir().join(format!(
        "cpic-link-{}-{}",
        std::process::id(),
        N.fetch_add(1, Ordering::Relaxed)
    ));
    std::fs::create_dir_all(&dir).unwrap();
    let paths: Vec<PathBuf> = files
        .iter()
        .enumerate()
        .map(|(i, text)| {
            let p = dir.join(format!("f{i}.c"));
            std::fs::write(&p, text).unwrap();
            p
        })
        .collect();
    let out = compile_files(&paths, &device(), &FrontOptions::default());
    std::fs::remove_dir_all(&dir).ok();
    out
}

#[track_caller]
fn accepts(files: &[&str]) -> Output {
    let o = build(files);
    assert!(o.program.is_some() && o.errors == 0, "{files:?}\n{}", o.report);
    o
}

/// Rejected with this code, whichever order the files are given in.
#[track_caller]
fn rejects(files: &[&str], code: &str) -> String {
    let mut reversed = files.to_vec();
    reversed.reverse();
    let mut report = String::new();
    for order in [files.to_vec(), reversed] {
        let o = build(&order);
        assert!(
            o.program.is_none() && o.codes.contains(&code),
            "expected {code} for:\n{order:#?}\ngot {:?}\n{}",
            o.codes,
            o.report
        );
        report = o.report;
    }
    report
}

#[test]
fn a_block_extern_behind_a_file_scope_name() {
    let other = "int t = 7; void g(void) {}";
    accepts(&["enum { t = 5 }; int main(void) { extern int t; return t; } int x(void) { return t; }", other]);
    accepts(&["typedef int t; int main(void) { { extern int t; (void)t; } t y = 1; return y; }", other]);
    // the object is the program's: it has to be defined, as the type it is declared
    rejects(&["enum { t }; int main(void) { extern int t; return t; }"], "E-UNDEF");
    rejects(&["enum { t }; int main(void) { extern char t; return t; }", other], "E-REDECL");
    rejects(&["enum { g }; int main(void) { extern int g; return g; }", other], "E-REDECL");
}

#[test]
fn what_the_files_share() {
    accepts(&[
        "int f(void); extern int x; int main(void) { return f() + x; }",
        "int x = 1; int f(void) { return x; }",
    ]);
    // each file has its own `static` names, tags and typedefs
    accepts(&[
        "typedef int t; struct s { t a; }; static int v = 1; static int f(void) { return v; } int g(void); int main(void) { return f() + g(); }",
        "typedef char t; struct s { t a, b; }; static char v = 2; static char f(void) { return v; } int g(void) { return f() + sizeof(struct s); }",
    ]);
    // structures are matched member by member, and one file may know only the name
    accepts(&[
        "struct n { int v; struct n *next; }; struct o; struct o *make(void); int sum(struct n *); extern struct n head; int main(void) { make(); return sum(&head); }",
        "struct n { int v; struct n *next; }; struct o { int z; }; struct n head; static struct o it; struct o *make(void) { return &it; } int sum(struct n *p) { return p->v; }",
    ]);
    // declared and not defined is fine while nothing uses it; `sizeof` is not a use
    accepts(&["extern int a; extern const int b[4]; void c(void); int main(void) { return sizeof a + sizeof b; }"]);
    // a tentative definition and `extern` declarations of an array of unknown size
    accepts(&[
        "extern int a[]; int main(void) { return a[1]; }",
        "extern int a[]; int a[4];",
    ]);
    // an old-style declaration beside the prototype of another file
    accepts(&[
        "void f(); int main(void) { f(); return 0; }",
        "void f(void) { }",
    ]);
    accepts(&[
        "void f(int); int main(void) { f(1); return 0; }",
        "void f(); void f(int x) { (void)x; }",
    ]);
    // the headers' own routines and data are the program's, once
    let o = accepts(&[
        "#include <stdlib.h>\nint g(void); int main(void) { srand(1); return rand() + g(); }",
        "#include <stdlib.h>\nint g(void) { return rand(); }",
    ]);
    let p = o.program.unwrap();
    assert_eq!(p.funcs.iter().filter(|f| f.name == "rand").count(), 1);
    assert_eq!(p.vars.iter().filter(|v| v.name == "__rand_state").count(), 1);
    // a `const` table is in program memory also when a file that only declares it comes first
    let o = accepts(&[
        "extern const char t[]; int main(void) { return t[1]; }",
        "const char t[] = { 1, 2, 3 };",
    ]);
    let p = o.program.unwrap();
    assert!(p.flash.iter().any(|f| f.asm == "C_t" && f.bytes == [1, 2, 3]));
    assert!(p.vars.iter().all(|v| v.name != "t"));
}

#[test]
fn a_refused_definition_is_not_also_missing() {
    for files in [
        &["extern int x; const int x = 1; int main(void) { return x; }"][..],
        &["extern int x; static int x; int main(void) { return x; }"],
        &["void f(void); static void f(void) { } int main(void) { f(); return 0; }"],
        &["void f(void); int f(void) { return 0; } int main(void) { f(); return 0; }"],
        &["extern int a[10]; int main(void) { return a[9]; }", "int a[] = { 1 };"],
    ] {
        let o = build(files);
        assert!(o.codes.contains(&"E-REDECL") && !o.codes.contains(&"E-UNDEF"), "{files:?}\n{}", o.report);
    }
}

#[test]
fn a_tentative_array_without_a_size() {
    for text in [
        "int a[]; int a[4]; int main(void) { return a[3]; }",
        "int a[]; int main(void) { return a[0]; }",
        "int a[]; int a[]; extern int a[]; int main(void) { return a[0]; }",
        "int a[]; extern int a[4]; int main(void) { return a[3]; }",
        "const int a[]; int main(void) { return a[0]; }",
    ] {
        accepts(&[text]);
    }
    // the file that leaves the size open defines the array, with one element
    accepts(&["extern int a[1]; int main(void) { return a[0]; }", "int a[];"]);
    rejects(&["extern int a[10]; int main(void) { return a[3]; }", "int a[];"], "E-REDECL");
    rejects(&["int a[]; int main(void) { return a[0]; }", "int a[];"], "E-REDECL");
    // not with internal linkage (C99 6.9.2p3), nor inside a function; and until the file ends the size is unknown
    rejects(&["static int a[]; static int a[4]; int main(void) { return a[0]; }"], "E-TYPE");
    rejects(&["int main(void) { int a[]; return 0; }"], "E-TYPE");
    rejects(&["int a[]; int main(void) { return sizeof a; }"], "E-TYPE");
}

#[test]
fn a_tentative_object_of_a_type_defined_later() {
    for text in [
        "struct s x; struct s { int v; }; int main(void) { return x.v; }",
        "union u x; struct s y; union u { int n; }; struct s { union u m; }; int main(void) { return x.n + y.m.n; }",
        "typedef struct s T; T x; T x; struct s { int v; }; int main(void) { return sizeof x; }",
        "const struct s x; struct s { int v; }; int main(void) { return x.v; }",
        "struct s x; struct s { int v; }; struct s x = { 1 }; int main(void) { return x.v; }",
        "struct s x; struct s *p = &x; struct s { int v; }; int main(void) { return p->v; }",
    ] {
        accepts(&[text]);
    }
    accepts(&["struct s x; struct s { int v; };", "struct s { int v; }; extern struct s x; int main(void) { return x.v; }"]);
    rejects(&["struct s x; struct s { int v; };", "struct s { int v; }; struct s x; int main(void) { return 0; }"], "E-REDECL");
    // the type has to be defined in the file that defines the object
    let r = rejects(&["struct s x; struct s x; int main(void) { return &x != 0; }"], "E-TYPE");
    assert!(r.matches("error[").count() == 1, "{r}");
    rejects(&["struct s x; int main(void) { return 0; }", "struct s { int v; };"], "E-TYPE");
    // an error about another declaration of the name does not hide it
    rejects(&["int main(void) { int x = zz; return 0; } struct s x;"], "E-TYPE");
    // not with internal linkage, with an initialiser, inside a function, or as an array's elements
    rejects(&["static struct s x; struct s { int v; }; int main(void) { return 0; }"], "E-TYPE");
    rejects(&["struct s; struct s x = { 1 }; struct s { int v; }; int main(void) { return 0; }"], "E-TYPE");
    rejects(&["int main(void) { struct s x; struct s { int v; }; return 0; }"], "E-TYPE");
    rejects(&["struct s; struct s x[2]; struct s { int v; }; int main(void) { return 0; }"], "E-TYPE");
    // until the type is defined the object has no size
    rejects(&["struct s x; int main(void) { return sizeof x; } struct s { int v; };"], "E-TYPE");
}

#[test]
fn defined_twice_after_an_extern_declaration() {
    let main = "int main(void) { return 0; }";
    for (first, second) in [
        ("int x;", "extern int x; int x;"),
        ("int x = 1;", "extern int x; int x = 2;"),
        ("int x;", "extern int x; int x = 2;"),
        ("int x = 1;", "extern int x = 2;"),
        ("int a[1];", "extern int a[]; int a[];"),
        ("int a[2];", "extern int a[]; int a[2];"),
        ("const int k = 1;", "extern const int k; const int k = 2;"),
        ("int x;", "int f(void) { extern int x; return x; } int x;"),
        ("struct s { int v; } x;", "struct s; extern struct s x; struct s x; struct s { int v; };"),
        ("int x;", "extern int x; int x; extern int x;"),
    ] {
        let r = rejects(&[&format!("{first} {main}"), second], "E-REDECL");
        assert!(r.matches("error[").count() == 1 && r.contains("two source files"), "{first} / {second}\n{r}");
    }
    // sizes that differ are refused too, as conflicting types when the file with the open one comes first
    rejects(&[&format!("int a[2]; {main}"), "extern int a[]; int a[];"], "E-REDECL");
    // declaring it any number of times, before or after, is no definition; one file may define it tentatively twice
    accepts(&[&format!("int x; int x; {main}"), "extern int x; extern int x;"]);
    accepts(&[&format!("extern int x; int x; int x = 1; {main}"), "extern int x;"]);
}

#[test]
fn defined_twice() {
    let r = rejects(&["int f(void) { return 1; } int main(void) { return f(); }", "int f(void) { return 2; }"], "E-REDECL");
    assert!(r.contains("f0.c") && r.contains("f1.c"), "both places are named:\n{r}");
    rejects(&["int x = 1; int main(void) { return x; }", "int x = 1;"], "E-REDECL");
    rejects(&["int x; int main(void) { return x; }", "int x;"], "E-REDECL");
    rejects(&["const int x = 1; int main(void) { return x; }", "const int x = 2;"], "E-REDECL");
    rejects(&["int main(void) { return 0; }", "int main(void) { return 1; }"], "E-REDECL");
}

#[test]
fn declarations_that_disagree() {
    for (a, b) in [
        ("extern int x;", "long x;"),
        ("extern int x;", "unsigned x;"),
        ("extern int x;", "const int x = 1;"),
        ("extern int x;", "volatile int x;"),
        ("extern int a[5];", "int a[] = { 1, 2, 3 };"),
        ("extern int a[5];", "extern int a[3];"),
        ("int f(int);", "int f(long v) { return 0; }"),
        ("int f(int);", "long f(int v) { return v; }"),
        ("void f(char *);", "void f(const char *p) { }"),
        ("struct s { int a; }; extern struct s v;", "struct s { long a; }; struct s v;"),
        ("struct s { int a, b; }; void f(struct s);", "struct s { int b, a; }; void f(struct s v) { }"),
        ("extern int f;", "void f(void) { }"),
    ] {
        let main = format!("{a} int main(void) {{ return 0; }}");
        rejects(&[&main, b], "E-REDECL");
    }
    rejects(
        &["void f(int); int main(void) { return 0; }", "void f(); void f(long x) { }"],
        "E-REDECL",
    );
}

#[test]
fn used_and_not_defined() {
    // also in one file: such a name would otherwise be a variable of zeros
    for src in [
        "extern int x; int main(void) { return x; }",
        "extern int x; int *p = &x; int main(void) { return 0; }",
        "extern const char t[]; int main(void) { return t[0]; }",
        "extern int a[]; int main(void) { a[0] = 1; return 0; }",
        "int main(void) { extern int x; x = 1; return 0; }",
    ] {
        rejects(&[src], "E-UNDEF");
    }
    // a `static` of another file is not there
    rejects(&["int f(void); int main(void) { return f(); }", "static int f(void) { return 1; } int g(void) { return f(); }"], "E-UNDEF");
    rejects(&["extern int x; int main(void) { return x; }", "static int x; int *g(void) { return &x; }"], "E-UNDEF");
}

#[test]
fn names_are_not_shared_that_have_no_linkage() {
    rejects(&["typedef int t; int main(void) { return 0; }", "t v;"], "E-SYNTAX");
    rejects(&["#define N 1\nint main(void) { return 0; }", "int v = N;"], "E-DECL");
    rejects(&["enum { N = 1 }; int main(void) { return 0; }", "int v = N;"], "E-DECL");
}

#[test]
fn static_after_a_declaration_without_it() {
    rejects(&["int f(void); static int f(void) { return 0; } int main(void) { return f(); }"], "E-REDECL");
    rejects(&["extern int x; static int x; int main(void) { return x; }"], "E-REDECL");
    // the other way round the linkage stays internal
    accepts(&["static int x; extern int x; static int f(void); int f(void) { return x; } int main(void) { return f(); }"]);
}

#[test]
fn every_file_is_checked() {
    let o = build(&["int main(void) { return 0 }", "int g( { }"]);
    assert!(o.errors >= 2 && o.report.contains("f0.c") && o.report.contains("f1.c"), "{}", o.report);
}

#[test]
fn redeclarations_in_one_file() {
    for src in [
        "extern struct { int a; } v; struct { int a; } v;",
        "extern int a[5]; int a[3];",
        "int x; extern volatile int x;",
        "extern int x; const int x = 1;",
        "void f(void); void g(void) { extern int f; }",
    ] {
        rejects(&[&format!("{src} int main(void) {{ return 0; }}")], "E-REDECL");
    }
}

#[test]
fn a_block_scope_extern_of_a_const_table() {
    let o = accepts(&[
        "int f(int i) { extern const char font[]; return font[i]; } int main(void) { return f(1); }",
        "const char font[4] = { 1, 2, 3, 4 };",
    ]);
    let p = o.program.unwrap();
    assert!(p.flash.iter().any(|f| f.asm == "C_font" && f.bytes == [1, 2, 3, 4]));
    assert!(p.vars.iter().all(|v| v.name != "font"));
}

#[test]
fn inline_definitions() {
    // the one definition of a shared header
    let header = "inline int scale(int v) { int k = 2; return v * k; }";
    let user = format!("{header} int g(void); int main(void) {{ return scale(1) + g(); }}");
    let other = format!("struct pad {{ int a; }}; {header} int g(void) {{ return scale(2); }}");
    accepts(&[&user, &other]);
    // different functions of one name, and two external definitions of the same one
    rejects(&[&user, "inline int scale(int v) { return v * 10; } int g(void) { return scale(1); }"], "E-REDECL");
    let external = format!("int scale(int); {header} int main(void) {{ return 0; }}");
    rejects(&[&external, &format!("int scale(int); {header}")], "E-REDECL");
    // one file makes it external, as C asks of one of them
    let first = format!("{header} extern inline int scale(int); int g(void); int main(void) {{ return g(); }}");
    accepts(&[&first, &format!("{header} int g(void) {{ return scale(2); }}")]);
}

#[test]
fn conflicts_seen_only_when_a_structure_is_complete() {
    rejects(
        &[
            "struct s; extern struct s *p; int main(void) { return 0; }",
            "struct s { int a; }; struct s *p;",
            "struct s { long x, y; }; extern struct s *p;",
        ],
        "E-REDECL",
    );
    rejects(
        &[
            "struct s; void f(struct s *); int main(void) { return 0; }",
            "struct s { int a; }; void f(struct s *p) { }",
            "struct s { long x; }; void f(struct s *);",
        ],
        "E-REDECL",
    );
}

#[test]
fn an_array_keeps_the_size_declared_before() {
    let o = accepts(&["extern int a[10]; int a[] = { 1 }; int main(void) { return a[5]; }"]);
    assert!(o.program.unwrap().vars.iter().any(|v| v.name == "a" && v.bytes == 20));
    let o = accepts(&["extern int a[1]; int a[] = { 1, 2 }; int main(void) { return 0; }"]);
    assert!(o.codes.contains(&"W-INIT"), "{}", o.report);
}

#[test]
fn a_static_main_in_either_order() {
    accepts(&["static int main(void) { return 0; }", "int helper;"]);
    accepts(&["int helper;", "static int main(void) { return 0; }"]);
}

#[test]
fn configuration_of_two_files() {
    let main = "int main(void) { return 0; }";
    rejects(&[&format!("#pragma config WDTE = OFF\n{main}"), "#pragma config WDTE = ON"], "E-CONFIG");
    // the same setting twice, and different settings of one register
    accepts(&[&format!("#pragma config WDTE = OFF\n{main}"), "#pragma config WDTE = OFF"]);
    accepts(&[&format!("#pragma config WDTE = OFF\n{main}"), "#pragma config MCLRE = EXTMCLR"]);
    // within a file the later line wins
    accepts(&[&format!("#pragma config WDTE = ON\n#pragma config WDTE = OFF\n{main}")]);
}
