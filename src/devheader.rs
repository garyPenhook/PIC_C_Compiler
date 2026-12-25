//! `<cpic_device.h>`: the register declarations of the chosen part, written from its device description. `<cpic.h>`
//! includes it. Every register is a variable placed with `__at`, its named bits are a union of bit-fields `REGbits`, and
//! the names follow Microchip's device headers, so that source written for those compiles.

use devdesc::{Device, Field, Sfr};
use std::collections::{BTreeMap, HashSet};
use std::fmt::Write as _;

/// The name the generated header is included by.
pub const NAME: &str = "cpic_device.h";

/// The views of a register's bits that the header declares: those of the description, less the fields the pack hides.
fn views(s: &Sfr) -> Vec<Vec<Field>> {
    let given = [&s.fields, &s.legacy].into_iter().chain(s.views.iter().map(|v| &v.fields));
    given.map(|v| v.iter().filter(|f| !f.hidden && f.name != "Reserved").cloned().collect()).collect()
}

fn names(s: &Sfr) -> impl Iterator<Item = &str> {
    std::iter::once(s.name.as_str()).chain(s.aliases.iter().map(String::as_str))
}

/// A name of one letter (`W`, `C`) is left to the program, as the pack's headers leave it.
fn takes_name(name: &str) -> bool {
    name.len() > 1
}

/// The union of the register's views. A name is a member once: a later view that repeats it leaves those bits unnamed.
fn bits_union(views: &[Vec<Field>]) -> Option<String> {
    let mut seen = HashSet::new();
    let mut out = String::new();
    for view in views {
        let mut fields: Vec<&Field> = view.iter().filter(|f| f.width > 0 && u32::from(f.pos) + u32::from(f.width) <= 8).collect();
        fields.sort_by_key(|f| f.pos);
        let mut body = String::new();
        let mut at = 0;
        for f in fields {
            if f.pos < at || !seen.insert(f.name.clone()) {
                continue;
            }
            if f.pos > at {
                let _ = writeln!(body, "        unsigned char :{};", f.pos - at);
            }
            let _ = writeln!(body, "        unsigned char {}:{};", f.name, f.width);
            at = f.pos + f.width;
        }
        if !body.is_empty() {
            let _ = write!(out, "    struct {{\n{body}    }};\n");
        }
    }
    (!out.is_empty()).then_some(out)
}

/// The text of the header for `dev`.
pub fn header(dev: &Device) -> String {
    // the second guard is that of the pack's header for the part, whose names these are: whichever of the two a file
    // includes first, the other then adds nothing
    let mut out = format!("#ifndef _CPIC_DEVICE_H_\n#define _CPIC_DEVICE_H_\n#ifndef _{0}_H_\n#define _{0}_H_\n", dev.device.name);
    let mut taken: HashSet<&str> = dev.sfr.iter().flat_map(names).collect();
    for s in dev.sfr.iter().filter(|s| s.width == 8) {
        let views = views(s);
        let union = bits_union(&views);
        let mut positions = HashSet::new();
        for name in names(s) {
            if takes_name(name) {
                let _ = writeln!(out, "extern volatile unsigned char {name} __at({:#X});", s.addr);
                let _ = writeln!(out, "#define {name} {name}");
            }
            let Some(union) = &union else { continue };
            let _ = writeln!(out, "typedef union {{\n{union}}} {name}bits_t;");
            let _ = writeln!(out, "extern volatile {name}bits_t {name}bits __at({:#X});", s.addr);
            positions.clear();
            for f in views.iter().flatten() {
                if !positions.insert(&f.name) {
                    continue;
                }
                let mask = ((1u32 << f.width) - 1) << f.pos;
                for (what, v) in [
                    ("POSN", u32::from(f.pos)),
                    ("POSITION", u32::from(f.pos)),
                    ("SIZE", u32::from(f.width)),
                    ("LENGTH", u32::from(f.width)),
                    ("MASK", mask),
                ] {
                    let _ = writeln!(out, "#define _{name}_{}_{what} {v:#X}", f.name);
                }
            }
        }
    }
    for j in &dev.joined {
        let ty = match j.bytes {
            1 => "unsigned char",
            2 => "unsigned int",
            3 => "__uint24",
            4 => "unsigned long",
            _ => continue,
        };
        for name in std::iter::once(&j.name).chain(&j.aliases) {
            if takes_name(name) && taken.insert(name) {
                let _ = writeln!(out, "extern volatile {ty} {name} __at({:#X});", j.addr);
                let _ = writeln!(out, "#define {name} {name}");
            }
        }
    }
    // a bit whose name means one bit of the whole part is also an object of its own
    let mut bits: BTreeMap<String, Option<u32>> = BTreeMap::new();
    for s in dev.sfr.iter().filter(|s| s.width == 8) {
        for f in views(s).into_iter().flatten().filter(|f| f.width == 1) {
            let at = s.addr * 8 + u32::from(f.pos);
            bits.entry(f.name)
                .and_modify(|b| {
                    if *b != Some(at) {
                        *b = None;
                    }
                })
                .or_insert(Some(at));
        }
    }
    for (name, at) in bits {
        if let Some(at) = at
            && takes_name(&name)
            && !taken.contains(name.as_str())
        {
            let _ = writeln!(out, "extern volatile __bit {name} __at({at:#X});");
        }
    }
    for m in &dev.macros {
        let name = m.name.split('(').next().unwrap_or(&m.name);
        if name != format!("_{}_H_", dev.device.name) {
            let _ = writeln!(out, "#ifndef {name}\n#define {} {}\n#endif", m.name, m.value);
        }
    }
    out.push_str("#endif\n#endif\n");
    out
}
