//! Back-end driver: builds the code generator's target description from the device file, runs
//! pic-as, and prints the size report.

use crate::codegen::{Generated, Target};
use crate::ir::Program;
use devdesc::Device;
use std::path::{Path, PathBuf};
use std::process::Command;

/// Where IPEN is when it is not bit 5 of INTCON (Q10) or INTCON0 (Q41): RCON bit 7 on the PIC18(L)F2x/4xK22 (DS40001412H Register 4-1
/// p.56). PIC16 parts have no IPEN.
fn ipen_of(dev: &Device) -> Option<(String, u8)> {
    // By register name only: other registers have an IPEN field too (the PIC18-Q41's ADCON1.IPEN is the ADC's inverted precharge).
    let field = |reg: &str| dev.sfr.iter().find(|s| s.name == reg).and_then(|s| s.fields.iter().find(|f| f.name == "IPEN").map(|f| f.pos));
    if dev.device.family != "pic18" || field("INTCON").is_some() || field("INTCON0").is_some() {
        return None;
    }
    field("RCON").map(|b| ("RCON".to_string(), b))
}

/// The stack-overflow flag by the pack's name for it, when software can set it: PCON0 bit 7 on the Q10 (`R/W/HS`,
/// DS40002043F p.93). The K22's STKFUL (legacy name STKOVF) can only be cleared (DS40001412H Register 5-1, p.67;
/// access `c` in the pack), so a software-stack overflow there only resets.
fn stkovf_of(dev: &Device) -> Option<(String, u8)> {
    dev.sfr.iter().find_map(|s| {
        let f = s.fields.iter().chain(s.legacy.iter()).find(|f| f.name == "STKOVF" && f.width == 1)?;
        let i = usize::from(s.width).checked_sub(1 + usize::from(f.pos))?;
        let settable = s.access.chars().nth(i).is_some_and(|c| c == 'n' || c == 'w');
        settable.then(|| (s.name.clone(), f.pos))
    })
}

pub fn target_of(dev: &Device) -> Target {
    let mut ram: Vec<(u32, u32)> = Vec::new();
    for g in dev.memory.data.gpr.iter().filter(|g| !g.system) {
        let start = g.start.max(dev.memory.data.access_ram.end);
        if start >= g.end {
            continue;
        }
        match ram.last_mut() {
            Some(l) if l.1 == start => l.1 = g.end,
            _ => ram.push((start, g.end)),
        }
    }
    let sfr: crate::fxhash::HashMap<String, u32> = dev.sfr.iter().map(|s| (s.name.clone(), s.addr)).collect();
    let hw_context = sfr.contains_key("SHADCON");
    let data_top = dev.memory.data.gpr.iter().map(|g| g.end).chain(dev.memory.data.sfr.iter().map(|r| r.end)).max().unwrap_or(0);
    let acc = &dev.memory.data.access_sfr;
    let pic16 = (dev.device.family == "pic16e").then(|| {
        let mut gpr = Vec::new();
        let mut common = (0, 0);
        for g in dev.memory.data.gpr.iter().filter(|g| !g.system) {
            if g.start & 0x7F >= 0x70 {
                common = (g.start, g.end);
            } else {
                gpr.push((g.start, g.end));
            }
        }
        crate::codegen::Pic16Mem { gpr, common, prog_words: dev.memory.program.size, reserved: Vec::new() }
    });
    Target {
        ram,
        access: (dev.memory.data.access_ram.start, dev.memory.data.access_ram.end),
        access_sfr: (acc.start, acc.end),
        sfr,
        hw_context,
        ipen: ipen_of(dev),
        prog_bytes: if dev.device.family == "pic16e" { 0 } else { dev.memory.program.size },
        data_top,
        hw_stack: if dev.memory.hw_stack > 0 { dev.memory.hw_stack } else { crate::codegen::HW_STACK_LEVELS },
        soft_stack: None,
        linked_modules: false,
        stkovf: stkovf_of(dev),
        opt: true,
        keep_vars: false,
        debug_files: Vec::new(),
        pic16,
        dspic: (dev.device.family == "dspic33").then(|| crate::codegen::DspicMem {
            ram: dev.memory.data.gpr.iter().filter(|g| !g.system).fold((u32::MAX, 0), |a, g| (a.0.min(g.start), a.1.max(g.end))),
            prog_words: dev.memory.program.size / 2,
            vectors: dev
                .sfr
                .iter()
                .filter(|r| r.name.len() == 4 && r.name.starts_with("IFS") && r.name.as_bytes()[3].is_ascii_digit())
                .flat_map(|r| r.fields.iter())
                .filter_map(|f| f.name.strip_suffix("IF").map(str::to_string))
                .collect(),
        }),
    }
}

