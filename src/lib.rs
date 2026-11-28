//! Command-line argument parsing used by the `pi-port` binary.
//!
//! Pi 1.0.0's SDK (`createAgentSession`, `AgentSession`, session/model
//! managers) is an in-process TypeScript API. This crate is not a drop-in
//! replacement for that SDK: the public items below are the small, testable
//! argument surface shared by the binary and its integration tests. Scripts
//! and other languages should use the CLI or RPC mode instead; extensions see
//! the package modules supplied by [`crate`]'s JavaScript host at runtime.
//!
//! `Args` mirrors the upstream parser's accepted flags and diagnostics, but
//! field stability is not promised as a general-purpose Rust SDK.

use std::collections::BTreeMap;

/// Source-order index of a diagnostic collected while parsing arguments.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum DiagnosticIndex {
    Error(usize),
    Warning(usize),
}

/// Parsed command-line flags, positional messages, and diagnostics.
///
/// This mirrors Pi's `Args` shape for CLI compatibility; it is not the
/// TypeScript SDK's session/configuration object.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct Args {
    pub help: bool,
    pub version: bool,
    pub continue_session: bool,
    pub resume: bool,
    pub no_session: bool,
    pub no_tools: bool,
    pub no_builtin_tools: bool,
    pub no_extensions: bool,
    pub no_skills: bool,
    pub no_prompt_templates: bool,
    pub no_themes: bool,
    pub no_context_files: bool,
    pub verbose: bool,
    pub offline: bool,
    pub provider: Option<String>,
    pub model: Option<String>,
    pub api_key: Option<String>,
    pub system_prompt: Option<String>,
    pub session: Option<String>,
    pub session_id: Option<String>,
    pub fork: Option<String>,
    pub session_dir: Option<String>,
    pub relative_session_dir: Option<String>,
    pub export: Option<String>,
    pub append_system_prompt: Vec<String>,
    pub extension: Vec<String>,
    pub skill: Vec<String>,
    pub prompt_template: Vec<String>,
    pub theme: Vec<String>,
    pub models: Vec<String>,
    pub tools: Vec<String>,
    pub tool_allowlist: bool,
    pub exclude_tools: Vec<String>,
    pub mode: Option<String>,
    pub tui_mode: Option<String>,
    pub use_theme: Option<String>,
    pub name: Option<String>,
    pub thinking: Option<String>,
    pub print: bool,
    pub project_trust_override: Option<bool>,
    pub list_models: Option<Option<String>>,
    pub messages: Vec<String>,
    pub file_args: Vec<String>,
    pub unknown_flags: BTreeMap<String, Option<String>>,
    pub flag_order: Vec<String>,
    pub errors: Vec<String>,
    pub warnings: Vec<String>,
    pub diagnostic_order: Vec<DiagnosticIndex>,
}
impl Args {
    /// Whether the invocation would open Pi's interactive terminal UI.
    pub fn is_interactive(&self, stdin_tty: bool, stdout_tty: bool) -> bool {
        !self.print
            && !matches!(self.mode.as_deref(), Some("rpc" | "json"))
            && stdin_tty
            && stdout_tty
    }

    /// Whether startup metadata must be written through the redirected path.
    pub fn redirect_startup_output(&self, stdin_tty: bool, stdout_tty: bool) -> bool {
        let plain_metadata =
            !self.print && self.mode.is_none() && (self.help || self.list_models.is_some());
        !plain_metadata && !self.is_interactive(stdin_tty, stdout_tty)
    }

