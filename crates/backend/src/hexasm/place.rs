//! Where the relocatable sections of assembly modules go, as `pic-as`'s linker puts them.
//!
//! Each file's part of a section is placed by itself. Sections are taken by the size of their class (the smaller first,
//! so that a bank's own sections come before those that may go in any bank), then by their own size, the larger first,
//! then the later file first, then in the order declared. A section goes in the first of its class's ranges that has
//! room. A bank's sections go as low as they can. Program memory, `ABS1` and `BIGRAM` are filled from the top, the
//! higher free runs first, except that a run left above a section already placed is filled from its bottom, unless that
//! section is at the bottom of the range. (Measured on `pic-as` 4.00; `tests/hexasm.rs` compares.)

use devdesc::Device;

/// The addresses a linker class covers, in the units of its sections' location counter.
pub(super) struct Class {
    ranges: Vec<(u32, u32)>,
    pub space: Space,
    /// Filled from the top: program memory, and the classes that take any bank.
    from_top: bool,
}

/// The memories, each with its own addresses.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Space {
    Program = 0,
    Data = 1,
    Eeprom = 2,
}

/// Ranges that touch, made one.
fn merged(mut ranges: Vec<(u32, u32)>) -> Vec<(u32, u32)> {
    ranges.sort_unstable();
    let mut out: Vec<(u32, u32)> = Vec::new();
    for (s, e) in ranges {
        match out.last_mut() {
            Some(last) if s <= last.1 => last.1 = last.1.max(e),
            _ => out.push((s, e)),
        }
    }
    out
}

fn blocks(end: u32, size: u32) -> Vec<(u32, u32)> {
    (0..end.div_ceil(size)).map(|k| (k * size, ((k + 1) * size).min(end))).collect()
}

/// The class `name` of the part, or `None` for one the built-in assembler does not have.
/// The part's RAM.
pub(super) fn ram(dev: &Device) -> Vec<(u32, u32)> {
    merged(dev.memory.data.gpr.iter().filter(|r| !r.system && r.end > r.start).map(|r| (r.start, r.end)).collect())
}

pub(super) fn class(dev: &Device, name: &str) -> Option<Class> {
    let pic16 = dev.device.family == "pic16e";
    let d = &dev.memory.data;
    let split = d.access_ram.end;
    let gpr: Vec<(u32, u32)> = d.gpr.iter().filter(|r| !r.system && r.end > r.start).map(|r| (r.start, r.end)).collect();
    // RAM every bank sees: the access bank's on the PIC18, the common bytes on the PIC16
    let shared = |&(s, e): &(u32, u32)| if pic16 { s & 0x7F >= 0x70 && e - s <= 0x10 } else { s < split && e <= split };
    let banked: Vec<(u32, u32)> = gpr.iter().copied().filter(|r| !shared(r)).collect();
    let data = |ranges| Some(Class { ranges, space: Space::Data, from_top: false });
    let program = |ranges| Some(Class { ranges, space: Space::Program, from_top: true });
    let anywhere = |ranges| Some(Class { ranges, space: Space::Data, from_top: true });
    let size = dev.memory.program.size;
    match name {
        "COMRAM" if !pic16 => data(gpr.iter().copied().filter(shared).collect()),
        "COMMON" if pic16 => data(gpr.iter().copied().filter(shared).collect()),
        "RAM" => data(banked),
        "ABS1" => anywhere(merged(gpr)),
        // on the PIC16 it is the linear addresses of the banks, which the built-in assembler does not place
        "BIGRAM" if !pic16 => anywhere(merged(gpr)),
        "CODE" if pic16 => program(blocks(size, 0x800)),
        "CODE" => program(vec![(0, size)]),
        "CONST" if !pic16 => program(vec![(0, size)]),
        "CONST" | "STRING" | "ENTRY" if pic16 => program(blocks(size, 0x100)),
        "STRCODE" if pic16 => program(vec![(0, size)]),
        "EEDATA" if dev.memory.eeprom.size > 0 => {
            // the PIC16 gives its EEPROM sections offsets into it
            let start = if pic16 { 0 } else { dev.memory.eeprom.start };
            Some(Class { ranges: vec![(start, start + dev.memory.eeprom.size)], space: Space::Eeprom, from_top: false })
        }
        _ => {
            let bank: u8 = name.strip_prefix("BANK")?.parse().ok()?;
            let ranges: Vec<(u32, u32)> = d.gpr.iter().filter(|r| r.bank == bank && !r.system).map(|r| (r.start, r.end)).filter(|r| !shared(r)).collect();
            if ranges.is_empty() { None } else { data(ranges) }
        }
    }
}

/// A section to place.
pub(super) struct Piece {
    pub class: Class,
    pub size: u32,
    pub align: u32,
    /// The file it is from, in the order linked, and its place among that file's sections.
    pub unit: usize,
    pub declared: usize,
}

