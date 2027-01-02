//! Shell commands the coordinator may judge.
//!
//! A command is read by a small lexer that keeps what the shell would take literally and
//! refuses everything else, then each step is checked against its program's own table of
//! allowed options. The rough splitter in `permissions.rs` drops the quoting this needs,
//! so the credential and destructive checks keep using it, and this one only decides
//! what may reach the model.

use super::repo;
use super::rules::{dotted, linked_protected, path_problem, written_name_problem};
use std::path::Path;

/// One word as the shell will pass it, and whether any of it was quoted.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Word {
    pub text: String,
    pub quoted: bool,
}

#[derive(Debug, PartialEq, Eq)]
enum Token {
    Word(Word),
    /// `&&`
    And,
    /// `|`
    Pipe,
    /// `2>&1`
    ErrToOut,
}

/// Characters a word may hold outside quotes: none of them means anything to the shell.
fn plain_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | '/' | ':' | '=' | '+' | ',' | '@' | '%' | '^')
}

/// Split a command into words and the few operators allowed. Single quotes, and double
/// quotes holding no `$`, backtick, backslash or `!`, are taken literally, as the shell
/// takes them. Anything else the shell would expand, redirect or run goes to the user.
fn lex(command: &str) -> Result<Vec<Token>, &'static str> {
    let chars: Vec<char> = command.chars().collect();
    let mut tokens = Vec::new();
    let mut word = String::new();
    let (mut in_word, mut quoted) = (false, false);
    let flush = |tokens: &mut Vec<Token>, word: &mut String, in_word: &mut bool, quoted: &mut bool| {
        if *in_word {
            tokens.push(Token::Word(Word { text: std::mem::take(word), quoted: *quoted }));
        }
        (*in_word, *quoted) = (false, false);
    };
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        match c {
            ' ' | '\t' => flush(&mut tokens, &mut word, &mut in_word, &mut quoted),
            '\'' | '"' => {
                (in_word, quoted) = (true, true);
                i += 1;
                loop {
                    let Some(&inner) = chars.get(i) else { return Err("a quote is not closed") };
                    if inner == c {
                        break;
                    }
                    if c == '"' && matches!(inner, '$' | '`' | '\\' | '!') {
                        return Err("double quotes the shell would expand");
                    }
                    word.push(inner);
                    i += 1;
                }
            }
            '&' if chars.get(i + 1) == Some(&'&') => {
                flush(&mut tokens, &mut word, &mut in_word, &mut quoted);
                tokens.push(Token::And);
                i += 1;
            }
            '|' if chars.get(i + 1) != Some(&'|') => {
                flush(&mut tokens, &mut word, &mut in_word, &mut quoted);
                tokens.push(Token::Pipe);
            }
            // zsh replaces an unquoted `=name` with the path of the program `name`.
            '=' if !in_word => return Err("a word starting with `=`, which zsh expands"),
            '2' if !in_word
                && chars[i..].starts_with(&['2', '>', '&', '1'])
                && chars.get(i + 4).is_none_or(|next| matches!(next, ' ' | '\t')) =>
            {
                tokens.push(Token::ErrToOut);
                i += 3;
            }
            // `HEAD~1`: a tilde after a letter or digit is not a home folder.
            '~' if in_word && word.chars().last().is_some_and(|p| p.is_ascii_alphanumeric()) => word.push(c),
            c if plain_char(c) => {
                in_word = true;
                word.push(c);
            }
            '&' => return Err("it runs in the background"),
            '|' => return Err("it uses `||`"),
            _ => return Err("it uses shell features"),
        }
        i += 1;
    }
    flush(&mut tokens, &mut word, &mut in_word, &mut quoted);
    Ok(tokens)
}

/// Steps joined by `&&`, each a pipeline of simple commands joined by `|`.
type Chain = Vec<Vec<Vec<Word>>>;

fn chain(tokens: Vec<Token>) -> Result<Chain, &'static str> {
    let mut steps: Chain = vec![vec![Vec::new()]];
    for token in tokens {
        let step = steps.last_mut().expect("one step");
        match token {
            Token::Word(word) => step.last_mut().expect("one command").push(word),
            // Error output joins the output: nothing is written anywhere.
            Token::ErrToOut => {}
            Token::Pipe => step.push(Vec::new()),
            Token::And => steps.push(vec![Vec::new()]),
        }
    }
    if steps.iter().flatten().any(Vec::is_empty) {
        return Err("a step is empty");
    }
    Ok(steps)
}

