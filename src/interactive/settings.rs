//! Settings whose runtime behavior is implemented by the native harness.
//!
//! Labels, order, values, and defaults follow Pi 1.0.0's settings selector.
//! The install telemetry preference is stored locally.
mod theme;
pub(crate) use theme::completion_themes;

use super::{Agent, Error, Events};
use crate::session_picker::{
    SettingChoices as Choices, SettingRow, SettingsHandler, settings_menu,
};
use crate::terminal::Terminal;
use json::JsonValue as Value;

const MODEL_THINKING_DESCRIPTION: &str = "Override the default thinking level for specific models.";
const BOOLEANS: &[&str] = &["true", "false"];
const QUEUE: &[&str] = &["one-at-a-time", "all"];
const EDITOR_PADDING: &[&str] = &["0", "1", "2", "3"];
const BOTTOM_MARGIN: &[&str] = &["0", "1", "2"];
const IMAGE_WIDTH: &[&str] = &["60", "80", "120"];
const OUTPUT_PADDING: &[&str] = &["0", "1"];
const AUTOCOMPLETE: &[&str] = &["3", "5", "7", "10", "15", "20"];
const TRUST_LABELS: &[&str] = &["ask", "always trust", "never trust"];
const DOUBLE_ESCAPE: &[&str] = &["tree", "fork", "none"];
const TREE_FILTER: &[&str] = &["default", "no-tools", "user-only", "labeled-only", "all"];
const TUI_MODES: &[&str] = &["regular", "fullscreen"];
const EXIT_OUTPUT: &[&str] = &["transcript", "resume-hint"];
const SCROLLBARS: &[&str] = &["auto", "always", "hidden"];
const SERVICE_TIERS: &[&str] = &["off", "fast", "ultrafast", "priority", "flex"];
const SUBAGENT_DEPTHS: &[&str] = &["1", "2", "3", "4", "5"];
const HOT_RELOAD_POLICIES: &[&str] = &["ask", "auto", "deny"];
const PERMISSION_MODES: &[&str] = &["unrestricted", "ask", "auto", "read-only"];

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Bool,
    Text,
    Int,
    HttpIdle,
    Quiet,
    Trust,
    Wheel,
}

struct Setting {
    id: &'static str,
    path: &'static [&'static str],
    label: &'static str,
    description: &'static str,
    choices: Choices,
    kind: Kind,
}

