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

fn valid_name(name: &str) -> bool {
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

/// Run `change` on the vault under an exclusive lock, then write it back atomically.
fn update<T>(change: impl FnOnce(&mut Value) -> Result<T, Error>) -> Result<T, Error> {
    let file = path()?;
    let directory = file.parent().ok_or("The vault has no directory")?.to_path_buf();
    fs::create_dir_all(&directory)?;
    #[cfg(unix)]
    let _lock = {
        use std::os::unix::fs::OpenOptionsExt;
        let lock = fs::OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .mode(0o600)
            .open(directory.join(".secrets.lock"))?;
        rustix::fs::flock(&lock, rustix::fs::FlockOperation::LockExclusive)?;
        lock
    };
    let mut document = load()?;
    let result = change(&mut document)?;
    let temporary = directory.join(format!(".secrets.json.{}.tmp", std::process::id()));
    {
        let mut options = fs::OpenOptions::new();
        options.create(true).truncate(true).write(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
        let mut out = options.open(&temporary)?;
        out.write_all(document.pretty(2).as_bytes())?;
        out.sync_all()?;
    }
    fs::rename(&temporary, &file)?;
    Ok(result)
}

fn read_stdin() -> Result<String, Error> {
    let mut text = String::new();
    io::stdin().lock().read_to_string(&mut text)?;
    Ok(text)
}

/// A line from the terminal with echo off, so a pasted secret is not shown.
#[cfg(unix)]
fn read_hidden(prompt: &str) -> Result<String, Error> {
    use rustix::termios::{LocalModes, OptionalActions, tcgetattr, tcsetattr};
    let tty = fs::OpenOptions::new().read(true).write(true).open("/dev/tty")?;
    let saved = tcgetattr(&tty)?;
    let mut quiet = saved.clone();
    quiet.local_modes.remove(LocalModes::ECHO);
    tcsetattr(&tty, OptionalActions::Flush, &quiet)?;
    let mut tty_out = &tty;
    write!(tty_out, "{prompt}")?;
    tty_out.flush()?;
    let mut line = String::new();
    let read = io::BufRead::read_line(&mut io::BufReader::new(&tty), &mut line);
    let _ = tcsetattr(&tty, OptionalActions::Now, &saved);
    let _ = writeln!(tty_out);
    read?;
    Ok(line)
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

fn civil(ms: u64) -> String {
    let seconds = ms / 1000;
    let days = (seconds / 86_400) as i64;
    let rest = seconds % 86_400;
    // Days since 1970-01-01 to a calendar date (Hinnant's algorithm).
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let day_of_era = z.rem_euclid(146_097);
    let year_of_era = (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_part = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month_part + 2) / 5 + 1;
    let month = if month_part < 10 { month_part + 3 } else { month_part - 9 };
    let year = year_of_era + era * 400 + i64::from(month <= 2);
    format!("{year:04}-{month:02}-{day:02} {:02}:{:02}Z", rest / 3600, rest % 3600 / 60)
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
    update(|document| {
        document[&name] = object! { value: value.as_str(), updatedAt: crate::session::millis() };
        Ok(())
    })?;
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
            println!("{name}  {length} characters  updated {}", civil(at));
        }
    }
    Ok(ExitCode::SUCCESS)
}

fn remove(args: &[String]) -> Result<ExitCode, Error> {
    let [name] = args else {
        return Err(format!("Expected one name\n\n{HELP}").into());
    };
    let found = update(|document| Ok(document.remove(name).is_object()))?;
    if found {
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
    fn dates_are_calendar_dates() {
        assert_eq!(civil(0), "1970-01-01 00:00Z");
        assert_eq!(civil(1_796_200_000_000), "2026-12-02 08:26Z");
        assert_eq!(civil(951_782_400_000), "2000-02-29 00:00Z");
    }
}
