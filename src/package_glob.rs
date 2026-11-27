//! Package filters use minimatch-style path globs. Brace expansion and negative
//! lookahead have explicit budgets so a package manifest cannot exhaust the stack.
use std::collections::{HashMap, HashSet};
const MAX_EXPANSIONS: usize = 1024;
const MAX_DEPTH: usize = 32;
const MAX_PATTERN: usize = 4096;

fn range_options(text: &str) -> Option<Vec<String>> {
    let mut fields = text.split("..");
    let first = fields.next()?;
    let last = fields.next()?;
    let step = fields
        .next()
        .map(str::parse::<i64>)
        .transpose()
        .ok()?
        .unwrap_or(1)
        .unsigned_abs()
        .max(1);
    if fields.next().is_some() {
        return None;
    }
    let integers = first.parse::<i64>().ok().zip(last.parse::<i64>().ok());
    let (start, end) = if let Some(n) = integers {
        n
    } else {
        if first.len() != 1
            || last.len() != 1
            || !first.as_bytes()[0].is_ascii_alphabetic()
            || !last.as_bytes()[0].is_ascii_alphabetic()
        {
            return None;
        }
        (first.as_bytes()[0] as i64, last.as_bytes()[0] as i64)
    };
    let count = start.abs_diff(end) / step;
    if count >= MAX_EXPANSIONS as u64 {
        return Some(Vec::new());
    }
    let padded = [first, last]
        .iter()
        .any(|s| s.trim_start_matches('-').len() > 1 && s.trim_start_matches('-').starts_with('0'));
    let width = first.len().max(last.len());
    Some(
        (0..=count)
            .map(|index| {
                let v = (i128::from(start)
                    + i128::from(index) * i128::from(step) * if end < start { -1 } else { 1 })
                    as i64;
                if integers.is_none() {
                    if v == 92 {
                        String::new()
                    } else {
                        (v as u8 as char).to_string()
                    }
                } else if padded {
                    format!("{v:0width$}")
                } else {
                    v.to_string()
                }
            })
            .collect(),
    )
}

pub(crate) fn expand(pattern: &str) -> Vec<String> {
    fn visit(text: &str, depth: usize, out: &mut Vec<String>, remaining: &mut usize) -> bool {
        if depth > MAX_DEPTH
            || out.len() >= MAX_EXPANSIONS
            || text.len() > MAX_PATTERN
            || *remaining == 0
        {
            return false;
        }
        *remaining -= 1;
        let mut stack: Vec<(usize, Vec<usize>)> = Vec::new();
        let mut groups = Vec::new();
        let mut escaped = false;
        for (i, c) in text.char_indices() {
            if escaped {
                escaped = false;
                continue;
            }
            match c {
                '\\' => escaped = true,
                '{' => {
                    if stack.len() >= MAX_DEPTH {
                        return false;
                    }
                    stack.push((i, Vec::new()));
                }
                ',' => {
                    if let Some((_, commas)) = stack.last_mut() {
                        commas.push(i)
                    }
                }
                '}' => {
                    if let Some((open, commas)) = stack.pop() {
                        groups.push((open, i, commas));
                    }
                }
                _ => {}
            }
        }
        groups.sort_by_key(|g| g.0);
        for (open, close, commas) in groups {
            if text[..open].ends_with('$') {
                continue;
            }
            let alternatives = if commas.is_empty() {
                let Some(range) = range_options(&text[open + 1..close]) else {
                    continue;
                };
                if range.is_empty() {
                    return false;
                }
                range
            } else {
                let mut start = open + 1;
                commas
                    .into_iter()
                    .chain([close])
                    .map(|end| {
                        let value = text[start..end].to_string();
                        start = end + 1;
                        value
                    })
                    .collect()
            };
            for replacement in alternatives {
                let next = format!("{}{replacement}{}", &text[..open], &text[close + 1..]);
                if !visit(&next, depth + 1, out, remaining) {
                    return false;
                }
            }
            return true;
        }
        out.push(text.into());
        true
    }
    if !pattern.contains('{') {
        return (pattern.len() <= MAX_PATTERN)
            .then(|| pattern.to_owned())
            .into_iter()
            .collect();
    }
    let mut out = Vec::new();
    if !visit(pattern, 0, &mut out, &mut (MAX_EXPANSIONS * 4)) {
        out.clear();
    }
    out
}

