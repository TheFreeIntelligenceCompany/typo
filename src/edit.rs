//! Match all edits against one snapshot and replace only the text they name.
use crate::{Error, provider::Cancellation};
use json::{JsonValue as Value, object};
use similar::{ChangeTag, DiffTag, group_diff_ops};

pub(crate) mod diff;
use std::{
    fmt::Write as _,
    fs::OpenOptions,
    io::{Read, Seek},
    ops::Range,
};
use unicode_normalization::UnicodeNormalization;

fn lf(s: &str) -> String {
    s.replace("\r\n", "\n").replace('\r', "\n")
}

/// Whitespace that fuzzy matching ignores at the end of a line.
fn ignored_at_line_end(c: char) -> bool {
    (c.is_whitespace() && c != '\u{85}') || c == '\u{feff}'
}

fn fuzzy(s: &str) -> String {
    let normalized = if s.is_ascii() {
        std::borrow::Cow::Borrowed(s)
    } else {
        std::borrow::Cow::Owned(s.nfkc().collect::<String>())
    };
    let mut out = String::with_capacity(normalized.len());
    for (i, line) in normalized.split('\n').enumerate() {
        if i > 0 {
            out.push('\n');
        }
        out.extend(
            line.trim_end_matches(ignored_at_line_end).chars().map(plain),
        );
    }
    out
}

/// What fuzzy matching reads an NFKC character as.
fn plain(c: char) -> char {
    match c {
        '\u{2018}'..='\u{201b}' => '\'',
        '\u{201c}'..='\u{201f}' => '"',
        '\u{2010}'..='\u{2015}' | '\u{2212}' => '-',
        c => c,
    }
}

/// The length of the first character of `s`, with what NFKC would join to it.
fn first_segment(s: &str) -> usize {
    s.char_indices()
        .skip(1)
        .find(|&(at, c)| {
            !unicode_normalization::char::is_combining_mark(c)
                && s[..at + c.len_utf8()].nfkc().eq(s[..at].nfkc().chain(std::iter::once(c).nfkc()))
        })
        .map_or(s.len(), |(at, _)| at)
}

/// The byte of `original` that byte `at` of `fuzzy(original)` stands for. At a line end,
/// `after_blanks` picks the side of the whitespace normalizing dropped. None inside a character
/// that normalizes to several (a ligature, `\u{bd}`), which cannot be split.
fn original_offset(original: &str, at: usize, after_blanks: bool) -> Option<usize> {
    let (mut start, mut seen) = (0, 0);
    for line in original.split('\n') {
        let length = fuzzy(line).len();
        if at <= seen + length {
            let want = at - seen;
            if want == length && after_blanks {
                return Some(start + line.len());
            }
            let (mut offset, mut passed) = (0, 0);
            while passed < want && offset < line.len() {
                let next = offset + first_segment(&line[offset..]);
                passed += line[offset..next].nfkc().map(|c| plain(c).len_utf8()).sum::<usize>();
                offset = next;
            }
            return (passed == want).then_some(start + offset);
        }
        start += line.len() + 1;
        seen += length + 1;
    }
    None
}

/// Whether byte `at` of `text` lies between a letter and a combining mark that belongs to it.
fn splits_character(text: &str, at: usize) -> bool {
    text[at..].chars().next().is_some_and(unicode_normalization::char::is_combining_mark)
        && text[..at].chars().next_back().is_some_and(|c| c != '\n')
}

fn whole_characters(text: &str, at: usize, length: usize) -> bool {
    !splits_character(text, at) && !splits_character(text, at + length)
}

/// Every place `old` occurs in `base` as written, overlapping ones included.
fn exact_matches<'a>(base: &'a str, old: &'a str) -> impl Iterator<Item = usize> + 'a {
    let step = old.chars().next().map_or(1, char::len_utf8);
    let mut from = 0;
    std::iter::from_fn(move || {
        let at = from + base.get(from..)?.find(old)?;
        from = at + step;
        Some(at)
    })
    .filter(move |&at| whole_characters(base, at, old.len()))
}

