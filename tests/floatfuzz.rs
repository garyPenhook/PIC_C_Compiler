//! Differential test of the floating-point library: random operands go through the compiled routines in the simulator and
//! through the host's `f32`, bit for bit. The library's rules are IEEE single precision, round to nearest even, with
//! denormal operands read as zero and too-small results made zero (sign kept); a NaN result only has to be a NaN.
//!
//! `CPIC_FUZZ_ROUNDS=n` runs n programs (default 3); `CPIC_FUZZ_SEED=s` picks the first seed.

mod common;

const N: usize = 16;
const OPS: usize = 12;

fn splitmix(s: &mut u64) -> u64 {
    *s = s.wrapping_add(0x9E37_79B9_7F4A_7C15);
    let mut z = *s;
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

/// A float bit pattern: mostly ordinary numbers, with the awkward ones (zeros, ones, infinities, NaNs, denormals, the
/// largest and smallest normals) mixed in.
fn operand(s: &mut u64) -> u32 {
    let r = splitmix(s);
    let sign = ((r >> 40) as u32 & 1) << 31;
    match r % 16 {
        0 => sign,
        1 => sign | 0x7F80_0000,
        2 => sign | 0x7FC0_0000 | (r >> 8) as u32 & 0x3F_FFFF,
        3 => sign | (r >> 8) as u32 & 0x7F_FFFF,
        4 => sign | 0x3F80_0000,
        5 => sign | 0x7F7F_FFFF,
        6 => sign | 0x0080_0000,
        7 | 8 => sign | ((120 + (r >> 8) as u32 % 16) << 23) | (r >> 16) as u32 & 0x7F_FFFF,
        _ => sign | ((1 + (r >> 8) as u32 % 254) << 23) | (r >> 16) as u32 & 0x7F_FFFF,
    }
}

fn flush(f: f32) -> f32 {
    if f.is_subnormal() { 0.0f32.copysign(f) } else { f }
}

/// What the library must give for case (`a`, `b`, integer `i`): the `OPS` results.
fn expected(a: u32, b: u32, i: i32) -> [Option<u32>; OPS] {
    let (x, y) = (flush(f32::from_bits(a)), flush(f32::from_bits(b)));
    let fl = |f: f32| if f.is_nan() { None } else { Some(flush(f).to_bits()) };
    let tol = |f: f32| if f.is_nan() { 0 } else { f as i32 as u32 };
    let toul = |f: f32| if f.is_nan() || f <= 0.0 { 0 } else { f as u32 };
    [
        fl(x + y),
        fl(x - y),
        fl(x * y),
        fl(x / y),
        Some(u32::from(x < y)),
        Some(u32::from(x <= y)),
        Some(u32::from(x == y)),
        Some(flush(i as f32).to_bits()),
        Some(flush(i as u32 as f32).to_bits()),
        Some(tol(x)),
        Some(toul(x)),
        Some(u32::from(x != y)),
    ]
}

fn program(a: &[u32], b: &[u32], iv: &[i32]) -> String {
    let list = |v: Vec<String>| v.join(", ");
    format!(
        "// results: r:{}/4\n// no-oracle\n\
volatile unsigned long a[{N}] = {{ {} }};\n\
volatile unsigned long b[{N}] = {{ {} }};\n\
volatile long iv[{N}] = {{ {} }};\n\
volatile unsigned long r[{}];\n\
static unsigned long bits(float f) {{ return *(unsigned long *)&f; }}\n\
int main(void)\n{{\n\
    unsigned char k;\n\
    for (k = 0; k < {N}; k++) {{\n\
        unsigned long ta = a[k], tb = b[k];\n\
        float x = *(float *)&ta, y = *(float *)&tb;\n\
        long i = iv[k];\n\
        unsigned long *o = (unsigned long *)&r[k * {OPS}];\n\
        o[0] = bits(x + y);\n\
        o[1] = bits(x - y);\n\
        o[2] = bits(x * y);\n\
        o[3] = bits(x / y);\n\
        o[4] = x < y;\n\
        o[5] = x <= y;\n\
        o[6] = x == y;\n\
        o[7] = bits((float)i);\n\
        o[8] = bits((float)(unsigned long)i);\n\
        o[9] = (unsigned long)(long)x;\n\
        o[10] = (unsigned long)x;\n\
        o[11] = x != y;\n\
    }}\n\
    return 0;\n}}\n",
        N * OPS * 4,
        list(a.iter().map(|v| format!("0x{v:X}UL")).collect()),
        list(b.iter().map(|v| format!("0x{v:X}UL")).collect()),
        list(iv.iter()
                .map(|v| if *v == i32::MIN { "(-2147483647L - 1)".to_string() } else { format!("{v}L") })
                .collect()),
        N * OPS,
    )
}

#[test]
fn the_float_library_matches_the_host() {
    if !common::require_sim("floatfuzz") {
        return;
    }
    let rounds: u64 = std::env::var("CPIC_FUZZ_ROUNDS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(3);
    let seed0: u64 = std::env::var("CPIC_FUZZ_SEED")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(1);
    for round in 0..rounds {
        let seed = seed0 + round;
        let mut s = seed;
        let a: Vec<u32> = (0..N).map(|_| operand(&mut s)).collect();
        let b: Vec<u32> = (0..N).map(|_| operand(&mut s)).collect();
        let iv: Vec<i32> = (0..N)
            .map(|_| match splitmix(&mut s) % 4 {
                0 => (splitmix(&mut s) % 200) as i32 - 100,
                1 => splitmix(&mut s) as i32,
                2 => (splitmix(&mut s) >> 20) as i32,
                _ => i32::MIN + (splitmix(&mut s) % 3) as i32,
            })
            .collect();
        let src = program(&a, &b, &iv);
        let dir = common::scratch(&format!("floatfuzz{seed}"));
        let path = dir.join("f.c");
        std::fs::write(&path, &src).unwrap();
        let spec = common::spec_of(&src);
        let got = common::run_cpic(&path, &spec, &format!("floatfuzz{seed}"))
            .unwrap_or_else(|e| panic!("seed {seed}: cpic failed:\n{e}"));
        let mut bad = Vec::new();
        for k in 0..N {
            let want = expected(a[k], b[k], iv[k]);
            for (j, w) in want.iter().enumerate() {
                let at = (k * OPS + j) * 4;
                let g = common::value_of(&got[0][at..at + 4]) as u32;
                let nan = f32::from_bits(g).is_nan();
                let ok = match w {
                    Some(w) => g == *w,
                    None => nan,
                };
                if !ok {
                    bad.push(format!(
                        "seed {seed} case {k} op {j}: a=0x{:08X} b=0x{:08X} i={} gave 0x{g:08X}, expected {}",
                        a[k],
                        b[k],
                        iv[k],
                        w.map_or("a NaN".into(), |w| format!("0x{w:08X}"))
                    ));
                }
            }
        }
        assert!(bad.is_empty(), "{}", bad.join("\n"));
    }
}
