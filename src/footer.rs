//! Built-in interactive footer: working directory, git branch,
//! token totals, cost, context usage, and the selected model.
//!
//! Pi renders this as `FooterComponent` below the editor. The extension host
//! owns the replacement footer and extension status strings; this module only
//! supplies the built-in lines when no custom footer is registered.
use crate::interactive::markdown::Markdown;
use json::JsonValue as Value;
use std::path::{Component, Path, PathBuf};

#[derive(Default, Clone)]
struct Totals {
    input: u64,
    output: u64,
    cache_read: u64,
    cache_write: u64,
    cost: f64,
    /// TIMP answers of unknown cost.
    timp_unknown: i64,
}

impl Totals {
    fn add(&mut self, usage: &Value) {
        let token = |name: &str| usage[name].as_u64().unwrap_or(0);
        self.input = self.input.saturating_add(token("input"));
        self.output = self.output.saturating_add(token("output"));
        self.cache_read = self.cache_read.saturating_add(token("cacheRead"));
        self.cache_write = self.cache_write.saturating_add(token("cacheWrite"));
        self.cost += usage["cost"]["total"].as_f64().unwrap_or(0.);
        self.timp_unknown += crate::timp::unknown(usage);
    }

    fn merge(&mut self, other: &Self) {
        self.input = self.input.saturating_add(other.input);
        self.output = self.output.saturating_add(other.output);
        self.cache_read = self.cache_read.saturating_add(other.cache_read);
        self.cache_write = self.cache_write.saturating_add(other.cache_write);
        self.cost += other.cost;
        self.timp_unknown += other.timp_unknown;
    }
}

/// What this turn added since the footer was built; the session is not readable while it runs.
#[derive(Default, Clone)]
struct Live {
    totals: Totals,
    /// Cost accrued by the currently active model during this live turn.
    model_cost: f64,
    /// The newest reply's context size and cache hit rate.
    context: Option<u64>,
    cache_hit: Option<f64>,
    timp_charge: Option<u64>,
}
static LIVE: std::sync::LazyLock<std::sync::Mutex<Live>> = std::sync::LazyLock::new(std::sync::Mutex::default);

/// Keep the footer's cost and context current while a turn runs.
pub(crate) fn observe(event: &Value) {
    if event["type"] == "entry_appended" && event["entry"]["type"] == "usage" {
        LIVE.lock().unwrap_or_else(|e| e.into_inner()).totals.add(&event["entry"]["usage"]);
    }
    let message = &event["message"];
    if event["type"] != "message_end" || !message["usage"].is_object() {
        return;
    }
    let usage = &message["usage"];
    let mut live = LIVE.lock().unwrap_or_else(|e| e.into_inner());
    live.totals.add(usage);
    if message["role"] == "assistant" {
        live.model_cost += usage["cost"]["total"].as_f64().unwrap_or(0.);
        live.cache_hit = cache_hit(usage);
        live.timp_charge = usage["timpCharge"].as_u64().or(live.timp_charge);
        live.context = usage["totalTokens"].as_u64().filter(|n| *n > 0).or(live.context);
    }
}

fn cache_hit(usage: &Value) -> Option<f64> {
    let token = |name: &str| usage[name].as_u64().unwrap_or(0);
    let read = token("cacheRead");
    let prompt = token("input").saturating_add(read).saturating_add(token("cacheWrite"));
    (prompt > 0).then_some(read as f64 / prompt as f64 * 100.)
}

#[derive(Clone)]
struct Model {
    provider: String,
    id: String,
    reasoning: bool,
    thinking: Option<String>,
}

#[derive(Default, Clone)]
struct Git {
    paths: Option<GitPaths>,
    branch: Option<String>,
}

#[derive(Clone)]
struct GitPaths {
    repo: PathBuf,
    head: PathBuf,
}

/// What the footer can say about the selected model's cost before anything is spent.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Price {
    #[default]
    Free,
    Paid,
    /// The provider charges, but nothing says how much this model costs.
    Unknown,
}

impl Price {
    fn of(descriptor: &json::JsonValue, provider: &str, id: &str) -> Self {
        let paid = |model: &json::JsonValue| {
            ["input", "output"].iter().any(|key| model["cost"][*key].as_f64().unwrap_or(0.) > 0.)
        };
        if crate::freepi::is_freepi_provider(provider) {
            // FreePi counts credits, which have their own place in the footer.
            Self::Free
        } else if paid(descriptor) {
            Self::Paid
        } else if crate::catalog::provider(provider)
            .is_some_and(|models| !models.contains_key(id) && models.values().any(paid))
            && !id.ends_with(":free")
        {
            Self::Unknown
        } else {
            Self::Free
        }
    }
}

/// Whether nothing says what `model` (`provider/id`) costs, though its provider charges.
pub(crate) fn price_unknown(model: &str) -> bool {
    model
        .split_once('/')
        .is_some_and(|(provider, id)| Price::of(&json::JsonValue::Null, provider, id) == Price::Unknown)
}

/// `Answer $0.000412 · Total $0.001 + 1 unknown · Balance $4.98 + $0.02 deposited USDC`
fn timp_stats(answer: Option<u64>, total: f64, unknown: i64, balance: Option<crate::timp_proxy::Balance>, problem: bool) -> String {
    use crate::timp::format_usdc;
    let mut parts = Vec::new();
    if let Some(answer) = answer {
        parts.push(format!("Answer ${}", format_usdc(answer)));
    }
    let unknown = if unknown > 0 { format!(" + {unknown} unknown") } else { String::new() };
    parts.push(format!("Total ${}{unknown}", format_usdc((total * 1e6).round() as u64)));
    if let Some(balance) = balance {
        let locked = if balance.locked > 0 { format!(" + ${} deposited", format_usdc(balance.locked)) } else { String::new() };
        parts.push(format!("Balance ${}{locked}", format_usdc(balance.free)));
    }
    let mut text = format!("{} USDC", parts.join(" · "));
    if problem {
        text.push_str(" · not ready, see /timp");
    }
    text
}

/// Why a spending limit cannot apply to this model, and whether a charge could still be
/// reported for it (a router with no listed price). `None` when it is billed per token.
pub(crate) fn not_billed(
    connection: &crate::connection::Connection,
    registry: &crate::catalog::ProviderRegistrations,
) -> Option<(String, bool)> {
    let (provider, id) = (connection.provider.as_str(), clean(&connection.model));
    if crate::freepi::is_freepi_provider(provider) {
        return Some(("FreePi models are not billed per token".into(), false));
    }
    if crate::claude_code::is(provider) && crate::claude_code::billed() {
        return None;
    }
    if using_subscription(provider, registry) {
        return Some((format!("{id} is used through a subscription"), false));
    }
    match Price::of(&connection.descriptor, provider, &connection.model) {
        Price::Paid => None,
        Price::Unknown => Some((format!("Typo does not know the price of {id}"), true)),
        Price::Free => Some((format!("{id} costs nothing per token"), true)),
    }
}

#[derive(Clone)]
pub(crate) struct Footer {
    cwd: PathBuf,
    home: Option<PathBuf>,
    git: Git,
    /// What the conversation is about, on one short line: shown above the message box.
    title: Option<String>,
    totals: Totals,
    /// Session cost attributed to the currently selected model.
    model_cost: f64,
    /// Session cost attributed to earlier/other models (or subagents/compaction).
    other_model_cost: f64,
    /// What TIMP charged for the newest answer, in micro-USDC.
    timp_charge: Option<u64>,
    latest_cache_hit: Option<f64>,
    context_available: bool,
    context_percent: Option<f64>,
    context_window: u64,
    auto_compact: bool,
    model: Option<Model>,
    routed: Option<Model>,
    provider_count: usize,
    subscription: bool,
    price: Price,
    service_tier: Option<String>,
    coordinator_profile: Option<String>,
    /// Shown only when it is not the default (`unrestricted`), so a user sees
    /// at a glance that tools will ask, be classified, or be refused.
    permission_mode: Option<&'static str>,
    /// Everything runs without a question: said in words, and only when it fits.
    unprompted: bool,
    /// `/plan` is waiting for a go-ahead.
    pub(crate) planning: bool,
    freehand: bool,
    active_agent: Option<String>,
    subagents: Option<std::sync::Arc<crate::subagent::SubagentManager>>,
    status_line: Option<std::sync::Arc<crate::status_line::StatusLine>>,
    custom: Vec<String>,
    /// Built from a session: also count what the running turn adds.
    live: bool,
    /// What the drawn rows count, to tell when they are out of date.
    shown: Shown,
}

/// Tokens, cost, and for TIMP the unknown costs and the balance or the lack of a proxy.
type Shown = (u64, u64, i64, Option<crate::timp_proxy::Balance>, bool, Option<String>);