/// Addresses already in use.
#[derive(Default)]
pub(super) struct Taken {
    /// `(first, one past the last, whether the linker put a section there)`.
    ranges: Vec<(u32, u32, bool)>,
    /// Those put there by name (`-Wl,-p`, `DABS`).
    named: Vec<(u32, u32)>,
}

impl Taken {
    /// How many of the addresses in `ranges` are taken.
    pub(super) fn within(&self, ranges: &[(u32, u32)]) -> u32 {
        let used = merged(self.ranges.iter().map(|r| (r.0, r.1)).collect());
        ranges.iter().map(|&(from, to)| used.iter().map(|&(s, e)| e.min(to).saturating_sub(s.max(from))).sum::<u32>()).sum()
    }

    /// Takes `from..to` for a section put there by name (`-Wl,-p`), unless something has part of it.
    pub(super) fn pin(&mut self, from: u32, to: u32) -> bool {
        let free = !self.ranges.iter().any(|&(s, e, _)| s < to && e > from);
        if free && to > from {
            self.named.push((from, to));
            self.ranges.push((from, to, true));
        }
        free
    }

    pub(super) fn keep(&mut self, ranges: &[(u32, u32)]) {
        self.ranges.extend(ranges.iter().map(|&(s, e)| (s, e, false)));
    }

    /// The free run of `start..end` that RAM filled from the bottom takes first: the highest one above something put there
    /// by name, directly or with sections the linker has since put on top of it. (Measured on `pic-as` 4.00.)
    fn above_named(&self, start: u32, end: u32) -> Vec<(u32, u32, bool)> {
        let mut found = self.gaps(start, end);
        found.retain(|&(from, ..)| {
            let mut at = from;
            loop {
                if self.named.iter().any(|&(s, e)| e == at && s >= start) {
                    return true;
                }
                match self.ranges.iter().find(|&&(s, e, placed)| placed && e == at && s >= start && s < at) {
                    Some(&(s, ..)) => at = s,
                    None => return false,
                }
            }
        });
        found.reverse();
        found
    }

    /// The free runs of `start..end`, lowest first, each with whether a section the linker placed ends where it starts,
    /// in a run of such sections that does not begin at `start`.
    fn gaps(&self, start: u32, end: u32) -> Vec<(u32, u32, bool)> {
        let mut used: Vec<(u32, u32, bool)> = self.ranges.iter().copied().filter(|&(s, e, _)| s < end && e > start).collect();
        used.sort_unstable();
        let mut gaps = Vec::new();
        let (mut at, mut after) = (start, false);
        // where the run of placed sections that ends at `at` began
        let mut run = None;
        for (s, e, placed) in used {
            if s > at {
                gaps.push((at, s, after));
                run = None;
            }
            if e >= at {
                run = placed.then(|| run.unwrap_or(s));
                (at, after) = (e, run.is_some_and(|r| r > start));
            }
        }
        if at < end {
            gaps.push((at, end, after));
        }
        gaps
    }
}

/// The address of each of `pieces`, or the index of the first that does not fit. `taken` holds the ranges of each
/// [`Space`] already in use, and is added to.
pub(super) fn place(pieces: &[Piece], taken: &mut [Taken; 3]) -> Result<Vec<u32>, usize> {
    let total = |c: &Class| c.ranges.iter().map(|(s, e)| e - s).sum::<u32>();
    let mut order: Vec<usize> = (0..pieces.len()).collect();
    order.sort_by_key(|&k| {
        let p = &pieces[k];
        (total(&p.class), std::cmp::Reverse(p.size), std::cmp::Reverse(p.unit), p.declared)
    });
    let mut at = vec![0; pieces.len()];
    for k in order {
        let p = &pieces[k];
        let align = p.align.max(1);
        if p.size == 0 {
            at[k] = p.class.ranges.first().map_or(0, |r| r.0);
            continue;
        }
        let taken = &mut taken[p.class.space as usize];
        let found = p.class.ranges.iter().find_map(|&(start, end)| {
            let low = |&(from, to, _): &(u32, u32, bool)| Some(from.next_multiple_of(align)).filter(|a| a + p.size <= to);
            if !p.class.from_top {
                return taken.above_named(start, end).iter().find_map(low).or_else(|| taken.gaps(start, end).iter().find_map(low));
            }
            // from the top, except the room left above a section already placed: the higher runs are tried first
            taken.gaps(start, end).iter().rev().find_map(|gap @ &(from, to, above)| {
                if above {
                    low(gap)
                } else {
                    Some(to.checked_sub(p.size)? / align * align).filter(|&a| a >= from)
                }
            })
        });
        let Some(a) = found else { return Err(k) };
        taken.ranges.push((a, a + p.size, true));
        at[k] = a;
    }
    Ok(at)
}