/// The pic-as this machine would use (see `toolchain::resolve_pic_as`), if any.
pub fn find_pic_as() -> Option<PathBuf> {
    crate::toolchain::resolve_pic_as(None).ok()
}

pub struct AsmRun {
    pub ok: bool,
    pub output: String,
}

/// A private folder for one pic-as run. Both write their intermediate files (`.o`, `.i`, `.d`, `.sdb`, `.p1`,
/// `startup.s`, ...) beside the output file, where another tool working on the program's folder can rewrite or delete them
/// in the middle of the build: an editor's asm-lsp runs `nasm` on `prog.S`, which writes `prog.o` and deletes it again, and
/// the link then fails with "can't open object file" or a damaged object. The output is written here instead, the finished
/// files are copied beside the hex (`keep_outputs`), and the folder is removed when this is dropped.
struct BuildDir(PathBuf);

impl BuildDir {
    fn new() -> Result<BuildDir, String> {
        static NEXT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let base = std::env::temp_dir();
        for _ in 0..64 {
            let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            let dir = base.join(format!("cpic-{}-{n}", std::process::id()));
            // create_dir, not create_dir_all: a folder (or link) of that name that is already there is never used.
            match std::fs::create_dir(&dir) {
                Ok(()) => return Ok(BuildDir(dir)),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(format!("cannot make a build folder in {}: {e}", base.display())),
            }
        }
        Err(format!("cannot make a build folder in {}: every name tried is taken", base.display()))
    }

    /// Where the tool writes the output named `hex`: the same file name, in this folder.
    fn output(&self, hex: &Path) -> PathBuf {
        self.0.join(hex.file_name().unwrap_or(std::ffi::OsStr::new("out.hex")))
    }

    /// Copies the files a build keeps to beside `hex`: the hex, the ELF (debug information; `-g` adds to it afterwards)
    /// and the symbol, MPLAB debug and hexmate listing files. Copied, not renamed: the temporary folder can be on another
    /// file system. A file the tool did not write is skipped, but a build without a hex is an error. pic-as and xc8-cc add
    /// `.hex` to an output name that has another or no extension (`-o out/prog` writes `out/prog.hex`), so the hex is looked
    /// for under both names. The hex is copied last, so a copy that fails part way never leaves a new hex beside the old
    /// build's debug files.
    fn keep_outputs(&self, hex: &Path) -> Result<(), String> {
        let built = self.output(hex);
        let mut hexes = vec![(built.clone(), hex.to_path_buf())];
        if built.with_extension("hex") != built {
            hexes.push((built.with_extension("hex"), hex.with_extension("hex")));
        }
        hexes.retain(|(from, _)| from.is_file());
        if hexes.is_empty() {
            return Err(format!("the assembler or linker reported success but wrote no {}", built.with_extension("hex").display()));
        }
        let others = ["elf", "sym", "cmf", "hxl"].map(|ext| (built.with_extension(ext), hex.with_extension(ext)));
        for (from, to) in others.into_iter().filter(|(from, _)| from.is_file()).chain(hexes) {
            std::fs::copy(&from, &to).map_err(|e| format!("cannot write {}: {e}", to.display()))?;
        }
        Ok(())
    }
}

impl Drop for BuildDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Finishes `cmd` (pic-as or xc8-cc, everything but the output and the inputs) with `-o` into a private `BuildDir` and
/// `inputs`, runs it, and keeps the finished files beside `hex` when it succeeds. When no private folder can be made (no
/// writable temporary folder), the tool writes beside `hex` as before 0.1.313, intermediates included.
fn run_in_build_dir(mut cmd: Command, tool: &Path, hex: &Path, inputs: &[&Path]) -> Result<AsmRun, String> {
    let dir = BuildDir::new().ok();
    let target = dir.as_ref().map_or_else(|| hex.to_path_buf(), |d| d.output(hex));
    let out = cmd.arg("-o").arg(target).args(inputs).output().map_err(|e| format!("cannot run {}: {e}", tool.display()))?;
    let mut text = String::from_utf8_lossy(&out.stdout).into_owned();
    text.push_str(&String::from_utf8_lossy(&out.stderr));
    let ok = out.status.success();
    if ok && let Some(d) = &dir {
        d.keep_outputs(hex)?;
    }
    Ok(AsmRun { ok, output: text })
}