/// Where the normalized `old` text occurs in `base`, overlapping places included, with the length
/// matched there. If normalizing dropped whitespace from the end of `old`, only occurrences that end
/// a line count: `foo ` must not match `foobar`. Whitespace after the last line break of `old` is
/// indentation: the next line must start with it, unless that line is blank or missing.
fn fuzzy_matches<'a>(base: &'a str, old: &str) -> impl Iterator<Item = (usize, usize)> + 'a {
    let needle = fuzzy(old);
    let last_line = old.rsplit('\n').next().unwrap_or(old);
    let whole_line = !needle.is_empty() && !needle.ends_with('\n') && last_line.nfkc().last().is_some_and(ignored_at_line_end);
    let indent: String = if needle.ends_with('\n') && last_line.chars().all(ignored_at_line_end) {
        last_line.nfkc().map(plain).collect()
    } else {
        String::new()
    };
    let length = needle.len();
    let mut from = 0;
    std::iter::from_fn(move || {
        // Whitespace alone normalizes to nothing, which is everywhere.
        while !needle.is_empty() && from <= base.len() {
            let at = from + base[from..].find(&needle)?;
            let end = at + length;
            from = at + base[at..].chars().next().map_or(1, char::len_utf8);
            let ends_line = !whole_line || base[end..].is_empty() || base[end..].starts_with('\n');
            let rest = &base[end..];
            let length = if indent.is_empty() || rest.is_empty() || rest.starts_with('\n') {
                Some(length)
            } else {
                rest.starts_with(&indent).then_some(length + indent.len())
            };
            if let Some(length) = length
                && ends_line
                && whole_characters(base, at, length)
            {
                return Some((at, length));
            }
        }
        None
    })
}

/// The line ending of each terminated line of `s`, in the order `lf` turns them into `\n`.
fn line_endings(mut s: &str) -> Vec<&str> {
    let mut endings = Vec::new();
    while let Some(at) = s.find(['\r', '\n']) {
        let length = if s[at..].starts_with("\r\n") { 2 } else { 1 };
        endings.push(&s[at..at + length]);
        s = &s[at + length..];
    }
    endings
}

/// Turn the edited LF text back into the file's line endings. Unchanged lines keep the ending
/// each had in `original`; new and changed lines get the detected one.
fn restore_line_endings<'a>(original: &str, old: &str, new: &'a str) -> std::borrow::Cow<'a, str> {
    let endings = line_endings(original);
    let detected = match original.split_once('\n') {
        Some((first, _)) if first.ends_with('\r') => "\r\n",
        Some(_) => "\n",
        None => endings.first().copied().unwrap_or("\n"),
    };
    if endings.iter().all(|ending| *ending == detected) {
        return if detected == "\n" {
            new.into()
        } else {
            new.replace('\n', detected).into()
        };
    }
    let old_lines: Vec<_> = old.split_inclusive('\n').collect();
    let new_lines: Vec<_> = new.split_inclusive('\n').collect();
    let mut result = String::with_capacity(original.len());
    for operation in diff::line_operations(&old_lines, &new_lines) {
        let kept = (operation.tag() == DiffTag::Equal).then(|| operation.old_range().start);
        for (offset, index) in operation.new_range().enumerate() {
            let Some(line) = new_lines[index].strip_suffix('\n') else {
                result.push_str(new_lines[index]);
                continue;
            };
            let mut ending = kept.map_or(detected, |start| endings[start + offset]);
            // An empty line ending in LF right after a lone CR would merge into one CRLF.
            if line.is_empty() && ending == "\n" && result.ends_with('\r') {
                ending = "\r";
            }
            result.push_str(line);
            result.push_str(ending);
        }
    }
    result.into()
}

struct Edit {
    old: String,
    new: String,
}
fn pair(v: &Value) -> Option<Edit> {
    Some(Edit {
        old: lf(v["oldText"].as_str()?),
        new: lf(v["newText"].as_str()?),
    })
}
fn arguments(args: &Value) -> Result<Vec<Edit>, Error> {
    let edits = args["edits"]
        .members()
        .map(|v| pair(v).ok_or("Each edit must supply oldText and newText strings"))
        .collect::<Result<Vec<_>, _>>()?;
    if edits.is_empty() {
        return Err(
            "Edit tool input is invalid. edits must contain at least one replacement.".into(),
        );
    }
    Ok(edits)
}

struct Match<'a> {
    span: Range<usize>,
    index: usize,
    new: &'a str,
}

