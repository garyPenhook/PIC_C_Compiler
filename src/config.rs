//! `#pragma config` (XC8 user's guide DS-50002737L 5.2.4): `setting = value` for a configuration field, with the value a name
//! of the device description or a number, and `register = literal` for a whole configuration register. The words of
//! the registers the pragmas touch are the device's defaults with the given fields replaced.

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
    /// bit different values.
    pub(crate) fn config_words(
        &mut self,
        pragmas: &[(Span, String)],
        ends: &[usize],
    ) -> Vec<(String, u32, u16)> {
        let dev = self.dev;
        let mut all = Settings::new(dev.config.len());
        let mut start = 0;
        for &end in ends {
            let mut file = Settings::new(dev.config.len());
            let mut last = Span::default();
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
        let mut words: Vec<(String, u32, u16)> = dev
            .config
            .iter()
            .zip(all.vals)
            .filter_map(|(r, v)| v.map(|v| (r.name.clone(), r.addr, v as u16)))
            .collect();
        // each ID location is a word at 200000h + 2n (XC8 DS-50002737L 5.2.6)
        words.extend(
            all.ids
                .into_iter()
                .map(|(n, v)| (format!("IDLOC{n}"), 0x20_0000 + 2 * n, v as u16)),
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
            // `IDLOCn = value`: decimal or 0x hexadecimal, never binary (DS-50002737L 5.2.5); 128 words, 16 bits each
            let Ok(n) = name[5..].parse::<u32>() else {
                self.err(
                    "E-CONFIG",
                    span,
                    format!("'{name}' is not an ID location (IDLOC0 to IDLOC127)"),
                );
                return;
            };
            if n > 127 {
                self.err(
                    "E-CONFIG",
                    span,
                    format!("'{name}' is outside the 128 ID locations of the part"),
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
            if v > 0xFFFF {
                self.diags.warn(
                    "W-CONFIG",
                    span,
                    format!(
                        "{v:#X} does not fit an ID location and is truncated to {:#X}",
                        v & 0xFFFF
                    ),
                );
            }
            set.ids.insert(n, v & 0xFFFF);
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
        // a name of the device description wins over a number: `WDTPS = 32` may be a name
        let v = match f
            .settings
            .iter()
            .find(|s| s.name.eq_ignore_ascii_case(value))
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
