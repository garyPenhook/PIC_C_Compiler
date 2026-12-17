//! Shared by the execution tests: build a C program with cpic (and with the target's own compiler as an oracle),
//! run both in the headless simulator and read the result variables back.

#![allow(dead_code)]

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Mutex, Once};

pub fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

/// A folder of this test program's own. It is removed when the program ends, unless something in it panicked: then all
/// its folders stay, for the failure to be looked into (the messages name them).
pub fn scratch(name: &str) -> PathBuf {
    static CLEANUP: Once = Once::new();
    CLEANUP.call_once(|| {
        let report = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            PANICKED.store(true, Ordering::SeqCst);
            report(info);
        }));
        // the test harness has no teardown of its own
        unsafe {
            atexit(remove_scratch);
        }
    });
    let d = std::env::temp_dir().join(format!("cpic-exec-{}-{name}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    SCRATCH.lock().unwrap_or_else(|e| e.into_inner()).push(d.clone());
    d
}

/// A folder for one run of a vendor compiler. Tests of the same program run in parallel (the plain one and the one built
/// for speed), so a folder named after the program alone would have one rewrite the source the other is compiling.
fn oracle_scratch(name: &str, compiler: &str) -> PathBuf {
    static RUN: AtomicUsize = AtomicUsize::new(0);
    scratch(&format!("{name}-{compiler}-{}", RUN.fetch_add(1, Ordering::Relaxed)))
}

static SCRATCH: Mutex<Vec<PathBuf>> = Mutex::new(Vec::new());
static PANICKED: AtomicBool = AtomicBool::new(false);

unsafe extern "C" {
    fn atexit(f: extern "C" fn()) -> std::ffi::c_int;
}

extern "C" fn remove_scratch() {
    if !PANICKED.load(Ordering::SeqCst) {
        for d in SCRATCH.lock().unwrap_or_else(|e| e.into_inner()).drain(..) {
            // a folder that will not go is only left behind
            let _ = std::fs::remove_dir_all(d);
        }
    }
}

/// True when the simulator is there. Without it the execution tests would pass without running anything, so its
/// absence is a failure unless `CPIC_ALLOW_NO_SIM=1` says it is expected.
pub fn require_sim(what: &str) -> bool {
    if sim_path().exists() {
        return true;
    }
    if std::env::var_os("CPIC_ALLOW_NO_SIM").is_some() {
        eprintln!(
            "skipped {what}: the simulator is not built ({})",
            sim_path().display()
        );
        return false;
    }
    panic!(
        "{what} needs the simulator ({}); build ../picsim, or set CPIC_ALLOW_NO_SIM=1 to skip these tests knowingly",
        sim_path().display()
    );
}

pub fn sim_path() -> PathBuf {
    std::env::var_os("CPIC_SIM")
        .map(PathBuf::from)
        .unwrap_or_else(|| root().join("../picsim/target/release/basil-sim"))
}

/// Whether `device` (with or without a `PIC` prefix, in any case) is an enhanced mid-range PIC16, by its description.
pub fn is_pic16(device: &str) -> bool {
    let name = device.to_ascii_uppercase();
    let name = name.strip_prefix("PIC").unwrap_or(&name);
    devdesc::Device::load(&root().join("devices").join(format!("{name}.toml"))).is_ok_and(|d| d.device.family == "pic16e")
}

/// Whether `device` is a dsPIC33, by its description.
pub fn is_dspic(device: &str) -> bool {
    let name = device.to_ascii_uppercase();
    devdesc::Device::load(&root().join("devices").join(format!("{name}.toml"))).is_ok_and(|d| d.device.family == "dspic33")
}

/// The XC-DSC compiler and the `xc16` folder of the device pack of a dsPIC33, used as an oracle when present.
pub fn dspic_oracle(device: &str) -> Option<(PathBuf, PathBuf)> {
    let dev = devdesc::Device::load(&root().join("devices").join(format!("{}.toml", device.to_ascii_uppercase()))).ok()?;
    let cc = std::env::var_os("CPIC_XCDSC").map(PathBuf::from).or_else(|| {
        let mut v: Vec<PathBuf> = std::fs::read_dir("/opt/microchip/xc-dsc").ok()?.filter_map(|e| e.ok()).map(|e| e.path().join("bin/xc-dsc-gcc")).filter(|p| p.is_file()).collect();
        v.sort();
        v.pop()
    })?;
    let pack = PathBuf::from(std::env::var_os("HOME")?).join(".mchp_packs/Microchip").join(&dev.device.pack);
    let mut v: Vec<PathBuf> = std::fs::read_dir(pack).ok()?.filter_map(|e| e.ok()).map(|e| e.path().join("xc16")).filter(|p| p.is_dir()).collect();
    v.sort();
    Some((cc, v.pop()?))
}

/// The PIC18 the execution tests build for: the 27Q10, unless `CPIC_TEST_DEVICE` names another part.
pub fn default_device() -> &'static str {
    static DEVICE: std::sync::LazyLock<String> =
        std::sync::LazyLock::new(|| std::env::var("CPIC_TEST_DEVICE").unwrap_or_else(|_| "18F27Q10".into()));
    &DEVICE
}