#[derive(Clone)]
struct Class {
    glob: Option<glob::Pattern>,
    named: Vec<String>,
    negated: bool,
}
impl Class {
    fn new(text: &str) -> Option<Self> {
        let inner = &text[1..text.len() - 1];
        let negated = inner.starts_with(['!', '^']);
        let mut raw = inner[usize::from(negated)..].to_owned();
        let mut named = Vec::new();
        while let Some(start) = raw.find("[:") {
            let end = raw[start + 2..].find(":]")? + start + 2;
            named.push(raw[start + 2..end].to_string());
            raw.replace_range(start..end + 2, "");
        }
        let glob = if raw.is_empty() {
            None
        } else {
            Some(glob::Pattern::new(&format!("[{raw}]")).ok()?)
        };
        Some(Self {
            glob,
            named,
            negated,
        })
    }
    fn matches(&self, c: char) -> bool {
        use icu_properties::{
            CodePointMapData,
            props::{GeneralCategory as GC, GeneralCategoryGroup as G},
        };
        let named = || {
            let category = CodePointMapData::<GC>::new().get(c);
            let letter = G::Letter.contains(category) || category == GC::LetterNumber;
            self.named.iter().any(|name| match name.as_str() {
                "alnum" => letter || category == GC::DecimalNumber,
                "alpha" => letter,
                "ascii" => c.is_ascii(),
                "blank" => category == GC::SpaceSeparator || c == '\t',
                "cntrl" => category == GC::Control,
                "digit" => category == GC::DecimalNumber,
                "graph" => !G::Separator.contains(category) && !G::Other.contains(category),
                "lower" => category == GC::LowercaseLetter,
                "upper" => category == GC::UppercaseLetter,
                // minimatch 10.2.6 translates [:print:] to Unicode category C.
                "print" => G::Other.contains(category),
                "punct" => G::Punctuation.contains(category),
                "space" => {
                    G::Separator.contains(category)
                        || matches!(c, '\t' | '\r' | '\n' | '\x0B' | '\x0C')
                }
                "word" => {
                    letter || matches!(category, GC::DecimalNumber | GC::ConnectorPunctuation)
                }
                "xdigit" => c.is_ascii_hexdigit(),
                _ => false,
            })
        };
        (self
            .glob
            .as_ref()
            .is_some_and(|g| g.matches(c.encode_utf8(&mut [0; 4])))
            || (!self.named.is_empty() && named()))
            != self.negated
    }
}

#[derive(Clone)]
enum Piece {
    Literal(char),
    Any,
    Star,
    Class(Class, bool),
    Group(char, Vec<Vec<Piece>>),
}
fn parse(
    chars: &[char],
    pos: &mut usize,
    nested: bool,
    depth: usize,
    budget: &mut usize,
) -> Option<Vec<Piece>> {
    if depth > MAX_DEPTH {
        return None;
    }
    let mut result = Vec::new();
    while let Some(&c) = chars.get(*pos) {
        *budget = budget.checked_sub(1)?;
        if nested && matches!(c, '|' | ')') {
            break;
        }
        *pos += 1;
        if matches!(c, '@' | '+' | '?' | '*' | '!') && chars.get(*pos) == Some(&'(') {
            let saved = *pos;
            *pos += 1;
            let mut alternatives = Vec::new();
            loop {
                alternatives.push(parse(chars, pos, true, depth + 1, budget)?);
                match chars.get(*pos) {
                    Some('|') => *pos += 1,
                    Some(')') => {
                        *pos += 1;
                        break;
                    }
                    _ => {
                        *pos = saved;
                        break;
                    }
                }
            }
            if *pos != saved {
                alternatives.retain(|s| !s.is_empty());
                if c == '!'
                    && (alternatives.is_empty()
                        || alternatives
                            .iter()
                            .flatten()
                            .any(|p| matches!(p, Piece::Group(..))))
                {
                    result.extend([Piece::Any, Piece::Star]);
                } else if alternatives.is_empty() {
                    result.extend(chars[saved - 1..*pos].iter().copied().map(Piece::Literal));
                } else {
                    result.push(Piece::Group(c, alternatives));
                }
                continue;
            }
        }
        let piece = match c {
            '*' => Piece::Star,
            '?' => Piece::Any,
            '\\' => {
                let escaped = chars.get(*pos).copied().unwrap_or('\\');
                if *pos < chars.len() {
                    *pos += 1;
                }
                Piece::Literal(escaped)
            }
            '[' => {
                let mut end = *pos;
                if matches!(chars.get(end), Some('!') | Some('^')) {
                    end += 1;
                }
                if chars.get(end) == Some(&']') {
                    end += 1;
                }
                while end < chars.len() && chars[end] != ']' {
                    if chars[end..].starts_with(&['[', ':'])
                        && let Some(n) = chars[end + 2..].windows(2).position(|p| p == [':', ']'])
                    {
                        end += n + 4;
                    } else {
                        end += 1;
                    }
                }
                if end < chars.len() {
                    let mut pattern: String = chars[*pos - 1..=end].iter().collect();
                    if pattern.starts_with("[^") {
                        pattern.replace_range(1..2, "!");
                    }
                    if let Some(class) = Class::new(&pattern) {
                        *pos = end + 1;
                        Piece::Class(class, pattern == "[.]")
                    } else {
                        Piece::Literal(c)
                    }
                } else {
                    Piece::Literal(c)
                }
            }
            _ => Piece::Literal(c),
        };
        result.push(piece);
    }
    Some(result)
}

