//! The comments of the C source, for the assembly file and the listing.
//!
//! The line marks say which source line each instruction is from. This finds the comments that belong with that line:
//! those on the lines directly above it, one at its end, the heading of the function it is in, and the heading of the
//! file. They are added to the files a person reads, after the code is built, so they never change it.

use std::collections::{HashMap, HashSet};

#[derive(Default)]
struct Line {
    /// Something other than white space and comments.
    code: bool,
    /// The text of the line's comment, `Some` also for an empty line inside a block comment.
    comment: Option<String>,
    /// For a line that goes on with a comment begun after code, the line of that code.
    owner: Option<usize>,
}

/// Where the reader is among the definitions of a file.
#[derive(Clone, Copy, Default)]
struct Scope {
    /// The braces open, and the line the function definition they are in starts on.
    depth: u32,
    inside: Option<usize>,
    /// The declaration being read outside them: its first line, and whether it has a `(` and an `=`.
    start: Option<usize>,
    paren: bool,
    assign: bool,
}

/// An `#if` group being read: the braces of one branch count.
struct Branch {
    entry: Scope,
    /// The scope at the end of the branch that counts, once it has been passed.
    kept: Option<Scope>,
    /// The branch being read is `#if 0`.
    dead: bool,
}

impl Branch {
    fn directive(open: &mut Vec<Branch>, scope: &mut Scope, code: &str) {
        let mut words = code.trim_start().trim_start_matches('#').split_whitespace();
        match words.next() {
            Some(name @ ("if" | "ifdef" | "ifndef")) => {
                let dead = name == "if" && words.next() == Some("0") && words.next().is_none();
                open.push(Branch { entry: *scope, kept: None, dead });
            }
            Some("else" | "elif" | "elifdef" | "elifndef") => {
                if let Some(b) = open.last_mut() {
                    if !b.dead {
                        b.kept.get_or_insert(*scope);
                    }
                    b.dead = false;
                    *scope = b.entry;
                }
            }
            Some("endif") => {
                if let Some(b) = open.pop() {
                    *scope = b.kept.unwrap_or(if b.dead { b.entry } else { *scope });
                }
            }
            _ => {}
        }
    }
}

struct Source {
    lines: Vec<Line>,
    /// For each line in a function definition, the line the definition starts on (both counted from 0).
    function: Vec<Option<usize>>,
}