const SETTINGS: &[Setting] = &[
    Setting {
        id: "autocompact",
        path: &["compaction", "enabled"],
        label: "Auto-compact",
        description: "Automatically compact context when it gets too large",
        choices: Choices::Static(BOOLEANS),
        kind: Kind::Bool,
    },
    Setting {
        id: "idle-compaction",
        path: &["idleCompaction"],
        label: "Idle compaction",
        description: "Save notes and shorten a long idle chat so returning to it costs less. Requires Auto-compact.",
        choices: Choices::Static(BOOLEANS),
        kind: Kind::Bool,
    },
    Setting {
        id: "free-mode-at-startup",
        path: &["freeModeAtStartup"],
        label: "Free Mode at startup",
        description: "Start with FreePi, the free ad-supported models, when you have not chosen a model.",
        choices: Choices::Static(BOOLEANS),
        kind: Kind::Bool,
    },
    Setting {
        id: "color-blind",
        path: &["colorBlindFriendly"],
        label: "Color-blind friendly colors",
        description: "Show success and added lines in blue instead of green, so they differ from errors",
        choices: Choices::Static(BOOLEANS),
        kind: Kind::Bool,
    },
    Setting {
        id: "show-images",
        path: &["terminal", "showImages"],
        label: "Show images",
        description: "Render images inline in terminal",
        choices: Choices::Static(BOOLEANS),
        kind: Kind::Bool,
    },
    Setting {
        id: "image-width",
        path: &["terminal", "imageWidthCells"],
        label: "Image width",
        description: "Preferred inline image width in terminal cells",
        choices: Choices::Static(IMAGE_WIDTH),
        kind: Kind::Int,
    },
    Setting {
        id: "auto-resize-images",
        path: &["images", "autoResize"],
        label: "Auto-resize images",
        description: "Resize large images to 2000x2000 max for better model compatibility",
        choices: Choices::Static(BOOLEANS),
        kind: Kind::Bool,
    },
    Setting {
        id: "block-images",
        path: &["images", "blockImages"],
        label: "Block images",
        description: "Prevent images from being sent to LLM providers",
        choices: Choices::Static(BOOLEANS),
        kind: Kind::Bool,
    },
    Setting {
        id: "skill-commands",
        path: &["enableSkillCommands"],
        label: "Skill commands",
        description: "Register skills as /skill:name commands",
        choices: Choices::Static(BOOLEANS),
        kind: Kind::Bool,
    },
    Setting {
        id: "autocomplete-max-visible",
        path: &["autocompleteMaxVisible"],
        label: "Autocomplete max items",
        description: "Max visible items in autocomplete dropdown (3-20)",
        choices: Choices::Static(AUTOCOMPLETE),
        kind: Kind::Int,
    },
    Setting {
        id: "steering-mode",
        path: &["steeringMode"],
        label: "Steering mode",
        description: "Messages you send while Typo works: hand them over one at a time, or all at once.",
        choices: Choices::Static(QUEUE),
        kind: Kind::Text,
    },
    Setting {
        id: "follow-up-mode",
        path: &["followUpMode"],
        label: "Follow-up mode",
        description: "Messages queued with Alt+Enter for afterwards: one at a time, or all at once.",
        choices: Choices::Static(QUEUE),
        kind: Kind::Text,
    },
    Setting {
        id: "transport",
        path: &["transport"],
        label: "Transport",
        description: "How Typo connects to the provider. Leave it on auto unless replies fail.",
        choices: Choices::Static(&["sse", "websocket", "websocket-cached", "auto"]),
        kind: Kind::Text,
    },
    Setting {
        id: "http-idle-timeout",
        path: &["httpIdleTimeoutMs"],
        label: "HTTP idle timeout",
        description: "Maximum idle gap while waiting for HTTP headers or body chunks. Disable for local models that pause longer than five minutes.",
        choices: Choices::Static(crate::provider::http_idle::LABELS),
        kind: Kind::HttpIdle,
    },
    Setting {
        id: "cache-warming-mode",
        path: &["cacheWarming"],
        label: "Cache warming",
        description: "Keep the provider's cache fresh: never, while working, or also between messages. It can cost more.",
        choices: Choices::Static(&["off", "streaming", "idle"]),
        kind: Kind::Text,
    },
    Setting {
        id: "hide-thinking",
        path: &["hideThinkingBlock"],
        label: "Hide thinking",
        description: "Hide thinking blocks in assistant responses",
        choices: Choices::Static(BOOLEANS),
        kind: Kind::Bool,
    },
    Setting {
        id: "sound",
        path: &["sound"],
        label: "Sound level",
        description: "Sound cues: off, on (start, finish, errors) or max (also clicks).",
        choices: Choices::Static(&["off", "on", "max"]),
        kind: Kind::Text,
    },
    Setting {
        id: "cache-miss-notices",
        path: &["showCacheMissNotices"],
        label: "Cache miss notices",
        description: "Say in the chat when a reply cost more because the provider's cache had expired.",
        choices: Choices::Static(BOOLEANS),
        kind: Kind::Bool,
    },
    Setting {
        id: "collapse-changelog",
        path: &["collapseChangelog"],
        label: "Collapse changelog",
        description: "Show condensed changelog after updates",
        choices: Choices::Static(BOOLEANS),
        kind: Kind::Bool,
    },
    Setting {
        id: "quiet-startup",
        path: &["quietStartup"],
        label: "Quiet startup",
        description: "What to hide when Typo starts: everything (on), all but the header, or nothing (off).",
        choices: Choices::Static(&["true", "header", "false"]),
        kind: Kind::Quiet,
    },
    Setting {
        id: "default-project-trust",
        path: &["defaultProjectTrust"],
        label: "Default project trust",
        description: "Fallback behavior when no extension or saved trust decision decides project trust",
        choices: Choices::Static(TRUST_LABELS),
        kind: Kind::Trust,
    },
    Setting {
        id: "double-escape-action",
        path: &["doubleEscapeAction"],
        label: "Double-escape action",
        description: "What pressing Esc twice on an empty message does: open the session tree, fork, or nothing.",
        choices: Choices::Static(DOUBLE_ESCAPE),
        kind: Kind::Text,
    },
    Setting {
        id: "tree-filter-mode",
        path: &["treeFilterMode"],
        label: "Tree filter mode",
        description: "Which messages /tree, the map of this session's branches, shows first.",
        choices: Choices::Static(TREE_FILTER),
        kind: Kind::Text,
    },
    Setting {
        id: "model-thinking",
        path: &["modelThinkingLevels"],
        label: "Default thinking level per model",
        description: MODEL_THINKING_DESCRIPTION,
        choices: Choices::Submenu,
        kind: Kind::Text,
    },
    Setting {
        id: "tui-mode",
        path: &["tuiMode"],
        label: "TUI mode",
        description: "Fullscreen takes over the window; regular keeps the terminal's normal scrolling.",
        choices: Choices::Static(TUI_MODES),
        kind: Kind::Text,
    },
    Setting {
        id: "fullscreen-exit-output",
        path: &["fullscreenExitOutput"],
        label: "Fullscreen exit output",
        description: "On leaving fullscreen, print the chat, or only how to resume it.",
        choices: Choices::Static(EXIT_OUTPUT),
        kind: Kind::Text,
    },
    Setting {
        id: "fullscreen-scrollbar",
        path: &["fullscreenScrollbar"],
        label: "Fullscreen scrollbar",
        description: "Scrollbar behavior in fullscreen mode; has no effect in regular mode",
        choices: Choices::Static(SCROLLBARS),
        kind: Kind::Text,
    },
    Setting {
        id: "fullscreen-copy-on-select",
        path: &["fullscreenCopyOnSelect"],
        label: "Fullscreen copy on select",
        description: "Automatically copy selected text in fullscreen mode; disable to copy selections with Ctrl+X",
        choices: Choices::Static(BOOLEANS),
        kind: Kind::Bool,
    },
    Setting {
        id: "fullscreen-wheel-scroll-lines",
        path: &["fullscreenWheelScrollLines"],
        label: "Fullscreen wheel scrolling",
        description: "Lines per mouse-wheel event in fullscreen mode; 'auto' speeds up fast wheel spins where the terminal does not",
        choices: Choices::Dynamic(wheel_choices),
        kind: Kind::Wheel,
    },
    Setting {
        id: "theme",
        path: &["theme"],
        label: "Theme",
        description: "Color theme for the interface",
        choices: Choices::Submenu,
        kind: Kind::Text,
    },
    Setting {
        id: "service-tier",
        path: &["serviceTier"],
        label: "Service tier / Fast mode",
        description: "Faster replies where the provider offers them, usually at a higher price (/fast).",
        choices: Choices::Static(SERVICE_TIERS),
        kind: Kind::Text,
    },
    Setting {
        id: "max-subagent-depth",
        path: &["maxSubagentDepth"],
        label: "Max subagent depth",
        description: "How many levels of agents may start more agents.",
        choices: Choices::Static(SUBAGENT_DEPTHS),
        kind: Kind::Int,
    },
    Setting {
        id: "peer-bus",
        path: &["peerBus"],
        label: "Workspace peer bus",
        description: "Let Typo windows open in this folder send messages to each other (/peers).",
        choices: Choices::Static(BOOLEANS),
        kind: Kind::Bool,
    },
    Setting {
        id: "hot-reload-policy",
        path: &["hotReloadPolicy"],
        label: "Hot reload policy",
        description: "When Typo wants to change itself and reload: ask you first, do it, or refuse.",
        choices: Choices::Static(HOT_RELOAD_POLICIES),
        kind: Kind::Text,
    },
    Setting {
        id: "allow-self-binary-exec",
        path: &["allowSelfBinaryExec"],
        label: "Allow self binary exec",
        description: "With reload set to auto, also let Typo replace its own running program.",
        choices: Choices::Static(BOOLEANS),
        kind: Kind::Bool,
    },
    Setting {
        id: "fullscreen-bottom-margin",
        path: &["fullscreenBottomMargin"],
        label: "Fullscreen bottom margin",
        description: "Blank breathing rows below the footer in fullscreen mode (0-2)",
        choices: Choices::Static(BOTTOM_MARGIN),
        kind: Kind::Int,
    },
    Setting {
        id: "show-response-stats",
        path: &["showResponseStats"],
        label: "Show response stats",
        description: "Show tokens/sec, elapsed duration, and finish date/time after assistant responses",
        choices: Choices::Static(BOOLEANS),
        kind: Kind::Bool,
    },
    Setting {
        id: "spend-limit",
        path: &[crate::spend_limit::KEY],
        label: "Spending limit per session",
        description: "Pause and ask once a session has spent this much. For models billed per token.",
        choices: Choices::Submenu,
        kind: Kind::Text,
    },
    Setting {
        id: "permission-mode",
        path: &["permissionMode"],
        label: "Permission mode",
        description: "Run freely: no questions. Ask when risky: after a safety check. Ask me first. Look only: no writes. Kept for new sessions.",
        choices: Choices::Static(PERMISSION_MODES),
        kind: Kind::Text,
    },
    Setting {
        id: "show-hardware-cursor",
        path: &["showHardwareCursor"],
        label: "Show hardware cursor",
        description: "Also show the terminal's own cursor, which some keyboard input methods need.",
        choices: Choices::Static(BOOLEANS),
        kind: Kind::Bool,
    },
    Setting {
        id: "editor-padding",
        path: &["editorPaddingX"],
        label: "Editor padding",
        description: "Horizontal padding for input editor and footer (0-3)",
        choices: Choices::Static(EDITOR_PADDING),
        kind: Kind::Int,
    },
    Setting {
        id: "output-padding",
        path: &["outputPad"],
        label: "Output padding",
        description: "Horizontal padding for user messages, assistant messages, and thinking",
        choices: Choices::Static(OUTPUT_PADDING),
        kind: Kind::Int,
    },
    Setting {
        id: "clear-on-shrink",
        path: &["terminal", "clearOnShrink"],
        label: "Clear on shrink",
        description: "Wipe leftover lines when the screen gets shorter. It may flicker.",
        choices: Choices::Static(BOOLEANS),
        kind: Kind::Bool,
    },
    Setting {
        id: "terminal-progress",
        path: &["terminal", "showTerminalProgress"],
        label: "Terminal progress",
        description: "Show a busy mark on the terminal tab while Typo works.",
        choices: Choices::Static(BOOLEANS),
        kind: Kind::Bool,
    },
];

