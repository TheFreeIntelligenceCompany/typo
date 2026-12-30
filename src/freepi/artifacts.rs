//! FreePi SVG conversion, local HTML artifacts, and tweet drafting tools.
use crate::{
    Error,
    freepi::http::{self, HttpRequest},
};
use json::{JsonValue as Value, object};
use std::{
    fs::{self, OpenOptions},
    io::Write,
    path::{Component, Path},
    time::{Duration, Instant},
};

const SVG_MAX_BYTES: u64 = 5 * 1024 * 1024;
const ARTIFACT_MAX_BYTES: usize = 5 * 1024 * 1024;
const ARTIFACT_MAX_FILES: usize = 20;
const JOB_LIMIT: usize = 240;

pub(crate) fn definitions() -> Vec<Value> {
    vec![
        tool_def(
            "image_to_svg",
            "Convert a local PNG, JPEG, or WebP image into an editable SVG and save it under svgs/.",
            object! {
                type:"object", properties:{
                    path:{type:"string",description:"Image path inside the project folder (up to 5 MiB)."},
                    style:{type:"string",enum:["precise","balanced","creative"],description:"Conversion style; defaults to precise."},
                    max_tokens:{type:"integer",minimum:256,maximum:30000,description:"SVG output token limit; defaults to 8192."},
                    open:{type:"boolean",description:"Request that the saved SVG be opened when supported."}
                }, required:["path"], additionalProperties:false
            },
        ),
        tool_def(
            "draft_tweet",
            "Draft and rank human-sounding X posts from a short spark. This tool only drafts; it never posts.",
            object! {
                type:"object", properties:{
                    spark:{type:"string",minLength:4,maxLength:600,description:"Short rough idea, fact, or angle."},
                    top_k:{type:"integer",minimum:1,maximum:5},
                    num_candidates:{type:"integer",minimum:4,maximum:12},
                    temperature:{type:"number",minimum:0.3,maximum:1.2}
                }, required:["spark"], additionalProperties:false
            },
        ),
        tool_def(
            "create_artifact",
            "Save a self-contained local HTML page in artifacts/ and rebuild artifacts/index.html. Files remain on this computer.",
            object! {
                type:"object", properties:{
                    title:{type:"string",minLength:1,maxLength:120},
                    html:{type:"string",minLength:1,description:"Complete self-contained HTML document."},
                    folder:{type:"string",minLength:1,maxLength:60,description:"Lowercase topic name with at most one nested level."},
                    file:{type:"string",description:"Optional lowercase file name without extension."},
                    open:{type:"boolean",description:"Request that the saved page be opened when supported."},
                    files:{type:"array",maxItems:19,items:{type:"object",properties:{path:{type:"string"},content:{type:"string"}},required:["path","content"],additionalProperties:false}}
                }, required:["title","html","folder"], additionalProperties:false
            },
        ),
    ]
}

fn tool_def(name: &str, description: &str, parameters: Value) -> Value {
    object! {type:"function",function:{name:name,description:description,parameters:parameters}}
}

pub(crate) fn execute(
    name: &str,
    args: &Value,
    cwd: &Path,
    base: &str,
    jwt: Option<&str>,
    cancel: &crate::provider::Cancellation,
) -> Result<Value, Error> {
    let response = match name {
        "image_to_svg" => image_to_svg(args, cwd, base, jwt, cancel),
        "draft_tweet" => draft_tweet(args, base, jwt, cancel),
        "create_artifact" => create_artifact(args, cwd),
        _ => Err(format!("Unknown FreePi artifact tool: {name}").into()),
    };
    match response {
        Ok(value) => Ok(value),
        Err(error) if matches!(name, "image_to_svg" | "draft_tweet" | "create_artifact") => {
            Ok(failure(error.to_string()))
        }
        Err(error) => Err(error),
    }
}

fn result(text: impl Into<String>, details: Value) -> Value {
    let text = text.into();
    object! {content:[{type:"text",text:text.as_str()}],details:details}
}
fn failure(text: impl Into<String>) -> Value {
    result(text, object! {ok:false})
}

