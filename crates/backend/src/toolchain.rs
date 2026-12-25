//! Finding the Microchip tools (pic-as, xc-dsc-gcc) and the device packs on the user's machine.
//!
//! Every lookup is a pure function of its inputs (explicit path, environment value, `PATH`, install roots), so
//! the tests drive it with temporary folders; the `find_*` functions at the bottom feed it the real environment.

use std::ffi::OsString;
use std::path::{Path, PathBuf};

/// The user's home folder: `HOME`, else `USERPROFILE` (Windows).
pub fn home_dir() -> Option<PathBuf> {
    ["HOME", "USERPROFILE"].iter().filter_map(std::env::var_os).find(|v| !v.is_empty()).map(PathBuf::from)
}

/// The numbers in a folder name, so `v2.46` sorts after `v2.5` (a plain string sort puts it before).
pub fn version_key(name: &str) -> Vec<u64> {
    let mut key = Vec::new();
    let mut cur: Option<u64> = None;
    for c in name.chars() {
        match c.to_digit(10) {
            Some(d) => cur = Some(cur.unwrap_or(0).saturating_mul(10).saturating_add(d as u64)),
            None => key.extend(cur.take()),
        }
    }
    key.extend(cur);
    key
}

/// The subfolders of `root` for which `has` holds, newest version first.
fn versions_in(root: &Path, has: impl Fn(&Path) -> bool) -> Vec<(String, PathBuf)> {
    let mut v: Vec<(String, PathBuf)> = std::fs::read_dir(root)
        .into_iter()
        .flatten()
        .filter_map(|e| e.ok())
        .filter(|e| has(&e.path()))
        .map(|e| (e.file_name().to_string_lossy().into_owned(), e.path()))
        .collect();
    v.sort_by(|a, b| version_key(&b.0).cmp(&version_key(&a.0)).then_with(|| b.0.cmp(&a.0)));
    v
}

/// Where MPLAB XC8 installs (one folder per version below each).
pub fn xc8_roots() -> Vec<PathBuf> {
    if cfg!(windows) {
        let pf = std::env::var_os("ProgramFiles").map(PathBuf::from).unwrap_or_else(|| PathBuf::from(r"C:\Program Files"));
        vec![pf.join("Microchip").join("xc8")]
    } else if cfg!(target_os = "macos") {
        vec![PathBuf::from("/Applications/microchip/xc8")]
    } else {
        vec![PathBuf::from("/opt/microchip/xc8")]
    }
}

/// Where MPLAB X installs (one folder per version below each; its packs are in `<version>/packs`).
fn mplabx_roots() -> Vec<PathBuf> {
    if cfg!(windows) {
        let pf = std::env::var_os("ProgramFiles").map(PathBuf::from).unwrap_or_else(|| PathBuf::from(r"C:\Program Files"));
        vec![pf.join("Microchip").join("MPLABX")]
    } else if cfg!(target_os = "macos") {
        vec![PathBuf::from("/Applications/microchip/mplabx")]
    } else {
        vec![PathBuf::from("/opt/microchip/mplabx")]
    }
}

fn exe(name: &str) -> String {
    format!("{name}{}", std::env::consts::EXE_SUFFIX)
}

/// The per-user settings file: `$XDG_CONFIG_HOME/cpic/config`, `~/.config/cpic/config`, or `%APPDATA%\cpic\config`.
pub fn config_path() -> Option<PathBuf> {
    let base = if cfg!(windows) {
        std::env::var_os("APPDATA").map(PathBuf::from)
    } else {
        std::env::var_os("XDG_CONFIG_HOME").filter(|v| !v.is_empty()).map(PathBuf::from).or_else(|| home_dir().map(|h| h.join(".config")))
    };
    base.map(|b| b.join("cpic").join("config"))
}