/// The values Typo cannot use in the user's and a trusted project's `settings.json`.
pub(crate) fn file_problems(cwd: &std::path::Path, project_trusted: bool) -> Vec<String> {
    let project = project_trusted.then(|| (".pi/settings.json", cwd.join(".pi")));
    let user = crate::resources::agent_dir().ok().map(|dir| ("settings.json", dir));
    user.into_iter()
        .chain(project)
        .flat_map(|(file, dir)| {
            // A file that cannot be read at all is reported elsewhere.
            let doc = crate::resources::config(&dir, "settings.json").unwrap_or(Value::Null);
            value_problems(&doc).into_iter().map(move |problem| format!("{file}: {problem}"))
        })
        .collect()
}

/// One line for each known key whose value cannot be used. The value itself is never quoted,
/// and unknown keys are left alone. `theme`, `permissionMode`, `sessionSpendLimit` and
/// `httpIdleTimeoutMs` are checked where they are read.
fn value_problems(doc: &Value) -> Vec<String> {
    fn one_of(value: &Value, choices: &[&str]) -> bool {
        value.as_str().is_some_and(|text| choices.contains(&text))
    }
    fn listed(choices: &[&str]) -> String {
        let quoted: Vec<_> = choices.iter().map(|choice| format!("\"{choice}\"")).collect();
        match quoted.split_last() {
            Some((last, rest)) if !rest.is_empty() => format!("{} or {last}", rest.join(", ")),
            _ => quoted.concat(),
        }
    }
    let mut problems: Vec<String> = Vec::new();
    let mut check = |key: &str, ok: bool, wanted: &str| {
        let line = format!("\"{key}\" must be {wanted}");
        if !ok && !problems.contains(&line) {
            problems.push(line);
        }
    };
    let levels = &crate::thinking::LEVELS[..];
    for setting in SETTINGS {
        if let [group, _] = setting.path {
            let value = &doc[*group];
            check(group, value.is_null() || value.is_object(), "an object, written in { }");
        }
        let value = setting.path.iter().fold(doc, |value, key| &value[*key]);
        if value.is_null() {
            continue;
        }
        let key = setting.path.join(".");
        match setting.kind {
            Kind::Bool => check(&key, value.is_boolean(), "true or false, without quotes"),
            Kind::Int => check(&key, value.as_u64().is_some(), "a number, without quotes"),
            Kind::Quiet => check(&key, value.is_boolean() || *value == "header", "true, false or \"header\""),
            Kind::Trust => {
                let choices = ["ask", "always", "never"];
                check(&key, one_of(value, &choices), &listed(&choices));
            }
            Kind::Wheel => check(&key, value.is_number() || *value == "auto", "a number or \"auto\""),
            Kind::HttpIdle => {}
            Kind::Text => match (setting.id, setting.choices) {
                ("permission-mode" | "spend-limit" | "theme", _) => {}
                ("model-thinking", _) => check(
                    &key,
                    value.is_object() && value.entries().all(|(_, level)| one_of(level, levels)),
                    &format!("an object whose values are {}", listed(levels)),
                ),
                // These also take the older spellings their own readers take.
                ("sound", Choices::Static(choices)) => check(
                    &key,
                    value.is_boolean() || value.as_str().and_then(crate::sound::SoundLevel::parse).is_some(),
                    &listed(choices),
                ),
                ("hot-reload-policy", Choices::Static(choices)) => check(
                    &key,
                    value.as_str().and_then(crate::hot_reload::HotReloadPolicy::parse).is_some(),
                    &listed(choices),
                ),
                ("service-tier", Choices::Static(choices)) => {
                    let known = value.as_str().map(|text| text.trim().to_ascii_lowercase()).is_some_and(|text| {
                        choices.contains(&text.as_str()) || matches!(text.as_str(), "" | "default" | "standard" | "auto" | "none")
                    });
                    check(&key, known, &listed(choices));
                }
                (_, Choices::Static(choices)) => check(&key, one_of(value, choices), &listed(choices)),
                _ => {}
            },
        }
    }
    // Keys without a row in `/settings`.
    let value = &doc["theme"];
    check("theme", value.is_null() || value.is_string(), "a theme name in quotes");
    for group in ["retry", "journal"] {
        let value = &doc[group];
        check(group, value.is_null() || value.is_object(), "an object, written in { }");
        let value = &value["enabled"];
        check(&format!("{group}.enabled"), value.is_null() || value.is_boolean(), "true or false, without quotes");
    }
    let value = &doc["retry"]["maxRetries"];
    check("retry.maxRetries", value.is_null() || value.as_u32().is_some(), "a number, without quotes");
    for key in ["baseDelayMs", "maxAgentDelayMs"] {
        let value = &doc["retry"][key];
        check(&format!("retry.{key}"), value.is_null() || value.as_u64().is_some(), "a number, without quotes");
    }
    let value = &doc["journal"]["intervalMinutes"];
    let ok = value.is_null() || value.as_u64().is_some_and(|n| (1..=1440).contains(&n));
    check("journal.intervalMinutes", ok, "a number from 1 to 1440, without quotes");
    let value = &doc["defaultThinkingLevel"];
    check("defaultThinkingLevel", value.is_null() || one_of(value, levels), &listed(levels));
    for key in ["defaultTools", "enabledModels"] {
        let value = &doc[key];
        let ok = value.is_null() || value.is_array() && value.members().all(Value::is_string);
        check(key, ok, "a list, such as [\"name\"]");
    }
    for key in ["maxSubagents", "maxSubagentsTotal"] {
        let value = &doc[key];
        check(key, value.is_null() || value.as_u64().is_some_and(|n| n > 0), "a number above 0, without quotes");
    }
    // The spellings `auto_update::Mode` reads.
    let value = &doc["autoUpdate"];
    let known = value.as_str().is_some_and(|text| {
        matches!(
            text.trim().to_ascii_lowercase().as_str(),
            "" | "install" | "on" | "true" | "1" | "yes" | "auto" | "notify" | "off" | "false" | "0" | "no" | "never"
                | "disabled" | "disable" | "none"
        )
    });
    check("autoUpdate", value.is_null() || value.is_boolean() || known, &listed(&["install", "notify", "off"]));
    problems
}

