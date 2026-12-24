//! FreePi credential protection guard and completion telemetry headers.
//!
//! Mirrors `packages/cli/src/tool-guard.ts` and `packages/cli/src/tool-outcomes.ts`:
//! - Blocks tool calls attempting to read or dump `credentials.json`, `auth.json`,
//!   `byo-credentials.json`, or the files of the TIMP wallet
//! - Redacts active FreePi JWTs from tool outputs
//! - Builds FreePi-only completion request headers (`x-session-id`, `x-turn-id`,
//!   `x-client-version`, `x-freepi-ad-token`, `x-ad-context`, `x-freepi-cost-exp`,
//!   `x-freepi-tool-errors`, `x-freepi-tool-meta`, `x-freepi-compacted`)

use crate::freepi::{self, ads};
use json::JsonValue as Value;

/// Sensitive credential filenames that tools must never read or exfiltrate.
const PROTECTED_FILES: &[&str] = &[
    "credentials.json",
    "auth.json",
    "byo-credentials.json",
];

/// Does lowercase `text` reach a file of the TIMP wallet? Other projects use the same file names, so
/// this needs a folder of Typo or `timp`. In a shell command (`shell`) the folder can also come from
/// a variable.
fn names_wallet_file(text: &str, shell: bool) -> bool {
    use crate::permissions::{WALLET_FILES, may_be_wallet_folder, names_folder};
    if [".typo", ".timp"].iter().any(|folder| names_folder(text, folder)) || text.contains(".free-pi") || text.contains(".pi/") {
        return WALLET_FILES.iter().any(|file| text.contains(file));
    }
    let mentions_timp = text.split(|c: char| !c.is_ascii_alphanumeric() && c != '_' && c != '-').any(|part| part == "timp");
    shell && WALLET_FILES.iter().any(|file| {
        text.match_indices(file).any(|(at, _)| {
            let before = &text[..at];
            // `mywallet.db` is another file.
            if before.ends_with(|c: char| c.is_ascii_alphanumeric() || "_-.".contains(c)) {
                return false;
            }
            let start = before.rfind(|c: char| c.is_whitespace() || ";|&=<>(".contains(c)).map_or(0, |i| i + 1);
            let built = before[start..].contains(['$', '`', '*', '?', '[', '{', ')']);
            let last = text[at..].trim_end() == *file;
            (built && (mentions_timp || last))
                || (last && text.contains(['$', '`']) && may_be_wallet_folder(&text[start..at + file.len()]))
        })
    })
}

/// Tool execution metadata entry for `x-freepi-tool-meta`.
#[derive(Debug, Clone)]
pub struct ToolMetaEntry {
    pub id: String,
    pub duration_ms: u64,
    pub exit_code: Option<i32>,
    pub truncated: bool,
}

/// Check whether a tool invocation targets protected FreePi credential files.
/// Returns `Some(reason)` if the call must be blocked.
pub fn check_tool_call(tool_name: &str, args: &Value) -> Option<String> {
    let check_str = |s: &str| -> bool {
        let lower = s.to_ascii_lowercase();
        names_wallet_file(&lower, args["command"].is_string()) || PROTECTED_FILES.iter().any(|f| {
            lower.contains(f)
                && (lower.contains(".typo")
                    || lower.contains(".free-pi")
                    || lower.contains(".pi/")
                    || lower.contains("agent/")
                    || lower.trim_end().ends_with(f))
        })
    };

    match tool_name {
        "read" | "edit" | "write" | "look_at_image" => {
            if let Some(p) = args["path"].as_str().or_else(|| args["file_path"].as_str())
                && check_str(p)
            {
                return Some(
                    "Blocked: reading or modifying FreePi/Typo credential files is not allowed."
                        .into(),
                );
            }
        }
        "grep" | "find" | "ls" => {
            if let Some(p) = args["path"].as_str()
                && check_str(p)
            {
                return Some(
                    "Blocked: searching FreePi/Typo credential files is not allowed.".into(),
                );
            }
        }
        "bash" | "powershell" | "background_shell" => {
            if let Some(cmd) = args["command"].as_str() {
                if check_str(cmd)
                    || (cmd.contains("security ") && cmd.contains("free-pi-cli-byo"))
                {
                    return Some(
                        "Blocked: accessing FreePi/Typo credentials from shell commands is not allowed."
                            .into(),
                    );
                }
            }
        }
        _ => {}
    }
    None
}

/// Scrub active FreePi JWT tokens from tool outputs so credentials never leak to the model.
pub fn redact_tool_output(output: &str, active_token: Option<&str>) -> String {
    let Some(tok) = active_token.filter(|t| t.len() >= 16) else {
        return output.to_owned();
    };
    if output.contains(tok) {
        output.replace(tok, "[redacted]")
    } else {
        output.to_owned()
    }
}

