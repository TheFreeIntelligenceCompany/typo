//! Default-agent AI helpers for improving specialist `when_to_use` descriptions
//! and auditing a [`CoordinatorProfile`] for conflicting or ambiguous instructions.

use super::{CoordinatorProfile, CoordinatorStore, Severity, ValidationIssue};
use crate::{
    Error,
    agent::Agent,
    connection::Connection,
    events::Events,
    provider,
    stream::Stream,
};
use json::{JsonValue as Value, array, object};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DescriptionSuggestion {
    pub improved: String,
    pub rationale: String,
    pub model_used: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProposedRewrite {
    pub agent: String,
    pub field: RewriteField,
    pub value: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RewriteField {
    WhenToUse,
    Instructions,
}

impl RewriteField {
    pub fn label(self) -> &'static str {
        match self {
            Self::WhenToUse => "when_to_use",
            Self::Instructions => "instructions",
        }
    }
}

#[derive(Clone, Debug)]
pub struct AuditReport {
    pub summary: String,
    pub issues: Vec<ValidationIssue>,
    pub rewrites: Vec<ProposedRewrite>,
    pub model_used: String,
}

impl AuditReport {
    pub fn apply_rewrites(&self, profile: &mut CoordinatorProfile) -> usize {
        let mut applied = 0;
        for rw in &self.rewrites {
            if rw.value.trim().is_empty() {
                continue;
            }
            if rw.agent.eq_ignore_ascii_case("coordinator") {
                if rw.field == RewriteField::Instructions {
                    profile.coordinator.instructions = rw.value.trim().to_owned();
                    applied += 1;
                }
                continue;
            }
            if let Some(spec) = profile
                .agents
                .iter_mut()
                .find(|a| a.name.eq_ignore_ascii_case(&rw.agent))
            {
                match rw.field {
                    RewriteField::WhenToUse => {
                        spec.when_to_use = rw.value.trim().to_owned();
                        applied += 1;
                    }
                    RewriteField::Instructions => {
                        spec.instructions = rw.value.trim().to_owned();
                        applied += 1;
                    }
                }
            }
        }
        applied
    }
}

/// Resolve the user's configured default model (`defaultProvider` / `defaultModel`
/// in `settings.json`), falling back to the active session connection.
pub(crate) fn resolve_default_connection(agent: &Agent) -> Result<Connection, Error> {
    if let Ok(resources) = crate::resources::Resources::load(
        &agent.settings.shell.cwd,
        Some(agent.prompt_resources.trusted),
    ) {
        let def_prov = resources.setting("defaultProvider").as_str();
        let def_model = resources.setting("defaultModel").as_str();
        if let (Some(p), Some(m)) = (def_prov, def_model)
            && !p.is_empty()
            && !m.is_empty()
            && let Ok(models) = crate::catalog::available(&agent.prompt_resources.providers)
            && let Some(found) = models.into_iter().find(|entry| {
                entry["provider"].as_str() == Some(p) && entry["id"].as_str() == Some(m)
            })
            && let Ok(conn) =
                Connection::catalog_model(&found, &agent.prompt_resources.providers)
        {
            return Ok(conn);
        }
    }
    agent.connection.clone().ok_or_else(|| {
        "No authenticated model available. Run /setup or /model first.".into()
    })
}

/// Ask the default agent/model to improve a specialist's `when_to_use` description
/// so it is concise, actionable, and clearly distinct from sibling specialists.
pub(crate) fn improve_description(
    agent: &Agent,
    profile: &CoordinatorProfile,
    specialist_name: &str,
) -> Result<DescriptionSuggestion, Error> {
    let target = profile
        .find_agent(specialist_name)
        .ok_or_else(|| format!("Specialist `{specialist_name}` not found in profile `{}`.", profile.name))?;
    let conn = resolve_default_connection(agent)?;
    let model_used = format!("{}/{}", conn.provider, conn.model);

    let siblings: Vec<String> = profile
        .agents
        .iter()
        .filter(|a| !a.name.eq_ignore_ascii_case(&target.name))
        .map(|a| format!("- `{}` (read_only={}): {}", a.name, a.read_only, a.when_to_use))
        .collect();
    let siblings_block = if siblings.is_empty() {
        "(no other specialists configured)".to_owned()
    } else {
        siblings.join("\n")
    };

    let system = "You are a prompt-engineering specialist helping a user configure a multi-agent Coordinator in Typo. Respond ONLY with a valid JSON object matching: {\"improved\": string, \"rationale\": string}. No markdown prose outside JSON.";
    let user_msg = format!(
        "Improve the `when_to_use` routing description for specialist `{}` so the top-level Coordinator knows unambiguously when to delegate to it vs. its siblings.\n\n\
         Target agent: `{}`\n\
         Read-only: {}\n\
         Tools: {}\n\
         Current when_to_use: {}\n\
         Current instructions: {}\n\n\
         Sibling specialists:\n{}\n\n\
         Requirements:\n\
         - Keep `improved` to 1-2 crisp sentences (<= 240 chars).\n\
         - Make boundaries explicit so it does not overlap with sibling agents.\n\
         - Mention concrete triggers (inputs, task phases, or deliverables).\n\
         - Return ONLY JSON: {{\"improved\": \"...\", \"rationale\": \"...\"}}",
        target.name,
        target.name,
        target.read_only,
        target.effective_tools().join(", "),
        target.when_to_use,
        target.instructions,
        siblings_block
    );

    let raw = run_one_shot(&conn, system, &user_msg, 800)?;
    let parsed = parse_json_payload(&raw)?;
    let improved = parsed["improved"]
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| format!("Model did not return an `improved` description: {raw}"))?
        .to_owned();
    let rationale = parsed["rationale"]
        .as_str()
        .map(str::trim)
        .unwrap_or("")
        .to_owned();
    Ok(DescriptionSuggestion {
        improved,
        rationale,
        model_used,
    })
}