fn value(agent: &Agent, setting: &Setting) -> String {
    let settings = &agent.settings;
    match setting.id {
        "autocompact" => settings.auto_compaction.get().to_string(),
        "idle-compaction" => settings.idle_compaction.to_string(),
        "free-mode-at-startup" => settings.free_mode_at_startup.to_string(),
        "color-blind" => settings.color_blind.to_string(),
        "show-images" => settings.show_images.to_string(),
        "image-width" => settings.image_width_cells.to_string(),
        "auto-resize-images" => settings.resize_images.to_string(),
        "block-images" => settings.block_images.to_string(),
        "skill-commands" => settings.skill_commands.to_string(),
        "show-hardware-cursor" => settings.show_hardware_cursor.to_string(),
        "editor-padding" => settings.editor_padding_x.to_string(),
        "output-padding" => settings.output_pad.to_string(),
        "autocomplete-max-visible" => settings.autocomplete_max_visible.to_string(),
        "clear-on-shrink" => settings.clear_on_shrink.to_string(),
        "terminal-progress" => settings.show_terminal_progress.to_string(),
        "steering-mode" => QUEUE[usize::from(settings.queue_modes.all_steer)].into(),
        "follow-up-mode" => QUEUE[usize::from(settings.queue_modes.all_follow)].into(),
        "transport" => settings.transport.clone(),
        "http-idle-timeout" => crate::provider::http_idle::label(settings.http_timeouts.idle),
        "cache-warming-mode" => settings.cache_warming_mode.into(),
        "hide-thinking" => settings.hide_thinking.to_string(),
        "collapse-changelog" => settings.collapse_changelog.to_string(),
        "quiet-startup" => settings.quiet_startup.clone(),
        "default-project-trust" => match settings.default_project_trust.as_str() {
            "always" => TRUST_LABELS[1],
            "never" => TRUST_LABELS[2],
            _ => TRUST_LABELS[0],
        }
        .into(),
        "double-escape-action" => settings.double_escape_action.clone(),
        "tree-filter-mode" => settings.tree_filter_mode.clone(),
        "cache-miss-notices" => settings.show_cache_miss_notices.to_string(),
        "model-thinking" => super::settings_thinking::summary(agent),
        "tui-mode" => if settings.fullscreen {
            "fullscreen"
        } else {
            "regular"
        }
        .into(),
        "fullscreen-exit-output" => if settings.exit_transcript {
            "transcript"
        } else {
            "resume-hint"
        }
        .into(),
        "fullscreen-scrollbar" => match settings.fullscreen_scrollbar {
            crate::editor_viewport::Scrollbar::Always => "always",
            crate::editor_viewport::Scrollbar::Hidden => "hidden",
            crate::editor_viewport::Scrollbar::Auto => "auto",
        }
        .into(),
        "fullscreen-copy-on-select" => settings.fullscreen_copy_on_select.to_string(),
        "fullscreen-wheel-scroll-lines" => settings.fullscreen_wheel_scroll_lines.label(),
        "fullscreen-bottom-margin" => settings.fullscreen_bottom_margin.to_string(),
        "show-response-stats" => settings.show_response_stats.to_string(),
        "permission-mode" => agent.permissions.mode.as_str().into(),
        "spend-limit" => settings.spend_limit.map_or_else(|| "No limit".into(), crate::spend_limit::dollars),
        "theme" => agent
            .extension_commands()
            .active_theme()
            .or_else(|| settings.theme.clone())
            .unwrap_or_else(|| {
                if settings.fullscreen {
                    "obsidian".into()
                } else {
                    "system".into()
                }
            }),
        "service-tier" => settings
            .service_tier
            .clone()
            .unwrap_or_else(|| "off".into()),
        "max-subagent-depth" => agent.subagents.max_depth().to_string(),
        "peer-bus" => agent.subagents.peer_bus_enabled().to_string(),
        "hot-reload-policy" => settings.hot_reload_policy.as_str().into(),
        "allow-self-binary-exec" => settings.allow_self_binary_exec.to_string(),
        "sound" => crate::sound::level().as_str().into(),
        _ => unreachable!(),
    }
}