pub fn run_pic_as(pic_as: &Path, dev: &Device, asm: &Path, dfp: &Path, hex: &Path, map: &Path) -> Result<AsmRun, String> {
    run_pic_as_with(pic_as, dev, asm, &Modules::default(), dfp, hex, map)
}

/// The assembly modules linked with the generated program, and what the assembler is told for them.
#[derive(Default)]
pub struct Modules {
    pub files: Vec<std::path::PathBuf>,
    /// `-I` and `-D` options for the modules that are preprocessed
    pub options: Vec<String>,
    /// Data RAM (start, end exclusive) the program places its objects in, which the linker must leave alone.
    pub reserved: Vec<(u32, u32)>,
}

pub fn run_pic_as_with(
    pic_as: &Path,
    dev: &Device,
    asm: &Path,
    modules: &Modules,
    dfp: &Path,
    hex: &Path,
    map: &Path,
) -> Result<AsmRun, String> {
    pic_as_run(pic_as, dev, Some(asm), modules, dfp, hex, map)
}

/// As [`run_pic_as_with`] for a program that is all assembly: the modules, and no generated file.
pub fn run_pic_as_alone(pic_as: &Path, dev: &Device, modules: &Modules, dfp: &Path, hex: &Path, map: &Path) -> Result<AsmRun, String> {
    pic_as_run(pic_as, dev, None, modules, dfp, hex, map)
}

fn pic_as_run(
    pic_as: &Path,
    dev: &Device,
    asm: Option<&Path>,
    modules: &Modules,
    dfp: &Path,
    hex: &Path,
    map: &Path,
) -> Result<AsmRun, String> {
    let cpu = dev.device.name.strip_prefix("PIC").unwrap_or(&dev.device.name).to_string();
    let mut cmd = Command::new(pic_as);
    cmd.arg(format!("-mcpu={cpu}"))
        .arg(format!("-mdfp={}", dfp.display()))
        // The configuration words keep the bits the pack leaves out of `implemented` at 1 (lower.rs), which pic-as
        // reports as "truncated by" although it writes them to the hex as given.
        .arg("-Wno-1388")
        // A `call`/`goto` past the first 2K words of the enhanced mid-range core keeps only 11 address bits on purpose
        // (PCLATH, set by the `movlp` before it, holds the rest); the assembler reports that as a fixup overflow.
        .args(if dev.device.family == "pic16e" { vec!["-Wno-2092"] } else { vec![] })
        // The map is written where it is named, so it goes beside the hex directly.
        .arg(format!("-Wl,-Map={}", map.display()));
    if !modules.files.is_empty() {
        cmd.args(&modules.options);
        cmd.args(modules.reserved.iter().filter(|(s, e)| s < e).map(|(s, e)| format!("-mreserve=ram@0x{s:X}:0x{:X}", e - 1)));
    }
    let mut inputs: Vec<&Path> = asm.into_iter().collect();
    inputs.extend(modules.files.iter().map(|p| p.as_path()));
    run_in_build_dir(cmd, pic_as, hex, &inputs)
}

/// Writes `lst`, the disassembly of the dsPIC33 program `elf` with its source lines, by the `xc-dsc-objdump` beside `gcc`.
pub fn run_objdump(gcc: &Path, dfp: &Path, elf: &Path, lst: &Path) -> Result<(), String> {
    let tool = gcc.with_file_name(format!("xc-dsc-objdump{}", std::env::consts::EXE_SUFFIX));
    // `.text` only: the rest is the vector table, one unused entry after another
    let out = Command::new(&tool)
        .arg(format!("-mdfp={}", dfp.display()))
        .args(["-d", "-S", "-j", ".text"])
        .arg(elf)
        .output()
        .map_err(|e| format!("cannot run {}: {e}", tool.display()))?;
    if !out.status.success() {
        return Err(format!("{} failed: {}", tool.display(), String::from_utf8_lossy(&out.stderr).trim()));
    }
    std::fs::write(lst, out.stdout).map_err(|e| format!("cannot write {}: {e}", lst.display()))
}