/// How a program's operands are judged.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Operands {
    /// Every operand is a path inside the folder.
    Paths,
    /// Words only shown or matched (`echo`, a test name filter).
    Text,
    /// A search pattern first, unless an option gave it, then paths.
    PatternThenPaths,
}

/// The options one program (or subcommand) may take, spelled exactly.
struct Spec {
    /// Options without a value. A short one (`-l`) may be joined with others (`-la`).
    flags: &'static [&'static str],
    /// Options that take a value: the next word, `--name=value` for a long one, or digits
    /// right after a short one (`-n5`). Joined short options may end with one (`-sm msg`).
    valued: &'static [&'static str],
    /// Long options whose value the program reads only as `--name=value`: the next word is
    /// not theirs (`git log --pretty --output=f` writes `f`).
    attached: &'static [&'static str],
    /// Options whose value names files, checked like an operand.
    path_values: &'static [&'static str],
    /// `find` spells long options with one dash (`-name`): no joining.
    single_dash_long: bool,
    /// `-50` means fifty lines (`head`, `tail`, `git log`).
    numeric_count: bool,
    /// The most operands it may take (`uniq` writes to its second one).
    max_operands: usize,
    operands: Operands,
    /// What may follow `--`; `None` means only operands.
    after_dashdash: Option<&'static Spec>,
}

const fn spec(flags: &'static [&'static str], valued: &'static [&'static str]) -> Spec {
    Spec {
        flags,
        valued,
        attached: &[],
        path_values: &[],
        single_dash_long: false,
        numeric_count: false,
        max_operands: usize::MAX,
        operands: Operands::Paths,
        after_dashdash: None,
    }
}

const NO_OPTIONS: Spec = spec(&[], &[]);
const NOTHING: Spec = Spec { max_operands: 0, ..spec(&[], &[]) };

/// Read-only tools and simple file steps.
const PROGRAMS: &[(&str, Spec)] = &[
    ("ls", spec(&["-l", "-a", "-A", "-h", "-R", "-1", "-t", "-r", "-S", "-d", "-F"], &[])),
    ("cat", spec(&["-n", "-b", "-s", "-A", "-v"], &[])),
    ("head", Spec { numeric_count: true, ..spec(&["-q", "-v"], &["-n", "-c", "--lines", "--bytes"]) }),
    ("tail", Spec { numeric_count: true, ..spec(&["-q", "-v"], &["-n", "-c", "--lines", "--bytes"]) }),
    ("wc", spec(&["-l", "-w", "-c", "-m", "-L"], &[])),
    (
        "grep",
        Spec {
            operands: Operands::PatternThenPaths,
            ..spec(&["-n", "-i", "-l", "-L", "-c", "-v", "-w", "-x", "-E", "-F", "-G", "-H", "-h", "-o", "-q", "-s", "-I"], &["-e", "-A", "-B", "-C", "-m"])
        },
    ),
    (
        "rg",
        Spec {
            operands: Operands::PatternThenPaths,
            // No `-g`/`--glob` or `-t`/`--type`: they can name hidden files (`-g '*.env'`).
            ..spec(
                &["-n", "-N", "-i", "-S", "-s", "-l", "-c", "-v", "-w", "-x", "-F", "-H", "--no-heading", "--files", "--count", "--line-number", "--fixed-strings", "--ignore-case", "--smart-case", "--files-with-matches", "--word-regexp"],
                &["-e", "--regexp", "-T", "--type-not", "-A", "-B", "-C", "-m", "--max-count"],
            )
        },
    ),
    ("sort", spec(&["-n", "-r", "-u", "-f", "-b", "-V", "-h", "-s"], &["-k", "-t"])),
    ("uniq", Spec { max_operands: 1, ..spec(&["-c", "-d", "-u", "-i"], &[]) }),
    // No `-r` or `-N`: they read every file of two folders, hidden ones too.
    ("diff", Spec { max_operands: 2, ..spec(&["-u", "-q", "-w", "-b", "-B", "--brief", "--unified"], &[]) }),
    ("tree", spec(&["-a", "-d", "-f", "-i", "--noreport"], &["-L", "-I", "-P"])),
    ("file", spec(&["-b", "-i", "--mime", "--brief"], &[])),
    ("stat", NO_OPTIONS),
    ("du", spec(&["-s", "-h", "-a", "-c", "-k"], &["-d", "--max-depth"])),
    ("pwd", NOTHING),
    ("true", NOTHING),
    ("echo", Spec { operands: Operands::Text, ..spec(&["-n"], &[]) }),
    ("mkdir", spec(&["-p"], &[])),
    ("touch", NO_OPTIONS),
    (
        "find",
        Spec {
            single_dash_long: true,
            path_values: &["-newer"],
            ..spec(
                &["-print", "-empty", "-not", "-a", "-and", "-o", "-or"],
                &["-name", "-iname", "-path", "-ipath", "-type", "-maxdepth", "-mindepth", "-size", "-mtime", "-mmin", "-newer"],
            )
        },
    ),
];

