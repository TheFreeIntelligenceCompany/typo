//! Native Rust implementations of FreePi server-backed & local media tools.
//!
//! Covers: `web_search`, `docs_lookup`, `generate_image`, `look_at_image`,
//! `capture_screenshot`, `free_pi_usage`, `free_pi_buy_credits`,
//! `free_pi_docs`, `freepi_stack`, `create_website`, `manage_websites`,
//! `create_video`, `resume_video`.

use crate::{
    Error,
    freepi::{self, api, auth, credentials, credits},
    image_card::{ImageMime, sniff_image_mime, validate_local_image},
    resources,
};
use base64::{Engine as _, engine::general_purpose::STANDARD as B64_STD};
use json::{JsonValue as Value, object};
use std::io::Write;
use std::path::Path;

/// Names of all FreePi tools (server-backed + local visual verification).
pub const TOOL_NAMES: &[&str] = &[
    "web_search",
    "docs_lookup",
    "generate_image",
    "look_at_image",
    "capture_screenshot",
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
            "Generate one image from a text prompt via FreePi API and save it under images/ in the project. Returns the saved relative path and shows it inline.",
            object! {
                type: "object",
                properties: {
                    prompt: { type: "string", description: "What to draw: subject, style, any exact text to render, and composition" },
                    aspect_ratio: { type: "string", description: "Optional aspect ratio (1:1, 16:9, 9:16, 4:3, 3:2)" },
                    name: { type: "string", description: "Optional short filename hint (e.g. hero-banner)" }
                },
                required: ["prompt"]
            },
        ),
        tool_def(
            "look_at_image",
            "Inspect a local image file (inside the project or pasted clipboard cache) with FreePi Vision and answer a question about it.",
            object! {
                type: "object",
                properties: {
                    path: { type: "string", description: "Path to local image file (png, jpg, webp, gif)" },
                    question: { type: "string", description: "What to inspect or describe in the image" }
                },
                required: ["path", "question"]
            },
        ),
        crate::screenshot_tool::definition(),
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

fn slug_name(raw: &str) -> String {
    let mut out = String::new();
    let mut last_dash = true;
    for ch in raw.to_ascii_lowercase().chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch);
            last_dash = false;
        } else if !last_dash {
            out.push('-');
            last_dash = true;
        }
        if out.len() >= 40 {
            break;
        }
    }
    let trimmed = out.trim_matches('-');
    if trimmed.is_empty() {
        "image".to_owned()
    } else {
        trimmed.to_owned()
    }
}

fn hex6() -> String {
    let mut b = [0_u8; 3];
    let _ = getrandom::getrandom(&mut b);
    format!("{:02x}{:02x}{:02x}", b[0], b[1], b[2])
}

fn text_result(text: String) -> Value {
    object! { content: [object! { "type": "text", text: text.as_str() }] }
}

