//! Differential fuzzing of the integer core: random expressions over typed volatile variables, built by cpic and by the
//! target's own compiler, run in the simulator, compared bit for bit. The generator avoids undefined behaviour
//! (divisors are 1..127, shift counts are masked, the left operand of `<<` is unsigned) so every difference is a bug.
//!
//! `CPIC_FUZZ_ROUNDS=n` runs n programs (default 12); `CPIC_FUZZ_SEED=s` picks the first seed.

mod common;

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        // splitmix64
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
    fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }
    fn pick<'a, T>(&mut self, v: &'a [T]) -> &'a T {
        &v[self.below(v.len() as u64) as usize]
    }
}

/// A C integer type of the target: width in bits and signedness.
#[derive(Clone, Copy, PartialEq, Debug)]
struct Ty {
    bits: u32,
    signed: bool,
}
const INT: Ty = Ty {
    bits: 16,
    signed: true,
};
const LONG: Ty = Ty {
    bits: 32,
    signed: true,
};

fn wrap(v: i128, t: Ty) -> i128 {
    let m = 1i128 << t.bits;
    let r = v.rem_euclid(m);
    if t.signed && r >= m / 2 { r - m } else { r }
}
fn promote(t: Ty) -> Ty {
    if t.bits < 16 { INT } else { t }
}
/// C99 6.3.1.8 for the widths 16 and 32.
fn common(a: Ty, b: Ty) -> Ty {
    let (a, b) = (promote(a), promote(b));
    if a == b {
        return a;
    }
    if a.signed == b.signed {
        return if a.bits >= b.bits { a } else { b };
    }
    let (u, s) = if a.signed { (b, a) } else { (a, b) };
    if u.bits >= s.bits { u } else { s }
}

/// (C type name, variable prefix, type)
const TYPES: [(&str, &str, Ty); 6] = [
    (
        "unsigned char",
        "uc",
        Ty {
            bits: 8,
            signed: false,
        },
    ),
    (
        "signed char",
        "sc",
        Ty {
            bits: 8,
            signed: true,
        },
    ),
    (
        "unsigned int",
        "ui",
        Ty {
            bits: 16,
            signed: false,
        },
    ),
    ("int", "si", INT),
    (
        "unsigned long",
        "ul",
        Ty {
            bits: 32,
            signed: false,
        },
    ),
    ("long", "sl", LONG),
];

/// Constants as written, their value and the type C99 6.4.4.1 gives them (int is 16 bits).
const CONSTS: [(&str, i128, Ty); 24] = [
    ("0", 0, INT),
    ("1", 1, INT),
    ("2", 2, INT),
    ("3", 3, INT),
    ("7", 7, INT),
    ("100", 100, INT),
    ("127", 127, INT),
    ("128", 128, INT),
    ("255", 255, INT),
    ("256", 256, INT),
    ("1000", 1000, INT),
    ("32767", 32767, INT),
    ("32768", 32768, LONG),
    ("65535", 65535, LONG),
    ("70000L", 70000, LONG),
    ("0x7FFFFFFFL", 0x7FFF_FFFF, LONG),
    (
        "0x8000",
        0x8000,
        Ty {
            bits: 16,
            signed: false,
        },
    ),
    (
        "0x80000000UL",
        0x8000_0000,
        Ty {
            bits: 32,
            signed: false,
        },
    ),
    (
        "40000u",
        40000,
        Ty {
            bits: 16,
            signed: false,
        },
    ),
    (
        "65535u",
        65535,
        Ty {
            bits: 16,
            signed: false,
        },
    ),
    (
        "4000000000UL",
        4_000_000_000,
        Ty {
            bits: 32,
            signed: false,
        },
    ),
    ("'a'", 97, INT),
    (
        "200u",
        200,
        Ty {
            bits: 16,
            signed: false,
        },
    ),
    (
        "0xFFFF",
        0xFFFF,
        Ty {
            bits: 16,
            signed: false,
        },
    ),
];