/// Assembles and links the dsPIC33 output with `xc-dsc-gcc` (no start-up code or libraries: the generated start-up is the
/// reset code) and converts the result to Intel hex.
///
pub fn run_xc_dsc(gcc: &Path, dev: &Device, asm: &Path, modules: &Modules, dfp: &Path, hex: &Path, map: &Path) -> Result<AsmRun, String> {
    let cpu = dev.device.name.strip_prefix("DSPIC").unwrap_or(&dev.device.name).to_string();
    let gld = ["dsPIC33C", "dsPIC33E", "dsPIC33F", "PIC24E", "PIC24F", "PIC24H"]
        .iter()
        .map(|d| dfp.join("support").join(d).join("gld").join(format!("p{cpu}.gld")))
        .find(|p| p.is_file())
        .ok_or_else(|| format!("no linker script p{cpu}.gld in {}", dfp.display()))?;
    let elf = hex.with_extension("elf");
    let mut cmd = Command::new(gcc);
    cmd.arg(format!("-mcpu={cpu}")).arg(format!("-mdfp={}", dfp.display()));
    cmd.arg("-nostartfiles").arg("-nodefaultlibs");
    // the assembly modules (`.S` ones preprocessed with the program's `-I` and `-D` options) are linked with the program
    cmd.args(&modules.options);
    cmd.arg(format!("-Wl,-T,{},-Map={},--no-check-sections", gld.display(), map.display())).arg("-o").arg(&elf).arg(asm);
    cmd.args(&modules.files);
    // The soft-float routines (only the archive members that are named are linked in).
    cmd.arg("-lc99-pic30-elf").arg("-lgcc");
    let out = cmd.output().map_err(|e| format!("cannot run {}: {e}", gcc.display()))?;
    let mut text = String::from_utf8_lossy(&out.stdout).into_owned();
    text.push_str(&String::from_utf8_lossy(&out.stderr));
    if !out.status.success() {
        return Ok(AsmRun { ok: false, output: text });
    }
    let bin2hex = gcc.with_file_name(format!("xc-dsc-bin2hex{}", std::env::consts::EXE_SUFFIX));
    let conv = Command::new(&bin2hex)
        .arg("-a")
        .arg(format!("-mdfp={}", dfp.display()))
        .arg(&elf)
        .output()
        .map_err(|e| format!("cannot run {}: {e}", bin2hex.display()))?;
    text.push_str(&String::from_utf8_lossy(&conv.stdout));
    text.push_str(&String::from_utf8_lossy(&conv.stderr));
    Ok(AsmRun { ok: conv.status.success() && hex.is_file(), output: text })
}

/// Occupied physical RAM bytes (variables, temporaries and scratch), counting overlays once.
/// PIC16 arrays skip SFR/common-memory holes when they cross bank boundaries.
pub fn ram_used(dev: &Device, g: &Generated) -> u32 {
    crate::codegen::occupied_ram(g, dev.device.family == "pic16e") as u32
}

/// One bar line: `label [####....]  used / size unit (pct)`.
fn usage_line(label: &str, used: u32, size: u32, unit: &str, color: bool) -> String {
    const W: usize = 24;
    let pct = if size == 0 { 0.0 } else { used as f64 * 100.0 / size as f64 };
    let filled = ((pct / 100.0 * W as f64).ceil() as usize).min(W).max(usize::from(used > 0));
    let bar = format!("{}{}", "█".repeat(filled), "░".repeat(W - filled));
    let (on, off) = match (color, pct) {
        (false, _) => ("", ""),
        (true, p) if p >= 90.0 => ("\x1b[31m", "\x1b[0m"),
        (true, p) if p >= 75.0 => ("\x1b[33m", "\x1b[0m"),
        (true, _) => ("\x1b[32m", "\x1b[0m"),
    };
    format!("  {label:<6}{on}{bar}{off}  {used:>6} / {size} {unit}  ({pct:.1}%)\n")
}

/// As [`usage_summary`], from the amounts: program memory in the part's own units, RAM in bytes.
pub fn usage_of(dev: &Device, flash: u32, ram: u32, color: bool) -> String {
    let unit = if dev.device.family == "pic16e" { "words" } else { "bytes" };
    let mut s = format!("{}:\n", dev.device.name);
    s.push_str(&usage_line("Flash", flash, dev.memory.program.size, unit, color));
    s.push_str(&usage_line("RAM", ram, dev.memory.data.usable_gpr, "bytes", color));
    s
}