fn image_to_svg(
    args: &Value,
    cwd: &Path,
    base: &str,
    jwt: Option<&str>,
    cancel: &crate::provider::Cancellation,
) -> Result<Value, Error> {
    let path = args["path"]
        .as_str()
        .filter(|s| !s.trim().is_empty())
        .ok_or("image_to_svg requires path")?;
    let (real, bytes, mime) = crate::media_file::open_image(cwd, path, SVG_MAX_BYTES)?;
    if !matches!(mime, "image/png" | "image/jpeg" | "image/webp") {
        return Err("SVG conversion accepts PNG, JPEG, and WebP images.".into());
    }
    let style = args["style"].as_str().unwrap_or("precise");
    if !matches!(style, "precise" | "balanced" | "creative") {
        return Err("Invalid SVG style.".into());
    }
    let mut body = object! {image_b64:base64::Engine::encode(&base64::engine::general_purpose::STANDARD, &bytes),media_type:mime,style:style};
    if !args["max_tokens"].is_null() {
        let tokens = args["max_tokens"]
            .as_u32()
            .ok_or("max_tokens must be an integer")?;
        if !(256..=30000).contains(&tokens) {
            return Err("max_tokens must be from 256 to 30000.".into());
        }
        body["max_tokens"] = tokens.into();
    }
    let response = media_job(base, "/tools/svg", &body, jwt, cancel)?;
    if response.body.len() > SVG_MAX_BYTES as usize + 128 * 1024 {
        return Ok(failure(
            "FreePi returned an SVG response that exceeds the 5 MiB limit.",
        ));
    }
    if !(200..300).contains(&response.status) {
        return Ok(failure(friendly_error(&response)));
    }
    let data = response.json();
    let svg = data["svg"]
        .as_str()
        .filter(|s| !s.trim().is_empty())
        .ok_or("FreePi returned an empty SVG.")?;
    if svg.len() > SVG_MAX_BYTES as usize || !svg_safe(svg) {
        return Err("FreePi returned an invalid or unsafe SVG.".into());
    }
    if crate::freepi::ads::redact_secrets(svg) != svg {
        return Err("FreePi returned SVG content that looks like it contains a secret.".into());
    }
    let stem = real
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("vector");
    let rel = crate::media_file::save(cwd, "svgs", stem, "svg", svg.as_bytes())?;
    Ok(result(
        format!("Saved SVG to {rel}"),
        object! {ok:true,path:rel,viewBox:data["viewBox"].clone(),bytes:svg.len(),elapsed_ms:data["elapsed_ms"].clone(),cost_usd:data["cost_usd"].clone()},
    ))
}

fn draft_tweet(
    args: &Value,
    base: &str,
    jwt: Option<&str>,
    cancel: &crate::provider::Cancellation,
) -> Result<Value, Error> {
    let spark = args["spark"].as_str().ok_or("draft_tweet requires spark")?;
    if !(4..=600).contains(&spark.chars().count()) {
        return Err("spark must be between 4 and 600 characters.".into());
    }
    let mut body = object! {spark:spark};
    for (field, min, max) in [("top_k", 1, 5), ("num_candidates", 4, 12)] {
        if !args[field].is_null() {
            let n = args[field]
                .as_u32()
                .ok_or(format!("{field} must be an integer"))?;
            if n < min || n > max {
                return Err(format!("{field} must be from {min} to {max}.").into());
            }
            body[field] = n.into();
        }
    }
    if !args["temperature"].is_null() {
        let t = args["temperature"]
            .as_f64()
            .ok_or("temperature must be a number")?;
        if !t.is_finite() || !(0.3..=1.2).contains(&t) {
            return Err("temperature must be from 0.3 to 1.2.".into());
        }
        body["temperature"] = t.into();
    }
    let response = media_job(base, "/tools/tweet", &body, jwt, cancel)?;
    if response.body.len() > 512 * 1024 {
        return Ok(failure("FreePi returned an oversized tweet response."));
    }
    if !(200..300).contains(&response.status) {
        return Ok(failure(friendly_error(&response)));
    }
    let data = response.json();
    let Value::Array(drafts) = &data["drafts"] else {
        return Err("FreePi returned no tweet drafts.".into());
    };
    if drafts.is_empty() {
        return Err("FreePi returned no tweet drafts.".into());
    }
    let mut text = String::new();
    for (i, draft) in drafts.iter().enumerate() {
        if i > 0 {
            text.push_str("\n\n");
        }
        let human = draft["human_score"].as_f64().unwrap_or(0.0);
        let gate = draft["gate_score"].as_f64().unwrap_or(0.0);
        let violations = draft["violations"]
            .members()
            .filter_map(Value::as_str)
            .collect::<Vec<_>>()
            .join(", ");
        let gate_text = if gate >= 1.0 {
            "clean".to_owned()
        } else {
            format!(
                "warn({})",
                if violations.is_empty() {
                    "soft"
                } else {
                    &violations
                }
            )
        };
        let logic = if draft["logic_ok"].is_null() {
            "unchecked"
        } else if draft["logic_ok"] == true && draft["logic_faithful"] == true {
            "ok"
        } else {
            "flagged"
        };
        text.push_str(&format!(
            "Option {} (human: {}%, gate: {}, logic: {}):\n{}",
            i + 1,
            (human * 100.0).round() as i64,
            gate_text,
            logic,
            draft["text"].as_str().unwrap_or("")
        ));
    }
    Ok(result(
        text,
        object! {ok:true,drafts:drafts.clone(),candidates_generated:data["candidates_generated"].clone(),model:data["model"].clone(),elapsed_ms:data["elapsed_ms"].clone(),cost_usd:data["cost_usd"].clone()},
    ))
}