/// The settings in `text`: `key = value` lines (`pic-as`, `xc-dsc`, `dfp`, `packs`); blank lines and `#` comments
/// are skipped and a value may be quoted. A key may repeat (`packs`).
pub fn parse_config(text: &str) -> Vec<(String, String)> {
    text.lines()
        .filter_map(|l| {
            let l = l.trim();
            let (k, v) = l.split_once('=').filter(|_| !l.starts_with('#'))?;
            Some((k.trim().to_string(), v.trim().trim_matches('"').trim_matches('\'').to_string()))
        })
        .filter(|(_, v)| !v.is_empty())
        .collect()
}

fn config_values(key: &str) -> Vec<String> {
    let text = config_path().and_then(|p| std::fs::read_to_string(p).ok()).unwrap_or_default();
    parse_config(&text).into_iter().filter(|(k, _)| k == key).map(|(_, v)| v).collect()
}

fn config_value(key: &str) -> Option<PathBuf> {
    config_values(key).pop().map(PathBuf::from)
}

/// Where a lookup looked, in order, for the error message.
pub type Searched = Vec<String>;

/// The inputs of the pic-as lookup.
pub struct PicAsSearch<'a> {
    /// `--pic-as`
    pub cli: Option<&'a Path>,
    /// `CPIC_PICAS`
    pub env: Option<OsString>,
    /// `pic-as` in the settings file
    pub config: Option<PathBuf>,
    /// the folders of `PATH`
    pub path_dirs: Vec<PathBuf>,
    /// the XC8 install roots
    pub roots: Vec<PathBuf>,
}

/// The first pic-as found: `--pic-as`, `CPIC_PICAS`, the settings file, `PATH`, then the newest XC8 install.
/// An explicit path that is not a file is an error, not a reason to fall through to another pic-as.
pub fn search_pic_as(s: &PicAsSearch) -> Result<PathBuf, Searched> {
    let mut searched = Vec::new();
    for (what, p) in [
        ("--pic-as", s.cli.map(Path::to_path_buf)),
        ("CPIC_PICAS", s.env.as_ref().filter(|v| !v.is_empty()).map(PathBuf::from)),
        ("pic-as in the settings file", s.config.clone()),
    ] {
        if let Some(p) = p {
            if p.is_file() {
                return Ok(p);
            }
            searched.push(format!("{what} = {} (no such file)", p.display()));
            return Err(searched);
        }
    }
    let name = exe("pic-as");
    for d in &s.path_dirs {
        let p = d.join(&name);
        if p.is_file() {
            return Ok(p);
        }
    }
    searched.push(format!("{name} on PATH"));
    for root in &s.roots {
        if let Some((_, dir)) = versions_in(root, |d| d.join("pic-as").join("bin").join(&name).is_file()).into_iter().next() {
            return Ok(dir.join("pic-as").join("bin").join(&name));
        }
        searched.push(format!(
            "{}{}*{}pic-as{}bin{}{name}",
            root.display(),
            std::path::MAIN_SEPARATOR,
            std::path::MAIN_SEPARATOR,
            std::path::MAIN_SEPARATOR,
            std::path::MAIN_SEPARATOR
        ));
    }
    Err(searched)
}

/// A device pack's `xc8` folder and which version of the pack it is.
#[derive(Debug, PartialEq)]
pub struct Dfp {
    pub dir: PathBuf,
    pub version: String,
    /// false when the version the device file names is not installed and this is the newest other one
    pub exact: bool,
}

/// The inputs of the pack lookup.
pub struct DfpSearch<'a> {
    /// `--dfp` (the pack's `xc8` folder), else `CPIC_DFP`
    pub explicit: Option<PathBuf>,
    /// folders holding `<pack>/<version>/xc8`
    pub roots: Vec<PathBuf>,
    pub pack: &'a str,
    pub version: &'a str,
}