/// One footer field as plain text. Directory, branch, session, model and task
/// names come from outside, so none may carry terminal commands.
fn clean(text: &str) -> String {
    crate::interactive::strip_ansi_and_controls(text, false)
}

fn nonempty_env(name: &str) -> Option<String> {
    std::env::var(name).ok().filter(|value| !value.is_empty())
}

/// Lexical `path.resolve`: make a path absolute and remove `.`/`..` without
/// consulting the filesystem. Node's `path.resolve` does not canonicalize
/// symlinks, and the footer must preserve the user's path spelling.
fn resolve(path: &Path) -> PathBuf {
    let absolute = if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir()
            .unwrap_or_else(|_| PathBuf::from("/"))
            .join(path)
    };
    let mut result = PathBuf::new();
    for component in absolute.components() {
        match component {
            Component::Prefix(prefix) => result.push(prefix.as_os_str()),
            Component::RootDir => result.push(Component::RootDir.as_os_str()),
            Component::CurDir => {}
            Component::ParentDir => {
                result.pop();
            }
            Component::Normal(part) => result.push(part),
        }
    }
    result
}

/// Pi's `formatCwdForFooter`: only paths inside the home directory are
/// abbreviated, so a sibling such as `/home/user2` keeps its absolute form.
pub(crate) fn format_cwd(cwd: &Path, home: Option<&Path>) -> String {
    let Some(home) = home.filter(|path| !path.as_os_str().is_empty()) else {
        return cwd.to_string_lossy().into_owned();
    };
    let resolved = resolve(cwd);
    let mut parts = resolved.components();
    for home_part in resolve(home).components() {
        let Some(part) = parts.next() else {
            return cwd.to_string_lossy().into_owned();
        };
        let same = part == home_part
            || (cfg!(windows)
                && part
                    .as_os_str()
                    .to_str()
                    .zip(home_part.as_os_str().to_str())
                    .is_some_and(|(a, b)| a.to_lowercase() == b.to_lowercase()));
        if !same {
            return cwd.to_string_lossy().into_owned();
        }
    }
    let relative = parts.as_path();
    if relative.as_os_str().is_empty() {
        "~".into()
    } else {
        format!("~{}{}", std::path::MAIN_SEPARATOR, relative.display())
    }
}

fn find_git_paths(cwd: &Path) -> Option<GitPaths> {
    let mut directory = resolve(cwd);
    loop {
        let marker = directory.join(".git");
        if let Ok(metadata) = std::fs::metadata(&marker) {
            let head = if metadata.is_file() {
                let content = std::fs::read_to_string(&marker).ok()?;
                let content = content.trim();
                let pointer = content.strip_prefix("gitdir: ")?;
                let git_dir = resolve(&directory.join(pointer.trim()));
                let head = git_dir.join("HEAD");
                if !head.exists() {
                    return None;
                }
                head
            } else if metadata.is_dir() {
                let head = marker.join("HEAD");
                if !head.exists() {
                    return None;
                }
                head
            } else {
                return None;
            };
            return Some(GitPaths {
                repo: directory,
                head,
            });
        }
        let parent = directory.parent()?.to_path_buf();
        if parent == directory {
            return None;
        }
        directory = parent;
    }
}

fn symbolic_ref(repo: &Path) -> Option<String> {
    let output = std::process::Command::new("git")
        .args([
            "--no-optional-locks",
            "symbolic-ref",
            "--quiet",
            "--short",
            "HEAD",
        ])
        .current_dir(repo)
        .stderr(std::process::Stdio::null())
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let branch = String::from_utf8_lossy(&output.stdout).trim().to_owned();
    (!branch.is_empty()).then_some(branch)
}

fn read_branch(paths: Option<&GitPaths>) -> Option<String> {
    let paths = paths?;
    let content = std::fs::read_to_string(&paths.head).ok()?;
    if let Some(branch) = content.trim().strip_prefix("ref: refs/heads/") {
        if branch == ".invalid" {
            return symbolic_ref(&paths.repo).or_else(|| Some("detached".into()));
        }
        return Some(branch.to_owned());
    }
    Some("detached".into())
}

impl Git {
    fn load(cwd: &Path) -> Self {
        let paths = find_git_paths(cwd);
        let branch = read_branch(paths.as_ref());
        Self { paths, branch }
    }

    /// Re-read HEAD. Returns true when the displayed branch changed.
    fn refresh(&mut self) -> bool {
        let next = read_branch(self.paths.as_ref());
        if next == self.branch {
            return false;
        }
        self.branch = next;
        true
    }
}

fn model(descriptor: &Value, provider: &str, id: &str, thinking: Option<&str>) -> Model {
    Model {
        provider: provider.to_owned(),
        id: id.to_owned(),
        reasoning: descriptor["reasoning"] == true,
        thinking: thinking.map(str::to_owned),
    }
}

pub(crate) fn using_subscription(provider: &str, registry: &crate::catalog::ProviderRegistrations) -> bool {
    if provider == "kimi-coding" || provider == crate::claude_code::PROVIDER {
        return true;
    }
    let Ok(dir) = crate::resources::agent_dir() else {
        return false;
    };
    let Ok(auth) = crate::resources::usable_auth_config(&dir) else {
        return false;
    };
    crate::connection::stored_kind(&auth[provider]) == crate::connection::StoredKind::OAuth
        && registry.supports_subscription(provider)
}

