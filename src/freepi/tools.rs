//! FreePi tools. All of them come with a FreePi model; web search and docs lookup
//! also come with any other model once a FreePi account is stored.

use crate::{
    Error,
    freepi::{self, api, auth, credentials, credits},
    resources,
};
use json::{JsonValue as Value, object};
use std::path::Path;

/// Includes the local tools that ship with FreePi.
pub const TOOL_NAMES: &[&str] = &[
    "find_skill",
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
    "capture_screenshot",
    "preview_3d_model",
    "preview_media",
    "mobile_device",
    "image_to_svg",
    "create_artifact",
    "draft_tweet",
    "agent_drive_save",
    "agent_drive_get",
    "agent_drive_list",
    "bg_list",
    "bg_output",
    "bg_stop",
    "ask_user",
    "submit_plan",
    "delegate_external_agent",
    "fusion_plan",
];

/// The hosted tools that other providers' models get too.
const WEB_TOOLS: [&str; 2] = ["web_search", "docs_lookup"];

/// The web tools turned off with `"defaultTools": ["-name"]`.
static SWITCHED_OFF: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());
/// Whether the latest tool list had Freepi's own web tools, for their on-screen name.
static WEB_DECLARED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub(crate) fn set_switched_off(default_tools: &Value) {
    let off = default_tools
        .members()
        .filter_map(|t| t.as_str()?.strip_prefix('-'))
        .filter(|name| WEB_TOOLS.contains(name))
        .map(str::to_owned)
        .collect();
    if let Ok(mut all) = SWITCHED_OFF.lock() {
        *all = off;
    }
}

/// A stored FreePi account that the web endpoints accept. They refuse guest trials.
pub(crate) fn has_web_account() -> bool {
    active_jwt().is_ok_and(|jwt| credentials::token_kind(&jwt) != credentials::TokenKind::Guest)
}

/// Whether `def` is a Freepi tool that a request to another provider may still declare.
pub(crate) fn kept_for_other_providers(def: &Value) -> bool {
    WEB_TOOLS.iter().any(|name| def["function"]["name"] == *name) && has_web_account()
}

/// The name people see for Freepi's web tools. `None` for anything else, also a
/// personal tool that took the name.
pub(crate) fn label(name: &str) -> Option<&'static str> {
    if !WEB_DECLARED.load(std::sync::atomic::Ordering::Relaxed) {
        return None;
    }
    match name {
        "web_search" => Some("Web search (Freepi)"),
        "docs_lookup" => Some("Docs lookup (Freepi)"),
        _ => None,
    }
}

/// Returns `true` if `name` is a FreePi tool.
pub fn is_freepi_tool(name: &str) -> bool {
    TOOL_NAMES.contains(&name)
}

// Match our own schemas, not a personal extension that happens to use the
// same name (for example web_search).
static HOSTED: std::sync::LazyLock<Vec<Value>> = std::sync::LazyLock::new(definitions);

pub(crate) fn hosted(def: &Value) -> bool {
    let name = &def["function"]["name"];
    if name == "create_video"
        && def["function"]["parameters"]["properties"]["model"]["enum"].is_array()
    {
        let mut generic = def.clone();
        generic["function"]["parameters"]["properties"]["model"].remove("enum");
        return HOSTED.contains(&generic);
    }
    name.as_str().is_some_and(is_freepi_tool) && HOSTED.contains(def)
}