/// The pack to build with. An explicit folder wins; otherwise the exact version in the first root that has it;
/// otherwise the newest installed version of the same pack, which the caller warns about.
pub fn search_dfp(s: &DfpSearch) -> Result<Dfp, Searched> {
    if let Some(p) = &s.explicit {
        return if p.is_dir() {
            Ok(Dfp { dir: p.clone(), version: s.version.to_string(), exact: true })
        } else {
            Err(vec![format!("--dfp / CPIC_DFP / settings file dfp = {} (no such folder)", p.display())])
        };
    }
    let mut searched = Vec::new();
    for root in &s.roots {
        let p = root.join(s.pack).join(s.version).join("xc8");
        if p.is_dir() {
            return Ok(Dfp { dir: p, version: s.version.to_string(), exact: true });
        }
        searched.push(p.display().to_string());
    }
    for root in &s.roots {
        if let Some((v, dir)) = versions_in(&root.join(s.pack), |d| d.join("xc8").is_dir()).into_iter().next() {
            return Ok(Dfp { dir: dir.join("xc8"), version: v, exact: false });
        }
    }
    Err(searched)
}

/// One device pack that the device descriptions name, and the parts that need it.
#[derive(Debug, PartialEq)]
pub struct PackNeed {
    pub pack: String,
    pub version: String,
    /// device file names without `.toml`, sorted
    pub devices: Vec<String>,
}

/// The packs the device descriptions in `dir` name, one entry per pack and version, sorted by name.
/// Files that are not device descriptions (`*.expect.toml`) and files that do not parse are skipped.
pub fn packs_needed(dir: &Path) -> Vec<PackNeed> {
    let mut found: Vec<PackNeed> = Vec::new();
    let mut files: Vec<PathBuf> = std::fs::read_dir(dir).map(|d| d.filter_map(|e| e.ok()).map(|e| e.path()).collect()).unwrap_or_default();
    files.sort();
    for f in files {
        let name = f.file_name().and_then(|n| n.to_str()).unwrap_or("");
        let Some(stem) = name.strip_suffix(".toml") else { continue };
        if stem.ends_with(".expect") {
            continue;
        }
        let Ok(d) = devdesc::Device::load(&f) else { continue };
        match found.iter_mut().find(|n| n.pack == d.device.pack && n.version == d.device.pack_version) {
            Some(n) => n.devices.push(stem.to_string()),
            None => found.push(PackNeed {
                pack: d.device.pack.clone(),
                version: d.device.pack_version.clone(),
                devices: vec![stem.to_string()],
            }),
        }
    }
    found.sort_by(|a, b| (&a.pack, &a.version).cmp(&(&b.pack, &b.version)));
    found
}

/// The folders searched for packs: the Microchip pack folder in the home folder, then each MPLAB X install's, newest first.
pub fn pack_roots(extra: &[PathBuf]) -> Vec<PathBuf> {
    let mut roots: Vec<PathBuf> = extra.to_vec();
    roots.extend(env_var("CPIC_PACKS").map(|p| std::env::split_paths(&p).collect::<Vec<_>>()).unwrap_or_default());
    roots.extend(config_values("packs").into_iter().map(PathBuf::from));
    roots.extend(home_dir().map(|h| h.join(".mchp_packs").join("Microchip")));
    for x in mplabx_roots() {
        roots.extend(
            versions_in(&x, |d| d.join("packs").join("Microchip").is_dir()).into_iter().map(|(_, d)| d.join("packs").join("Microchip")),
        );
    }
    roots
}

fn env_var(name: &str) -> Option<OsString> {
    std::env::var_os(name)
}

fn path_dirs() -> Vec<PathBuf> {
    std::env::var_os("PATH").map(|p| std::env::split_paths(&p).collect()).unwrap_or_default()
}