impl Footer {
    pub(crate) fn from_agent(agent: &crate::agent::Agent) -> Self {
        *LIVE.lock().unwrap_or_else(|e| e.into_inner()) = Live::default();
        let cwd = agent.settings.shell.cwd.clone();
        let session = agent.session.as_ref();
        let connection = agent.connection.as_ref();
        let selected_key = connection.map(|c| (c.provider.as_str(), c.model.as_str()));
        let mut totals = Totals::default();
        let mut model_cost = 0.0_f64;
        let mut other_model_cost = 0.0_f64;
        let mut attribute = |usage: &Value, provider: Option<&str>, model_id: Option<&str>| {
            let c = usage["cost"]["total"].as_f64().unwrap_or(0.);
            if c == 0. {
                return;
            }
            if selected_key.is_some_and(|(p, m)| provider == Some(p) && model_id == Some(m)) {
                model_cost += c;
            } else {
                other_model_cost += c;
            }
        };
        let mut latest_cache_hit = None;
        let mut timp_charge = None;
        if let Some(session) = session {
            for entry in &session.transcript {
                let message = &entry["message"];
                match entry["type"].as_str() {
                    Some("usage") => {
                        totals.add(&entry["usage"]);
                        attribute(&entry["usage"], entry["provider"].as_str(), entry["model"].as_str());
                    }
                    Some("message") if message["role"] == "assistant" => {
                        let usage = &message["usage"];
                        totals.add(usage);
                        attribute(usage, message["provider"].as_str(), message["model"].as_str());
                        latest_cache_hit = cache_hit(usage);
                        timp_charge = usage["timpCharge"].as_u64().or(timp_charge);
                    }
                    Some("message") if message["role"] == "toolResult" => {
                        if message["usage"].is_object() {
                            totals.add(&message["usage"]);
                            attribute(&message["usage"], message["provider"].as_str(), message["model"].as_str());
                        }
                    }
                    Some("branch_summary" | "compaction") => {
                        if entry["usage"].is_object() {
                            totals.add(&entry["usage"]);
                            attribute(&entry["usage"], entry["provider"].as_str(), entry["model"].as_str());
                        }
                    }
                    _ => {}
                }
            }
        }

        if let Some(connection) = connection.filter(|c| c.provider == crate::timp::ID)
            && !crate::resources::offline(agent.args.offline)
        {
            crate::timp_proxy::warm(connection);
        }
        let selected = connection.map(|connection| {
            model(
                &connection.descriptor,
                &connection.provider,
                &connection.model,
                Some(connection.thinking),
            )
        });
        let routed = connection.and_then(|connection| {
            crate::context::routed_model(
                &connection.descriptor,
                agent
                    .session
                    .iter()
                    .flat_map(|session| session.branch_entries()),
                &agent.prompt_resources.providers,
            )
            .map(|physical| {
                let thinking = agent
                    .session
                    .iter()
                    .flat_map(|session| session.branch_entries())
                    .find(|entry| {
                        let message = &entry["message"];
                        message["role"] == "assistant"
                            && message["provider"] == physical["provider"].as_str().unwrap_or("")
                            && message["model"] == physical["id"].as_str().unwrap_or("")
                    })
                    .and_then(|entry| entry["message"]["thinkingLevel"].as_str())
                    .map(str::to_owned);
                Model {
                    provider: physical["provider"].as_str().unwrap_or("").to_owned(),
                    id: physical["id"].as_str().unwrap_or("").to_owned(),
                    reasoning: physical["reasoning"] == true,
                    thinking,
                }
            })
        });
        let limits = routed
            .as_ref()
            .and_then(|routed| {
                crate::catalog::physical_model(
                    &routed.provider,
                    &routed.id,
                    &agent.prompt_resources.providers,
                )
                .ok()
                .flatten()
            })
            .or_else(|| connection.map(|connection| connection.descriptor.clone()));
        let context_window = limits
            .as_ref()
            .map_or(0, |model| model["loadedContext"].as_u64().or_else(|| model["contextWindow"].as_u64()).unwrap_or(0));
        let usage = (context_window > 0)
            .then(|| {
                session.map(|session| {
                    crate::context::session_usage(&session.transcript, context_window)
                })
            })
            .flatten();
        let context_available = usage.is_some();
        let context_percent = usage.as_ref().and_then(|usage| usage["percent"].as_f64());

        let active_api = connection
            .and_then(|c| c.descriptor["api"].as_str())
            .unwrap_or("");
        let active_service_tier = agent
            .settings
            .service_tier
            .as_deref()
            .filter(|tier| match active_api {
                "openai-responses" | "openai-codex-responses" => {
                    matches!(*tier, "fast" | "ultrafast" | "priority" | "flex")
                }
                "anthropic-messages" => matches!(*tier, "fast" | "ultrafast" | "priority"),
                _ => false,
            })
            .map(str::to_owned);

        let raw_title = session.and_then(crate::session::Session::headline);
        let explicit_name = session.and_then(crate::session::Session::name);
        let title = if explicit_name.is_some() {
            raw_title
        } else {
            let session_key = session
                .and_then(|s| s.header["id"].as_str())
                .unwrap_or("default");
            let recent_ctx = session
                .map(|s| {
                    let entries: Vec<_> = s.branch_entries().cloned().collect();
                    crate::aside::summarize_transcript_entries(&entries).0
                })
                .filter(|s| !s.trim().is_empty())
                .or_else(|| raw_title.clone())
                .unwrap_or_default();
            crate::aside::session_headline_for(session_key, &recent_ctx)
                .or_else(|| raw_title.as_deref().map(crate::aside::concise_headline))
        };

        let mut footer = Self {
            cwd: cwd.clone(),
            home: nonempty_env("HOME")
                .or_else(|| nonempty_env("USERPROFILE"))
                .map(PathBuf::from),
            git: Git::load(&cwd),
            title,
            totals,
            model_cost,
            other_model_cost,
            timp_charge,
            latest_cache_hit,
            context_available,
            context_percent,
            context_window,
            auto_compact: !agent.freehand.enabled && agent.settings.auto_compaction.get(),
            subscription: selected.as_ref().is_some_and(|model| {
                using_subscription(&model.provider, &agent.prompt_resources.providers)
            }),
            price: connection.map_or(Price::Free, |c| Price::of(&c.descriptor, &c.provider, &c.model)),
            model: selected,
            routed,
            provider_count: agent.footer_provider_count,
            service_tier: active_service_tier,
            coordinator_profile: agent.active_coordinator.as_ref().map(|c| c.name.clone()),
            // Broken rules refuse every tool, whatever the mode says.
            permission_mode: if agent.permissions.broken.is_some() {
                Some("tools blocked")
            } else {
                Some(agent.permissions.mode)
                    .filter(|m| *m != crate::permissions::PermissionMode::Unrestricted)
                    .map(crate::permissions::PermissionMode::name)
            },
            unprompted: agent.permissions.broken.is_none()
                && agent.permissions.mode == crate::permissions::PermissionMode::Unrestricted,
            planning: session.is_some_and(|session| crate::builtin_files::planning(session.branch_entries())),
            freehand: agent.freehand.enabled,
            active_agent: agent.active_agent.as_ref().map(|m| m.name.clone()),
            subagents: Some(agent.subagents.clone()),
            status_line: agent.settings.status_line.clone(),
            custom: Vec::new(),
            live: true,
            shown: Shown::default(),
        };
        footer.shown = footer.spent_key();
        footer.update_status_line(agent);
        footer
    }

    /// Tell the status line command what changed; it runs in the background and its output
    /// appears on the next refresh.
    fn update_status_line(&mut self, agent: &crate::agent::Agent) {
        let Some(status) = self.status_line.clone() else { return };
        let session = agent.session.as_ref();
        let id = session.and_then(|s| s.header["id"].as_str()).unwrap_or("");
        let info = crate::status_line::Info {
            session_id: id,
            transcript_path: session.map(|s| s.path.clone()),
            cwd: &self.cwd,
            provider: self.model.as_ref().map(|m| m.provider.as_str()),
            model: self.model.as_ref().map(|m| m.id.as_str()),
            branch: self.git.branch.as_deref(),
            input_tokens: self.totals.input,
            output_tokens: self.totals.output,
            cache_read_tokens: self.totals.cache_read,
            cache_write_tokens: self.totals.cache_write,
            cost_usd: self.totals.cost,
            context_percent: self.context_percent,
            context_window: self.context_window,
            permission_mode: agent.permissions.mode.as_str(),
        };
        status.update(&info.to_json(), &self.cwd);
        self.custom = status.lines();
    }

    pub(crate) fn is_freepi(&self) -> bool {
        self.model
            .as_ref()
            .is_some_and(|m| crate::freepi::is_freepi_provider(&m.provider))
    }

    pub(crate) fn watches_branch(&self) -> bool {
        self.live || self.git.paths.is_some() || self.status_line.is_some()
    }

    /// Re-read the git HEAD file and pick up fresh status line output. Custom footer watchers
    /// live in the extension host; this keeps the built-in footer live when no host is loaded.
    pub(crate) fn refresh_branch(&mut self) -> bool {
        let mut changed = self.git.refresh();
        // The rows are kept between frames, so say when the running turn has spent more.
        let spent = self.spent_key();
        changed |= self.shown != spent;
        self.shown = spent;
        if let Some(status) = &self.status_line {
            let lines = status.lines();
            if lines != self.custom {
                self.custom = lines;
                changed = true;
            }
        }
        changed
    }

    fn is_timp(&self) -> bool {
        self.model.as_ref().is_some_and(|m| m.provider == crate::timp::ID)
    }

    /// How much of the subscription in use is used up.
    fn plan(&self, resets: bool) -> Option<String> {
        let model = self.model.as_ref().filter(|_| self.subscription)?;
        // By the id of the account in use, also with one account: never another one's figures.
        if crate::accounts::several(&model.provider) {
            let (id, name) = crate::accounts::footer_account(&model.provider);
            let limits = (!id.is_empty()).then(|| crate::plan_usage::footer(&crate::plan_usage::key(&model.provider, &id), resets)).flatten();
            return crate::accounts::footer_words(name.as_deref(), limits);
        }
        crate::plan_usage::footer(&model.provider, resets)
    }

    fn spent_key(&self) -> Shown {
        let spent = self.spent().1;
        let (balance, problem) = if self.is_timp() {
            (crate::timp_proxy::balance(), crate::timp_proxy::problem().is_some())
        } else {
            (None, false)
        };
        (spent.input + spent.output + spent.cache_read, spent.cost.to_bits(), spent.timp_unknown, balance, problem, self.plan(true))
    }

    pub(crate) fn set_thinking(&mut self, level: &str) {
        if let Some(model) = &mut self.model {
            model.thinking = Some(level.to_owned());
        }
    }

    /// The total the footer shows.
    pub(crate) fn cost(&self) -> f64 {
        self.spent().1.cost
    }

    /// This turn so far, and the session's totals with it and with running agents.
    fn spent(&self) -> (Live, Totals) {
        let live = if self.live { LIVE.lock().unwrap_or_else(|e| e.into_inner()).clone() } else { Live::default() };
        let mut totals = self.totals.clone();
        totals.merge(&live.totals);
        if let Some(usage) = self.subagents.as_ref().and_then(|s| s.uncounted_usage(false)) {
            totals.add(&usage);
        }
        (live, totals)
    }

    /// What the conversation is about, see [`crate::session::Session::headline`].
    pub(crate) fn title(&self) -> Option<String> {
        self.title.clone()
    }

    /// The first message, while the conversation does not hold it yet. A command is no title,
    /// except what `/plan` is asked to plan.
    pub(crate) fn title_from(&mut self, message: &str) {
        if self.title.is_none() && (message.starts_with("/plan ") || !message.starts_with(['/', '!'])) {
            self.title = crate::session_list::headline(message)
                .map(|h| crate::aside::concise_headline(&h));
        }
    }

