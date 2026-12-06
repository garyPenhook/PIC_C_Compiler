//! The chip descriptions: the ones built into the compiler, or a folder given instead.

use devdesc::Device;
use std::path::Path;

include!(concat!(env!("OUT_DIR"), "/devices.rs"));

/// The description of `part` (`18F27Q10`, with or without `PIC`), from `dir` when given, else from the compiler.
pub fn load(part: &str, dir: Option<&Path>) -> Result<Device, String> {
    // a leading `PIC` may be written in either case, as the rest of the name may
    let bare = match part.get(..3) { Some(p) if part.len() > 3 && p.eq_ignore_ascii_case("PIC") => &part[3..], _ => part };
    let (from, loaded) = match dir {
        Some(d) => {
            let path = d.join(format!("{bare}.toml"));
            (path.display().to_string(), Device::load(&path))
        }
        None => {
            let (name, text) = DEVICES
                .iter()
                .find(|(n, _)| n.eq_ignore_ascii_case(bare))
                .ok_or_else(|| {
                    let known: Vec<&str> = DEVICES
                        .iter()
                        .filter(|(_, text)| Device::from_toml(text).is_ok_and(|d| matches!(d.device.family.as_str(), "pic18" | "pic16e" | "dspic33")))
                        .map(|(n, _)| *n)
                        .collect();
                    format!("unknown device {part}; the PIC18, PIC16 and dsPIC33 parts described are {}", known.join(", "))
                })?;
            (format!("the built-in {name}"), Device::from_toml(text))
        }
    };
    let dev = loaded.map_err(|e| format!("cannot load {from}: {e}"))?;
    if !dev.device.name.eq_ignore_ascii_case(bare) && !dev.device.name.eq_ignore_ascii_case(&format!("PIC{bare}")) {
        return Err(format!("{from} describes {}, not {bare}", dev.device.name));
    }
    Ok(dev)
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_leading_pic_is_taken_in_either_case() {
        for n in ["PIC18F27Q10", "pic18f27q10", "Pic18F27Q10", "18f27q10"] {
            assert_eq!(super::load(n, None).unwrap().device.name, "PIC18F27Q10", "{n}");
        }
        let e = super::load("18F99Q10", None).unwrap_err();
        assert!(e.contains("unknown device 18F99Q10") && e.contains("18F27Q10") && e.contains("18F46K22"), "{e}");
    }

    #[test]
    fn every_built_in_description_loads_under_its_own_name() {
        assert!(super::DEVICES.len() > 40);
        for (name, _) in super::DEVICES {
            super::load(name, None).unwrap_or_else(|e| panic!("{e}"));
        }
    }

    #[test]
    fn names_are_matched_with_or_without_the_prefix() {
        assert!(super::load("PIC18F27Q10", None).is_ok());
        assert!(super::load("18f27q10", None).is_ok());
        assert!(super::load("18F99X99", None).unwrap_err().contains("unknown device"));
    }
}