/// Where `|` may lead: programs that only read what comes in, naming no files.
const PIPE_SINKS: [&str; 5] = ["head", "tail", "wc", "sort", "grep"];

/// `cargo` subcommands. They run the project's own code (build scripts, macros, tests),
/// which the prompt tells the coordinator.
const CARGO_COMMON: &[&str] = &["--locked", "--offline", "--frozen", "-q", "--quiet", "-v", "--verbose", "--release", "--all-targets", "--workspace", "--all-features", "--no-default-features", "--lib", "--bins", "--tests", "--examples", "--benches"];
const CARGO_VALUED: &[&str] = &["-p", "--package", "-F", "--features", "--bin", "--test", "--example", "--bench", "-j", "--jobs", "--exclude"];
const CARGO_TEST_FLAGS: &[&str] = &["--locked", "--offline", "--frozen", "-q", "--quiet", "-v", "--verbose", "--release", "--all-targets", "--workspace", "--all-features", "--no-default-features", "--lib", "--bins", "--tests", "--examples", "--doc", "--no-run", "--no-fail-fast"];
const CARGO_DOC_FLAGS: &[&str] = &["--locked", "--offline", "--frozen", "-q", "--quiet", "--release", "--workspace", "--all-features", "--no-default-features", "--lib", "--no-deps", "--document-private-items"];
const CARGO_TEST_BINARY: Spec = Spec { operands: Operands::Text, ..spec(&["--nocapture", "--ignored", "--include-ignored", "--exact", "--quiet", "-q", "--show-output"], &["--test-threads", "--skip"]) };
const CLIPPY_LINTS: Spec = Spec { max_operands: 0, ..spec(&[], &["-D", "-W", "-A"]) };
const RUSTFMT_CHECK: Spec = Spec { max_operands: 0, ..spec(&["--check"], &[]) };
const CARGO: &[(&str, Spec)] = &[
    ("build", Spec { max_operands: 0, ..spec(CARGO_COMMON, CARGO_VALUED) }),
    ("check", Spec { max_operands: 0, ..spec(CARGO_COMMON, CARGO_VALUED) }),
    ("test", Spec { operands: Operands::Text, after_dashdash: Some(&CARGO_TEST_BINARY), ..spec(CARGO_TEST_FLAGS, CARGO_VALUED) }),
    ("clippy", Spec { max_operands: 0, after_dashdash: Some(&CLIPPY_LINTS), ..spec(CARGO_COMMON, CARGO_VALUED) }),
    ("doc", Spec { max_operands: 0, ..spec(CARGO_DOC_FLAGS, CARGO_VALUED) }),
    ("fmt", Spec { max_operands: 0, after_dashdash: Some(&RUSTFMT_CHECK), ..spec(&["--check", "--all"], &["-p", "--package"]) }),
    ("tree", Spec { max_operands: 0, ..spec(&["--locked", "--offline"], &["-p", "--package", "-i", "--invert", "--depth"]) }),
    ("metadata", Spec { max_operands: 0, ..spec(&["--locked", "--offline", "--no-deps"], &["--format-version"]) }),
];

