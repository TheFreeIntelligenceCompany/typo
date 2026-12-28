//! FreePi video creation and resume tools.

use crate::{
    Error,
    freepi::http::{self, HttpRequest, HttpResponse},
};
use base64::{Engine as _, engine::general_purpose::STANDARD as B64_STD};
use json::{JsonValue as Value, object};
use std::{
    fs::{self, File, OpenOptions},
    io::{Read, Write},
    path::{Path, PathBuf},
    process::Stdio,
    sync::{Arc, Mutex},
    thread,
    time::{Duration, Instant},
};

const IMAGE_MAX_BYTES: u64 = 1024 * 1024;
const IMAGES_MAX_TOTAL_BYTES: usize = 4 * 1024 * 1024;
const VIDEO_MAX_BYTES: u64 = 20 * 1024 * 1024;
const VIDEOS_MAX_TOTAL_BYTES: usize = 40 * 1024 * 1024;
const CATALOG_TIMEOUT_SECS: u64 = 15;
const QUOTE_TIMEOUT_SECS: u64 = 15;
const SUBMIT_TIMEOUT_SECS: u64 = 30;
const STATUS_TIMEOUT_SECS: u64 = 15;
const FILE_TIMEOUT_SECS: u64 = 180;
const MAX_VIDEO_FILE_BYTES: u64 = 512 * 1024 * 1024;
const POLL_INTERVAL: Duration = Duration::from_secs(5);
const MAX_WAIT: Duration = Duration::from_secs(30 * 60);
const MAX_POLL_FAILURES: u32 = 12;

#[derive(Clone, Copy)]
struct Model<'a> {
    value: &'a Value,
}

impl<'a> Model<'a> {
    fn id(self) -> &'a str {
        self.value["id"].as_str().unwrap_or("")
    }

    fn name(self) -> &'a str {
        self.value["name"].as_str().unwrap_or(self.id())
    }
}

/// OpenAI function-calling definitions for FreePi's paid video tools.
pub(crate) fn definitions() -> Vec<Value> {
    vec![
        tool_def(
            "create_video",
            "Render a short video from a structured prompt and save the MP4 under videos/. The model must be in the live FreePi video catalog. A real terminal confirmation of the quoted wallet and credit price is required before submission. Omit wait or set it false to return the paid job id immediately for background resume; set wait=true to wait here.",
            object! {
                type: "object",
                properties: {
                    model: { type: "string", minLength: 1, maxLength: 80, description: "Video model id from the current FreePi video model catalog" },
                    resolution: { type: "string", minLength: 1, maxLength: 20, description: "Optional resolution id from the selected model; omit for its cheapest resolution" },
                    duration_seconds: { type: "integer", minimum: 1, maximum: 30, description: "Clip duration supported by the selected model" },
                    aspect_ratio: { type: "string", enum: ["16:9", "9:16", "1:1"] },
                    subject: { type: "string", minLength: 1, maxLength: 300, description: "The main subject and its appearance" },
                    beats: { type: "array", minItems: 1, maxItems: 6, items: { type: "string", minLength: 1, maxLength: 200 }, description: "Events in order. Optional A-Bs: timing ranges should cover the full clip." },
                    cuts: { type: "boolean", description: "Use camera cuts between beats for a multi-shot clip" },
                    camera: { type: "string", minLength: 1, maxLength: 150 },
                    setting: { type: "string", minLength: 1, maxLength: 150 },
                    lighting: { type: "string", minLength: 1, maxLength: 150 },
                    style: { type: "string", minLength: 1, maxLength: 150 },
                    audio: { type: "string", minLength: 1, maxLength: 200, description: "Sounds or music, or none for silent video" },
                    avoid: { type: "string", minLength: 1, maxLength: 200 },
                    start_image: { type: "string", minLength: 1, description: "Optional PNG, JPEG or WebP inside the project folder; sets the first frame" },
                    end_image: { type: "string", minLength: 1, description: "Optional last frame; requires start_image" },
                    reference_images: { type: "array", maxItems: 4, items: { type: "string", minLength: 1 }, description: "Optional reference image paths inside the project folder; cannot be combined with start_image" },
                    reference_videos: { type: "array", maxItems: 3, items: { type: "string", minLength: 1 }, description: "Optional MP4/MOV camera references inside the project folder; each at most 20 MiB and all at most 40 MiB" },
                    reference_video_links: {
                        type: "array", maxItems: 3,
                        items: { type: "object", properties: {
                            url: { type: "string", minLength: 1, maxLength: 2048, description: "Full HTTP(S) link to a video page" },
                            start_seconds: { type: "number", minimum: 0 },
                            end_seconds: { type: "number", exclusiveMinimum: 0 }
                        }, required: ["url", "start_seconds", "end_seconds"] },
                        description: "Optional clips extracted from user-provided video links; include the source time range"
                    },
                    name: { type: "string", maxLength: 60, description: "Optional short filename hint" },
                    wait: { type: "boolean", description: "Wait for completion and save the MP4; false returns the job id for background resume" }
                },
                required: ["model", "duration_seconds", "aspect_ratio", "subject", "beats", "camera", "setting", "lighting", "style", "audio", "avoid"]
            },
        ),
        tool_def(
            "resume_video",
            "Check or resume an already-paid FreePi video job. Saves the MP4 under videos/ when complete; this never charges again.",
            object! {
                type: "object",
                properties: {
                    job_id: { type: "string", minLength: 36, maxLength: 36, description: "UUID returned by create_video" },
                    name: { type: "string", maxLength: 60, description: "Optional short filename hint" },
                    wait: { type: "boolean", description: "Wait until the render finishes; defaults to true" }
                },
                required: ["job_id"]
            },
        ),
    ]
}

fn tool_def(name: &str, description: &str, parameters: Value) -> Value {
    object! { type: "function", function: { name: name, description: description, parameters: parameters } }
}

/// Execute one video tool. Errors are returned as a normal text tool result so
/// the model receives the server's actionable status while structured details
/// remain available to the terminal UI.
pub(crate) fn execute(
    name: &str,
    args: &Value,
    cwd: &Path,
    base: &str,
    jwt: &str,
    cancel: &crate::provider::Cancellation,
    confirm: Option<&dyn Fn(&str, &str) -> bool>,
) -> Result<Value, Error> {
    match name {
        "create_video" => create_video(args, cwd, base, jwt, cancel, confirm),
        "resume_video" => resume_video(args, cwd, base, jwt, cancel),
        _ => Err(format!("Unknown FreePi video tool: {name}").into()),
    }
}

struct ConfirmedVideoQuote {
    title: String,
    details: String,
    price: u64,
    model: String,
    resolution: String,
    duration: u64,
}