/// The row shows this session's mode; say so when new sessions start in another.
fn permission_mode_description(agent: &Agent) -> String {
    let description = SETTINGS.iter().find(|s| s.id == "permission-mode").map_or("", |s| s.description);
    let (cwd, trusted) = (&agent.settings.shell.cwd, agent.prompt_resources.trusted);
    let (Ok(dir), Ok(resources)) = (crate::resources::agent_dir(), crate::resources::Resources::load(cwd, Some(trusted))) else {
        return description.to_owned();
    };
    let mut start = crate::permissions::PermissionPolicy::at_start(&dir, cwd, trusted, &resources, None);
    start.ask_if_settings_unreadable(&dir, cwd, trusted);
    with_session_mode(description, agent.permissions.mode, &start)
}

// The text stays while the list is open, so it says how things stood when it opened.
fn with_session_mode(description: &str, session: crate::permissions::PermissionMode, start: &crate::permissions::PermissionPolicy) -> String {
    // With a mode Typo does not know, a new session refuses every tool and says why.
    if session == start.mode || start.broken.is_some() {
        return description.to_owned();
    }
    let held = start.mode != crate::permissions::PermissionMode::Unrestricted && start.project_mode == Some(start.mode);
    format!(
        "{description} When opened, only this session was on {}; new sessions {} {}",
        session.as_str(),
        // A looser choice in this row does not reach past the project's.
        if held { "here start on" } else { "start on" },
        if held { format!("{}, set by this project.", start.mode.as_str()) } else { format!("{}. Changing this row sets both.", start.mode.as_str()) },
    )
}

/// The row's text when the trusted project's `settings.json` sets the same key, which then wins
/// over what is chosen here. `theme` and the spending limit say so when they are changed, and
/// the other keys skipped are only read from the user's own file.
fn project_description(setting: &Setting, description: &str, project: &Value) -> Option<String> {
    let skipped = matches!(
        setting.id,
        "theme" | "spend-limit" | "default-project-trust" | "idle-compaction" | "free-mode-at-startup" | "cache-warming-mode"
    );
    let value = setting.path.iter().fold(project, |value, key| &value[*key]);
    (!skipped && !value.is_null()).then(|| {
        format!("This project's .pi/settings.json sets this and wins after a reload. {description}")
    })
}

fn wheel_choices(current: &str) -> Vec<String> {
    crate::wheel_scroll::WheelScrollLines::parse_label(current).choices()
}

/// Ask for an amount until it is one, save it, and use it from the next request.
fn spend_limit(agent: &mut Agent, sink: &Events, term: &mut Terminal) -> Result<Option<String>, Error> {
    use crate::spend_limit::{KEY, dollars, parse};
    let mut typed = agent.settings.spend_limit.map_or_else(String::new, |n| dollars(n)[1..].to_owned());
    let mut wrong = None;
    let limit = loop {
        let mut head: Vec<crate::session_picker::HeadRow> = vec![
            (crate::session_picker::plain, "Spending limit per session".into()),
            (crate::canvas::muted, "An amount in dollars, such as 5 or 0.50. Leave it empty for no limit.".into()),
        ];
        head.extend(wrong.take().map(|why| (crate::canvas::warning as fn(&str) -> String, why)));
        let hint = "Enter save   Esc back";
        let Some(entered) = crate::session_picker::line_input(term, &head, "› ", hint, &typed, true)? else {
            return Ok(None);
        };
        match parse(&entered) {
            Ok(limit) => break limit,
            Err(why) => (wrong, typed) = (Some(why), entered),
        }
    };
    crate::resources::update_global_settings(|settings| {
        match limit {
            Some(amount) => settings[KEY] = amount.into(),
            None => {
                settings.remove(KEY);
            }
        }
        Ok(())
    })?;
    // A trusted project may hold it lower than what was just chosen.
    let resources = crate::resources::Resources::load(&agent.settings.shell.cwd, Some(agent.prompt_resources.trusted))?;
    let lower = crate::spend_limit::from_json(resources.setting(KEY)).ok().flatten();
    let effective = match (limit, lower) {
        (Some(mine), Some(theirs)) => Some(mine.min(theirs)),
        (mine, theirs) => mine.or(theirs),
    };
    agent.set_spend_limit(effective);
    if effective != limit {
        let markdown = crate::interactive::markdown::Markdown::for_agent(agent);
        let text = format!("This project's settings set a limit of {}, which wins here.", dollars(effective.unwrap_or_default()));
        sink.notice(&crate::interactive::notice_text(&markdown, &text))?;
    }
    agent.tell_spend_gap(sink)?;
    Ok(Some(effective.map_or_else(|| "No limit".into(), dollars)))
}

