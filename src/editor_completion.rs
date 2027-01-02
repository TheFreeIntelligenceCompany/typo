//! Slash-command suggestions for the interactive prompt.
mod paths;
use crate::{Error, extensions::Host};
use crate::{agent::Agent, fuzzy::score_word};
use json::{JsonValue as Value, object};
use std::sync::Arc;
use std::time::Instant;
use unicode_width::UnicodeWidthStr;

/// Other words for a command. They work but stay out of the `/` list.
pub(crate) const ALIASES: &[&str] = &[
    "status", "rename", "todos", "subagents", "wf", "mode", "clear", "exit", "cost", "price", "shortcuts", "keys",
];

/// Whether `name` is one of Typo's own slash commands, aliases included.
pub(crate) fn is_builtin(name: &str) -> bool {
    BUILTINS.iter().any(|(builtin, _)| *builtin == name)
}

/// The built-in command `prompt` starts with, when `commands` (what extensions, templates
/// and skills registered) does not take the name over.
pub(crate) fn builtin_in<'a>(prompt: &'a str, commands: &[json::JsonValue]) -> Option<&'a str> {
    let name = prompt.strip_prefix('/')?.split(crate::ecmascript_whitespace).next()?;
    (is_builtin(name) && !commands.iter().any(|command| command["name"] == name)).then_some(name)
}

/// The refusal for programs that drive Typo: the model would only guess at what `/undo`
/// or `/new` does. `rpc` also names the RPC command that does the same job.
pub(crate) fn terminal_only(name: &str, rpc: bool) -> String {
    let command = match name {
        "new" | "clear" => "new_session",
        "compact" => "compact",
        "model" => "set_model",
        "thinking" => "set_thinking_level",
        "name" => "set_session_name",
        "session" | "status" => "get_session_stats",
        "export" => "export_html",
        "copy" => "get_last_assistant_text",
        "resume" => "switch_session",
        "fork" => "fork",
        "clone" => "clone",
        "tree" => "get_tree",
        _ => "",
    };
    let mut said = format!("/{name} works only in the interactive terminal");
    if rpc && !command.is_empty() {
        said.push_str(&format!("; send the {command} command instead"));
    }
    said
}

/// The commands suggestions may name, without their other words.
pub(crate) fn builtin_names() -> impl Iterator<Item = &'static str> {
    BUILTINS
        .iter()
        .map(|(name, _)| *name)
        // TIMP's commands exist only with --timp.
        .filter(|name| {
            !ALIASES.contains(name) && (crate::timp::enabled() || !["proof", "wallet", "keeper"].contains(name))
        })
        .chain(["mcp"])
}

#[cfg(target_os = "macos")]
const COPY_CODE: &str = "[N|pick] — Copy a code block (Option+C) or choose one (Ctrl+Shift+X)";
#[cfg(not(target_os = "macos"))]
const COPY_CODE: &str = "[N|pick] — Copy a code block (Alt+C) or choose one (Ctrl+Shift+X)";

const BUILTINS: &[(&str, &str)] = &[
    ("settings", "Open settings menu"),
    ("provider", "What you connected and what is left; models, keys"),
    ("card", "Show a FreePi card"),
    ("theme", "[name] — Change the color theme"),
    ("help", "Show available slash commands and shortcuts"),
    ("drive", "Manage your FreePi Agent Drive"),
    ("hive", "[take|kick USER|end] — Host or manage a shared FreePi session"),
    ("remote", "[off] — Connect or disconnect Telegram"),
    ("d", "Dismiss the FreePi year recap"),
    ("agents", "List configured external coding agents"),
    ("undo", "[list|back|N] — Review or restore a project file checkpoint"),
    ("secret-shield", "[on|off|status|clear] — Mask recognized secrets in FreePi messages"),
    ("spend-bonus-credits", "[ask|auto] — Set how FreePi uses saved credits"),
    ("jobs", "[list|output ID|stop ID|clear] — Inspect background jobs"),
    ("preview", "<file> — Show images, video, audio or a 3D model"),
    (
        "model",
        "<provider/model|refresh|add> — Select, refresh, or add a model",
    ),
    ("tree", "Navigate session tree (switch branches)"),
    ("thinking", "<level> — Set thinking level"),
    ("favourites", "Pick your short list of models (Ctrl+P switches between them)"),
    ("favorites", "Same as /favourites"),
    ("scoped-models", "Same as /favourites"),
    (
        "export",
        "Export session (HTML default, or specify path: .html/.jsonl)",
    ),
    ("import", "[claude|codex|opencode|path.jsonl] — Import a project history or Typo session"),
    ("share", "Share session as a secret GitHub gist"),
    ("bug", "<description> — Report a bug"),
    ("copy", "Copy last agent message to clipboard"),
    ("name", "Set session display name"),
    ("session", "Show session info and stats"),
    ("status", "Alias for /session (info, tokens, and cost)"),
    (
        "wallet",
        "[status|fund|qr] — Show TIMP wallet address, balances, or funding QR",
    ),
    (
        "timp",
        "[status|fund|qr] — Show TIMP wallet, balances, proxy health, or funding QR",
    ),
    (
        "proof",
        "Inspect TIMP TEE attestation, pinned provider, channel, and latest verified receipt",
    ),
    (
        "keeper",
        "Show TIMP settlement keeper telemetry or contract events",
    ),
    ("copy-code", COPY_CODE),
    ("rename", "<name> — Rename the current session (alias for /name)"),
    ("tools", "[compact|full|hidden] — Set tool output display mode"),
    ("todos", "[add <title>|clear] — Alias for /todo"),
    ("panel", "[section] — See and control agents, changes, schedule, MCP, skills, permissions, usage (Ctrl+R)"),
    ("tasks", "Watch, message and stop agents"),
    ("subagents", "Alias for /tasks"),
    ("workflow", "[list|show|run|runs|status|resume|delete] — Manage & run savable multi-agent workflows"),
    ("wf", "Alias for /workflow"),
    ("codemode", "[list|show|global|delete] — Tools saved by Code Mode scripts"),
    ("shells", "[start <cmd>|stop <id>] — Inspect or stop background commands"),
    ("todo", "[add <title>|clear] — View or manage the session task checklist"),
    ("goal", "[--max N] <objective>|status|clear — Run a verified completion loop"),
    ("loop", "<5m|cron> <prompt>|list|pause <id>|resume <id>|delete <id|all> — Manage in-session scheduled prompts"),
    ("permissions", "[status|reload|save|unrestricted|ask|auto|read-only] — Choose when Typo asks first"),
    ("peers", "[on|off|ui] — Manage same-folder peer session messaging"),
    (
        "fast",
        "[off|fast|ultrafast|priority|flex|spark] — Toggle Codex/Anthropic fast mode",
    ),
    (
        "freehand",
        "[on|off|status] — Toggle minimal Freehand mode (bash-only + editable context)",
    ),
    (
        "agent",
        "[name|off] [--compact|--keep] [prompt] — Hot-load Agent/Mode into a clean session (and optionally send a prompt)",
    ),
    ("mode", "Alias for /agent (switch Agent/Mode persona)"),
    (
        "coordinator",
        "[profile|off|check|new] — Switch or configure Coordinator Mode & specialist models",
    ),
    (
        "doc",
        "[<path>|save|close|up|down|top|bottom] — View, save or close the live shared document panel",
    ),
    (
        "aside",
        "[on|off|model|status|clear|interval <secs>|<question>] — Live narrator & non-interrupting Q&A (`? <q>`)",
    ),
    (
        "tutorial",
        "[topic|off] — Start the interactive hands-on Typo Tutorial Coach (or exit with /tutorial off)",
    ),
    (
        "journal",
        "[now|on|off|10m|15m|model <p/m>|html] — Optional periodic & on-demand session summary + visual dashboard",
    ),
    (
        "sound",
        "[on|off|max|status] — Toggle subtle interface sounds (defaults on for macOS, off elsewhere)",
    ),
    ("changelog", "Show changelog entries"),
    ("hotkeys", "Show all keyboard shortcuts"),
    ("fork", "Create a new fork from a previous user message"),
    (
        "clone",
        "Duplicate the current session at the current position",
    ),
    ("trust", "Save project trust decision for future sessions"),
    ("login", "<provider|guest> — Connect a provider: account, key, address or local server"),
    ("logout", "Sign out: remove a provider's key or sign-in"),
    ("new", "Start a new session"),
    ("clear", "Clear conversation and start a new session"),
    ("compact", "Manually compact the session context"),
    ("resume", "Resume a different session"),
    (
        "reload",
        "Reload keybindings, extensions, skills, prompts, themes, agents, and context files",
    ),
    ("hooks", "List the configured hooks (see `typo guide hooks`)"),
    (
        "reload-app",
        "Hot-reload the Typo binary in-place while keeping running subagents alive",
    ),
    ("exit", "Exit typo"),
    ("context", "Show how full the conversation is"),
    ("skills", "Browse your skills"),
    ("extensions", "List loaded extensions and what they add"),
    ("cost", "Alias for /usage"),
    ("price", "Alias for /usage"),
    ("shortcuts", "Alias for /hotkeys"),
    ("keys", "Alias for /hotkeys"),
    ("quit", "Quit typo"),
    // FreePi account commands last: on equal match scores Pi's own commands rank first.
    ("free", "[on|off|<model>] — Switch between FreePi and your own provider for this session"),
    ("usage", "Show session usage and cost"),
    ("buy-credits", "Open FreePi credit top-up page and pack pricing"),
    ("dashboard", "Open FreePi account dashboard"),
    ("tos", "Show FreePi Terms of Service URL"),
    ("privacy-policy", "Show FreePi Privacy Policy URL"),
    ("close-other-session", "Release another active FreePi session lease"),
    ("invite", "Show your FreePi referral code and share link"),
    ("referrals", "Show FreePi referral counts and active bonuses"),
    ("redeem", "<code> — Redeem a FreePi credit or promo code"),
    ("feedback", "[triage [focus]|send <message>] — Triage session issues into a shareable doc or prevention skill"),
    #[cfg(feature = "self-build")]
    ("self-build", "[on|off|status|repo <path>] — Internal self-build mode: auto-fix failures & /feedback via Claude Code"),
    ("whats-new", "Show Typo's version and release notices"),
    ("update", "Install the latest Typo version"),
];