/// Bind only Typo's own declarations to the current model and authenticated
/// catalog. A matching extension name never grants a hosted tool permission.
pub(crate) fn configure_turn(
    active: &mut Value,
    args: &crate::Args,
    catalog: Option<&freepi::video_models::VideoCatalog>,
    fusion: bool,
) {
    let Value::Array(tools) = active else { return };
    for name in ["create_video", freepi::fusion::PLAN_TOOL] {
        let position = tools.iter().position(|d| d["function"]["name"] == name);
        if position.is_some_and(|i| !hosted(&tools[i])) {
            continue;
        }
        let enabled = !args.no_tools
            && !args.no_builtin_tools
            && !args.exclude_tools.iter().any(|t| t == name)
            && (!args.tool_allowlist || args.tools.iter().any(|t| t == name))
            && if name == "create_video" {
                catalog.is_some_and(|c| c.has_usable_models())
            } else {
                fusion
            };
        if !enabled {
            if let Some(i) = position {
                tools.remove(i);
            }
            continue;
        }
        let Some(mut def) = HOSTED
            .iter()
            .find(|d| d["function"]["name"] == name)
            .cloned()
        else {
            continue;
        };
        if name == "create_video"
            && let Some(catalog) = catalog
        {
            def["function"]["parameters"]["properties"]["model"]["enum"] = catalog
                .models
                .iter()
                .filter(|m| m.is_usable())
                .map(|m| m.id.as_str())
                .collect::<Vec<_>>()
                .into();
        }
        if let Some(i) = position {
            tools[i] = def
        } else {
            tools.push(def)
        }
    }
}

pub(crate) fn hosted_skills_enabled(args: &crate::Args) -> bool {
    !args.no_tools && !args.no_builtin_tools && !args.no_skills
        && !resources::offline(args.offline)
        && !args.exclude_tools.iter().any(|name| name == "find_skill")
        && (!args.tool_allowlist || args.tools.iter().any(|name| name == "find_skill"))
}

pub(crate) fn set_active(active: &mut Value, args: &crate::Args, enabled: bool) {
    let Value::Array(tools) = active else { return };
    if args.no_tools || args.no_builtin_tools {
        tools.retain(|d| !hosted(d));
        return;
    }
    let web = !enabled && !resources::offline(args.offline) && has_web_account();
    let off = SWITCHED_OFF.lock().map(|off| off.clone()).unwrap_or_default();
    let choice = freepi::choice::enabled();
    let planner = args.agent.as_deref() == Some("planner")
        || (args.tool_allowlist && args.tools.iter().any(|n| n == "submit_plan"));
    let can_delegate = cfg!(unix) && tools.iter().any(|d| d["function"]["name"] == "subagent");
    let available = |name: &Value| {
        if off.iter().any(|t| name == t.as_str()) {
            return false;
        }
        if !enabled {
            return web && WEB_TOOLS.iter().any(|t| name == *t);
        }
        (name != "find_skill" || hosted_skills_enabled(args))
            && (name != "ask_user" || choice)
            && (name != "submit_plan" || planner)
            && (name != "delegate_external_agent" || can_delegate)
            && name != freepi::fusion::PLAN_TOOL
            // Only an interactive turn with an authenticated model list
            // can advertise a new video submission.
            && name != "create_video"
    };
    tools.retain(|d| available(&d["function"]["name"]) || !hosted(d));
    for def in HOSTED.iter() {
        let name = &def["function"]["name"];
        if available(name)
            && !args.exclude_tools.iter().any(|t| name == t.as_str())
            && (!args.tool_allowlist || args.tools.iter().any(|t| name == t.as_str()))
            && !tools.iter().any(|d| d["function"]["name"] == *name)
        {
            tools.push(def.clone());
        }
    }
    let declared = tools.iter().any(|d| d["function"]["name"] == "web_search" && hosted(d));
    WEB_DECLARED.store(declared, std::sync::atomic::Ordering::Relaxed);
}

pub(crate) fn set_active_for_skills(
    active: &mut Value,
    args: &crate::Args,
    enabled: bool,
    mode: Option<freepi::skills::Mode>,
) {
    set_active(active, args, enabled);
    if let Value::Array(tools) = active {
        tools.retain(|def| {
            !hosted(def)
                || def["function"]["name"] != "find_skill"
                || mode == Some(freepi::skills::Mode::Hosted)
        });
    }
}