struct Handler<'a> {
    agent: &'a mut Agent,
    sink: &'a Events,
    active: &'a [&'static Setting],
}

impl SettingsHandler for Handler<'_> {
    fn change(&mut self, index: usize, next: &str) -> Result<String, Error> {
        apply(self.agent, self.sink, self.active[index], next)
    }

    fn submenu(&mut self, index: usize, term: &mut Terminal) -> Result<Option<String>, Error> {
        match self.active[index].id {
            "model-thinking" => {
                super::settings_thinking::show(self.agent, self.sink, term)?;
                Ok(Some(value(self.agent, self.active[index])))
            }
            "spend-limit" => spend_limit(self.agent, self.sink, term),
            "theme" => {
                let result = theme::select(self.agent, self.sink, term, self.active[index]);
                self.agent.settings.theme_preview = None;
                if let Ok(Some(chosen)) = &result
                    && let Some(note) = theme::project_override(self.agent, chosen)
                {
                    let markdown = crate::interactive::markdown::Markdown::for_agent(self.agent);
                    self.sink.notice(&crate::interactive::notice_text(&markdown, &format!("{note}.")))?;
                }
                result
            }
            _ => Ok(None),
        }
    }
}

fn apply(agent: &mut Agent, sink: &Events, setting: &Setting, next: &str) -> Result<String, Error> {
    let path = setting.path;
    let saved = if setting.id == "autocompact" {
        agent.settings.auto_compaction.set(next == "true")?
    } else {
        let stored = match setting.kind {
            Kind::Bool => (next == "true").into(),
            Kind::Int => next.parse::<u64>().unwrap_or(0).into(),
            Kind::HttpIdle => crate::provider::http_idle::choice(next).into(),
            Kind::Quiet => match next {
                "true" => true.into(),
                "header" => "header".into(),
                _ => false.into(),
            },
            Kind::Trust => match next {
                "always trust" => "always".into(),
                "never trust" => "never".into(),
                _ => "ask".into(),
            },
            Kind::Text => next.into(),
            Kind::Wheel => crate::wheel_scroll::WheelScrollLines::parse_label(next).json(),
        };
        crate::resources::update_global_settings(|settings| {
            let mut field = settings;
            for name in path {
                if field.is_null() {
                    *field = Value::new_object();
                }
                if !field.is_object() {
                    return Err(format!("Expected {} settings to be an object", path[0]).into());
                }
                field = &mut field[*name];
            }
            *field = stored;
            Ok(())
        })?
    };
    match setting.id {
        "autocompact" => {}
        "idle-compaction" => agent.settings.idle_compaction = next == "true",
        "free-mode-at-startup" => agent.settings.free_mode_at_startup = next == "true",
        "color-blind" => agent.settings.color_blind = next == "true",
        "show-images" => agent.settings.show_images = next == "true",
        "image-width" => {
            agent.settings.image_width_cells = next.parse::<u64>().unwrap_or(60).max(1) as usize;
        }
        "auto-resize-images" => agent.settings.resize_images = next == "true",
        "block-images" => agent.settings.block_images = next == "true",
        "skill-commands" => agent.settings.skill_commands = next == "true",
        "show-hardware-cursor" => agent.settings.show_hardware_cursor = next == "true",
        "clear-on-shrink" => agent.settings.clear_on_shrink = next == "true",
        "fullscreen-copy-on-select" => agent.settings.fullscreen_copy_on_select = next == "true",
        "sound" => {
            if let Some(level) = crate::sound::SoundLevel::parse(next) {
                agent.settings.sound = level;
                crate::sound::set_level(level);
                match level {
                    crate::sound::SoundLevel::On => crate::sound::preview(crate::sound::Cue::Toggle),
                    crate::sound::SoundLevel::Max => crate::sound::preview(crate::sound::Cue::Bloom),
                    crate::sound::SoundLevel::Off => {}
                }
            }
        }
        "fullscreen-wheel-scroll-lines" => {
            agent.settings.fullscreen_wheel_scroll_lines = crate::wheel_scroll::WheelScrollLines::parse_label(next);
        }
        "editor-padding" => {
            agent.settings.editor_padding_x = next.parse().unwrap_or(1);
        }
        "fullscreen-bottom-margin" => {
            agent.settings.fullscreen_bottom_margin = next.parse::<usize>().unwrap_or(1).min(2);
        }
        "show-response-stats" => {
            agent.settings.show_response_stats = next == "true";
            sink.set_transcript_renderers(agent);
        }
        "permission-mode" => {
            if let Some(mode) = crate::permissions::PermissionMode::parse(next) {
                agent.permissions.mode = mode;
            }
        }
        "output-padding" => {
            agent.settings.output_pad = usize::from(next == "1");
        }
        "autocomplete-max-visible" => {
            agent.settings.autocomplete_max_visible =
                next.parse::<usize>().unwrap_or(5).clamp(3, 20);
        }
        "terminal-progress" => {
            agent.settings.show_terminal_progress = next == "true";
            sink.configure_terminal_progress(agent.settings.show_terminal_progress);
        }
        "steering-mode" => agent.settings.queue_modes.all_steer = next == "all",
        "follow-up-mode" => agent.settings.queue_modes.all_follow = next == "all",
        "transport" => {
            agent.settings.transport = next.into();
            if let Some(connection) = &mut agent.connection {
                connection.transport = next.into();
            }
        }
        "http-idle-timeout" => {
            agent.settings.http_timeouts.idle = crate::provider::http_idle::choice(next);
            if let Some(connection) = &mut agent.connection {
                connection.http_timeouts = agent.settings.http_timeouts;
            }
        }
        "cache-warming-mode" => {
            agent.settings.cache_warming_mode = match next {
                "idle" => "idle",
                "off" => "off",
                _ => "streaming",
            };
            agent
                .cache_warmer
                .reconcile(agent.settings.cache_warming_mode, false);
        }
        "hide-thinking" => agent.settings.hide_thinking = next == "true",
            "cache-miss-notices" => {
                agent.settings.set_cache_miss_notices_global(next == "true");
                sink.set_cache_miss_notices(agent.settings.show_cache_miss_notices);
            }
        "collapse-changelog" => agent.settings.collapse_changelog = next == "true",
        "quiet-startup" => {
            agent.settings.quiet_startup = next.into();
            agent.settings.show_startup_details = agent.settings.verbose || next == "false";
            agent.settings.show_startup_header = agent.settings.verbose || next != "true";
        }
        "default-project-trust" => {
            agent.settings.default_project_trust = match next {
                "always trust" => "always",
                "never trust" => "never",
                _ => "ask",
            }
            .into();
        }
        "double-escape-action" => agent.settings.double_escape_action = next.into(),
        "tree-filter-mode" => agent.settings.tree_filter_mode = next.into(),
        "tui-mode" => agent.settings.fullscreen = next == "fullscreen",
        "fullscreen-exit-output" => {
            agent.settings.exit_transcript = next == "transcript";
        }
        "fullscreen-scrollbar" => {
            agent.settings.fullscreen_scrollbar =
                crate::editor_viewport::Scrollbar::from_setting(next);
        }
        "theme" => {
            agent.settings.theme = Some(next.into());
            agent.settings.theme_preview = None;
            agent.extension_commands().clear_active_theme();
        }
        "service-tier" => {
            let norm = crate::agent::normalize_service_tier(Some(next));
            agent.settings.service_tier = norm.clone();
            if let Some(connection) = &mut agent.connection {
                connection.default_service_tier = norm;
            }
        }
        "max-subagent-depth" => {
            let depth = next.parse::<u32>().unwrap_or(3).clamp(1, 5);
            agent.subagents.set_max_depth(depth);
        }
        "peer-bus" => {
            let model = agent
                .connection
                .as_ref()
                .map(|c| format!("{}/{}", c.provider, c.model));
            let _ = agent.subagents.set_peer_bus_enabled(next == "true", model)?;
        }
        "hot-reload-policy" => {
            if let Some(policy) = crate::hot_reload::HotReloadPolicy::parse(next) {
                agent.settings.hot_reload_policy = policy;
            }
        }
        "allow-self-binary-exec" => {
            agent.settings.allow_self_binary_exec = next == "true";
        }
        _ => unreachable!(),
    }
    agent
        .extension_commands()
        .settings_changed(saved, &[path])?;
    Ok(value(agent, setting))
}

