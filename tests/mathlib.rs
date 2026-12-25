//! `<math.h>`: the accuracy of the header measured on the host against double precision, and the same calls run in the
//! simulator, where the compiled program has to give the host's bits. The host harness is tests/oracle/math_host.c.

#![cfg(target_arch = "x86_64")]

mod common;

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// Compiles the harness around the header as the compiler ships it: its 32-bit type made the host's, its names moved
/// out of the way of the host's own.
fn build_host(dir: &Path) -> PathBuf {
    const NAMES: &str = "acos asin atan atan2 cos sin tan acosh asinh atanh cosh sinh tanh exp exp2 expm1 frexp ilogb \
        ldexp log log10 log1p log2 logb modf scalbn scalbln cbrt fabs hypot pow sqrt erf erfc lgamma tgamma ceil floor \
        nearbyint rint lrint llrint round lround llround trunc fmod remainder remquo copysign nan nextafter fdim fmax \
        fmin fma";
    const MACROS: &str = "INFINITY NAN HUGE_VAL HUGE_VALF HUGE_VALL FP_NAN FP_INFINITE FP_ZERO FP_SUBNORMAL FP_NORMAL \
        FP_ILOGB0 FP_ILOGBNAN MATH_ERRNO MATH_ERREXCEPT math_errhandling fpclassify isnan isinf isfinite isnormal signbit \
        isgreater isgreaterequal isless islessequal islessgreater isunordered";
    let header = std::fs::read_to_string(common::root().join("include/math.h")).unwrap();
    let word = "typedef unsigned long __m_u32;";
    assert!(header.contains(word));
    // `double` and `long double` are binary32 to cpic, so the host is to compute them as `float` too
    let header = header.replace(word, "typedef uint32_t __m_u32;").replace("long double", "float").replace("double", "float");
    std::fs::write(dir.join("cpic_math.h"), header).unwrap();
    let (mut rename, mut unrename) = (String::new(), String::new());
    let mut hide = |n: &str| {
        rename += &format!("#pragma push_macro(\"{n}\")\n#undef {n}\n");
        unrename += &format!("#pragma pop_macro(\"{n}\")\n");
    };
    for m in MACROS.split_whitespace() {
        hide(m);
    }
    for n in NAMES.split_whitespace() {
        for suffix in ["", "f", "l"] {
            hide(&format!("{n}{suffix}"));
        }
    }
    for n in NAMES.split_whitespace().chain(["nexttoward"]) {
        for suffix in ["", "f", "l"] {
            rename += &format!("#define {n}{suffix} m_{n}{suffix}\n");
        }
    }
    for n in ["float_t", "double_t"] {
        rename += &format!("#define {n} m_{n}\n");
    }
    unrename += "#undef float_t\n#undef double_t\n";
    std::fs::write(dir.join("rename.h"), rename).unwrap();
    std::fs::write(dir.join("unrename.h"), unrename).unwrap();
    let exe = dir.join("math_host");
    let r = Command::new("cc")
        .args(["-O2", "-fsingle-precision-constant", "-ffp-contract=off", "-fno-builtin", "-w", "-I"])
        .arg(dir)
        .arg(common::root().join("tests/oracle/math_host.c"))
        .arg("-o")
        .arg(&exe)
        .arg("-lm")
        .output()
        .expect("run cc");
    assert!(r.status.success(), "{}", String::from_utf8_lossy(&r.stderr));
    exe
}

/// The largest error allowed, in units of the last place of the exact result.
fn limit(name: &str) -> f64 {
    match name {
        "trunc" | "floor" | "ceil" | "round" | "rint" | "logb" | "fmod" | "remainder" | "fmax" | "fmin" | "copysign"
        | "nextafter" | "fma" => 0.0,
        "sqrt" | "cbrt" | "hypot" | "fdim" => 0.5,
        "exp" | "exp2" | "log" | "log2" | "log10" | "log1p" | "pow" => 1.0,
        "erfc" => 6.0,
        "lgamma" => 10.0,
        // 0 or 1: whether any result of frexp, modf, ilogb, scalbn, remquo or the rounding to integers differs
        "parts" => 0.0,
        _ => 3.5,
    }
}

