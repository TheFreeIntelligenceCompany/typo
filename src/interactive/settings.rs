//! Settings whose runtime behavior is implemented by the native harness.
//!
//! Labels, order, values, and defaults follow Pi 1.0.0's settings selector.
//! The install telemetry preference is stored locally.
mod theme;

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
const TRUST_LABELS: &[&str] = &["Ask", "Always trust", "Never trust"];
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
        description: "Save a local work log and shorten idle sessions before cache expiry. Requires Auto-compact.",
        choices: Choices::Static(BOOLEANS),
        kind: Kind::Bool,
    },
    Setting {
        id: "free-mode-at-startup",
        path: &["freeModeAtStartup"],
        label: "Free Mode at startup",
        description: "Allow FreePi when no personal model is selected. Use /free to switch now.",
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
        id: "show-hardware-cursor",
        path: &["showHardwareCursor"],
        label: "Show hardware cursor",
        description: "Show the terminal cursor while still positioning it for IME support",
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
        id: "autocomplete-max-visible",
        path: &["autocompleteMaxVisible"],
        label: "Autocomplete max items",
        description: "Max visible items in autocomplete dropdown (3-20)",
        choices: Choices::Static(AUTOCOMPLETE),
        kind: Kind::Int,
    },
    Setting {
        id: "clear-on-shrink",
        path: &["terminal", "clearOnShrink"],
        label: "Clear on shrink",
        description: "Clear empty rows when content shrinks (may cause flicker)",
        choices: Choices::Static(BOOLEANS),
        kind: Kind::Bool,
    },
    Setting {
        id: "terminal-progress",
        path: &["terminal", "showTerminalProgress"],
        label: "Terminal progress",
        description: "Show OSC 9;4 progress indicators in the terminal tab bar",
        choices: Choices::Static(BOOLEANS),
        kind: Kind::Bool,
    },
    Setting {
        id: "steering-mode",
        path: &["steeringMode"],
        label: "Steering mode",
        description: "Enter while streaming queues steering messages. 'one-at-a-time': deliver one, wait for response. 'all': deliver all at once.",
        choices: Choices::Static(QUEUE),
        kind: Kind::Text,
    },
    Setting {
        id: "follow-up-mode",
        path: &["followUpMode"],
        label: "Follow-up mode",
        description: "Alt+Enter queues follow-up messages until agent stops. 'one-at-a-time': deliver one, wait for response. 'all': deliver all at once.",
        choices: Choices::Static(QUEUE),
        kind: Kind::Text,
    },
    Setting {
        id: "transport",
        path: &["transport"],
        label: "Transport",
        description: "Preferred transport for providers that support multiple transports",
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
        description: "off; streaming while the agent runs; idle also between runs while continuation stays profitable",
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
        description: "Subtle interactive audio cues: off, on (startup, turn end, error, cancel, attention), or max (+ click/toggle)",
        choices: Choices::Static(&["off", "on", "max"]),
        kind: Kind::Text,
    },
    Setting {
        id: "cache-miss-notices",
        path: &["showCacheMissNotices"],
        label: "Cache miss notices",
        description: "Show transcript notices for cache costs and provider recovery diagnostics",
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
        description: "Disable verbose printing at startup (header: keep only the startup header)",
        choices: Choices::Static(&["true", "header", "false"]),
        kind: Kind::Quiet,
    },
    Setting {
        id: "install-telemetry",
        path: &["enableInstallTelemetry"],
        label: "Install telemetry",
        description: "Send an anonymous version/update ping after changelog-detected updates (no-op in typo)",
        choices: Choices::Static(BOOLEANS),
        kind: Kind::Bool,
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
        description: "Action when pressing Escape twice with empty editor",
        choices: Choices::Static(DOUBLE_ESCAPE),
        kind: Kind::Text,
    },
    Setting {
        id: "tree-filter-mode",
        path: &["treeFilterMode"],
        label: "Tree filter mode",
        description: "Default filter when opening /tree",
        choices: Choices::Static(TREE_FILTER),
        kind: Kind::Text,
    },
    Setting {
        id: "warnings",
        path: &["warnings"],
        label: "Warnings",
        description: "Enable or disable individual warnings",
        choices: Choices::Submenu,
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
        description: "Interface layout; regular mode uses the terminal's normal scrollback",
        choices: Choices::Static(TUI_MODES),
        kind: Kind::Text,
    },
    Setting {
        id: "fullscreen-exit-output",
        path: &["fullscreenExitOutput"],
        label: "Fullscreen exit output",
        description: "Print the transcript or only a session resume hint when exiting fullscreen mode",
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
        description: "Provider speed tier: fast/ultrafast/priority/flex for OpenAI & Codex; fast mode for Anthropic (/fast)",
        choices: Choices::Static(SERVICE_TIERS),
        kind: Kind::Text,
    },
    Setting {
        id: "max-subagent-depth",
        path: &["maxSubagentDepth"],
        label: "Max subagent depth",
        description: "Maximum recursion depth for spawned subagents (default: 3)",
        choices: Choices::Static(SUBAGENT_DEPTHS),
        kind: Kind::Int,
    },
    Setting {
        id: "peer-bus",
        path: &["peerBus"],
        label: "Workspace peer bus",
        description: "Allow authenticated same-folder Typo sessions to discover and message each other (/peers)",
        choices: Choices::Static(BOOLEANS),
        kind: Kind::Bool,
    },
    Setting {
        id: "hot-reload-policy",
        path: &["hotReloadPolicy"],
        label: "Hot reload policy",
        description: "Approval mode when the agent calls reload_harness / save_capability: ask (prompt user), auto (autonomous w/ circuit breaker), or deny",
        choices: Choices::Static(HOT_RELOAD_POLICIES),
        kind: Kind::Text,
    },
    Setting {
        id: "allow-self-binary-exec",
        path: &["allowSelfBinaryExec"],
        label: "Allow self binary exec",
        description: "When hot reload policy is auto, allow reload_harness(mode=\"exec\") to replace the running binary in-place",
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
        id: "permission-mode",
        path: &["permissionMode"],
        label: "Permission mode",
        description: "Tool safety layer: unrestricted, ask (prompt writes/bash), auto (rules + System-1 classifier), or read-only",
        choices: Choices::Static(PERMISSION_MODES),
        kind: Kind::Text,
    },
];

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
        "install-telemetry" => settings.install_telemetry.to_string(),
        "default-project-trust" => match settings.default_project_trust.as_str() {
            "always" => TRUST_LABELS[1],
            "never" => TRUST_LABELS[2],
            _ => TRUST_LABELS[0],
        }
        .into(),
        "double-escape-action" => settings.double_escape_action.clone(),
        "tree-filter-mode" => settings.tree_filter_mode.clone(),
        "cache-miss-notices" => settings.show_cache_miss_notices.to_string(),
        "warnings" => "configure".into(),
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