fn apply(original: &str, edits: &[Edit], path: &str) -> Result<String, Error> {
    let single = edits.len() == 1;
    if let Some(index) = edits.iter().position(|edit| edit.old.is_empty()) {
        let label = if single {
            "oldText".into()
        } else {
            format!("edits[{index}].oldText")
        };
        return Err(format!("{label} must not be empty in {path}.").into());
    }
    let normalized = fuzzy(original);
    // Matches in the file as written decide; the normalized text is only the fallback.
    let written: Vec<Vec<usize>> = edits.iter().map(|e| exact_matches(original, &e.old).collect()).collect();
    let fuzzy_needed = edits.iter().zip(&written).any(|(e, found)| {
        found.is_empty() && fuzzy_matches(&normalized, &e.old).next().is_some()
    });
    let mut matches = Vec::new();
    for (i, e) in edits.iter().enumerate() {
        let needle = fuzzy(&e.old);
        let found = &written[i];
        let missing = || -> Error {
            if single{format!("Could not find the exact text in {path}. The old text must match exactly including all whitespace and newlines.")} else {format!("Could not find edits[{i}] in {path}. The oldText must match exactly including all whitespace and newlines.")}.into()
        };
        // Whitespace alone is matched only as written.
        if needle.is_empty() && found.is_empty() {
            return Err(missing());
        }
        // Where the edit applies in the normalized text, when it is not there as written.
        let near = if found.is_empty() && fuzzy_needed {
            exact_matches(&normalized, &e.old).next().map(|a| (a, e.old.len()))
                .or_else(|| fuzzy_matches(&normalized, &e.old).next())
        } else {
            None
        };
        let count = if found.len() > 1 {
            found.len()
        } else if found.len() == 1 && (!fuzzy_needed || needle.is_empty()) {
            1
        } else {
            let normalized_count = fuzzy_matches(&normalized, &e.old).count();
            if fuzzy_needed { normalized_count.max(exact_matches(&normalized, &e.old).count()) } else { normalized_count }
        };
        // Several places as written is ambiguous even where the normalized text has none.
        if count > 1 {
            return Err(if single{format!("Found {count} occurrences of the text in {path}. The text must be unique. Please provide more context to make it unique.")}else{format!("Found {count} occurrences of edits[{i}] in {path}. Each oldText must be unique. Please provide more context to make it unique.")}.into());
        }
        let span = match found[..] {
            [at] => Some(at..at + e.old.len()),
            _ => near.and_then(|(at, length)| {
                // Whitespace at a line end goes with the match only when `oldText` names it.
                let start = original_offset(original, at, e.old.starts_with('\n'))?;
                let named = !e.old.ends_with('\n') && e.old.nfkc().last().is_some_and(ignored_at_line_end);
                Some(start..original_offset(original, at + length, named)?)
            }),
        }
        .ok_or_else(missing)?;
        matches.push(Match {
            span,
            index: i,
            new: &e.new,
        });
    }
    matches.sort_by_key(|m| m.span.start);
    for window in matches.windows(2) {
        let (a, b) = (&window[0], &window[1]);
        if a.span.end > b.span.start {
            return Err(format!("edits[{}] and edits[{}] overlap in {path}. Merge them into one edit or target disjoint regions.",a.index,b.index).into());
        }
    }
    let mut result = String::with_capacity(original.len());
    let mut cursor = 0;
    for edit in matches {
        result.push_str(&original[cursor..edit.span.start]);
        result.push_str(edit.new);
        cursor = edit.span.end;
    }
    result.push_str(&original[cursor..]);
    if result == original {
        return Err(if single{format!("No changes made to {path}. The replacement produced identical content. This might indicate an issue with special characters or the text not existing as expected.")}else{format!("No changes made to {path}. The replacements produced identical content.")}.into());
    }
    Ok(result)
}

fn details(path: &str, old: &str, new: &str) -> Value {
    let old_lines: Vec<_> = old.split_inclusive('\n').collect();
    let new_lines: Vec<_> = new.split_inclusive('\n').collect();
    let operations = diff::line_operations(&old_lines, &new_lines);
    let width = old
        .split('\n')
        .count()
        .max(new.split('\n').count())
        .to_string()
        .len();
    let marker = format!(" {:width$} ...", "");
    let mut display = Vec::new();
    let mut patch = format!("--- {path}\n+++ {path}\n");
    let mut first = None;
    let mut previous_end = 0;
    for group in group_diff_ops(operations, 4) {
        let first_op = group.first().unwrap();
        let last_op = group.last().unwrap();
        let old_start = first_op.old_range().start;
        let new_start = first_op.new_range().start;
        let old_end = last_op.old_range().end;
        let new_end = last_op.new_range().end;
        let old_count = old_end - old_start;
        let new_count = new_end - new_start;
        writeln!(
            patch,
            "@@ -{},{} +{},{} @@",
            old_start + usize::from(old_count > 0),
            old_count,
            new_start + usize::from(new_count > 0),
            new_count
        )
        .unwrap();
        if old_start > previous_end {
            display.push(marker.clone());
        }
        let mut next_new = new_start + 1;
        for op in group {
            for change in op.iter_changes(&old_lines, &new_lines) {
                let (sign, line) = match change.tag() {
                    ChangeTag::Equal => (' ', change.old_index().unwrap() + 1),
                    ChangeTag::Delete => ('-', change.old_index().unwrap() + 1),
                    ChangeTag::Insert => ('+', change.new_index().unwrap() + 1),
                };
                if sign != ' ' {
                    first.get_or_insert(next_new);
                }
                if sign != '-' {
                    next_new += 1;
                }
                let value = change.value();
                display.push(format!(
                    "{sign}{line:width$} {}",
                    value.strip_suffix('\n').unwrap_or(value)
                ));
                patch.push(sign);
                patch.push_str(value);
                if !value.ends_with('\n') {
                    patch.push_str("\n\\ No newline at end of file\n");
                }
            }
        }
        previous_end = old_end;
    }
    if previous_end < old_lines.len() {
        display.push(marker);
    }
    object! {diff:display.join("\n"),patch:patch,firstChangedLine:first}
}