fn confirmation_for_quote(
    quote: &Value,
    expected_model: &str,
    model_label: &str,
    requested_duration: u64,
) -> Result<ConfirmedVideoQuote, String> {
    let Some(price) = quote["price_credits"].as_u64().filter(|price| *price > 0) else {
        return Err("Could not get a valid video price, so nothing was charged.".into());
    };
    let Some(quoted_model) = quote["model"].as_str().filter(|model| !model.is_empty()) else {
        return Err("Could not get a valid video price, so nothing was charged.".into());
    };
    if quoted_model != expected_model {
        return Err(
            "The server returned a price for a different model. Nothing was submitted.".into(),
        );
    }
    let Some(resolution) = quote["resolution"]
        .as_str()
        .filter(|resolution| !resolution.is_empty())
    else {
        return Err(
            "Could not get a valid video resolution and price, so nothing was charged.".into(),
        );
    };
    let wallet = match quote["paid_with"].as_str() {
        Some("purchased") => "purchased",
        Some("premium") | None => "premium",
        Some(_) => {
            return Err(
                "The server returned an unsupported video credit wallet. Nothing was submitted."
                    .into(),
            );
        }
    };
    let Some(balance) = quote["premium_balance_credits"].as_u64() else {
        return Err(
            "The server returned an invalid video credit balance. Nothing was submitted.".into(),
        );
    };
    if balance < price {
        return Err(format!(
            "Video uses {wallet} credits only. This render costs {price} credits and the {wallet} balance is {balance}. Get more with /buy-credits."
        ));
    }

    let duration = if quote["duration_seconds"].is_null() {
        requested_duration
    } else {
        quote["duration_seconds"]
            .as_u64()
            .filter(|duration| *duration > 0)
            .ok_or_else(|| {
                "The server returned an invalid video duration. Nothing was submitted.".to_owned()
            })?
    };
    let wallet_label = if wallet == "purchased" {
        "Purchased"
    } else {
        "Premium"
    };
    Ok(ConfirmedVideoQuote {
        title: format!("Render this video for {price} {wallet} credits?"),
        details: format!(
            "Model: {model_label} · {resolution} · {duration} s\n{wallet_label} credits available: {balance}\n\nCharged when the render starts."
        ),
        price,
        model: quoted_model.to_owned(),
        resolution: resolution.to_owned(),
        duration,
    })
}

fn create_video(
    args: &Value,
    cwd: &Path,
    base: &str,
    jwt: &str,
    cancel: &crate::provider::Cancellation,
    confirm: Option<&dyn Fn(&str, &str) -> bool>,
) -> Result<Value, Error> {
    // Reject a headless call before catalog access, link downloads, file reads,
    // quote requests, or any possible charge.
    let Some(confirm) = confirm else {
        return Ok(failure(
            "Video creation needs an interactive terminal to show the price and collect the user's approval. Nothing was submitted.",
        ));
    };
    validate_create_input(args)?;
    if cancel.aborted() {
        return Ok(failure(
            "Video creation was cancelled before any request was sent.",
        ));
    }
    if !crate::process_env::model_network_enabled() {
        return Ok(failure(
            "Video creation is unavailable in offline mode. Nothing was submitted.",
        ));
    }

    let catalog_response = request_json(
        base,
        jwt,
        "GET",
        "/tools/video/models",
        None,
        &[],
        CATALOG_TIMEOUT_SECS,
        Some(cancel),
    );
    let catalog_response = match catalog_response {
        Ok(response) => response,
        Err(_error) if cancel.aborted() => {
            return Ok(failure(
                "Video creation was cancelled before any request was sent.",
            ));
        }
        Err(error) => {
            return Ok(failure(format!(
                "Could not load the FreePi video model catalog: {error}. Nothing was submitted."
            )));
        }
    };
    if !(200..300).contains(&catalog_response.status) {
        return Ok(response_failure(&catalog_response, "catalog"));
    }
    let catalog = catalog_response.json();
    let Some(model) = find_model(&catalog, args["model"].as_str().unwrap_or("")) else {
        return Ok(failure(
            "That video model is not in the current FreePi catalog. Choose a model returned by GET /tools/video/models.",
        ));
    };
    if let Err(error) = validate_model_inputs(model, args) {
        return Ok(failure(error.to_string()));
    }

    // Link clips are created only after the user-interactive requirement,
    // structured input checks, and live catalog capability checks have passed.
    let refs = match crate::freepi::video_links::prepare(cwd, args, cancel) {
        Ok(refs) => refs,
        Err(error) => {
            return Ok(failure(format!(
                "Could not prepare reference video links: {error}"
            )));
        }
    };
    let normalized_args = refs.args.clone();
    let args = &normalized_args;
    if let Err(error) = validate_create_input(args) {
        return Ok(failure(error.to_string()));
    }
    if let Err(error) = validate_model_inputs(model, args) {
        return Ok(failure(error.to_string()));
    }
    if cancel.aborted() {
        return Ok(failure(
            "Video creation was cancelled before any request was sent.",
        ));
    }

    let (image_payload, planned_inputs) = match load_images(cwd, args) {
        Ok(media) => media,
        Err(error) => return Ok(failure(error.to_string())),
    };
    let (video_payload, video_paths) = match load_videos(cwd, args) {
        Ok(media) => media,
        Err(error) => return Ok(failure(error.to_string())),
    };
    let mut spec = structured_spec(args);
    spec["planned_inputs"] = planned_inputs;
    if !video_payload.is_empty() {
        spec["reference_videos"] = video_payload.clone().into();
    }
    if cancel.aborted() {
        return Ok(failure(
            "Video creation was cancelled before the price quote.",
        ));
    }

    // Like the reference CLI, omit `wait` to return the accepted job id for
    // the parent's background notification handoff.
    let wait = args["wait"].as_bool().unwrap_or(false);
    let name = args["name"]
        .as_str()
        .unwrap_or_else(|| args["subject"].as_str().unwrap_or("video"))
        .to_owned();
    let reference_labels = refs.labels.clone();
    // All reference bytes are now in memory and the request owns them. Remove
    // temporary link clips before entering a potentially long quote/poll flow.
    drop(refs);
    for attempt in 0..3 {
        let quote = match request_json(
            base,
            jwt,
            "POST",
            "/tools/video/quote",
            Some(&spec),
            &[],
            QUOTE_TIMEOUT_SECS,
            Some(cancel),
        ) {
            Ok(response) => response,
            Err(_error) if cancel.aborted() => {
                return Ok(failure(
                    "Video creation was cancelled before the price quote.",
                ));
            }
            Err(error) => {
                return Ok(failure(format!(
                    "Could not get a video price. Nothing was charged. {error}"
                )));
            }
        };
        if !(200..300).contains(&quote.status) {
            return Ok(response_failure(&quote, "quote"));
        }
        let q = quote.json();
        let validated_quote = match confirmation_for_quote(
            &q,
            model.id(),
            model.name(),
            args["duration_seconds"].as_u64().unwrap_or_default(),
        ) {
            Ok(confirmation) => confirmation,
            Err(error) => return Ok(failure(error)),
        };
        let title = validated_quote.title.as_str();
        let mut confirmation_text = validated_quote.details.clone();
        for label in &reference_labels {
            confirmation_text.push('\n');
            confirmation_text.push_str(label);
        }
        for path in &video_paths {
            if path.starts_with(".typo-vref-") {
                continue;
            }
            confirmation_text.push_str("\nCamera reference file: ");
            confirmation_text.push_str(path);
        }
        if cancel.aborted() {
            return Ok(failure(
                "Video creation was cancelled before the price confirmation.",
            ));
        }
        if !confirm(&title, &confirmation_text) {
            return Ok(failure(
                "The user declined the video price. Nothing was charged.",
            ));
        }
        if cancel.aborted() {
            return Ok(failure(
                "Video creation was cancelled before submission. Nothing was charged.",
            ));
        }

        let mut submit_spec = spec.clone();
        for (key, value) in &image_payload {
            submit_spec[key] = value.clone();
        }
        submit_spec["confirmed_price_credits"] = validated_quote.price.into();
        // Deliberately ignore any model supplied approval fields. Only the live quote
        // and the real confirmation callback reach this submit payload.
        let mut nonce = [0u8; 16];
        getrandom::getrandom(&mut nonce)
            .map_err(|_| "Could not create the one-use video confirmation header.")?;
        let nonce = nonce.iter().map(|b| format!("{b:02x}")).collect::<String>();
        let header = [("x-freepi-video-confirmation", nonce.as_str())];

        // Once a submit starts it is not tied to the UI cancellation signal. If the
        // response times out, the charge may have happened, so never retry it blindly.
        let submitted = match request_json(
            base,
            jwt,
            "POST",
            "/tools/video",
            Some(&submit_spec),
            &header,
            SUBMIT_TIMEOUT_SECS,
            None,
        ) {
            Ok(response) => response,
            Err(error) => {
                return Ok(uncertain_submit(format!(
                    "The video render may have been submitted and charged. Do not submit again; check /usage and use resume_video if you have a job id. {error}"
                )));
            }
        };
        if submitted.status == 409 && error_code(&submitted.json()) == "price_changed" {
            if attempt < 2 {
                continue;
            }
            return Ok(response_failure(&submitted, "submit"));
        }
        if !(200..300).contains(&submitted.status) {
            return Ok(response_failure(&submitted, "submit"));
        }
        let receipt = submitted.json();
        let Some(job_id) = receipt["job_id"]
            .as_str()
            .filter(|id| safe_job_id(id))
            .map(str::to_owned)
        else {
            return Ok(uncertain_submit(
                "The server accepted the video request but did not return a safe job id. Do not submit again; check /usage.",
            ));
        };
        let seed = object! {
            job_id: job_id.as_str(),
            model: receipt["model"]
                .as_str()
                .unwrap_or(validated_quote.model.as_str()),
            resolution: validated_quote.resolution.as_str(),
            duration_seconds: validated_quote.duration,
            price_credits: receipt["price_credits"].as_u64().unwrap_or(validated_quote.price),
            price_usd: receipt["price_usd"].as_str().unwrap_or("")
        };
        if !wait {
            return Ok(accepted_pending_result(
                &job_id,
                &seed,
                "Video render started. It was charged once and is running in the background.",
            ));
        }
        return Ok(poll_and_save(
            cwd, base, jwt, cancel, &job_id, &name, &seed, true,
        ));
    }
    Ok(failure(
        "The video price changed repeatedly. Nothing was charged by the final attempt; call create_video again for a fresh quote.",
    ))
}

