//! The front end must answer every input with a program or a diagnostic, never a panic or a hang.
//! Every program in `tests/c/` is damaged in random ways and fed back in.

use cpic::front::{FrontOptions, compile_text};
use std::path::PathBuf;
use std::time::{Duration, Instant};

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n.max(1) as u64) as usize
    }
}

const JUNK: [&str; 24] = [
    "(", ")", "{", "}", "[", "]", ";", ",", "*", "&", "?", ":", "=", "#", "##", "\"", "'", "/*",
    "\\", "int", "if", "0x", "...", "->",
];

fn mutate(src: &str, r: &mut Rng) -> String {
    let chars: Vec<char> = src.chars().collect();
    let mut s = chars.clone();
    for _ in 0..1 + r.below(3) {
        if s.is_empty() {
            break;
        }
        match r.below(6) {
            0 => {
                let at = r.below(s.len());
                s.truncate(at);
            }
            1 => {
                let a = r.below(s.len());
                let b = (a + 1 + r.below(40)).min(s.len());
                s.drain(a..b);
            }
            2 => {
                let at = r.below(s.len());
                let j: Vec<char> = JUNK[r.below(JUNK.len())].chars().collect();
                for (k, c) in j.into_iter().enumerate() {
                    s.insert((at + k).min(s.len()), c);
                }
            }
            3 => {
                // duplicate a stretch
                let a = r.below(s.len());
                let b = (a + 1 + r.below(60)).min(s.len());
                let piece: Vec<char> = s[a..b].to_vec();
                let at = r.below(s.len());
                for (k, c) in piece.into_iter().enumerate() {
                    s.insert((at + k).min(s.len()), c);
                }
            }
            4 => {
                let (a, b) = (r.below(s.len()), r.below(s.len()));
                s.swap(a, b);
            }
            _ => {
                let at = r.below(s.len());
                s[at] = ['0', '9', '-', '~', '!', '<', '>', '%', '.', ' ', '\n'][r.below(11)];
            }
        }
    }
    s.into_iter().collect()
}

fn device() -> devdesc::Device {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("devices");
    devdesc::Device::load(&dir.join("18F27Q10.toml")).unwrap()
}

#[test]
fn damaged_programs_never_panic() {
    let dev = device();
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/c");
    let mut files: Vec<(String, String)> = std::fs::read_dir(dir)
        .unwrap()
        .filter_map(|e| e.ok())
        .filter(|e| e.path().extension().is_some_and(|x| x == "c"))
        .map(|e| {
            (
                e.file_name().to_string_lossy().into_owned(),
                std::fs::read_to_string(e.path()).unwrap(),
            )
        })
        .collect();
    files.sort();
    let rounds: usize = std::env::var("CPIC_ROBUST_ROUNDS")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(60);
    let mut r = Rng(0x5EED);
    let mut worst = Duration::ZERO;
    for (name, src) in &files {
        for round in 0..rounds {
            let bad = mutate(src, &mut r);
            let started = Instant::now();
            let result = std::panic::catch_unwind(|| {
                compile_text("m.c", &bad, &dev, &FrontOptions::default())
            });
            let took = started.elapsed();
            worst = worst.max(took);
            if let Err(e) = result {
                let msg = e
                    .downcast_ref::<String>()
                    .cloned()
                    .or_else(|| e.downcast_ref::<&str>().map(|s| s.to_string()))
                    .unwrap_or_default();
                let keep = std::env::temp_dir().join(format!("cpic-robust-{name}-{round}.c"));
                std::fs::write(&keep, &bad).unwrap();
                panic!(
                    "the front end panicked on a damaged {name} (round {round}, kept in {}): {msg}",
                    keep.display()
                );
            }
            assert!(
                took < Duration::from_secs(5),
                "{name} round {round} took {took:?}"
            );
        }
    }
    eprintln!(
        "robust: {} programs x {rounds} mutations, slowest {worst:?}",
        files.len()
    );
}

#[test]
fn nasty_inputs() {
    let dev = device();
    let deep = format!(
        "int main(void) {{ return {}1{}; }}",
        "(".repeat(300),
        ")".repeat(300)
    );
    let many = format!(
        "int main(void) {{ int x = 0; {} return x; }}",
        "x += 1;".repeat(5000)
    );
    let long_macro = "#define A 1\n#define B A+A+A+A+A+A+A+A\n#define C B+B+B+B+B+B+B+B\n#define D C+C+C+C+C+C+C+C\nint main(void) { return D; }".to_string();
    for src in [
        "".to_string(),
        "\0".to_string(),
        "int main(void) { return \"unterminated".to_string(),
        "/* open comment".to_string(),
        "#define f(x) f(x)\nint main(void) { return f(f(f(1))); }".to_string(),
        "#define a b\n#define b a\nint main(void) { return a; }".to_string(),
        "#include \"m.c\"\nint main(void) { return 0; }".to_string(),
        "#if\n#endif\n".to_string(),
        "int a[65535]; int main(void) { return a[1]; }".to_string(),
        "int a[2][2][2][2][2][2][2][2]; int main(void) { return a[1][1][1][1][1][1][1][1]; }".to_string(),
        "int main(void) { return 99999999999999999999; }".to_string(),
        "int main(void) { switch (1) { case 1: case 1: ; } }".to_string(),
        "int f(int a, int b, int c, int d, int e, int f2, int g, int h) { return a + b + c + d + e + f2 + g + h; } int main(void) { return f(1,2,3,4,5,6,7,8); }".to_string(),
        deep,
        many,
        long_macro,
    ] {
        let started = Instant::now();
        let r = std::panic::catch_unwind(|| compile_text("n.c", &src, &dev, &FrontOptions::default()));
        assert!(r.is_ok(), "panic on {:?}", &src[..src.len().min(60)]);
        assert!(started.elapsed() < Duration::from_secs(10), "slow on {:?}", &src[..src.len().min(60)]);
    }
}