fn media_job(
    base: &str,
    route: &str,
    body: &Value,
    jwt: Option<&str>,
    cancel: &crate::provider::Cancellation,
) -> Result<http::HttpResponse, Error> {
    let token = jwt.ok_or("Not signed in to FreePi. Run /login first.")?;
    let root = url::Url::parse(base)?;
    if !matches!(root.scheme(), "https" | "http") {
        return Err("Invalid FreePi API URL.".into());
    }
    let deadline = Instant::now() + Duration::from_secs(8 * 60);
    let body = body.dump();
    let mut response = send(
        base,
        &format!("{route}/jobs?wait=20"),
        Some(token),
        Some(&body),
        25,
        cancel,
    )?;
    if response.status == 404 {
        let j = response.json();
        if j["code"] != "job_not_found" && j["error"]["code"] != "job_not_found" {
            return send(base, route, Some(token), Some(&body), 480, cancel);
        }
    }
    let mut polls = 0;
    while response.status == 202 {
        if cancel.aborted() || Instant::now() >= deadline || polls >= JOB_LIMIT {
            return Err("Media job polling was cancelled or exceeded its time limit.".into());
        }
        let data = response.json();
        let job_id = data["job_id"]
            .as_str()
            .ok_or("FreePi returned an invalid media job.")?;
        if job_id.is_empty()
            || !job_id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-')
        {
            return Err("FreePi returned an invalid media job ID.".into());
        }
        let poll = resolve_poll_url(base, route, data["poll_url"].as_str(), job_id)?;
        loop {
            if cancel.aborted() || Instant::now() >= deadline || polls >= JOB_LIMIT {
                return Err("Media job polling was cancelled or exceeded its time limit.".into());
            }
            polls += 1;
            match send_url(&poll, Some(token), None, 30, cancel) {
                Ok(reply) => {
                    response = reply;
                    break;
                }
                Err(_) => {
                    let retry_until = (Instant::now() + Duration::from_secs(2)).min(deadline);
                    while Instant::now() < retry_until {
                        if cancel.aborted() {
                            return Err("Media job polling was cancelled.".into());
                        }
                        std::thread::sleep(Duration::from_millis(100));
                    }
                }
            }
        }
    }
    Ok(response)
}