fn resume_video(
    args: &Value,
    cwd: &Path,
    base: &str,
    jwt: &str,
    cancel: &crate::provider::Cancellation,
) -> Result<Value, Error> {
    let Some(job_id) = args["job_id"].as_str().filter(|id| safe_job_id(id)) else {
        return Err("resume_video requires a valid video job UUID".into());
    };
    let name = args["name"].as_str().unwrap_or("video");
    if let Some(name) = args["name"].as_str()
        && name.chars().count() > 60
    {
        return Err("resume_video `name` must be at most 60 characters".into());
    }
    let wait = args["wait"].as_bool().unwrap_or(true);
    Ok(poll_and_save(
        cwd,
        base,
        jwt,
        cancel,
        job_id,
        name,
        &Value::Null,
        wait,
    ))
}

fn validate_create_input(args: &Value) -> Result<(), Error> {
    if !args.is_object() {
        return Err("create_video requires a structured object".into());
    }
    for (field, max) in [
        ("model", 80),
        ("subject", 300),
        ("camera", 150),
        ("setting", 150),
        ("lighting", 150),
        ("style", 150),
        ("audio", 200),
        ("avoid", 200),
    ] {
        let value = args[field]
            .as_str()
            .ok_or_else(|| format!("create_video requires string `{field}`"))?;
        if value.trim().is_empty() || value.chars().count() > max {
            return Err(
                format!("create_video `{field}` must contain 1 to {max} characters").into(),
            );
        }
    }
    if !args["resolution"].is_null() && !args["resolution"].is_string() {
        return Err("create_video `resolution` must be a string".into());
    }
    if args["resolution"]
        .as_str()
        .is_some_and(|s| s.is_empty() || s.len() > 20)
    {
        return Err("create_video `resolution` must contain 1 to 20 characters".into());
    }
    if !args["duration_seconds"]
        .as_u64()
        .is_some_and(|n| (1..=30).contains(&n))
    {
        return Err("create_video `duration_seconds` must be an integer from 1 to 30".into());
    }
    if !matches!(args["aspect_ratio"].as_str(), Some("16:9" | "9:16" | "1:1")) {
        return Err("create_video `aspect_ratio` must be 16:9, 9:16, or 1:1".into());
    }
    if !args["beats"].is_array() || args["beats"].len() == 0 || args["beats"].len() > 6 {
        return Err("create_video `beats` must contain one to six entries".into());
    }
    for beat in args["beats"].members() {
        let value = beat.as_str().ok_or("Each video beat must be a string")?;
        if value.trim().is_empty() || value.chars().count() > 200 {
            return Err("Each video beat must contain 1 to 200 characters".into());
        }
    }
    for field in ["cuts", "wait"] {
        if !args[field].is_null() && !args[field].is_boolean() {
            return Err(format!("create_video `{field}` must be a boolean").into());
        }
    }
    if !args["name"].is_null() && !args["name"].is_string() {
        return Err("create_video `name` must be a string".into());
    }
    if args["name"].as_str().is_some_and(|s| s.chars().count() > 60) {
        return Err("create_video `name` must be at most 60 characters".into());
    }
    for (field, max) in [
        ("reference_images", 4usize),
        ("reference_videos", 3usize),
        ("reference_video_links", 3usize),
    ] {
        if !args[field].is_null() && !args[field].is_array() {
            return Err(format!("create_video `{field}` must be an array").into());
        }
        if args[field].len() > max {
            return Err(format!("create_video `{field}` allows at most {max} entries").into());
        }
        for path in args[field].members() {
            if field == "reference_images" || field == "reference_videos" {
                if !path.as_str().is_some_and(|s| !s.is_empty()) {
                    return Err(
                        format!("Each `{field}` entry must be a nonempty project path").into(),
                    );
                }
            }
        }
    }
    if args["start_image"].as_str().is_some_and(str::is_empty)
        || args["end_image"].as_str().is_some_and(str::is_empty)
    {
        return Err("Video image paths cannot be empty".into());
    }
    if !args["start_image"].is_null() && !args["start_image"].is_string() {
        return Err("create_video `start_image` must be a project path".into());
    }
    if !args["end_image"].is_null() && !args["end_image"].is_string() {
        return Err("create_video `end_image` must be a project path".into());
    }
    if !args["end_image"].is_null() && args["start_image"].is_null() {
        return Err(
            "end_image only works together with start_image. Add start_image or drop end_image."
                .into(),
        );
    }
    if !args["start_image"].is_null()
        && (!args["reference_images"].members().next().is_none()
            || !args["reference_videos"].members().next().is_none()
            || !args["reference_video_links"].members().next().is_none())
    {
        return Err(
            "start_image cannot be combined with reference images or videos. Pick one input type."
                .into(),
        );
    }
    if !args["reference_video_links"].is_null() {
        for link in args["reference_video_links"].members() {
            let url = link["url"].as_str().ok_or(
                "Each reference_video_links entry needs url, start_seconds and end_seconds",
            )?;
            if url.is_empty() || url.len() > 2048 {
                return Err(
                    "Each reference video link URL must contain 1 to 2048 characters".into(),
                );
            }
            let start = link["start_seconds"]
                .as_f64()
                .ok_or("Each reference video link needs numeric start/end times")?;
            let end = link["end_seconds"]
                .as_f64()
                .ok_or("Each reference video link needs numeric start/end times")?;
            if !start.is_finite()
                || !end.is_finite()
                || start < 0.0
                || end <= start
                || end > 86_400.0
                || end - start > 60.0
            {
                return Err("Reference video link ranges must be finite, positive, and no longer than 60 seconds".into());
            }
        }
    }
    Ok(())
}

fn find_model<'a>(catalog: &'a Value, model_id: &str) -> Option<Model<'a>> {
    let models = &catalog["models"];
    if !models.is_array() || models.len() == 0 {
        return None;
    }
    models
        .members()
        .find(|m| m["id"].as_str() == Some(model_id))
        .map(|value| Model { value })
}

