//! `typo secret`: a small private vault for tokens and passwords.
//!
//! Values live in `secrets.json` next to `auth.json` (mode 0600, written atomically under
//! a lock). They get in without passing through a chat or a command line: typed at a
//! hidden prompt, piped on stdin, or taken from the clipboard. They come out without being
//! shown: `typo secret run` puts them in a child's environment, and `${NAME}` in
//! `mcp.json` or `models.json` falls back to the vault when the environment lacks `NAME`.
use crate::Error;
use json::{JsonValue as Value, object};
use std::{
    fs,
    io::{self, IsTerminal, Read, Write},
    path::PathBuf,
    process::{Command, ExitCode, Stdio},
};

const HELP: &str = "Usage:
  typo secret set <NAME> [--clipboard | --stdin] [--keep-clipboard]
  typo secret list [--json]
  typo secret rm <NAME>
  typo secret get <NAME> [--show]
  typo secret run <NAME | ENV=NAME>... -- <command> [args...]
  typo secret path

Keep tokens and passwords out of chats, shell history and config files.

Commands:
  set       Store a value. Without a flag it reads a hidden prompt on the terminal. --stdin reads
            standard input; --clipboard reads the clipboard and then clears it (--keep-clipboard
            leaves it). The value is never printed.
  list      Show names, lengths and update times. Never values.
  rm        Delete a value.
  get       Print a value to a pipe or file, for `!typo secret get NAME` in config. It refuses a
            terminal unless --show is given.
  run       Run a command with secrets in its environment: `NAME` as $NAME, or `ENV=NAME` as $ENV.
  path      Print the vault file's location.

Names are letters, digits and underscores. In `mcp.json` and `models.json`, ${NAME} falls back to
the vault when the environment variable is not set.";

fn path() -> Result<PathBuf, Error> {
    Ok(crate::resources::agent_dir()?.join("secrets.json"))
}

pub(crate) fn valid_name(name: &str) -> bool {
    let mut bytes = name.bytes();
    bytes.next().is_some_and(|b| b.is_ascii_alphabetic() || b == b'_')
        && name.len() <= 64
        && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
}