/// A completion source supplied by an embedding application. The editor owns
/// debouncing, selection, cancellation and applying the returned edits.
///
/// Extension-provided completion does not use this seam: it is delivered by the
/// JavaScript host through `Menu::update`'s `completion_query` RPC.
pub trait AutocompleteProvider: Send + Sync {
    fn trigger_characters(&self) -> Vec<String> {
        Vec::new()
    }
    fn should_trigger_file_completion(&self, _lines: &[String], _line: usize, _column: usize) -> bool {
        true
    }
    fn get_suggestions(
        &self,
        lines: &[String],
        line: usize,
        column: usize,
        force: bool,
    ) -> Result<Option<Value>, Error>;
    fn apply_completion(
        &self,
        lines: &[String],
        line: usize,
        column: usize,
        item: &Value,
        prefix: &str,
    ) -> Result<Value, Error>;
    /// Cancel the request currently in flight. Synchronous providers ignore
    /// this; it lets asynchronous providers release their work.
    fn cancel_current(&self) {}
    /// Whether a cancelled request still expects an abort notification.
    fn awaiting_abort(&self) -> bool {
        false
    }
    /// Verify that every interaction expected by a replay was consumed.
    #[allow(dead_code)]
    fn finish(&self) -> Result<(), String> {
        Ok(())
    }
}

#[derive(Default)]
pub struct Catalog {
    entries: Vec<(String, String)>,
    /// Commands that run the moment they are submitted, even mid-turn.
    immediate: Vec<String>,
    limit: usize,
    cwd: std::path::PathBuf,
    registry: Option<crate::catalog::ProviderRegistrations>,
    scoped: Vec<Value>,
    /// The provider in use: its model comes first when several share an id.
    provider: String,
    thinking: Vec<&'static str>,
    themes: Vec<(String, String)>,
    agents: Vec<(String, String)>,
    coordinators: Vec<(String, String)>,
    models: std::cell::OnceCell<Vec<Value>>,
    #[cfg(any(unix, windows))]
    login: std::cell::OnceCell<Vec<(String, String, String)>>,
}
impl Catalog {
    /// File completion alone, rooted at a test's own directory.
    #[cfg(test)]
    pub(crate) fn for_files(cwd: std::path::PathBuf) -> Self {
        Self { cwd, limit: 5, ..Self::default() }
    }

    /// The same, with one slash command to complete.
    #[cfg(test)]
    pub(crate) fn with_command(mut self, name: &str) -> Self {
        self.entries.push((name.into(), String::new()));
        self
    }

    pub fn load(agent: &Agent) -> Self {
        let private = agent.connection.as_ref().is_some_and(|c| c.provider == crate::freepi::PRIVATE_PROVIDER_ID);
        let shown = |name: &str| match name {
            "proof" => private || crate::timp::enabled(),
            "wallet" | "keeper" => crate::timp::enabled(),
            _ => true,
        };
        let mut entries: Vec<_> = BUILTINS
            .iter()
            .filter(|(n, _)| shown(n))
            .map(|&(n, d)| (n.to_string(), d.to_string()))
            .collect();
        let mut immediate: Vec<String> = entries.iter().map(|(n, _)| n.clone()).collect();
        entries.retain(|(n, _)| !ALIASES.contains(&n.as_str()));
        let freepi_dream = crate::freepi::dream::available(agent);
        if freepi_dream {
            entries.push(("dream".into(), "[status | apply | discard | --dry-run | --reset] — Review sessions in the background".into()));
        }
        if agent.connection.as_ref().is_some_and(|c| crate::freepi::is_freepi_provider(&c.provider))
            && crate::freepi::state().lock().is_ok_and(|s| s.latest_me.as_ref().is_some_and(|me| me.owner_unlimited))
        {
            entries.push(("gift".into(), "<credits|list> — Mint or list FreePi gift codes".into()));
            immediate.push("gift".into());
        }
        #[cfg(any(unix, windows))]
        if crate::interactive::freepi::byo_enabled() {
            for (name, description) in [
                ("connect", "Add your own API key in a masked field"),
                ("disconnect", "Remove a key added with /connect"),
            ] {
                entries.push((name.into(), description.into()));
                immediate.push(name.into());
            }
        }
        let commands = agent.commands();
        for source in ["prompt", "extension", "skill"] {
            if source == "skill" && !agent.settings.skill_commands {
                continue;
            }
            for cmd in commands.iter().filter(|cmd| cmd["source"] == source) {
                let Some(name) = cmd["name"].as_str() else {
                    continue;
                };
                if freepi_dream && name == "dream" && source == "prompt" { continue; }
                // A built-in command wins in the terminal; a template of its name is listed at start.
                if (source == "extension" || source == "prompt" && cmd["sourceInfo"]["source"] != "builtin")
                    && BUILTINS.iter().any(|(n, _)| *n == name && shown(n)) {
                    continue;
                }
                let info = &cmd["sourceInfo"];
                let mut description = cmd["description"].as_str().unwrap_or("").to_string();
                if let Some(origin) = info["source"].as_str().filter(|s| *s != "builtin") {
                    let scope = match info["scope"].as_str() {
                        Some("user") => "u",
                        Some("project") => "p",
                        _ => "t",
                    };
                    let origin = if origin.starts_with("npm:") {
                        format!(":{origin}")
                    } else {
                        String::new()
                    };
                    let tag = format!("[{scope}{origin}]");
                    description = if description.is_empty() { tag } else { format!("{tag} {description}") };
                }
                if source == "prompt"
                    && let Some(hint) = agent.prompt_resources.templates.argument_hints.get(name)
                {
                    description = if description.is_empty() {
                        hint.clone()
                    } else {
                        format!("{hint} — {description}")
                    };
                }
                if source == "extension" {
                    immediate.push(name.into());
                }
                entries.push((name.into(), description));
            }
        }
        Self {
            entries,
            immediate,
            limit: agent.settings.autocomplete_max_visible,
            cwd: agent.settings.shell.cwd.clone(),
            registry: Some(agent.prompt_resources.providers.clone()),
            thinking: crate::thinking::available(&agent.model_description()),
            #[cfg(any(unix, windows))]
            themes: crate::interactive::settings::completion_themes(agent),
            agents: agent
                .prompt_resources
                .agents
                .modes
                .iter()
                .map(|m| (m.name.clone(), m.description.clone()))
                .collect(),
            coordinators: agent
                .prompt_resources
                .coordinators
                .profiles
                .iter()
                .map(|p| (p.name.clone(), p.description.clone()))
                .collect(),
            scoped: agent.scope.iter().map(|m| m.model.clone()).collect(),
            provider: agent.connection.as_ref().map(|c| c.provider.clone()).unwrap_or_default(),
            ..Default::default()
        }
    }
}