impl Source {
    fn read(text: &str) -> Self {
        let mut lines = Vec::new();
        let mut function = Vec::new();
        // the lexer's state carried from line to line; `owner` is the code line an open comment began on
        let (mut block, mut slashes, mut preprocessor) = (false, false, false);
        let (mut quote, mut owner) = (None, None);
        let (mut scope, mut branches) = (Scope::default(), Vec::new());
        for (n, raw) in text.lines().enumerate() {
            let mut comment = String::new();
            let (carried, continued) = (block || slashes, owner);
            let mut commented = carried;
            let mut code = String::new();
            let mut chars = raw.chars().peekable();
            while let Some(c) = chars.next() {
                if slashes {
                    comment.push(c);
                } else if block {
                    if c == '*' && chars.next_if_eq(&'/').is_some() {
                        (block, owner) = (false, None);
                        comment.push(' ');
                    } else {
                        comment.push(c);
                    }
                } else if let Some(q) = quote {
                    code.push(' ');
                    if c == '\\' {
                        chars.next();
                    } else if c == q {
                        quote = None;
                    }
                } else if c == '/' && chars.next_if_eq(&'/').is_some() {
                    (slashes, commented) = (true, true);
                    owner = (!code.trim().is_empty()).then_some(n);
                    skip_markers(&mut chars);
                } else if c == '/' && chars.next_if_eq(&'*').is_some() {
                    (block, commented) = (true, true);
                    owner = (!code.trim().is_empty()).then_some(n);
                    skip_markers(&mut chars);
                } else {
                    if c == '"' || c == '\'' {
                        quote = Some(c);
                    }
                    code.push(c);
                }
            }
            // a `//` comment, and a string, go on over a backslash at the end of their line
            let joined = raw.ends_with('\\');
            slashes = slashes && joined;
            quote = quote.filter(|_| joined);
            if !block && !slashes {
                owner = None;
            }
            let has_code = !code.trim().is_empty();
            lines.push(Line {
                code: has_code,
                comment: commented.then(|| clean(&comment, carried)),
                owner: continued.filter(|_| !has_code),
            });

            if preprocessor || code.trim_start().starts_with('#') {
                if !preprocessor {
                    Branch::directive(&mut branches, &mut scope, &code);
                }
                preprocessor = joined;
                function.push(scope.inside);
                continue;
            }
            let mut here = scope.inside;
            for c in code.chars() {
                if scope.depth == 0 && !c.is_whitespace() && !matches!(c, ';' | '{' | '}') {
                    scope.start.get_or_insert(n);
                }
                match c {
                    '(' if scope.depth == 0 => scope.paren = true,
                    '=' if scope.depth == 0 => scope.assign = true,
                    '{' => {
                        if scope.depth == 0 && scope.paren && !scope.assign {
                            scope.inside = scope.start;
                            here = scope.inside;
                        }
                        scope.depth += 1;
                    }
                    '}' => {
                        scope.depth = scope.depth.saturating_sub(1);
                        if scope.depth == 0 {
                            scope = Scope::default();
                        }
                    }
                    ';' if scope.depth == 0 => (scope.start, scope.paren, scope.assign) = (None, false, false),
                    _ => {}
                }
            }
            function.push(here.or(scope.inside));
        }
        Source { lines, function }
    }

    /// The lines that hold only comments directly above line `n`.
    fn above(&self, n: usize) -> std::ops::Range<usize> {
        let mut from = n.min(self.lines.len());
        while from > 0 && !self.lines[from - 1].code && self.lines[from - 1].comment.is_some() && self.lines[from - 1].owner.is_none() {
            from -= 1;
        }
        from..n.min(self.lines.len())
    }

    /// The comment lines the file begins with, unless they are the heading of a function that follows them at once.
    fn head(&self) -> std::ops::Range<usize> {
        let blank = |l: &Line| !l.code && l.comment.is_none();
        let from = self.lines.iter().take_while(|l| blank(l)).count();
        let to = from + self.lines[from..].iter().take_while(|l| !l.code && l.comment.is_some()).count();
        if self.function.get(to) == Some(&Some(to)) { from..from } else { from..to }
    }
}

/// Passes over what a `//` or `/*` is decorated with: `///`, `//!`, `/**`.
fn skip_markers(chars: &mut std::iter::Peekable<std::str::Chars>) {
    loop {
        let mut ahead = chars.clone();
        match ahead.next() {
            // not the `*/` that ends the comment
            Some('*') if ahead.peek() != Some(&'/') => {}
            Some('!' | '/') => {}
            _ => return,
        }
        chars.next();
    }
}

/// A comment's text as it is written after `;`: without the `*` that lines up a block (`carried`: the line goes on with
/// a comment), and without what the preprocessor of an assembler would read in it (the start of a block comment, a
/// backslash joining the next line).
fn clean(text: &str, carried: bool) -> String {
    let mut t = text.trim();
    if carried {
        let rest = t.trim_start_matches('*');
        if rest.len() < t.len() && (rest.is_empty() || rest.starts_with(char::is_whitespace)) {
            t = rest.trim_start();
        }
    }
    let mut t = t.replace("/*", "/ *");
    while t.ends_with('\\') || t.ends_with(char::is_whitespace) {
        t.pop();
    }
    t
}

/// The comments of the program's source files, each given out once.
pub struct Comments<'a> {
    read: &'a dyn Fn(&str) -> Option<String>,
    files: HashMap<String, Source>,
    given: HashSet<(String, usize)>,
}