    fn error(&mut self, message: String) {
        self.diagnostic_order
            .push(DiagnosticIndex::Error(self.errors.len()));
        self.errors.push(message);
    }
    fn warn(&mut self, message: String) {
        self.diagnostic_order
            .push(DiagnosticIndex::Warning(self.warnings.len()));
        self.warnings.push(message);
    }
    /// Iterate errors and warnings in their original argument order.
    pub fn diagnostics(&self) -> impl Iterator<Item = (&'static str, &str)> {
        self.diagnostic_order.iter().map(|index| match *index {
            DiagnosticIndex::Error(i) => ("Error", self.errors[i].as_str()),
            DiagnosticIndex::Warning(i) => ("Warning", self.warnings[i].as_str()),
        })
    }
    fn positional(&mut self, arg: String) {
        if let Some(path) = arg.strip_prefix('@') {
            self.file_args.push(path.to_owned())
        } else {
            self.messages.push(arg)
        }
    }
}
/// Trim ECMAScript whitespace and return `None` for an empty session name.
pub fn normalize_session_name(name: &str) -> Option<&str> {
    let name = name.trim_matches(ecmascript_whitespace);
    (!name.is_empty()).then_some(name)
}

/// Pi's JavaScript-compatible whitespace test (`String.prototype.trim` rules).
pub fn ecmascript_whitespace(c: char) -> bool {
    c == '\u{feff}' || (c != '\u{85}' && c.is_whitespace())
}
/// Parse a JavaScript numeric string, including prefixed binary, octal and hex literals.
pub fn js_number_text(text: &str) -> f64 {
    let text = text.trim_matches(ecmascript_whitespace);
    if text.is_empty() {
        return 0.0;
    }
    for (prefix, radix) in [
        ("0x", 16),
        ("0X", 16),
        ("0b", 2),
        ("0B", 2),
        ("0o", 8),
        ("0O", 8),
    ] {
        if let Some(digits) = text.strip_prefix(prefix) {
            return u64::from_str_radix(digits, radix).map_or(f64::NAN, |value| value as f64);
        }
    }
    // Rust accepts "inf" and "-inf" while JavaScript only recognizes the
    // exact spellings "Infinity" and "-Infinity".
    if text == "Infinity" || text == "+Infinity" {
        return f64::INFINITY;
    }
    if text == "-Infinity" {
        return f64::NEG_INFINITY;
    }
    if text
        .chars()
        .any(|c| c.is_ascii_alphabetic() && c != 'e' && c != 'E')
    {
        return f64::NAN;
    }
    text.parse().unwrap_or(f64::NAN)
}

