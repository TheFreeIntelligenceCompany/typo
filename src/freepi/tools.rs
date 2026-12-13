//! Native Rust implementations of FreePi server-backed agent tools.
//!
//! Covers: `web_search`, `docs_lookup`, `generate_image`, `look_at_image`,
//! `free_pi_usage`, `free_pi_buy_credits`, `free_pi_docs`, `freepi_stack`,
//! `create_website`, `manage_websites`, `create_video`, `resume_video`.

use crate::{
    Error,
    freepi::{self, api, auth, credentials, credits},
    resources,
};
use base64::{Engine as _, engine::general_purpose::STANDARD as B64_STD};
use json::{JsonValue as Value, object};
use std::path::Path;

/// Names of all FreePi server-backed tools.
pub const TOOL_NAMES: &[&str] = &[
    "web_search",
    "docs_lookup",
    "generate_image",
    "look_at_image",
    "free_pi_usage",
    "free_pi_buy_credits",
    "free_pi_docs",
    "freepi_stack",
    "create_website",
    "manage_websites",
    "create_video",
    "resume_video",
];

/// Returns `true` if `name` is a FreePi server-backed tool.
pub fn is_freepi_tool(name: &str) -> bool {
    TOOL_NAMES.contains(&name)
}

// Match our own schemas, not a personal extension that happens to use the
// same name (for example web_search).
static HOSTED: std::sync::LazyLock<Vec<Value>> = std::sync::LazyLock::new(definitions);

pub(crate) fn hosted(def: &Value) -> bool {
    def["function"]["name"].as_str().is_some_and(is_freepi_tool) && HOSTED.contains(def)
}

pub(crate) fn set_active(active: &mut Value, args: &crate::Args, enabled: bool) {
    let Value::Array(tools) = active else { return };
    if !enabled || args.no_tools || args.no_builtin_tools {
        tools.retain(|d| !hosted(d));
        return;
    }
    for def in HOSTED.iter() {
        let name = &def["function"]["name"];
        if !args.exclude_tools.iter().any(|t| name == t.as_str())
            && (!args.tool_allowlist || args.tools.iter().any(|t| name == t.as_str()))
            && !tools.iter().any(|d| d["function"]["name"] == *name)
        {
            tools.push(def.clone());
        }
    }
}

pub(crate) fn execute_for(provider: &str, name: &str, args: &Value, cwd: &Path) -> Result<String, Error> {
    if !freepi::is_freepi_provider(provider) {
        return Err("FreePi tools require an active FreePi model".into());
    }
    execute(name, args, cwd)
}

/// OpenAI function-calling tool definitions for all FreePi tools.
pub fn definitions() -> Vec<Value> {
    vec![
        tool_def(
            "web_search",
            "Search the web via FreePi API and return relevant results and snippets.",
            object! {
                type: "object",
                properties: {
                    query: { type: "string", description: "Search query" },
                    num_results: { type: "integer", description: "Optional number of results (1-10)" }
                },
                required: ["query"]
            },
        ),
        tool_def(
            "docs_lookup",
            "Look up up-to-date library/framework documentation via FreePi API.",
            object! {
                type: "object",
                properties: {
                    library: { type: "string", description: "Library or framework name" },
                    query: { type: "string", description: "Specific question or API lookup" },
                    library_id: { type: "string", description: "Optional resolved library ID" }
                },
                required: ["library", "query"]
            },
        ),
        tool_def(
            "generate_image",
            "Generate an image from a text prompt via FreePi API.",
            object! {
                type: "object",
                properties: {
                    prompt: { type: "string", description: "Image generation prompt" },
                    aspect_ratio: { type: "string", description: "Optional aspect ratio (e.g. 16:9, 1:1, 9:16)" }
                },
                required: ["prompt"]
            },
        ),
        tool_def(
            "look_at_image",
            "Inspect a local image file with FreePi Vision and answer a question about it.",
            object! {
                type: "object",
                properties: {
                    path: { type: "string", description: "Path to local image file (png, jpg, webp, gif)" },
                    question: { type: "string", description: "What to inspect or describe in the image" }
                },
                required: ["path", "question"]
            },
        ),
        tool_def(
            "free_pi_usage",
            "Check the current FreePi account credits, daily allowance, and lifetime usage.",
            object! { type: "object", properties: {} },
        ),
        tool_def(
            "free_pi_buy_credits",
            "Get a fresh FreePi credit purchase link and pack pricing for the user.",
            object! { type: "object", properties: {} },
        ),
        tool_def(
            "free_pi_docs",
            "Read built-in FreePi harness documentation (commands, credits, models, privacy).",
            object! { type: "object", properties: {} },
        ),
        tool_def(
            "freepi_stack",
            "Call a FreePi Stack (GEO / analytics) tool endpoint.",
            object! {
                type: "object",
                properties: {
                    tool: { type: "string", description: "Stack tool name" },
                    arguments: { type: "object", description: "Tool arguments object" }
                },
                required: ["tool"]
            },
        ),
        tool_def(
            "create_website",
            "Publish a static website via FreePi Sites.",
            object! {
                type: "object",
                properties: {
                    name: { type: "string", description: "Site slug or name" },
                    files: { type: "object", description: "Map of relative file paths to UTF-8 contents" }
                },
                required: ["files"]
            },
        ),
        tool_def(
            "manage_websites",
            "List, inspect, or delete websites hosted on FreePi Sites.",
            object! {
                type: "object",
                properties: {
                    action: { type: "string", enum: ["list", "get", "delete"], description: "Operation to perform" },
                    site_id: { type: "string", description: "Site ID (required for get/delete)" }
                },
                required: ["action"]
            },
        ),
        tool_def(
            "create_video",
            "Submit a video generation job via FreePi API.",
            object! {
                type: "object",
                properties: {
                    prompt: { type: "string", description: "Video prompt" },
                    model: { type: "string", description: "Optional video model ID" },
                    duration: { type: "integer", description: "Optional duration in seconds" }
                },
                required: ["prompt"]
            },
        ),
        tool_def(
            "resume_video",
            "Check status or retrieve output for an existing FreePi video job.",
            object! {
                type: "object",
                properties: {
                    job_id: { type: "string", description: "Video job ID returned by create_video" }
                },
                required: ["job_id"]
            },
        ),
    ]
}