/// The target vendor's compiler and device pack, used as an oracle when present.
pub fn oracle() -> Option<(PathBuf, PathBuf)> {
    oracle_for(default_device())
}

/// The vendor compiler and the pack of `device` (the pack and version its description names, else the newest installed).
pub fn oracle_for(device: &str) -> Option<(PathBuf, PathBuf)> {
    let upper = device.to_ascii_uppercase();
    let device = upper.strip_prefix("PIC").unwrap_or(&upper);
    let dev = devdesc::Device::load(&root().join("devices").join(format!("{device}.toml")))
        .unwrap_or_else(|e| panic!("the description of {device} does not load: {e:?}"));
    let cc = std::env::var_os("CPIC_XC8")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("/opt/microchip/xc8/v4.00/bin/xc8-cc"));
    let packs = std::env::var_os("CPIC_ORACLE_DFP")
        .map(PathBuf::from)
        .or_else(|| {
            let base =
                PathBuf::from(std::env::var_os("HOME")?).join(".mchp_packs/Microchip").join(&dev.device.pack);
            let mut v: Vec<PathBuf> = std::fs::read_dir(base)
                .ok()?
                .filter_map(|e| e.ok())
                .map(|e| e.path().join("xc8"))
                .filter(|p| p.is_dir())
                .collect();
            v.sort();
            v.pop()
        })?;
    (cc.exists() && packs.is_dir()).then_some((cc, packs))
}

/// What a test program declares in its header: `// results: r8:1 r16:2` and optionally `// expect: r8=135 r16=-3`.
pub struct Spec {
    /// Name, total bytes and the size of one element (for `expect: name[i]=v`).
    pub results: Vec<(String, usize, usize)>,
    /// Result name, byte offset, width in bytes and the value.
    pub expect: Vec<(String, usize, usize, i128)>,
    pub oracle: bool,
    /// Results the oracle compiler is known to get wrong or hang on.
    pub skip: Vec<String>,
    /// Further source files of the program (`// also: b.c c.c`), beside the first one.
    pub also: Vec<String>,
}

pub fn spec_of(src: &str) -> Spec {
    let mut spec = Spec {
        results: vec![],
        expect: vec![],
        oracle: true,
        skip: vec![],
        also: vec![],
    };
    for line in src.lines().take(12) {
        if let Some(r) = line.strip_prefix("// results:") {
            for w in r.split_whitespace() {
                let (n, s) = w.split_once(':').expect("name:size");
                let (total, elem) = s.split_once('/').map_or((s, s), |(t, e)| (t, e));
                spec.results
                    .push((n.to_string(), total.parse().unwrap(), elem.parse().unwrap()));
            }
        } else if let Some(r) = line.strip_prefix("// expect:") {
            for w in r.split_whitespace() {
                let (n, v) = w.split_once('=').expect("name=value");
                let (name, idx) = match n.split_once('[') {
                    Some((b, i)) => (b, Some(i.trim_end_matches(']').parse::<usize>().unwrap())),
                    None => (n, None),
                };
                let (_, total, elem) = spec
                    .results
                    .iter()
                    .find(|r| r.0 == name)
                    .unwrap_or_else(|| panic!("expect names unknown result {name}"))
                    .clone();
                let (off, width) = match idx {
                    Some(i) => (i * elem, elem),
                    None => (0, total),
                };
                spec.expect
                    .push((name.to_string(), off, width, v.parse().unwrap()));
            }
        } else if let Some(r) = line.strip_prefix("// also:") {
            spec.also.extend(r.split_whitespace().map(String::from));
        } else if line.starts_with("// no-oracle") {
            spec.oracle = false;
        } else if let Some(r) = line.strip_prefix("// oracle-skip:") {
            spec.skip.extend(r.split_whitespace().map(String::from));
        }
    }
    assert!(
        !spec.results.is_empty(),
        "the test program has no `// results:` line"
    );
    spec
}