/// Correct common argument aliases before hooks, permission checks and schema
/// validation. An explicitly provided canonical key always wins, even if invalid.
pub(crate) fn prepare_builtin(name: &str, args: &mut Value) {
    let (key, aliases): (&str, &[&str]) = match name {
        "read" => ("path", &["file", "file_path"]),
        "bash" => ("command", &["cmd"]),
        _ => return,
    };
    if !args.has_key(key)
        && let Some(&alias) = aliases.iter().find(|&&k| args.has_key(k))
    {
        args[key] = args.remove(alias);
    }
}

/// OpenAI function-calling tool definitions for all FreePi tools.
pub fn definitions() -> Vec<Value> {
    let mut defs = vec![
        tool_def(
            "find_skill",
            "Find specialized FreePi guidance before starting a workflow. Provide exactly one short task and technology query, exact id, or resource handle from a loaded guide. Omit chat, paths, files, and credentials. Look up distinct workflows separately. Skip simple tasks.",
            object! {
                type: "object",
                properties: {
                    query: {type: "string", minLength: 1, maxLength: 300},
                    id: {type: "string", minLength: 1, maxLength: 64},
                    resource: {type: "string", minLength: 1, maxLength: 420}
                },
                additionalProperties: false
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
            "preview_3d_model",
            "Show an interactive 3D model in the terminal. Use after exporting a project OBJ or STL.",
            object! {type:"object", properties:{path:{type:"string", minLength:1, description:"Project .obj or .stl file"}}, required:["path"]},
        ),
        tool_def(
            "preview_media",
            "Show a local photo, image comparison, video storyboard or audio waveform in the terminal. Does not start playback.",
            object! {type:"object", properties:{
                path:{type:"string", minLength:1, description:"A project media file"},
                paths:{type:"array",minItems:1,maxItems:4,items:{type:"string",minLength:1},description:"One to four project images to compare instead of path"}
            }},
        ),
        crate::screenshot_tool::definition(),
        freepi::mobile::definition(),
    ];
    defs.extend(freepi::web::definitions());
    defs.extend(freepi::sites::definitions());
    defs.extend(freepi::images::definitions());
    defs.extend(freepi::video::definitions());
    defs.extend(freepi::artifacts::definitions());
    defs.extend(freepi::drive::definitions());
    defs.extend(freepi::jobs::definitions());
    defs.extend(freepi::choice::definitions());
    defs.push(freepi::external::definition());
    defs.push(freepi::fusion::definition());
    defs
}

pub(super) fn tool_def(name: &str, description: &str, parameters: Value) -> Value {
    object! {
        type: "function",
        function: {
            name: name,
            description: description,
            parameters: parameters,
        }
    }
}

pub(crate) fn active_jwt() -> Result<String, Error> {
    let dir = resources::agent_dir()?;
    let base = freepi::base_url();
    credentials::load_credential(&dir, &base)
        .map(|c| c.token)
        .ok_or_else(|| "Not signed in to FreePi. Run /login first.".into())
}

/// Host capabilities are passed by the runtime, never taken from tool arguments.
pub(crate) struct Context<'a> {
    pub call_id: Option<&'a str>,
    pub session_id: Option<&'a str>,
    pub cwd: &'a Path,
    pub model: &'a Value,
    pub resize: bool,
    pub cancel: &'a crate::provider::Cancellation,
    pub interactive: bool,
}

fn sends_arguments_to_service(name: &str) -> bool {
    matches!(
        name,
        "web_search"
            | "docs_lookup"
            | "freepi_stack"
            | "create_website"
            | "manage_websites"
            | "generate_image"
            | "look_at_image"
            | "image_to_svg"
            | "draft_tweet"
            | "agent_drive_save"
            | "agent_drive_get"
            | "agent_drive_list"
            | "create_video"
            | "resume_video"
    )
}