fn resolve_poll_url(
    base: &str,
    route: &str,
    poll_url: Option<&str>,
    job_id: &str,
) -> Result<String, Error> {
    let root = url::Url::parse(base)?;
    if !matches!(root.scheme(), "https" | "http")
        || !root.username().is_empty()
        || root.password().is_some()
        || root.query().is_some()
        || root.fragment().is_some()
    {
        return Err("Invalid FreePi API URL.".into());
    }
    let mut service = root.clone();
    let prefix = service.path().trim_end_matches('/');
    service.set_path(&format!("{prefix}/{}", route.trim_start_matches('/')));
    service.set_query(None);
    service.set_fragment(None);
    let expected = format!("{}/jobs/", service.path().trim_end_matches('/'));
    let raw = poll_url
        .filter(|s| !s.trim().is_empty())
        .map(str::trim)
        .map(str::to_owned)
        .unwrap_or_else(|| format!("{}{}", expected, job_id));
    if raw.starts_with("//") {
        return Err("FreePi returned an unsafe media job URL.".into());
    }
    let url = if raw.starts_with("http://") || raw.starts_with("https://") {
        url::Url::parse(&raw)?
    } else {
        let route_prefix = format!("{}/", route.trim_matches('/'));
        let relative = raw.trim_start_matches('/');
        let suffix = relative
            .strip_prefix(&route_prefix)
            .ok_or("FreePi returned an unsafe media job URL.")?;
        let mut url = service.clone();
        url.set_path(&format!(
            "{}/{}",
            service.path().trim_end_matches('/'),
            suffix
        ));
        url
    };
    if url.origin() != root.origin()
        || !url.username().is_empty()
        || url.password().is_some()
        || url.path() != format!("{expected}{job_id}")
        || url.path().contains("..")
    {
        return Err("FreePi returned an unsafe media job URL.".into());
    }
    let mut url = url;
    url.query_pairs_mut().append_pair("wait", "25");
    Ok(url.to_string())
}

fn send(
    base: &str,
    route: &str,
    token: Option<&str>,
    body: Option<&str>,
    timeout: u64,
    cancel: &crate::provider::Cancellation,
) -> Result<http::HttpResponse, Error> {
    let url = format!("{}{}", base.trim_end_matches('/'), route);
    send_url(&url, token, body, timeout, cancel)
}
fn send_url(
    url: &str,
    token: Option<&str>,
    body: Option<&str>,
    timeout: u64,
    cancel: &crate::provider::Cancellation,
) -> Result<http::HttpResponse, Error> {
    http::send_cancellable(
        &HttpRequest {
            method: if body.is_some() { "POST" } else { "GET" },
            url,
            bearer: token,
            headers: &[],
            body,
            timeout_secs: timeout,
            follow_redirects: false,
        },
        || cancel.aborted(),
    )
}

fn friendly_error(response: &http::HttpResponse) -> String {
    if response.status == 401 {
        return "Your FreePi sign-in has expired. Run /login.".into();
    }
    let data = response.json();
    let code = data["error"]["code"]
        .as_str()
        .or(data["code"].as_str())
        .unwrap_or("");
    match code {
        "guest_login_required" => "This tool needs a sign-in. Run /login.".into(),
        "daily_cap" => "Your free allowance for today is used up.".into(),
        "rolling_cap" => "Your short-term usage limit is reached.".into(),
        "not_configured" => "This FreePi tool is not enabled on this server.".into(),
        "rate_limited" => "Another request is running or requests are too frequent. Wait a moment before retrying.".into(),
        _ => format!("FreePi could not complete the request (HTTP {}).", response.status),
    }
}

fn svg_safe(svg: &str) -> bool {
    let lower = svg.to_ascii_lowercase();
    let document = lower
        .trim_start()
        .strip_prefix("<?xml")
        .and_then(|s| s.find("?>").map(|i| s[i + 2..].trim_start()))
        .unwrap_or(lower.trim_start());
    document.starts_with("<svg")
        && ![
            "<script",
            "javascript:",
            "data:",
            "<foreignobject",
            "onload=",
            "onclick=",
            "onerror=",
            "onmouseover=",
            "onfocus=",
            "onbegin=",
            "http://",
            "https://",
            "file:",
            "url(//",
        ]
        .iter()
        .any(|s| lower.contains(s))
}