/// Built-in commands whose argument completes to one word of a short list.
const ONE_WORD: &[&str] = &[
    "theme", "thinking", "permissions", "fast", "provider", "setup", "peers", "panel", "tasks",
    "subagents", "timp", "wallet", "agent", "mode",
];
/// [`ranked`] for a search by name, where Enter runs the selected row. Words first, as in
/// `--list-models`: scattered letters match half of a large catalog, so those rows are offered
/// only when no row holds the typed words, and are marked so Enter does not take one.
fn searched<T>(
    entries: impl IntoIterator<Item = T>,
    prefix: &str,
    search: impl Fn(&T) -> String,
    item: impl Fn(T) -> Value,
) -> Vec<Value> {
    let words = crate::fuzzy::tokens(prefix);
    let holds = |text: String| {
        let text = text.to_lowercase();
        words.iter().all(|word| {
            // `gpt5` is `gpt-5`, and `deep seek` is `DeepSeek`.
            let squeezed = crate::fuzzy::squeeze(word);
            text.contains(word.as_str())
                || !squeezed.is_empty() && text.split(' ').any(|part| crate::fuzzy::squeeze(part).contains(&squeezed))
        })
    };
    let rows = ranked(
        entries,
        prefix,
        &search,
        |entry| {
            let held = holds(search(&entry));
            let mut row = item(entry);
            if !held {
                row["look_alike"] = true.into();
            }
            row
        },
    );
    let (held, others): (Vec<_>, Vec<_>) = rows.into_iter().partition(|row| row["look_alike"] != true);
    if held.is_empty() { others } else { held }
}
fn ranked<T>(
    entries: impl IntoIterator<Item = T>,
    prefix: &str,
    search: impl Fn(&T) -> String,
    item: impl Fn(T) -> Value,
) -> Vec<Value> {
    crate::fuzzy::fuzzy_filter(entries, prefix, search).into_iter().map(item).collect()
}
impl Catalog {
    /// Upstream handles built-in and extension commands before it looks at
    /// whether the session is streaming, so they never join the steering
    /// queue. Prompt and skill templates do, so they are not listed here.
    pub(crate) fn immediate_command(&self, text: &str) -> bool {
        let trimmed = text.trim();
        if matches!(trimmed, "/debug" | "/q" | "/?") {
            return true;
        }
        let Some(rest) = trimmed.strip_prefix('/') else {
            return false;
        };
        let name = rest.split_whitespace().next().unwrap_or("");
        !name.is_empty() && self.immediate.iter().any(|command| command == name)
    }