/// Local, recordable git steps. Pushing, tags, resets, cleaning, deleting branches,
/// rewriting history, configuration and global options are not here, so they go to the user.
const GIT: &[(&str, Spec)] = &[
    ("status", spec(&["-s", "--short", "-b", "--branch", "--porcelain", "--long"], &[])),
    ("diff", spec(&["--stat", "--cached", "--staged", "--name-only", "--name-status", "--shortstat", "--numstat", "--no-color", "--check", "-w", "--no-ext-diff", "--no-textconv"], &[])),
    (
        "log",
        Spec {
            numeric_count: true,
            attached: &["--format", "--pretty"],
            ..spec(
                &["--oneline", "--stat", "-p", "--patch", "--graph", "--decorate", "--all", "--no-merges", "--reverse", "--name-only", "--name-status", "--no-color", "--no-ext-diff", "--no-textconv"],
                &["-n", "--max-count", "--since", "--until", "--author", "--grep"],
            )
        },
    ),
    ("show", Spec { attached: &["--format", "--pretty"], ..spec(&["--stat", "--name-only", "--name-status", "--oneline", "-s", "--no-patch", "--no-color", "--no-ext-diff", "--no-textconv"], &[]) }),
    ("rev-parse", spec(&["--show-toplevel", "--abbrev-ref", "--short", "--verify", "--is-inside-work-tree"], &[])),
    ("ls-files", spec(&["-m", "-o", "-c", "-d", "--modified", "--others", "--cached", "--deleted", "--exclude-standard"], &[])),
    ("blame", spec(&["-w", "-s", "-e"], &["-L"])),
    ("grep", Spec { operands: Operands::PatternThenPaths, ..spec(&["-n", "-i", "-w", "-l", "-c", "-I", "-h", "-F", "-E", "--cached", "--line-number", "--ignore-case"], &["-e"]) }),
    ("shortlog", spec(&["-s", "-n", "-e", "--summary", "--numbered"], &[])),
    ("describe", spec(&["--tags", "--always", "--long", "--dirty"], &[])),
    // Named files only: `-A`, `-u`, `.` and folders could stage what nobody looked at.
    ("add", spec(&["-v", "--verbose"], &[])),
    // No `-a`: it commits every changed file, reviewed or not.
    // `git commit -m x .` commits everything: no operands. `git branch` only lists.
    ("commit", Spec { max_operands: 0, ..spec(&["-q", "--quiet", "-v", "--verbose", "-s", "--signoff"], &["-m", "--message"]) }),
    ("branch", Spec { max_operands: 0, ..spec(&["-a", "--all", "-v", "--verbose", "-r", "--remotes", "--show-current"], &[]) }),
    // Only a new branch where it is: switching to another one overwrites ignored files.
    ("switch", Spec { max_operands: 0, ..spec(&["-q", "--quiet"], &["-c", "--create"]) }),
    // No `stash show`: it prints whole changes, for a bare `--` too.
    ("stash list", NO_OPTIONS),
];

#[derive(Clone, Copy, PartialEq, Eq)]
enum Family<'a> {
    Plain(&'a str),
    Git(&'a str),
    Cargo,
}

/// Program words → the spec that judges the rest, how many words named it, and its family.
fn spec_for(words: &[String]) -> Result<(&'static Spec, usize, Family<'_>), String> {
    let program = words[0].as_str();
    let pick = |table: &'static [(&'static str, Spec)], what: &str| -> Result<(&'static Spec, usize), String> {
        let two = words.get(1..3).map(|w| w.join(" "));
        if let Some((_, s)) = two.and_then(|two| table.iter().find(|(name, _)| *name == two)) {
            return Ok((s, 3));
        }
        match words.get(1).and_then(|sub| table.iter().find(|(name, _)| name == sub)) {
            Some((_, s)) => Ok((s, 2)),
            None => Err(format!("This {what} command needs your say.")),
        }
    };
    match program {
        "git" => pick(GIT, "git").map(|(s, n)| (s, n, Family::Git(words[1].as_str()))),
        "cargo" => pick(CARGO, "cargo").map(|(s, n)| (s, n, Family::Cargo)),
        _ => match PROGRAMS.iter().find(|(name, _)| *name == program) {
            Some((_, s)) => Ok((s, 1, Family::Plain(program))),
            None => Err(format!("Typo does not know what `{}` does.", super::short(program, 40))),
        },
    }
}