fn create_artifact(args: &Value, cwd: &Path) -> Result<Value, Error> {
    let title = args["title"].as_str().unwrap_or("").trim();
    let html = args["html"].as_str().unwrap_or("");
    let folder = args["folder"].as_str().unwrap_or("").trim();
    if title.is_empty() || title.len() > 120 || html.trim().is_empty() {
        return Ok(failure(
            "Title and HTML are required, and the title must be at most 120 characters.",
        ));
    }
    if !valid_folder(folder) {
        return Ok(failure(
            "Invalid folder: use lowercase letters, numbers, and hyphens, with at most one nested level.",
        ));
    }
    let file = args["file"]
        .as_str()
        .map(str::trim)
        .map(str::to_owned)
        .unwrap_or_else(|| slug(title));
    if !valid_file(&file) {
        return Ok(failure(
            "Invalid file name: use lowercase letters, numbers, and hyphens.",
        ));
    }
    let mut writes = vec![(format!("{folder}/{file}.html"), html.to_owned())];
    if !args["files"].is_null() && !matches!(&args["files"], Value::Array(_)) {
        return Ok(failure("Extra files must be an array."));
    }
    if let Value::Array(files) = &args["files"] {
        if files.len() >= ARTIFACT_MAX_FILES {
            return Ok(failure("Too many files; limit is 20 total."));
        }
        for entry in files {
            let path = entry["path"].as_str().unwrap_or("");
            let content = entry["content"].as_str().unwrap_or("");
            if !safe_relative(path) || crate::freepi::ads::redact_secrets(path) != path {
                return Ok(failure("Invalid extra file path."));
            }
            writes.push((format!("{folder}/{path}"), content.to_owned()));
        }
    }
    let mut seen = std::collections::BTreeSet::new();
    let mut size = 0usize;
    for (rel, content) in &writes {
        if !seen.insert(rel.to_ascii_lowercase()) {
            return Ok(failure("Duplicate artifact file path."));
        }
        if crate::freepi::ads::redact_secrets(content) != *content {
            return Ok(failure(
                "Refused to save content that looks like it contains a secret.",
            ));
        }
        size = size.saturating_add(content.len());
    }
    if size > ARTIFACT_MAX_BYTES {
        return Ok(failure("Artifact files exceed the 5 MiB total limit."));
    }
    if crate::freepi::ads::redact_secrets(&file) != file
        || crate::freepi::ads::redact_secrets(folder) != folder
    {
        return Ok(failure(
            "Refused to save a path that looks like it contains a secret.",
        ));
    }
    let project = cwd.canonicalize()?;
    let root = project.join("artifacts");
    if fs::symlink_metadata(&root).is_ok()
        && (fs::symlink_metadata(&root)?.file_type().is_symlink() || root.canonicalize()? != root)
    {
        return Ok(failure(
            "Refused to write through an artifacts directory link.",
        ));
    }
    for (rel, _) in &writes {
        let target = root.join(rel);
        if !target.starts_with(&root)
            || target == root.join("index.html")
            || has_symlink_component(&root, &target)
        {
            return Ok(failure(
                "Refused to write outside artifacts/ or through a directory link.",
            ));
        }
    }
    let index = root.join("index.html");
    if has_symlink_component(&root, &index) {
        return Ok(failure("Refused to replace a linked artifacts index."));
    }
    for (rel, content) in &writes {
        let target = root.join(rel);
        if let Some(parent) = target.parent() {
            if fs::create_dir_all(parent).is_err() {
                return Ok(failure("Could not create the artifact folder."));
            }
        }
        if has_symlink_component(&root, &target) {
            return Ok(failure("Refused to write through a directory link."));
        }
        if write_atomic(&target, content.as_bytes()).is_err() {
            return Ok(failure(
                "Could not write the artifact files. Some files may already have been saved.",
            ));
        }
    }
    let index_ok = write_atomic(&index, build_index(&root).as_bytes()).is_ok();
    let page = root.join(&writes[0].0);
    Ok(result(
        format!(
            "Saved {title}.\nPage: {}\nIndex: {}{}",
            page.display(),
            index.display(),
            if index_ok {
                ""
            } else {
                "\nThe index could not be rebuilt."
            }
        ),
        object! {ok:true,path:page.to_string_lossy().as_ref(),indexPath:index.to_string_lossy().as_ref(),indexOk:index_ok},
    ))
}