fn load() -> Result<Value, Error> {
    let file = path()?;
    match fs::read_to_string(&file) {
        Ok(text) if text.trim().is_empty() => Ok(Value::new_object()),
        Ok(text) => {
            let document = json::parse(&text)
                .map_err(|error| format!("Cannot read {}: {error}", file.display()))?;
            if document.is_object() {
                Ok(document)
            } else {
                Err(format!("{} must contain a JSON object", file.display()).into())
            }
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(Value::new_object()),
        Err(error) => Err(format!("Cannot read {}: {error}", file.display()).into()),
    }
}

/// A secret for `${NAME}` in configuration, when the environment does not have it.
pub(crate) fn lookup(name: &str) -> Option<String> {
    if !valid_name(name) {
        return None;
    }
    let document = load().ok()?;
    document[name]["value"].as_str().filter(|v| !v.is_empty()).map(str::to_owned)
}

/// Replace every vault value found in `text` with a placeholder naming it, so a secret that a
/// command happened to print (`typo secret run X -- printenv X`) never reaches the model.
/// Values shorter than 8 characters are left alone: they would match ordinary text.
pub(crate) fn redact(text: &str) -> Option<String> {
    redact_values(&load().ok()?, text)
}

fn redact_values(document: &Value, text: &str) -> Option<String> {
    // All matches are found in the original text before anything is replaced: values that share a
    // part (one the start of another, say) would otherwise leave the rest of one behind.
    let mut found: Vec<(usize, usize, &str)> = Vec::new();
    for (name, entry) in document.entries() {
        let Some(value) = entry["value"].as_str().filter(|v| v.chars().count() >= 8) else { continue };
        let step = value.chars().next().map_or(1, char::len_utf8);
        let mut from = 0;
        while let Some(at) = text[from..].find(value).map(|at| from + at) {
            found.push((at, at + value.len(), name));
            from = at + step;
        }
    }
    if found.is_empty() {
        return None;
    }
    found.sort_by_key(|&(start, end, _)| (start, std::cmp::Reverse(end)));
    // Each run of overlapping matches becomes one placeholder, named after its longest value.
    let mut runs: Vec<(usize, usize, usize, &str)> = Vec::new();
    for (start, end, name) in found {
        match runs.last_mut() {
            Some(run) if start < run.1 => {
                run.1 = run.1.max(end);
                if end - start > run.2 {
                    (run.2, run.3) = (end - start, name);
                }
            }
            _ => runs.push((start, end, end - start, name)),
        }
    }
    let mut out = String::new();
    let mut copied = 0;
    for (start, end, _, name) in runs {
        out.push_str(&text[copied..start]);
        out.push_str(&format!("[secret {name}]"));
        copied = end;
    }
    out.push_str(&text[copied..]);
    Some(out)
}

/// Run `change` on the vault under an exclusive lock, then write it back atomically.
fn update<T>(change: impl FnOnce(&mut Value) -> Result<T, Error>) -> Result<T, Error> {
    let file = path()?;
    let directory = file.parent().ok_or("The vault has no directory")?.to_path_buf();
    fs::create_dir_all(&directory)?;
    let _lock = crate::fsutil::lock(&directory.join(".secrets.lock"), true)?;
    let mut document = load()?;
    let result = change(&mut document)?;
    crate::fsutil::write_private(&file, document.pretty(2).as_bytes())?;
    Ok(result)
}

/// Store `value` under `name`, replacing any earlier value.
pub(crate) fn store(name: &str, value: &str) -> Result<(), Error> {
    if !valid_name(name) {
        return Err(format!("`{name}` is not a secret name").into());
    }
    update(|document| {
        document[name] = object! { value: value, updatedAt: crate::session::millis() };
        Ok(())
    })
}

/// Remove `name` from the vault. Returns whether it was there.
pub(crate) fn forget(name: &str) -> Result<bool, Error> {
    update(|document| Ok(document.remove(name).is_object()))
}

fn read_stdin() -> Result<String, Error> {
    let mut text = String::new();
    io::stdin().lock().read_to_string(&mut text)?;
    Ok(text)
}

/// A line from the terminal with echo off, so a pasted secret is not shown. The terminal is read
/// byte by byte: its own line editing stops at 4095 bytes and holds Ctrl+C back until Enter, so
/// the few editing keys are handled here. Terminal modes are restored however the read ends;
/// Ctrl+C is read as a cancel, not a signal, so the restore cannot be skipped. Unread input is
/// discarded on restore, so none of it reaches the shell.
#[cfg(unix)]
fn read_hidden(prompt: &str) -> Result<String, Error> {
    use rustix::termios::{LocalModes, OptionalActions, SpecialCodeIndex, Termios, tcgetattr, tcsetattr};
    struct Restore<'a>(&'a fs::File, Termios);
    impl Drop for Restore<'_> {
        fn drop(&mut self) {
            let _ = tcsetattr(self.0, OptionalActions::Flush, &self.1);
        }
    }
    let tty = fs::OpenOptions::new().read(true).write(true).open("/dev/tty")?;
    let saved = tcgetattr(&tty)?;
    let mut quiet = saved.clone();
    quiet
        .local_modes
        .remove(LocalModes::ECHO | LocalModes::ISIG | LocalModes::ICANON | LocalModes::IEXTEN);
    quiet.special_codes[SpecialCodeIndex::VMIN] = 1;
    quiet.special_codes[SpecialCodeIndex::VTIME] = 0;
    tcsetattr(&tty, OptionalActions::Flush, &quiet)?;
    let _restore = Restore(&tty, saved);
    let mut tty_out = &tty;
    write!(tty_out, "{prompt}")?;
    tty_out.flush()?;
    let read = read_secret_line(&tty);
    let _ = writeln!(tty_out);
    read
}