    pub(crate) fn render(
        &self,
        width: usize,
        theme: &Markdown,
        status: Option<&str>,
    ) -> Vec<String> {
        let mut pwd_path = clean(&format_cwd(&self.cwd, self.home.as_deref()));
        // A long path loses its start, so the folder and branch stay readable.
        let after = self.git.branch.as_ref().map_or(0, |b| crate::width::visible_width(&clean(b)) + 3);
        if width.saturating_sub(after) >= 12 {
            pwd_path = crate::session_picker::tail_ellipsis(&pwd_path, width - after);
        }
        let mut pwd_styled = theme.paint("muted", &pwd_path);
        if let Some(branch) = &self.git.branch {
            pwd_styled.push_str(&theme.paint("accent", &format!(" ({})", clean(branch))));
        }

        let (live, totals) = self.spent();
        let context_percent = match live.context {
            Some(used) if self.context_window > 0 => Some(used as f64 / self.context_window as f64 * 100.),
            _ => self.context_percent,
        };
        let mut stats = Vec::new();
        if totals.input > 0 {
            stats.push(format!(
                "↑{}",
                crate::usage::format_tokens(totals.input)
            ));
        }
        if totals.output > 0 {
            stats.push(format!(
                "↓{}",
                crate::usage::format_tokens(totals.output)
            ));
        }
        if totals.cache_read > 0 {
            stats.push(format!(
                "R{}",
                crate::usage::format_tokens(totals.cache_read)
            ));
        }
        if totals.cache_write > 0 {
            stats.push(format!(
                "W{}",
                crate::usage::format_tokens(totals.cache_write)
            ));
        }
        if (totals.cache_read > 0 || totals.cache_write > 0)
            && let Some(rate) = live.cache_hit.or(self.latest_cache_hit)
        {
            stats.push(format!("CH{rate:.1}%"));
        }
        let current_cost = self.model_cost + live.model_cost;
        let has_other_cost = self.other_model_cost > 1e-9;
        if self.is_timp() {
            stats.push(timp_stats(
                live.timp_charge.or(self.timp_charge),
                totals.cost,
                totals.timp_unknown,
                crate::timp_proxy::balance(),
                crate::timp_proxy::problem().is_some(),
            ));
        } else if self.model.as_ref().is_some_and(|m| m.provider == crate::claude_code::PROVIDER) {
            let paid_by = crate::claude_code::paid_by().0;
            if has_other_cost {
                stats.push(format!("{paid_by} ({} session)", crate::usage::money(totals.cost)));
            } else {
                if totals.cost != 0. {
                    stats.push(crate::usage::money(totals.cost));
                }
                stats.push(paid_by.to_owned());
            }
        } else if has_other_cost {
            let session_label = format!("({} session)", crate::usage::money(totals.cost));
            if self.price == Price::Free && current_cost == 0. {
                stats.push(format!("free {session_label}"));
            } else if self.price == Price::Unknown && current_cost == 0. && !self.subscription {
                stats.push(format!("cost unknown {session_label}"));
            } else if self.subscription {
                if current_cost == 0. {
                    stats.push(format!("sub {session_label}"));
                } else {
                    stats.push(format!(
                        "{} (sub) {session_label}",
                        crate::usage::money(current_cost)
                    ));
                }
            } else {
                stats.push(format!(
                    "{} {session_label}",
                    crate::usage::money(current_cost)
                ));
            }
        } else if self.price == Price::Unknown && totals.cost == 0. && !self.subscription {
            stats.push("cost unknown".to_owned());
        } else if totals.cost != 0. || self.subscription || self.price == Price::Paid {
            stats.push(format!(
                "{}{}",
                crate::usage::money(totals.cost),
                if self.subscription { " (sub)" } else { "" }
            ));
        }

        let percent_value = context_percent.unwrap_or(0.);
        let percent = if self.context_available && context_percent.is_none() {
            "?".to_owned()
        } else {
            format!("{percent_value:.1}")
        };
        let auto = if self.auto_compact { " (auto-compact)" } else { "" };
        let context = if percent == "?" {
            format!(
                "?/{}{auto}",
                crate::usage::format_tokens(self.context_window)
            )
        } else {
            format!(
                "{percent}%/{}{auto}",
                crate::usage::format_tokens(self.context_window)
            )
        };
        let context_styled = if percent_value > 90. {
            theme.paint("error", &context)
        } else if percent_value > 70. {
            theme.paint("warning", &context)
        } else {
            String::new()
        };
        let (all, cost) = (stats.join(" "), stats.last().filter(|_| totals.cost != 0.).cloned());
        if let Some(plan) = self.plan(true) {
            stats.push(format!("· {plan}{}", if self.context_window > 0 { " ·" } else { "" }));
        }
        let mut left = if context_styled.is_empty() {
            // With no model there is no context to fill.
            if self.context_window > 0 {
                stats.push(context.clone());
            }
            theme.paint("dim", &stats.join(" "))
        } else if stats.is_empty() {
            context_styled
        } else {
            format!("{} {context_styled}", theme.paint("dim", &stats.join(" ")))
        };
        if self.is_freepi()
            && let Ok(st) = crate::freepi::state().lock()
            && let Some(ref me) = st.latest_me
            && let Some(meter) = crate::freepi::credits::format_meter_status(me)
        {
            left.push_str(&theme.paint("dim", &format!(" · {meter}")));
        }
        // What changes how Typo acts: "ask me first", "planning", or both.
        let mode = self.permission_mode.map(str::to_lowercase);
        let modes = [mode, self.planning.then(|| "planning".to_owned())].into_iter().flatten().collect::<Vec<_>>();
        let modes = (!modes.is_empty()).then(|| modes.join(" "));
        if let Some(modes) = &modes {
            // First on the line: truncation cuts from the end.
            left = format!("{} {left}", theme.paint("warning", modes));
        }
        let mut left_width = crate::width::visible_width(&left);
        // Which agent is in charge changes what Typo does, so it outlasts counts and the model's name.
        let mut who = String::new();
        if let Some(coord) = self.coordinator_profile.as_deref() {
            who.push_str(&format!(" • coord:{coord}"));
        }
        if let Some(agent_name) = &self.active_agent {
            who.push_str(&format!(" • agent:{}", clean(agent_name)));
        }
        let who_width = crate::width::visible_width(&who);
        let alone = who_width.saturating_sub(" • ".chars().count());
        // When both do not fit, which model answers matters more than token counts.
        // `accounts/fireworks/models/kimi` keeps its last part when the whole does not fit.
        let model_id = self.model.as_ref().map(|m| clean(&m.id));
        let label = model_id.as_deref().map_or("no model", |id| match id.rsplit_once('/') {
            Some((_, name)) if left_width + 2 + crate::width::visible_width(id) + who_width > width => name,
            _ => id,
        });
        // The thinking level goes where the model goes: token counts make room for both,
        // at every width alike.
        let mut thinking = self.model.as_ref().filter(|model| model.reasoning).map_or_else(String::new, |model| {
            match clean(model.thinking.as_deref().unwrap_or("off")).as_str() {
                "off" => " • thinking off".to_owned(),
                level => format!(" • {level}"),
            }
        });
        // What Typo may do without asking is said at every width, before token counts.
        const UNPROMPTED: &str = "run freely";
        let unprompted = if self.unprompted { UNPROMPTED.len() + 1 } else { 0 };
        let label_width = crate::width::visible_width(label);
        let mut model_width = label_width + crate::width::visible_width(&thinking) + who_width;
        let planning = if self.planning { "planning ".len() } else { 0 };
        if self.unprompted
            && unprompted + planning + 2 + model_width > width
        {
            // What Typo may do outranks the level.
            thinking.clear();
            model_width = label_width + who_width;
        }
        // Beside an agent's name, the model's name may be cut to make room.
        let mut least = if who.is_empty() { model_width } else { label_width.min(8) + who_width };
        if unprompted + left_width + 2 + model_width > width {
            let tone = if percent_value > 90. { "error" } else if percent_value > 70. { "warning" } else { "dim" };
            let mode = modes.as_ref().map(|modes| theme.paint("warning", &format!("{modes} ")));
            // Without room for both, that Typo runs without asking matters more than the plan.
            let mode = mode.filter(|_| !self.unprompted || unprompted + planning + 2 + model_width <= width).unwrap_or_default();
            let dim = |text: &str| if text.is_empty() { String::new() } else { theme.paint("dim", &format!("{text} ")) };
            let plan = self.plan(false).map(|plan| dim(&format!("{all} · {plan}"))).unwrap_or_default();
            let (all, cost) = (dim(&all), dim(&cost.unwrap_or_default()));
            // Claude Code keeps its own context, so there is none to show.
            let context = if self.context_window > 0 { context.clone() } else { String::new() };
            let bare = context.trim_end_matches(auto);
            let mut shorter = Vec::new();
            if !plan.is_empty() {
                shorter.push((plan.as_str(), bare));
            }
            shorter.extend([(all.as_str(), bare), (&cost, context.as_str()), (&cost, bare), ("", context.as_str()), ("", bare)]);
            if self.planning || self.unprompted {
                // The words for what Typo may do come before any count.
                shorter.push(("", ""));
            }
            let mut steps = vec![(unprompted, model_width), (unprompted, least), (0, model_width), (0, least)];
            if !who.is_empty() {
                // In a very small window the agent stands alone, without the model's name, before
                // the words for what Typo may do give way.
                steps.insert(2, (unprompted, alone));
                steps.push((0, alone));
            }
            'fit: for (room, needed) in steps {
                if room == 0 && left_width + 2 + needed <= width {
                    break;
                }
                // Once the model's name must be cut anyway, counts give way to it.
                let nothing = (needed == alone).then_some(&("", ""));
                for &(stats, context) in shorter.iter().filter(|(stats, _)| needed == model_width || stats.is_empty()).chain(nothing) {
                    let short = format!("{mode}{stats}{}", theme.paint(tone, context));
                    let short_width = crate::width::visible_width(&short);
                    if room + short_width + 2 + needed <= width {
                        (left, left_width) = (short, short_width);
                        least = least.min(needed);
                        break 'fit;
                    }
                }
            }
        }
        if self.unprompted && unprompted + left_width + 2 + least <= width {
            left = format!("{} {left}", theme.paint("muted", UNPROMPTED));
            left_width += unprompted;
        }
        if left_width > width {
            left = crate::footer::truncate(&left, width, &theme.paint("dim", "..."));
            left_width = crate::width::visible_width(&left);
        }