/// pic-as for this machine, or the message to print when there is none.
pub fn resolve_pic_as(cli: Option<&Path>) -> Result<PathBuf, String> {
    search_pic_as(&PicAsSearch { cli, env: env_var("CPIC_PICAS"), config: config_value("pic-as"), path_dirs: path_dirs(), roots: xc8_roots() }).map_err(|searched| {
        let mut m = String::from("pic-as not found. Looked in:\n");
        for s in &searched {
            m.push_str(&format!("  {s}\n"));
        }
        m.push_str("Install MPLAB XC8 (https://www.microchip.com/mplab/compilers), set CPIC_PICAS to the pic-as file, pass --pic-as PATH, or put `pic-as = PATH` in the settings file.");
        m
    })
}

/// Whether `CPIC_PICAS` or the settings file names a pic-as (there or not).
pub fn pic_as_configured() -> bool {
    env_var("CPIC_PICAS").is_some_and(|v| !v.is_empty()) || config_value("pic-as").is_some()
}

/// Where MPLAB XC-DSC installs (one folder per version below each).
pub fn xc_dsc_roots() -> Vec<PathBuf> {
    if cfg!(windows) {
        let pf = std::env::var_os("ProgramFiles").map(PathBuf::from).unwrap_or_else(|| PathBuf::from(r"C:\Program Files"));
        vec![pf.join("Microchip").join("xc-dsc")]
    } else if cfg!(target_os = "macos") {
        vec![PathBuf::from("/Applications/microchip/xc-dsc")]
    } else {
        vec![PathBuf::from("/opt/microchip/xc-dsc")]
    }
}

/// The `xc-dsc-gcc` driver, which assembles and links the dsPIC33 output: `cli` (no command-line flag passes one yet), `CPIC_XCDSC`, the settings file,
/// `PATH`, then the newest MPLAB XC-DSC install.
pub fn resolve_xc_dsc(cli: Option<&Path>) -> Result<PathBuf, String> {
    let name = exe("xc-dsc-gcc");
    let explicit = cli
        .map(Path::to_path_buf)
        .or_else(|| env_var("CPIC_XCDSC").filter(|v| !v.is_empty()).map(PathBuf::from))
        .or_else(|| config_value("xc-dsc"));
    if let Some(p) = explicit {
        return if p.is_file() { Ok(p) } else { Err(format!("xc-dsc-gcc = {} (no such file)", p.display())) };
    }
    for d in path_dirs() {
        let p = d.join(&name);
        if p.is_file() {
            return Ok(p);
        }
    }
    for root in xc_dsc_roots() {
        if let Some((_, dir)) = versions_in(&root, |d| d.join("bin").join(&name).is_file()).into_iter().next() {
            return Ok(dir.join("bin").join(&name));
        }
    }
    Err("xc-dsc-gcc not found. A dsPIC33 program needs the MPLAB XC-DSC compiler: install it, set CPIC_XCDSC to the xc-dsc-gcc file, or put `xc-dsc = PATH` in the settings file.".to_string())
}

/// The pack's `xc16` folder (linker scripts, device files) for a dsPIC33 part: the exact version, else the newest installed.
pub fn resolve_dspic_dfp(cli: Option<&Path>, extra_roots: &[PathBuf], pack: &str, version: &str) -> Result<Dfp, String> {
    let explicit = cli
        .map(Path::to_path_buf)
        .or_else(|| env_var("CPIC_DFP").filter(|v| !v.is_empty()).map(PathBuf::from))
        .or_else(|| config_value("dfp"));
    if let Some(p) = explicit {
        return if p.is_dir() {
            Ok(Dfp { dir: p, version: version.to_string(), exact: true })
        } else {
            Err(format!("--dfp = {} (no such folder)", p.display()))
        };
    }
    let roots = pack_roots(extra_roots);
    for root in &roots {
        let p = root.join(pack).join(version).join("xc16");
        if p.is_dir() {
            return Ok(Dfp { dir: p, version: version.to_string(), exact: true });
        }
    }
    for root in &roots {
        if let Some((v, dir)) = versions_in(&root.join(pack), |d| d.join("xc16").is_dir()).into_iter().next() {
            return Ok(Dfp { dir: dir.join("xc16"), version: v, exact: false });
        }
    }
    Err(format!(
        "device pack {pack} {version} not found (looked for <pack folder>/{pack}/{version}/xc16 in {}). Install it with MPLAB X (Tools > Packs), or pass --dfp DIR (the pack's xc16 folder).",
        roots.iter().map(|r| r.display().to_string()).collect::<Vec<_>>().join(", ")
    ))
}