/// The operands and options of one simple command, after every option was found in its table.
#[derive(Default)]
struct Parsed<'a> {
    operands: Vec<&'a str>,
    options: Vec<(String, Option<&'a str>)>,
}

impl Parsed<'_> {
    fn has(&self, names: &[&str]) -> bool {
        self.options.iter().any(|(name, _)| names.contains(&name.as_str()))
    }
}

/// A separate value that looks like an option: the program may read it as one. `-1` and
/// `-10k` (`find -mtime`, `-size`) are values.
fn option_like(value: &str) -> bool {
    matches!(value.as_bytes(), [b'-', next, ..] if !next.is_ascii_digit())
}

fn parse<'a>(mut spec: &'static Spec, words: &'a [String]) -> Result<(Parsed<'a>, &'static Spec), String> {
    let unknown = |word: &str| Err(format!("`{}` is not an option Typo checks.", super::short(word, 40)));
    let mut parsed = Parsed::default();
    let mut only_operands = false;
    let mut i = 0;
    while i < words.len() {
        let word = words[i].as_str();
        i += 1;
        if only_operands || !word.starts_with('-') || word == "-" {
            parsed.operands.push(word);
            if parsed.operands.len() > spec.max_operands {
                return Err("The command has more operands than Typo checks.".into());
            }
            continue;
        }
        if word == "--" {
            match spec.after_dashdash {
                Some(next) => spec = next,
                None => only_operands = true,
            }
            continue;
        }
        if spec.numeric_count && word.len() > 1 && word[1..].bytes().all(|b| b.is_ascii_digit()) {
            continue;
        }
        if word.starts_with("--") || spec.single_dash_long {
            let (name, attached) = match word.split_once('=') {
                Some((name, value)) => (name, Some(value)),
                None => (word, None),
            };
            if attached.is_none() && spec.flags.contains(&name) {
                parsed.options.push((name.to_owned(), None));
                continue;
            }
            if !(spec.valued.contains(&name) || attached.is_some() && spec.attached.contains(&name)) {
                return unknown(word);
            }
            let value = match attached {
                Some(value) => value,
                None => {
                    let Some(value) = words.get(i).filter(|value| !option_like(value)) else { return unknown(word) };
                    i += 1;
                    value.as_str()
                }
            };
            parsed.options.push((name.to_owned(), Some(value)));
            continue;
        }
        // Joined short options: every letter allowed, only the last may take a value, and
        // a value glued to it may only be digits (`-n5`).
        let letters = &word[1..];
        for (k, letter) in letters.char_indices() {
            let option = format!("-{letter}");
            let rest = &letters[k + letter.len_utf8()..];
            if spec.flags.contains(&option.as_str()) {
                parsed.options.push((option, None));
                continue;
            }
            if spec.valued.contains(&option.as_str()) {
                if !rest.is_empty() && rest.bytes().all(|b| b.is_ascii_digit()) {
                    parsed.options.push((option, Some(rest)));
                    break;
                }
                if rest.is_empty()
                    && let Some(value) = words.get(i).filter(|value| !option_like(value))
                {
                    i += 1;
                    parsed.options.push((option, Some(value.as_str())));
                    break;
                }
            }
            return unknown(word);
        }
    }
    Ok((parsed, spec))
}