        let mut right = format!("{label}{thinking}");
        if let Some(routed) = &self.routed {
            right.push_str(&format!(" → {}", clean(&routed.id)));
            if routed.reasoning
                && let Some(level) = routed.thinking.as_deref()
            {
                right.push_str(&format!(" • {}", clean(level)));
            }
        }
        if let Some(tier) = self.service_tier.as_deref() {
            match tier {
                "ultrafast" => right.push_str(" • ⚡⚡ ultrafast"),
                "fast" => right.push_str(" • ⚡ fast"),
                "priority" => right.push_str(" • ⚡ priority"),
                "flex" => right.push_str(" • flex"),
                _ => {}
            }
        }
        if self.freehand {
            right.push_str(" • freehand");
        }
        right.push_str(&who);
        let right_without_provider = right.clone();
        if self.provider_count > 1
            && let Some(model) = &self.model
        {
            let candidate = format!("({}) {right_without_provider}", clean(&model.provider));
            let wanted = crate::width::visible_width(&candidate);
            if left_width + 2 + wanted <= width {
                right = candidate;
            } else if !auto.is_empty() && crate::catalog::provider(&model.provider).is_none() {
                // Servers people add often share a model name: which one answers outranks the note.
                let short = left.replacen(auto, "", 1);
                let short_width = crate::width::visible_width(&short);
                if short_width < left_width && short_width + 2 + wanted <= width {
                    (left, left_width, right) = (short, short_width, candidate);
                }
            }
        }

        let right_width = crate::width::visible_width(&right);
        let stats_line = if left_width + 2 + right_width <= width {
            let padding = width - left_width - right_width;
            format!("{left}{}{right}", " ".repeat(padding))
        } else {
            let available = width.saturating_sub(left_width + 2);
            // Whole parts go first; a few letters of a model name say nothing.
            if available >= 8 {
                let thinking_w = crate::width::visible_width(&thinking);
                let truncated = if available >= thinking_w + who_width + 8 {
                    format!("{}{thinking}{who}", truncate(label, available - thinking_w - who_width, "…"))
                } else if !who.is_empty() && available >= who_width + label_width.min(8) {
                    format!("{}{who}", truncate(label, available - who_width, "…"))
                } else if !who.is_empty() && available >= alone {
                    who.trim_start_matches(" • ").to_owned()
                } else {
                    truncate(label, available, "…")
                };
                let truncated_width = crate::width::visible_width(&truncated);
                format!(
                    "{left}{}{truncated}",
                    " ".repeat(width.saturating_sub(left_width + truncated_width))
                )
            } else {
                left.clone()
            }
        };
        let right_styled = if self.model.is_some() {
            theme.paint("accent", &stats_line[left.len()..])
        } else {
            theme.paint("warning", &stats_line[left.len()..])
        };
        let stats_line = format!("{left}{right_styled}");

        let pwd = truncate(&pwd_styled, width, &theme.paint("dim", "..."));
        let mut lines = vec![pwd, stats_line];
        if self.is_freepi()
            && let Ok(st) = crate::freepi::state().lock()
            && let Some(ref me) = st.latest_me
            && let Some(meter) = crate::freepi::credits::format_meter_status(me)
        {
            let styled = theme.paint("dim", &meter);
            lines.push(truncate(&styled, width, &theme.paint("dim", "...")));
        }
        if let Some(bg_line) = self.background_tasks_line(theme) {
            lines.push(truncate(&bg_line, width, &theme.paint("dim", "...")));
        }
        if self.is_freepi() && crate::freepi::shield::enabled() {
            let badge = theme.paint("accent", "◆ Secret Shield on");
            lines.push(truncate(&badge, width, &theme.paint("dim", "...")));
        }
        if let Some(status) = status {
            let status = crate::interactive::transcript::renderer_text(status);
            lines.push(truncate(&status, width, &theme.paint("dim", "...")));
        }
        for line in &self.custom {
            lines.push(truncate(line, width, &theme.paint("dim", "...")));
        }
        lines
    }

    /// Render a dedicated Claude-Code-style status row under the input bar
    /// whenever background shells or background subagents are actively running.
    fn background_tasks_line(&self, theme: &Markdown) -> Option<String> {
        let running_shells: Vec<crate::background_shells::ShellSnapshot> =
            crate::background_shells::manager()
                .list()
                .into_iter()
                .filter(|s| s.status.is_running())
                .collect();
        // Running subagents already have their own bordered `Agents` card above
        // the prompt, so only show background shells here to avoid repeating
        // the agent count in the footer.
        if running_shells.is_empty() {
            return None;
        }

        let mut parts = Vec::new();
        if !running_shells.is_empty() {
            let latest = &running_shells[0];
            let label = clean(if !latest.label.trim().is_empty() {
                &latest.label
            } else {
                &latest.command
            });
            let label = label.trim();
            let short_cmd: String = label.chars().take(36).collect();
            let short_cmd = if label.chars().count() > 36 {
                format!("{short_cmd}…")
            } else {
                short_cmd
            };
            // No age: the footer is not redrawn while Typo waits, so it would freeze.
            // The key comes before the command, which a narrow terminal cuts.
            if running_shells.len() == 1 {
                parts.push(format!("1 background command · /shells · {short_cmd}"));
            } else {
                parts.push(format!(
                    "{} background commands · /shells · latest: {short_cmd}",
                    running_shells.len()
                ));
            }
        }

        let dot = theme.paint("accent", "●");
        let body = theme.paint("accent", &parts.join("  │  "));
        Some(format!("{dot} {body}"))
    }

    /// Render the footer inset by `padding_x` columns on both the left and right
    /// edges so it aligns vertically with the padded input editor and transcript.
    pub(crate) fn render_padded(
        &self,
        width: usize,
        padding_x: usize,
        theme: &Markdown,
        status: Option<&str>,
    ) -> Vec<String> {
        let pad = padding_x.min(width.saturating_sub(1) / 2);
        if pad == 0 {
            return self.render(width, theme, status);
        }
        let inner = width.saturating_sub(pad * 2).max(1);
        let margin = " ".repeat(pad);
        self.render(inner, theme, status)
            .into_iter()
            .map(|line| format!("{margin}{line}{margin}"))
            .collect()
    }
}

