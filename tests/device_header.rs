//! The generated `<cpic_device.h>` against the header of the part in Microchip's device pack: every register, bit object,
//! bit-field and macro of the pack's header is there, at the same place. Not compared: the configuration words and the
//! other `const` objects of program memory, the `_bit` operands of inline assembly and `_DEPRECATED`. Without the packs
//! the test fails, unless `CPIC_ALLOW_NO_PACKS=1` says they are expected to be missing.

use std::collections::BTreeMap;
use std::path::PathBuf;

/// What a header declares: `name` -> where and what it is.
fn declared(text: &str) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    let mut members: Vec<(String, u32, u32)> = Vec::new();
    let mut at = 0;
    for line in text.lines() {
        let words: Vec<&str> = line.split_whitespace().collect();
        match words.as_slice() {
            ["struct", "{"] => at = 0,
            ["typedef", "union", "{"] => members.clear(),
            ["unsigned", _, rest @ ..] if line.contains(':') && line.trim_end().ends_with(';') => {
                let decl = rest.concat();
                let (name, width) = decl.trim_end_matches(';').split_once(':').expect("a bit-field");
                let width: u32 = width.parse().expect("a width");
                if !name.is_empty() {
                    members.push((name.to_string(), at, width));
                }
                at += width;
            }
            ["}", ty] if ty.ends_with("bits_t;") => {
                let reg = ty.trim_end_matches("_t;");
                // the configuration words are in program memory, which cannot be read through a name
                for (name, pos, width) in members.iter().filter(|_| !reg.starts_with("_CONFIG")) {
                    out.insert(format!("{reg}.{name}"), format!("{pos}+{width}"));
                }
            }
            ["extern", "volatile", ..] => {
                let Some((decl, rest)) = line.split_once("__at(") else { continue };
                let address = rest.split(')').next().expect("an address").trim_start_matches("0x").trim_start_matches("0X");
                let address = u32::from_str_radix(address, 16).expect("a hexadecimal address");
                let mut decl: Vec<&str> = decl.split_whitespace().skip(2).collect();
                let name = decl.pop().expect("a name");
                let ty = match decl.join(" ").as_str() {
                    "unsigned short" => "unsigned int".to_string(),
                    t => t.to_string(),
                };
                out.insert(name.to_string(), format!("{ty} at {address:#X}"));
            }
            ["#define", name, rest @ ..]
                if name.starts_with('_') && ["_POSN", "_POSITION", "_SIZE", "_LENGTH", "_MASK"].iter().any(|s| name.ends_with(s)) =>
            {
                let v = u32::from_str_radix(rest.concat().trim_start_matches("0x"), 16).expect("a value");
                out.insert(name.to_string(), format!("{v:#X}"));
            }
            // every other macro but a name defined as itself and those that need XC8's own headers (see devgen)
            ["#define", name, rest @ ..] if !rest.is_empty() => {
                let value = rest.join(" ");
                if value != *name && *name != "_DEPRECATED" && !name.starts_with("_BIT_ACCESS(") && !value.starts_with("_BIT_ACCESS(") {
                    out.insert(format!("#{name}"), value);
                }
            }
            _ => {}
        }
    }
    out
}

#[test]
fn the_generated_headers_have_what_the_pack_headers_have() {
    let home = PathBuf::from(std::env::var_os("HOME").unwrap_or_default());
    let mut missing = Vec::new();
    let mut report = String::new();
    for (part, _) in cpic::devices::DEVICES.iter().filter(|(n, _)| n.starts_with("18")) {
        let dev = cpic::devices::load(part, None).expect("a built-in description");
        let path = home
            .join(".mchp_packs/Microchip")
            .join(&dev.device.pack)
            .join(&dev.device.pack_version)
            .join(format!("xc8/pic/include/proc/pic{}.h", part.to_lowercase()));
        let Ok(pack) = std::fs::read_to_string(&path) else {
            missing.push(path.display().to_string());
            continue;
        };
        let ours = declared(&cpic::devheader::header(&dev));
        let theirs = declared(&pack);
        let wrong: Vec<String> =
            theirs.iter().filter(|(k, v)| ours.get(*k) != Some(v)).map(|(k, v)| format!("{k}: pack {v}, ours {:?}", ours.get(k))).collect();
        let extra: Vec<&String> = ours.keys().filter(|k| !theirs.contains_key(*k)).collect();
        if !wrong.is_empty() || !extra.is_empty() {
            report += &format!(
                "{part}: {} missing or different of {}, {} extra\n  {}\n  extra: {:?}\n",
                wrong.len(),
                theirs.len(),
                extra.len(),
                wrong[..wrong.len().min(25)].join("\n  "),
                &extra[..extra.len().min(25)]
            );
        }
    }
    assert!(report.is_empty(), "{report}");
    if !missing.is_empty() {
        let note = format!("{} pack headers are not installed, the first: {}", missing.len(), missing[0]);
        assert!(std::env::var_os("CPIC_ALLOW_NO_PACKS").is_some(), "{note}; set CPIC_ALLOW_NO_PACKS=1 to skip them knowingly");
        eprintln!("skipped: {note}");
    }
}