/// A replaced file as the approval shows it: `- ` removed, `+ ` added and a few
/// unchanged lines around them. None when no line differs.
pub(crate) fn removed_and_added(old: &str, new: &str) -> Option<String> {
    let old: Vec<_> = old.lines().collect();
    let new: Vec<_> = new.lines().collect();
    let groups = group_diff_ops(diff::line_operations(&old, &new), 3);
    if groups.iter().flatten().all(|op| op.tag() == DiffTag::Equal) {
        return None;
    }
    let mut shown = Vec::new();
    let mut end = 0;
    for group in &groups {
        if group[0].old_range().start > end {
            shown.push("  ...".to_owned());
        }
        for op in group {
            for change in op.iter_changes(&old, &new) {
                let sign = match change.tag() {
                    ChangeTag::Equal => ' ',
                    ChangeTag::Delete => '-',
                    ChangeTag::Insert => '+',
                };
                shown.push(format!("{sign} {}", change.value()));
            }
        }
        end = group[group.len() - 1].old_range().end;
    }
    if end < old.len() {
        shown.push("  ...".to_owned());
    }
    Some(shown.join("\n"))
}

/// The largest file read into memory to be edited; diffing takes several times its size.
pub(crate) const MAX_BYTES: u64 = 100 * 1024 * 1024;