/// Parse command-line arguments, collecting errors instead of exiting.
pub fn parse_args(args: impl IntoIterator<Item = String>) -> Args {
    let mut it = args.into_iter().peekable();
    let mut out = Args::default();
    while let Some(arg) = it.next() {
        let next = it.peek().map(String::as_str);
        match arg.as_str() {
            "--help" | "-h" => out.help = true,
            "--version" | "-v" => out.version = true,
            "--continue" | "-c" => out.continue_session = true,
            "--resume" | "-r" => out.resume = true,
            "--no-session" => out.no_session = true,
            "--no-tools" | "-nt" => out.no_tools = true,
            "--no-builtin-tools" | "-nbt" => out.no_builtin_tools = true,
            "--no-extensions" | "-ne" => out.no_extensions = true,
            "--no-skills" | "-ns" => out.no_skills = true,
            "--no-prompt-templates" | "-np" => out.no_prompt_templates = true,
            "--no-themes" => out.no_themes = true,
            "--no-context-files" | "-nc" => out.no_context_files = true,
            "--verbose" => out.verbose = true,
            "--offline" => out.offline = true,
            "--provider" if next.is_some() => out.provider = it.next().filter(|s| !s.is_empty()),
            "--model" if next.is_some() => out.model = it.next().filter(|s| !s.is_empty()),
            "--api-key" if next.is_some() => out.api_key = it.next(),
            "--system-prompt" if next.is_some() => out.system_prompt = it.next(),
            "--session" if next.is_some() => out.session = it.next(),
            "--session-id" if next.is_some() => out.session_id = it.next(),
            "--fork" if next.is_some() => out.fork = it.next(),
            "--session-dir" if next.is_some() => out.session_dir = it.next(),
            "--export" if next.is_some() => out.export = it.next(),
            "--append-system-prompt" if next.is_some() => {
                out.append_system_prompt.push(it.next().unwrap())
            }
            "--extension" | "-e" if next.is_some() => out.extension.push(it.next().unwrap()),
            "--skill" if next.is_some() => out.skill.push(it.next().unwrap()),
            "--prompt-template" if next.is_some() => out.prompt_template.push(it.next().unwrap()),
            "--theme" if next.is_some() => out.theme.push(it.next().unwrap()),
            "--models" if next.is_some() => {
                out.models = it
                    .next()
                    .unwrap()
                    .split(',')
                    .map(|value| value.trim_matches(ecmascript_whitespace))
                    .map(str::to_owned)
                    .collect()
            }
            "--tools" | "-t" if next.is_some() => {
                out.tool_allowlist = true;
                out.tools = it
                    .next()
                    .unwrap()
                    .split(',')
                    .map(|value| value.trim_matches(ecmascript_whitespace))
                    .filter(|s| !s.is_empty())
                    .map(str::to_owned)
                    .collect()
            }
            "--exclude-tools" | "-xt" if next.is_some() => {
                out.exclude_tools = it
                    .next()
                    .unwrap()
                    .split(',')
                    .map(|value| value.trim_matches(ecmascript_whitespace))
                    .filter(|s| !s.is_empty())
                    .map(str::to_owned)
                    .collect()
            }
            "--" => {
                for value in it {
                    out.positional(value)
                }
                break;
            }
            "--approve" | "-a" => out.project_trust_override = Some(true),
            "--no-approve" | "-na" => out.project_trust_override = Some(false),
            "--name" | "-n" => match it.next() {
                Some(v) => out.name = Some(v),
                None => out.error("--name requires a value".into()),
            },
            "--print" | "-p" => {
                out.print = true;
                if next.is_some_and(|s| {
                    !s.starts_with('@') && (!s.starts_with('-') || s.starts_with("---"))
                }) {
                    out.messages.push(it.next().unwrap())
                }
            }
            "--list-models" => {
                out.list_models = Some(if next.is_some_and(|s| !s.starts_with(['@', '-'])) {
                    it.next()
                } else {
                    None
                })
            }
            "--thinking" if next.is_some() => {
                let v = it.next().unwrap();
                if matches!(
                    v.as_str(),
                    "off" | "minimal" | "low" | "medium" | "high" | "xhigh" | "max"
                ) {
                    out.thinking = Some(v)
                } else {
                    out.warn(format!("Invalid thinking level \"{v}\". Valid values: off, minimal, low, medium, high, xhigh, max"))
                }
            }
            "--mode" | "--tui-mode" | "--use-theme" => {
                let (choices, desc, label, slot): (&[&str], _, _, _) = match arg.as_str() {
                    "--mode" => (
                        &["text", "json", "rpc"],
                        "text, json, or rpc",
                        "mode",
                        &mut out.mode,
                    ),
                    "--tui-mode" => (
                        &["regular", "fullscreen"],
                        "regular or fullscreen",
                        "TUI mode",
                        &mut out.tui_mode,
                    ),
                    _ => (&[], "a theme name", "theme", &mut out.use_theme),
                };
                if next.is_none_or(|s| s.starts_with('-')) {
                    out.error(format!("{arg} requires {desc}"))
                } else {
                    let v = it.next().unwrap();
                    if choices.is_empty() || choices.contains(&v.as_str()) {
                        *slot = Some(v)
                    } else {
                        out.error(format!(
                            "Invalid {label} \"{v}\". Valid values: {}",
                            choices.join(", ")
                        ))
                    }
                }
            }
            s if s.starts_with("--") => {
                let raw = &s[2..];
                let (name, value) = if let Some((k, v)) = raw.split_once('=') {
                    (k, Some(v.to_owned()))
                } else {
                    (
                        raw,
                        if next.is_some_and(|v| !v.starts_with(['-', '@'])) {
                            it.next()
                        } else {
                            None
                        },
                    )
                };
                if out.unknown_flags.insert(name.to_owned(), value).is_none() {
                    out.flag_order.push(name.to_owned());
                }
            }
            s if s.starts_with('-') => out.error(format!("Unknown option: {s}")),
            _ => out.positional(arg),
        }
    }
    out
}