thread_local! {
    /// Build with one-byte pointers whatever the size (`CPIC_FORCE_BYTE_PTR`), for the test of this thread.
    static FORCE_BYTE_PTR: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

thread_local! {
    /// Build for speed (`-O2`), for the test of this thread.
    static SPEED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

thread_local! {
    /// Build without the optimiser (`-O0`), for the test of this thread.
    static UNOPTIMISED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// `check_on` with the program built without the optimiser.
pub fn check_on_unoptimised(name: &str, device: &str) {
    UNOPTIMISED.set(true);
    check_on(name, device);
    UNOPTIMISED.set(false);
}

/// `check` and `check_on` with the program built for speed: `check` for the PIC18F27Q10, with the vendor compiler's
/// results, and `check_on` for a part of another family, with the expected values.
pub fn check_speed(name: &str, other: &str) {
    SPEED.set(true);
    check(name);
    check_on(name, other);
    SPEED.set(false);
}

/// `check_on` with the one-byte program-memory pointers kept even where they make the image larger.
pub fn check_on_forced(name: &str, device: &str) {
    FORCE_BYTE_PTR.set(true);
    check_on(name, device);
    FORCE_BYTE_PTR.set(false);
}

pub fn cpic_build(src_path: &Path, out_dir: &Path, extra: &[&str]) -> Result<PathBuf, String> {
    cpic_build_for(default_device(), src_path, out_dir, extra)
}

pub fn cpic_build_for(device: &str, src_path: &Path, out_dir: &Path, extra: &[&str]) -> Result<PathBuf, String> {
    let hex = out_dir.join("cb.hex");
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_cpic"));
    cmd.arg(src_path)
        .args(["--device", device, "--save-temps", "-o"])
        .arg(&hex)
        .args(extra);
    // `// std: c23`: a program of the newer standard
    if let Some(std) = std::fs::read_to_string(src_path).ok().and_then(|t| t.lines().find_map(|l| l.strip_prefix("// std:").map(|s| s.trim().to_string()))) {
        cmd.arg(format!("-std={std}"));
    }
    if SPEED.get() {
        cmd.arg("-O2");
    }
    if UNOPTIMISED.get() {
        cmd.arg("-O0");
    }
    if FORCE_BYTE_PTR.get() {
        cmd.env("CPIC_FORCE_BYTE_PTR", "1");
    }
    let r = cmd.output().expect("run cpic");
    if r.status.success() {
        Ok(hex)
    } else {
        Err(String::from_utf8_lossy(&r.stderr).into_owned())
    }
}

/// `// cycles: N`: a program that runs longer than the usual limit, whichever compiler built it.
fn cycle_limit(source: &str) -> u64 {
    source.lines().find_map(|l| l.strip_prefix("// cycles:")).and_then(|n| n.trim().parse().ok()).unwrap_or(3_000_000)
}

fn run_sim_for(image: &Path, dump: &str, extra: &[&str], halts: bool, max_cycles: u64) -> Vec<Vec<u8>> {
    // The simulator knows the PIC18 parts; the PIC16 ones it reads from this repository's descriptions. Handing it the
    // descriptions of a PIC18 part too changes how it runs some (the vectored interrupts of the Q41).
    let pic16 = extra.windows(2).any(|w| w[0] == "--device" && (is_pic16(w[1]) || is_dspic(w[1])));
    let mut cmd = Command::new(sim_path());
    cmd.arg(image).args(extra);
    if pic16 {
        cmd.arg("--devices").arg(root().join("devices"));
    }
    let r = cmd
        .args(["--max-cycles", &max_cycles.to_string(), "--dump", dump])
        .output()
        .expect("run basil-sim");
    let text =
        String::from_utf8_lossy(&r.stdout).into_owned() + &String::from_utf8_lossy(&r.stderr);
    // Results alone do not show that `main` returned, or that the labels of the listing are where the code is.
    assert!(!halts || text.contains("stop: Halt"), "{} did not stop at __halt:\n{text}", image.display());
    let mut out = Vec::new();
    for line in text.lines() {
        // `NAME = value  (01 02 03)`; a `note:` of the simulator may look like it
        if !line.starts_with("note:")
            && let (Some(a), Some(b)) = (line.find('('), line.rfind(')'))
            && line.contains(" = ")
        {
            out.push(
                line[a + 1..b]
                    .split_whitespace()
                    .map(|h| u8::from_str_radix(h, 16).unwrap())
                    .collect(),
            );
        }
    }
    out
}

/// The bytes of each result variable after the program has run, built by cpic.
pub fn run_cpic(src_path: &Path, spec: &Spec, name: &str) -> Result<Vec<Vec<u8>>, String> {
    run_cpic_on(src_path, spec, name, default_device())
}

pub fn run_cpic_on(src_path: &Path, spec: &Spec, name: &str, device: &str) -> Result<Vec<Vec<u8>>, String> {
    // the forced build and the build for speed of a program run beside the plain one: each needs a folder of its own
    let variant = if FORCE_BYTE_PTR.get() { "-byte" } else if SPEED.get() { "-O2" } else if UNOPTIMISED.get() { "-O0" } else { "" };
    let dir = scratch(&format!("{name}{variant}"));
    let also: Vec<String> = spec
        .also
        .iter()
        .map(|f| src_path.with_file_name(f).display().to_string())
        .collect();
    let also: Vec<&str> = also.iter().map(String::as_str).collect();
    let hex = cpic_build_for(device, src_path, &dir, &also)?;
    // An enhanced mid-range object may lie across banks, which the simulator's symbol dump does not follow: read the
    // pieces by their data addresses.
    let listing = std::fs::read_to_string(hex.with_extension("S")).unwrap_or_default();
    let mut pieces: Vec<(usize, String)> = Vec::new();
    for (i, (n, size, _)) in spec.results.iter().enumerate() {
        let at = listing
            .lines()
            .find_map(|l| l.strip_prefix(&format!("C_{n} equ 0x")))
            .and_then(|r| u32::from_str_radix(r.split_whitespace().next()?, 16).ok());
        match at {
            Some(a) if is_pic16(device) && (0x20..0x70).contains(&(a & 0x7F)) => {
                let (mut a, mut left) = (a, *size as u32);
                while left > 0 {
                    let len = (0x70 - (a & 0x7F)).min(left);
                    pieces.push((i, format!("0x{a:X}:{len}")));
                    left -= len;
                    a = (a & !0x7F) + 0x80 + 0x20;
                }
            }
            _ => pieces.push((i, format!("C_{n}:{size}"))),
        }
    }
    let dump = pieces.iter().map(|(_, d)| d.as_str()).collect::<Vec<_>>().join(",");
    // `// no-halt`: the program ends in a trap, not by returning from `main`
    let source = std::fs::read_to_string(src_path).unwrap_or_default();
    let halts = !source.contains("// no-halt");
    // `// cycles: N`: a program that runs longer than the usual limit
    let cycles = cycle_limit(&source);
    let got = run_sim_for(&hex, &dump, &["--device", device], halts, cycles);
    assert_eq!(got.len(), pieces.len(), "the simulator did not print every result of {name}");
    let mut out = vec![Vec::new(); spec.results.len()];
    for ((i, _), bytes) in pieces.iter().zip(got) {
        out[*i].extend(bytes);
    }
    Ok(out)
}

/// The same, built by the vendor compiler.
pub fn run_oracle(src_path: &Path, spec: &Spec, name: &str) -> Option<Vec<Vec<u8>>> {
    match try_oracle(src_path, spec, name) {
        Ok(v) => v,
        Err(e) => panic!("the oracle compiler rejected {name}:\n{e}"),
    }
}

/// `Ok(None)` when there is no oracle, `Err` with its messages when it rejects the program.
pub fn try_oracle(
    src_path: &Path,
    spec: &Spec,
    name: &str,
) -> Result<Option<Vec<Vec<u8>>>, String> {
    try_oracle_on(src_path, spec, name, default_device())
}

pub fn try_oracle_on(
    src_path: &Path,
    spec: &Spec,
    name: &str,
    device: &str,
) -> Result<Option<Vec<Vec<u8>>>, String> {
    if is_dspic(device) {
        return try_oracle_dspic(src_path, spec, name, device);
    }
    let Some((cc, dfp)) = oracle_for(device) else {
        return Ok(None);
    };
    let dir = oracle_scratch(name, "xc8");
    let elf = dir.join("o.elf");
    // the vendor start-up code restarts the program when main returns, which clears the results: park instead
    let wrapped = dir.join("o.c");
    let src = std::fs::read_to_string(src_path).map_err(|e| e.to_string())?;
    std::fs::write(&wrapped, format!("#define main cb_user_main\n#line 1\n{src}\n#undef main\nint main(void) {{ cb_user_main(); for (;;) ; }}\n")).map_err(|e| e.to_string())?;
    let r = Command::new(cc)
        .args([format!("-mcpu={device}").as_str(), "-std=c99", "-O1"])
        .arg(format!("-mdfp={}", dfp.display()))
        .arg(&wrapped)
        .arg(format!("-I{}", src_path.parent().unwrap().display()))
        .arg(format!("-I{}", root().join("tests/oracle").display()))
        .args(spec.also.iter().map(|f| src_path.with_file_name(f)))
        .arg("-o")
        .arg(dir.join("o.hex"))
        .output()
        .map_err(|e| e.to_string())?;
    if !r.status.success() || !elf.exists() {
        let text =
            String::from_utf8_lossy(&r.stdout).into_owned() + &String::from_utf8_lossy(&r.stderr);
        return Err(text
            .lines()
            .filter(|l| l.contains("error"))
            .collect::<Vec<_>>()
            .join("\n"));
    }
    let sym = std::fs::read_to_string(dir.join("o.sym")).map_err(|e| e.to_string())?;
    let addrs: BTreeMap<&str, &str> = sym
        .lines()
        .filter_map(|l| {
            let mut p = l.split_whitespace();
            Some((p.next()?, p.next()?))
        })
        .collect();
    // An enhanced mid-range object may lie across banks (linear data memory): read it in banked pieces.
    let mut pieces: Vec<(usize, String)> = Vec::new();
    for (i, (n, size, _)) in spec.results.iter().enumerate() {
        let a = u32::from_str_radix(addrs[format!("_{n}").as_str()], 16).unwrap();
        if is_pic16(device) && a >= 0x2000 {
            let (mut k, end) = (a - 0x2000, a - 0x2000 + *size as u32);
            while k < end {
                let (bank, off) = (k / 80, k % 80);
                let len = (80 - off).min(end - k);
                pieces.push((i, format!("0x{:X}:{len}", bank * 0x80 + 0x20 + off)));
                k += len;
            }
        } else {
            pieces.push((i, format!("0x{a:X}:{size}")));
        }
    }
    let dump = pieces.iter().map(|(_, d)| d.as_str()).collect::<Vec<_>>().join(",");
    let _ = name;
    let cycles = cycle_limit(&src);
    let got = run_sim_for(&elf, &dump, &["--device", device], false, cycles);
    let mut out = vec![Vec::new(); spec.results.len()];
    for ((i, _), bytes) in pieces.iter().zip(got) {
        out[*i].extend(bytes);
    }
    Ok(Some(out))
}

/// The same, built by XC-DSC for a dsPIC33: its start-up code runs, `main` is wrapped so the program parks when it returns.
fn try_oracle_dspic(src_path: &Path, spec: &Spec, name: &str, device: &str) -> Result<Option<Vec<Vec<u8>>>, String> {
    let Some((cc, dfp)) = dspic_oracle(device) else {
        return Ok(None);
    };
    let dir = oracle_scratch(name, "xcdsc");
    let elf = dir.join("o.elf");
    let wrapped = dir.join("o.c");
    let src = std::fs::read_to_string(src_path).map_err(|e| e.to_string())?;
    std::fs::write(&wrapped, format!("#define main cb_user_main\n#line 1\n{src}\n#undef main\nint main(void) {{ cb_user_main(); for (;;) ; }}\n")).map_err(|e| e.to_string())?;
    let cpu = device.to_ascii_uppercase().trim_start_matches("DSPIC").to_string();
    let gld = ["dsPIC33C", "dsPIC33E"].iter().map(|d| dfp.join("support").join(d).join("gld").join(format!("p{cpu}.gld"))).find(|p| p.is_file()).ok_or("no linker script")?;
    let r = Command::new(&cc)
        .args([format!("-mcpu={cpu}").as_str(), "-std=c99", "-O1", "-funsigned-char", "-D__XC_ORACLE__"])
        .arg(format!("-mdfp={}", dfp.display()))
        .arg(&wrapped)
        .arg(format!("-I{}", src_path.parent().unwrap().display()))
        .arg(format!("-I{}", root().join("tests/oracle").display()))
        .args(spec.also.iter().map(|f| src_path.with_file_name(f)))
        .arg(format!("-Wl,-T,{}", gld.display()))
        .arg("-o")
        .arg(&elf)
        .output()
        .map_err(|e| e.to_string())?;
    if !r.status.success() || !elf.exists() {
        let text = String::from_utf8_lossy(&r.stdout).into_owned() + &String::from_utf8_lossy(&r.stderr);
        return Err(text.lines().filter(|l| l.contains("error") || l.contains("undefined")).collect::<Vec<_>>().join("\n"));
    }
    let conv = Command::new(cc.with_file_name("xc-dsc-bin2hex")).arg("-a").arg(format!("-mdfp={}", dfp.display())).arg(&elf).output().map_err(|e| e.to_string())?;
    if !conv.status.success() {
        return Err(String::from_utf8_lossy(&conv.stderr).into_owned());
    }
    // the simulator does not read the symbols of this ELF file: the addresses come from the linker's own tool
    let nm = Command::new(cc.with_file_name("xc-dsc-nm")).arg(&elf).output().map_err(|e| e.to_string())?;
    let nm = String::from_utf8_lossy(&nm.stdout).into_owned();
    let addrs: BTreeMap<&str, &str> = nm.lines().filter_map(|l| {
        let mut p = l.split_whitespace();
        let (a, _, n) = (p.next()?, p.next()?, p.next()?);
        Some((n, a))
    }).collect();
    let mut dump = Vec::new();
    for (n, size, _) in &spec.results {
        let a = addrs.get(format!("_{n}").as_str()).ok_or_else(|| format!("the oracle build has no symbol _{n}"))?;
        dump.push(format!("0x{:X}:{size}", u32::from_str_radix(a, 16).map_err(|e| e.to_string())?));
    }
    Ok(Some(run_sim_for(&elf, &dump.join(","), &["--device", device], false, cycle_limit(&src))))
}

pub fn value_of(bytes: &[u8]) -> u128 {
    bytes
        .iter()
        .rev()
        .fold(0u128, |a, b| (a << 8) | u128::from(*b))
}

/// Builds and runs `tests/c/<name>.c`: the results must equal the expected values and the oracle's.
pub fn check(name: &str) {
    check_path(name, &root().join("tests/c").join(format!("{name}.c")));
}

/// Builds `tests/c/<name>.c` for another part and compares its results with the expected values (no oracle).
pub fn check_on(name: &str, device: &str) {
    check_path_on(name, &root().join("tests/c").join(format!("{name}.c")), device);
}

/// The same for a program anywhere.
pub fn check_path_on(name: &str, path: &Path, device: &str) {
    if !require_sim(name) {
        return;
    }
    let spec = spec_of(&std::fs::read_to_string(path).unwrap());
    let got = run_cpic_on(path, &spec, &format!("{name}-{device}"), device)
        .unwrap_or_else(|e| panic!("cpic failed on {name} for {device}:\n{e}"));
    let problems = unexpected(&spec, &got);
    assert!(problems.is_empty(), "{name} on {device}:\n  {}", problems.join("\n  "));
}

/// The expected values the results do not have.
fn unexpected(spec: &Spec, got: &[Vec<u8>]) -> Vec<String> {
    let mut problems = Vec::new();
    for (n, off, width, want) in &spec.expect {
        let i = spec.results.iter().position(|(r, _, _)| r == n).unwrap();
        let m = 1i128 << (width * 8);
        let want = want.rem_euclid(m) as u128;
        let v = value_of(&got[i][*off..*off + *width]);
        if v != want {
            problems.push(format!(
                "{n} at byte {off}: cpic gave {v} (0x{v:X}), expected {want} (0x{want:X})"
            ));
        }
    }
    problems
}

/// The same for a program anywhere: `name` is only used in messages and scratch folders.
pub fn check_path(name: &str, path: &Path) {
    if !require_sim(name) {
        return;
    }
    let path = path.to_path_buf();
    let src = std::fs::read_to_string(&path).unwrap();
    let spec = spec_of(&src);
    let got = match run_cpic(&path, &spec, name) {
        Ok(g) => g,
        Err(e) => panic!("cpic failed on {name}:\n{e}"),
    };
    let mut problems = unexpected(&spec, &got);
    if spec.oracle {
        match run_oracle(&path, &spec, name) {
            Some(theirs) => {
                for (i, (n, _, _)) in spec.results.iter().enumerate() {
                    if got[i] != theirs[i] && !spec.skip.contains(n) {
                        let diff: Vec<String> = got[i]
                            .iter()
                            .zip(&theirs[i])
                            .enumerate()
                            .filter(|(_, (a, b))| a != b)
                            .map(|(k, (a, b))| format!("byte {k}: cpic {a:02X}, oracle {b:02X}"))
                            .collect();
                        problems.push(format!(
                            "{n}: cpic and the oracle compiler differ at {}",
                            diff.join("; ")
                        ));
                    }
                }
            }
            None => eprintln!(
                "note: no oracle compiler for {name}; only the expected values were checked"
            ),
        }
    }
    assert!(problems.is_empty(), "{name}:\n  {}", problems.join("\n  "));
}

/// Builds a program for `device`, runs it, and compares its results with the expected values and, unless the program
/// opts out, with the vendor compiler's build for the same part. `Err` holds what differs.
pub fn compare_on(name: &str, path: &Path, device: &str) -> Result<(), String> {
    compare_on_with(name, path, device, true)
}

/// The same, with the vendor compiler's build only when `oracle` says so.
pub fn compare_on_with(name: &str, path: &Path, device: &str, oracle: bool) -> Result<(), String> {
    let spec = spec_of(&std::fs::read_to_string(path).unwrap());
    let got = run_cpic_on(path, &spec, &format!("{name}-{device}"), device)?;
    let mut problems = unexpected(&spec, &got);
    if spec.oracle && oracle {
        match try_oracle_on(path, &spec, &format!("{name}-{device}"), device) {
            Ok(Some(theirs)) => {
                for (i, (n, _, _)) in spec.results.iter().enumerate() {
                    if got[i] != theirs[i] && !spec.skip.contains(n) {
                        let diff: Vec<String> = got[i].iter().zip(&theirs[i]).enumerate().filter(|(_, (a, b))| a != b).map(|(k, (a, b))| format!("[{k}] cpic {a:02X} oracle {b:02X}")).collect();
                        // the hand-computed values decide when the program has them: the vendor compiler's PIC16 output is not
                        // always right (a call through a function pointer with arguments, for one)
                        if spec.expect.is_empty() || is_dspic(device) {
                            problems.push(format!("{n}: {}", diff.join(", ")));
                        } else {
                            eprintln!("note: {name} on {device}: {n} differs from the oracle: {}", diff.join(", "));
                        }
                    }
                }
            }
            Ok(None) => {}
            Err(e) => problems.push(format!("the oracle compiler rejected it: {e}")),
        }
    }
    if problems.is_empty() { Ok(()) } else { Err(problems.join("\n  ")) }
}