/// Why a command must go to the user, or `None` when the coordinator may judge it.
pub(crate) fn command_problem(command: &str, root: &Path) -> Option<String> {
    let unclear = |why: &str| Some(format!("The command is not simple enough to check ({why})."));
    let steps = match lex(command).and_then(chain) {
        Ok(steps) => steps,
        Err(why) => return unclear(why),
    };
    // A leading `cd` to the agent's own folder may open the chain; any other is refused,
    // since later paths would be judged against the wrong folder.
    let mut rest = &steps[..];
    if let [first] = &rest[0][..]
        && first[0].text == "cd"
        && !first[0].quoted
    {
        let home = first.len() == 2 && std::fs::canonicalize(root.join(&first[1].text)).is_ok_and(|to| to == root);
        if !home {
            return Some("Changing to another folder needs your say.".into());
        }
        rest = &rest[1..];
    }
    let words = |cmd: &[Word]| cmd.iter().map(|w| w.text.clone()).collect::<Vec<_>>();
    // A step that changes files must be the only one: every step is judged against the
    // disk before any of them runs.
    let changes = |cmd: &Vec<Word>| {
        matches!(cmd[0].text.as_str(), "cp" | "mv" | "mkdir" | "touch")
            || (cmd[0].text == "git" && cmd.get(1).is_some_and(|w| w.text == "switch"))
    };
    let alone = rest.len() == 1 && rest[0].len() == 1;
    if rest.iter().flatten().any(changes) && !alone {
        return Some("A command that changes files must be the only one in the call.".into());
    }
    for step in rest {
        if let Some(why) = lead_problem(&step[0], &words(&step[0]), root) {
            return Some(why);
        }
        for sink in &step[1..] {
            if let Some(why) = sink_problem(sink, &words(sink)) {
                return Some(why);
            }
        }
    }
    None
}

/// The program word itself: unquoted, no path, no variable, no toolchain.
fn program_problem(word: &Word) -> Option<String> {
    (word.quoted || word.text.contains(['/', '=']) || word.text.starts_with('+'))
        .then(|| "The command runs a program by path, quoted, or sets variables.".into())
}

/// A program after `|`: it only reads what comes in.
fn sink_problem(cmd: &[Word], words: &[String]) -> Option<String> {
    if let Some(why) = program_problem(&cmd[0]) {
        return Some(why);
    }
    if !PIPE_SINKS.contains(&words[0].as_str()) {
        return Some(format!("Typo does not check `{}` after a pipe.", super::short(&words[0], 40)));
    }
    let (spec, used, _) = spec_for(words).ok()?;
    let (parsed, _) = match parse(spec, &words[used..]) {
        Ok(found) => found,
        Err(why) => return Some(why),
    };
    let pattern = usize::from(words[0] == "grep" && !parsed.has(&["-e"]));
    (parsed.operands.len() > pattern).then(|| "A command after a pipe must not name files.".into())
}

/// The first program of a pipeline.
fn lead_problem(cmd: &[Word], words: &[String], root: &Path) -> Option<String> {
    if let Some(why) = program_problem(&cmd[0]) {
        return Some(why);
    }
    match words[0].as_str() {
        "cd" => return Some("Changing to another folder needs your say.".into()),
        "cp" | "mv" => return copy_problem(&words[0], &words[1..], root),
        _ => {}
    }
    let (spec, used, family) = match spec_for(words) {
        Ok(found) => found,
        Err(why) => return Some(why),
    };
    let (parsed, last) = match parse(spec, &words[used..]) {
        Ok(found) => found,
        Err(why) => return Some(why),
    };
    for (name, value) in &parsed.options {
        if spec.path_values.contains(&name.as_str())
            && let Some(why) = value.and_then(|v| path_problem(v, root))
        {
            return Some(why);
        }
    }
    let kind = if std::ptr::eq(last, spec) { spec.operands } else { last.operands };
    let mut operands = &parsed.operands[..];
    if kind == Operands::PatternThenPaths && !parsed.has(&["-e", "--regexp", "--files"]) && !operands.is_empty() {
        operands = &operands[1..];
    }
    match family {
        Family::Git(sub) => git_problem(sub, &parsed, operands, root),
        Family::Cargo => repo::cargo_problem(root),
        Family::Plain(program) => {
            if kind == Operands::Text {
                return None;
            }
            for operand in operands {
                if let Some(why) = path_problem(operand, root) {
                    return Some(why);
                }
                let path = root.join(operand);
                // `mkdir -p` creates every part of the path, not only the last.
                if matches!(program, "mkdir" | "touch")
                    && let Some(why) = Path::new(operand)
                        .ancestors()
                        .filter(|part| !part.as_os_str().is_empty())
                        .find_map(|part| written_name_problem(&root.join(part)))
                {
                    return Some(why);
                }
                // `diff` of two folders compares every file in them, hidden ones too.
                if program == "diff" && !std::fs::symlink_metadata(&path).is_ok_and(|m| m.is_file()) {
                    return Some("`diff` compares only two files here.".into());
                }
            }
            None
        }
    }
}