/// ANSI-aware `truncateToWidth` from `packages/tui/src/utils.ts`. Footer
/// content is plain or truecolor-styled, but status text can carry arbitrary
/// extension ANSI, so escapes never count toward the limit and are closed
/// before the ellipsis.
pub(crate) fn truncate(text: &str, width: usize, ellipsis: &str) -> String {
    if width == 0 {
        return String::new();
    }
    if text.is_empty() {
        return String::new();
    }
    let ellipsis_width = crate::width::visible_width(ellipsis);
    if ellipsis_width >= width {
        if crate::width::visible_width(text) <= width {
            return text.to_owned();
        }
        let clipped = truncate_fragment(ellipsis, width);
        if clipped.1 == 0 {
            return String::new();
        }
        return finalize("", &clipped.0, clipped.1);
    }
    if text.bytes().all(|byte| matches!(byte, 0x20..=0x7e)) {
        if text.len() <= width {
            return text.to_owned();
        }
        let target = width - ellipsis_width;
        return finalize(&text[..target], ellipsis, ellipsis_width);
    }

    let target = width - ellipsis_width;
    let mut result = String::new();
    let mut pending = String::new();
    let mut visible = 0;
    let mut kept = 0;
    let mut contiguous = true;
    let mut overflowed = false;
    let mut index = 0;
    while index < text.len() {
        if let Some((code, length)) = ansi_at(text, index) {
            pending.push_str(code);
            index += length;
            continue;
        }
        if text[index..].starts_with('\t') {
            if contiguous && kept + 3 <= target {
                result.push_str(&pending);
                pending.clear();
                result.push('\t');
                kept += 3;
            } else {
                contiguous = false;
                pending.clear();
            }
            visible += 3;
            if visible > width {
                overflowed = true;
                break;
            }
            index += 1;
            continue;
        }
        let mut end = index;
        while end < text.len() && !text[end..].starts_with('\t') && ansi_at(text, end).is_none() {
            end += text[end..].chars().next().map_or(1, char::len_utf8);
        }
        for grapheme in
            unicode_segmentation::UnicodeSegmentation::graphemes(&text[index..end], true)
        {
            let size = crate::width::grapheme_width(grapheme);
            if contiguous && kept + size <= target {
                result.push_str(&pending);
                pending.clear();
                result.push_str(grapheme);
                kept += size;
            } else {
                contiguous = false;
                pending.clear();
            }
            visible += size;
            if visible > width {
                overflowed = true;
                break;
            }
        }
        if overflowed {
            break;
        }
        index = end;
    }
    if !overflowed {
        return text.to_owned();
    }
    finalize(&result, ellipsis, ellipsis_width)
}

fn finalize(prefix: &str, ellipsis: &str, _ellipsis_width: usize) -> String {
    let hyperlink_close = active_osc8_close(prefix);
    if ellipsis.is_empty() {
        format!("{prefix}{hyperlink_close}\x1b[0m")
    } else {
        format!("{prefix}{hyperlink_close}\x1b[0m{ellipsis}\x1b[0m")
    }
}

/// Close an unterminated OSC 8 hyperlink before the truncation reset, using the
/// same BEL/ST terminator as the link that was kept.
fn active_osc8_close(prefix: &str) -> &'static str {
    if !prefix.contains("\x1b]8;") {
        return "";
    }
    let mut active: Option<&'static str> = None;
    let mut index = 0;
    while index < prefix.len() {
        if let Some((code, length)) = ansi_at(prefix, index) {
            if let Some(rest) = code.strip_prefix("\x1b]8;") {
                let terminator = if rest.ends_with('\x07') {
                    Some("\x07")
                } else if rest.ends_with("\x1b\\") {
                    Some("\x1b\\")
                } else {
                    None
                };
                if let Some(terminator) = terminator {
                    let body = &rest[..rest.len() - terminator.len()];
                    if let Some((_, url)) = body.split_once(';') {
                        active = (!url.is_empty()).then_some(terminator);
                    }
                }
            }
            index += length;
        } else {
            index += prefix[index..].chars().next().map_or(1, char::len_utf8);
        }
    }
    match active {
        Some("\x07") => "\x1b]8;;\x07",
        Some(_) => "\x1b]8;;\x1b\\",
        None => "",
    }
}

fn truncate_fragment(text: &str, width: usize) -> (String, usize) {
    if width == 0 || text.is_empty() {
        return (String::new(), 0);
    }
    if text.bytes().all(|byte| matches!(byte, 0x20..=0x7e)) {
        let clipped = &text[..text.len().min(width)];
        return (clipped.to_owned(), clipped.len());
    }
    let mut result = String::new();
    let mut pending = String::new();
    let mut kept = 0;
    let mut index = 0;
    while index < text.len() {
        if let Some((code, length)) = ansi_at(text, index) {
            pending.push_str(code);
            index += length;
            continue;
        }
        if text[index..].starts_with('\t') {
            if kept + 3 > width {
                break;
            }
            result.push_str(&pending);
            pending.clear();
            result.push('\t');
            kept += 3;
            index += 1;
            continue;
        }
        let mut end = index;
        while end < text.len() && !text[end..].starts_with('\t') && ansi_at(text, end).is_none() {
            end += text[end..].chars().next().map_or(1, char::len_utf8);
        }
        for grapheme in
            unicode_segmentation::UnicodeSegmentation::graphemes(&text[index..end], true)
        {
            let size = crate::width::grapheme_width(grapheme);
            if kept + size > width {
                return (result, kept);
            }
            result.push_str(&pending);
            pending.clear();
            result.push_str(grapheme);
            kept += size;
        }
        index = end;
    }
    (result, kept)
}