fn valid_folder(folder: &str) -> bool {
    if folder.len() > 60 || folder.is_empty() {
        return false;
    }
    folder.split('/').count() <= 2 && folder.split('/').all(|part| valid_slug_part(part))
}
fn valid_file(file: &str) -> bool {
    file.len() <= 80 && valid_slug_part(file)
}
fn valid_slug_part(part: &str) -> bool {
    !part.is_empty()
        && (part.as_bytes()[0].is_ascii_lowercase() || part.as_bytes()[0].is_ascii_digit())
        && part
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}
fn safe_relative(path: &str) -> bool {
    !path.is_empty()
        && path.len() <= 200
        && !path.starts_with('/')
        && !path.contains('\\')
        && !path.chars().any(|c| c == ':' || c == '\0')
        && path
            .split('/')
            .all(|part| !part.is_empty() && part != "." && part != "..")
}
pub(crate) fn slug(text: &str) -> String {
    let mut out = String::new();
    for part in text
        .to_ascii_lowercase()
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|s| !s.is_empty())
    {
        if !out.is_empty() {
            out.push('-');
        }
        out.push_str(part);
        if out.len() >= 60 {
            break;
        }
    }
    out.truncate(out.len().min(60));
    let trimmed = out.trim_end_matches('-').to_owned();
    if trimmed.is_empty() {
        "page".into()
    } else {
        trimmed
    }
}
fn has_symlink_component(root: &Path, target: &Path) -> bool {
    let mut cur = root.to_path_buf();
    let Ok(rel) = target.strip_prefix(root) else {
        return true;
    };
    for component in rel.components() {
        if let Component::Normal(part) = component {
            cur.push(part);
            if fs::symlink_metadata(&cur).is_ok_and(|meta| meta.file_type().is_symlink()) {
                return true;
            }
        }
    }
    false
}
fn write_atomic(path: &Path, bytes: &[u8]) -> Result<(), Error> {
    let parent = path.parent().ok_or("Invalid artifact path")?;
    let temp = parent.join(format!(
        ".typo-{}-{}.tmp",
        std::process::id(),
        ARTIFACT_TEMP.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    ));
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut out = options.open(&temp)?;
    if let Err(error) = out.write_all(bytes) {
        drop(out);
        let _ = fs::remove_file(&temp);
        return Err(error.into());
    }
    drop(out);
    if let Err(error) = fs::rename(&temp, path) {
        let _ = fs::remove_file(&temp);
        return Err(error.into());
    }
    Ok(())
}
static ARTIFACT_TEMP: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