    fn slash(&self, line: &str) -> Value {
        let Some(command) = line.trim_start().strip_prefix('/') else {
            return Value::Null;
        };
        if let Some((name, prefix)) = command.split_once(' ') {
            let items = match name {
                "jobs" => job_suggestions(prefix),
                "fast" if !prefix.is_empty() => ranked(
                    [
                        ("off", "Standard speed tier"),
                        ("fast", "Fast mode (Codex priority / Anthropic fast)"),
                        ("ultrafast", "Ultrafast mode (Codex Spark / priority)"),
                        ("priority", "Explicit priority service tier"),
                        ("flex", "Lower-cost flex tier"),
                        ("spark", "Codex Spark ultrafast alias"),
                    ],
                    prefix,
                    |(id, desc)| format!("{id} {desc}"),
                    |(id, desc)| object! {value: id, label: id, description: desc},
                ),
                "provider" | "setup" if !prefix.contains(' ') => ranked(
                    [
                        ("custom", "Add a provider by address or name"),
                        ("key", "Add or replace an API key"),
                        ("models", "Reload a provider's models"),
                        ("remove", "Remove a provider"),
                        ("account", "Sign in with an account"),
                        ("model", "Add a model ID manually"),
                        ("harnesses", "Manage external CLI harnesses"),
                    ],
                    prefix,
                    |(id, desc)| format!("{id} {desc}"),
                    |(id, desc)| object! {value: id, label: id, description: desc},
                ),
                "peers" if !prefix.is_empty() => ranked(
                    [
                        ("on", "Enable same-folder workspace peer bus"),
                        ("off", "Disable workspace peer bus"),
                        ("ui", "Open 3-pane task browser on Peers tab"),
                    ],
                    prefix,
                    |(id, desc)| format!("{id} {desc}"),
                    |(id, desc)| object! {value: id, label: id, description: desc},
                ),
                "timp" | "wallet" => ranked(
                    [
                        ("setup", "Install verifier (if needed), create/show Base wallet & QR code"),
                        ("status", "Show TIMP wallet, balances, verifier, and local proxy health"),
                        ("fund", "Show funding address and scannable QR code"),
                        ("reclaim", "Reclaim expired TIMP payment channels back to your wallet"),
                        ("withdraw", "Preview or withdraw USDC to a Base address (/timp withdraw 0x...)"),
                        ("qr", "Alias for /timp fund (render funding QR code)"),
                    ],
                    prefix,
                    |(id, desc)| format!("{id} {desc}"),
                    |(id, desc)| object! {value: id, label: id, description: desc},
                ),
                "agent" | "mode" if !prefix.is_empty() => ranked(
                    std::iter::once(("off".to_owned(), "Reset to default assistant mode".to_owned()))
                        .chain(self.agents.iter().cloned()),
                    prefix,
                    |(id, desc)| format!("{id} {desc}"),
                    |(id, desc)| object! {value: id.clone(), label: id, description: desc},
                ),
                "coordinator" if !prefix.is_empty() => ranked(
                    [
                        ("off".to_owned(), "Exit Coordinator Mode and restore previous model".to_owned()),
                        ("check".to_owned(), "Audit active/named coordinator profile with default model".to_owned()),
                        ("new".to_owned(), "Create a new saved coordinator profile".to_owned()),
                    ]
                    .into_iter()
                    .chain(self.coordinators.iter().cloned()),
                    prefix,
                    |(id, desc)| format!("{id} {desc}"),
                    |(id, desc)| object! {value: id.clone(), label: id, description: desc},
                ),
                "aside" if !prefix.is_empty() => ranked(
                    [
                        ("on", "Enable live Aside progress narrator during turns"),
                        ("off", "Turn the Aside narrator off and close its box"),
                        ("model", "Choose the small/cheap Aside model"),
                        ("status", "Summarize current progress immediately"),
                        ("clear", "Clear the Aside panel and Q&A history"),
                        ("interval", "Set auto-update interval in seconds (10-120)"),
                    ],
                    prefix,
                    |(id, desc)| format!("{id} {desc}"),
                    |(id, desc)| object! {value: id, label: id, description: desc},
                ),
                #[cfg(feature = "self-build")]
                "self-build" if !prefix.is_empty() => ranked(
                    [
                        ("on", "Enable internal self-build mode for failures and /feedback"),
                        ("off", "Disable internal self-build mode"),
                        ("status", "Show active self-build job and recent runs"),
                        ("repo", "Set path to the local Typo git repository"),
                    ],
                    prefix,
                    |(id, desc)| format!("{id} {desc}"),
                    |(id, desc)| object! {value: id, label: id, description: desc},
                ),
                "tasks" | "subagents" if !prefix.is_empty() => ranked(
                    [
                        ("all", "Show all agents and peers"),
                        ("running", "Show only active/running subagents"),
                        ("done", "Show completed/failed/aborted subagents"),
                        ("peers", "Show workspace peers"),
                    ],
                    prefix,
                    |(id, desc)| format!("{id} {desc}"),
                    |(id, desc)| object! {value: id, label: id, description: desc},
                ),
                "panel" => ranked(
                    crate::interactive::panel::Section::ALL.map(|s| (s.name().to_lowercase(), s.about())),
                    prefix,
                    |(id, desc)| format!("{id} {desc}"),
                    |(id, desc)| object! {value: id.as_str(), label: id.as_str(), description: desc},
                ),
                "permissions" => ranked(
                    crate::permissions::PERMISSION_ARGS,
                    prefix,
                    |(id, _)| id.to_string(),
                    |(id, desc)| object! {value: id, label: id, description: desc},
                ),
                "theme" if !prefix.contains('/') => ranked(
                    &self.themes,
                    prefix,
                    |(id, desc)| format!("{id} {desc}"),
                    |(id, desc)| object! {value: id.as_str(), label: id.as_str(), description: desc.as_str()},
                ),
                "thinking" => ranked(
                    &self.thinking,
                    prefix,
                    |v| v.to_string(),
                    |v| object! {value:*v,label:*v},
                ),
                "model" => {
                    let all = || {
                        self.models.get_or_init(|| {
                            self.registry
                                .as_ref()
                                .and_then(|r| crate::catalog::available(r).ok())
                                .unwrap_or_default()
                        })
                    };
                    let models = if self.scoped.is_empty() { all() } else { &self.scoped };
                    let pick = |models: &Vec<Value>| searched(
                        models,
                        prefix,
                        |m| {
                            let id = &m["id"];
                            let provider = &m["provider"];
                            format!(
                                "{id} {provider} {provider}/{id} {provider} {id} {}",
                                m["name"].as_str().unwrap_or("")
                            )
                        },
                        |m| object! {value:format!("{}/{}",m["provider"],m["id"]),label:m["id"].clone(),description:m["provider"].clone()},
                    );
                    let mut items = pick(models);
                    let typed = prefix.trim();
                    // The whole id, or provider/id, as typed. `/model` takes the first row.
                    let exact = |item: &Value| ["label", "value"].iter().any(|key| item[*key].as_str().is_some_and(|name| name.eq_ignore_ascii_case(typed)));
                    // The name after the vendor prefix, as typed: `v4` is `deepseek/v4`, not `v4-abliterated`.
                    let short = |item: &Value| item["label"].as_str().and_then(|id| id.rsplit_once('/')).is_some_and(|(_, name)| name.eq_ignore_ascii_case(typed));
                    // Like the picker: nothing among the favourites means look everywhere.
                    if !self.scoped.is_empty() && !items.iter().any(exact) {
                        let weak = items.iter().all(|item| item["look_alike"] == true);
                        let wider = pick(all());
                        if wider.iter().any(exact) || !items.iter().any(short) && wider.iter().any(short)
                            || weak && (items.is_empty() || wider.iter().any(|item| item["look_alike"] != true))
                        {
                            items = wider;
                        }
                    }
                    // Whole name, then short name; among equals, the provider in use.
                    items.sort_by_key(|item| (!exact(item), !short(item), !((exact(item) || short(item)) && item["description"] == self.provider.as_str())));
                    let trimmed = prefix.trim();
                    if trimmed.is_empty() || "add".starts_with(&trimmed.to_ascii_lowercase()) {
                        let add_item = object! {
                            value: "add",
                            label: "add",
                            description: "Add a custom model to a provider"
                        };
                        if trimmed.eq_ignore_ascii_case("add") {
                            items.insert(0, add_item);
                        } else {
                            items.push(add_item);
                        }
                    }
                    items
                }
                #[cfg(any(unix, windows))]
                "login" => {
                    let providers = self.login.get_or_init(|| {
                        let mut rows = self.registry
                            .as_ref()
                            .map(crate::interactive::auth::completion_rows)
                            .unwrap_or_default();
                        for (alias, name) in [("codex", "Codex"), ("chatgpt", "ChatGPT")] {
                            if !rows.iter().any(|(_, id, _)| id == alias) {
                                rows.push((alias.into(), alias.into(), format!("Sign in with {name}")));
                            }
                        }
                        if !rows.iter().any(|(_, id, _)| id == "guest") {
                            rows.push(("guest free-pi trial".into(), "guest".into(), "Start a FreePi guest trial".into()));
                        }
                        rows
                    });
                    // No row, or Enter would swap `claude` for a fuzzy match such as Cloudflare.
                    if prefix.trim().eq_ignore_ascii_case("claude") {
                        Vec::new()
                    } else {
                        searched(
                            providers,
                            prefix,
                            |v| v.0.clone(),
                            |v| object! {value:v.1.as_str(),label:v.1.as_str(),description:v.2.as_str()},
                        )
                    }
                }
                _ => Vec::new(),
            };
            return suggestions(prefix, items);
        }
        // A whole alias is what was meant; offering a look-alike would replace it.
        if command.contains('/') || ALIASES.contains(&command) {
            return Value::Null;
        }
        let mut ranked = Vec::new();
        let query = command.to_lowercase();
        for (index, (name, _)) in self.entries.iter().enumerate() {
            let bare = name.strip_prefix("skill:").unwrap_or(name).to_lowercase();
            let skill = name.starts_with("skill:");
            let guess = !bare.starts_with(&query) && !name.to_lowercase().starts_with(&query);
            if let Some(score) = score_word(&bare, &query) {
                ranked.push((skill, guess, false, score, index));
            } else if skill && let Some(score) = score_word(&name.to_lowercase(), &query) {
                ranked.push((skill, guess, true, score, index));
            }
            // Before any look-alike: `/ask` means permissions, not `tasks`.
            if query.len() >= 3 && OTHER_WORDS.iter().any(|(word, command)| command == name && word.starts_with(&query)) {
                ranked.retain(|entry| entry.4 != index);
                ranked.push((false, false, true, 0, index));
            }
        }
        // Typo's own commands always come before skills.
        ranked.sort_unstable();
        let items = ranked
            .into_iter()
            .map(|(.., i)| {
                let (n, d) = &self.entries[i];
                object! {value:n.as_str(),label:n.as_str(),description:d.as_str()}
            })
            .collect();
        suggestions(line.trim_start(), items)
    }
}
/// What people type for a command that has another name.
const OTHER_WORDS: [(&str, &str); 7] = [
    ("signout", "logout"), ("sign-out", "logout"), ("ask", "permissions"), ("approvals", "permissions"),
    ("key", "provider"), ("api-key", "provider"), ("add", "provider"),
];

fn job_suggestions(prefix: &str) -> Vec<Value> {
    let Some((verb, query)) = prefix.split_once(' ') else {
        return ranked(
            [
                ("list", "List background jobs"),
                ("output", "Read the latest lines from a job"),
                ("stop", "Stop a running job"),
                ("clear", "Remove finished jobs from the list"),
            ],
            prefix,
            |(id, _)| id.to_string(),
            |(id, desc)| object! {value:id, label:id, description:desc},
        );
    };
    if !matches!(verb, "output" | "log" | "stop") {
        return Vec::new();
    }
    let mut candidates = Vec::new();
    if verb == "stop" {
        candidates.push(("all".to_owned(), "Stop all running jobs".to_owned()));
    }
    for job in crate::background_shells::manager().list() {
        if verb != "stop" || job.status.is_running() {
            candidates.push((job.id, format!("{} · {}", job.status.label(),
                crate::interactive::strip_ansi_and_controls(&job.label, false))));
        }
    }
    ranked(candidates, query, |(id, label)| format!("{id} {label}"),
        |(id, description)| object! {value:format!("{verb} {id}"),label:id,description:description})
}

fn suggestions(prefix: &str, items: Vec<Value>) -> Value {
    if items.is_empty() {
        Value::Null
    } else {
        object! {prefix:prefix,items:items}
    }
}