pub fn execute(
    cwd: &std::path::Path,
    args: &Value,
    cancel: &Cancellation,
    reservation: Option<&crate::file_mutation::Reservation>,
) -> Result<Value, Error> {
    let path = args["path"].as_str().ok_or("Expected string field path")?;
    let edits = arguments(args)?;
    let target = crate::tools::resolve_path(cwd, path)?;
    let local;
    let reservation = match reservation {
        Some(reservation) => reservation,
        None => {
            local = crate::file_mutation::reserve(&target)?;
            &local
        }
    };
    reservation.wait();
    if cancel.aborted() {
        return Err("Operation aborted".into());
    }
    crate::tools::check_file_access(&target, true)
        .map_err(|error| crate::tools::edit_access_error(error, path))?;
    if target.is_dir() {
        return Err(crate::tools::fs_error(
            std::io::ErrorKind::IsADirectory.into(),
            "read",
            None,
        ));
    }
    let mut file = crate::file_mutation::open_readable(
        OpenOptions::new().write(true).read(true),
        &target,
    )
    .map_err(|error| crate::tools::fs_error(error, "open", Some(&target)))?
    .ok_or_else(|| {
        format!("Could not edit file: {path}. It is not a regular file (a pipe or device).")
    })?;
    // The permission check approved a path; it may have been swapped for a link to a credential
    // file since. Check what was actually opened.
    if crate::permissions::is_credential_handle(&file, crate::resources::agent_dir().ok().as_deref()) {
        return Err("Blocked by hard safety floor: direct access to a credential file".into());
    }
    if file.metadata()?.len() > MAX_BYTES {
        return Err(format!("Could not edit file: {path}. It is larger than 100 MiB. Use bash (sed or a short script) to change it.").into());
    }
    crate::file_mutation::lock(&file, path, cancel)?;
    if cancel.aborted() {
        return Err("Operation aborted".into());
    }
    let mut raw = Vec::new();
    file.read_to_end(&mut raw)
        .map_err(|error| crate::tools::fs_error(error, "read", None))?;
    if cancel.aborted() {
        return Err("Operation aborted".into());
    }
    // Writing back a lossy decoding would replace every unrecognised byte in the file.
    let text = std::str::from_utf8(&raw).map_err(|_| {
        format!("Could not edit file: {path}. The file is not valid UTF-8 text.")
    })?;
    let (bom, text) = text
        .strip_prefix('\u{feff}')
        .map_or(("", text), |t| ("\u{feff}", t));
    let old = lf(text);
    let new = apply(&old, &edits, path)?;
    let content = restore_line_endings(text, &old, &new);
    if cancel.aborted() {
        return Err("Operation aborted".into());
    }
    file.rewind()?;
    crate::file_mutation::write_contents(&mut file, bom.as_bytes(), content.as_bytes(), true)?;
    if cancel.aborted() {
        return Err("Operation aborted".into());
    }
    let details = details(path, &old, &new);
    Ok(
        object! {content:json::array![object!{"type":"text",text:format!("Successfully replaced {} block(s) in {path}.",edits.len())}],details:details},
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    fn replace(input: &str, pairs: &[(&str, &str)]) -> Result<String, Error> {
        let edits = pairs
            .iter()
            .map(|(old, new)| Edit {
                old: lf(old),
                new: lf(new),
            })
            .collect::<Vec<_>>();
        apply(input, &edits, "file")
    }
    #[test]
    fn a_file_another_program_has_locked_can_be_cancelled() {
        let path = std::env::temp_dir().join(format!("typo-edit-locked-{}", std::process::id()));
        std::fs::write(&path, "a").unwrap();
        let holder = std::fs::File::open(&path).unwrap();
        holder.lock().unwrap();
        for tool in ["edit", "write"] {
            let args = json::object! {path: path.to_str().unwrap(), content: "b", edits: json::array![json::object!{oldText: "a", newText: "b"}]};
            let cancel = Cancellation::default();
            let (send, receive) = std::sync::mpsc::channel();
            let token = cancel.clone();
            std::thread::spawn(move || {
                let result = crate::tools::execute(tool, args, &token, &Value::Null, false, &Default::default());
                let _ = send.send(result.map(|_| ()).map_err(|error| error.to_string()));
            });
            std::thread::sleep(std::time::Duration::from_millis(200));
            cancel.abort();
            let result = receive.recv_timeout(std::time::Duration::from_secs(5));
            assert_eq!(result.expect("still waiting for the lock"), Err("Operation aborted".into()), "{tool}");
        }
        // On Windows nobody else can read the file until the lock is gone.
        drop(holder);
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "a");
        std::fs::remove_file(path).unwrap();
    }
    #[test]
    fn a_file_too_large_to_edit_is_refused_before_it_is_read() {
        let path = std::env::temp_dir().join(format!("typo-edit-large-{}", std::process::id()));
        // Sparse: takes no room on disk.
        std::fs::File::create(&path).unwrap().set_len(MAX_BYTES + 1).unwrap();
        let args = json::object! {path: path.to_str().unwrap(), edits: json::array![json::object!{oldText: "a", newText: "b"}]};
        let error = execute(&std::env::temp_dir(), &args, &Cancellation::default(), None)
            .unwrap_err()
            .to_string();
        std::fs::remove_file(path).unwrap();
        assert!(error.contains("larger than 100 MiB") && error.contains("bash"), "{error}");
    }
    #[test]
    fn upstream_edits_all_match_the_original_snapshot() {
        assert_eq!(
            replace(
                "foo\nbar\nbaz\n",
                &[("foo\n", "foo bar\n"), ("bar\n", "BAR\n")]
            )
            .unwrap(),
            "foo bar\nBAR\nbaz\n"
        );
        assert!(
            replace(
                "one\ntwo\nthree\n",
                &[("two\nthree\n", "x"), ("one\ntwo\n", "y")]
            )
            .unwrap_err()
            .to_string()
            .contains("edits[1] and edits[0] overlap")
        );
        assert!(
            replace("one", &[("one", "one")])
                .unwrap_err()
                .to_string()
                .contains("identical content")
        );
        assert!(
            replace("a\nb\n", &[("a", "x"), ("x", "b")])
                .unwrap_err()
                .to_string()
                .contains("Could not find edits[1]")
        );
    }
    #[test]
    fn a_fuzzy_match_may_stop_in_the_next_lines_indentation() {
        assert_eq!(replace("foo();  \n    bar();\n", &[("foo();\n    ", "baz();\n    ")]).unwrap().matches("baz();").count(), 1);
    }
    #[test]
    fn fuzzy_edits_preserve_the_correct_original_lines() {
        assert_eq!(
            replace("replace me   \nafter   \n", &[("replace me\n", "after\n")]).unwrap(),
            "after\nafter   \n"
        );
        assert_eq!(
            replace(
                "keep  \nfirst  \nafter\nmiddle   \nsecond   \nafter\nkeep  \n",
                &[
                    ("first\nafter", "FIRST\nONE"),
                    ("second\nafter", "SECOND\nTWO")
                ]
            )
            .unwrap(),
            "keep  \nFIRST\nONE\nmiddle   \nSECOND\nTWO\nkeep  \n"
        );
        assert_eq!(
            replace(
                "  ﬁle “x” – α  \nnext\u{a0}row\n",
                &[("file \"x\"", "A"), ("- α", "B")]
            )
            .unwrap(),
            "  A B  \nnext\u{a0}row\n"
        );
        // The one match as written wins over a look-alike.
        assert_eq!(replace("alpha\nａｌｐｈａ\n", &[("alpha", "b")]).unwrap(), "b\nａｌｐｈａ\n");
        assert!(
            replace("ａlpha\nａｌｐｈａ\n", &[("alpha", "b")])
                .unwrap_err()
                .to_string()
                .contains("Found 2 occurrences")
        );
    }
    #[test]
    fn fuzzy_edits_leave_every_unnamed_byte_alone() {
        // One exact and one fuzzy edit: nothing else is folded, trimmed or ASCII-fied.
        let (result, after) = edit_file(
            "x\u{b2} = a \u{2122} \u{201c}q\u{201d}  \r\nsay \u{201c}hi\u{201d} \u{2014} e\u{301} \u{fb01}  \r\n".as_bytes(),
            "say \"hi\"",
            "say no",
        );
        result.unwrap();
        assert_eq!(after, "x\u{b2} = a \u{2122} \u{201c}q\u{201d}  \r\nsay no \u{2014} e\u{301} \u{fb01}  \r\n".as_bytes());
        assert_eq!(
            replace("x\u{b2} = a  \nsay \u{201c}hi\u{201d}\t\n", &[("= a", "= b"), ("say \"hi\"", "bye")]).unwrap(),
            "x\u{b2} = b  \nbye\t\n"
        );
        assert_eq!(
            replace("\u{fb01}\u{bd} \u{ff76}\u{ff9e} \u{1112}\u{1161}\u{11ab} cafe\u{301} \u{2019}z\u{2019} \u{b2}  \n", &[("'z'", "w")]).unwrap(),
            "\u{fb01}\u{bd} \u{ff76}\u{ff9e} \u{1112}\u{1161}\u{11ab} cafe\u{301} w \u{b2}  \n"
        );
        // Half of a ligature cannot be replaced without rewriting the other half.
        assert!(replace("\u{fb01}x\n", &[("ix", "y")]).unwrap_err().to_string().contains("Could not find"));
    }

    #[test]
    fn fuzzy_edits_preserve_nel_and_validate_all_empty_old_texts_first() {
        let nel = replace("before\u{85}\nafter\n", &[("before\nafter", "new")]).unwrap_err();
        assert_eq!(
            nel.to_string(),
            "Could not find the exact text in file. The old text must match exactly including all whitespace and newlines."
        );
        let empty = replace("one\ntwo\n", &[("absent", "new"), ("", "unused")]).unwrap_err();
        assert_eq!(
            empty.to_string(),
            "edits[1].oldText must not be empty in file."
        );
    }

    #[test]
    fn diff_keeps_the_same_repeated_line_as_pi() {
        let info = details("file", "a\nb\nb\nc\n", "b\na\nb\nc\n");
        assert_eq!(info["diff"], "+1 b\n 1 a\n 2 b\n-3 b\n 4 c");
        assert_eq!(
            info["patch"],
            "--- file\n+++ file\n@@ -1,4 +1,4 @@\n+b\n a\n b\n-b\n c\n"
        );
        assert_eq!(info["firstChangedLine"], 1);
    }

    #[test]
    fn generates_context_and_patch_for_distant_changes() {
        let old = (1..=600)
            .map(|n| format!("line {n:03}\n"))
            .collect::<String>();
        let new = replace(
            &old,
            &[
                ("line 100\n", "LINE 100\n"),
                ("line 300\n", "LINE 300\n"),
                ("line 500\n", "LINE 500\n"),
            ],
        )
        .unwrap();
        let info = details("file", &old, &new);
        assert_eq!(info["firstChangedLine"], 100);
        let rendered = info["diff"].as_str().unwrap();
        assert!(
            rendered.contains("...")
                && rendered.lines().count() < 50
                && !rendered.contains("line 250")
        );
        assert!(
            info["patch"]
                .as_str()
                .unwrap()
                .contains("@@ -96,9 +96,9 @@")
        );
        assert_eq!(
            details("file", "a", "b")["patch"],
            "--- file\n+++ file\n@@ -1,1 +1,1 @@\n-a\n\\ No newline at end of file\n+b\n\\ No newline at end of file\n"
        );
    }
    #[test]
    fn concurrent_disjoint_edits_compose_without_losing_updates() {
        let mut random = [0; 8];
        getrandom::getrandom(&mut random).unwrap();
        let path = std::env::temp_dir().join(format!(
            "typo-concurrent-edit-{:016x}",
            u64::from_be_bytes(random)
        ));
        let before = (0..12)
            .map(|i| format!("before-{i:02}\n"))
            .collect::<String>();
        std::fs::write(&path, before).unwrap();
        let gate = std::sync::Barrier::new(12);
        std::thread::scope(|threads| {
            for i in 0..12 {
                let path = &path;
                let gate = &gate;
                threads.spawn(move || {
                    let args=object!{path:path.to_string_lossy().as_ref(),oldText:format!("before-{i:02}"),newText:format!("after-{i:02}")};
                    gate.wait();
                    crate::tools::execute("edit",args,&Cancellation::default(),&Value::Null,false,&Default::default()).unwrap();
                });
            }
        });
        let expected = (0..12)
            .map(|i| format!("after-{i:02}\n"))
            .collect::<String>();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), expected);
        std::fs::remove_file(path).unwrap();
    }
    #[test]
    fn accepts_wrapped_and_legacy_arguments() {
        let prepared = |mut args: Value| {
            args["path"] = "example".into();
            crate::tools::validate("edit", args).unwrap()
        };
        for raw in [
            object! {oldText:"a",newText:"b"},
            object! {edits:object!{oldText:"a",newText:"b"}},
            object! {edits:r#"[{"oldText":"a","newText":"b"}]"#},
            object! {edits:r#"{"oldText":"a","newText":"b"}"#},
        ] {
            assert_eq!(arguments(&prepared(raw)).unwrap()[0].new, "b");
        }
        assert_eq!(arguments(&prepared(object!{edits:json::array![object!{oldText:"a",newText:"b"}],oldText:"c",newText:"d"})).unwrap().len(),2);
        assert!(arguments(&object! {edits:Vec::<String>::new()}).is_err());
    }

    /// Runs the real `edit` tool on a temporary file and returns the result and the bytes left.
    fn edit_file(before: &[u8], old: &str, new: &str) -> (Result<Value, Error>, Vec<u8>) {
        let mut random = [0; 8];
        getrandom::getrandom(&mut random).unwrap();
        let path = std::env::temp_dir().join(format!("typo-edit-{:016x}", u64::from_be_bytes(random)));
        std::fs::write(&path, before).unwrap();
        let args = object! {path:path.to_string_lossy().as_ref(),edits:json::array![object!{oldText:old,newText:new}]};
        let result = execute(&std::env::temp_dir(), &args, &Cancellation::default(), None);
        let after = std::fs::read(&path).unwrap();
        std::fs::remove_file(path).unwrap();
        (result, after)
    }

    #[test]
    fn edit_refuses_a_file_that_is_not_utf8_and_leaves_it_untouched() {
        let before = b"caf\xe9\nfoo\n";
        let (result, after) = edit_file(before, "foo", "bar");
        assert_eq!(after, before);
        assert!(result.unwrap_err().to_string().contains("not valid UTF-8"));
    }

    #[test]
    fn trimmed_trailing_whitespace_only_matches_at_a_line_end() {
        assert!(
            replace("foobar\n", &[("foo ", "X")])
                .unwrap_err()
                .to_string()
                .contains("Could not find")
        );
        assert_eq!(replace("foobar\nfoo\n", &[("foo ", "X")]).unwrap(), "foobar\nX\n");
        assert_eq!(replace("foobar\nfoo", &[("foo \t", "X")]).unwrap(), "foobar\nX");
        // An exact match in the middle of a line is still exact.
        assert_eq!(replace("foo bar\n", &[("foo ", "X")]).unwrap(), "Xbar\n");
    }

    #[test]
    fn edit_keeps_the_line_endings_of_unchanged_lines() {
        let (result, after) = edit_file(b"one\r\ntwo\nthree\rfour\r\n", "two", "TWO\nextra");
        result.unwrap();
        assert_eq!(after, b"one\r\nTWO\r\nextra\r\nthree\rfour\r\n");
        let (result, after) = edit_file(b"\xef\xbb\xbfa\nb\r\nc\n", "b\nc\n", "b\nC\n");
        result.unwrap();
        assert_eq!(after, b"\xef\xbb\xbfa\nb\r\nC\n");
    }

    #[cfg(unix)]
    #[test]
    fn edit_refuses_a_pipe_instead_of_hanging() {
        let path = std::env::temp_dir().join(format!("typo-edit-fifo-{}-{}", std::process::id(), crate::session::millis()));
        assert!(std::process::Command::new("mkfifo").arg(&path).status().unwrap().success());
        let args = object! {path:path.to_string_lossy().as_ref(),oldText:"a",newText:"b"};
        let args = crate::tools::validate("edit", args).unwrap();
        let (send, receive) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let result = execute(&std::env::temp_dir(), &args, &Cancellation::default(), None);
            let _ = send.send(result.map(|_| ()).map_err(|error| error.to_string()));
        });
        let result = receive.recv_timeout(std::time::Duration::from_secs(5));
        std::fs::remove_file(path).unwrap();
        let error = result.expect("edit hung on a pipe").unwrap_err();
        assert!(error.contains("not a regular file"), "{error}");
    }

    #[test]
    fn fuzzy_edit_keeps_a_final_whitespace_line_without_a_newline() {
        assert_eq!(replace("x  \n   ", &[("x\n", "y\n")]).unwrap(), "y\n   ");
        assert_eq!(replace("“x”\n\t", &[("\"x\"", "y")]).unwrap(), "y\n\t");
    }

    #[test]
    fn indentation_ending_old_text_is_not_dropped() {
        let refused = |content, old| {
            let error = replace(content, &[(old, "new\n    ")]).unwrap_err().to_string();
            assert!(error.contains("Could not find"), "{content:?} {old:?}: {error}");
        };
        refused("if x:\n\treturn 1\n", "if x:\n    ");
        refused("import os\nimport sys\n", "import os\n    ");
        refused("def f():\n    x = 1\n", "def f(): \n\t");
        // Indentation that is there is replaced with the text, not left to be doubled.
        assert_eq!(replace("def f():\n    x = 1\n", &[("def f(): \n    ", "g:\n  ")]).unwrap(), "g:\n  x = 1\n");
        // A blank or missing next line has none to disagree with.
        assert_eq!(replace("a  \n    \nb\n", &[("a\n    ", "c\n")]).unwrap(), "c\n\nb\n");
    }

    #[test]
    fn whitespace_that_is_not_in_the_file_is_not_found() {
        for (content, old) in [("20", "   "), ("1\n", "\t"), ("", " "), ("ab", "\t\t")] {
            let error = replace(content, &[(old, "zzz")]).unwrap_err().to_string();
            assert!(error.contains("Could not find"), "{content:?} {old:?}: {error}");
        }
        // Found once as written, next to an edit that needs the normalized text.
        assert_eq!(replace("a\tb\n\u{201c}q\u{201d}\n", &[("\t", "_"), ("\"q\"", "z")]).unwrap(), "a_b\nz\n");
    }

    #[test]
    fn matches_in_the_file_as_written_decide() {
        let edit = |content, old| replace(content, &[(old, "X")]).map_err(|e| e.to_string());
        // A letter with a combining mark is not the letter alone.
        assert_eq!(edit("cafe\u{301} = 1\ncafe = 2\n", "cafe").unwrap(), "cafe\u{301} = 1\nX = 2\n");
        assert!(edit("e\u{301} e\u{301}\n", "e").unwrap_err().contains("Could not find"));
        assert_eq!(edit("a\tb\n", "\t").unwrap(), "aXb\n");
        assert_eq!(edit("foo = 1\nfoobar\n", "foo ").unwrap(), "X= 1\nfoobar\n");
        assert!(edit("a\nbar\nbar\nz\n", "\nbar\n").unwrap_err().contains("Found 2 occurrences"));
    }

    #[test]
    fn random_edits_agree_with_a_plain_model() {
        const PARTS: [&str; 8] = ["a", "b", "e", " ", "\t", "\n", "\u{301}", "ab"];
        let mut state = 0x2545_f491_4f6c_dd1d_u64;
        let mut next = move |n: usize| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            (state % n as u64) as usize
        };
        let mut text = |longest: usize, next: &mut dyn FnMut(usize) -> usize| {
            (0..next(longest) + 1).map(|_| PARTS[next(PARTS.len())]).collect::<String>()
        };
        let mark = '\u{301}';
        for case in 0..5_000 {
            let content = text(14, &mut next);
            let old = text(3, &mut next);
            let found: Vec<usize> = (0..content.len())
                .filter(|&at| content.is_char_boundary(at) && content[at..].starts_with(&old))
                .filter(|&at| {
                    [at, at + old.len()].into_iter().all(|edge| {
                        !content[edge..].starts_with(mark) || edge == 0 || content[..edge].ends_with('\n')
                    })
                })
                .collect();
            let result = replace(&content, &[(&old, "X")]).map_err(|e| e.to_string());
            let context = format!("case {case}: {content:?} {old:?} {result:?}");
            match found[..] {
                [at] => assert_eq!(result, Ok(format!("{}X{}", &content[..at], &content[at + old.len()..])), "{context}"),
                [] => {}
                _ => assert!(result.is_err_and(|e| e.contains(&format!("Found {} occurrences", found.len()))), "{context}"),
            }
        }
    }
}
