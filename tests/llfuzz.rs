//! Differential test of `long long`: random operands go through the compiled routines of `include/__ll.h` in the simulator and
//! through the host's `i64` and `u64`, bit for bit. The dialect's rules apply where C leaves the result open: a shift count of
//! 64 or more gives 0 (all ones for `>>` of a negative value), and division by zero gives all ones with the remainder equal to
//! the dividend.
//!
//! `CPIC_FUZZ_ROUNDS=n` runs n programs (default 3); `CPIC_FUZZ_SEED=s` picks the first seed.

mod common;

const N: usize = 8;
const OPS: usize = 24;

fn splitmix(s: &mut u64) -> u64 {
    *s = s.wrapping_add(0x9E37_79B9_7F4A_7C15);
    let mut z = *s;
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

/// Mostly random bit patterns, with the edges mixed in: zero, one, minus one, the limits, and the words' boundaries.
fn operand(s: &mut u64) -> u64 {
    let r = splitmix(s);
    match r % 12 {
        0 => 0,
        1 => 1,
        2 => u64::MAX,
        3 => 1 << 63,
        4 => (1 << 63) - 1,
        5 => 0x1_0000_0000,
        6 => 0xFFFF_FFFF,
        7 => r >> 40,
        8 => (r >> 20) | (1 << 63),
        9 => r >> 50,
        _ => splitmix(s),
    }
}

fn expected(a: u64, b: u64, n: u32) -> [u64; OPS] {
    let (x, y) = (a as i64, b as i64);
    let div = |q: u64| if b == 0 { u64::MAX } else { q };
    let sh = |v: u64, left: bool| {
        if n >= 64 {
            0
        } else if left {
            v << n
        } else {
            v >> n
        }
    };
    [
        x.wrapping_add(y) as u64,
        x.wrapping_sub(y) as u64,
        x.wrapping_mul(y) as u64,
        div(x.wrapping_div(if y == 0 { 1 } else { y }) as u64),
        if y == 0 { a } else { x.wrapping_rem(y) as u64 },
        div(a / b.max(1)),
        if b == 0 { a } else { a % b },
        a & b,
        a | b,
        a ^ b,
        sh(a, true),
        if n >= 64 { (x >> 63) as u64 } else { (x >> n) as u64 },
        sh(a, false),
        u64::from(a == b),
        u64::from(x < y),
        u64::from(a < b),
        x.wrapping_neg() as u64,
        !a,
        i64::from(a as u32 as i32) as u64,
        u64::from(a as u8),
        i64::from(b as u16 as i16) as u64,
        u64::from(b as u32),
        u64::from(x <= y),
        u64::from(x > y),
    ]
}

fn program(a: &[u64], b: &[u64], n: &[u32]) -> String {
    let hex = |v: &[u64]| {
        v.iter()
            .map(|v| format!("0x{v:X}ULL"))
            .collect::<Vec<_>>()
            .join(", ")
    };
    format!(
        "// results: r:{}/8\n\
volatile unsigned long long a[{N}] = {{ {} }};\n\
volatile unsigned long long b[{N}] = {{ {} }};\n\
volatile unsigned char sh[{N}] = {{ {} }};\n\
volatile unsigned long long r[{}];\n\
int main(void)\n{{\n\
    unsigned char k;\n\
    for (k = 0; k < {N}; k++) {{\n\
        unsigned long long ux = a[k], uy = b[k];\n\
        long long x = (long long)ux, y = (long long)uy;\n\
        unsigned char n = sh[k];\n\
        unsigned long long *o = (unsigned long long *)&r[k * {OPS}];\n\
        o[0] = x + y;\n\
        o[1] = x - y;\n\
        o[2] = x * y;\n\
        o[3] = x / y;\n\
        o[4] = x % y;\n\
        o[5] = ux / uy;\n\
        o[6] = ux % uy;\n\
        o[7] = x & y;\n\
        o[8] = x | y;\n\
        o[9] = x ^ y;\n\
        o[10] = x << n;\n\
        o[11] = x >> n;\n\
        o[12] = ux >> n;\n\
        o[13] = x == y;\n\
        o[14] = x < y;\n\
        o[15] = ux < uy;\n\
        o[16] = -x;\n\
        o[17] = ~ux;\n\
        o[18] = (long)x;\n\
        o[19] = (unsigned char)x;\n\
        o[20] = (int)y;\n\
        o[21] = (unsigned long)y;\n\
        o[22] = x <= y;\n\
        o[23] = x > y;\n\
    }}\n\
    return 0;\n}}\n",
        N * OPS * 8,
        hex(a),
        hex(b),
        n.iter().map(u32::to_string).collect::<Vec<_>>().join(", "),
        N * OPS,
    )
}

#[test]
fn long_long_matches_the_host() {
    if !common::require_sim("llfuzz") {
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
        let a: Vec<u64> = (0..N).map(|_| operand(&mut s)).collect();
        let b: Vec<u64> = (0..N).map(|_| operand(&mut s)).collect();
        let n: Vec<u32> = (0..N)
            .map(|_| match splitmix(&mut s) % 4 {
                0 => 0,
                1 => 32,
                2 => 63 + (splitmix(&mut s) % 4) as u32,
                _ => (splitmix(&mut s) % 64) as u32,
            })
            .collect();
        let src = program(&a, &b, &n);
        let dir = common::scratch(&format!("llfuzz{seed}"));
        let path = dir.join("f.c");
        std::fs::write(&path, &src).unwrap();
        let spec = common::spec_of(&src);
        let got = common::run_cpic(&path, &spec, &format!("llfuzz{seed}"))
            .unwrap_or_else(|e| panic!("seed {seed}: cpic failed:\n{e}"));
        let mut bad = Vec::new();
        for k in 0..N {
            let want = expected(a[k], b[k], n[k]);
            for (j, w) in want.iter().enumerate() {
                let at = (k * OPS + j) * 8;
                let g = common::value_of(&got[0][at..at + 8]) as u64;
                if g != *w {
                    bad.push(format!(
                        "seed {seed} case {k} op {j}: a=0x{:X} b=0x{:X} n={} gave 0x{g:X}, expected 0x{w:X}",
                        a[k], b[k], n[k]
                    ));
                }
            }
        }
        assert!(bad.is_empty(), "{}", bad.join("\n"));
    }
}