struct FileLookup {
    receiver: Option<std::sync::mpsc::Receiver<Value>>,
    scheduled: Option<(std::path::PathBuf, String)>,
    due: std::time::Instant,
    cancel: Arc<std::sync::atomic::AtomicBool>,
    delegate: Option<u64>,
}
impl FileLookup {
    fn poll(&mut self) -> Option<Value> {
        if self.due <= std::time::Instant::now()
            && let Some((cwd, prefix)) = self.scheduled.take()
        {
            let (send, receiver) = std::sync::mpsc::channel();
            self.receiver = Some(receiver);
            let cancel = self.cancel.clone();
            std::thread::spawn(move || {
                let rows = paths::list(&cwd, &prefix, &cancel);
                let _ = send.send(suggestions(&prefix, rows));
            });
        }
        match self.receiver.as_ref()?.try_recv() {
            Ok(result) => Some(result),
            Err(std::sync::mpsc::TryRecvError::Disconnected) => Some(Value::Null),
            Err(std::sync::mpsc::TryRecvError::Empty) => None,
        }
    }
}
impl Drop for FileLookup {
    fn drop(&mut self) {
        self.cancel
            .store(true, std::sync::atomic::Ordering::Relaxed);
    }
}

pub struct Menu {
    result: Value,
    selected: usize,
    /// What was typed and the row the user moved onto with the arrows.
    chosen: Option<(String, String)>,
    last: Option<(String, String)>,
    request: Option<(Arc<Host>, u64)>,
    files: Vec<FileLookup>,
    generation: Option<u64>,
    served: u64,
    forced: bool,
    auto_apply: bool,
    provider: Option<Arc<dyn AutocompleteProvider>>,
    provider_triggers: Vec<String>,
    provider_due: u64,
    provider_request: Option<ProviderRequest>,
    provider_active: bool,
    clock: Clock,
}

struct ProviderRequest {
    lines: Vec<String>,
    line: usize,
    column: usize,
    force: bool,
}

enum Clock {
    Real(Instant),
    #[allow(dead_code)]
    Virtual(u64),
}

impl Clock {
    fn now(&self) -> u64 {
        match self {
            Self::Real(origin) => u64::try_from(origin.elapsed().as_millis()).unwrap_or(u64::MAX),
            Self::Virtual(now) => *now,
        }
    }
}
impl Default for Menu {
    fn default() -> Self {
        Self {
            result: Value::Null,
            selected: 0,
            chosen: None,
            last: None,
            request: None,
            files: Vec::new(),
            generation: None,
            served: 0,
            forced: false,
            auto_apply: false,
            provider: None,
            provider_triggers: Vec::new(),
            provider_due: 0,
            provider_request: None,
            provider_active: false,
            clock: Clock::Real(Instant::now()),
        }
    }
}
impl Drop for Menu {
    fn drop(&mut self) {
        self.cancel();
    }
}
impl Menu {
    fn cancel(&mut self) {
        if let Some((host, id)) = self.request.take() {
            host.cancel_completion(id);
        }
        let pending = self.provider_request.take().is_some();
        if (pending || self.provider_active)
            && let Some(provider) = &self.provider
        {
            provider.cancel_current();
        }
        self.provider_active = false;
        self.files.clear();
        self.result = Value::Null;
        self.served = 0;
        self.auto_apply = false;
    }
    pub fn pending(&self) -> bool {
        !self.files.is_empty() || self.provider_request.is_some()
    }

    pub fn set_provider(&mut self, provider: Arc<dyn AutocompleteProvider>) {
        self.cancel();
        self.provider_triggers = ["@", "#"]
            .into_iter()
            .map(str::to_owned)
            .collect();
        for character in provider.trigger_characters() {
            if character.chars().count() != 1
                || character == "/"
                || character.chars().next().is_some_and(char::is_whitespace)
                || self.provider_triggers.iter().any(|known| known == &character)
            {
                continue;
            }
            self.provider_triggers.push(character);
        }
        self.provider = Some(provider);
    }

    #[cfg(test)]
    pub fn clear_provider(&mut self) {
        self.cancel();
        self.provider = None;
        self.provider_triggers.clear();
    }

    pub fn has_provider(&self) -> bool {
        self.provider.is_some()
    }

    #[cfg(test)]
    pub fn set_virtual_clock(&mut self) {
        self.clock = Clock::Virtual(0);
    }

    #[cfg(test)]
    pub fn tick(&mut self, milliseconds: u64, data: &Value) -> Result<(), Error> {
        if let Clock::Virtual(now) = &mut self.clock {
            *now = now.saturating_add(milliseconds);
        }
        self.poll_provider(data)
    }

    fn poll_provider(&mut self, _data: &Value) -> Result<(), Error> {
        if self.provider_request.is_none() || self.clock.now() < self.provider_due {
            return Ok(());
        }
        let request = self.provider_request.take().unwrap();
        let Some(provider) = self.provider.clone() else {
            return Ok(());
        };
        self.provider_active = true;
        let result = provider.get_suggestions(
            &request.lines,
            request.line,
            request.column,
            request.force,
        )?;
        self.provider_active = result.is_none() && provider.awaiting_abort();
        let Some(result) = result.filter(|result| {
            result["items"].is_array() && !result["items"].is_empty()
        }) else {
            self.result = Value::Null;
            self.forced = false;
            self.auto_apply = false;
            return Ok(());
        };
        let prefix = result["prefix"].as_str().unwrap_or("");
        self.selected = result["items"]
            .members()
            .position(|item| item["value"].as_str() == Some(prefix))
            .or_else(|| {
                result["items"]
                    .members()
                    .position(|item| item["value"].as_str().is_some_and(|value| value.starts_with(prefix)))
            })
            .unwrap_or(0);
        self.result = result;
        self.forced = request.force;
        Ok(())
    }

    fn provider_request(
        &mut self,
        before: &str,
        after: &str,
        force: bool,
        debounce: u64,
    ) {
        let text = format!("{before}{after}");
        let line = before.bytes().filter(|byte| *byte == b'\n').count();
        let column = before
            .rsplit('\n')
            .next()
            .unwrap_or("")
            .encode_utf16()
            .count();
        self.provider_request = Some(ProviderRequest {
            lines: text.split('\n').map(str::to_owned).collect(),
            line,
            column,
            force,
        });
        self.provider_due = self.clock.now().saturating_add(debounce);
    }

