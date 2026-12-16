//! `#pragma config` (XC8 user's guide DS-50002737L 5.2.4): `setting = value` for a configuration field, with the value a name
//! of the device description or a number, and `register = literal` for a whole configuration register. The words of
//! the registers the pragmas touch are the device's defaults with the given fields replaced. Two settings the generated code
//! depends on are looked after: `XINST` must be off and, in a program with an interrupt routine, `MVECEN` must be on when
//! the routines name their sources with `irq()` and off when they do not.

use crate::lower::Lower;
use backend::diag::Span;

/// A numeric literal of the pragma: decimal or `0x` hexadecimal.
fn number(s: &str) -> Option<u32> {
    let s = s.trim();
    match s.strip_prefix("0x").or_else(|| s.strip_prefix("0X")) {
        Some(h) => u32::from_str_radix(h, 16).ok(),
        None => s.parse().ok(),
    }
}

/// A configuration field the generated code needs a particular setting of.
struct Needed {
    field: &'static str,
    setting: &'static str,
    why: &'static str,
}

/// The needs of a program; `interrupts` is `None` without an interrupt routine, else whether the routines fill vector tables.
fn needed_settings(interrupts: Option<bool>) -> Vec<Needed> {
    let mut v = vec![
        // with it on, Access Bank addresses below 60h are FSR2-relative (DS40001412H 5.7.1 p.87)
        Needed {
            field: "XINST",
            setting: "OFF",
            why: "XINST = ON (the extended instruction set) makes the Access Bank addresses below 60h FSR2-relative, which \
                  the compiler's code does not expect; use XINST = OFF (the default)",
        },
    ];
    // the vectored interrupt controller is on when unprogrammed (DS40002214G p.46 and p.114)
    match interrupts {
        Some(false) => v.push(Needed {
            field: "MVECEN",
            setting: "OFF",
            why: "MVECEN = ON gives each interrupt its own vector table entry, which these routines do not fill: name their \
                  sources with irq(), or use MVECEN = OFF (what such a program gets when it does not say)",
        }),
        Some(true) => v.push(Needed {
            field: "MVECEN",
            setting: "ON",
            why: "the interrupt routines name their sources with irq(), which needs the vector table: MVECEN = OFF turns it \
                  off; use MVECEN = ON (what such a program gets when it does not say)",
        }),
        None => {}
    }
    v
}

/// What the pragmas of a file, or of the files so far, set: each register's value and which of its bits were named, and
/// the ID locations.
struct Settings {
    vals: Vec<Option<u32>>,
    masks: Vec<u32>,
    ids: std::collections::BTreeMap<u32, u32>,
}

impl Settings {
    fn new(registers: usize) -> Settings {
        Settings {
            vals: vec![None; registers],
            masks: vec![0; registers],
            ids: Default::default(),
        }
    }
}