pub(crate) fn execute_for(
    provider: &str,
    name: &str,
    args: &Value,
    ctx: &Context<'_>,
) -> Result<Value, Error> {
    let other = !freepi::is_freepi_provider(provider);
    if other && !(WEB_TOOLS.contains(&name) && has_web_account()) {
        return Err("FreePi tools require an active FreePi model".into());
    }
    if let Some(reason) = freepi::guard::check_tool_call(name, args) {
        return Err(reason.into());
    }
    if ctx.cancel.aborted() {
        return Err("Cancelled".into());
    }
    // Streaming restores placeholders for local display and local operations.
    // Never forward the restored arguments to a hosted tool. Keep the session
    // lock out of network I/O, confirmation dialogs and background jobs.
    let mut masked;
    let args = if other {
        // The query leaves for a service that is not the model's provider: always mask it.
        masked = masked_for_lookup(args)?;
        &masked
    } else if sends_arguments_to_service(name)
        && let Some(shield) = freepi::shield::for_provider(provider, ctx.session_id)?
    {
        masked = args.clone();
        shield
            .lock()
            .map_err(|_| "Secret Shield unavailable")?
            .scrub_hosted_args(&mut masked)?;
        &masked
    } else {
        args
    };
    let cwd = ctx.cwd;
    // These read or save project files. Say the folder is gone before anything is paid for.
    if matches!(
        name,
        "capture_screenshot" | "generate_image" | "look_at_image" | "image_to_svg" | "create_artifact"
            | "agent_drive_save" | "agent_drive_get" | "create_video" | "resume_video"
    ) {
        crate::tools::require_session_folder(cwd, None)?;
    }
    let base = freepi::base_url();
    let mut result = match name {
        "web_search" | "docs_lookup" | "freepi_stack" => {
            freepi::web::execute(name, args, &base, &active_jwt()?, ctx.call_id, other)?
        }
        "create_website" | "manage_websites" => {
            freepi::sites::execute(name, args, &base, &active_jwt()?, ctx)?
        }
        "ask_user" | "submit_plan" => freepi::choice::execute(name, args, ctx.interactive)?,
        "bg_list" | "bg_output" | "bg_stop" => freepi::jobs::execute(name, args, ctx.cancel)?,
        "preview_3d_model" | "preview_media" => crate::media::preview(cwd, name, args)?,
        "capture_screenshot" => crate::screenshot_tool::execute(args, cwd, ctx.model, ctx.resize)?,
        "mobile_device" => freepi::mobile::execute(args, cwd, ctx.model, ctx.resize, ctx.cancel)?,
        "generate_image" | "look_at_image" => freepi::images::execute(name, args, &base, ctx)?,
        "image_to_svg" | "draft_tweet" | "create_artifact" => {
            let jwt = (name != "create_artifact").then(active_jwt).transpose()?;
            freepi::artifacts::execute(name, args, cwd, &base, jwt.as_deref(), ctx.cancel)?
        }
        "agent_drive_save" | "agent_drive_get" | "agent_drive_list" => {
            freepi::drive::execute(name, args, cwd, &base, &active_jwt()?, ctx.cancel)?
        }
        "create_video" | "resume_video" => {
            let confirm = |title: &str, message: &str| {
                let title = crate::interactive::strip_ansi_and_controls(title, false);
                let message = crate::interactive::strip_ansi_and_controls(message, true);
                matches!(crate::session_picker::select_dialog_with_message(
                    &title, Some(&message), &["Cancel", "Render video"], None, false,
                ), Ok(Some(choice)) if choice == "Render video")
            };
            let interactive = ctx
                .interactive
                .then_some(&confirm as &dyn Fn(&str, &str) -> bool);
            let jwt = if name == "create_video" && !ctx.interactive {
                String::new()
            } else {
                active_jwt()?
            };
            let mut result =
                freepi::video::execute(name, args, cwd, &base, &jwt, ctx.cancel, interactive)?;
            if name == "create_video" && result["details"]["background"] == true {
                freepi::video_notify::follow(cwd, base, jwt, args, &mut result);
            }
            result
        }
        _ => {
            let text = execute_text(name, ctx.interactive)?;
            object! { content:[{type:"text", text:text.as_str()}] }
        }
    };
    if result["details"]["ok"] == false && result["details"]["pending"] != true {
        result["isError"] = true.into();
    }
    if args["open"] == true
        && result["details"]["ok"] == true
        && matches!(name, "generate_image" | "image_to_svg" | "create_artifact")
        && let Some(path) = result["details"]["path"].as_str()
    {
        let opened = ctx.interactive && crate::media::open_local(cwd, path).is_ok();
        result["details"]["opened"] = opened.into();
        if !opened {
            let _ = result["content"]
                .push(object! {type:"text", text:"Saved the file. A local viewer is unavailable."});
        }
    }
    Ok(result)
}