fn validate_model_inputs(model: Model<'_>, args: &Value) -> Result<(), Error> {
    let m = model.value;
    if model.id().is_empty()
        || model.name().is_empty()
        || !m["resolutions"].is_array()
        || m["resolutions"].members().next().is_none()
        || !m["durations"].is_object()
        || !m["accepts"].is_object()
    {
        return Err("The selected entry in the FreePi video catalog is incomplete. Refresh the catalog and try again.".into());
    }
    for field in ["text", "start_image", "end_image"] {
        if !m["accepts"][field].is_boolean() {
            return Err("The selected model has an incomplete input catalog. Refresh the catalog and try again.".into());
        }
    }
    for field in ["reference_images", "reference_videos"] {
        if m["accepts"][field].as_u64().is_none() {
            return Err("The selected model has an incomplete input catalog. Refresh the catalog and try again.".into());
        }
    }
    let start = !args["start_image"].is_null();
    let ref_images = args["reference_images"].len() as u64;
    let ref_videos =
        args["reference_videos"].len() as u64 + args["reference_video_links"].len() as u64;
    let has_any_image = start || ref_images > 0;
    if start && m["accepts"]["start_image"] != true {
        return Err(format!(
            "{} does not accept a start image. Choose a compatible model or remove start_image.",
            model.name()
        )
        .into());
    }
    if !args["end_image"].is_null() && m["accepts"]["end_image"] != true {
        return Err(format!(
            "{} does not accept an end image. Choose a compatible model or remove end_image.",
            model.name()
        )
        .into());
    }
    if ref_images > m["accepts"]["reference_images"].as_u64().unwrap_or(0) {
        return Err(format!(
            "{} accepts at most {} reference images.",
            model.name(),
            m["accepts"]["reference_images"].as_u64().unwrap_or(0)
        )
        .into());
    }
    if ref_videos > m["accepts"]["reference_videos"].as_u64().unwrap_or(0) {
        let limit = m["accepts"]["reference_videos"].as_u64().unwrap_or(0);
        return Err(if limit == 0 {
            format!("{} does not accept reference videos. Choose a model whose catalog says it takes reference videos, or remove them.", model.name()).into()
        } else {
            format!(
                "{} accepts up to {limit} reference videos counting files and links.",
                model.name()
            )
            .into()
        });
    }
    if ref_videos > 3 {
        return Err(
            "create_video takes at most three reference videos counting files and links.".into(),
        );
    }
    if !has_any_image && ref_videos == 0 && m["accepts"]["text"] != true {
        return Err(format!("{} needs a start image or reference input; it does not accept text-only video prompts.", model.name()).into());
    }
    if args["resolution"].as_str().is_some_and(|wanted| {
        !m["resolutions"]
            .members()
            .any(|r| r["id"].as_str() == Some(wanted))
    }) {
        return Err(format!(
            "Resolution is not available for {}. Choose one listed in the current video catalog.",
            model.name()
        )
        .into());
    }
    let durations = if start && !m["durations_image"].is_null() {
        &m["durations_image"]
    } else {
        &m["durations"]
    };
    if !duration_allowed(
        durations,
        args["duration_seconds"].as_u64().unwrap_or_default(),
    ) {
        return Err(format!("The selected duration is not supported by {} for these inputs. Choose a duration from the current catalog.", model.name()).into());
    }
    validate_link_bounds(model, args)?;
    Ok(())
}

fn duration_allowed(contract: &Value, seconds: u64) -> bool {
    match contract["type"].as_str() {
        Some("list") => contract["values"]
            .members()
            .any(|n| n.as_u64() == Some(seconds)),
        Some("range") => {
            contract["min"]
                .as_f64()
                .is_some_and(|min| seconds as f64 >= min)
                && contract["max"]
                    .as_f64()
                    .is_some_and(|max| seconds as f64 <= max)
        }
        _ => false,
    }
}

fn validate_link_bounds(model: Model<'_>, args: &Value) -> Result<(), Error> {
    let links = &args["reference_video_links"];
    if links.members().next().is_none() {
        return Ok(());
    }
    let bounds = &model.value["reference_videos"];
    let each_min = bounds["each_min_seconds"].as_f64();
    let each_max = bounds["each_max_seconds"]
        .as_f64()
        .or_else(|| bounds["total_seconds"].as_f64());
    let total = bounds["total_seconds"].as_f64();
    let mut combined = 0.0;
    for link in links.members() {
        let seconds = link["end_seconds"].as_f64().unwrap_or_default()
            - link["start_seconds"].as_f64().unwrap_or_default();
        if each_min.is_some_and(|min| seconds < min) {
            return Err(format!(
                "{} requires reference clips of at least {} seconds.",
                model.name(),
                each_min.unwrap_or_default()
            )
            .into());
        }
        if each_max.is_some_and(|max| seconds > max) {
            return Err(format!(
                "{} allows reference clips of at most {} seconds.",
                model.name(),
                each_max.unwrap_or_default()
            )
            .into());
        }
        combined += seconds;
    }
    if total.is_some_and(|max| combined > max) {
        return Err(format!(
            "{} allows {} seconds of reference video total; the linked sections exceed that limit.",
            model.name(),
            total.unwrap_or_default()
        )
        .into());
    }
    Ok(())
}

fn structured_spec(args: &Value) -> Value {
    let mut spec = Value::new_object();
    for field in [
        "model",
        "resolution",
        "duration_seconds",
        "aspect_ratio",
        "subject",
        "beats",
        "cuts",
        "camera",
        "setting",
        "lighting",
        "style",
        "audio",
        "avoid",
    ] {
        if !args[field].is_null() {
            spec[field] = args[field].clone();
        }
    }
    spec
}

fn load_images(cwd: &Path, args: &Value) -> Result<(Vec<(String, Value)>, Value), Error> {
    let mut images = Vec::new();
    let mut total = 0usize;
    let mut planned = object! {
        start_image: !args["start_image"].is_null(),
        end_image: !args["end_image"].is_null(),
        reference_images: args["reference_images"].len()
    };
    for key in ["start_image", "end_image"] {
        let Some(path) = args[key].as_str() else {
            continue;
        };
        let (_, bytes) = read_project_file(cwd, path, IMAGE_MAX_BYTES)?;
        total += bytes.len();
        if total > IMAGES_MAX_TOTAL_BYTES {
            return Err("Video images must be at most 1 MiB each and 4 MiB together.".into());
        }
        let mime =
            image_type(&bytes).ok_or_else(|| format!("{path} is not a PNG, JPEG or WebP image"))?;
        images.push((
            key.to_owned(),
            object! { data_b64: B64_STD.encode(bytes), media_type: mime },
        ));
    }
    let mut refs = Vec::new();
    for path in args["reference_images"].members() {
        let path = path.as_str().unwrap_or_default();
        let (_, bytes) = read_project_file(cwd, path, IMAGE_MAX_BYTES)?;
        total += bytes.len();
        if total > IMAGES_MAX_TOTAL_BYTES {
            return Err("Video images must be at most 1 MiB each and 4 MiB together.".into());
        }
        let mime =
            image_type(&bytes).ok_or_else(|| format!("{path} is not a PNG, JPEG or WebP image"))?;
        refs.push(object! { data_b64: B64_STD.encode(bytes), media_type: mime });
    }
    if !refs.is_empty() {
        images.push(("reference_images".to_owned(), refs.into()));
    }
    // Keep the planned_inputs value identical for quote and submit so quote
    // and request validate the same image endpoint and price.
    planned["reference_images"] = (args["reference_images"].len() as u64).into();
    Ok((images, planned))
}