impl Lower<'_> {
    /// The configuration words named by the program's `#pragma config` lines, as `(register, address, value)`. `ends` is the
    /// number of pragmas up to the end of each source file: within a file a later line wins, and two files may not give one
    /// bit different values. `interrupts` is `None` without an interrupt routine, else whether the routines use vector tables.
    pub(crate) fn config_words(
        &mut self,
        pragmas: &[(Span, String)],
        ends: &[usize],
        interrupts: Option<bool>,
    ) -> Vec<(String, u32, u16)> {
        let dev = self.dev;
        let mut all = Settings::new(dev.config.len());
        // the fields the code depends on: register, bit mask, the needed value in place, and why
        let needed: Vec<(usize, u32, u32, &str)> = needed_settings(interrupts)
            .iter()
            .filter_map(|n| {
                dev.config.iter().enumerate().find_map(|(i, r)| {
                    let f = r.fields.iter().find(|f| f.name == n.field)?;
                    let want = f.settings.iter().find(|s| s.name == n.setting)?.value;
                    Some((i, ((1u32 << f.width) - 1) << f.pos, want << f.pos, n.why))
                })
            })
            .collect();
        let mut start = 0;
        for &end in ends {
            let mut file = Settings::new(dev.config.len());
            let mut last = Span::default();
            // for each needed field, the line of this file that sets it otherwise
            let mut on: Vec<Option<Span>> = vec![None; needed.len()];
            for (span, text) in &pragmas[start..end] {
                let Some(rest) = text.trim_start().strip_prefix("config") else {
                    continue;
                };
                if !rest.starts_with(char::is_whitespace) && !rest.starts_with(['"', '\'']) {
                    continue;
                }
                last = *span;
                // quotes only protect the words from macro expansion
                let plain: String = rest.chars().filter(|c| *c != '"' && *c != '\'').collect();
                for item in plain.split(',') {
                    let Some((name, value)) = item.split_once('=') else {
                        self.err(
                            "E-CONFIG",
                            *span,
                            format!("'{}' is not 'setting = value'", item.trim()),
                        );
                        continue;
                    };
                    let (name, value) = (name.trim(), value.trim());
                    self.config_item(&mut file, *span, name, value);
                    for (at, &(i, mask, off, _)) in on.iter_mut().zip(&needed) {
                        let wrong = file.vals[i].is_some_and(|v| file.masks[i] & mask != 0 && v & mask != off);
                        *at = wrong.then(|| at.unwrap_or(*span));
                    }
                }
            }
            for (at, &(.., why)) in on.iter().zip(&needed) {
                if let Some(span) = at {
                    self.err("E-CONFIG", *span, why.to_string());
                }
            }
            start = end;
            for (i, v) in file.vals.iter().enumerate() {
                let Some(v) = *v else { continue };
                let (m, old) = (file.masks[i], all.vals[i].unwrap_or(dev.config[i].default));
                if (old ^ v) & m & all.masks[i] != 0 {
                    self.err(
                        "E-CONFIG",
                        last,
                        format!(
                            "two source files set the configuration register {} differently",
                            dev.config[i].name
                        ),
                    );
                }
                all.vals[i] = Some((old & !m) | (v & m));
                all.masks[i] |= m;
            }
            for (n, v) in file.ids {
                if all.ids.insert(n, v).is_some_and(|old| old != v) {
                    self.err(
                        "E-CONFIG",
                        last,
                        format!("two source files set IDLOC{n} differently"),
                    );
                }
            }
        }
        for &(i, mask, want, _) in &needed {
            // unprogrammed it may be otherwise; a program with vector tables says so in the image even where it is the default
            if all.masks[i] & mask == 0 && (dev.config[i].default & mask != want || interrupts == Some(true) && mask & dev.config[i].default == want) {
                let v = all.vals[i].unwrap_or(dev.config[i].default);
                all.vals[i] = Some((v & !mask) | want);
            }
        }
        // Once one register is written the assembler fills in every other one with its default, with a warning for each:
        // writing those defaults here gives the same image without the warnings. A program that names no setting
        // writes no configuration word at all. A register with no implemented bit is left to the assembler, which writes its
        // default there without a warning (and would mask a value given here to 0).
        let any = all.vals.iter().any(Option::is_some);
        let mut words: Vec<(String, u32, u16)> = dev
            .config
            .iter()
            .zip(all.vals)
            .filter_map(|(r, v)| {
                let v = if any && r.implemented != 0 { Some(v.unwrap_or(r.default)) } else { v };
                v.map(|v| (r.name.clone(), r.addr, v as u16))
            })
            .collect();
        // ID location n is at 200000h + n times its width (XC8 DS-50002737L 5.2.6)
        let step = if dev.device.family == "pic18" { dev.id_location_bytes() } else { 2 };
        words.extend(
            all.ids
                .into_iter()
                .map(|(n, v)| (format!("IDLOC{n}"), 0x20_0000 + step * n, v as u16)),
        );
        words
    }

    fn config_item(
        &mut self,
        set: &mut Settings,
        span: Span,
        name: &str,
        value: &str,
    ) {
        let dev = self.dev;
        if name.len() > 5 && name[..5].eq_ignore_ascii_case("IDLOC") {
            // `IDLOCn = value`: decimal or 0x hexadecimal, never binary (DS-50002737L 5.2.5). A PIC18 has as many as its
            // ID space holds, a byte or a word each
            let (count, mask) = match dev.device.family.as_str() {
                "pic18" => (dev.memory.user_id.size / dev.id_location_bytes(), if dev.id_location_bytes() == 1 { 0xFF } else { 0xFFFF }),
                _ => (128, 0xFFFF),
            };
            let Ok(n) = name[5..].parse::<u32>() else {
                self.err(
                    "E-CONFIG",
                    span,
                    format!("'{name}' is not an ID location (IDLOC0 to IDLOC{})", count.saturating_sub(1)),
                );
                return;
            };
            if n >= count {
                self.err(
                    "E-CONFIG",
                    span,
                    format!("'{name}' is outside the {count} ID locations of the part"),
                );
                return;
            }
            let Some(v) = number(value) else {
                self.err(
                    "E-CONFIG",
                    span,
                    format!("an ID location takes a decimal or 0x number, not '{value}'"),
                );
                return;
            };
            if v > mask {
                self.diags.warn(
                    "W-CONFIG",
                    span,
                    format!(
                        "{v:#X} does not fit an ID location and is truncated to {:#X}",
                        v & mask
                    ),
                );
            }
            set.ids.insert(n, v & mask);
            return;
        }
        if let Some(i) = dev
            .config
            .iter()
            .position(|r| r.name.eq_ignore_ascii_case(name))
        {
            let Some(v) = number(value) else {
                self.err(
                    "E-CONFIG",
                    span,
                    format!("a whole register takes a number, not '{value}'"),
                );
                return;
            };
            if v > 0xFF {
                self.err(
                    "E-CONFIG",
                    span,
                    format!(
                        "{v:#X} does not fit the 8-bit register {}",
                        dev.config[i].name
                    ),
                );
                return;
            }
            set.vals[i] = Some(v);
            set.masks[i] = 0xFF;
            return;
        }
        let found = dev.config.iter().enumerate().find_map(|(i, r)| {
            r.fields
                .iter()
                .find(|f| f.name.eq_ignore_ascii_case(name))
                .map(|f| (i, f))
        });
        let Some((i, f)) = found else {
            let d = self.diags.error_with(
                "E-CONFIG",
                span,
                format!(
                    "'{name}' is not a configuration setting of {}",
                    dev.device.name
                ),
            );
            if let Some(near) = nearest(
                name,
                dev.config
                    .iter()
                    .flat_map(|r| r.fields.iter().map(|f| f.name.as_str())),
            ) {
                d.help(format!("did you mean '{near}'?"));
            }
            self.failed = true;
            return;
        };
        let mask = (1u32 << f.width) - 1;
        // a name of the device description wins over a number: `WDTPS = 32` may be a name. Of two settings with one name
        // XC8 takes the later (the PIC18F46K22 has two `FOSC = RC`)
        let v = match f
            .settings
            .iter()
            .rfind(|s| s.name.eq_ignore_ascii_case(value))
        {
            Some(s) => s.value,
            None => match number(value) {
                Some(n) if n <= mask => n,
                Some(n) => {
                    self.err(
                        "E-CONFIG",
                        span,
                        format!("{n:#X} does not fit the {}-bit setting {}", f.width, f.name),
                    );
                    return;
                }
                None => {
                    let list: Vec<&str> = f.settings.iter().map(|s| s.name.as_str()).collect();
                    self.err(
                        "E-CONFIG",
                        span,
                        format!(
                            "'{value}' is not a value of {} (values: {})",
                            f.name,
                            list.join(", ")
                        ),
                    );
                    return;
                }
            },
        };
        let cur = set.vals[i].unwrap_or(dev.config[i].default);
        set.vals[i] = Some((cur & !(mask << f.pos)) | (v << f.pos));
        set.masks[i] |= mask << f.pos;
    }
}

fn nearest<'a>(name: &str, names: impl Iterator<Item = &'a str>) -> Option<&'a str> {
    names
        .map(|n| {
            (
                crate::expr::edit_distance(&name.to_ascii_uppercase(), &n.to_ascii_uppercase()),
                n,
            )
        })
        .filter(|(d, _)| *d <= 2 && *d < name.len())
        .min_by_key(|(d, _)| *d)
        .map(|(_, n)| n)
}