fn masked_for_lookup(args: &Value) -> Result<Value, Error> {
    let mut masked = args.clone();
    for key in ["query", "library", "library_id"] {
        if let Some(text) = masked[key].as_str() {
            masked[key] = freepi::shield::mask(text)?.into();
        }
    }
    Ok(masked)
}

/// Text-only SDK convenience. Never opens a dialog, starts playback or approves a render.
pub fn execute(name: &str, args: &Value, cwd: &Path) -> Result<String, Error> {
    let ctx = Context {
        call_id: None,
        session_id: None,
        cwd,
        model: &Value::Null,
        resize: true,
        cancel: &Default::default(),
        interactive: false,
    };
    let result = execute_for(freepi::PROVIDER_ID, name, args, &ctx)?;
    let text = result["content"]
        .members()
        .filter_map(|c| c["text"].as_str())
        .collect::<Vec<_>>()
        .join("\n");
    if result["isError"] == true {
        return Err(text.into());
    }
    Ok(text)
}

fn execute_text(name: &str, interactive: bool) -> Result<String, Error> {
    if name == "free_pi_docs" {
        return Ok(FREEPI_DOCS.to_owned());
    }
    let base = freepi::base_url();
    let jwt = active_jwt()?;

    match name {
        "free_pi_usage" => {
            let me = api::fetch_me(&base, &jwt)?;
            let stats = api::fetch_stats(&base, &jwt).ok();
            if !freepi::publish_account(&base, &jwt, me.clone()) {
                return Err("FreePi sign-in changed. Run the command again.".into());
            }
            Ok(credits::format_usage_report(&me, stats.as_ref()))
        }
        "free_pi_buy_credits" => {
            let me = api::fetch_me(&base, &jwt)?;
            if !freepi::publish_account(&base, &jwt, me.clone()) {
                return Err("FreePi sign-in changed. Run the command again.".into());
            }
            let url = me
                .buy_url
                .as_deref()
                .unwrap_or("https://freepi.ai/extra-credits");
            let opened = interactive && auth::open_browser(url);
            Ok(format!(
                "Buy FreePi credits: {url}{}\nPacks: $5 → 50k credits · $10 → 100k · $50 → 525k · $250 → 2.75M (card or USDC)",
                if opened { " (opened in browser)" } else { "" }
            ))
        }
        _ => Err(format!("Unknown FreePi tool: {name}").into()),
    }
}