fn load_videos(cwd: &Path, args: &Value) -> Result<(Vec<Value>, Vec<String>), Error> {
    let mut videos = Vec::new();
    let mut paths = Vec::new();
    let mut total = 0usize;
    for path in args["reference_videos"].members() {
        let path = path.as_str().unwrap_or_default();
        let (_, bytes) = read_project_file(cwd, path, VIDEO_MAX_BYTES)?;
        total += bytes.len();
        if total > VIDEOS_MAX_TOTAL_BYTES {
            return Err("Reference videos must be at most 20 MiB each and 40 MiB together.".into());
        }
        let mime = video_type(path, &bytes)
            .ok_or_else(|| format!("{path} is not a valid MP4 or MOV clip"))?;
        videos.push(object! { data_b64: B64_STD.encode(bytes), media_type: mime });
        paths.push(path.to_owned());
    }
    Ok((videos, paths))
}

fn read_project_file(cwd: &Path, path: &str, limit: u64) -> Result<(PathBuf, Vec<u8>), Error> {
    let (real, file) = crate::media_file::open(cwd, path, limit)?;
    let bytes = crate::media_file::read(file, limit)?;
    Ok((real, bytes))
}

fn image_type(bytes: &[u8]) -> Option<&'static str> {
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some("image/png")
    } else if bytes.starts_with(b"\xff\xd8\xff") {
        Some("image/jpeg")
    } else if bytes.len() >= 12 && &bytes[..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        Some("image/webp")
    } else {
        None
    }
}

fn video_type(path: &str, bytes: &[u8]) -> Option<&'static str> {
    if bytes.len() < 12 || &bytes[4..8] != b"ftyp" {
        return None;
    }
    match Path::new(path)
        .extension()?
        .to_str()?
        .to_ascii_lowercase()
        .as_str()
    {
        "mov" => Some("video/quicktime"),
        "mp4" | "m4v" => Some("video/mp4"),
        _ => None,
    }
}

fn request_json(
    base: &str,
    jwt: &str,
    method: &str,
    path: &str,
    body: Option<&Value>,
    headers: &[(&str, &str)],
    timeout_secs: u64,
    cancel: Option<&crate::provider::Cancellation>,
) -> Result<HttpResponse, Error> {
    let url = format!("{}{}", base.trim_end_matches('/'), path);
    let body = body.map(Value::dump);
    let request = HttpRequest {
        method,
        url: &url,
        bearer: Some(jwt),
        headers,
        body: body.as_deref(),
        timeout_secs,
        follow_redirects: false,
    };
    match cancel {
        Some(cancel) => http::send_cancellable(&request, || cancel.aborted()),
        None => http::send(&request),
    }
}

fn response_failure(response: &HttpResponse, phase: &str) -> Value {
    let body = response.json();
    let code = error_code(&body);
    let message = server_message(&body);
    let text = mapped_error(&code, response.status, message.as_deref(), &body, phase);
    let mut out = failure(text);
    out["details"]["http_status"] = response.status.into();
    if !code.is_empty() {
        out["details"]["error_code"] = code.into();
    }
    if let Some(refunded) = body["refunded"].as_bool() {
        out["details"]["refunded"] = refunded.into();
    }
    out
}

fn error_code(body: &Value) -> String {
    body["error"]
        .as_str()
        .or_else(|| body["error"]["code"].as_str())
        .or_else(|| body["code"].as_str())
        .unwrap_or("")
        .to_owned()
}

fn server_message(body: &Value) -> Option<String> {
    body["error"]["message"]
        .as_str()
        .or_else(|| body["message"].as_str())
        .map(str::to_owned)
}

fn mapped_error(
    code: &str,
    status: u16,
    message: Option<&str>,
    body: &Value,
    phase: &str,
) -> String {
    let paid_with = body["paid_with"].as_str().unwrap_or("premium");
    let refund = body["refunded"].as_bool();
    match code {
        "guest_login_required" | "guest_unavailable" => "Video creation needs a GitHub sign-in. Run /login and try again.".into(),
        "video_disabled" | "not_configured" => "Video creation is not enabled on this FreePi server or account.".into(),
        "video_unavailable_for_account" => "Video is not available for this account right now. This account cannot spend credits on video.".into(),
        "invalid_request" => message.map(|m| format!("The server rejected the video request: {m}")).unwrap_or_else(|| "The server rejected the video request. Check the model and structured inputs.".into()),
        "price_confirmation_required" => "The server requires a confirmed video price. Nothing was charged.".into(),
        "premium_required" => {
            match paid_with {
                "purchased" => "Video needs purchased credits. Get some with /buy-credits.".into(),
                "premium" => "Video needs premium credits. Get some with /buy-credits.".into(),
                _ => "The server returned an unsupported video credit wallet. Check the balance before trying again.".into(),
            }
        }
        "video_busy" => "Another video is already rendering on this account. Wait for it or resume its job id.".into(),
        "rate_limited" => "Too many video requests right now. Wait before asking for another render.".into(),
        "account_review" => "Video creation is disabled while this account is under review.".into(),
        "content_rejected" => {
            if refund == Some(true) { format!("The video provider rejected this prompt. {} Do not retry the same prompt; offer to reword it.", refund_note(paid_with)) }
            else if refund == Some(false) { "The video provider rejected this prompt and the charge was not refunded. Do not retry the same prompt; offer to reword it.".into() }
            else { "The video provider rejected this prompt. The refund status is unknown; do not retry the same prompt.".into() }
        }
        "upstream_error" => {
            if refund == Some(true) { format!("The video provider failed. {} You may retry once after checking the job status.", refund_note(paid_with)) }
            else if refund == Some(false) { "The video provider failed and the refund was not confirmed. Check the job before trying again.".into() }
            else if phase == "submit" { "The video provider failed. Check the job and credit balance before retrying.".into() }
            else { "The video provider is unavailable. The quote did not charge credits.".into() }
        }
        "price_changed" => "The price changed since confirmation. Nothing was charged; call create_video for a fresh quote.".into(),
        "not_found" => "No video job exists for that id.".into(),
        "not_ready" => "The video is still rendering. Resume the same job later.".into(),
        "daily_cap" => "The daily video allowance is used up. Wait until it resets or get credits at freepi.ai/extra-credits.".into(),
        "rolling_cap" => "The short-term video usage limit is reached. Wait before submitting another render.".into(),
        "global_cap" => "Video creation is paused for today. Do not submit another render now.".into(),
        "reference_videos_unscreenable" => "Reference video clips are unavailable on this server right now. Use text or image references.".into(),
        _ if status == 404 => "No video job exists for that id.".into(),
        _ if message.is_some() => format!("FreePi video request failed ({status}): {}", message.unwrap_or_default()),
        _ => format!("FreePi video request failed with HTTP {status}."),
    }
}

fn refund_note(paid_with: &str) -> &'static str {
    match paid_with {
        "purchased" => {
            "The charge was refunded as premium credit, which purchased-only video mode cannot use for another video."
        }
        "premium" => "The charge was refunded as premium credit.",
        _ => {
            "The server reported a refund but returned an unsupported wallet. Check the balance before another video."
        }
    }
}

