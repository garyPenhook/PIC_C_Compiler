//! Source line marks for the debugger.
//!
//! The code generator can write a mark (`#line` for `pic-as`, `.file` and `.loc` for XC-DSC) before the code of each
//! statement, but the marks stand between instructions that some peephole passes look at together. So the program is
//! built without them, and the marks are copied onto it from a second run: debugging information never changes the code.

pub(crate) fn is_mark(line: &str) -> bool {
    let t = line.trim_start();
    t.starts_with("#line ") || t.starts_with(".loc ") || t.starts_with(".file ")
}

/// The assembly as the user keeps it: without the line marks, which are for the assembler's debug information and the
/// listing. The `;SYM` addresses stay: simulators take the program's symbols from them.
pub fn strip(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for line in text.lines().filter(|l| !is_mark(l)) {
        out.push_str(line);
        out.push('\n');
    }
    out
}

/// `plain`, the assembly of the program, with the line marks of `marked`, the same program generated with marks. Where
/// the two differ in more than the marks, an instruction that only `plain` has belongs to the line before it.
pub fn transfer<'a>(plain: &str, marked: &'a str) -> String {
    // each line of `marked` that is not a mark, with the marks right before it
    let mut theirs: Vec<(Vec<&str>, &str)> = Vec::new();
    let mut marks: Vec<&str> = Vec::new();
    for line in marked.lines() {
        if is_mark(line) {
            marks.push(line);
        } else {
            theirs.push((std::mem::take(&mut marks), line));
        }
    }
    let ours: Vec<&str> = plain.lines().collect();
    if ours.len() == theirs.len() && ours.iter().zip(&theirs).all(|(a, b)| *a == b.1) {
        return marked.to_string();
    }
    // Where they part, the nearest place at which this many lines agree again.
    const AGREE: usize = 3;
    const FAR: usize = 300;
    // Past this many places, the two are not versions of one program: the code goes without lines.
    const PLACES: usize = 2000;
    let agree = |i: usize, j: usize| {
        let n = AGREE.min(ours.len() - i).min(theirs.len() - j);
        n > 0 && (0..n).all(|k| ours[i + k] == theirs[j + k].1)
    };
    let mut out = String::with_capacity(marked.len());
    let mut line = |marks: &[&str], text: &str| {
        for m in marks.iter().chain(std::iter::once(&text)) {
            out.push_str(m);
            out.push('\n');
        }
    };
    // the last `#line` copied: `pic-as` counts lines after one, so each instruction needs its own
    let mut last: Option<&str> = None;
    let (mut i, mut j) = (0, 0);
    let mut places = 0;
    while i < ours.len() {
        if j < theirs.len() && ours[i] == theirs[j].1 {
            last = theirs[j].0.iter().rev().find(|m| m.starts_with("#line ")).copied().or(last);
            line(&theirs[j].0, ours[i]);
            i += 1;
            j += 1;
            continue;
        }
        places += 1;
        if places > PLACES {
            return plain.to_string();
        }
        let next = (j < theirs.len())
            .then(|| {
                (1..=FAR)
                    .find_map(|d| (0..=d).map(|a| (i + a, j + d - a)).find(|&(a, b)| a < ours.len() && b < theirs.len() && agree(a, b)))
            })
            .flatten();
        // past the end of `marked`, the rest of `plain` is one stretch
        let (to_i, to_j) = next.unwrap_or(if j < theirs.len() { (i + 1, j) } else { (ours.len(), j) });
        // The stretch of `marked` that these instructions replace gives them its lines, in order.
        let (mine, gone) = (to_i - i, &theirs[j..to_j]);
        let line_of = |t: &(Vec<&'a str>, &str)| t.0.iter().rev().find(|m| m.starts_with("#line ")).copied();
        for (k, &text) in ours[i..to_i].iter().enumerate() {
            let instruction = text.starts_with("    ") && !text.trim_start().starts_with(';');
            let own = gone.get(k * gone.len() / mine).and_then(line_of);
            line(own.or(last).filter(|_| instruction).as_slice(), text);
        }
        last = gone.iter().rev().find_map(line_of).or(last);
        // a `.loc` holds until the next one
        if let Some(&loc) = gone.iter().flat_map(|t| &t.0).rfind(|m| m.trim_start().starts_with(".loc ")) {
            line(&[], loc);
        }
        (i, j) = (to_i, to_j);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn unmarked(text: &str) -> Vec<&str> {
        text.lines().filter(|l| !is_mark(l)).collect()
    }

    #[test]
    fn the_same_code_takes_the_marked_text() {
        let marked = "a:\n#line 1 \"x.c\"\n    movlw 1\n#line 2 \"x.c\"\n    return\n";
        assert_eq!(transfer("a:\n    movlw 1\n    return\n", marked), marked);
    }

    #[test]
    fn other_code_keeps_its_instructions_and_gets_the_lines() {
        let plain = "a:\n    movff X, Y\n    nop\n    clrf Z\n    return\n";
        let marked = "a:\n#line 1 \"x.c\"\n    movff X, T\n#line 1 \"x.c\"\n    movff T, Y\n#line 2 \"x.c\"\n    nop\n#line 3 \"x.c\"\n    clrf Z\n#line 4 \"x.c\"\n    return\n";
        let got = transfer(plain, marked);
        assert_eq!(unmarked(&got), plain.lines().collect::<Vec<_>>());
        assert!(got.contains("#line 2 \"x.c\"\n    nop\n#line 3 \"x.c\"\n    clrf Z\n#line 4 \"x.c\"\n    return\n"), "{got}");
        // the instruction that replaces two of line 1's is line 1's
        assert!(got.contains("#line 1 \"x.c\"\n    movff X, Y\n"), "{got}");
    }

    #[test]
    fn unrelated_text_is_left_without_lines() {
        assert_eq!(transfer("a:\n    nop\n", ""), "a:\n    nop\n");
    }
}
