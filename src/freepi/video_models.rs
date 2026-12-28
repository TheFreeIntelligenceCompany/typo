//! Authenticated FreePi video model discovery and validated runtime catalog.

use crate::{
    Error,
    freepi::http::{self, HttpRequest},
};
use json::JsonValue as Value;
use sha2::{Digest, Sha256};
use std::sync::{Mutex, OnceLock};

const CATALOG_TIMEOUT_SECS: u64 = 3;
const MAX_CATALOG_BYTES: usize = 1024 * 1024;

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct VideoCatalog {
    pub models: Vec<VideoModel>,
    pub paid_with: Option<VideoWallet>,
    pub premium_balance_usd: Option<String>,
    pub premium_balance_credits: Option<i64>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum VideoWallet {
    Premium,
    Purchased,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct VideoModel {
    pub id: String,
    pub name: String,
    pub vendor: String,
    pub summary: String,
    pub durations: VideoDurations,
    pub durations_image: Option<VideoDurations>,
    pub resolutions: Vec<VideoResolution>,
    pub audio: VideoAudio,
    pub accepts: VideoAccepts,
    pub reference_videos: Option<ReferenceVideoLimits>,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum VideoDurations {
    Range { min: f64, max: f64 },
    List(Vec<u64>),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct VideoResolution {
    pub id: String,
    pub credits_per_second: i64,
    pub credits_per_second_no_audio: Option<i64>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum VideoAudio {
    Optional,
    Always,
    None,
    Unknown,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct VideoAccepts {
    pub text: bool,
    pub start_image: bool,
    pub end_image: bool,
    pub reference_images: u64,
    pub reference_videos: u64,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct ReferenceVideoLimits {
    pub each_min_seconds: Option<f64>,
    pub each_max_seconds: Option<f64>,
    pub total_seconds: Option<f64>,
}

impl VideoModel {
    pub fn is_usable(&self) -> bool {
        !self.id.is_empty()
            && !self.name.is_empty()
            && !self.resolutions.is_empty()
            && (self.accepts.text
                || self.accepts.start_image
                || self.accepts.reference_images > 0
                || self.accepts.reference_videos > 0)
    }
}

impl VideoCatalog {
    pub fn has_usable_models(&self) -> bool {
        self.models.iter().any(VideoModel::is_usable)
    }

    /// A concise model-facing description sourced only from validated server data.
    pub fn prompt_summary(&self) -> String {
        self.models
            .iter()
            .filter(|model| model.is_usable())
            .map(model_line)
            .collect::<Vec<_>>()
            .join("\n")
    }
}

#[derive(Clone)]
struct CacheEntry {
    base: String,
    fetched_at: std::time::Instant,
    token_fingerprint: [u8; 32],
    catalog: VideoCatalog,
}

static CACHE: OnceLock<Mutex<Option<CacheEntry>>> = OnceLock::new();

fn cache() -> &'static Mutex<Option<CacheEntry>> {
    CACHE.get_or_init(|| Mutex::new(None))
}

/// Fetch and cache the validated catalog for this API base and credential.
/// The token is never retained: the in-memory cache scope stores only its SHA-256 digest.
pub(crate) fn refresh(base_url: &str, jwt: &str) -> Result<VideoCatalog, Error> {
    // First prompt and startup discovery can overlap. Reuse the authenticated
    // response, never the quote. Execution still checks pricing immediately.
    static FETCH: Mutex<()> = Mutex::new(());
    let _guard = FETCH
        .lock()
        .map_err(|_| "Video model discovery unavailable.")?;
    if let Some(catalog) = cached(base_url, jwt) {
        return Ok(catalog);
    }
    let base = normalize_base(base_url)?;
    if jwt.is_empty() || jwt.contains(['\r', '\n', '\0']) {
        clear();
        return Err("FreePi video discovery needs an active account credential.".into());
    }
    // Never keep an older catalog visible if refresh fails or the account changes.
    clear();
    if !crate::process_env::model_network_enabled() {
        return Err("FreePi video model discovery is disabled in offline mode.".into());
    }
    let url = format!("{}/tools/video/models", base.trim_end_matches('/'));
    let response = http::send(&HttpRequest {
        method: "GET",
        url: &url,
        bearer: Some(jwt),
        headers: &[],
        body: None,
        timeout_secs: CATALOG_TIMEOUT_SECS,
        follow_redirects: false,
    })?;
    if !(200..300).contains(&response.status) {
        return Err(format!(
            "FreePi video model discovery failed (HTTP {}).",
            response.status
        )
        .into());
    }
    if response.body.len() > MAX_CATALOG_BYTES {
        return Err("FreePi returned an oversized video model catalog.".into());
    }
    let value = json::parse(&response.body)
        .map_err(|_| "FreePi returned an invalid video model catalog.")?;
    let catalog = parse_catalog(value)?;
    if !catalog.has_usable_models() {
        return Err("FreePi has no usable video models available for this account.".into());
    }
    let entry = CacheEntry {
        base,
        fetched_at: std::time::Instant::now(),
        token_fingerprint: Sha256::digest(jwt.as_bytes()).into(),
        catalog: catalog.clone(),
    };
    *cache()
        .lock()
        .map_err(|_| "Video model cache unavailable")? = Some(entry);
    Ok(catalog)
}

/// Refresh from the active, issuer-bound FreePi credential without exposing the token to callers.
pub(crate) fn refresh_active() -> Result<VideoCatalog, Error> {
    let base = crate::freepi::base_url();
    let dir = match crate::resources::agent_dir() {
        Ok(dir) => dir,
        Err(error) => {
            clear();
            return Err(error);
        }
    };
    let Some(credential) = crate::freepi::credentials::load_credential(&dir, &base) else {
        clear();
        return Err("Sign in to FreePi to load video models.".into());
    };
    refresh(&base, &credential.token)
}

/// Get the cached catalog only when both its API base and credential still match.
pub(crate) fn cached(base_url: &str, jwt: &str) -> Option<VideoCatalog> {
    let base = normalize_base(base_url).ok()?;
    if jwt.is_empty() || jwt.contains(['\r', '\n', '\0']) {
        clear();
        return None;
    }
    let fingerprint: [u8; 32] = Sha256::digest(jwt.as_bytes()).into();
    let mut slot = cache().lock().ok()?;
    let entry = slot.as_ref()?;
    if entry.base == base
        && entry.token_fingerprint == fingerprint
        && entry.fetched_at.elapsed() < std::time::Duration::from_secs(300)
    {
        Some(entry.catalog.clone())
    } else {
        *slot = None;
        None
    }
}

/// Read the cached catalog only for the current configured host and issuer-bound credential.
pub(crate) fn cached_active() -> Option<VideoCatalog> {
    let base = crate::freepi::base_url();
    let dir = match crate::resources::agent_dir() {
        Ok(dir) => dir,
        Err(_) => {
            clear();
            return None;
        }
    };
    let Some(credential) = crate::freepi::credentials::load_credential(&dir, &base) else {
        clear();
        return None;
    };
    cached(&base, &credential.token)
}

/// Drop the process-local catalog on logout or when FreePi credentials are cleared.
pub(crate) fn clear() {
    if let Ok(mut slot) = cache().lock() {
        *slot = None;
    }
}

fn normalize_base(base_url: &str) -> Result<String, Error> {
    let parsed = url::Url::parse(base_url.trim())
        .map_err(|_| "Invalid FreePi API base URL for video model discovery")?;
    if !matches!(parsed.scheme(), "http" | "https")
        || parsed.host_str().is_none()
        || !parsed.username().is_empty()
        || parsed.password().is_some()
        || parsed.query().is_some()
        || parsed.fragment().is_some()
    {
        return Err("Invalid FreePi API base URL for video model discovery".into());
    }
    Ok(parsed.as_str().trim_end_matches('/').to_owned())
}

fn parse_catalog(value: Value) -> Result<VideoCatalog, Error> {
    let model_values = match &value["models"] {
        Value::Array(items) => items,
        _ => return Err("FreePi video model catalog is missing its models array".into()),
    };
    let models = model_values
        .iter()
        .map(parse_model)
        .collect::<Result<Vec<_>, _>>()?;
    let paid_with = match value["paid_with"].as_str() {
        None => None,
        Some("premium") => Some(VideoWallet::Premium),
        Some("purchased") => Some(VideoWallet::Purchased),
        Some(_) => return Err("FreePi returned an unsupported video wallet".into()),
    };
    let premium_balance_usd =
        optional_string(&value["premium_balance_usd"], "premium_balance_usd")?;
    let premium_balance_credits =
        optional_i64(&value["premium_balance_credits"], "premium_balance_credits")?;
    Ok(VideoCatalog {
        models,
        paid_with,
        premium_balance_usd,
        premium_balance_credits,
    })
}

fn parse_model(value: &Value) -> Result<VideoModel, Error> {
    let id = required_text(&value["id"], "model id", 128)?;
    let name = required_text(&value["name"], "model name", 160)?;
    let vendor = required_text(&value["vendor"], "model vendor", 100)?;
    let summary = required_text(&value["summary"], "model summary", 600)?;
    let durations = parse_durations(&value["durations"])?;
    let durations_image = if value["durations_image"].is_null() {
        None
    } else {
        Some(parse_durations(&value["durations_image"])?)
    };
    let resolution_values = match &value["resolutions"] {
        Value::Array(items) => items,
        _ => return Err("FreePi video model has invalid resolutions".into()),
    };
    let resolutions = resolution_values
        .iter()
        .map(parse_resolution)
        .collect::<Result<Vec<_>, _>>()?;
    let audio = match value["audio"].as_str() {
        Some("optional") => VideoAudio::Optional,
        Some("always") => VideoAudio::Always,
        Some("none") => VideoAudio::None,
        Some("unknown") => VideoAudio::Unknown,
        _ => return Err("FreePi video model has invalid audio capability".into()),
    };
    let accepts = &value["accepts"];
    let accepts = VideoAccepts {
        // The upstream CLI treats a missing text flag from older servers as true.
        text: if accepts["text"].is_null() {
            true
        } else {
            required_bool(&accepts["text"], "accepts.text")?
        },
        start_image: required_bool(&accepts["start_image"], "accepts.start_image")?,
        end_image: required_bool(&accepts["end_image"], "accepts.end_image")?,
        reference_images: required_nonnegative(
            &accepts["reference_images"],
            "accepts.reference_images",
        )?,
        reference_videos: required_nonnegative(
            &accepts["reference_videos"],
            "accepts.reference_videos",
        )?,
    };
    let reference_videos = if value["reference_videos"].is_null() {
        None
    } else {
        let limits = &value["reference_videos"];
        Some(ReferenceVideoLimits {
            each_min_seconds: optional_positive_number(
                &limits["each_min_seconds"],
                "reference_videos.each_min_seconds",
            )?,
            each_max_seconds: optional_positive_number(
                &limits["each_max_seconds"],
                "reference_videos.each_max_seconds",
            )?,
            total_seconds: optional_positive_number(
                &limits["total_seconds"],
                "reference_videos.total_seconds",
            )?,
        })
    };
    if let Some(limits) = reference_videos.as_ref()
        && limits
            .each_min_seconds
            .zip(limits.each_max_seconds)
            .is_some_and(|(min, max)| min > max)
    {
        return Err("FreePi video model has inconsistent reference-video limits".into());
    }
    Ok(VideoModel {
        id,
        name,
        vendor,
        summary,
        durations,
        durations_image,
        resolutions,
        audio,
        accepts,
        reference_videos,
    })
}

fn parse_durations(value: &Value) -> Result<VideoDurations, Error> {
    match value["type"].as_str() {
        Some("range") => {
            let min = required_positive_number(&value["min"], "duration min")?;
            let max = required_positive_number(&value["max"], "duration max")?;
            if min > max {
                return Err("FreePi video model has an invalid duration range".into());
            }
            Ok(VideoDurations::Range { min, max })
        }
        Some("list") => {
            let duration_values = match &value["values"] {
                Value::Array(items) => items,
                _ => return Err("FreePi video model has invalid duration choices".into()),
            };
            let values = duration_values
                .iter()
                .map(|n| required_nonnegative(n, "duration choice"))
                .collect::<Result<Vec<_>, _>>()?;
            if values.is_empty() || values.contains(&0) {
                return Err("FreePi video model has invalid duration choices".into());
            }
            Ok(VideoDurations::List(values))
        }
        _ => Err("FreePi video model has an unknown duration format".into()),
    }
}

fn parse_resolution(value: &Value) -> Result<VideoResolution, Error> {
    Ok(VideoResolution {
        id: required_text(&value["id"], "resolution id", 40)?,
        credits_per_second: required_nonnegative_i64(
            &value["credits_per_second"],
            "credits_per_second",
        )?,
        credits_per_second_no_audio: optional_nonnegative_i64(
            &value["credits_per_second_no_audio"],
            "credits_per_second_no_audio",
        )?,
    })
}

fn required_text(value: &Value, field: &str, max_chars: usize) -> Result<String, Error> {
    let text = value
        .as_str()
        .ok_or_else(|| format!("FreePi video model has invalid {field}"))?;
    let text = text.trim();
    if text.is_empty() || text.chars().count() > max_chars || text.chars().any(unsafe_text_char) {
        return Err(format!("FreePi video model has invalid {field}").into());
    }
    Ok(text.to_owned())
}

fn unsafe_text_char(ch: char) -> bool {
    ch.is_control()
        || matches!(
            ch,
            '\u{061c}' | '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}'
                | '\u{2060}'..='\u{2069}' | '\u{feff}'
        )
}

fn required_bool(value: &Value, field: &str) -> Result<bool, Error> {
    value
        .as_bool()
        .ok_or_else(|| format!("FreePi video model has invalid {field}").into())
}

fn required_nonnegative(value: &Value, field: &str) -> Result<u64, Error> {
    value
        .as_u64()
        .ok_or_else(|| format!("FreePi video model has invalid {field}").into())
}

fn required_nonnegative_i64(value: &Value, field: &str) -> Result<i64, Error> {
    value
        .as_i64()
        .filter(|n| *n >= 0)
        .ok_or_else(|| format!("FreePi video model has invalid {field}").into())
}

fn optional_nonnegative_i64(value: &Value, field: &str) -> Result<Option<i64>, Error> {
    if value.is_null() {
        return Ok(None);
    }
    required_nonnegative_i64(value, field).map(Some)
}

fn required_positive_number(value: &Value, field: &str) -> Result<f64, Error> {
    let number = value
        .as_f64()
        .ok_or_else(|| format!("FreePi video model has invalid {field}"))?;
    if number.is_finite() && number > 0.0 {
        Ok(number)
    } else {
        Err(format!("FreePi video model has invalid {field}").into())
    }
}

fn optional_positive_number(value: &Value, field: &str) -> Result<Option<f64>, Error> {
    if value.is_null() {
        return Ok(None);
    }
    required_positive_number(value, field).map(Some)
}

fn optional_string(value: &Value, field: &str) -> Result<Option<String>, Error> {
    if value.is_null() {
        return Ok(None);
    }
    let text = value
        .as_str()
        .ok_or_else(|| format!("FreePi video catalog has invalid {field}"))?;
    if text.len() > 100 || text.chars().any(unsafe_text_char) {
        return Err(format!("FreePi video catalog has invalid {field}").into());
    }
    Ok(Some(text.to_owned()))
}

fn optional_i64(value: &Value, field: &str) -> Result<Option<i64>, Error> {
    if value.is_null() {
        return Ok(None);
    }
    value
        .as_i64()
        .filter(|n| *n >= 0)
        .map(Some)
        .ok_or_else(|| format!("FreePi video catalog has invalid {field}").into())
}

fn format_credits(value: i64) -> String {
    let digits = value.to_string();
    let mut out = String::with_capacity(digits.len() + digits.len() / 3);
    for (i, ch) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(ch);
    }
    out
}

fn format_durations(durations: &VideoDurations) -> String {
    match durations {
        VideoDurations::Range { min, max } => format!("{min}-{max}s"),
        VideoDurations::List(values) => values
            .iter()
            .map(|n| format!("{n}s"))
            .collect::<Vec<_>>()
            .join("/"),
    }
}

fn model_line(model: &VideoModel) -> String {
    let resolutions = model
        .resolutions
        .iter()
        .map(|resolution| {
            let audio_rate = resolution
                .credits_per_second_no_audio
                .map(|rate| format!(" ({} no audio)", format_credits(rate)))
                .unwrap_or_default();
            format!(
                "{}@{}c/s{audio_rate}",
                resolution.id,
                format_credits(resolution.credits_per_second)
            )
        })
        .collect::<Vec<_>>()
        .join(", ");
    let text = if model.accepts.text {
        "text input"
    } else {
        "no text-only endpoint"
    };
    let mut inputs = Vec::new();
    if model.accepts.start_image {
        inputs.push("start image");
    }
    if model.accepts.end_image {
        inputs.push("end image");
    }
    if model.accepts.reference_images > 0 {
        inputs.push("reference images");
    }
    if model.accepts.reference_videos > 0 {
        inputs.push("reference videos");
    }
    let capability = if model.accepts.text {
        text.to_owned()
    } else {
        format!(
            "{text}; needs {}",
            if inputs.is_empty() {
                "an image or video input".to_owned()
            } else {
                inputs.join(" or ")
            }
        )
    };
    let audio = match model.audio {
        VideoAudio::Optional => "audio optional",
        VideoAudio::Always => "audio always on",
        VideoAudio::None => "silent only",
        VideoAudio::Unknown => "audio behavior unknown",
    };
    let mut line = format!(
        "{} — {} ({}): {}; {}; {} · {} · {}",
        model.id,
        model.name,
        model.vendor,
        model.summary,
        format_durations(&model.durations),
        resolutions,
        audio,
        capability
    );
    if let Some(image_durations) = model.durations_image.as_ref() {
        if image_durations != &model.durations {
            line.push_str(&format!(
                " · image durations {}",
                format_durations(image_durations)
            ));
        }
    }
    if model.accepts.reference_videos > 0 {
        line.push_str(&format!(
            " · up to {} reference videos",
            model.accepts.reference_videos
        ));
        if let Some(limits) = model.reference_videos.as_ref() {
            let each_min = limits
                .each_min_seconds
                .map(|n| format!("min {n}s "))
                .unwrap_or_default();
            let each_max = limits
                .each_max_seconds
                .map(|n| format!("max {n}s "))
                .unwrap_or_default();
            let total = limits
                .total_seconds
                .map(|n| format!("total {n}s"))
                .unwrap_or_default();
            let bound = format!("{each_min}{each_max}{total}").trim().to_owned();
            if !bound.is_empty() {
                line.push_str(&format!(" ({bound})"));
            }
        }
    }
    line
}

#[cfg(test)]
mod tests {
    use super::*;

    fn response() -> json::JsonValue {
        json::parse(
            r#"{
                "models": [{
                    "id": "wan-3",
                    "name": "Wan 3",
                    "vendor": "Wan",
                    "summary": "Fast cinematic video",
                    "durations": {"type": "list", "values": [5, 10]},
                    "resolutions": [
                        {"id": "480p", "credits_per_second": 400},
                        {"id": "720p", "credits_per_second": 800, "credits_per_second_no_audio": 650}
                    ],
                    "audio": "optional",
                    "accepts": {
                        "text": true,
                        "start_image": true,
                        "end_image": true,
                        "reference_images": 2,
                        "reference_videos": 1
                    },
                    "reference_videos": {"each_min_seconds": 2, "each_max_seconds": 8, "total_seconds": 8}
                }],
                "paid_with": "premium",
                "premium_balance_credits": 1250
            }"#,
        )
        .expect("test fixture is valid json")
    }

    #[test]
    fn live_schema_contains_only_advertised_models_and_drops_on_account_switch() {
        let catalog = parse_catalog(response()).unwrap();
        let args = crate::Args::default();
        let mut tools = Value::new_array();
        crate::freepi::tools::set_active(&mut tools, &args, true);
        crate::freepi::tools::configure_turn(&mut tools, &args, Some(&catalog), false);
        let create = tools
            .members()
            .find(|t| t["function"]["name"] == "create_video")
            .unwrap();
        assert_eq!(
            create["function"]["parameters"]["properties"]["model"]["enum"],
            json::array!["wan-3"]
        );
        assert!(crate::freepi::tools::hosted(create));
        crate::freepi::tools::configure_turn(&mut tools, &args, None, false);
        assert!(
            !tools
                .members()
                .any(|t| t["function"]["name"] == "create_video")
        );
        assert!(
            tools
                .members()
                .any(|t| t["function"]["name"] == "resume_video")
        );
        crate::freepi::tools::configure_turn(&mut tools, &args, Some(&catalog), false);
        crate::freepi::tools::set_active(&mut tools, &args, false);
        // Not `assert!(tools.is_empty())`. Switching off the hosted account deliberately keeps
        // Freepi web search when the developer has a web account, and that check reads the real
        // signed-in token, so the array emptied only on a machine with no account - CI - and kept
        // two entries for everyone signed in. Same cause as the sibling test in `freepi::tools`.
        // What this test is about is the video tools going away, so assert that.
        let left: Vec<String> = tools
            .members()
            .map(|t| t["function"]["name"].to_string())
            .collect();
        for gone in ["create_video", "resume_video"] {
            assert!(!left.contains(&gone.to_string()), "{gone} survived the switch: {left:?}");
        }
        for name in &left {
            assert!(
                matches!(name.as_str(), "web_search" | "docs_lookup"),
                "switching off left {name} behind: {left:?}"
            );
        }
    }

    #[test]
    fn parses_rates_capabilities_and_text_handling_from_real_response_shape() {
        let catalog = parse_catalog(response()).expect("valid catalog should parse");
        assert_eq!(catalog.models.len(), 1);
        let model = &catalog.models[0];
        assert_eq!(model.id, "wan-3");
        assert_eq!(model.resolutions[1].credits_per_second, 800);
        assert_eq!(model.resolutions[1].credits_per_second_no_audio, Some(650));
        assert!(model.accepts.text);
        assert!(model.accepts.start_image && model.accepts.end_image);
        assert_eq!(model.accepts.reference_images, 2);
        assert_eq!(model.accepts.reference_videos, 1);
        assert_eq!(catalog.paid_with, Some(VideoWallet::Premium));
        assert_eq!(catalog.premium_balance_credits, Some(1250));
        assert!(catalog.prompt_summary().contains("up to 1 reference video"));
        assert!(catalog.prompt_summary().contains("480p@400c/s"));
        assert!(catalog.prompt_summary().contains("text input"));
    }

    #[test]
    fn empty_catalog_is_valid_but_not_usable() {
        let parsed = parse_catalog(json::object! { models: [] }).expect("empty catalog parses");
        assert!(parsed.models.is_empty());
        assert!(!parsed.has_usable_models());
    }

    #[test]
    fn missing_text_capability_keeps_older_catalogs_usable() {
        let mut value = response();
        value["models"][0]["accepts"].remove("text");
        let parsed = parse_catalog(value).expect("older catalog parses");
        assert!(parsed.models[0].accepts.text);
    }

    #[test]
    fn malformed_entries_and_invalid_rates_are_rejected() {
        assert!(parse_catalog(json::object! { models: [ { id: "missing-fields" } ] }).is_err());
        let mut bad_rate = response();
        bad_rate["models"][0]["resolutions"][0]["credits_per_second"] = (-1).into();
        assert!(parse_catalog(bad_rate).is_err());
    }

    #[test]
    fn models_without_any_supported_input_or_resolution_are_not_usable() {
        let mut value = response();
        value["models"][0]["accepts"]["text"] = false.into();
        value["models"][0]["accepts"]["start_image"] = false.into();
        value["models"][0]["accepts"]["reference_images"] = 0.into();
        value["models"][0]["accepts"]["reference_videos"] = 0.into();
        value["models"][0]["resolutions"] = json::array![];
        let parsed = parse_catalog(value).expect("schema remains valid");
        assert!(!parsed.has_usable_models());
    }
}