/// Execute a FreePi tool and return a full tool-result object (`{ content, details }`).
pub fn execute_result(name: &str, args: &Value, cwd: &Path) -> Result<Value, Error> {
    if name == "capture_screenshot" {
        return Ok(crate::screenshot_tool::execute(args, cwd));
    }
    if name == "free_pi_docs" {
        return Ok(text_result(FREEPI_DOCS.to_owned()));
    }
    let base = freepi::base_url();
    let jwt = active_jwt()?;

    match name {
        "generate_image" => {
            let prompt = args["prompt"]
                .as_str()
                .ok_or("generate_image requires a string `prompt`")?;
            let ar = args["aspect_ratio"].as_str();
            let val = api::tool_generate_image(&base, &jwt, prompt, ar)?;
            let Some(image_b64) = val["image_b64"].as_str().filter(|s| !s.is_empty()) else {
                return Ok(text_result(val.pretty(2)));
            };
            let bytes = B64_STD
                .decode(image_b64)
                .map_err(|_| "The server returned invalid base64 image data.")?;
            const MAX_GENERATED_BYTES: usize = 8 * 1024 * 1024;
            if bytes.is_empty() || bytes.len() > MAX_GENERATED_BYTES {
                return Err("Generated image size was out of bounds (empty or >8 MB).".into());
            }
            let mime = sniff_image_mime(&bytes)
                .filter(|m| matches!(m, ImageMime::Png | ImageMime::Jpeg | ImageMime::Webp))
                .ok_or("The server returned an unsupported image format.")?;
            let ext = mime.ext();
            let hint = args["name"].as_str().unwrap_or(prompt);
            let rel = format!("images/{}-{}.{ext}", slug_name(hint), hex6());
            let images_dir = cwd.join("images");
            std::fs::create_dir_all(&images_dir)?;
            let abs = cwd.join(&rel);
            let mut fh = std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&abs)?;
            fh.write_all(&bytes)?;
            let text = format!(
                "Saved image to {rel} ({ext}, {} bytes). You cannot see the image directly; reference this path in your answer or code, or call look_at_image to inspect it.",
                bytes.len()
            );
            let mut details = object! { ok: true, path: rel.as_str() };
            if let Some(cost) = val["cost_usd"].as_str() {
                details["cost_usd"] = cost.into();
            }
            if let Some(model) = val["model"].as_str() {
                details["model"] = model.into();
            }
            Ok(object! {
                content: [object! { "type": "text", text: text.as_str() }],
                details: details,
            })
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
            let allowed = crate::image_paste::allowed_roots_with_paste_cache(cwd);
            let validated = validate_local_image(cwd, path_str, &allowed)
                .map_err(|e| format!("Could not read image {path_str} ({}).", e.as_str()))?;
            const MAX_VISION_BYTES: usize = 5 * 1024 * 1024;
            if validated.data.len() > MAX_VISION_BYTES {
                return Err(format!("{path_str} is larger than 5 MB; resize or crop it first.").into());
            }
            let b64 = B64_STD.encode(&validated.data);
            let val = api::tool_vision(&base, &jwt, &b64, validated.mime.as_str(), question)?;
            let answer = val["answer"]
                .as_str()
                .or_else(|| val["text"].as_str())
                .map(str::to_owned)
                .unwrap_or_else(|| val.pretty(2));
            let mut details = object! { ok: true, path: path_str };
            if let Some(cost) = val["cost_usd"].as_str() {
                details["cost_usd"] = cost.into();
            }
            if let Some(model) = val["model"].as_str() {
                details["model"] = model.into();
            }
            Ok(object! {
                content: [object! { "type": "text", text: answer.as_str() }],
                details: details,
            })
        }
        _ => execute(name, args, cwd).map(text_result),
    }
}

/// Execute a FreePi server-backed tool and return its text output.
pub fn execute(name: &str, args: &Value, cwd: &Path) -> Result<String, Error> {
    if name == "capture_screenshot" {
        let res = crate::screenshot_tool::execute(args, cwd);
        return Ok(res["content"][0]["text"].as_str().unwrap_or("").to_owned());
    }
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
FreePi on Typo — Quick Reference
- Provider: `free-pi` (API: https://api.freepi.ai, override via FREEPI_BASE_URL)
- Auth: `/login` (browser connect or `--device-login` / `FREEPI_DEVICE_LOGIN=1`), `/logout`
- Credits & Billing: `/usage`, `/buy-credits`, `/redeem <code>`, `/dashboard`
- Referrals: `/invite`, `/referrals`
- Sessions & Support: `/close-other-session`, `/feedback <text>`, `/bug <text>`, `/whats-new`
- Privacy & Terms: `/tos` (https://freepi.ai/terms), `/privacy-policy` (https://freepi.ai/privacy)
- Opt-outs: `FREEPI_NO_GRAVITY_PIXEL=1` (sends `x-ad-context: none`), `FREEPI_KEEP_ENV_PROVIDERS=1`";