fn build_index(root: &Path) -> String {
    let mut entries = Vec::new();
    fn visit(root: &Path, dir: &Path, entries: &mut Vec<(String, String, u64)>) {
        let Ok(read) = fs::read_dir(dir) else {
            return;
        };
        let mut children: Vec<_> = read.filter_map(Result::ok).collect();
        children.sort_by_key(|e| e.file_name());
        for entry in children {
            let path = entry.path();
            let Ok(meta) = fs::symlink_metadata(&path) else {
                continue;
            };
            if meta.file_type().is_symlink()
                || entry.file_name().to_string_lossy().starts_with('.')
                || entry.file_name() == "node_modules"
            {
                continue;
            }
            if meta.is_dir() {
                visit(root, &path, entries);
            } else if meta.is_file()
                && path
                    .extension()
                    .is_some_and(|e| e.eq_ignore_ascii_case("html"))
                && path != root.join("index.html")
            {
                let rel = path
                    .strip_prefix(root)
                    .unwrap_or(&path)
                    .to_string_lossy()
                    .replace('\\', "/");
                let title = fs::read(&path)
                    .ok()
                    .and_then(|b| String::from_utf8(b.into_iter().take(65_536).collect()).ok())
                    .and_then(|s| title_from_html(&s))
                    .unwrap_or_else(|| rel.clone());
                entries.push((
                    rel,
                    title,
                    meta.modified()
                        .ok()
                        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                        .map_or(0, |d| d.as_secs()),
                ));
            }
        }
    }
    visit(root, root, &mut entries);
    entries.sort_by(|a, b| b.2.cmp(&a.2));
    let mut body = String::from(
        "<!doctype html><html lang=\"en\"><head><meta charset=\"utf-8\"><meta name=\"viewport\" content=\"width=device-width,initial-scale=1\"><title>Artifacts</title><style>body{font:16px system-ui;max-width:52rem;margin:2rem auto;padding:0 1rem}li{padding:.3rem}</style></head><body><h1>Artifacts</h1><ul>",
    );
    for (rel, title, _) in entries {
        body.push_str(&format!(
            "<li><a href=\"{}\">{}</a></li>",
            html_escape(&rel),
            html_escape(&title)
        ));
    }
    body.push_str("</ul></body></html>");
    body
}
fn title_from_html(html: &str) -> Option<String> {
    let lower = html.to_ascii_lowercase();
    let start = lower.find("<title")?;
    let content = lower[start..].find('>')? + start + 1;
    let end = lower[content..].find("</title>")? + content;
    Some(html[content..end].trim().chars().take(200).collect())
}
fn html_escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn media_poll_url_resolves_relative_path_under_service_prefix() {
        let url = resolve_poll_url(
            "https://api.freepi.ai/gateway/v1",
            "/tools/svg",
            Some("/tools/svg/jobs/job-123"),
            "job-123",
        )
        .unwrap();
        assert_eq!(
            url,
            "https://api.freepi.ai/gateway/v1/tools/svg/jobs/job-123?wait=25"
        );
    }

    #[test]
    fn media_poll_url_rejects_foreign_origin_and_wrong_job_path() {
        assert!(
            resolve_poll_url(
                "https://api.freepi.ai/gateway/v1",
                "/tools/svg",
                Some("https://evil.example/tools/svg/jobs/job-123"),
                "job-123",
            )
            .is_err()
        );
        assert!(
            resolve_poll_url(
                "https://api.freepi.ai/gateway/v1",
                "/tools/svg",
                Some("/gateway/v1/tools/tweet/jobs/job-123"),
                "job-123",
            )
            .is_err()
        );
        assert!(
            resolve_poll_url(
                "https://api.freepi.ai/gateway/v1",
                "/tools/svg",
                Some("//evil.example/tools/svg/jobs/job-123"),
                "job-123",
            )
            .is_err()
        );
    }
    #[test]
    fn writes_local_artifact_and_index_and_rejects_escape() {
        let root = std::env::temp_dir().join(format!("typo-artifact-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir(&root).unwrap();
        let args = object! {title:"Quarterly report",folder:"reports",html:"<!doctype html><title>Quarterly report</title><h1>Ready</h1>"};
        let saved = create_artifact(&args, &root).unwrap();
        assert_eq!(saved["details"]["ok"], true);
        assert!(
            root.join("artifacts/reports/quarterly-report.html")
                .is_file()
        );
        assert!(
            fs::read_to_string(root.join("artifacts/index.html"))
                .unwrap()
                .contains("Quarterly report")
        );
        let bad = object! {title:"Escape",folder:"../outside",html:"<title>bad</title>"};
        assert_eq!(
            create_artifact(&bad, &root).unwrap()["details"]["ok"],
            false
        );
        let secret = object! {title:"Secret page",folder:"reports",html:"api_key=sk123456789012345678901234"};
        assert_eq!(
            create_artifact(&secret, &root).unwrap()["details"]["ok"],
            false
        );
        let duplicate = object! {title:"Duplicate",folder:"reports",html:"<p>one</p>",files:[{path:"duplicate.html",content:"two"}]};
        assert_eq!(
            create_artifact(&duplicate, &root).unwrap()["details"]["ok"],
            false
        );
        assert!(!root.parent().unwrap().join("outside").exists());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn publishes_full_function_schemas() {
        let defs = definitions();
        assert_eq!(defs.len(), 3);
        for (def, name) in defs
            .iter()
            .zip(["image_to_svg", "draft_tweet", "create_artifact"])
        {
            assert_eq!(def["type"], "function");
            assert_eq!(def["function"]["name"], name);
            assert!(def["function"]["parameters"].is_object());
        }
    }

    #[cfg(unix)]
    #[test]
    fn refuses_artifact_root_symlink() {
        use std::os::unix::fs::symlink;
        let root = std::env::temp_dir().join(format!("typo-artifact-link-{}", std::process::id()));
        let outside =
            std::env::temp_dir().join(format!("typo-artifact-outside-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let _ = fs::remove_dir_all(&outside);
        fs::create_dir(&root).unwrap();
        fs::create_dir(&outside).unwrap();
        symlink(&outside, root.join("artifacts")).unwrap();
        let args = object! {title:"No write",folder:"reports",html:"<h1>no</h1>"};
        let response = create_artifact(&args, &root).unwrap();
        assert_eq!(response["details"]["ok"], false);
        assert!(!outside.join("reports/no-write.html").exists());
        fs::remove_file(root.join("artifacts")).unwrap();
        fs::remove_dir_all(root).unwrap();
        fs::remove_dir_all(outside).unwrap();
    }
}