fn poll_and_save(
    cwd: &Path,
    base: &str,
    jwt: &str,
    cancel: &crate::provider::Cancellation,
    job_id: &str,
    name: &str,
    seed: &Value,
    wait: bool,
) -> Value {
    if !safe_job_id(job_id) {
        return failure("The video job id is not valid.");
    }
    let start = Instant::now();
    let mut failures = 0u32;
    loop {
        if cancel.aborted() {
            return pending_result(
                job_id,
                seed,
                "Stopped waiting. The render remains paid and will continue on the server; call resume_video with this job id to check or save it.",
            );
        }
        if start.elapsed() > MAX_WAIT {
            return pending_result(
                job_id,
                seed,
                "The render is taking longer than expected. It remains paid and will continue on the server; call resume_video with this job id later.",
            );
        }
        let path = format!("/tools/video/{job_id}");
        let response = request_json(
            base,
            jwt,
            "GET",
            &path,
            None,
            &[],
            STATUS_TIMEOUT_SECS,
            Some(cancel),
        );
        let response = match response {
            Ok(response) if (200..300).contains(&response.status) => {
                failures = 0;
                response
            }
            Ok(response) => {
                if response.status >= 400 && response.status < 500 && response.status != 429 {
                    let mut result = response_failure(&response, "status");
                    result["details"]["job_id"] = job_id.into();
                    if response.status != 404 {
                        result["details"]["pending"] = true.into();
                    }
                    return result;
                }
                failures += 1;
                if failures >= MAX_POLL_FAILURES {
                    return pending_result(
                        job_id,
                        seed,
                        "The status check kept failing. The paid job remains on the server; call resume_video with this job id later.",
                    );
                }
                if !wait || pause(cancel, POLL_INTERVAL) {
                    return pending_result(
                        job_id,
                        seed,
                        "The render is still running. Call resume_video with this job id to check it later.",
                    );
                }
                continue;
            }
            Err(_) => {
                if cancel.aborted() {
                    return pending_result(
                        job_id,
                        seed,
                        "Stopped waiting. The render remains paid and will continue on the server; call resume_video with this job id to check or save it.",
                    );
                }
                failures += 1;
                if failures >= MAX_POLL_FAILURES {
                    return pending_result(
                        job_id,
                        seed,
                        "The status check kept failing. The paid job remains on the server; call resume_video with this job id later.",
                    );
                }
                if !wait || pause(cancel, POLL_INTERVAL) {
                    return pending_result(
                        job_id,
                        seed,
                        "The render is still running. Call resume_video with this job id to check it later.",
                    );
                }
                continue;
            }
        };
        let status = response.json();
        match status["status"].as_str() {
            Some("completed") => {
                return download_completed(cwd, base, jwt, cancel, job_id, name, seed, &status);
            }
            Some("failed") => return failed_job(job_id, &status),
            Some("queued" | "running") => {
                if !wait {
                    return pending_result(
                        job_id,
                        seed,
                        format!(
                            "Video job status: {}.",
                            status["status"].as_str().unwrap_or("running")
                        ),
                    );
                }
            }
            _ => {
                failures += 1;
                if failures >= MAX_POLL_FAILURES {
                    return pending_result(
                        job_id,
                        seed,
                        "The server returned an invalid status repeatedly. The paid job remains on the server; call resume_video later.",
                    );
                }
            }
        }
        if pause(cancel, POLL_INTERVAL) {
            return pending_result(
                job_id,
                seed,
                "Stopped waiting. The render remains paid and will continue on the server; call resume_video with this job id to check or save it.",
            );
        }
    }
}

fn pause(cancel: &crate::provider::Cancellation, duration: Duration) -> bool {
    let until = Instant::now() + duration;
    while Instant::now() < until {
        if cancel.aborted() {
            return true;
        }
        thread::sleep(
            Duration::from_millis(100).min(until.saturating_duration_since(Instant::now())),
        );
    }
    cancel.aborted()
}

fn failed_job(job_id: &str, status: &Value) -> Value {
    let code = status["error"].as_str().unwrap_or("upstream_error");
    let refunded = status["refunded"].as_bool();
    let paid_with = status["paid_with"].as_str().unwrap_or("premium");
    let message = match code {
        "content_rejected" if refunded == Some(true) => format!("The video provider rejected this prompt. {} Do not retry the same prompt; offer to reword it.", refund_note(paid_with)),
        "content_rejected" if refunded == Some(false) => "The video provider rejected this prompt and the charge was not refunded. Do not retry the same prompt; offer to reword it.".into(),
        "content_rejected" => "The video provider rejected this prompt. The refund status is unknown; do not retry the same prompt.".into(),
        _ if refunded == Some(true) => format!("The video render failed. {}", refund_note(paid_with)),
        _ if refunded == Some(false) => "The video render failed; the charge was not refunded. Check with the user before submitting another render.".into(),
        _ => "The video render failed. The refund status is unknown; check /usage before another submission.".into(),
    };
    let mut result = failure(format!("{message} (job {job_id})"));
    result["details"]["job_id"] = job_id.into();
    if let Some(value) = refunded {
        result["details"]["refunded"] = value.into();
    }
    result
}

fn download_completed(
    cwd: &Path,
    base: &str,
    jwt: &str,
    cancel: &crate::provider::Cancellation,
    job_id: &str,
    name: &str,
    seed: &Value,
    status: &Value,
) -> Value {
    let url = format!(
        "{}{}/file",
        base.trim_end_matches('/'),
        format!("/tools/video/{job_id}")
    );
    let downloaded = match curl_download(&url, jwt, cancel) {
        Ok((status_code, bytes)) if (200..300).contains(&status_code) && !bytes.is_empty() => bytes,
        Ok((status_code, _)) => {
            let text = if status_code == 409 {
                "The server says the video file is not ready yet."
            } else {
                "The completed video could not be downloaded."
            };
            return pending_result(
                job_id,
                seed,
                format!("{text} The job remains paid; call resume_video with this job id later."),
            );
        }
        Err(error) => {
            let note = if cancel.aborted() {
                "Stopped during the download."
            } else {
                "Could not download the completed video."
            };
            return pending_result(
                job_id,
                seed,
                format!(
                    "{note} {error} The job remains paid; call resume_video with this job id later."
                ),
            );
        }
    };
    if cancel.aborted() {
        return pending_result(
            job_id,
            seed,
            "Stopped before saving the completed video. The job remains paid; call resume_video with this job id later.",
        );
    }
    if downloaded.len() < 12 || &downloaded[4..8] != b"ftyp" {
        return pending_result(
            job_id,
            seed,
            "The server returned a completed file that is not an MP4. The job remains paid; call resume_video later or check with the user before another render.",
        );
    }
    let path = match crate::media_file::save(cwd, "videos", name, "mp4", &downloaded) {
        Ok(path) => path,
        Err(error) => {
            return pending_result(
                job_id,
                seed,
                format!(
                    "Could not save the video: {error}. The job remains paid; call resume_video with this job id after fixing the save issue."
                ),
            );
        }
    };
    let model = status["model"]
        .as_str()
        .or_else(|| seed["model"].as_str())
        .unwrap_or("video model");
    let duration = seed["duration_seconds"].as_u64();
    let mut text = format!("Saved video to {path} ({} bytes", downloaded.len());
    if let Some(duration) = duration {
        text.push_str(&format!(", {duration}s"));
    }
    text.push_str(&format!(", {model})."));
    if let Some(prompt) = status["actual_prompt"].as_str() {
        text.push_str(&format!("\nPrompt sent to the video model: {prompt}"));
    }
    let mut details = object! { ok: true, path: path.as_str(), job_id: job_id, model: model, bytes: downloaded.len() };
    for key in [
        "resolution",
        "duration_seconds",
        "price_credits",
        "price_usd",
    ] {
        if !seed[key].is_null() {
            details[key] = seed[key].clone();
        }
    }
    if let Some(prompt) = status["actual_prompt"].as_str() {
        details["actual_prompt"] = prompt.into();
    }
    tool_result(text, details)
}