/// Run static validation plus a default-model semantic audit over the entire
/// coordinator profile to catch conflicting instructions, overlapping routing
/// triggers, or unclear handoffs.
pub(crate) fn audit_profile(
    agent: &Agent,
    store: &CoordinatorStore,
    profile: &CoordinatorProfile,
) -> Result<AuditReport, Error> {
    let available = crate::catalog::available(&agent.prompt_resources.providers).ok();
    let mut issues = store.validate_profile(profile, available.as_deref());

    let conn = resolve_default_connection(agent)?;
    let model_used = format!("{}/{}", conn.provider, conn.model);

    let system = "You are auditing a multi-agent Coordinator configuration for Typo. Check for conflicting instructions, overlapping `whenToUse` delegation triggers, missing handoff rules, or tool/role mismatches. Respond ONLY with a valid JSON object: {\"summary\": string, \"issues\": [{\"severity\": \"error\"|\"warning\"|\"info\", \"agents\": [string], \"message\": string, \"suggestion\": string}], \"proposedRewrites\": [{\"agent\": string, \"field\": \"whenToUse\"|\"instructions\", \"value\": string}]}.";
    let user_msg = format!(
        "Audit this coordinator profile JSON for clarity, non-overlapping delegation boundaries, and instruction consistency:\n\n{}\n\n\
         Only include `proposedRewrites` when a concrete rewrite improves clarity or resolves a conflict. Use \"coordinator\" as the agent name to rewrite the top-level coordinator instructions.",
        profile.to_json().pretty(2)
    );

    let raw = run_one_shot(&conn, system, &user_msg, 1800)?;
    let parsed = parse_json_payload(&raw)?;
    let (summary, llm_issues, rewrites) = parse_audit_response(&parsed);
    issues.extend(llm_issues);

    Ok(AuditReport {
        summary,
        issues,
        rewrites,
        model_used,
    })
}

fn run_one_shot(
    conn: &Connection,
    system: &str,
    user_prompt: &str,
    output_limit: u64,
) -> Result<String, Error> {
    let messages = array![
        object! { role: "system", content: system },
        object! { role: "user", content: user_prompt }
    ];
    let defs = Value::new_array();
    let options = provider::RequestOptions {
        message_start: None,
        observer: None,
        output_limit,
        block_images: true,
        cache_retention: Some("none"),
        cache_session: None,
        sdk_hooks: None,
        request_metadata: None,
    };
    let mut stream = Stream::default();
    let sink = Events::new(false);
    let (reply, _) = provider::complete(conn, &messages, &defs, &options, &mut stream, &sink)?;
    let text = extract_reply_text(&reply);
    if text.trim().is_empty() {
        return Err("Default model returned an empty response.".into());
    }
    Ok(text)
}

fn extract_reply_text(reply: &Value) -> String {
    if let Some(s) = reply["content"].as_str() {
        return s.to_owned();
    }
    if reply["content"].is_array() {
        let mut out = String::new();
        for block in reply["content"].members() {
            if block["type"].as_str() == Some("text")
                && let Some(t) = block["text"].as_str()
            {
                if !out.is_empty() {
                    out.push('\n');
                }
                out.push_str(t);
            }
        }
        return out;
    }
    String::new()
}