/// The flash and RAM use against what the chosen device has, printed after every successful build.
pub fn usage_summary(dev: &Device, g: &Generated, color: bool) -> String {
    // The enhanced mid-range description counts program memory in 14-bit words, the PIC18 ones in bytes.
    let (flash_used, flash_size, unit) = if dev.device.family == "dspic33" {
        (g.out.words, dev.memory.program.size / 2, "words")
    } else if dev.device.family == "pic16e" {
        (g.out.words, dev.memory.program.size, "words")
    } else {
        (g.out.words * 2, dev.memory.program.size, "bytes")
    };
    let mut s = format!("{}:\n", dev.device.name);
    s.push_str(&usage_line("Flash", flash_used, flash_size, unit, color));
    s.push_str(&usage_line("RAM", ram_used(dev, g), dev.memory.data.usable_gpr, "bytes", color));
    s
}

pub fn report(dev: &Device, p: &Program, g: &Generated) -> String {
    let mut s = String::new();
    s.push_str(&format!("Program: {} words ({} bytes); cycles are static: each instruction once, a call or a jump adds the code it goes to, a counter loop with a constant count counts every pass, any other loop one pass; not a run time\n", g.out.words, g.out.words * 2));
    // Static cycles per routine (see `cycles::analyse`): every instruction once, so a loop counts as one pass; a call adds the callee, and a jump into another routine what it goes to.
    let pic16 = dev.device.family == "pic16e";
    let cy = crate::cycles::Core::of_device(&dev.device.name)
        .map(|c| crate::cycles::analyse(c, &g.out.text, &|t| if pic16 { crate::asm::words_of16(t) } else { crate::asm::words_of(t) }));
    let range = |a: u32, b: u32| if a != b { format!("{a}..{b}") } else { a.to_string() };
    for (n, w) in &g.out.func_words {
        let label = if n == "(start-up and program body)" { "__reset" } else { n.as_str() };
        let rc = cy.as_ref().and_then(|r| r.iter().find(|r| r.name == label));
        let note = rc.map(|r| {
            let inc = r.with_calls;
            let mut parts = vec![format!("{} cycles", range(r.own.straight, r.own.taken))];
            if r.calls > 0 || (inc.straight, inc.taken) != (r.own.straight, r.own.taken) {
                parts.push(format!("{} with calls", range(inc.straight, inc.taken)));
            }
            if inc.loops_once > 0 {
                parts.push(format!("{} loop{} counted once", inc.loops_once, if inc.loops_once == 1 { "" } else { "s" }));
            }
            if inc.recursive {
                parts.push("recursive".to_string());
            }
            if inc.unknown > 0 {
                parts.push(format!("{} not counted", inc.unknown));
            }
            format!("  [{}]", parts.join(", "))
        });
        s.push_str(&format!("  {:6} words  {n}{}\n", w, note.unwrap_or_default()));
        for l in rc.map(|r| r.loops.as_slice()).unwrap_or_default() {
            match l.passes {
                Some(n) => s.push_str(&format!(
                    "                 loop {}: {n} passes, {} cycles in all\n",
                    l.label,
                    range(l.total.straight, l.total.taken)
                )),
                None => s.push_str(&format!(
                    "                 loop {}: {} cycles a pass, count unknown\n",
                    l.label,
                    range(l.pass.straight, l.pass.taken)
                )),
            }
        }
    }
    let nv = p.vars.len();
    s.push_str("Data RAM:\n");
    let mut rows: Vec<(u32, String, u32)> = Vec::new();
    for (i, o) in g.objs.iter().enumerate() {
        if let Some(a) = g.layout.addr.get(i).copied().flatten() {
            let name = if i < nv { format!("{} ({})", o.name, p.vars[i].name) } else { o.name.clone() };
            rows.push((a, name, o.bytes));
        }
    }
    rows.sort();
    for (a, n, b) in rows {
        s.push_str(&format!("  0x{a:03X}  {b:3}  {n}\n"));
    }
    s.push_str(&format!("  total {} bytes (overlaid objects share addresses)\n", ram_used(dev, g)));
    s
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::codegen::{Layout, Obj, Output};

    fn device(name: &str) -> Device {
        Device::load(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../devices").join(format!("{name}.toml"))).unwrap()
    }

    /// The software-stack overflow sets STKOVF where software may set it (PCON0 on the Q10 and Q41), not the K22's
    /// clear-only STKFUL.
    #[test]
    fn stack_overflow_flag_only_when_settable() {
        assert_eq!(target_of(&device("18F27Q10")).stkovf, Some(("PCON0".to_string(), 7)));
        assert_eq!(target_of(&device("18F16Q41")).stkovf.map(|f| f.1), Some(7));
        assert_eq!(target_of(&device("18F26K22")).stkovf, None);
    }
    fn generated(ranges: &[(Option<u32>, u32)]) -> Generated {
        Generated {
            out: Output { text: String::new(), words: 0, labels: Default::default(), func_words: vec![] },
            stack_levels: 0,
            objs: ranges
                .iter()
                .enumerate()
                .map(|(i, &(_, bytes))| Obj {
                    name: format!("OBJ{i}"),
                    bytes,
                    weight: 0,
                    force_access: false,
                    zero: false,
                    owner: if i < 2 { Some(i) } else { None },
                    addressed: false,
                })
                .collect(),
            layout: Layout { addr: ranges.iter().map(|r| r.0).collect(), size: ranges.iter().map(|r| r.1).collect() },
            errors: vec![],
            debug: Default::default(),
        }
    }
    #[test]
    fn pic16_ram_total_keeps_common_bytes_distinct_from_cross_bank_arrays() {
        let dev = device("16F17146");
        let g = generated(&[(Some(0x20), 160), (None, 0), (Some(0x70), 1), (Some(0x71), 1)]);
        assert_eq!(ram_used(&dev, &g), 162);
        let summary = usage_summary(&dev, &g, false);
        assert!(summary.lines().find(|l| l.trim_start().starts_with("RAM")).unwrap().contains("162 /"), "{summary}");
    }
    #[test]
    fn bank_mapping_counts_overlaid_frames_once_and_ignores_unallocated_objects() {
        let dev = device("16F17146");
        // The second routine's frame overlays the second bank of the first frame.
        let g = generated(&[(Some(0x20), 160), (Some(0xa0), 80), (Some(0x70), 2), (Some(0x120), 3), (None, 64), (Some(0x35), 0)]);
        assert_eq!(ram_used(&dev, &g), 165);
    }
    #[test]
    fn pic18_totals_still_use_contiguous_addresses_and_count_overlays_once() {
        let dev = device("18F27Q10");
        let g = generated(&[(Some(0x100), 160), (Some(0x120), 80), (Some(0), 2), (Some(0x200), 3), (None, 64), (Some(0x35), 0)]);
        assert_eq!(ram_used(&dev, &g), 165);
    }

    #[test]
    fn build_dir_keeps_the_finished_files_and_is_removed() {
        let out = std::env::temp_dir().join(format!("cpic-builddir-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&out);
        std::fs::create_dir_all(&out).unwrap();
        let hex = out.join("prog.hex");
        let dir = BuildDir::new().unwrap();
        let (a, b) = (BuildDir::new().unwrap(), BuildDir::new().unwrap());
        assert_ne!(a.0, b.0);
        let built = dir.output(&hex);
        assert_eq!(built.parent(), Some(dir.0.as_path()));
        for ext in ["hex", "elf", "sym", "o", "i", "d"] {
            std::fs::write(built.with_extension(ext), ext).unwrap();
        }
        dir.keep_outputs(&hex).unwrap();
        let private = dir.0.clone();
        drop(dir);
        assert!(!private.exists());
        assert_eq!(std::fs::read_to_string(&hex).unwrap(), "hex");
        assert_eq!(std::fs::read_to_string(out.join("prog.elf")).unwrap(), "elf");
        assert_eq!(std::fs::read_to_string(out.join("prog.sym")).unwrap(), "sym");
        // Intermediates stay behind, and a product the tool did not write is not made up.
        for name in ["prog.o", "prog.i", "prog.d", "prog.cmf", "prog.hxl"] {
            assert!(!out.join(name).exists(), "{name}");
        }
        // `-o out/bare`: the tool writes bare.hex, which is kept as out/bare.hex.
        let bare = out.join("bare");
        let dir = BuildDir::new().unwrap();
        std::fs::write(dir.output(&bare).with_extension("hex"), "hex").unwrap();
        dir.keep_outputs(&bare).unwrap();
        assert_eq!(std::fs::read_to_string(out.join("bare.hex")).unwrap(), "hex");
        // A run that wrote no hex is not taken for a build.
        let dir = BuildDir::new().unwrap();
        assert!(dir.keep_outputs(&out.join("none.hex")).is_err());
        std::fs::remove_dir_all(&out).unwrap();
    }
}