fn tool_def(name: &str, description: &str, parameters: Value) -> Value {
    object! {
        type: "function",
        function: {
            name: name,
            description: description,
            parameters: parameters,
        }
    }
}

fn active_jwt() -> Result<String, Error> {
    let dir = resources::agent_dir()?;
    let base = freepi::base_url();
    credentials::load_credential(&dir, &base)
        .map(|c| c.token)
        .ok_or_else(|| "Not signed in to FreePi. Run /login first.".into())
}

/// Execute a FreePi server-backed tool and return its text output.
pub fn execute(name: &str, args: &Value, cwd: &Path) -> Result<String, Error> {
    if name == "free_pi_docs" {
        return Ok(FREEPI_DOCS.to_owned());
    }
    let base = freepi::base_url();
    let jwt = active_jwt()?;

    match name {
        "web_search" => {
            let query = args["query"]
                .as_str()
                .ok_or("web_search requires a string `query`")?;
            let num = args["num_results"].as_u64();
            let val = api::tool_web_search(&base, &jwt, query, num)?;
            Ok(val.pretty(2))
        }
        "docs_lookup" => {
            let library = args["library"]
                .as_str()
                .ok_or("docs_lookup requires a string `library`")?;
            let query = args["query"]
                .as_str()
                .ok_or("docs_lookup requires a string `query`")?;
            let library_id = args["library_id"].as_str();
            let val = api::tool_docs_lookup(&base, &jwt, library, query, library_id)?;
            Ok(val.pretty(2))
        }
        "generate_image" => {
            let prompt = args["prompt"]
                .as_str()
                .ok_or("generate_image requires a string `prompt`")?;
            let ar = args["aspect_ratio"].as_str();
            let val = api::tool_generate_image(&base, &jwt, prompt, ar)?;
            Ok(val.pretty(2))
        }
        "look_at_image" => {
            let path_str = args["path"]
                .as_str()
                .ok_or("look_at_image requires a string `path`")?;
            let question = args["question"]
                .as_str()
                .ok_or("look_at_image requires a string `question`")?;
            if let Some(reason) = freepi::guard::check_tool_call("look_at_image", args) {
                return Err(reason.into());
            }
            let resolved = crate::tools::read_path(cwd, path_str)?;
            let bytes = std::fs::read(&resolved)?;
            let media_type = match resolved
                .extension()
                .and_then(|e| e.to_str())
                .map(str::to_ascii_lowercase)
                .as_deref()
            {
                Some("jpg" | "jpeg") => "image/jpeg",
                Some("webp") => "image/webp",
                Some("gif") => "image/gif",
                _ => "image/png",
            };
            let b64 = B64_STD.encode(&bytes);
            let val = api::tool_vision(&base, &jwt, &b64, media_type, question)?;
            Ok(val["answer"]
                .as_str()
                .or_else(|| val["text"].as_str())
                .map(str::to_owned)
                .unwrap_or_else(|| val.pretty(2)))
        }
        "free_pi_usage" => {
            let me = api::fetch_me(&base, &jwt)?;
            let stats = api::fetch_stats(&base, &jwt).ok();
            if let Ok(mut st) = freepi::state().lock() {
                st.latest_me = Some(me.clone());
            }
            Ok(credits::format_usage_report(&me, stats.as_ref()))
        }
        "free_pi_buy_credits" => {
            let me = api::fetch_me(&base, &jwt)?;
            if let Ok(mut st) = freepi::state().lock() {
                st.latest_me = Some(me.clone());
            }
            let url = me
                .buy_url
                .as_deref()
                .unwrap_or("https://freepi.ai/extra-credits");
            let opened = auth::open_browser(url);
            Ok(format!(
                "Buy FreePi credits: {url}{}\nPacks: $5 → 50k credits · $10 → 100k · $50 → 525k · $250 → 2.75M (card or USDC)",
                if opened { " (opened in browser)" } else { "" }
            ))
        }
        "freepi_stack" => {
            let tool = args["tool"]
                .as_str()
                .ok_or("freepi_stack requires a string `tool`")?;
            let arguments = if args["arguments"].is_object() {
                args["arguments"].clone()
            } else {
                object! {}
            };
            let call_id = freepi::new_uuid();
            let val = api::tool_stack(&base, &jwt, tool, arguments, &call_id)?;
            Ok(val["text"]
                .as_str()
                .map(str::to_owned)
                .unwrap_or_else(|| val.pretty(2)))
        }
        "create_website" => {
            let val = api::sites_publish(&base, &jwt, args.clone())?;
            Ok(val.pretty(2))
        }
        "manage_websites" => {
            let action = args["action"].as_str().unwrap_or("list");
            let site_id = args["site_id"].as_str();
            let val = match action {
                "list" => api::sites_request(&base, "GET", "/sites", &jwt, None)?,
                "get" => {
                    let id = site_id.ok_or("manage_websites get requires `site_id`")?;
                    api::sites_request(&base, "GET", &format!("/sites/{id}"), &jwt, None)?
                }
                "delete" => {
                    let id = site_id.ok_or("manage_websites delete requires `site_id`")?;
                    api::sites_request(&base, "DELETE", &format!("/sites/{id}"), &jwt, None)?
                }
                other => return Err(format!("Unknown manage_websites action: {other}").into()),
            };
            Ok(val.pretty(2))
        }
        "create_video" => {
            let val = api::tool_video_submit(&base, &jwt, args.clone())?;
            Ok(val.pretty(2))
        }
        "resume_video" => {
            let job_id = args["job_id"]
                .as_str()
                .ok_or("resume_video requires a string `job_id`")?;
            let val = api::tool_video_status(&base, &jwt, job_id)?;
            Ok(val.pretty(2))
        }
        _ => Err(format!("Unknown FreePi tool: {name}").into()),
    }
}