fn curl_download(
    url: &str,
    jwt: &str,
    cancel: &crate::provider::Cancellation,
) -> Result<(u16, Vec<u8>), Error> {
    if cancel.aborted() {
        return Err("Video download cancelled.".into());
    }
    let parsed = url::Url::parse(url)?;
    if !matches!(parsed.scheme(), "http" | "https")
        || parsed.host_str().is_none()
        || !parsed.username().is_empty()
        || parsed.password().is_some()
    {
        return Err("Unsupported or unsafe FreePi video download URL.".into());
    }
    if jwt.contains(['\r', '\n', '\0']) {
        return Err("Invalid FreePi bearer token.".into());
    }
    let temp = PrivateTempDir::new()?;
    let output = temp.path.join("video-response.bin");
    OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&output)?;
    let config = format!(
        "url = {}\nrequest = \"GET\"\nmax-time = {}\nwrite-out = \"%{{http_code}}\"\noutput = {}\nheader = {}\nheader = \"Accept: video/mp4\"\n",
        crate::provider::config_value(url),
        FILE_TIMEOUT_SECS,
        crate::provider::config_value(&output.to_string_lossy()),
        crate::provider::config_value(&format!("Authorization: Bearer {jwt}")),
    );
    let max_file_size = MAX_VIDEO_FILE_BYTES.to_string();
    let child = crate::process_env::command("curl")
        .args([
            "--disable",
            "--silent",
            "--show-error",
            "--max-filesize",
            max_file_size.as_str(),
            "--config",
            "-",
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("Could not start the video download: {e}"))?;
    let child = Arc::new(Mutex::new(child));
    let active = cancel.track(&child)?;
    if let Some(mut stdin) = child
        .lock()
        .map_err(|_| "Video download process lock failed")?
        .stdin
        .take()
    {
        stdin.write_all(config.as_bytes())?;
    }
    let stdout = child
        .lock()
        .map_err(|_| "Video download process lock failed")?
        .stdout
        .take();
    let stderr = child
        .lock()
        .map_err(|_| "Video download process lock failed")?
        .stderr
        .take();
    let stdout_thread = thread::spawn(move || {
        let mut bytes = Vec::new();
        if let Some(out) = stdout {
            let _ = out.take(64).read_to_end(&mut bytes);
        }
        bytes
    });
    let stderr_thread = thread::spawn(move || {
        let mut bytes = Vec::new();
        if let Some(err) = stderr {
            let _ = err.take(8192).read_to_end(&mut bytes);
        }
        bytes
    });
    let deadline = Instant::now() + Duration::from_secs(FILE_TIMEOUT_SECS + 5);
    let process_status = loop {
        if cancel.aborted() {
            if let Ok(mut child) = child.lock() {
                let _ = child.kill();
                let _ = child.wait();
            }
            drop(active);
            let _ = stdout_thread.join();
            let _ = stderr_thread.join();
            return Err("Video download cancelled.".into());
        }
        if Instant::now() >= deadline {
            if let Ok(mut child) = child.lock() {
                let _ = child.kill();
                let _ = child.wait();
            }
            drop(active);
            let _ = stdout_thread.join();
            let _ = stderr_thread.join();
            return Err("Video download timed out.".into());
        }
        let status = child
            .lock()
            .map_err(|_| "Video download process lock failed")?
            .try_wait()?;
        if let Some(status) = status {
            break status;
        }
        thread::sleep(Duration::from_millis(25));
    };
    drop(active);
    let stdout = stdout_thread.join().unwrap_or_default();
    let stderr = stderr_thread.join().unwrap_or_default();
    let status_code = String::from_utf8_lossy(&stdout)
        .trim()
        .parse::<u16>()
        .unwrap_or(0);
    let file_size = fs::metadata(&output)?.len();
    if !process_status.success() {
        let detail = String::from_utf8_lossy(&stderr).trim().to_owned();
        return Err(if detail.is_empty() {
            "Video download failed.".into()
        } else {
            detail.into()
        });
    }
    if file_size > MAX_VIDEO_FILE_BYTES {
        return Err("The video file exceeds the 512 MiB download limit.".into());
    }
    if !(200..300).contains(&status_code) {
        let file = File::open(output)?;
        let mut body = Vec::new();
        file.take(1024 * 1024).read_to_end(&mut body)?;
        let response = HttpResponse {
            status: status_code,
            headers: Default::default(),
            body: String::from_utf8_lossy(&body).into_owned(),
        };
        let body = response.json();
        return Err(mapped_error(
            &error_code(&body),
            status_code,
            server_message(&body).as_deref(),
            &body,
            "download",
        )
        .into());
    }
    let file = File::open(output)?;
    let mut bytes = Vec::with_capacity(file_size as usize);
    file.take(MAX_VIDEO_FILE_BYTES + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MAX_VIDEO_FILE_BYTES {
        return Err("The video file exceeds the 512 MiB download limit.".into());
    }
    Ok((status_code, bytes))
}

struct PrivateTempDir {
    path: PathBuf,
}

impl PrivateTempDir {
    fn new() -> Result<Self, Error> {
        let base = std::env::temp_dir();
        for _ in 0..16 {
            let mut random = [0u8; 16];
            getrandom::getrandom(&mut random)
                .map_err(|_| "Could not create a private video download folder")?;
            let suffix = random
                .iter()
                .map(|b| format!("{b:02x}"))
                .collect::<String>();
            let path = base.join(format!("typo-video-{}-{suffix}", std::process::id()));
            match fs::create_dir(&path) {
                Ok(()) => {
                    #[cfg(unix)]
                    {
                        use std::os::unix::fs::PermissionsExt;
                        fs::set_permissions(&path, fs::Permissions::from_mode(0o700))?;
                    }
                    return Ok(Self { path });
                }
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(error) => return Err(error.into()),
            }
        }
        Err("Could not create a private video download folder".into())
    }
}

impl Drop for PrivateTempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

fn safe_job_id(id: &str) -> bool {
    if id.len() != 36 {
        return false;
    }
    for (index, byte) in id.bytes().enumerate() {
        match index {
            8 | 13 | 18 | 23 if byte == b'-' => {}
            8 | 13 | 18 | 23 => return false,
            _ if byte.is_ascii_hexdigit() => {}
            _ => return false,
        }
    }
    true
}

fn pending_result(job_id: &str, seed: &Value, text: impl Into<String>) -> Value {
    let mut details = object! { ok: false, pending: true, job_id: job_id };
    for key in [
        "model",
        "resolution",
        "duration_seconds",
        "price_credits",
        "price_usd",
    ] {
        if !seed[key].is_null() {
            details[key] = seed[key].clone();
        }
    }
    tool_result(text, details)
}

fn accepted_pending_result(job_id: &str, seed: &Value, text: impl Into<String>) -> Value {
    let mut details = object! { ok: true, pending: true, background: true, job_id: job_id };
    for key in [
        "model",
        "resolution",
        "duration_seconds",
        "price_credits",
        "price_usd",
    ] {
        if !seed[key].is_null() {
            details[key] = seed[key].clone();
        }
    }
    tool_result(text, details)
}

fn uncertain_submit(text: impl Into<String>) -> Value {
    let details = object! { ok: false, pending: true, outcome_uncertain: true };
    tool_result(text, details)
}

fn failure(text: impl Into<String>) -> Value {
    tool_result(text, object! { ok: false })
}

fn tool_result(text: impl Into<String>, details: Value) -> Value {
    let text: String = text.into();
    object! {
        content: [{ type: "text", text: text.as_str() }],
        details: details
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use json::{JsonValue as Value, object};

    /// Uses an actual seekable MP4 on a local web server and both media helpers.
    #[test]
    #[ignore = "requires yt-dlp, FFmpeg and a local MP4 at least four seconds long"]
    fn linked_clips_survive_until_all_payloads_have_been_read() {
        let url = std::env::var("TYPO_TEST_VIDEO_URL").unwrap();
        crate::screenshot_tool::validate_loopback_url(&url).unwrap();
        let root = std::env::temp_dir().join(crate::freepi::new_uuid());
        std::fs::create_dir(&root).unwrap();
        let args = object! {reference_video_links: [
            {url:url.as_str(), start_seconds:0, end_seconds:1},
            {url:url.as_str(), start_seconds:2, end_seconds:4}
        ]};
        let refs = crate::freepi::video_links::prepare(&root, &args, &Default::default()).unwrap();
        assert_eq!(refs.labels.len(), 2);
        let (payloads, paths) = load_videos(&root, &refs.args).unwrap();
        assert_eq!(payloads.len(), 2);
        assert_ne!(paths[0], paths[1]);
        assert_ne!(payloads[0]["data_b64"], payloads[1]["data_b64"]);
        drop(refs);
        assert!(std::fs::read_dir(&root).unwrap().next().is_none());
        std::fs::remove_dir(root).unwrap();
    }

    #[test]
    fn definitions_expose_both_openai_function_tools() {
        let defs = definitions();
        assert_eq!(defs.len(), 2);
        for (def, name) in defs.iter().zip(["create_video", "resume_video"]) {
            assert_eq!(def["type"], "function");
            assert_eq!(def["function"]["name"], name);
            assert!(def["function"]["parameters"].is_object());
        }
        let create = &defs[0]["function"]["parameters"];
        for field in [
            "model",
            "duration_seconds",
            "aspect_ratio",
            "subject",
            "beats",
            "camera",
            "setting",
            "lighting",
            "style",
            "audio",
            "avoid",
            "start_image",
            "end_image",
            "reference_images",
            "reference_videos",
            "reference_video_links",
            "wait",
        ] {
            assert!(!create["properties"][field].is_null(), "missing {field}");
        }
        assert_eq!(defs[1]["function"]["parameters"]["required"][0], "job_id");
    }

    #[test]
    fn create_input_requires_the_structured_prompt_fields() {
        let empty = object! {};
        assert!(validate_create_input(&empty).is_err());

        let mut valid = valid_input();
        assert!(validate_create_input(&valid).is_ok());
        valid["beats"] = Value::Array(vec![]);
        assert!(validate_create_input(&valid).is_err());
    }

    #[test]
    fn create_input_rejects_invalid_media_combinations() {
        let mut input = valid_input();
        input["end_image"] = "end.png".into();
        assert!(validate_create_input(&input).is_err());

        input["start_image"] = "start.png".into();
        input["reference_images"] = json::array!["ref.png"];
        assert!(validate_create_input(&input).is_err());

        input["reference_images"] = Value::Null;
        input["reference_videos"] = json::array!["camera.mp4"];
        assert!(validate_create_input(&input).is_err());
    }

    #[test]
    fn quote_confirmation_uses_the_selected_wallet_for_price_and_balance() {
        let purchased = object! {
            model: "wan-3.0",
            resolution: "1080p",
            duration_seconds: 5,
            price_credits: 42,
            paid_with: "purchased",
            premium_balance_credits: 87
        };
        let confirmation = confirmation_for_quote(&purchased, "wan-3.0", "Wan 3.0", 5).unwrap();
        assert!(
            confirmation.title.contains("42 purchased credits"),
            "{}",
            confirmation.title
        );
        assert!(
            confirmation
                .details
                .contains("Purchased credits available: 87"),
            "{}",
            confirmation.details
        );
        assert_eq!(confirmation.price, 42);
        assert_eq!(confirmation.model, "wan-3.0");
        assert_eq!(confirmation.resolution, "1080p");
        assert_eq!(confirmation.duration, 5);

        let premium = object! {
            model: "wan-3.0",
            resolution: "1080p",
            duration_seconds: 5,
            price_credits: 42,
            paid_with: "premium",
            premium_balance_credits: 87
        };
        let confirmation = confirmation_for_quote(&premium, "wan-3.0", "Wan 3.0", 5).unwrap();
        assert!(
            confirmation.title.contains("42 premium credits"),
            "{}",
            confirmation.title
        );
        assert!(
            confirmation
                .details
                .contains("Premium credits available: 87"),
            "{}",
            confirmation.details
        );
    }

    #[test]
    fn quote_confirmation_rejects_ambiguous_wallet_or_balance() {
        for quote in [
            object! {
                model: "wan-3.0",
                resolution: "1080p",
                duration_seconds: 5,
                price_credits: 42,
                paid_with: "gift",
                premium_balance_credits: 87
            },
            object! {
                model: "wan-3.0",
                resolution: "1080p",
                duration_seconds: 5,
                price_credits: 42,
                paid_with: "purchased"
            },
            object! {
                model: "wan-3.0",
                resolution: "1080p",
                duration_seconds: 5,
                price_credits: 42,
                paid_with: "premium",
                premium_balance_credits: -1
            },
            object! {
                model: "wan-3.0",
                resolution: "1080p",
                duration_seconds: 5,
                price_credits: 42,
                paid_with: "purchased",
                premium_balance_credits: 41
            },
            object! {
                model: "wan-3.0",
                resolution: "1080p",
                duration_seconds: -1,
                price_credits: 42,
                paid_with: "premium",
                premium_balance_credits: 87
            },
        ] {
            assert!(confirmation_for_quote(&quote, "wan-3.0", "Wan 3.0", 5).is_err());
        }
    }

    #[test]
    fn quote_confirmation_keeps_legacy_wallet_default_as_premium() {
        let quote = object! {
            model: "wan-3.0",
            resolution: "1080p",
            duration_seconds: 5,
            price_credits: 42,
            premium_balance_credits: 87
        };
        let confirmation = confirmation_for_quote(&quote, "wan-3.0", "Wan 3.0", 5).unwrap();
        assert!(
            confirmation.title.contains("42 premium credits"),
            "{}",
            confirmation.title
        );
        assert!(
            confirmation
                .details
                .contains("Premium credits available: 87"),
            "{}",
            confirmation.details
        );
    }

    #[test]
    fn refund_message_distinguishes_charged_wallet_from_refund_destination() {
        assert_eq!(
            refund_note("purchased"),
            "The charge was refunded as premium credit, which purchased-only video mode cannot use for another video."
        );
        assert_eq!(
            refund_note("premium"),
            "The charge was refunded as premium credit."
        );
        assert!(refund_note("gift").contains("unsupported wallet"));
    }

    #[test]
    fn job_ids_must_be_canonical_uuids_before_url_use() {
        assert!(safe_job_id("f47ac10b-58cc-4372-a567-0e02b2c3d479"));
        assert!(!safe_job_id("../file"));
        assert!(!safe_job_id("f47ac10b58cc4372a5670e02b2c3d479"));
    }

    #[test]
    fn create_video_without_real_confirmation_is_rejected_first() {
        let result = execute(
            "create_video",
            &valid_input(),
            Path::new("."),
            "invalid-base-url",
            "unused-token",
            &crate::provider::Cancellation::default(),
            None,
        )
        .unwrap();
        assert!(result["details"]["ok"] == false);
        assert!(
            result["content"][0]["text"]
                .as_str()
                .unwrap_or_default()
                .contains("interactive terminal")
        );
    }

    fn valid_input() -> Value {
        object! {
            model: "wan-3.0",
            duration_seconds: 5,
            aspect_ratio: "16:9",
            subject: "a red kite",
            beats: ["0-5s: the kite rises"],
            camera: "wide shot, slow pan",
            setting: "a windy beach",
            lighting: "late afternoon sun",
            style: "cinematic",
            audio: "ocean waves",
            avoid: "text and logos"
        }
    }

    #[test]
    fn text_limits_count_characters_not_bytes() {
        let long = "\u{65e5}".repeat(150);
        let input = json::object! {
            model: "m", subject: long.as_str(), camera: long.as_str(), setting: "s",
            lighting: "l", style: "s", audio: "a", avoid: "v", duration_seconds: 5,
            aspect_ratio: "16:9", beats: [long.as_str()], name: "\u{65e5}".repeat(60),
        };
        validate_create_input(&input).unwrap();
    }
}