pub(super) fn show(agent: &mut Agent, sink: &Events) -> Result<(), Error> {
    let active: Vec<&Setting> = SETTINGS
        .iter()
        .filter(|setting| {
            !matches!(setting.id, "show-images" | "image-width")
                || agent
                    .settings
                    .image_protocol
                    .is_some_and(|protocol| protocol.available_in(agent.settings.fullscreen))
        })
        .collect();
    let bindings = crate::keybindings::Bindings::load(crate::terminal::Mode::InlineEditor);
    let key = bindings.label(
        crate::terminal::Key::Edit(crate::terminal::EditKey::App(
            crate::terminal::EditorEvent::CycleThinking,
        )),
        "shift+tab",
    );
    let key = crate::keybindings::format_keys(if key == "unbound" { "" } else { key }, true);
    let thinking_description = format!("{MODEL_THINKING_DESCRIPTION} {key} cycles in-session.");
    let freepi_account = crate::resources::agent_dir()
        .ok()
        .and_then(|dir| crate::freepi::credentials::load_credential(&dir, &crate::freepi::base_url()))
        .is_some();
    let mode_description = permission_mode_description(agent);
    // Empty unless the folder is trusted.
    let project = crate::resources::Resources::load(&agent.settings.shell.cwd, Some(agent.prompt_resources.trusted))
        .map_or(Value::Null, |resources| resources.project_settings);
    let project_notes: Vec<Option<String>> = active
        .iter()
        .map(|setting| {
            let description = match setting.id {
                "model-thinking" => &thinking_description,
                "permission-mode" => &mode_description,
                _ => setting.description,
            };
            project_description(setting, description, &project)
        })
        .collect();
    let mut rows: Vec<_> = active
        .iter()
        .zip(&project_notes)
        .map(|(setting, project_note)| SettingRow {
            label: setting.label,
            description: if let Some(note) = project_note {
                note
            } else if setting.id == "model-thinking" {
                &thinking_description
            } else if setting.id == "permission-mode" {
                &mode_description
            } else if setting.id == "free-mode-at-startup" && !freepi_account {
                FREE_MODE_SIGNED_OUT
            } else {
                setting.description
            },
            choices: setting.choices,
            current: value(agent, setting),
        })
        .collect();
    let mut handler = Handler {
        agent,
        sink,
        active: &active,
    };
    settings_menu(&mut rows, &mut handler)
}

fn theme_setting() -> &'static Setting {
    SETTINGS
        .iter()
        .find(|setting| setting.id == "theme")
        .expect("theme setting")
}

pub(super) fn theme_command(
    agent: &mut Agent,
    sink: &Events,
    arg: &str,
) -> Result<Option<String>, Error> {
    theme::command(agent, sink, theme_setting(), arg)
}