fn parse_json_payload(raw: &str) -> Result<Value, Error> {
    let trimmed = raw.trim();
    if let Ok(v) = json::parse(trimmed)
        && v.is_object()
    {
        return Ok(v);
    }
    // Strip ```json ... ``` fences or locate the outermost JSON object.
    let without_fence = trimmed
        .strip_prefix("```json")
        .or_else(|| trimmed.strip_prefix("```"))
        .map(|s| s.trim_start())
        .and_then(|s| s.strip_suffix("```"))
        .map(str::trim)
        .unwrap_or(trimmed);
    if let Ok(v) = json::parse(without_fence)
        && v.is_object()
    {
        return Ok(v);
    }
    if let (Some(start), Some(end)) = (without_fence.find('{'), without_fence.rfind('}'))
        && start < end
        && let Ok(v) = json::parse(&without_fence[start..=end])
        && v.is_object()
    {
        return Ok(v);
    }
    Err(format!("Could not parse JSON from model response: {trimmed}").into())
}

fn parse_audit_response(v: &Value) -> (String, Vec<ValidationIssue>, Vec<ProposedRewrite>) {
    let summary = v["summary"]
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("Audit complete.")
        .to_owned();
    let mut issues = Vec::new();
    if v["issues"].is_array() {
        for item in v["issues"].members() {
            let Some(msg) = item["message"].as_str().map(str::trim).filter(|s| !s.is_empty())
            else {
                continue;
            };
            let severity = match item["severity"]
                .as_str()
                .unwrap_or("warning")
                .to_ascii_lowercase()
                .as_str()
            {
                "error" | "conflict" | "high" => Severity::Error,
                "info" | "low" => Severity::Info,
                _ => Severity::Warning,
            };
            let agents: Vec<String> = item["agents"]
                .members()
                .filter_map(|a| a.as_str().map(str::trim).filter(|s| !s.is_empty()).map(str::to_owned))
                .collect();
            let suggestion = item["suggestion"]
                .as_str()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_owned);
            issues.push(ValidationIssue {
                severity,
                agents,
                message: msg.to_owned(),
                suggestion,
            });
        }
    }
    let mut rewrites = Vec::new();
    if v["proposedRewrites"].is_array() {
        for item in v["proposedRewrites"].members() {
            let Some(agent) = item["agent"].as_str().map(str::trim).filter(|s| !s.is_empty())
            else {
                continue;
            };
            let Some(value) = item["value"].as_str().map(str::trim).filter(|s| !s.is_empty())
            else {
                continue;
            };
            let field = match item["field"]
                .as_str()
                .unwrap_or("")
                .to_ascii_lowercase()
                .as_str()
            {
                "whentouse" | "when_to_use" => RewriteField::WhenToUse,
                "instructions" => RewriteField::Instructions,
                _ => continue,
            };
            rewrites.push(ProposedRewrite {
                agent: agent.to_owned(),
                field,
                value: value.to_owned(),
            });
        }
    }
    (summary, issues, rewrites)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_fenced_json_and_applies_rewrites() {
        let raw = "```json\n{\"summary\":\"Found 1 overlap\",\"issues\":[{\"severity\":\"warning\",\"agents\":[\"planner\",\"reviewer\"],\"message\":\"Overlap\",\"suggestion\":\"Clarify phase\"}],\"proposedRewrites\":[{\"agent\":\"planner\",\"field\":\"whenToUse\",\"value\":\"Use strictly before implementation.\"}]}\n```";
        let val = parse_json_payload(raw).expect("valid json");
        let (summary, issues, rewrites) = parse_audit_response(&val);
        assert_eq!(summary, "Found 1 overlap");
        assert_eq!(issues.len(), 1);
        assert_eq!(issues[0].severity, Severity::Warning);
        assert_eq!(rewrites.len(), 1);

        let report = AuditReport {
            summary,
            issues,
            rewrites,
            model_used: "anthropic/claude-sonnet-4-5".to_owned(),
        };
        let mut prof = CoordinatorProfile::starter_default(None);
        let count = report.apply_rewrites(&mut prof);
        assert_eq!(count, 1);
        assert_eq!(
            prof.find_agent("planner").unwrap().when_to_use,
            "Use strictly before implementation."
        );
    }
}