#[cfg(unix)]
fn read_secret_line(mut tty: &fs::File) -> Result<String, Error> {
    let mut line = Vec::new();
    let mut chunk = [0; 4096];
    'read: loop {
        let count = match tty.read(&mut chunk) {
            Ok(0) => break,
            Ok(count) => count,
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            Err(error) => return Err(error.into()),
        };
        for (index, &byte) in chunk[..count].iter().enumerate() {
            match byte {
                // Ctrl+C
                3 => return Err("Cancelled.".into()),
                // Ctrl+D
                4 => break 'read,
                b'\r' | b'\n' => {
                    if more_lines_follow(tty, &chunk[index + 1..count])? {
                        return Err("The pasted value has more than one line, so nothing was stored. Pipe it in with --stdin, or copy it and use --clipboard.".into());
                    }
                    break 'read;
                }
                // Ctrl+U
                21 => line.clear(),
                // Backspace removes one character, which may be several UTF-8 bytes.
                8 | 127 => {
                    while line.pop().is_some_and(|byte| byte & 0xc0 == 0x80) {}
                }
                _ => line.push(byte),
            }
        }
    }
    String::from_utf8(line).map_err(|_| "The value is not valid text".into())
}

/// Whether anything but line endings follows the first newline: `read` already holds the start of
/// it, the rest is taken from the terminal until it has been quiet for a moment. All of it is
/// consumed, so the other lines of a paste never run in the user's shell.
#[cfg(unix)]
fn more_lines_follow(mut tty: &fs::File, read: &[u8]) -> Result<bool, Error> {
    use rustix::termios::{OptionalActions, SpecialCodeIndex, tcgetattr, tcsetattr};
    let content = |bytes: &[u8]| bytes.iter().any(|byte| !matches!(byte, b'\r' | b'\n'));
    // Reads now give up after 0.1 s of silence. `poll` cannot do this: macOS does not support it
    // on `/dev/tty`. The caller restores the terminal.
    let mut timed = tcgetattr(tty)?;
    timed.special_codes[SpecialCodeIndex::VMIN] = 0;
    timed.special_codes[SpecialCodeIndex::VTIME] = 1;
    tcsetattr(tty, OptionalActions::Now, &timed)?;
    let mut more = content(read);
    let mut chunk = [0; 4096];
    loop {
        match tty.read(&mut chunk) {
            Ok(0) => return Ok(more),
            Ok(count) => more |= content(&chunk[..count]),
            Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
            Err(error) => return Err(error.into()),
        }
    }
}

#[cfg(not(unix))]
fn read_hidden(_prompt: &str) -> Result<String, Error> {
    Err("A hidden prompt is not available here. Use --stdin or --clipboard.".into())
}

fn clipboard_readers() -> Vec<(&'static str, Vec<&'static str>)> {
    if cfg!(target_os = "macos") {
        vec![("pbpaste", vec![])]
    } else if cfg!(windows) {
        vec![("powershell", vec!["-NoProfile", "-Command", "Get-Clipboard -Raw"])]
    } else {
        vec![
            ("wl-paste", vec!["--no-newline"]),
            ("xclip", vec!["-selection", "clipboard", "-o"]),
            ("xsel", vec!["--clipboard", "--output"]),
        ]
    }
}

fn clipboard_clearers() -> Vec<(&'static str, Vec<&'static str>, bool)> {
    // (program, arguments, whether it needs empty standard input)
    if cfg!(target_os = "macos") {
        vec![("pbcopy", vec![], true)]
    } else if cfg!(windows) {
        vec![("powershell", vec!["-NoProfile", "-Command", "Set-Clipboard -Value $null"], false)]
    } else {
        vec![
            ("wl-copy", vec!["--clear"], false),
            ("xclip", vec!["-selection", "clipboard", "-i"], true),
            ("xsel", vec!["--clipboard", "--clear"], false),
        ]
    }
}