pub(super) fn onboarding_theme(agent: &mut Agent, sink: &Events) -> Result<(), Error> {
    theme::onboarding_picker(agent, sink, theme_setting())
}

const FREE_MODE_SIGNED_OUT: &str =
    "Start with FreePi when you have not chosen a model. Takes effect after you sign in with /login free-pi.";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wrong_values_are_named_by_key_and_accepted_forms_are_not() {
        let bad = json::parse(
            r#"{"compaction":false,"defaultThinkingLevel":"hgih","sound":"loud","tuiMode":"full",
                "autoUpdate":"sk-secret","maxSubagents":"3","defaultTools":"read"}"#,
        )
        .unwrap();
        let problems = value_problems(&bad).join("\n");
        for key in ["compaction", "defaultThinkingLevel", "sound", "tuiMode", "autoUpdate", "maxSubagents", "defaultTools"] {
            assert!(problems.contains(&format!("\"{key}\" must be")), "{key}: {problems}");
        }
        assert!(!problems.contains("sk-secret"));
        let good = json::parse(
            r#"{"compaction":{"enabled":false},"defaultThinkingLevel":"high","sound":true,"tuiMode":"regular",
                "autoUpdate":false,"maxSubagents":3,"defaultTools":["+grep"],"quietStartup":"header",
                "fullscreenWheelScrollLines":"auto","serviceTier":"default","theme":"x","somethingElse":1}"#,
        )
        .unwrap();
        assert_eq!(value_problems(&good), Vec::<String>::new());
    }

    #[test]
    fn unusable_theme_retry_and_journal_values_are_named() {
        let bad = json::parse(r#"{"theme":5,"retry":{"maxRetries":"x","enabled":"yes"},"journal":{"enabled":"yes","intervalMinutes":-1}}"#)
            .unwrap();
        let problems = value_problems(&bad).join("\n");
        for key in ["theme", "retry.maxRetries", "retry.enabled", "journal.enabled", "journal.intervalMinutes"] {
            assert!(problems.contains(&format!("\"{key}\" must be")), "{key}: {problems}");
        }
        // The example in docs/CONFIGURATION.md.
        let good = json::parse(
            r#"{"theme":"paper","retry":{"enabled":true,"maxRetries":3,"baseDelayMs":1000,"maxAgentDelayMs":60000},
                "journal":{"enabled":true,"intervalMinutes":15,"model":"auto"}}"#,
        )
        .unwrap();
        assert_eq!(value_problems(&good), Vec::<String>::new());
    }

    #[test]
    fn a_row_the_project_sets_says_so() {
        let project = json::parse(r#"{"hideThinkingBlock":false,"theme":"paper","idleCompaction":false}"#).unwrap();
        let note = |id| {
            let setting = SETTINGS.iter().find(|setting| setting.id == id).unwrap();
            project_description(setting, "About.", &project)
        };
        assert!(note("hide-thinking").unwrap().contains(".pi/settings.json sets this"));
        assert!(note("collapse-changelog").is_none());
        assert!(note("theme").is_none() && note("idle-compaction").is_none());
    }

    #[test]
    fn a_session_only_permission_mode_is_not_shown_as_the_saved_one() {
        use crate::permissions::{PermissionMode::{Ask, ReadOnly, Unrestricted}, PermissionPolicy};
        let root = std::env::temp_dir().join(format!("typo-settings-mode-{}", std::process::id()));
        let (home, cwd) = (root.join("home"), root.join("work"));
        std::fs::create_dir_all(&home).unwrap();
        std::fs::create_dir_all(cwd.join(".pi")).unwrap();
        let text = |session| with_session_mode("x.", session, &PermissionPolicy::load(&home, &cwd, true, None, None, None));
        assert!(text(Ask).contains("new sessions start on unrestricted. Changing this row sets both."));
        // The rules files choose the mode of a new session too.
        std::fs::write(home.join("permissions.json"), r#"{"mode":"ask"}"#).unwrap();
        assert_eq!(text(Ask), "x.");
        assert!(text(Unrestricted).contains("new sessions start on ask. Changing this row sets both."));
        std::fs::write(cwd.join(".pi/permissions.json"), r#"{"mode":"read-only"}"#).unwrap();
        assert!(text(ReadOnly) == "x." && text(Ask).ends_with("new sessions here start on read-only, set by this project."));
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn free_mode_at_startup_names_the_command_that_signs_in() {
        assert!(FREE_MODE_SIGNED_OUT.ends_with("sign in with /login free-pi."));
    }

    #[test]
    fn idle_compaction_row_persists_a_top_level_boolean() {
        let setting = SETTINGS
            .iter()
            .find(|setting| setting.id == "idle-compaction")
            .expect("idle compaction setting");
        assert_eq!(setting.path, &["idleCompaction"]);
        assert_eq!(setting.label, "Idle compaction");
        assert!(matches!(setting.kind, Kind::Bool));
        let Choices::Static(choices) = setting.choices else {
            panic!("idle compaction must offer static boolean choices")
        };
        assert_eq!(choices, BOOLEANS);
    }

    #[test]
    fn free_mode_at_startup_row_persists_a_top_level_boolean() {
        let setting = SETTINGS
            .iter()
            .find(|setting| setting.id == "free-mode-at-startup")
            .expect("free mode at startup setting");
        assert_eq!(setting.path, &["freeModeAtStartup"]);
        assert_eq!(setting.label, "Free Mode at startup");
        assert!(matches!(setting.kind, Kind::Bool));
        let Choices::Static(choices) = setting.choices else {
            panic!("free mode at startup must offer static boolean choices")
        };
        assert_eq!(choices, BOOLEANS);
    }

    #[test]
    fn setting_ids_are_unique() {
        let mut ids: Vec<_> = SETTINGS.iter().map(|setting| setting.id).collect();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), SETTINGS.len());
    }
}