/// Length and text of a Pi-recognized ANSI/OSC/APC sequence starting at `pos`.
fn ansi_at(text: &str, pos: usize) -> Option<(&str, usize)> {
    let bytes = text.as_bytes();
    if bytes.get(pos) != Some(&0x1b) {
        return None;
    }
    match bytes.get(pos + 1) {
        Some(b'[') => {
            let mut end = pos + 2;
            while let Some(byte) = bytes.get(end) {
                end += 1;
                if matches!(byte, b'm' | b'G' | b'K' | b'H' | b'J') {
                    return Some((&text[pos..end], end - pos));
                }
            }
            None
        }
        Some(b']' | b'_') => {
            let mut end = pos + 2;
            while let Some(byte) = bytes.get(end) {
                if *byte == 0x07 {
                    return Some((&text[pos..end + 1], end + 1 - pos));
                }
                if *byte == 0x1b && bytes.get(end + 1) == Some(&b'\\') {
                    return Some((&text[pos..end + 2], end + 2 - pos));
                }
                end += 1;
            }
            None
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Footer {
        Footer {
            cwd: "/tmp/project".into(),
            home: Some("/tmp".into()),
            git: Git {
                paths: None,
                branch: Some("main".into()),
            },
            title: Some("Demo".into()),
            totals: Totals {
                input: 100,
                output: 10,
                cache_read: 50,
                cache_write: 50,
                cost: 0.12,
                timp_unknown: 0,
            },
            model_cost: 0.12,
            other_model_cost: 0.,
            timp_charge: None,
            latest_cache_hit: Some(25.),
            context_available: true,
            context_percent: Some(11.),
            context_window: 1000,
            auto_compact: true,
            model: Some(Model {
                provider: "mock".into(),
                id: "echo-a".into(),
                reasoning: true,
                thinking: Some("medium".into()),
            }),
            routed: None,
            provider_count: 1,
            subscription: false,
            price: Price::Free,
            service_tier: None,
            coordinator_profile: None,
            permission_mode: None,
            unprompted: false,
            planning: false,
            freehand: false,
            active_agent: None,
            subagents: None,
            status_line: None,
            custom: Vec::new(),
            live: false,
            shown: Shown::default(),
        }
    }

    #[test]
    fn timp_shows_the_answer_the_total_and_the_balance() {
        let balance = crate::timp_proxy::Balance { free: 4_980_000, locked: 20_000 };
        assert_eq!(
            timp_stats(Some(412), 0.001, 0, Some(balance), false),
            "Answer $0.000412 · Total $0.001 · Balance $4.98 + $0.02 deposited USDC"
        );
        assert_eq!(timp_stats(None, 0., 0, None, true), "Total $0.00 USDC · not ready, see /timp");
        assert_eq!(timp_stats(Some(412), 0.001, 1, None, false), "Answer $0.000412 · Total $0.001 + 1 unknown USDC");
        let mut totals = Totals::default();
        for usage in [json::object! {timpUnknown: 1}, json::object! {timpUnknown: 1}, json::object! {timpUnknown: -1, timpCharge: 412}, json::object! {timpCharge: 5}] {
            totals.add(&usage);
        }
        assert_eq!(totals.timp_unknown, 1, "an answer settles the unknown cost of its earlier attempt");
        let mut footer = sample();
        footer.model.as_mut().unwrap().provider = crate::timp::ID.into();
        footer.timp_charge = Some(412);
        footer.totals.cost = 0.000412;
        let line = &plain(&footer, 160)[1];
        assert!(line.contains("Answer $0.000412 · Total $0.000412"), "{line}");
    }

    fn plain(footer: &Footer, width: usize) -> Vec<String> {
        footer.render(width, &Markdown::with_styles(false), None)
    }

    /// A real background command of one test adds a row to every footer drawn meanwhile.
    fn one_at_a_time() -> std::sync::MutexGuard<'static, ()> {
        static TURN: std::sync::Mutex<()> = std::sync::Mutex::new(());
        TURN.lock().unwrap_or_else(|e| e.into_inner())
    }

    #[test]
    fn secret_shield_badge_is_limited_to_enabled_freepi_and_fits_narrow_footers() {
        struct RestoreShield(bool);
        impl Drop for RestoreShield {
            fn drop(&mut self) {
                crate::freepi::shield::set_enabled(self.0);
            }
        }

        let restore = RestoreShield(crate::freepi::shield::enabled());
        let mut footer = sample();

        crate::freepi::shield::set_enabled(true);
        assert!(plain(&footer, 100).iter().all(|line| !line.contains("Shield")));

        footer.model.as_mut().unwrap().provider = crate::freepi::PROVIDER_ID.into();
        crate::freepi::shield::set_enabled(false);
        assert!(plain(&footer, 100).iter().all(|line| !line.contains("Shield")));

        crate::freepi::shield::set_enabled(true);
        assert!(plain(&footer, 100).iter().any(|line| line.contains("Shield")));
        assert!(plain(&footer, 16)
            .iter()
            .all(|line| crate::width::visible_width(line) <= 16));

        drop(restore);
    }

    #[cfg(unix)]
    #[test]
    fn text_from_outside_cannot_send_terminal_commands_through_the_footer() {
        let _turn = one_at_a_time();
        let hostile = |name: &str| format!("{name}\x1b]0;pwned\x07\u{9d}0;c1\u{9c}\r\n\u{9b}2J");
        let mut footer = sample();
        footer.cwd = hostile("/tmp/dir").into();
        footer.git.branch = Some(hostile("branch"));
        footer.model = Some(Model {
            provider: hostile("prov"),
            id: hostile("model"),
            reasoning: true,
            thinking: Some(hostile("think")),
        });
        footer.routed = Some(Model {
            provider: "p".into(),
            id: hostile("routed"),
            reasoning: true,
            thinking: Some(hostile("deep")),
        });
        footer.provider_count = 2;
        footer.active_agent = Some(hostile("helper"));
        let shell = crate::shell::test_settings(std::env::current_dir().unwrap(), None, None, Vec::new());
        let job = crate::background_shells::manager()
            .spawn(false, &shell, "sleep 30", Some(&hostile("job")))
            .unwrap();
        let lines = plain(&footer, 400);
        crate::background_shells::manager().stop(&job.id).unwrap();
        let shown = lines.join("\n");
        for name in ["dir", "branch", "prov", "model", "think", "routed", "deep", "helper", "background command"] {
            assert!(shown.contains(name), "{name}: {shown:?}");
        }
        assert!(!lines.iter().any(|line| line.chars().any(char::is_control)), "{lines:?}");
    }

    #[test]
    fn abbreviates_only_descendants_of_home() {
        assert_eq!(
            format_cwd(Path::new("/home/user2"), Some(Path::new("/home/user"))),
            "/home/user2"
        );
        assert_eq!(
            format_cwd(Path::new("/home/user"), Some(Path::new("/home/user"))),
            "~"
        );
        assert_eq!(
            format_cwd(
                Path::new("/home/user/project"),
                Some(Path::new("/home/user"))
            ),
            format!("~{}project", std::path::MAIN_SEPARATOR)
        );
    }

    #[test]
    fn preserves_cwd_spelling_when_no_abbreviation_applies() {
        let path = Path::new("/elsewhere/../outside");
        assert_eq!(format_cwd(path, None), "/elsewhere/../outside");
        assert_eq!(
            format_cwd(path, Some(Path::new("/home/person"))),
            "/elsewhere/../outside"
        );
    }

    #[cfg(windows)]
    #[test]
    fn abbreviates_windows_home_case_insensitively() {
        assert_eq!(
            format_cwd(
                Path::new(r"C:\Users\ME\Project"),
                Some(Path::new(r"c:\users\me"))
            ),
            r"~\Project"
        );
        assert_eq!(
            format_cwd(
                Path::new(r"\\Host\Share\Me\Project"),
                Some(Path::new(r"\\host\share\me"))
            ),
            r"~\Project"
        );
    }

    #[test]
    fn the_title_is_one_clean_line_and_a_command_is_none() {
        let mut footer = sample();
        assert_eq!(footer.title().as_deref(), Some("Demo"));
        footer.title_from("later message");
        assert_eq!(footer.title().as_deref(), Some("Demo"), "the first message or name stays");
        for (typed, title) in [("/compact", None), ("!ls", None), ("/plan a login page", Some("a login page")), ("fix\r\n  the \x1b]0;pwned\x07\x1b[31mlogin", Some("fix the login"))] {
            footer.title = None;
            footer.title_from(typed);
            assert_eq!(footer.title().as_deref(), title, "{typed}");
        }
    }

    #[test]
    fn wide_branch_and_model_names_stay_within_width() {
        let width = 60;
        let mut footer = sample();
        footer.git.branch =
            Some("a-very-wide-branch-name-that-definitely-cannot-fit-at-all".into());
        let lines = plain(&footer, width);
        assert!(
            lines
                .iter()
                .all(|line| crate::width::visible_width(line) <= width)
        );
        assert!(lines[0].ends_with("...\x1b[0m"), "{:?}", lines[0]);

        footer.provider_count = 4;
        footer.model = Some(Model {
            provider: "wide-provider".into(),
            id: "a-very-wide-model-name-that-cannot-fit".into(),
            reasoning: true,
            thinking: Some("high".into()),
        });
        let line = &plain(&footer, width)[1];
        assert_eq!(crate::width::visible_width(line), width, "{line:?}");
        assert!(line.contains("11.0%/1.0k"), "{line:?}");
    }

    #[test]
    fn kimi_coding_is_subscription_backed_without_oauth_metadata() {
        assert!(using_subscription("kimi-coding", &Default::default()));
    }

    #[test]
    fn renders_pwd_stats_and_model_like_pi() {
        let lines = plain(&sample(), 100);
        assert_eq!(
            lines[0],
            format!("~{}project (main)", std::path::MAIN_SEPARATOR)
        );
        let left = "↑100 ↓10 R50 W50 CH25.0% $0.120 11.0%/1.0k (auto-compact)";
        assert_eq!(
            lines[1],
            format!(
                "{left}{}echo-a • medium",
                " ".repeat(100 - crate::width::visible_width(left) - 15)
            )
        );
    }

    #[test]
    fn shows_provider_when_the_scope_has_more_than_one() {
        let mut footer = sample();
        footer.provider_count = 2;
        let line = &plain(&footer, 100)[1];
        assert!(line.contains("(mock) echo-a • medium"), "{line}");
    }

    #[test]
    fn switched_models_separate_current_model_cost_from_session_total() {
        // Switching from a $9.865 paid model to a free model shows `free ($9.865 session)`.
        let mut footer = sample();
        footer.totals.cost = 9.865;
        footer.model_cost = 0.;
        footer.other_model_cost = 9.865;
        footer.price = Price::Free;
        let line = &plain(&footer, 140)[1];
        assert!(line.contains("free ($9.865 session)"), "{line}");

        // Switching to a paid model that has spent $0.042 shows `$0.042 ($9.907 session)`.
        footer.totals.cost = 9.907;
        footer.model_cost = 0.042;
        footer.price = Price::Paid;
        let line = &plain(&footer, 140)[1];
        assert!(line.contains("$0.042 ($9.907 session)"), "{line}");

        // Switching to a subscription model shows `sub ($9.865 session)` when $0 spent on it.
        footer.totals.cost = 9.865;
        footer.model_cost = 0.;
        footer.subscription = true;
        let line = &plain(&footer, 140)[1];
        assert!(line.contains("sub ($9.865 session)"), "{line}");
    }

    #[test]
    fn subscription_cost_and_routed_models_use_pi_suffixes() {
        let mut footer = sample();
        footer.subscription = true;
        footer.routed = Some(Model {
            provider: "physical".into(),
            id: "gpt-5.6-luna".into(),
            reasoning: true,
            thinking: Some("medium".into()),
        });
        footer.model.as_mut().unwrap().id = "auto".into();
        let line = &plain(&footer, 120)[1];
        assert!(line.contains("$0.120 (sub)"), "{line}");
        assert!(
            line.contains("auto • medium → gpt-5.6-luna • medium"),
            "{line}"
        );
    }

    #[test]
    fn paid_models_show_their_cost_from_the_start() {
        let mut footer = sample();
        footer.totals.cost = 0.;
        assert!(!plain(&footer, 120)[1].contains('$'));
        footer.price = Price::Paid;
        assert!(plain(&footer, 120)[1].contains("$0.000"));
        footer.price = Price::Unknown;
        assert!(plain(&footer, 120)[1].contains("cost unknown"));
        // A long path-like id gives way before the cost does.
        footer.model.as_mut().unwrap().id = "accounts/fireworks/routers/deepseek-v4p1-flash-1214-ultrafast".into();
        let line = &plain(&footer, 100)[1];
        assert!(line.contains("cost unknown") && line.contains(" deepseek-v4p1-flash-1214-ultrafast"), "{line}");
        let none = json::object! {cost:{input:0,output:0}};
        let of = |cost: &json::JsonValue, provider, id| Price::of(cost, provider, id);
        assert!(of(&json::object! {cost:{input:1,output:2}}, "fireworks", "x") == Price::Paid);
        assert!(of(&none, "fireworks", "accounts/fireworks/routers/new") == Price::Unknown);
        assert!(of(&none, "openrouter", "some/model:free") == Price::Free);
        assert!(of(&none, "my-local-server", "qwen") == Price::Free);
    }

    #[test]
    fn non_default_permission_mode_leads_the_stats_line() {
        let mut footer = sample();
        assert!(!plain(&footer, 120)[1].contains("ask me first"));
        footer.permission_mode = Some("Ask me first");
        let line = &plain(&footer, 120)[1];
        assert!(line.starts_with("ask me first "), "{line}");
        // Narrow terminals cut from the end, so the badge stays.
        assert!(plain(&footer, 20)[1].starts_with("ask me first"));
        footer.planning = true;
        for width in [120, 60] {
            let line = &plain(&footer, width)[1];
            assert!(line.starts_with("ask me first planning "), "{line}");
        }
        (footer.permission_mode, footer.unprompted) = (None, true);
        footer.model.as_mut().unwrap().id = "devstral-medium-latest".into();
        let line = &plain(&footer, 60)[1];
        assert!(line.starts_with("run freely planning") && line.contains("devstral-medium-latest"), "{line}");
        // The same words at every width.
        let line = &plain(&footer, 140)[1];
        assert!(line.starts_with("run freely planning") && line.contains("devstral-medium-latest"), "{line}");
        let line = &plain(&footer, 120)[1];
        assert!(line.starts_with("run freely planning") && line.contains("devstral-medium-latest"), "{line}");
    }

    #[test]
    fn a_narrow_footer_drops_counts_before_the_unprompted_warning() {
        let mut footer = sample();
        footer.unprompted = true;
        footer.model.as_mut().unwrap().id = "anthropic/claude-sonnet-4.5".into();
        let line = &plain(&footer, 58)[1];
        assert!(line.contains("run freely") && line.contains("claude-sonnet-4.5"), "{line}");
        // The thinking level goes before the warning does.
        footer.model.as_mut().unwrap().id = "kimi-k2.6".into();
        let model = footer.model.as_mut().unwrap();
        (model.reasoning, model.thinking) = (true, Some("medium".into()));
        let line = &plain(&footer, 40)[1];
        assert!(line.contains("run freely") && line.contains("kimi-k2.6"), "{line}");
        footer.planning = true;
        for width in [40, 44, 60] {
            let line = &plain(&footer, width)[1];
            assert!(line.contains("run freely") && line.contains("kimi-k2.6"), "{width}: {line}");
        }
    }

    #[test]
    fn a_narrow_footer_keeps_the_agent_in_charge() {
        let mut footer = sample();
        footer.unprompted = true;
        footer.active_agent = Some("pirate".into());
        footer.model.as_mut().unwrap().id = "deepseek/deepseek-v4.1-flash-1214".into();
        for width in [60, 80, 100, 140] {
            let line = &plain(&footer, width)[1];
            assert!(line.contains("run freely") && line.contains("deepseek"), "{width}: {line}");
            assert!(line.ends_with("• agent:pirate"), "{width}: {line}");
        }
        footer.active_agent = Some("coordinator".into());
        for (unprompted, mode, says) in [(true, None, "run freely"), (false, Some("Ask me first"), "ask me first")] {
            (footer.unprompted, footer.permission_mode) = (unprompted, mode);
            for width in [40, 50, 52] {
                let line = &plain(&footer, width)[1];
                assert!(line.starts_with(says) && line.ends_with("agent:coordinator"), "{width}: {line}");
            }
        }
    }

    #[test]
    fn null_context_percent_is_question_mark_without_auto_suffix() {
        let mut footer = sample();
        footer.context_percent = None;
        footer.auto_compact = false;
        let line = &plain(&footer, 120)[1];
        assert!(line.contains("?/1.0k"), "{line}");
        assert!(!line.contains("(auto-compact)"), "{line}");
    }

    #[test]
    fn statuses_are_truncated_with_an_ellipsis() {
        let _turn = one_at_a_time();
        let footer = sample();
        let width = 20;
        let lines = footer.render(
            width,
            &Markdown::with_styles(false),
            Some("First status Second status"),
        );
        assert_eq!(lines.len(), 3);
        assert_eq!(crate::width::visible_width(&lines[2]), width);
        assert!(lines[2].ends_with("...\x1b[0m"), "{:?}", lines[2]);
    }

    #[test]
    fn truncation_tracks_wide_graphemes_and_ansi() {
        assert_eq!(truncate("한글한글", 4, ""), "한글\x1b[0m");
        assert_eq!(truncate("한글한글", 5, "..."), "한\x1b[0m...\x1b[0m");
        let styled = "\x1b[31mabcdef\x1b[0m";
        let clipped = truncate(styled, 4, "...");
        assert_eq!(crate::width::visible_width(&clipped), 4);
        assert!(clipped.contains("a"));
        assert!(clipped.ends_with("\x1b[0m...\x1b[0m"));
    }

    #[test]
    fn branch_reader_handles_regular_and_detached_heads() {
        let root = std::env::temp_dir().join(format!(
            "pi-footer-branch-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(root.join(".git")).unwrap();
        std::fs::write(root.join(".git/HEAD"), "ref: refs/heads/topic\n").unwrap();
        let paths = find_git_paths(&root).unwrap();
        assert_eq!(read_branch(Some(&paths)).as_deref(), Some("topic"));
        std::fs::write(root.join(".git/HEAD"), "0123456789abcdef\n").unwrap();
        assert_eq!(read_branch(Some(&paths)).as_deref(), Some("detached"));

        std::fs::create_dir_all(root.join("worktree-meta")).unwrap();
        std::fs::write(root.join("worktree-meta/HEAD"), "ref: refs/heads/wt\n").unwrap();
        std::fs::remove_dir_all(root.join(".git")).unwrap();
        std::fs::write(root.join(".git"), "gitdir: worktree-meta\n").unwrap();
        let paths = find_git_paths(&root).unwrap();
        assert_eq!(read_branch(Some(&paths)).as_deref(), Some("wt"));
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn render_padded_insets_both_edges_and_preserves_width() {
        let _turn = one_at_a_time();
        let footer = sample();
        let theme = Markdown::with_styles(false);
        let unpadded = footer.render_padded(80, 0, &theme, None);
        assert_eq!(unpadded, footer.render(80, &theme, None));

        let padded = footer.render_padded(80, 1, &theme, None);
        assert_eq!(padded.len(), 2);
        assert!(padded[0].starts_with(' ') && padded[0].ends_with(' '));
        assert!(padded[1].starts_with(' ') && padded[1].ends_with(' '));
        assert_eq!(crate::width::visible_width(&padded[1]), 80);

        let padded2 = footer.render_padded(80, 2, &theme, None);
        assert!(padded2[0].starts_with("  ") && padded2[0].ends_with("  "));
        assert_eq!(crate::width::visible_width(&padded2[1]), 80);
    }

    #[test]
    fn the_thinking_level_shows_at_every_width_that_shows_it_narrower() {
        let mut footer = sample();
        (footer.cwd, footer.title, footer.totals) = (".".into(), None, Totals::default());
        footer.context_window = 1_000_000;
        footer.auto_compact = true;
        footer.price = Price::Paid;
        footer.unprompted = true;
        (footer.context_percent, footer.latest_cache_hit) = (Some(0.), None);
        footer.model = Some(Model {
            provider: "openrouter".into(),
            id: "anthropic/claude-sonnet-4.5".into(),
            reasoning: true,
            thinking: Some("medium".into()),
        });
        let theme = Markdown::default();
        for width in 60..=120 {
            let line = footer.render(width, &theme, None).join("\n");
            assert!(line.contains("• medium"), "{width}: {line}");
        }
    }

    #[test]
    fn custom_status_lines_are_shown_after_the_built_in_footer_and_clipped_to_the_width() {
        let _turn = one_at_a_time();
        let mut footer = sample();
        let theme = Markdown::default();
        let base = footer.render(60, &theme, None).len();
        footer.custom = vec!["\x1b[32mbuild ok\x1b[0m".to_owned(), "x".repeat(200)];
        let lines = footer.render(60, &theme, None);
        assert_eq!(lines.len(), base + 2);
        assert!(lines[base].contains("build ok"));
        assert!(crate::width::visible_width(&lines[base + 1]) <= 60, "{}", lines[base + 1]);
    }
}