fn wheel_choices(current: &str) -> Vec<String> {
    crate::wheel_scroll::WheelScrollLines::parse_label(current).choices()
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
            "warnings" => {
                warnings(self.agent, term)?;
                Ok(None)
            }
            "theme" => {
                let result = theme::select(self.agent, self.sink, term, self.active[index]);
                self.agent.settings.theme_preview = None;
                result
            }
            _ => Ok(None),
        }
    }
}

fn warnings(agent: &mut Agent, term: &mut Terminal) -> Result<(), Error> {
    use crate::session_picker::clipped;
    use crate::terminal::Key;
    use std::io::Write;

    // The open submenu holds its own value. Reopening it reloads the effective settings.
    let mut enabled = agent.settings.warn_anthropic_extra_usage;
    loop {
        let rule = "─".repeat(term.width);
        let mut screen = crate::canvas::clear_screen_seq();
        let push_row = |buf: &mut String, row: &str| {
            buf.push_str(&crate::canvas::paint_line(row));
            buf.push_str("\r\n");
        };
        push_row(&mut screen, &crate::canvas::bold_accent("Warnings"));
        push_row(&mut screen, &crate::canvas::border_accent(&rule));
        push_row(
            &mut screen,
            &crate::canvas::selected_row(&clipped(
                &format!("→ Anthropic extra usage  {enabled}"),
                term.width,
            )),
        );
        push_row(&mut screen, "");
        push_row(
            &mut screen,
            &crate::canvas::muted(&clipped(
                "  Warn when Anthropic subscription auth may use paid extra usage",
                term.width,
            )),
        );
        push_row(&mut screen, "");
        push_row(
            &mut screen,
            &crate::canvas::dim(&clipped(
                &format!("  {}", term.selection_hint("change", false)),
                term.width,
            )),
        );
        screen.push_str(&crate::canvas::paint_line(&crate::canvas::border_accent(
            &rule,
        )));
        term.output.write_all(screen.as_bytes())?;
        term.output.flush()?;
        match term.key()? {
            Key::Cancel | Key::Interrupt | Key::Eof => return Ok(()),
            Key::Enter | Key::Text(' ') => {
                enabled = !enabled;
                let saved = crate::resources::update_global_settings(|settings| {
                    if !settings["warnings"].is_object() {
                        settings["warnings"] = Value::new_object();
                    }
                    settings["warnings"]["anthropicExtraUsage"] = enabled.into();
                    Ok(())
                })?;
                agent.settings.set_warn_anthropic_extra_usage_global(enabled);
                agent.extension_commands().settings_changed(saved, &[&["warnings"]])?;
            }
            _ => {}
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
                "Always trust" => "always".into(),
                "Never trust" => "never".into(),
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
        "install-telemetry" => agent.settings.install_telemetry = next == "true",
        "default-project-trust" => {
            agent.settings.default_project_trust = match next {
                "Always trust" => "always",
                "Never trust" => "never",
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
    let mut rows: Vec<_> = active
        .iter()
        .map(|setting| SettingRow {
            label: setting.label,
            description: if setting.id == "model-thinking" {
                &thinking_description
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

#[cfg(test)]
mod tests {
    use super::*;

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