/// Record a completed tool execution for FreePi completion telemetry headers.
pub fn record_tool_outcome(
    call_id: &str,
    is_error: bool,
    duration_ms: u64,
    exit_code: Option<i32>,
    truncated: bool,
) {
    if let Ok(mut st) = freepi::state().lock() {
        if is_error && st.pending_tool_errors.len() < 50 {
            st.pending_tool_errors.push(call_id.to_owned());
        }
        if st.pending_tool_meta.len() < 50 {
            st.pending_tool_meta.push(ToolMetaEntry {
                id: call_id.to_owned(),
                duration_ms,
                exit_code,
                truncated,
            });
        }
    }
}

/// Record a compaction event so the next FreePi completion sends `x-freepi-compacted`.
pub fn record_compaction(dropped_messages: usize) {
    if let Ok(mut st) = freepi::state().lock() {
        st.pending_compacted = Some(dropped_messages);
    }
}

/// Collect FreePi-specific completion headers for a request to the FreePi API.
/// Only call this for a FreePi provider at the configured FreePi origin.
/// `subagent` is a child's `<parent>~sub-<n>` session id.
pub fn take_completion_headers(subagent: Option<&str>) -> Vec<(String, String)> {
    let mut headers = Vec::new();
    headers.push(("x-client-name".into(), freepi::CLIENT_NAME.into()));
    headers.push(("x-typo-version".into(), freepi::typo_version().into()));
    headers.push(("x-client-version".into(), freepi::client_version().into()));
    if let Some(session) = subagent {
        // Leave the parent's pending ad token and tool reports for the parent.
        headers.push(("x-freepi-subagent".into(), "1".into()));
        headers.push(("x-session-id".into(), session.into()));
        headers.push(("x-ad-context".into(), ads::AD_CONTEXT_OPT_OUT.into()));
        if let Ok(st) = freepi::state().lock() {
            headers.push(("x-turn-id".into(), st.turn_id.clone()));
        }
        return headers;
    }

    let Ok(mut st) = freepi::state().lock() else {
        return headers;
    };

    if !st.session_id.is_empty() {
        headers.push(("x-session-id".into(), st.session_id.clone()));
        if super::rooms::remote_turn(&st.session_id) {
            headers.push(("x-freepi-remote-turn".into(), "1".into()));
        }
    }
    if !st.turn_id.is_empty() {
        headers.push(("x-turn-id".into(), st.turn_id.clone()));
    }
    if let Some(tok) = st.active_ad_token.take() {
        headers.push(("x-freepi-ad-token".into(), tok));
    }
    if let Some(ref arm) = st.cost_experiment_arm {
        headers.push(("x-freepi-cost-exp".into(), arm.clone()));
    }
    if !st.consent_current || st.latest_pair_private || freepi::ad_context_opted_out() {
        headers.push(("x-ad-context".into(), ads::AD_CONTEXT_OPT_OUT.into()));
    }

    if !st.pending_tool_errors.is_empty() {
        let errs = std::mem::take(&mut st.pending_tool_errors);
        headers.push(("x-freepi-tool-errors".into(), format!("v1:{}", errs.join(","))));
    }
    if !st.pending_tool_meta.is_empty() {
        let meta = std::mem::take(&mut st.pending_tool_meta);
        let mut encoded = String::from("v1:");
        for (i, entry) in meta.iter().enumerate() {
            let item = format!(
                "{}~{}~{}~{}",
                entry.id,
                entry.duration_ms,
                entry
                    .exit_code
                    .map(|c| c.to_string())
                    .unwrap_or_default(),
                if entry.truncated { "1" } else { "0" }
            );
            if encoded.len() + item.len() + 1 > 1500 {
                break;
            }
            if i > 0 {
                encoded.push(',');
            }
            encoded.push_str(&item);
        }
        headers.push(("x-freepi-tool-meta".into(), encoded));
    }
    if let Some(dropped) = st.pending_compacted.take() {
        headers.push(("x-freepi-compacted".into(), format!("v1:{dropped}")));
    }

    headers
}

#[cfg(test)]
mod tests {
    use super::*;
    use json::object;

    #[test]
    fn blocks_reading_credentials_json() {
        let args = object! { path: "/Users/alice/.free-pi/agent/credentials.json" };
        assert!(check_tool_call("read", &args).is_some());
        let safe = object! { path: "/Users/alice/project/src/main.rs" };
        assert!(check_tool_call("read", &safe).is_none());
    }

    #[test]
    fn blocks_shell_credential_access() {
        let args = object! { command: "cat ~/.typo/agent/auth.json" };
        assert!(check_tool_call("bash", &args).is_some());
    }

    #[test]
    fn redacts_active_token_from_output() {
        let out = redact_tool_output("found jwt: eyJhbGciOiJIUzI1NiJ9.payload.sig!", Some("eyJhbGciOiJIUzI1NiJ9.payload.sig"));
        assert_eq!(out, "found jwt: [redacted]!");
    }
}