#[test]
fn accuracy_on_the_host() {
    let dir = common::scratch("math_host");
    let exe = build_host(&dir);
    let stride = std::env::var("CPIC_MATH_STRIDE").unwrap_or_else(|_| "4099".into());
    let r = Command::new(exe).args([stride.as_str(), "300000"]).output().expect("run the harness");
    assert!(r.status.success());
    let text = String::from_utf8(r.stdout).unwrap();
    let mut bad = Vec::new();
    for line in text.lines() {
        let mut w = line.split_whitespace();
        let (name, err) = (w.next().unwrap(), w.next().unwrap().parse::<f64>().unwrap());
        if err > limit(name) {
            bad.push(line.to_string());
        }
    }
    assert!(text.lines().count() >= 40, "the harness did not report every function:\n{text}");
    assert!(bad.is_empty(), "beyond the limit (name, ulps, arguments):\n{}", bad.join("\n"));
}

/// One call: the function, the bits of its arguments.
type Call = (&'static str, u32, u32, u32);

fn calls(names: &[&'static str], args: &[[f32; 3]]) -> Vec<Call> {
    let mut out = Vec::new();
    for &n in names {
        for a in args {
            out.push((n, a[0].to_bits(), a[1].to_bits(), a[2].to_bits()));
        }
    }
    out
}

/// The C expression of a call; `x`, `y`, `z` are its arguments and `k` the second one's bits as an integer.
fn expression(name: &str) -> String {
    match name {
        "fma" => "bits(fma(x, y, z))".into(),
        "pow" | "atan2" | "hypot" | "fmod" | "remainder" | "fdim" | "fmax" | "fmin" | "copysign" | "nextafter" => {
            format!("bits({name}(x, y))")
        }
        "scalbn" | "ldexp" => format!("bits({name}(x, (int)k))"),
        "frexp" => "bits(frexp(x, &e))".into(),
        "frexp_e" => "(frexp(x, &e), (unsigned long)(long)e)".into(),
        "modf" => "bits(modf(x, &w))".into(),
        "modf_i" => "(modf(x, &w), bits(w))".into(),
        "remquo" => "bits(remquo(x, y, &e))".into(),
        "remquo_q" => "(remquo(x, y, &e), (unsigned long)(long)e)".into(),
        "ilogb" | "lrint" | "lround" | "llrint" | "llround" => format!("(unsigned long){name}(x)"),
        "fpclassify" | "isnan" | "isinf" | "isfinite" | "isnormal" | "signbit" => {
            format!("(unsigned long){name}(x)")
        }
        _ => format!("bits({name}(x))"),
    }
}

/// Runs the calls in the simulator and compares each result with the host's.
fn simulate(group: &str, calls: &[Call]) {
    let device = std::env::var("CPIC_MATH_DEVICE").unwrap_or_else(|_| "18F27Q10".into());
    simulate_on(&device, group, calls);
}

fn simulate_on(device: &str, group: &str, calls: &[Call]) {
    if !common::require_sim(group) {
        return;
    }
    let dir = common::scratch(group);
    let exe = build_host(&dir);
    let mut host = Command::new(exe)
        .arg("eval")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .expect("run the harness");
    let mut input = String::new();
    for (n, a, b, c) in calls {
        // the second argument of scalbn and ldexp is an integer, not a float
        let b = if matches!(*n, "scalbn" | "ldexp") { f32::from_bits(*b) as i32 as u32 } else { *b };
        input += &format!("{n} {a:X} {b:X} {c:X}\n");
    }
    host.stdin.take().unwrap().write_all(input.as_bytes()).unwrap();
    let want = host.wait_with_output().unwrap();
    assert!(want.status.success(), "the harness failed on {group}");
    let want: Vec<u32> =
        String::from_utf8(want.stdout).unwrap().lines().map(|l| u32::from_str_radix(l, 16).unwrap()).collect();
    assert_eq!(want.len(), calls.len());

    let mut src = format!("// results: r:{}/4 done:1\n// cycles: 400000000\n#include <math.h>\n", calls.len() * 4);
    src += &format!("volatile unsigned long r[{}];\nvolatile unsigned char done;\n", calls.len());
    src += "static float f(unsigned long u) { union { float f; unsigned long u; } v; v.u = u; return v.f; }\n";
    src += "static unsigned long bits(float g) { union { float f; unsigned long u; } v; v.f = g; return v.u; }\n";
    src += &format!("static volatile const unsigned long arg[{}] = {{\n", calls.len() * 3);
    for (n, a, b, c) in calls {
        let b = if matches!(*n, "scalbn" | "ldexp") { f32::from_bits(*b) as i32 as u32 } else { *b };
        src += &format!("    0x{a:08X}UL, 0x{b:08X}UL, 0x{c:08X}UL,\n");
    }
    src += "};\n\nint main(void)\n{\n    unsigned long k;\n    float x, y, z, w;\n    int e;\n    unsigned char i;\n";
    let mut at = 0;
    while at < calls.len() {
        let name = calls[at].0;
        let n = calls[at..].iter().take_while(|c| c.0 == name).count();
        src += &format!("    for (i = {at}; i < {}; i++) {{\n", at + n);
        src += "        x = f(arg[3 * i]); k = arg[3 * i + 1]; y = f(k); z = f(arg[3 * i + 2]);\n";
        src += &format!("        r[i] = {};\n    }}\n", expression(name));
        at += n;
    }
    src += "    done = 1;\n    return 0;\n}\n";
    assert!(calls.len() <= 255);
    let path = dir.join("m.c");
    std::fs::write(&path, &src).unwrap();
    let spec = common::spec_of(&src);
    let got = common::run_cpic_on(&path, &spec, group, device).unwrap_or_else(|e| panic!("{group}: cpic failed:\n{e}"));
    assert_eq!(common::value_of(&got[1]), 1, "{group} did not finish");
    let mut bad = Vec::new();
    for (i, (call, w)) in calls.iter().zip(&want).enumerate() {
        let g = common::value_of(&got[0][4 * i..4 * i + 4]) as u32;
        let both_nan = f32::from_bits(g).is_nan() && f32::from_bits(*w).is_nan();
        if g != *w && !both_nan {
            bad.push(format!("{}(0x{:08X}, 0x{:08X}, 0x{:08X}) gave 0x{g:08X}, the host 0x{w:08X}", call.0, call.1, call.2, call.3));
        }
    }
    assert!(bad.is_empty(), "{group}:\n{}", bad.join("\n"));
}

const NAN: f32 = f32::NAN;
const INF: f32 = f32::INFINITY;

/// Arguments of a function of one number: ordinary ones, the ends of the ranges and the values that are errors.
const ONE: [[f32; 3]; 15] = [
    [35.0355, 0.0, 0.0],
    [0.0, 0.0, 0.0],
    [-0.0, 0.0, 0.0],
    [0.3, 0.0, 0.0],
    [-0.7, 0.0, 0.0],
    [1.0, 0.0, 0.0],
    [1.5, 0.0, 0.0],
    [-2.5, 0.0, 0.0],
    [7.25, 0.0, 0.0],
    [100.0, 0.0, 0.0],
    [-34.5, 0.0, 0.0],
    [3.0e9, 0.0, 0.0],
    [1.0e-20, 0.0, 0.0],
    [INF, 0.0, 0.0],
    [NAN, 0.0, 0.0],
];

const TWO: [[f32; 3]; 14] = [
    [0.0, 0.0, 1.0],
    [2.0, 10.0, -1024.0],
    [1.5, -2.25, 3.375],
    [-8.0, 3.0, 24.0],
    [-8.0, 0.5, 4.0],
    [1.0e30, 3.0e-5, -1.0e20],
    [100000.0, 0.3, -30000.0],
    [5.5, 2.0, -11.0],
    [-7.0, -0.0, 0.5],
    [INF, -2.0, 1.0],
    [3.0, INF, -INF],
    [NAN, 1.0, 2.0],
    [1.2e-38, 1.5e-38, 0.0],
    [1.0000001, 1.0000001, -1.0000002],
];

#[test]
fn trigonometry_in_the_simulator() {
    let big = [[0.7855, 0.0, 0.0], [1.5707964, 0.0, 0.0], [31416.0, 0.0, 0.0], [1.0e22, 0.0, 0.0], [3.4e38, 0.0, 0.0], [-4.0, 0.0, 0.0]];
    let mut c = calls(&["sin", "cos", "tan"], &ONE);
    c.extend(calls(&["sin", "cos", "tan"], &big));
    c.extend(calls(&["asin", "acos", "atan"], &ONE));
    c.extend(calls(&["atan2"], &TWO));
    simulate("math_trig", &c);
}

#[test]
fn exponentials_in_the_simulator() {
    let mut c = calls(&["exp", "exp2", "expm1", "log", "log2", "log10", "log1p"], &ONE);
    c.extend(calls(&["pow"], &TWO));
    c.extend(calls(&["sqrt", "cbrt"], &ONE));
    c.extend(calls(&["hypot"], &TWO));
    simulate("math_exp", &c);
}

#[test]
fn hyperbolic_and_gamma_in_the_simulator() {
    let mut c = calls(&["sinh", "cosh", "tanh", "asinh", "acosh", "atanh"], &ONE);
    c.extend(calls(&["erf", "erfc", "tgamma", "lgamma"], &ONE));
    simulate("math_hyp", &c);
}

#[test]
fn rounding_and_parts_in_the_simulator() {
    let mut c = calls(&["trunc", "floor", "ceil", "round", "rint", "logb", "ilogb", "frexp", "frexp_e"], &ONE);
    simulate("math_round", &c);
    c = calls(&["modf", "modf_i", "lrint", "lround", "fpclassify", "signbit"], &ONE);
    c.extend(calls(&["llrint", "llround"], &ONE[..10]));
    simulate("math_parts", &c);
}

#[test]
fn remainders_and_fma_in_the_simulator() {
    simulate("math_rem", &calls(&["fmod", "remainder", "remquo", "remquo_q", "fma"], &TWO));
    let mut c = calls(&["fdim", "fmax", "fmin", "copysign", "nextafter"], &TWO);
    c.extend(calls(&["scalbn", "ldexp"], &[[1.5, 4.0, 0.0], [-3.0, -140.0, 0.0], [1.0, 200.0, 0.0], [0.7, -3.0, 0.0]]));
    simulate("math_sign", &c);
}

/// The other two families, with fewer calls: their parts have less memory, and the dsPIC33 has the vendor's arithmetic.
#[test]
fn pic16_and_dspic_in_the_simulator() {
    let args = [[0.3, 0.0, 0.0], [7.25, 0.0, 0.0], [10000.0, 0.0, 0.0], [-34.5, 0.0, 0.0]];
    let c = calls(&["sin", "exp", "log", "sqrt"], &args);
    simulate_on("16F18076", "math_pic16", &c);
    simulate_on("DSPIC33CK64MC105", "math_dspic", &c);
}

/// `INFINITY`, `NAN` and `HUGE_VAL` are constant expressions (C99 7.12): they initialise static objects.
#[test]
fn constants_initialise_static_objects() {
    if !common::require_sim("math_constants") {
        return;
    }
    let src = "// results: r:12/4 done:1\n#include <math.h>\n\
        static const float t[2] = {NAN, HUGE_VAL};\nstatic float lim = -INFINITY;\n\
        volatile unsigned long r[3];\nvolatile unsigned char done;\n\
        static unsigned long bits(float g) { union { float f; unsigned long u; } v; v.f = g; return v.u; }\n\
        int main(void) { r[0] = bits(t[0]); r[1] = bits(t[1]); r[2] = bits(lim); done = 1; return 0; }\n";
    let path = common::scratch("math_constants").join("k.c");
    std::fs::write(&path, src).unwrap();
    let got = common::run_cpic(&path, &common::spec_of(src), "math_constants").unwrap();
    let r: Vec<u128> = got[0].chunks(4).map(common::value_of).collect();
    assert_eq!(r, [0x7FC0_0000, 0x7F80_0000, 0xFF80_0000]);
}