/// Git: a real repository, no bare-looking folder, no hook for commits and switches, and
/// every operand (also the path after `rev:`) inside the folder.
fn git_problem(sub: &str, parsed: &Parsed, operands: &[&str], root: &Path) -> Option<String> {
    let repo = match repo::find(root) {
        Ok(repo) => repo,
        Err(why) => return Some(why),
    };
    // Commits and switches run many hooks; every git command may refresh the index or
    // move a ref, which runs `post-index-change` and `reference-transaction`.
    let only = if matches!(sub, "commit" | "switch") { None } else { Some(repo::EVERY_COMMAND_HOOKS) };
    if let Some(why) = repo::hooks_problem(&repo, root, only) {
        return Some(why);
    }
    if sub == "switch" && !parsed.has(&["-c", "--create"]) {
        return Some("Only `git switch -c <new branch>` is checked: switching overwrites ignored files.".into());
    }
    if sub == "grep" && operands.is_empty() {
        return Some("`git grep` needs the files to search, so hidden files are not read.".into());
    }
    if sub == "grep"
        && let Some(why) = tracked_hidden_problem(operands, root)
    {
        return Some(why);
    }
    if let Some(why) = printed_hidden_problem(sub, parsed, operands, root) {
        return Some(why);
    }
    if sub == "add" && operands.is_empty() {
        return Some("`git add` needs the files it stages.".into());
    }
    for operand in operands {
        // `:/`, `:!x` and other pathspec magic reach past the folder or the rules.
        if operand.starts_with(':') {
            return Some("Git pathspec magic needs your say.".into());
        }
        let path = operand.split_once(':').map_or(*operand, |(_, path)| path);
        if path.is_empty() {
            continue;
        }
        if let Some(why) = path_problem(path, root) {
            return Some(why);
        }
        if sub == "add" && !std::fs::symlink_metadata(root.join(path)).is_ok_and(|m| m.is_file()) {
            return Some("`git add` takes named files here, not folders.".into());
        }
    }
    None
}

/// `git grep` reads every tracked file under its operands, `.env` and `.github/` too, which
/// `cat .env` would send to the user. Ask git which files the operands cover; an operand that
/// is not a file or folder here (a revision such as `HEAD`) covers all of them.
fn tracked_hidden_problem(operands: &[&str], root: &Path) -> Option<String> {
    let hidden = "`git grep` would read hidden files, where settings, hooks and secrets live.".to_owned();
    if operands.iter().any(|o| std::fs::symlink_metadata(root.join(o)).is_err()) {
        return Some(hidden);
    }
    let listed = repo::git_command()
        .args(["--literal-pathspecs", "ls-files", "-z", "--cached", "--"])
        .args(operands)
        .current_dir(root)
        .output()
        .ok()
        .filter(|out| out.status.success());
    let Some(listed) = listed else { return Some(hidden) };
    listed
        .stdout
        .split(|b| *b == 0)
        .any(|file| Path::new(&*String::from_utf8_lossy(file)).components().any(dotted))
        .then_some(hidden)
}