/// The device pack for this machine, or the message to print when there is none.
pub fn resolve_dfp(cli: Option<&Path>, extra_roots: &[PathBuf], pack: &str, version: &str) -> Result<Dfp, String> {
    let explicit = cli
        .map(Path::to_path_buf)
        .or_else(|| env_var("CPIC_DFP").filter(|v| !v.is_empty()).map(PathBuf::from))
        .or_else(|| config_value("dfp"));
    let roots = pack_roots(extra_roots);
    search_dfp(&DfpSearch { explicit, roots: roots.clone(), pack, version }).map_err(|searched| {
        let mut m = format!("device pack {pack} {version} not found. Looked for:\n");
        for s in &searched {
            m.push_str(&format!("  {s}\n"));
        }
        if searched.is_empty() {
            m.push_str("  (no pack folders found)\n");
        }
        m.push_str(&format!("Pack folders searched: {}\n", roots.iter().map(|r| r.display().to_string()).collect::<Vec<_>>().join(", ")));
        m.push_str(&format!("Install it with MPLAB X (Tools > Packs) or unpack it to <home>/.mchp_packs/Microchip/{pack}/{version}, pass --dfp DIR (the pack's xc8 folder), or set CPIC_DFP (the xc8 folder) or CPIC_PACKS (a folder holding <pack>/<version>/xc8), or `dfp` or `packs` in the settings file."));
        m
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("cpic-toolchain-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn touch(p: &Path) {
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, "").unwrap();
    }

    #[test]
    fn packs_needed_groups_by_pack_and_version() {
        let d = tmp("needed");
        let body = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../devices/16F13113.toml")).unwrap();
        std::fs::write(d.join("A.toml"), &body).unwrap();
        std::fs::write(d.join("B.toml"), &body).unwrap();
        std::fs::write(d.join("A.expect.toml"), "not a device").unwrap();
        std::fs::write(d.join("junk.toml"), "not a device").unwrap();
        std::fs::write(d.join("note.txt"), "x").unwrap();
        let n = packs_needed(&d);
        assert_eq!(n.len(), 1);
        assert_eq!(n[0].pack, "PIC16F1xxxx_DFP");
        assert_eq!(n[0].devices, vec!["A".to_string(), "B".to_string()]);
        assert!(packs_needed(&d.join("missing")).is_empty());
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn config_lines() {
        let c = parse_config("# note\npic-as = \"/opt/x/pic-as\"\n\npacks=/a\npacks = /b\nempty =\n");
        assert_eq!(
            c,
            vec![("pic-as".to_string(), "/opt/x/pic-as".to_string()), ("packs".into(), "/a".into()), ("packs".into(), "/b".into())]
        );
    }

    #[test]
    fn versions_compare_numerically() {
        assert!(version_key("v2.46") > version_key("v2.5"));
        assert!(version_key("v10.0") > version_key("v9.9"));
        assert!(version_key("1.17.312") > version_key("1.17.31"));
        assert_eq!(version_key("v4.00"), vec![4, 0]);
    }

    fn picas_in(root: &Path, ver: &str) -> PathBuf {
        let p = root.join(ver).join("pic-as/bin").join(exe("pic-as"));
        touch(&p);
        p
    }

    #[test]
    fn pic_as_order() {
        let root = tmp("order");
        let old = picas_in(&root, "v2.5");
        let new = picas_in(&root, "v2.46");
        std::fs::create_dir_all(root.join("v9.99")).unwrap(); // a remnant without pic-as is skipped
        let mut s = PicAsSearch { cli: None, env: None, config: None, path_dirs: vec![], roots: vec![root.clone()] };
        assert_eq!(search_pic_as(&s).unwrap(), new);
        // PATH beats the install roots
        let bin = root.join("pathbin");
        let on_path = bin.join(exe("pic-as"));
        touch(&on_path);
        s.path_dirs = vec![bin];
        assert_eq!(search_pic_as(&s).unwrap(), on_path);
        // CPIC_PICAS beats PATH
        s.env = Some(old.clone().into_os_string());
        assert_eq!(search_pic_as(&s).unwrap(), old);
        // the settings file beats PATH but not CPIC_PICAS
        s.env = None;
        s.config = Some(old.clone());
        assert_eq!(search_pic_as(&s).unwrap(), old);
        s.config = None;
        s.env = Some(old.clone().into_os_string());
        // --pic-as beats CPIC_PICAS
        s.cli = Some(&new);
        assert_eq!(search_pic_as(&s).unwrap(), new);
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn pic_as_missing() {
        let root = tmp("missing");
        let s = PicAsSearch { cli: None, env: None, config: None, path_dirs: vec![], roots: vec![root.clone()] };
        let e = search_pic_as(&s).unwrap_err();
        assert!(e.iter().any(|l| l.contains("PATH")) && e.iter().any(|l| l.contains(&root.display().to_string())));
        // a bad explicit path is an error, not a fall-through to the install
        picas_in(&root, "v1.0");
        let bad = root.join("nope");
        let s = PicAsSearch { cli: Some(&bad), env: None, config: None, path_dirs: vec![], roots: vec![root.clone()] };
        assert!(search_pic_as(&s).unwrap_err()[0].contains("no such file"));
        std::fs::remove_dir_all(&root).unwrap();
    }

    fn pack(root: &Path, name: &str, ver: &str) -> PathBuf {
        let p = root.join(name).join(ver).join("xc8");
        std::fs::create_dir_all(&p).unwrap();
        p
    }

    #[test]
    fn dfp_exact_then_newest_then_missing() {
        let root = tmp("dfp");
        let other = tmp("dfp2");
        pack(&root, "PIC18F-K_DFP", "1.9.1");
        let newest = pack(&root, "PIC18F-K_DFP", "1.17.312");
        let mk = |roots: Vec<PathBuf>, version| DfpSearch { explicit: None, roots, pack: "PIC18F-K_DFP", version };
        let d = search_dfp(&mk(vec![root.clone()], "1.9.1")).unwrap();
        assert!(d.exact && d.version == "1.9.1");
        // the exact version in a later root beats a newer one in an earlier root
        let exact_later = pack(&other, "PIC18F-K_DFP", "1.5.0");
        let d = search_dfp(&mk(vec![root.clone(), other.clone()], "1.5.0")).unwrap();
        assert_eq!((d.dir, d.exact), (exact_later, true));
        // missing version: the newest installed one, flagged inexact
        let d = search_dfp(&mk(vec![root.clone()], "9.9.9")).unwrap();
        assert_eq!((d.dir, d.version.as_str(), d.exact), (newest, "1.17.312", false));
        // missing pack: the expected path is reported
        let s = DfpSearch { explicit: None, roots: vec![root.clone()], pack: "Nope_DFP", version: "1.0" };
        assert!(search_dfp(&s).unwrap_err()[0].contains("Nope_DFP"));
        // explicit folder wins; a bad one is an error
        let s = DfpSearch { explicit: Some(other.clone()), roots: vec![root.clone()], pack: "PIC18F-K_DFP", version: "1.9.1" };
        assert_eq!(search_dfp(&s).unwrap().dir, other);
        let s = DfpSearch { explicit: Some(root.join("nope")), roots: vec![root.clone()], pack: "PIC18F-K_DFP", version: "1.9.1" };
        assert!(search_dfp(&s).is_err());
        std::fs::remove_dir_all(&root).unwrap();
        std::fs::remove_dir_all(&other).unwrap();
    }
}