enum Op {
    End,
    Literal(char, usize),
    Any(bool, usize),
    Class(Class, bool, usize),
    Star(bool, usize),
    Split(Vec<usize>),
    Neg(usize, usize, bool, Vec<(usize, usize)>),
}
struct Program(Vec<Op>);
impl Program {
    fn push(&mut self, op: Op) -> usize {
        self.0.push(op);
        self.0.len() - 1
    }
    fn compile(
        &mut self,
        seq: &[Piece],
        mut next: usize,
        start: bool,
        loops: &[(usize, usize)],
    ) -> usize {
        for (index, p) in seq.iter().enumerate().rev() {
            let leading = start && index == 0;
            next = match p {
                Piece::Literal(c) => self.push(Op::Literal(*c, next)),
                Piece::Any => self.push(Op::Any(leading, next)),
                Piece::Star => self.push(Op::Star(leading, next)),
                Piece::Class(g, dot) => self.push(Op::Class(g.clone(), leading && !dot, next)),
                Piece::Group(op, alts) => {
                    // Repetition uses a split node with a back edge. The interpreter
                    // visits any (instruction, input offset) pair once per search.
                    let repeat = matches!(op, '+' | '*');
                    let back = if repeat {
                        self.push(Op::Split(Vec::new()))
                    } else {
                        next
                    };
                    let mut context = loops.to_vec();
                    if repeat {
                        context.push((back, next));
                    }
                    let branch_end = if *op == '!'
                        && matches!(seq[index + 1..], [Piece::Star])
                        && matches!(self.0[next], Op::Star(_, 0))
                    {
                        self.push(Op::Any(false, next))
                    } else {
                        back
                    };
                    let starts: Vec<_> = alts
                        .iter()
                        .map(|s| self.compile(s, branch_end, leading, &context))
                        .collect();
                    if repeat {
                        let mut branches = starts.clone();
                        branches.push(next);
                        self.0[back] = Op::Split(branches);
                    }
                    let start_group = self.push(Op::Split(starts));
                    match op {
                        '@' | '+' => start_group,
                        '*' => back,
                        '?' => self.push(Op::Split(vec![start_group, next])),
                        '!' => self.push(Op::Neg(start_group, next, leading, loops.to_vec())),
                        _ => unreachable!(),
                    }
                }
            }
        }
        next
    }
}

struct Matcher<'a> {
    program: &'a Program,
    text: &'a [char],
    budget: usize,
    memo: HashMap<(usize, usize), bool>,
    active: HashSet<(usize, usize)>,
}
impl Matcher<'_> {
    fn accepts(&mut self, pc: usize, offset: usize, depth: usize, skip: &[(usize, usize)]) -> bool {
        if depth > MAX_DEPTH || self.budget == 0 {
            return false;
        }
        if let Some(&value) = self.memo.get(&(pc, offset)) {
            return value;
        }
        if !self.active.insert((pc, offset)) {
            return false;
        }
        let mut queue = vec![(pc, offset)];
        let mut visited = HashSet::new();
        let mut accepted = false;
        while let Some((i, pos)) = queue.pop() {
            if self.budget == 0 {
                break;
            }
            self.budget -= 1;
            if !visited.insert((i, pos)) {
                continue;
            }
            if let Some((_, end)) = skip.iter().find(|(start, _)| *start == i) {
                queue.push((*end, pos));
                continue;
            }
            let c = self.text.get(pos);
            let dot = pos == 0 && c == Some(&'.');
            match &self.program.0[i] {
                Op::End => {
                    if pos == self.text.len() {
                        accepted = true;
                        break;
                    }
                }
                Op::Literal(w, next) => {
                    if c == Some(w) {
                        queue.push((*next, pos + 1));
                    }
                }
                Op::Any(leading, next) => {
                    if c.is_some() && !(*leading && dot) {
                        queue.push((*next, pos + 1));
                    }
                }
                Op::Class(g, leading, next) => {
                    if let Some(c) = c
                        && !(*leading && dot)
                        && g.matches(*c)
                    {
                        queue.push((*next, pos + 1));
                    }
                }
                Op::Star(leading, next) => {
                    if !(*leading && dot) {
                        if c.is_some() {
                            queue.push((i, pos + 1));
                        }
                        queue.push((*next, pos));
                    }
                }
                Op::Split(branches) => {
                    if self.budget < branches.len() {
                        self.budget = 0;
                        break;
                    }
                    self.budget -= branches.len();
                    queue.extend(branches.iter().map(|&next| (next, pos)));
                }
                Op::Neg(forbidden, next, leading, lexical_loops) => {
                    let (forbidden, next) = (*forbidden, *next);
                    if !(*leading && dot || self.accepts(forbidden, pos, depth + 1, lexical_loops))
                    {
                        for end in pos..=self.text.len() {
                            if self.budget == 0 {
                                break;
                            }
                            self.budget -= 1;
                            queue.push((next, end));
                        }
                    }
                }
            }
        }
        self.active.remove(&(pc, offset));
        self.memo.insert((pc, offset), accepted);
        accepted && self.budget > 0
    }
}