#[derive(Clone, Debug)]
enum E {
    Var(usize),
    Const(usize),
    Bin(&'static str, Box<E>, Box<E>),
    /// `a / ((b & 0x7F) | 1)` and `a % ...`
    Div(&'static str, Box<E>, Box<E>),
    /// `((cast)(a) << (b & 7))`
    Shl(&'static str, Box<E>, Box<E>),
    /// `(a >> (b & 7))`
    Shr(Box<E>, Box<E>),
    Neg(Box<E>),
    Com(Box<E>),
    Not(Box<E>),
    Cast(&'static str, Ty, Box<E>),
    Cond(Box<E>, Box<E>, Box<E>),
    /// `-<constant>` written as a negated literal
    NegConst(usize),
}

impl E {
    fn c(&self) -> String {
        match self {
            E::Var(i) => format!("{}{}", TYPES[i / 2].1, i % 2),
            E::Const(i) => CONSTS[*i].0.to_string(),
            E::NegConst(i) => format!("(-{})", CONSTS[*i].0),
            E::Bin(op, a, b) => format!("({} {op} {})", a.c(), b.c()),
            E::Div(op, a, b) => format!("({} {op} ((({}) & 0x7F) | 1))", a.c(), b.c()),
            E::Shl(cast, a, b) => format!("((({cast})({})) << (({}) & 7))", a.c(), b.c()),
            E::Shr(a, b) => format!("(({}) >> (({}) & 7))", a.c(), b.c()),
            E::Neg(a) => format!("(-({}))", a.c()),
            E::Com(a) => format!("(~({}))", a.c()),
            E::Not(a) => format!("(!({}))", a.c()),
            E::Cast(n, _, a) => format!("(({n})({}))", a.c()),
            E::Cond(c, a, b) => format!("(({}) ? ({}) : ({}))", c.c(), a.c(), b.c()),
        }
    }

    /// The value and type by C99, computed independently of the compiler under test.
    fn eval(&self, vars: &[i128]) -> (i128, Ty) {
        let conv = |(v, _): (i128, Ty), to: Ty| (wrap(v, to), to);
        match self {
            E::Var(i) => (vars[*i], TYPES[i / 2].2),
            E::Const(i) => (CONSTS[*i].1, CONSTS[*i].2),
            E::NegConst(i) => {
                let (v, t) = (CONSTS[*i].1, promote(CONSTS[*i].2));
                (wrap(-v, t), t)
            }
            E::Bin(op, a, b) => {
                let (x, y) = (a.eval(vars), b.eval(vars));
                let t = common(x.1, y.1);
                let (x, y) = (conv(x, t).0, conv(y, t).0);
                match *op {
                    "+" => (wrap(x + y, t), t),
                    "-" => (wrap(x - y, t), t),
                    "*" => (wrap(x * y, t), t),
                    "&" => (wrap(x & y, t), t),
                    "|" => (wrap(x | y, t), t),
                    "^" => (wrap(x ^ y, t), t),
                    "<" | ">" | "<=" | ">=" | "==" | "!=" => {
                        let r = match *op {
                            "<" => x < y,
                            ">" => x > y,
                            "<=" => x <= y,
                            ">=" => x >= y,
                            "==" => x == y,
                            _ => x != y,
                        };
                        (i128::from(r), INT)
                    }
                    "&&" => (i128::from(x != 0 && y != 0), INT),
                    "||" => (i128::from(x != 0 || y != 0), INT),
                    _ => unreachable!(),
                }
            }
            E::Div(op, a, b) => {
                let (x, m) = (a.eval(vars), b.eval(vars));
                // the divisor is `((m & 0x7F) | 1)`: odd, 1..127, in the type of `m` promoted with int
                let tm = common(m.1, INT);
                let divisor = (conv(m, tm).0 & 0x7F) | 1;
                let t = common(x.1, tm);
                let p = conv(x, t).0;
                (
                    wrap(if *op == "/" { p / divisor } else { p % divisor }, t),
                    t,
                )
            }
            E::Shl(cast, a, b) => {
                let (x, n) = (a.eval(vars), (b.eval(vars).0 & 7) as u32);
                let ct = match *cast {
                    "unsigned" => Ty {
                        bits: 16,
                        signed: false,
                    },
                    "unsigned long" => Ty {
                        bits: 32,
                        signed: false,
                    },
                    _ => Ty {
                        bits: 8,
                        signed: false,
                    },
                };
                let t = promote(ct);
                (wrap(conv(x, ct).0 << n, t), t)
            }
            E::Shr(a, b) => {
                let (x, n) = (a.eval(vars), (b.eval(vars).0 & 7) as u32);
                let t = promote(x.1);
                (wrap(conv(x, t).0 >> n, t), t)
            }
            E::Neg(a) => {
                let x = a.eval(vars);
                let t = promote(x.1);
                (wrap(-conv(x, t).0, t), t)
            }
            E::Com(a) => {
                let x = a.eval(vars);
                let t = promote(x.1);
                (wrap(!conv(x, t).0, t), t)
            }
            E::Not(a) => (i128::from(a.eval(vars).0 == 0), INT),
            E::Cast(n, t, a) => {
                let x = a.eval(vars);
                if *n == "_Bool" {
                    (
                        i128::from(x.0 != 0),
                        Ty {
                            bits: 8,
                            signed: false,
                        },
                    )
                } else {
                    conv(x, *t)
                }
            }
            E::Cond(c, a, b) => {
                let (x, y) = (a.eval(vars), b.eval(vars));
                let t = common(x.1, y.1);
                if c.eval(vars).0 != 0 {
                    conv(x, t)
                } else {
                    conv(y, t)
                }
            }
        }
    }
}

fn edge_value(r: &mut Rng, ty: usize) -> (String, i128) {
    let t = TYPES[ty].2;
    let (lo, hi) = if t.signed {
        (-(1i128 << (t.bits - 1)), (1i128 << (t.bits - 1)) - 1)
    } else {
        (0, (1i128 << t.bits) - 1)
    };
    let pool: Vec<i128> = vec![
        0,
        1,
        2,
        3,
        7,
        100,
        hi,
        hi - 1,
        hi / 2,
        hi / 2 + 1,
        85,
        1234 % (hi + 1),
        lo,
        lo + 1,
        -1,
        -2,
        -86,
    ]
    .into_iter()
    .filter(|v| *v >= lo && *v <= hi)
    .collect();
    let v = *r.pick(&pool);
    let suffix = ["", "", "u", "", "ul", "L"][ty];
    let text = if v == lo && t.signed {
        format!("(-{}{suffix} - 1{suffix})", -(v + 1))
    } else {
        format!("{v}{suffix}")
    };
    (text, v)
}

struct Gen<'a> {
    r: &'a mut Rng,
}

impl Gen<'_> {
    fn leaf(&mut self) -> E {
        match self.r.below(10) {
            0..=6 => E::Var(self.r.below(12) as usize),
            7 | 8 => E::Const(self.r.below(CONSTS.len() as u64) as usize),
            _ => E::NegConst(self.r.below(CONSTS.len() as u64) as usize),
        }
    }

    fn expr(&mut self, depth: u32) -> E {
        if depth == 0 {
            return self.leaf();
        }
        let a = Box::new(self.expr(depth - 1));
        match self.r.below(20) {
            0..=7 => E::Bin(
                self.r.pick(&["+", "-", "*", "&", "|", "^"]),
                a,
                Box::new(self.expr(depth - 1)),
            ),
            8 | 9 => E::Div(self.r.pick(&["/", "%"]), a, Box::new(self.expr(depth - 1))),
            10 | 11 => {
                let b = Box::new(self.expr(depth - 1));
                if self.r.below(2) == 0 {
                    E::Shl(
                        self.r.pick(&["unsigned", "unsigned long", "unsigned char"]),
                        a,
                        b,
                    )
                } else {
                    E::Shr(a, b)
                }
            }
            12 | 13 => E::Bin(
                self.r.pick(&["<", ">", "<=", ">=", "==", "!="]),
                a,
                Box::new(self.expr(depth - 1)),
            ),
            14 => E::Bin(
                self.r.pick(&["&&", "||"]),
                a,
                Box::new(self.expr(depth - 1)),
            ),
            15 => E::Neg(a),
            16 => E::Com(a),
            17 => E::Not(a),
            18 => {
                let (n, t) = *self.r.pick(&[
                    ("unsigned char", TYPES[0].2),
                    ("signed char", TYPES[1].2),
                    ("unsigned int", TYPES[2].2),
                    ("int", INT),
                    ("unsigned long", TYPES[4].2),
                    ("long", LONG),
                    ("_Bool", TYPES[0].2),
                ]);
                E::Cast(n, t, a)
            }
            _ => E::Cond(
                a,
                Box::new(self.expr(depth - 1)),
                Box::new(self.expr(depth - 1)),
            ),
        }
    }
}

fn program(seed: u64) -> (String, Vec<E>, Vec<u32>) {
    let mut r = Rng(seed);
    let n = 10;
    let mut src = String::new();
    let mut vars = Vec::new();
    for (t, (ty, p, _)) in TYPES.iter().enumerate() {
        for k in 0..2 {
            let (text, v) = edge_value(&mut r, t);
            vars.push(v);
            src.push_str(&format!("volatile {ty} {p}{k} = {text};\n"));
        }
    }
    src.push_str(&format!(
        "volatile long res[{n}];\nvolatile unsigned char done;\n\nint main(void)\n{{\n"
    ));
    let (mut exprs, mut want) = (Vec::new(), Vec::new());
    let mut g = Gen { r: &mut r };
    for k in 0..n {
        let e = g.expr(1 + (k % 3) as u32);
        src.push_str(&format!("    res[{k}] = (long){};\n", e.c()));
        want.push(wrap(e.eval(&vars).0, LONG) as u32);
        exprs.push(e);
    }
    src.push_str("    done = 1;\n    return 0;\n}\n");
    (src, exprs, want)
}

#[test]
fn random_integer_expressions_match_the_c99_rules() {
    if !common::require_sim("the fuzz test") {
        return;
    }
    let rounds: u64 = std::env::var("CPIC_FUZZ_ROUNDS")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(12);
    let first: u64 = std::env::var("CPIC_FUZZ_SEED")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(1);
    let (mut bad, mut oracle_wrong, mut skipped) = (Vec::new(), 0, 0);
    for seed in first..first + rounds {
        let (src, exprs, want) = program(seed);
        let dir = common::scratch(&format!("fuzz{seed}"));
        let path = dir.join("f.c");
        std::fs::write(&path, &src).unwrap();
        let spec = common::Spec {
            results: vec![("res".into(), exprs.len() * 4, 4), ("done".into(), 1, 1)],
            expect: vec![],
            oracle: true,
            skip: vec![],
            also: vec![],
        };
        let ours = match common::run_cpic(&path, &spec, &format!("fuzz{seed}")) {
            Ok(g) => g,
            Err(e) => panic!(
                "cpic rejected the generated program (seed {seed}, kept in {}):\n{e}",
                path.display()
            ),
        };
        assert_eq!(
            ours[1],
            vec![1],
            "cpic's program did not finish (seed {seed}, {})",
            path.display()
        );
        let theirs = match common::try_oracle(&path, &spec, &format!("fuzz{seed}")) {
            Ok(t) => t,
            Err(e) => {
                eprintln!(
                    "note: seed {seed}: the oracle compiler rejected the program: {}",
                    e.lines().next().unwrap_or("")
                );
                skipped += 1;
                None
            }
        };
        let before = bad.len();
        for k in 0..exprs.len() {
            let got = common::value_of(&ours[0][k * 4..k * 4 + 4]) as u32;
            if got != want[k] {
                bad.push(format!(
                    "seed {seed} res[{k}]: cpic {got:#010X}, C99 reference {:#010X}\n    {}",
                    want[k],
                    exprs[k].c()
                ));
            }
            if let Some(t) = &theirs {
                let o = common::value_of(&t[0][k * 4..k * 4 + 4]) as u32;
                if o != want[k] {
                    oracle_wrong += 1;
                    eprintln!(
                        "note: seed {seed} res[{k}]: the oracle compiler gives {o:#010X}, the C99 reference {:#010X} (cpic {})\n    {}",
                        want[k],
                        if got == want[k] {
                            "agrees with the reference"
                        } else {
                            "differs too"
                        },
                        exprs[k].c()
                    );
                }
            }
        }
        if bad.len() == before {
            let _ = std::fs::remove_dir_all(&dir);
        }
    }
    eprintln!(
        "fuzz: {} programs, {} expressions each; the oracle compiler rejected {skipped} and disagreed with the C99 rules on {oracle_wrong} expressions",
        rounds, 10
    );
    assert!(
        bad.is_empty(),
        "{} expression(s) differ from the C99 rules:\n{}",
        bad.len(),
        bad.join("\n")
    );
}

// ---- side effects: assignment, compound assignment, ++/--, ?:, &&, || as values --------------------------------------------
//
// Reference: an interpreter that evaluates operands left to right and applies each effect where it occurs, which is the
// order docs/DIALECT.md promises. The vendor compiler is not used here: C leaves most of these orders open.

const SV: [(&str, &str, Ty); 4] = [
    ("int", "a", INT),
    (
        "unsigned char",
        "b",
        Ty {
            bits: 8,
            signed: false,
        },
    ),
    ("long", "c", LONG),
    (
        "signed char",
        "d",
        Ty {
            bits: 8,
            signed: true,
        },
    ),
];

#[derive(Clone, Debug)]
enum X {
    Var(usize),
    /// A literal of type int (or long when it does not fit)
    Lit(i64),
    Bin(&'static str, Box<X>, Box<X>),
    Assign(usize, Box<X>),
    Compound(usize, &'static str, Box<X>),
    IncDec(usize, i32, bool),
    Cond(Box<X>, Box<X>, Box<X>),
    Neg(Box<X>),
    Not(Box<X>),
    Cast(usize, Box<X>),
}

fn lit_ty(v: i64) -> Ty {
    // a negative literal is a unary minus on a positive one: -32768 is the long 32768 negated
    if (-32767..=32767).contains(&v) {
        INT
    } else {
        LONG
    }
}

impl X {
    fn c(&self) -> String {
        match self {
            X::Var(i) => SV[*i].1.to_string(),
            X::Lit(v) => {
                if *v < 0 {
                    format!("({v}{})", if lit_ty(*v) == LONG { "L" } else { "" })
                } else {
                    format!("{v}{}", if lit_ty(*v) == LONG { "L" } else { "" })
                }
            }
            X::Bin(op, a, b) => format!("({} {op} {})", a.c(), b.c()),
            X::Assign(v, e) => format!("({} = {})", SV[*v].1, e.c()),
            X::Compound(v, op, e) => format!("({} {op}= {})", SV[*v].1, e.c()),
            X::IncDec(v, d, pre) => {
                let op = if *d > 0 { "++" } else { "--" };
                if *pre {
                    format!("({op}{})", SV[*v].1)
                } else {
                    format!("({}{op})", SV[*v].1)
                }
            }
            X::Cond(c, a, b) => format!("({} ? {} : {})", c.c(), a.c(), b.c()),
            X::Neg(a) => format!("(-{})", a.c()),
            X::Not(a) => format!("(!{})", a.c()),
            X::Cast(t, a) => format!("(({}){})", TYPES[*t].0, a.c()),
        }
    }

    /// The static type, without evaluating anything.
    fn ty(&self) -> Ty {
        match self {
            X::Var(i) => SV[*i].2,
            X::Lit(v) => lit_ty(*v),
            X::Bin(op, a, b) => match *op {
                "&&" | "||" | "<" | ">" | "<=" | ">=" | "==" | "!=" => INT,
                _ => common(a.ty(), b.ty()),
            },
            X::Assign(v, _) | X::Compound(v, ..) | X::IncDec(v, ..) => SV[*v].2,
            X::Cond(_, a, b) => common(a.ty(), b.ty()),
            X::Neg(a) => promote(a.ty()),
            X::Not(_) => INT,
            X::Cast(t, _) => TYPES[*t].2,
        }
    }

    fn eval(&self, st: &mut [i128; 4]) -> i128 {
        let conv = |v: i128, to: Ty| wrap(v, to);
        match self {
            X::Var(i) => st[*i],
            X::Lit(v) => i128::from(*v),
            X::Bin(op, a, b) => {
                let (ta, tb) = (a.ty(), b.ty());
                match *op {
                    "&&" => {
                        let x = a.eval(st);
                        if x == 0 {
                            0
                        } else {
                            i128::from(b.eval(st) != 0)
                        }
                    }
                    "||" => {
                        let x = a.eval(st);
                        if x != 0 {
                            1
                        } else {
                            i128::from(b.eval(st) != 0)
                        }
                    }
                    _ => {
                        let x = a.eval(st);
                        let y = b.eval(st);
                        let t = common(ta, tb);
                        let (x, y) = (conv(x, t), conv(y, t));
                        match *op {
                            "+" => wrap(x + y, t),
                            "-" => wrap(x - y, t),
                            "*" => wrap(x * y, t),
                            "&" => wrap(x & y, t),
                            "|" => wrap(x | y, t),
                            "^" => wrap(x ^ y, t),
                            "<" => i128::from(x < y),
                            ">" => i128::from(x > y),
                            "<=" => i128::from(x <= y),
                            ">=" => i128::from(x >= y),
                            "==" => i128::from(x == y),
                            _ => i128::from(x != y),
                        }
                    }
                }
            }
            X::Assign(v, e) => {
                let r = e.eval(st);
                st[*v] = conv(r, SV[*v].2);
                st[*v]
            }
            X::Compound(v, op, e) => {
                // the old value is read before the right side runs
                let old = st[*v];
                let r = e.eval(st);
                let t = common(SV[*v].2, e.ty());
                let (x, y) = (conv(old, t), conv(r, t));
                let res = match *op {
                    "+" => wrap(x + y, t),
                    "-" => wrap(x - y, t),
                    "*" => wrap(x * y, t),
                    "&" => wrap(x & y, t),
                    "|" => wrap(x | y, t),
                    _ => wrap(x ^ y, t),
                };
                st[*v] = conv(res, SV[*v].2);
                st[*v]
            }
            X::IncDec(v, d, pre) => {
                let old = st[*v];
                st[*v] = conv(old + i128::from(*d), SV[*v].2);
                if *pre { st[*v] } else { old }
            }
            X::Cond(c, a, b) => {
                let t = common(a.ty(), b.ty());
                let taken = if c.eval(st) != 0 {
                    a.eval(st)
                } else {
                    b.eval(st)
                };
                conv(taken, t)
            }
            X::Neg(a) => {
                let t = promote(a.ty());
                wrap(-conv(a.eval(st), t), t)
            }
            X::Not(a) => i128::from(a.eval(st) == 0),
            X::Cast(t, a) => {
                let v = a.eval(st);
                conv(v, TYPES[*t].2)
            }
        }
    }
}

fn gen_x(r: &mut Rng, depth: u32) -> X {
    let var = |r: &mut Rng| r.below(4) as usize;
    if depth == 0 {
        return if r.below(3) == 0 {
            X::Lit(*r.pick(&[
                0i64, 1, 2, 3, 5, 100, 127, 128, 255, 1000, 32767, 40000, -1, -2, -100, -32768,
                70000,
            ]))
        } else {
            X::Var(var(r))
        };
    }
    match r.below(16) {
        0..=3 => X::Bin(
            r.pick(&["+", "-", "*", "&", "|", "^"]),
            Box::new(gen_x(r, depth - 1)),
            Box::new(gen_x(r, depth - 1)),
        ),
        4 => X::Bin(
            r.pick(&["<", ">", "<=", ">=", "==", "!="]),
            Box::new(gen_x(r, depth - 1)),
            Box::new(gen_x(r, depth - 1)),
        ),
        5 | 6 => X::Bin(
            r.pick(&["&&", "||"]),
            Box::new(gen_x(r, depth - 1)),
            Box::new(gen_x(r, depth - 1)),
        ),
        7 | 8 => X::Assign(var(r), Box::new(gen_x(r, depth - 1))),
        9 | 10 => X::Compound(
            var(r),
            r.pick(&["+", "-", "*", "&", "|", "^"]),
            Box::new(gen_x(r, depth - 1)),
        ),
        11 => X::IncDec(
            var(r),
            if r.below(2) == 0 { 1 } else { -1 },
            r.below(2) == 0,
        ),
        12 | 13 => X::Cond(
            Box::new(gen_x(r, depth - 1)),
            Box::new(gen_x(r, depth - 1)),
            Box::new(gen_x(r, depth - 1)),
        ),
        14 => X::Neg(Box::new(gen_x(r, depth - 1))),
        _ => {
            if r.below(2) == 0 {
                X::Not(Box::new(gen_x(r, depth - 1)))
            } else {
                X::Cast(r.below(6) as usize, Box::new(gen_x(r, depth - 1)))
            }
        }
    }
}

#[test]
fn random_side_effects_follow_the_documented_order() {
    if !common::require_sim("the fuzz test") {
        return;
    }
    let rounds: u64 = std::env::var("CPIC_FUZZ_ROUNDS")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(12);
    let first: u64 = std::env::var("CPIC_FUZZ_SEED")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(1);
    let mut bad = Vec::new();
    for seed in first..first + rounds {
        let mut r = Rng(seed ^ 0xABCD_1234);
        let mut st = [0i128; 4];
        let mut src = String::from(
            "volatile long res[16];\nvolatile unsigned char done;\n\nint main(void)\n{\n",
        );
        for (i, (ty, name, t)) in SV.iter().enumerate() {
            let (text, v) = edge_value(&mut r, [3, 0, 5, 1][i]);
            st[i] = wrap(v, *t);
            src.push_str(&format!("    {ty} {name} = {text};\n"));
        }
        let mut want = Vec::new();
        let mut shown = Vec::new();
        for k in 0..12 {
            let e = gen_x(&mut r, 1 + (k % 3) as u32);
            let v = e.eval(&mut st);
            src.push_str(&format!("    res[{k}] = (long){};\n", e.c()));
            want.push(wrap(v, LONG) as u32);
            shown.push(e.c());
        }
        for (i, (_, name, _)) in SV.iter().enumerate() {
            src.push_str(&format!("    res[{}] = {name};\n", 12 + i));
            want.push(wrap(st[i], LONG) as u32);
            shown.push(format!("final value of {name}"));
        }
        src.push_str("    done = 1;\n    return 0;\n}\n");
        let dir = common::scratch(&format!("sfuzz{seed}"));
        let path = dir.join("s.c");
        std::fs::write(&path, &src).unwrap();
        let spec = common::Spec {
            results: vec![("res".into(), 64, 4), ("done".into(), 1, 1)],
            expect: vec![],
            oracle: false,
            skip: vec![],
            also: vec![],
        };
        let ours = match common::run_cpic(&path, &spec, &format!("sfuzz{seed}")) {
            Ok(g) => g,
            Err(e) => panic!(
                "cpic rejected the generated program (seed {seed}, kept in {}):\n{e}",
                path.display()
            ),
        };
        assert_eq!(
            ours[1],
            vec![1],
            "the program did not finish (seed {seed}, {})",
            path.display()
        );
        let before = bad.len();
        for k in 0..want.len() {
            let got = common::value_of(&ours[0][k * 4..k * 4 + 4]) as u32;
            if got != want[k] {
                bad.push(format!("seed {seed} res[{k}]: cpic {got:#010X}, reference {:#010X}   [{}]  (program kept in {})", want[k], shown[k], path.display()));
            }
        }
        if bad.len() == before {
            let _ = std::fs::remove_dir_all(&dir);
        }
    }
    assert!(
        bad.is_empty(),
        "{} value(s) differ from the left-to-right reference:\n{}",
        bad.len(),
        bad.join("\n")
    );
}