const FREEPI_DOCS: &str = "\
Freepi on Typo — Quick Reference
- Provider: `free-pi` (API: https://api.freepi.ai, override via FREEPI_BASE_URL)
- Auth: `/login guest` for a trial, `/login free-pi` (browser connect or `--device-login` / `FREEPI_DEVICE_LOGIN=1`), `/logout`
- Credits & Billing: `/usage`, `/buy-credits`, `/redeem <code>`, `/dashboard`
- Referrals: `/invite`, `/referrals`
- Sessions & Support: `/close-other-session`, `/feedback <text>`, `/bug <text>`, `/whats-new`
- Privacy & Terms: `/tos` (https://freepi.ai/terms), `/privacy-policy` (https://freepi.ai/privacy)
- Guides: find_skill for specialized tasks or /skill:<id> to load a guide directly. Local skills take precedence.
- Media: generate_image, look_at_image, capture_screenshot, image_to_svg, preview_media, preview_3d_model, /preview
- Video: create_video asks for a price confirmation. Use resume_video with the job ID after submission. Never resubmit to check progress.
- Web: web_search, docs_lookup, freepi_stack, create_website, manage_websites
- Files: create_artifact, /drive, agent_drive_save, agent_drive_list, agent_drive_get
- Ad context opt-out: `FREEPI_NO_GRAVITY_PIXEL=1` (sends `x-ad-context: none`)";

#[cfg(test)]
mod mode_tests {
    use super::*;

    #[test]
    fn a_stored_account_adds_web_search_to_other_providers() {
        let Some(root) = freepi::isolated_test_home(
            "freepi::tools::mode_tests::a_stored_account_adds_web_search_to_other_providers",
        ) else { return };
        let names = |active: &Value| {
            active.members().filter(|d| hosted(d))
                .filter_map(|d| d["function"]["name"].as_str().map(str::to_owned))
                .collect::<Vec<_>>()
        };
        let sign_in = |payload: &str| {
            let file = object! {token: format!("eyJhbGciOiJIUzI1NiJ9.{payload}.x")};
            std::fs::write(credentials::credentials_path(&root), file.dump()).unwrap();
        };
        let own = crate::tools::definitions(&["read"]);
        let active = |args: &crate::Args| {
            let mut active = own.clone();
            set_active(&mut active, args, false);
            active
        };
        let args = crate::Args::default();
        assert_eq!(active(&args), own, "no account");
        sign_in("eyJndWVzdCI6dHJ1ZX0"); // {"guest":true}: Freepi refuses guests
        assert_eq!(active(&args), own, "guest");
        sign_in("eyJzdWIiOiJ1In0"); // {"sub":"u"}
        assert_eq!(names(&active(&args)), ["web_search", "docs_lookup"]);
        assert_eq!(label("web_search"), Some("Web search (Freepi)"));

        // The tool flags and `"-name"` in defaultTools turn them off.
        for args in [
            crate::Args { no_tools: true, ..Default::default() },
            crate::Args { no_builtin_tools: true, ..Default::default() },
            crate::Args { offline: true, ..Default::default() },
            crate::Args { tool_allowlist: true, tools: vec!["read".into()], ..Default::default() },
            crate::Args { exclude_tools: vec!["web_search".into(), "docs_lookup".into()], ..Default::default() },
        ] {
            assert_eq!(active(&args), own);
        }
        set_switched_off(&json::array!["-web_search", "+grep"]);
        assert_eq!(names(&active(&args)), ["docs_lookup"]);
        set_switched_off(&Value::Null);

        // A personal tool of the same name stays, alone and under its own name.
        let mine = tool_def("web_search", "mine", object! {type:"object"});
        let mut mixed = own.clone();
        mixed.push(mine.clone()).unwrap();
        set_active(&mut mixed, &args, false);
        let same: Vec<_> = mixed.members().filter(|d| d["function"]["name"] == "web_search").collect();
        assert_eq!(same, [&mine]);
        assert_eq!(label("web_search"), None);

        // Only the web tools run for another provider.
        let ctx = Context {
            call_id: None, session_id: None, cwd: &root, model: &Value::Null,
            resize: false, cancel: &Default::default(), interactive: false,
        };
        assert!(execute_for("openrouter", "free_pi_docs", &Value::Null, &ctx).is_err());
        assert!(kept_for_other_providers(&definitions()[definitions().iter()
            .position(|d| d["function"]["name"] == "web_search").unwrap()]));

        // What leaves is masked even with Secret Shield off.
        let key = format!("ghp_{}", "A".repeat(40));
        let sent = masked_for_lookup(&object! {query: format!("why does {key} fail"), num_results: 3}).unwrap();
        assert!(!sent.dump().contains(&key) && sent["num_results"] == 3, "{sent}");
    }

    #[test]
    fn find_skill_is_hidden_without_account() {
        let mut active = crate::tools::definitions(&["read"]);
        let args = crate::Args::default();
        set_active_for_skills(
            &mut active,
            &args,
            true,
            Some(freepi::skills::Mode::Bundled { video: false }),
        );
        assert!(active
            .members()
            .all(|d| d["function"]["name"] != "find_skill" || !hosted(d)));
        set_active_for_skills(
            &mut active,
            &args,
            true,
            Some(freepi::skills::Mode::Hosted),
        );
        assert!(active
            .members()
            .any(|d| d["function"]["name"] == "find_skill" && hosted(d)));
    }

    #[test]
    fn find_skill_extension_collision_is_preserved() {
        let extension = object! {
            type: "function",
            function: { name: "find_skill", description: "personal extension", parameters: {type:"object",properties:{}} }
        };
        let mut active = crate::tools::definitions(&["read"]);
        active.push(extension.clone()).unwrap();
        let args = crate::Args::default();
        for mode in [
            Some(freepi::skills::Mode::Bundled { video: false }),
            Some(freepi::skills::Mode::Hosted),
        ] {
            set_active_for_skills(&mut active, &args, true, mode);
            let matches = active
                .members()
                .filter(|d| d["function"]["name"] == "find_skill")
                .collect::<Vec<_>>();
            assert_eq!(matches.len(), 1);
            assert_eq!(matches[0], &extension);
            assert!(!hosted(matches[0]));
        }
    }

    #[test]
    fn find_skill_is_available_only_when_hosted_skills_are_enabled() {
        let mut active = crate::tools::definitions(&["read"]);
        let mut args = crate::Args::default();
        let enabled = |tools: &Value| {
            tools.members().any(|d| d["function"]["name"] == "find_skill" && hosted(d))
        };
        set_active(&mut active, &args, true);
        assert!(enabled(&active));
        set_active(&mut active, &args, false);
        assert!(!enabled(&active));
        args.offline = true;
        set_active(&mut active, &args, true);
        assert!(!enabled(&active));
        args.offline = false;
        args.no_skills = true;
        set_active(&mut active, &args, true);
        assert!(!enabled(&active));
        args.no_skills = false;
        args.tool_allowlist = true;
        args.tools.push("read".into());
        set_active(&mut active, &args, true);
        assert!(!enabled(&active));
        args.tools.push("find_skill".into());
        set_active(&mut active, &args, true);
        assert!(enabled(&active));
        args.exclude_tools.push("find_skill".into());
        set_active(&mut active, &args, true);
        assert!(!enabled(&active));
    }

    #[test]
    fn hosted_queries_mask_session_secrets_without_changing_local_input() {
        let mut shield = freepi::shield::SecretShield::new(true).unwrap();
        let key = "a1b2c3d4".repeat(8);
        let marked = shield.scrub(&format!("private key: {key}"));
        assert!(!marked.contains(&key));
        let local = object! {query:key.as_str(), arguments:[{type:"image", value:key.as_str()}]};
        let mut hosted = local.clone();
        shield.scrub_hosted_args(&mut hosted).unwrap();
        assert!(!hosted.dump().contains(&key));
        assert_eq!(shield.restore(hosted["query"].as_str().unwrap()), key);
        assert_eq!(local["arguments"][0]["value"], key);
        let mut unsafe_name = Value::new_object();
        unsafe_name[key.as_str()] = "value".into();
        assert!(shield.scrub_hosted_args(&mut unsafe_name).is_err());
        for name in [
            "web_search",
            "freepi_stack",
            "create_video",
            "generate_image",
            "agent_drive_save",
        ] {
            assert!(sends_arguments_to_service(name));
        }
        for name in [
            "preview_media",
            "preview_3d_model",
            "ask_user",
            "create_artifact",
        ] {
            assert!(!sends_arguments_to_service(name));
        }
    }

    #[test]
    fn builtin_argument_aliases_preserve_canonical_keys_and_use_freepi_precedence() {
        for (name, mut args, key, expected) in [
            (
                "read",
                object! {file:"first",file_path:"second"},
                "path",
                "first",
            ),
            ("read", object! {file_path:"second"}, "path", "second"),
            (
                "read",
                object! {path:"chosen",file:"ignored"},
                "path",
                "chosen",
            ),
            ("bash", object! {cmd:"pwd"}, "command", "pwd"),
            (
                "bash",
                object! {command:"pwd",cmd:"ignored"},
                "command",
                "pwd",
            ),
        ] {
            prepare_builtin(name, &mut args);
            assert_eq!(args[key], expected);
            crate::tools::validate(name, args).unwrap();
        }
        let mut other = object! {file:"report"};
        prepare_builtin("write", &mut other);
        assert!(!other.has_key("path"));
        let mut invalid = object! {command:Value::Null,cmd:"ignored"};
        prepare_builtin("bash", &mut invalid);
        assert!(invalid["command"].is_null());
    }

    #[test]
    fn unpriced_video_submission_stays_hidden_without_hiding_recovery() {
        let mut tools = Value::new_array();
        set_active(&mut tools, &crate::Args::default(), true);
        let names = || tools.members().map(|d| &d["function"]["name"]);
        assert!(!names().any(|name| name == "create_video"));
        assert!(names().any(|name| name == "resume_video"));
    }

    #[test]
    fn external_delegation_needs_the_normal_subagent_tool() {
        let mut tools = crate::tools::definitions(&["read"]);
        let args = crate::Args::default();
        set_active(&mut tools, &args, true);
        let available = |list: &Value| {
            list.members()
                .any(|d| d["function"]["name"] == "delegate_external_agent")
        };
        assert!(!available(&tools));
        tools
            .push(crate::subagent::definition_for("subagent").unwrap())
            .unwrap();
        set_active(&mut tools, &args, true);
        assert_eq!(
            available(&tools),
            cfg!(unix),
            "the external harness needs a supported subagent runtime"
        );
        set_active(&mut tools, &args, false);
        assert!(!available(&tools));
    }

    #[test]
    fn hosted_tools_follow_the_selected_account_and_respect_exclusions() {
        let mut active = crate::tools::definitions(&["read", "edit"]);
        let own = active.clone();
        let args = crate::Args {
            exclude_tools: vec!["create_video".into()],
            ..Default::default()
        };
        set_active(&mut active, &args, true);
        assert!(
            active
                .members()
                .any(|d| d["function"]["name"] == "free_pi_usage")
        );
        assert!(
            !active
                .members()
                .any(|d| d["function"]["name"] == "create_video")
        );
        set_active(&mut active, &args, false);
        // Not `assert_eq!(active, own)`. Switching off the hosted account deliberately keeps
        // Freepi web search when the developer has a web account (`let web = !enabled && ...
        // has_web_account()` above), and `has_web_account` reads the real signed-in token. So the
        // equality held only on a machine with no account - CI - and failed for everyone signed
        // in, which is the environmental redness #147 reports. Pinning the agent dir here would
        // race: these tests share one process. So assert the contract that actually holds.
        let name_of = |d: &Value| d["function"]["name"].to_string();
        let kept: Vec<String> = active.members().map(name_of).collect();
        for want in own.members().map(name_of) {
            assert!(kept.contains(&want), "switching off dropped {want}: {kept:?}");
        }
        for extra in kept.iter().filter(|n| !own.members().any(|d| name_of(d) == **n)) {
            assert!(
                WEB_TOOLS.contains(&extra.as_str()),
                "switching off left the hosted tool {extra} behind: {kept:?}"
            );
        }
        let args = crate::Args {
            no_tools: true,
            ..Default::default()
        };
        set_active(&mut active, &args, true);
        assert_eq!(active, own);
        let ctx = Context {
            call_id: None,
            session_id: None,
            cwd: Path::new("."),
            model: &Value::Null,
            resize: false,
            cancel: &Default::default(),
            interactive: false,
        };
        assert!(execute_for("anthropic", "free_pi_docs", &Value::Null, &ctx).is_err());
        let defs = definitions();
        assert_eq!(defs.len(), TOOL_NAMES.len());
        for name in TOOL_NAMES {
            assert_eq!(
                defs.iter()
                    .filter(|d| d["function"]["name"] == *name)
                    .count(),
                1,
                "{name}"
            );
        }
    }
}
