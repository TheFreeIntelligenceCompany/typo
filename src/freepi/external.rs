//! FreePi's external-agent tool compatibility adapter.
//!
//! Delegation is translated into Typo's ordinary `subagent` request. This
//! module never launches a process; availability, consent, permissions and
//! execution stay in the normal subagent and harness paths.

use crate::harness::HarnessRegistry;
#[cfg(any(unix, test))]
use crate::Error;
use json::{JsonValue as Value, object};
#[cfg(any(unix, test))]
use std::path::{Path, PathBuf};

#[cfg(any(unix, test))]
const DEFAULT_TIMEOUT_SECS: u64 = 300;
#[cfg(any(unix, test))]
const MAX_TIMEOUT_SECS: u64 = 1800;

/// OpenAI function definition matching FreePi's `delegate_external_agent`.
pub fn definition() -> Value {
    object! {
        "type":"function",
        "function": {
            "name":"delegate_external_agent",
            "description":"Delegate a task to a specifically requested, locally configured official harness. Use only when the user explicitly names that agent; ordinary delegation uses subagent.",
            "parameters": {
                "type":"object",
                "properties": {
                    "agent":{"type":"string","description":"Configured Typo harness id (for example claude, codex, opencode, gemini, or a custom harness id)."},
                    "task":{"type":"string","description":"Self-contained prompt/task to pass to the external coding agent."},
                    "cwd":{"type":"string","description":"Optional working directory, relative to the current session directory."},
                    "read_only":{"type":"boolean","description":"Request read-only mode. The normal subagent policy still enforces the caller's tool permissions."},
                    "timeout_seconds":{"type":"number","description":"Optional timeout in seconds (default 300, maximum 1800)."}
                },
                "required":["agent","task"]
            }
        }
    }
}

/// Validate and convert FreePi arguments to Typo's normal `subagent` call.
#[cfg(any(unix, test))]
pub fn prepare(args: &Value, cwd: &Path, registry: &HarnessRegistry) -> Result<Value, Error> {
    let agent = required_string(args, "agent")?;
    let task = required_string(args, "task")?;
    if agent.eq_ignore_ascii_case("antigravity")
        || agent.to_ascii_lowercase().contains("antigravity")
    {
        return Err("Google Antigravity is not an available Typo harness.".into());
    }
    let spec = registry
        .get(&agent)
        .ok_or_else(|| format!("Unknown or unsupported external agent `{agent}`. Use /agents to list configured harnesses."))?;
    if !spec.enabled {
        return Err(format!("Harness `{}` is disabled in settings.", spec.id).into());
    }

    let mut out = object! {task:task, harness:spec.id.as_str()};
    let base = cwd.canonicalize()?;
    if !base.is_dir() {
        return Err(format!("Working directory is not a directory: {}", base.display()).into());
    }
    if let Some(raw) = args["cwd"].as_str().filter(|s| !s.trim().is_empty()) {
        let requested = resolve_cwd(&base, raw)?;
        out["cwd"] = requested.to_string_lossy().into_owned().into();
    }
    // Hosted calls are not checked against the schema: anything but a clear "no"
    // keeps the restriction.
    if !(args["read_only"].is_null() || args["read_only"] == false) {
        out["mode"] = "read_only".into();
    }
    if !args["timeout_seconds"].is_null() {
        let seconds = args["timeout_seconds"]
            .as_f64()
            .filter(|n| n.is_finite() && *n > 0.0)
            .ok_or("timeout_seconds must be a positive finite number")?;
        out["timeout_secs"] = (seconds.ceil() as u64).clamp(1, MAX_TIMEOUT_SECS).into();
    } else {
        out["timeout_secs"] = DEFAULT_TIMEOUT_SECS.into();
    }
    Ok(out)
}

/// Format the configured harness registry for FreePi's `/agents` command.
/// Looks for each program on PATH but runs none; `/provider` checks versions and sign-in.
pub fn list(registry: &HarnessRegistry) -> String {
    let mut rows: Vec<_> = registry.all();
    rows.sort_by(|a, b| a.id.cmp(&b.id));
    let mut lines = vec!["External coding agents:".to_owned()];
    if rows.is_empty() {
        lines.push("  No external harnesses are configured.".to_owned());
    }
    for spec in rows {
        let status = if !spec.enabled {
            "turned off"
        } else if crate::claude_code::on_path(&spec.command, std::env::var_os("PATH").as_deref()).is_some() {
            "installed"
        } else {
            "not installed"
        };
        lines.push(format!("  {} ({status}; {})", spec.id, spec.display_name));
    }
    lines.push("Typo uses one only when you name it. To set one up: /provider, External coding agents.".to_owned());
    lines.join("\n")
}

#[cfg(any(unix, test))]
fn required_string<'a>(args: &'a Value, key: &str) -> Result<&'a str, Error> {
    args[key]
        .as_str()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .ok_or_else(|| format!("{key} must be a non-empty string.").into())
}

#[cfg(any(unix, test))]
fn resolve_cwd(base: &Path, raw: &str) -> Result<PathBuf, Error> {
    let candidate = base.join(raw.trim());
    let resolved = candidate
        .canonicalize()
        .map_err(|_| format!("Working directory does not exist: {}", candidate.display()))?;
    if !resolved.starts_with(base) {
        return Err("The working directory must be inside this project.".into());
    }
    if !resolved.is_dir() {
        return Err(format!(
            "Working directory is not a directory: {}",
            resolved.display()
        )
        .into());
    }
    Ok(resolved)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn definition_and_arguments_match_adapter_contract() {
        let def = definition();
        assert_eq!(def["function"]["name"], "delegate_external_agent");
        assert_eq!(def["function"]["parameters"]["required"][0], "agent");
        let cwd = std::env::current_dir().unwrap();
        let registry = HarnessRegistry::load(&cwd, Path::new("/nonexistent-typo-agent-dir"), false);
        let mapped = prepare(
            &object! {agent:"claude", task:"Review changes", read_only:true, timeout_seconds:12},
            &cwd,
            &registry,
        )
        .unwrap();
        assert_eq!(mapped["harness"], "claude");
        assert_eq!(mapped["task"], "Review changes");
        assert_eq!(mapped["mode"], "read_only");
        assert_eq!(mapped["timeout_secs"], 12);
        let mode = |read_only: Value| {
            let args = object! {agent:"claude", task:"Review", read_only:read_only};
            prepare(&args, &cwd, &registry).unwrap()["mode"].clone()
        };
        assert_eq!(mode("true".into()), "read_only");
        assert!(mode(false.into()).is_null());
    }

    #[test]
    fn rejects_invalid_and_unsupported_arguments() {
        let cwd = std::env::current_dir().unwrap();
        let registry = HarnessRegistry::load(&cwd, Path::new("/nonexistent-typo-agent-dir"), false);
        for args in [
            object! {agent:"claude", task:" "},
            object! {agent:"dsh", task:"Do work"},
            object! {agent:"antigravity", task:"Do work"},
            object! {agent:"claude", task:"Do work", timeout_seconds:0},
            object! {agent:"claude", task:"Do work", cwd:"missing-path-for-test"},
            object! {agent:"claude", task:"Do work", cwd:".."},
        ] {
            assert!(prepare(&args, &cwd, &registry).is_err(), "accepted {args}");
        }
    }
}