fn read_clipboard() -> Result<String, Error> {
    for (program, arguments) in clipboard_readers() {
        let Ok(output) = Command::new(program)
            .args(&arguments)
            .stdin(Stdio::null())
            .stderr(Stdio::null())
            .output()
        else {
            continue;
        };
        if output.status.success() {
            return String::from_utf8(output.stdout)
                .map_err(|_| "The clipboard does not hold text".into());
        }
    }
    Err("Could not read the clipboard: no clipboard tool worked (pbpaste, wl-paste, xclip, xsel or PowerShell).".into())
}

fn clear_clipboard() -> bool {
    for (program, arguments, empty_input) in clipboard_clearers() {
        let status = Command::new(program)
            .args(&arguments)
            .stdin(if empty_input { Stdio::piped() } else { Stdio::null() })
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .and_then(|mut child| {
                drop(child.stdin.take());
                child.wait()
            });
        if status.is_ok_and(|s| s.success()) {
            return true;
        }
    }
    false
}

fn set(args: &[String]) -> Result<ExitCode, Error> {
    let mut name = None;
    let (mut clipboard, mut stdin, mut keep) = (false, false, false);
    for arg in args {
        match arg.as_str() {
            "--clipboard" => clipboard = true,
            "--stdin" => stdin = true,
            "--keep-clipboard" => keep = true,
            flag if flag.starts_with('-') => return Err(format!("Unknown option {flag}\n\n{HELP}").into()),
            value if name.is_none() => name = Some(value.to_owned()),
            _ => return Err(format!("Expected one name\n\n{HELP}").into()),
        }
    }
    let name = name.ok_or("Missing secret name")?;
    if !valid_name(&name) {
        return Err("A secret name is letters, digits and underscores, starting with a letter or underscore.".into());
    }
    if clipboard && stdin {
        return Err("Use either --clipboard or --stdin".into());
    }
    let mut value = if clipboard {
        read_clipboard()?
    } else if stdin {
        read_stdin()?
    } else if io::stdin().is_terminal() {
        read_hidden(&format!("Paste the value for {name} (input is hidden): "))?
    } else {
        return Err("Nothing to read from. Pass --stdin or --clipboard, or run this in a terminal.".into());
    };
    // One trailing newline comes from `echo`, `pbpaste` or the Enter key; others are content.
    if value.ends_with('\n') {
        value.pop();
        if value.ends_with('\r') {
            value.pop();
        }
    }
    if value.is_empty() {
        return Err("The value is empty, so nothing was stored.".into());
    }
    let length = value.chars().count();
    store(&name, &value)?;
    drop(value);
    if clipboard && !keep {
        if clear_clipboard() {
            println!("Stored {name} ({length} characters) from the clipboard. The clipboard was cleared.");
        } else {
            println!("Stored {name} ({length} characters) from the clipboard. Clear the clipboard yourself.");
        }
    } else {
        println!("Stored {name} ({length} characters).");
    }
    Ok(ExitCode::SUCCESS)
}

fn list(args: &[String]) -> Result<ExitCode, Error> {
    let as_json = args.iter().any(|a| a == "--json");
    let document = load()?;
    let mut rows: Vec<(String, usize, u64)> = document
        .entries()
        .map(|(name, entry)| {
            (
                name.to_owned(),
                entry["value"].as_str().map_or(0, |v| v.chars().count()),
                entry["updatedAt"].as_u64().unwrap_or(0),
            )
        })
        .collect();
    rows.sort();
    if as_json {
        let items: Vec<Value> = rows
            .iter()
            .map(|(name, length, at)| object! { name: name.as_str(), length: *length, updatedAt: *at })
            .collect();
        println!("{}", Value::Array(items).dump());
    } else if rows.is_empty() {
        println!("No secrets stored. Add one with: typo secret set NAME");
    } else {
        for (name, length, at) in rows {
            println!("{name}  {length} characters  updated {}", crate::clock::short(at));
        }
    }
    Ok(ExitCode::SUCCESS)
}