/// `git diff`, `show` and `log -p` print what is in the files of a change, a tracked `.env`
/// too. Only names and counts of commits are always fine.
fn printed_hidden_problem(sub: &str, parsed: &Parsed, operands: &[&str], root: &Path) -> Option<String> {
    if !(matches!(sub, "diff" | "show") || sub == "log" && parsed.has(&["-p", "--patch"])) {
        return None;
    }
    let hidden = Some(format!("`git {sub}` could print hidden files, where settings, hooks and secrets live."));
    let git = |args: &[&str]| repo::git_command().args(args).current_dir(root).output().ok().filter(|out| out.status.success()).map(|out| out.stdout);
    // An object id can be a file's or a folder's: only commits, ranges of them, paths that are
    // here, and `HEAD:src/lib.rs`, a file judged by its name.
    let commit = |rev: &str| rev.is_empty() || git(&["rev-parse", "--verify", "--quiet", "--end-of-options", &format!("{rev}^{{commit}}")]).is_some();
    let (mut revs, mut paths, mut files) = (Vec::new(), Vec::new(), 0);
    for operand in operands {
        if operand.contains(':') {
            if git(&["cat-file", "-t", operand]).is_none_or(|kind| kind != b"blob\n") {
                return hidden;
            }
            files += 1;
            continue;
        }
        match std::fs::symlink_metadata(root.join(operand)) {
            Ok(meta) => {
                files += usize::from(!meta.is_dir());
                paths.push(*operand);
            }
            Err(_) if operand.replace("...", "..").split("..").all(commit) => revs.push(*operand),
            // A deleted file: a plain name that is no object.
            Err(_) if !operand.contains("..") && !operand.contains(['^', '~', '@', '*', '?', '[']) && git(&["rev-parse", "--verify", "--quiet", "--end-of-options", operand]).is_none() => {
                paths.push(*operand);
            }
            Err(_) => return hidden,
        }
    }
    if sub == "log" {
        // Listing every commit's files could take minutes: named files only.
        return if files > 0 && files == paths.len() { None } else { hidden };
    }
    // `--check` prints the lines it faults, also beside an option that asks only for names.
    let names_only = parsed.has(&["--stat", "--name-only", "--name-status", "--shortstat", "--numstat", "-s", "--no-patch"]) && !parsed.has(&["--check"]);
    if revs.is_empty() && paths.is_empty() && files > 0 || names_only {
        return None;
    }
    let mut args = vec!["--literal-pathspecs", sub, "--name-only", "-z", "--no-renames", "--no-ext-diff", "--no-textconv"];
    if sub == "show" {
        args.push("--format=");
    } else if parsed.has(&["--cached", "--staged"]) {
        args.push("--cached");
    }
    args.extend(revs);
    args.push("--");
    args.extend(paths);
    let Some(names) = git(&args) else { return hidden };
    names.split(|b| *b == 0).any(|file| Path::new(&*String::from_utf8_lossy(file)).components().any(dotted)).then_some(hidden).flatten()
}

/// `cp` and `mv`: no options, two plain operands, a source that is not a link (and for
/// `mv` not a folder), and a target that does not exist yet, so nothing is overwritten
/// and no link is followed.
fn copy_problem(program: &str, args: &[String], root: &Path) -> Option<String> {
    let [from, to] = args else {
        return Some(format!("`{program}` with options or more than two names needs your say."));
    };
    if from.starts_with('-') || to.starts_with('-') {
        return Some(format!("`{program}` with options needs your say."));
    }
    if let Some(why) = path_problem(from, root).or_else(|| path_problem(to, root)) {
        return Some(why);
    }
    let source = root.join(from);
    let Ok(kind) = std::fs::symlink_metadata(&source) else {
        return Some("The file to copy or move does not exist.".into());
    };
    if kind.file_type().is_symlink() {
        return Some("Copying or moving a link needs your say.".into());
    }
    if program == "mv" && kind.is_dir() {
        return Some("Moving a folder needs your say.".into());
    }
    // Moving a protected file away changes it as much as writing over it.
    if program == "mv"
        && let Some(why) = written_name_problem(&source).or_else(|| linked_protected(&source, root))
    {
        return Some(why);
    }
    let target = root.join(to);
    let landing = match std::fs::symlink_metadata(&target) {
        Err(_) => target,
        Ok(meta) if meta.is_dir() => match source.file_name() {
            Some(name) => target.join(name),
            None => return Some("It would overwrite something.".into()),
        },
        Ok(_) => return Some("It would overwrite something.".into()),
    };
    if std::fs::symlink_metadata(&landing).is_ok() {
        return Some("It would overwrite something.".into());
    }
    let inside = landing.strip_prefix(root).ok().and_then(|p| p.to_str()).map(str::to_owned);
    match inside {
        None => Some("It reaches outside the agent's folder.".into()),
        Some(p) => path_problem(&p, root).or_else(|| written_name_problem(&landing)),
    }
}

#[cfg(test)]
pub(crate) fn words_of(command: &str) -> Result<Vec<Vec<Vec<Word>>>, &'static str> {
    lex(command).and_then(chain)
}