    fn provider_token<'a>(&self, line: &'a str) -> (&'a str, bool) {
        let token = paths::prefix(line);
        let symbol = token.starts_with('@')
            || self
                .provider_triggers
                .iter()
                .any(|trigger| token.starts_with(trigger.as_str()));
        (token, symbol)
    }
    fn deliver(&mut self, result: Value, delegate: Option<u64>) -> Result<(), Error> {
        if let Some(token) = delegate {
            if let Some((host, id)) = &self.request {
                host.reply_completion_base(*id, token, result)?;
            }
        } else {
            let prefix = result["prefix"].as_str().unwrap_or("");
            self.selected = result["items"]
                .members()
                .position(|i| i["value"].as_str() == Some(prefix))
                .or_else(|| {
                    result["items"]
                        .members()
                        .position(|i| i["value"].as_str().is_some_and(|v| v.starts_with(prefix)))
                })
                .unwrap_or(0);
            self.result = result;
        }
        Ok(())
    }
    fn start_base(
        &mut self,
        catalog: &Catalog,
        before: &str,
        force: bool,
        delegate: Option<u64>,
    ) -> Result<(), Error> {
        let line = before.rsplit('\n').next().unwrap_or("");
        let prefix = paths::prefix(line);
        let at = prefix.starts_with('@');
        if !at && !force && line.trim_start().starts_with('/') {
            return self.deliver(catalog.slash(line), delegate);
        }
        let path_context = prefix.starts_with(['.', '"'])
            || prefix.contains('/')
            || (prefix.is_empty() && line.ends_with(paths::separator));
        if !at && !force && !path_context {
            return self.deliver(Value::Null, delegate);
        }
        let cancel = Arc::new(std::sync::atomic::AtomicBool::new(false));
        if !at {
            return self.deliver(
                suggestions(prefix, paths::list(&catalog.cwd, prefix, &cancel)),
                delegate,
            );
        }
        self.files.push(FileLookup {
            receiver: None,
            scheduled: Some((catalog.cwd.clone(), prefix.to_owned())),
            due: std::time::Instant::now() + std::time::Duration::from_millis(20),
            cancel,
            delegate,
        });
        Ok(())
    }
    fn poll(&mut self, catalog: &Catalog, data: &Value) -> Result<(), Error> {
        if let Some((_, id)) = &self.request {
            let id = *id;
            if data["baseRequest"].as_u64() == Some(id) {
                for delegate in data["delegates"].members() {
                    if let Some(token) = delegate["token"].as_u64().filter(|n| *n > self.served) {
                        self.start_base(
                            catalog,
                            delegate["before"].as_str().unwrap_or(""),
                            delegate["force"] == true,
                            Some(token),
                        )?;
                        self.served = token;
                    }
                }
            }
            if data["completion"]["id"].as_u64() == Some(id) && self.result.is_null() {
                self.result = data["completion"].clone();
                self.selected = self.result["selected"].as_usize().unwrap_or(0);
            }
        }
        for index in (0..self.files.len()).rev() {
            if let Some(result) = self.files[index].poll() {
                let job = self.files.swap_remove(index);
                self.deliver(result, job.delegate)?;
            }
        }
        Ok(())
    }
    pub fn update(
        &mut self,
        catalog: &Catalog,
        before: &str,
        after: &str,
        explicit: bool,
        data: &Value,
        host: Option<&Arc<Host>>,
    ) -> Result<(), Error> {
        if catalog.limit == 0 && self.provider.is_none() {
            return Ok(());
        }
        // Tab on an empty prompt would otherwise insert whatever file sorts first.
        if explicit && before.trim().is_empty() && after.trim().is_empty() {
            self.cancel();
            return Ok(());
        }
        let generation = data["completionGeneration"].as_u64();
        if self.generation != generation {
            self.cancel();
            self.last = None;
            self.generation = generation;
        }
        if self.provider.is_some() {
            if !explicit
                && self
                    .last
                    .as_ref()
                    .is_some_and(|(a, b)| a == before && b == after)
            {
                return self.poll_provider(data);
            }
            let was_visible = self.visible();
            let force = if explicit {
                let slash = !before.contains('\n') && before.trim_start().starts_with('/');
                !slash || before.trim_start().contains(' ')
            } else {
                self.forced && self.visible()
            };
            self.cancel();
            self.forced = force;
            self.auto_apply = force && explicit;
            self.last = Some((before.into(), after.into()));
            let line = before.rsplit('\n').next().unwrap_or("");
            let slash = !before.contains('\n') && line.trim_start().starts_with('/');
            let (token, symbol) = self.provider_token(line);
            if !force && !slash && !symbol && !was_visible {
                return Ok(());
            }
            if force {
                let lines: Vec<String> =
                    format!("{before}{after}").split('\n').map(str::to_owned).collect();
                let row = before.bytes().filter(|byte| *byte == b'\n').count();
                let column = line.encode_utf16().count();
                if let Some(provider) = self.provider.clone()
                    && !provider.should_trigger_file_completion(&lines, row, column)
                {
                    return Ok(());
                }
            }
            let debounce = if !force && !explicit && (symbol || token.starts_with('@')) {
                20
            } else {
                0
            };
            self.provider_request(before, after, force, debounce);
            return Ok(());
        }
        if !explicit
            && self
                .last
                .as_ref()
                .is_some_and(|(a, b)| a == before && b == after)
        {
            return self.poll(catalog, data);
        }
        let force = if explicit {
            let slash = !before.contains('\n') && before.trim_start().starts_with('/');
            !slash || before.trim_start().contains(' ')
        } else {
            self.forced && self.visible()
        };
        self.cancel();
        self.forced = force;
        self.auto_apply = force && explicit;
        self.last = Some((before.into(), after.into()));
        let line = before.rsplit('\n').next().unwrap_or("");
        let slash = !before.contains('\n') && line.trim_start().starts_with('/');
        let token = paths::prefix(line);
        let trigger = token.starts_with('@')
            || data["completionTriggers"]
                .members()
                .filter_map(Value::as_str)
                .any(|s| token.starts_with(s));
        if !force && !slash && !trigger {
            return Ok(());
        }
        let extension_arg = slash
            && line.trim_start().split_once(' ').is_some_and(|(cmd, _)| {
                data["completionArguments"]
                    .members()
                    .any(|name| name == &cmd[1..])
            });
        if let Some(host) = host.filter(|_| data["completionTriggers"].is_array() || extension_arg)
        {
            let text = format!("{before}{after}");
            let id=host.completion_query(object!{op:"completion_query",lines:text.split('\n').collect::<Vec<_>>(),cursorLine:before.bytes().filter(|b|*b==b'\n').count(),cursorCol:line.encode_utf16().count(),force:force,explicit:explicit})?;
            self.request = Some((host.clone(), id));
        } else {
            self.start_base(catalog, before, force, None)?;
        }
        Ok(())
    }
    pub fn should_apply(&self) -> bool {
        self.auto_apply && self.result["items"].len() == 1
    }
    /// Whether Enter on this completion also submits the draft, given the
    /// draft before the cursor: it does for a slash command's name or argument
    /// in a one-line draft. A path also begins with `/`, and so may a message.
    pub fn submit_after_apply(&self, before: &str) -> bool {
        let line = before.trim_start();
        let (Some(prefix), Some(command)) = (self.result["prefix"].as_str(), line.strip_prefix('/'))
        else {
            return false;
        };
        !before.contains('\n')
            && (line == prefix.trim_start()
                || command.split_once(' ').is_some_and(|(name, argument)| {
                    !name.contains('/') && !prefix.starts_with('@') && argument == prefix
                }))
    }
    pub fn visible(&self) -> bool {
        !self.result["items"].is_empty()
    }
    pub fn dismiss(&mut self) {
        self.cancel();
        self.forced = false;
    }
    pub fn navigate(&mut self, up: bool) {
        let n = self.result["items"].len();
        self.selected = (self.selected + if up { n - 1 } else { 1 }) % n;
        let prefix = self.result["prefix"].as_str().unwrap_or("").to_owned();
        self.chosen = self.result["items"][self.selected]["value"].as_str().map(|value| (prefix, value.to_owned()));
    }
    /// The selected row is only a look-alike of what was typed and the arrows were not used to
    /// pick it, so Enter must send the typed text instead.
    pub(crate) fn guesses(&self, before: &str) -> bool {
        let prefix = self.result["prefix"].as_str().unwrap_or("");
        let value = self.result["items"][self.selected]["value"].as_str().unwrap_or("");
        if self.chosen.as_ref().is_some_and(|(p, v)| p == prefix && v == value) {
            return false;
        }
        let line = before.trim_start();
        let command = line.strip_prefix('/').and_then(|line| line.split_once(' ')).filter(|&(_, argument)| argument == prefix).map(|(name, _)| name);
        // `/model` and `/login` are searches: any row that holds the typed words will do.
        if matches!(command, Some("model" | "login")) {
            return self.result["items"][self.selected]["look_alike"] == true;
        }
        let (typed, value) = match prefix.strip_prefix('/') {
            Some(name) if !name.contains([' ', '/']) && line == prefix => (name, value),
            // Settings and subcommands named by one word.
            _ if command.is_some_and(|c| ONE_WORD.contains(&c)) => (prefix, value),
            _ => return false,
        };
        let (typed, value) = (typed.to_lowercase(), value.to_lowercase());
        !value.starts_with(&typed) && !value.strip_prefix("skill:").is_some_and(|v| v.starts_with(&typed))
    }
    pub fn apply(
        &mut self,
        _: &Catalog,
        before: &mut String,
        after: &mut String,
    ) -> Result<(), Error> {
        if let Some(provider) = self.provider.clone() {
            let prefix = self.result["prefix"].as_str().unwrap_or("").to_owned();
            let item = self.result["items"][self.selected].clone();
            let text = format!("{before}{after}");
            let lines: Vec<String> = text.split('\n').map(str::to_owned).collect();
            let line = before.bytes().filter(|byte| *byte == b'\n').count();
            let column = before
                .rsplit('\n')
                .next()
                .unwrap_or("")
                .encode_utf16()
                .count();
            let result = provider.apply_completion(&lines, line, column, &item, &prefix)?;
            if let (Some(line), Some(col)) = (
                result["cursorLine"].as_usize(),
                result["cursorCol"].as_usize(),
            ) {
                let lines: Vec<_> = result["lines"]
                    .members()
                    .filter_map(Value::as_str)
                    .collect();
                if let Some(current) = lines.get(line) {
                    let mut units = 0;
                    let offset = current
                        .char_indices()
                        .find(|(_, character)| {
                            units += character.len_utf16();
                            units > col
                        })
                        .map_or(current.len(), |(index, _)| index);
                    *before = lines[..line]
                        .iter()
                        .copied()
                        .chain([&current[..offset]])
                        .collect::<Vec<_>>()
                        .join("\n");
                    *after = [&current[offset..]]
                        .into_iter()
                        .chain(lines[line + 1..].iter().copied())
                        .collect::<Vec<_>>()
                        .join("\n");
                }
            }
        } else if let Some((host, id)) = &self.request {
            let result = host.apply_completion(*id, self.selected)?;
            if let (Some(line), Some(col)) = (
                result["cursorLine"].as_usize(),
                result["cursorCol"].as_usize(),
            ) {
                let lines: Vec<_> = result["lines"]
                    .members()
                    .filter_map(Value::as_str)
                    .collect();
                if let Some(current) = lines.get(line) {
                    let mut units = 0;
                    let offset = current
                        .char_indices()
                        .find(|(_, c)| {
                            units += c.len_utf16();
                            units > col
                        })
                        .map_or(current.len(), |(i, _)| i);
                    *before = lines[..line]
                        .iter()
                        .copied()
                        .chain([&current[..offset]])
                        .collect::<Vec<_>>()
                        .join("\n");
                    *after = [&current[offset..]]
                        .into_iter()
                        .chain(lines[line + 1..].iter().copied())
                        .collect::<Vec<_>>()
                        .join("\n");
                }
            }
        } else {
            let prefix = self.result["prefix"].as_str().unwrap_or("");
            let item = &self.result["items"][self.selected];
            let value = item["value"].as_str().unwrap_or("");
            if !before.ends_with(prefix) {
                return Ok(());
            }
            before.truncate(before.len() - prefix.len());
            if (prefix.starts_with('"') || prefix.starts_with("@\""))
                && value.ends_with('"')
                && after.starts_with('"')
            {
                after.remove(0);
            }
            let slash = prefix.starts_with('/')
                && before.rsplit('\n').next().unwrap_or("").trim().is_empty()
                && !prefix[1..].contains('/')
                // An absolute path already has its slash.
                && !value.starts_with('/');
            let directory = item["label"].as_str().is_some_and(|s| s.ends_with('/'));
            if slash {
                before.push('/');
            }
            before.push_str(value);
            if slash || prefix.starts_with('@') && !directory {
                before.push(' ');
            }
            if directory && value.ends_with('"') {
                before.pop();
                after.insert(0, '"');
            }
        }
        self.last = Some((before.clone(), after.clone()));
        Ok(())
    }
    pub fn rows(&self, catalog: &Catalog, width: usize, height: usize) -> Vec<String> {
        let items = &self.result["items"];
        let limit = if catalog.limit == 0 { 5 } else { catalog.limit };
        let mut count = limit.min(height.saturating_sub(3)).min(items.len());
        // Rule 11: say how many there are when they do not all fit.
        let more = count < items.len();
        if more {
            count = count.min(height.saturating_sub(4)).max(1);
        }
        let start = self
            .selected
            .saturating_sub(count / 2)
            .min(items.len() - count);
        // Descriptions start in one column, just past the longest name shown.
        let label_width = items
            .members()
            .skip(start)
            .take(count)
            .map(|item| item["label"].as_str().unwrap_or("").width())
            .max()
            .unwrap_or(0)
            .min(30);
        items
            .members()
            .enumerate()
            .skip(start)
            .take(count)
            .map(|(index, item)| {
                let selected = index == self.selected;
                let pointer = if selected { "→ " } else { "  " };
                let label = item["label"]
                    .as_str()
                    .unwrap_or("")
                    .replace(char::is_control, " ");
                let description = item["description"]
                    .as_str()
                    .unwrap_or("")
                    .replace(char::is_control, " ");
                let raw = if description.is_empty() {
                    format!("{pointer}{label}")
                } else {
                    format!("{pointer}{}  {description}", crate::session_picker::column(&label, label_width))
                };
                let mut clipped = crate::session_picker::clipped_ellipsis(&raw, width.saturating_sub(1));
                if selected {
                    let used = UnicodeWidthStr::width(clipped.as_str());
                    clipped.push_str(&" ".repeat(width.saturating_sub(1 + used)));
                }
                if selected {
                    crate::canvas::selected_row(&clipped)
                } else if !description.is_empty() {
                    let prefix = format!("{pointer}{}", crate::session_picker::column(&label, label_width));
                    if let Some(rest) = clipped.strip_prefix(&prefix) {
                        format!("{prefix}{}", crate::canvas::dim(rest))
                    } else {
                        clipped
                    }
                } else {
                    clipped
                }
            })
            .chain(more.then(|| crate::canvas::dim(&format!("  ({}/{})", self.selected + 1, items.len()))))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use json::object;
    use std::path::Path;
    use std::time::{Duration, Instant};

    #[test]
    fn enter_never_runs_a_command_that_was_only_guessed() {
        let mut catalog = Catalog::default();
        catalog.limit = 5;
        catalog.immediate.clear();
        catalog.entries = vec![
            ("theme".into(), String::new()),
            ("skill:migrate-thematic".into(), String::new()),
            ("skill:haiku".into(), String::new()),
        ];
        let mut menu = Menu::default();
        for (typed, guessed) in [("/th", false), ("/theme", false), ("/haiku", false), ("/thema", true), ("/mgrt", true)] {
            menu.update(&catalog, typed, "", false, &Value::Null, None).unwrap();
            assert_eq!(menu.guesses(typed), guessed, "{typed}: {}", menu.result);
        }
        // A row picked with the arrows is not a pick for something typed later.
        menu.update(&catalog, "/the", "", false, &Value::Null, None).unwrap();
        menu.navigate(false);
        while menu.result["items"][menu.selected]["value"] != "theme" {
            menu.navigate(false);
        }
        menu.dismiss();
        menu.update(&catalog, "/thema", "", false, &Value::Null, None).unwrap();
        assert!(menu.guesses("/thema"), "{}", menu.result);
        // A built-in comes before a skill that also matches.
        menu.update(&catalog, "/the", "", false, &Value::Null, None).unwrap();
        assert_eq!(menu.result["items"][0]["value"], "theme");
    }

    #[test]
    fn theme_completion_offers_the_loaded_themes_in_their_order() {
        let theme = |name: &str| (name.to_owned(), "Custom theme".to_owned());
        let catalog = Catalog { limit: 5, themes: vec![theme("projtheme"), theme("obsidian")], ..Catalog::default() };
        assert_eq!(catalog.slash("/theme ")["items"][0]["value"], "projtheme");
        assert_eq!(catalog.slash("/theme proj")["items"][0]["value"], "projtheme");
    }

    #[test]
    fn a_whole_model_id_comes_before_its_look_alikes() {
        let model = |provider: &str, id: &str| object! {provider: provider, id: id};
        let catalog = Catalog {
            limit: 5,
            provider: "boundless".into(),
            models: std::cell::OnceCell::from(vec![
                model("boundless", "deepseek/flash-abliterated"),
                model("openrouter", "deepseek/flash"),
                model("boundless", "deepseek/flash"),
            ]),
            ..Catalog::default()
        };
        let rows = catalog.slash("/model deepseek/flash");
        assert_eq!(rows["items"][0]["value"], "boundless/deepseek/flash", "{rows}");
        assert_eq!(rows["items"][1]["value"], "openrouter/deepseek/flash", "{rows}");
    }

    #[test]
    fn a_short_model_name_comes_before_its_look_alikes() {
        let model = |provider: &str, id: &str| object! {provider: provider, id: id};
        let mut catalog = Catalog {
            limit: 5,
            provider: "boundless".into(),
            models: std::cell::OnceCell::from(vec![
                model("boundless", "flash-abliterated"),
                model("openrouter", "deepseek/flash"),
                model("boundless", "deepseek/flash"),
                model("openrouter", "a/b/pro"),
                model("boundless", "pro-max"),
            ]),
            ..Catalog::default()
        };
        let rows = catalog.slash("/model flash");
        assert_eq!(rows["items"][0]["value"], "boundless/deepseek/flash", "{rows}");
        assert_eq!(rows["items"][1]["value"], "openrouter/deepseek/flash", "{rows}");
        assert_eq!(catalog.slash("/model pro")["items"][0]["value"], "openrouter/a/b/pro");
        // A favourite look-alike does not hide the model with that name.
        catalog.scoped = vec![model("boundless", "flash-abliterated")];
        assert_eq!(catalog.slash("/model flash")["items"][0]["value"], "boundless/deepseek/flash");
    }

    #[test]
    fn enter_never_picks_a_look_alike_argument() {
        let mut catalog = Catalog::default();
        catalog.limit = 5;
        let model = |provider: &str, id: &str, name: &str| object! {provider: provider, id: id, name: name};
        catalog.models.set(vec![
            model("openrouter", "moonshotai/kimi-k2", "MoonshotAI: Kimi K2"),
            model("openrouter", "anthropic/claude-sonnet-5", "Anthropic: Claude Sonnet 5"),
            model("openrouter", "nousresearch/hermes-3-llama-3.1-405b", "Nous: Hermes 3 405B Instruct, a mighty open one"),
        ]).unwrap();
        for (typed, guessed) in [
            ("/model kimi", false),
            ("/model sonnet 5", false),
            ("/model sonnet5", false),
            ("/model openrouter/moonshotai/kimi-k2", false),
            ("/model my typo", true),
            ("/model nosuch/nothing", true),
            ("/model mnshtkm", true),
            ("/provider rem", false),
            ("/provider open", true),
        ] {
            let mut menu = Menu::default();
            menu.update(&catalog, typed, "", false, &Value::Null, None).unwrap();
            // No rows is as good: Enter then sends what was typed.
            assert!(!menu.visible() || menu.guesses(typed) == guessed, "{typed}: {}", menu.result);
        }
    }

    #[test]
    fn tab_on_an_empty_prompt_inserts_nothing_and_git_needs_typing() {
        let dir = std::env::temp_dir().join(format!("typo-tab-{}", std::process::id()));
        std::fs::create_dir_all(dir.join(".git")).unwrap();
        let mut catalog = Catalog::default();
        catalog.cwd = dir.clone();
        catalog.limit = 5;
        let mut menu = Menu::default();
        menu.update(&catalog, "", "", true, &Value::Null, None).unwrap();
        assert!(!menu.visible(), "{}", menu.result);
        for typed in ["ls ", "./", "."] {
            assert!(!suite_suggestions(&dir, &[typed], 0, typed.len(), true).to_string().contains(".git"));
        }
        assert!(suite_suggestions(&dir, &[".g"], 0, 2, true).to_string().contains(".git/"));
        std::fs::remove_dir_all(dir).unwrap();
    }

    fn utf16_prefix(text: &str, columns: usize) -> String {
        let mut units = 0;
        for (offset, character) in text.char_indices() {
            let next = units + character.len_utf16();
            if next > columns {
                return text[..offset].to_owned();
            }
            units = next;
            if units == columns {
                return text[..offset + character.len_utf8()].to_owned();
            }
        }
        text.to_owned()
    }

    fn suite_suggestions(
        cwd: &Path,
        lines: &[&str],
        cursor_line: usize,
        cursor_col: usize,
        force: bool,
    ) -> Value {
        let line = lines.get(cursor_line).copied().unwrap_or("");
        let before = utf16_prefix(line, cursor_col);
        let mut catalog = Catalog::default();
        catalog.cwd = cwd.to_owned();
        let mut menu = Menu::default();
        menu.start_base(&catalog, &before, force, None).unwrap();
        let deadline = Instant::now() + Duration::from_secs(10);
        while menu.pending() {
            menu.poll(&catalog, &Value::Null).unwrap();
            if Instant::now() > deadline {
                panic!("completion lookup timed out");
            }
            std::thread::sleep(Duration::from_millis(1));
        }
        menu.poll(&catalog, &Value::Null).unwrap();
        menu.result.clone()
    }

    fn suite_apply(
        lines: &[&str],
        cursor_line: usize,
        cursor_col: usize,
        item: &Value,
        prefix: &str,
    ) -> Value {
        let line = lines.get(cursor_line).copied().unwrap_or("");
        let mut before = utf16_prefix(line, cursor_col);
        let mut after = line[before.len()..].to_owned();
        let catalog = Catalog::default();
        let mut menu = Menu::default();
        menu.result = object! {prefix:prefix,items:[item.clone()]};
        menu.selected = 0;
        menu.apply(&catalog, &mut before, &mut after).unwrap();
        let mut updated = lines
            .iter()
            .map(|line| (*line).to_owned())
            .collect::<Vec<_>>();
        if let Some(current) = updated.get_mut(cursor_line) {
            *current = format!("{before}{after}");
        }
        object! {
            lines: updated,
            cursorLine: cursor_line,
            cursorCol: before.encode_utf16().count(),
        }
    }

    #[test]
    fn completing_an_absolute_directory_on_a_later_line_keeps_one_slash() {
        let item = object! {value: "/usr/", label: "usr/"};
        let result = suite_apply(&["see", "/us"], 1, 3, &item, "/us");
        assert_eq!(result["lines"][1], "/usr/");
        // A command name still gets its slash.
        let item = object! {value: "model", label: "model"};
        let result = suite_apply(&["/mo"], 0, 3, &item, "/mo");
        assert_eq!(result["lines"][0], "/model ");
    }

    #[test]
    #[ignore = "driven by tests/reference/editor-autocomplete-suite.py"]
    fn upstream_suite_adapter() {
        let call = json::parse(&std::env::var("PI_COMPLETION_CASE").unwrap()).unwrap();
        let args = &call["args"];
        let result = match call["op"].as_str().unwrap() {
            "getSuggestions" => {
                let cwd = Path::new(args[0].as_str().unwrap());
                let lines = args[1]
                    .members()
                    .map(|line| line.as_str().unwrap())
                    .collect::<Vec<_>>();
                suite_suggestions(
                    cwd,
                    &lines,
                    args[2].as_usize().unwrap(),
                    args[3].as_usize().unwrap(),
                    args[4].as_bool().unwrap_or(false),
                )
            }
            "applyCompletion" => {
                let lines = args[0]
                    .members()
                    .map(|line| line.as_str().unwrap())
                    .collect::<Vec<_>>();
                suite_apply(
                    &lines,
                    args[1].as_usize().unwrap(),
                    args[2].as_usize().unwrap(),
                    &args[3],
                    args[4].as_str().unwrap(),
                )
            }
            operation => panic!("unsupported upstream operation {operation}"),
        };
        println!("COMPLETION {}", result.dump());
    }

    #[test]
    fn other_words_find_the_command_they_mean() {
        let catalog = ["tasks", "permissions", "logout", "resume"]
            .into_iter()
            .fold(Catalog::for_files("/tmp".into()), |catalog, name| catalog.with_command(name));
        for (typed, command) in [("/sign", "logout"), ("/ask", "permissions"), ("/res", "resume")] {
            let mut menu = Menu::default();
            menu.start_base(&catalog, typed, false, None).unwrap();
            assert_eq!(menu.result["items"][0]["value"], command, "{typed}: {}", menu.result.dump());
        }
    }

    #[test]
    fn jobs_completion_lists_finished_cleanup_and_running_controls() {
        let catalog = Catalog::default();
        let all = catalog.slash("/jobs ");
        for command in ["list", "output", "stop", "clear"] {
            assert!(all["items"].members().any(|row| row["value"] == command), "{command}");
        }
        let stops = catalog.slash("/jobs stop ");
        assert!(stops["items"].members().any(|row| row["value"] == "stop all"));
    }

    #[test]
    fn ranked_splits_slash_queries_into_independent_tokens() {
        let rows = ranked(
            ["gpt-5.5 openai-codex", "unrelated"],
            "gpt-5.5/openai-codex",
            |text| (*text).to_owned(),
            |text| Value::String(text.into()),
        );
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].as_str(), Some("gpt-5.5 openai-codex"));
    }
}