pub(crate) fn segment(name: &str, pattern: &str) -> bool {
    if name.len() > MAX_PATTERN || pattern.len() > MAX_PATTERN {
        return false;
    }
    if !pattern.contains(['*', '?', '[', '(', '\\']) {
        return name == pattern;
    }
    if !pattern.is_empty() && pattern.bytes().all(|c| c == b'*') {
        return !name.is_empty() && !name.starts_with('.');
    }
    if !pattern.contains(['(', '\\', '[']) && !pattern.contains("**") {
        return (!name.starts_with('.') || pattern.starts_with('.'))
            && glob::Pattern::new(pattern).is_ok_and(|p| p.matches(name));
    }
    let chars: Vec<_> = pattern.chars().collect();
    let Some(seq) = parse(&chars, &mut 0, false, 0, &mut (MAX_PATTERN * 4)) else {
        return false;
    };
    let mut program = Program(vec![Op::End]);
    let start = program.compile(&seq, 0, true, &[]);
    let text: Vec<_> = name.chars().collect();
    Matcher {
        program: &program,
        text: &text,
        budget: 262144,
        memo: HashMap::new(),
        active: HashSet::new(),
    }
    .accepts(start, 0, 0, &[])
}

fn slash_parts(path: &str) -> Vec<&str> {
    if path.is_empty() {
        return vec![""];
    }
    let mut parts = Vec::new();
    if path.starts_with('/') {
        parts.push("");
    }
    parts.extend(path.split('/').filter(|part| !part.is_empty()));
    if path.ends_with('/') {
        parts.push("");
    }
    parts
}

/// Match one already brace-expanded POSIX path against its filter pattern.
pub(crate) fn path(name: &str, pattern: &str) -> bool {
    if name.len() > MAX_PATTERN || pattern.len() > MAX_PATTERN || pattern.starts_with('#') {
        return false;
    }
    let count = pattern.bytes().take_while(|b| *b == b'!').count();
    let pattern = &pattern[count..];
    let parts = slash_parts(name);
    let globs = slash_parts(pattern);
    if parts.len().saturating_mul(globs.len()) > 65536 {
        return false;
    }
    let mut reachable = vec![false; parts.len() + 1];
    reachable[0] = true;
    for (index, glob) in globs.iter().enumerate() {
        let mut next = vec![false; parts.len() + 1];
        if *glob == "**" {
            for n in 0..=parts.len() {
                if reachable[n] && (n < parts.len() || index + 1 < globs.len() || index == 0) {
                    next[n] = true;
                }
                if n > 0 && next[n - 1] && !parts[n - 1].starts_with('.') {
                    next[n] = true;
                }
            }
        } else {
            for n in 0..parts.len() {
                if reachable[n] && segment(parts[n], glob) {
                    next[n + 1] = true;
                }
            }
        }
        reachable = next;
    }
    let matched = reachable[parts.len()]
        || (parts.last() == Some(&"") && parts.len() > 1 && reachable[parts.len() - 1]);
    matched != (count % 2 == 1)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn agrees_with_pinned_minimatch_on_package_paths() {
        let reference = json::parse(include_str!("../tests/reference/package-globs.json")).unwrap();
        for case in reference.members() {
            let pattern = case["pattern"].as_str().unwrap();
            let parts = expand(pattern);
            for (key, expected) in [("matched", true), ("unmatched", false)] {
                for v in case[key].members() {
                    let name = v.as_str().unwrap();
                    assert_eq!(
                        parts.iter().any(|p| path(name, p)),
                        expected,
                        "{name:?} against {pattern:?}"
                    );
                }
            }
        }
    }
    #[test]
    fn bounds_expansion_depth_ranges_and_nested_empty_groups() {
        assert!(expand("{1..9999999999}").is_empty());
        assert!(expand(&"{a,b}".repeat(15)).is_empty());
        assert!(!segment(
            "a",
            &format!("{}a{}", "@(".repeat(64), ")".repeat(64))
        ));
        assert!(segment("abab", "*(|a|b)"));
    }
}