impl<'a> Comments<'a> {
    /// `read` gives the text of a source file named by a line mark, `None` for one whose comments are not wanted.
    pub fn new(read: &'a dyn Fn(&str) -> Option<String>) -> Self {
        Comments { read, files: HashMap::new(), given: HashSet::new() }
    }

    fn source(&mut self, file: &str) -> &Source {
        let read = self.read;
        self.files.entry(file.to_string()).or_insert_with(|| Source::read(&read(file).unwrap_or_default()))
    }

    /// The heading of `file`, for the top of what is written: `take` does not give it again.
    pub fn head(&mut self, file: &str) -> Vec<String> {
        let wanted = self.source(file).head().collect();
        self.give(file, wanted)
    }

    /// The comments that belong with line `line` (from 1) of `file` and have not been given yet. `trailing` also takes
    /// the one at the end of the line, for a file that does not quote the line itself.
    pub fn take(&mut self, file: &str, line: u32, trailing: bool) -> Vec<String> {
        let source = self.source(file);
        let Some(n) = (line as usize).checked_sub(1).filter(|&n| n < source.lines.len()) else { return Vec::new() };
        let mut wanted: Vec<usize> = source.head().collect();
        if let Some(start) = source.function[n] {
            wanted.extend(source.above(start));
        }
        wanted.extend(source.above(n));
        if trailing {
            wanted.push(n);
        }
        // the rest of a comment begun at the end of the line
        wanted.extend((n + 1..source.lines.len()).take_while(|&i| source.lines[i].owner == Some(n)));
        self.give(file, wanted)
    }

    fn give(&mut self, file: &str, wanted: Vec<usize>) -> Vec<String> {
        let mut out = Vec::new();
        for i in wanted {
            if let Some(text) = self.files[file].lines[i].comment.as_ref()
                && self.given.insert((file.to_string(), i))
                && !text.is_empty()
            {
                out.push(text.clone());
            }
        }
        out
    }
}

/// Puts the headings of `sources` after the first line of `text`, which names the device.
pub fn head(text: &str, sources: &[String], comments: &mut Comments) -> String {
    let lines: String = sources.iter().flat_map(|f| comments.head(f)).map(|c| format!("; {c}\n")).collect();
    let at = text.find('\n').map_or(text.len(), |n| n + 1);
    [&text[..at], &lines, &text[at..]].concat()
}