fn remove(args: &[String]) -> Result<ExitCode, Error> {
    let [name] = args else {
        return Err(format!("Expected one name\n\n{HELP}").into());
    };
    if forget(name)? {
        println!("Removed {name}.");
        Ok(ExitCode::SUCCESS)
    } else {
        eprintln!("No secret named {name}.");
        Ok(ExitCode::FAILURE)
    }
}

fn get(args: &[String]) -> Result<ExitCode, Error> {
    let show = args.iter().any(|a| a == "--show");
    let names: Vec<_> = args.iter().filter(|a| *a != "--show").collect();
    let [name] = names.as_slice() else {
        return Err(format!("Expected one name\n\n{HELP}").into());
    };
    if io::stdout().is_terminal() && !show {
        return Err("Refusing to print a secret to the terminal. Pipe it, or pass --show.".into());
    }
    match lookup(name) {
        Some(value) => {
            let mut out = io::stdout().lock();
            out.write_all(value.as_bytes())?;
            out.flush()?;
            Ok(ExitCode::SUCCESS)
        }
        None => {
            eprintln!("No secret named {name}.");
            Ok(ExitCode::FAILURE)
        }
    }
}

fn run_with(args: &[String]) -> Result<ExitCode, Error> {
    let split = args.iter().position(|a| a == "--").ok_or("Put -- before the command")?;
    let (names, command) = (&args[..split], &args[split + 1..]);
    let (program, rest) = command.split_first().ok_or("Missing the command to run")?;
    if names.is_empty() {
        return Err("Name at least one secret before --".into());
    }
    let mut environment = Vec::new();
    for spec in names {
        let (variable, name) = spec.split_once('=').unwrap_or((spec.as_str(), spec.as_str()));
        if !valid_name(variable) || !valid_name(name) {
            return Err(format!("`{spec}` is not NAME or ENV=NAME").into());
        }
        let value = lookup(name).ok_or_else(|| format!("No secret named {name}. Add it with: typo secret set {name}"))?;
        environment.push((variable.to_owned(), value));
    }
    let status = Command::new(program).args(rest).envs(environment).status().map_err(|error| format!("Could not run {program}: {error}"))?;
    #[cfg(unix)]
    if let Some(signal) = std::os::unix::process::ExitStatusExt::signal(&status) {
        return Ok(ExitCode::from(128u8.wrapping_add(signal as u8)));
    }
    Ok(ExitCode::from(status.code().unwrap_or(1) as u8))
}

pub(crate) fn run(args: Vec<String>) -> Result<ExitCode, Error> {
    let Some((command, rest)) = args.split_first() else {
        println!("{HELP}");
        return Ok(ExitCode::SUCCESS);
    };
    match command.as_str() {
        "-h" | "--help" | "help" => {
            println!("{HELP}");
            Ok(ExitCode::SUCCESS)
        }
        "set" => set(rest),
        "list" | "ls" => list(rest),
        "rm" | "remove" | "delete" => remove(rest),
        "get" => get(rest),
        "run" => run_with(rest),
        "path" => {
            println!("{}", path()?.display());
            Ok(ExitCode::SUCCESS)
        }
        other => Err(format!("Unknown secret command `{other}`\n\n{HELP}").into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_environment_variable_names() {
        assert!(valid_name("GITHUB_TOKEN"));
        assert!(valid_name("_x1"));
        assert!(!valid_name(""));
        assert!(!valid_name("1TOKEN"));
        assert!(!valid_name("A-B"));
        assert!(!valid_name("has space"));
        assert!(!valid_name(&"A".repeat(65)));
    }

    #[test]
    fn vault_values_are_replaced_by_their_names_and_short_ones_are_left_alone() {
        let document = json::parse(r#"{"TOKEN":{"value":"tok-abcdef-123"},"PIN":{"value":"1234"}}"#).unwrap();
        let text = "key=tok-abcdef-123 pin=1234 again tok-abcdef-123";
        assert_eq!(redact_values(&document, text).unwrap(), "key=[secret TOKEN] pin=1234 again [secret TOKEN]");
        assert_eq!(redact_values(&document, "pin=1234"), None);
    }
}