const FREEPI_DOCS: &str = "\
Freepi on Typo — Quick Reference
- Provider: `free-pi` (API: https://api.freepi.ai, override via FREEPI_BASE_URL)
- Auth: `/login` (browser connect or `--device-login` / `FREEPI_DEVICE_LOGIN=1`), `/logout`
- Credits & Billing: `/usage`, `/buy-credits`, `/redeem <code>`, `/dashboard`
- Referrals: `/invite`, `/referrals`
- Sessions & Support: `/close-other-session`, `/feedback <text>`, `/bug <text>`, `/whats-new`
- Privacy & Terms: `/tos` (https://freepi.ai/terms), `/privacy-policy` (https://freepi.ai/privacy)
- Cloud GPU tools (`generate_image`, `create_video`) can have slow cold starts (1-3 min); if the first call times out, retry once after warmup.
- Ad context opt-out: `FREEPI_NO_GRAVITY_PIXEL=1` (sends `x-ad-context: none`)";

#[cfg(test)]
mod mode_tests {
    use super::*;

    #[test]
    fn hosted_tools_follow_the_selected_account_and_respect_exclusions() {
        let mut active = crate::tools::definitions(&["read", "edit"]);
        let own = active.clone();
        let args = crate::Args {
            exclude_tools: vec!["create_video".into()],
            ..Default::default()
        };
        set_active(&mut active, &args, true);
        assert!(active.members().any(|d| d["function"]["name"] == "free_pi_usage"));
        assert!(!active.members().any(|d| d["function"]["name"] == "create_video"));
        set_active(&mut active, &args, false);
        assert_eq!(active, own);
        let args = crate::Args { no_tools: true, ..Default::default() };
        set_active(&mut active, &args, true);
        assert_eq!(active, own);
        assert!(execute_for("anthropic", "free_pi_docs", &Value::Null, Path::new(".")).is_err());
    }
}