/// The marked assembly with the source's comments above the instructions of the lines they belong to. The line marks
/// stay, so this is what the assembler is given: a message of its about a line is about the same line of the file kept.
pub fn annotate(marked: &str, comments: &mut Comments) -> String {
    let mut out = String::with_capacity(marked.len());
    // the source line of the last mark, and of the last instruction
    let (mut cur, mut shown) = (None, None);
    // marks not yet written: a comment goes before them, as `pic-as` counts the lines after one
    let mut marks = Vec::new();
    for line in marked.lines() {
        if crate::lines::is_mark(line) {
            if let Some(r) = line.trim_start().strip_prefix("#line ") {
                let (n, file) = r.split_once(' ').unwrap_or((r, ""));
                cur = Some((file.trim().trim_matches('"'), n.parse().unwrap_or(0)));
            }
            marks.push(line);
            continue;
        }
        let t = line.trim_start();
        let instruction = line.starts_with("    ") && !t.starts_with(';') && !t.starts_with("ORG ");
        if instruction && cur != shown {
            if let Some((file, n)) = cur {
                for c in comments.take(file, n, true) {
                    out.push_str("    ; ");
                    out.push_str(&c);
                    out.push('\n');
                }
            }
            shown = cur;
        }
        for l in marks.drain(..).chain(std::iter::once(line)) {
            out.push_str(l);
            out.push('\n');
        }
    }
    for l in marks {
        out.push_str(l);
        out.push('\n');
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const SOURCE: &str = "// Blinks a lamp.\n\n#include <xc.h>\n\n/* The pin's own\n * routine. */\nstatic void\nflip(void)\n{\n    LATA ^= 1; // the lamp\n}\n\n// not about any code\n\nvoid main(void) {\n    // outputs\n    TRISA = 0; /* all of /* port A \\ */\n    puts(\"// {\"); flip();\n}\n";

    fn read(_: &str) -> Option<String> {
        Some(SOURCE.to_string())
    }

    #[test]
    fn a_line_takes_the_headings_the_comments_above_and_its_own() {
        let mut c = Comments::new(&read);
        assert_eq!(c.take("a.c", 10, true), ["Blinks a lamp.", "The pin's own", "routine.", "the lamp"]);
        assert_eq!(c.take("a.c", 17, true), ["outputs", "all of / * port A"]);
        // once only, and a `//` in a string is not a comment
        assert!(c.take("a.c", 10, true).is_empty());
        assert!(c.take("a.c", 18, true).is_empty());
        assert!(c.take("a.c", 999, true).is_empty());
    }

    #[test]
    fn a_quoted_line_keeps_its_own_comment() {
        let mut c = Comments::new(&read);
        assert_eq!(c.take("a.c", 17, false), ["Blinks a lamp.", "outputs"]);
    }

    #[test]
    fn the_heading_of_a_file_goes_to_the_top() {
        let read = |f: &str| {
            Some(
                if f == "a.c" { "// About.\n#include <x.h>\nvoid f(void) {\n    g();\n}\n" } else { "// Of f.\nvoid f(void) {\n}\n" }
                    .to_string(),
            )
        };
        let mut c = Comments::new(&read);
        let sources = ["a.c".to_string(), "b.c".to_string()];
        assert_eq!(head("; device\ncode\n", &sources, &mut c), "; device\n; About.\ncode\n");
        assert!(c.take("a.c", 4, true).is_empty());
        // the only comment above a function is that function's, not the file's
        assert_eq!(c.take("b.c", 2, true), ["Of f."]);
    }

    #[test]
    fn marks_that_start_a_comment_are_not_taken_from_its_words() {
        let read = |_: &str| Some("x(); // !ready\n/** *p is shared\n *q too\n * and r\n ***/\ny();\n".to_string());
        let mut c = Comments::new(&read);
        assert_eq!(c.take("a.c", 1, true), ["!ready"]);
        assert_eq!(c.take("a.c", 6, true), ["*p is shared", "*q too", "and r"]);
    }

    #[test]
    fn a_comment_begun_after_code_stays_with_it() {
        let read = |_: &str| Some("\nx = 1; /* sets x, which\n the ISR reads */\ny = 2;\ns = \"a:\\\n//b\";\nz = 3;\n".to_string());
        let mut c = Comments::new(&read);
        assert!(c.take("a.c", 4, true).is_empty());
        assert_eq!(c.take("a.c", 2, true), ["sets x, which", "the ISR reads"]);
        assert!(c.take("a.c", 7, true).is_empty());
    }

    #[test]
    fn one_branch_of_a_condition_counts_its_braces() {
        let read = |_: &str| {
            Some("#if 0\n{\n#endif\n#ifdef F\nvoid f(void) {\n#else\nvoid f(int x) {\n#endif\n}\n// Main loop\nvoid main(void)\n{\n    x = 1;\n}\n".to_string())
        };
        assert_eq!(Comments::new(&read).take("a.c", 13, true), ["Main loop"]);
    }

    #[test]
    fn the_assembly_takes_comments_before_the_marks() {
        let marked = "a:\n#line 17 \"a.c\"\n    clrf TRISA\n#line 17 \"a.c\"\n    nop\n    ORG 0x10\n";
        let got = annotate(marked, &mut Comments::new(&read));
        assert_eq!(
            got,
            "a:\n    ; Blinks a lamp.\n    ; outputs\n    ; all of / * port A\n#line 17 \"a.c\"\n    clrf TRISA\n#line 17 \"a.c\"\n    nop\n    ORG 0x10\n"
        );
    }
}
