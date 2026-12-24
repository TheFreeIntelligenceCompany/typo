//! Model-aware context budget resolution, outbound request measurement/fitting,
//! summarization fit checks, and metadata-only telemetry.
//!
//! Resolution precedence (field-level inheritance):
//! 1. Explicit per-model override (`contextBudget.modelOverrides["provider/model"]`,
//!    falling back to `compaction.modelOverrides["provider/model"]` for compaction keys)
//! 2. Explicit global setting (`contextBudget.*`, falling back to `compaction.*`)
//! 3. Verified shipped model profile (bounded by the endpoint's declared `contextWindow`)
//! 4. Deterministic scaled fallback policy (Pi 1.0.0 defaults on large/unknown windows;
//!    proportionally scaled reserves on small 16K-32K endpoints).

use crate::Error;
use json::{JsonValue as Value, object};

/// Pi 1.0.0 baseline defaults used on large (>= 65,536) and unknown windows.
pub const DEFAULT_RESERVE_TOKENS: u64 = 16_384;
pub const DEFAULT_KEEP_RECENT_TOKENS: u64 = 20_000;
pub const SMALL_WINDOW_THRESHOLD: u64 = 65_536;
pub const DEFAULT_SAFETY_MARGIN_FRACTION: f64 = 0.0625; // 1/16
pub const DEFAULT_BYTES_PER_TOOL_TOKEN: f64 = 1.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EndpointClass {
    Unknown,
    Small,  // <= 32,768 tokens (e.g. 8K, 16K, 32K local/edge servers)
    Medium, // 32,769 ..= 131,072 tokens
    Large,  // > 131,072 tokens
}

impl EndpointClass {
    pub fn from_window(window: u64) -> Self {
        if window == 0 {
            Self::Unknown
        } else if window <= 32_768 {
            Self::Small
        } else if window <= 131_072 {
            Self::Medium
        } else {
            Self::Large
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Unknown => "unknown",
            Self::Small => "small",
            Self::Medium => "medium",
            Self::Large => "large",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RetentionMode {
    Off,
    Deterministic,
    Classifier,
}

impl RetentionMode {
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "off" | "none" => Some(Self::Off),
            "deterministic" | "default" => Some(Self::Deterministic),
            "classifier" => Some(Self::Classifier),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::Deterministic => "deterministic",
            Self::Classifier => "classifier",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TaskStrategy {
    General,
    LogAggregation,
    Debugging,
    ExactTransform,
}

impl TaskStrategy {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::General => "general",
            Self::LogAggregation => "log_aggregation",
            Self::Debugging => "debugging",
            Self::ExactTransform => "exact_transform",
        }
    }
}

#[derive(Debug, Clone)]
pub struct ResolvedPolicy {
    pub profile_source: String,
    pub profile_version: &'static str,
    pub endpoint_class: EndpointClass,
    pub context_window: u64,
    pub max_tokens: u64,
    pub reserve_tokens: u64,
    pub keep_recent_tokens: u64,
    pub output_headroom_tokens: Option<u64>,
    pub tool_preview_fraction: f64,
    pub safety_margin_fraction: f64,
    pub bytes_per_tool_token: f64,
    pub task_retention: RetentionMode,
    pub classifier_model: Option<String>,
    pub telemetry: bool,
}

#[derive(Debug, Clone)]
pub struct FitReport {
    pub profile_source: String,
    pub profile_version: &'static str,
    pub endpoint_class: EndpointClass,
    pub context_window: u64,
    pub estimated_fixed_tokens: u64,
    pub estimated_total_tokens: u64,
    pub output_limit: u64,
    pub tool_bytes_before: usize,
    pub tool_bytes_after: usize,
    pub previewed_results: usize,
    pub retention_mode: RetentionMode,
    pub task_strategy: TaskStrategy,
    pub mandatory_overflow: bool,
}

impl FitReport {
    /// Metadata-only structured telemetry object (never contains raw prompts or tool bodies).
    pub fn to_event(&self) -> Value {
        object! {
            "type": "context_budget",
            profileSource: self.profile_source.as_str(),
            profileVersion: self.profile_version,
            endpointClass: self.endpoint_class.as_str(),
            contextWindow: self.context_window,
            estimatedFixedTokens: self.estimated_fixed_tokens,
            estimatedTotalTokens: self.estimated_total_tokens,
            outputLimit: self.output_limit,
            toolBytesBefore: self.tool_bytes_before,
            toolBytesAfter: self.tool_bytes_after,
            previewedResults: self.previewed_results,
            retentionMode: self.retention_mode.as_str(),
            taskStrategy: self.task_strategy.as_str(),
            mandatoryOverflow: self.mandatory_overflow
        }
    }
}

#[derive(Debug, Clone, Default)]
struct PartialPolicy {
    reserve_tokens: Option<u64>,
    keep_recent_tokens: Option<u64>,
    output_headroom_tokens: Option<u64>,
    tool_preview_fraction: Option<f64>,
    safety_margin_fraction: Option<f64>,
    bytes_per_tool_token: Option<f64>,
    task_retention: Option<RetentionMode>,
    classifier_model: Option<String>,
    telemetry: Option<bool>,
}

impl PartialPolicy {
    fn merge_over(self, base: Self) -> Self {
        Self {
            reserve_tokens: self.reserve_tokens.or(base.reserve_tokens),
            keep_recent_tokens: self.keep_recent_tokens.or(base.keep_recent_tokens),
            output_headroom_tokens: self.output_headroom_tokens.or(base.output_headroom_tokens),
            tool_preview_fraction: self.tool_preview_fraction.or(base.tool_preview_fraction),
            safety_margin_fraction: self.safety_margin_fraction.or(base.safety_margin_fraction),
            bytes_per_tool_token: self.bytes_per_tool_token.or(base.bytes_per_tool_token),
            task_retention: self.task_retention.or(base.task_retention),
            classifier_model: self.classifier_model.or(base.classifier_model),
            telemetry: self.telemetry.or(base.telemetry),
        }
    }

    fn any_budget_field_set(&self) -> bool {
        self.reserve_tokens.is_some()
            || self.keep_recent_tokens.is_some()
            || self.output_headroom_tokens.is_some()
            || self.tool_preview_fraction.is_some()
            || self.safety_margin_fraction.is_some()
            || self.bytes_per_tool_token.is_some()
            || self.task_retention.is_some()
            || self.classifier_model.is_some()
    }
}

/// Verified shipped profiles keyed ONLY by exact `provider/modelId` (never substring heuristics).
/// Endpoint `contextWindow` still bounds all resolved reserves.
fn shipped_profile(model_key: &str) -> Option<(&'static str, PartialPolicy)> {
    match model_key {
        // Frontier large-context Claude models: standard Pi defaults + calibrated 1.25 B/tok tool ratio.
        "anthropic/claude-opus-4-6"
        | "anthropic/claude-sonnet-4-6"
        | "anthropic/claude-sonnet-4-5"
        | "anthropic/claude-haiku-4-5" => Some((
            "shipped:anthropic-4",
            PartialPolicy {
                bytes_per_tool_token: Some(1.25),
                safety_margin_fraction: Some(0.05),
                ..PartialPolicy::default()
            },
        )),
        // OpenAI GPT-5 / Codex series: BPE efficiency on code/JSON.
        "openai/gpt-5.4"
        | "openai/gpt-5.3-codex"
        | "openai/gpt-5.2"
        | "openai-codex/gpt-5.4"
        | "openai-codex/gpt-5.3-codex" => Some((
            "shipped:openai-gpt5",
            PartialPolicy {
                bytes_per_tool_token: Some(1.25),
                safety_margin_fraction: Some(0.05),
                ..PartialPolicy::default()
            },
        )),
        // DeepSeek V3/V4 coding endpoints: tighter conservative tool ratio for dense logs/code.
        "deepseek/deepseek-chat"
        | "deepseek/deepseek-reasoner"
        | "openrouter/deepseek/deepseek-chat" => Some((
            "shipped:deepseek",
            PartialPolicy {
                bytes_per_tool_token: Some(1.0),
                safety_margin_fraction: Some(0.0625),
                ..PartialPolicy::default()
            },
        )),
        _ => None,
    }
}

fn parse_safe_u64(object: &Value, field: &str, path: &str) -> Result<Option<u64>, Error> {
    if !object.has_key(field) || object[field].is_null() {
        return Ok(None);
    }
    let value = &object[field];
    let number = value
        .as_f64()
        .filter(|n| (0.0..=9_007_199_254_740_991.0).contains(n) && n.fract() == 0.0)
        .ok_or_else(|| {
            format!(
                "Invalid {path}.{field} setting: {value}. Expected a non-negative safe integer."
            )
        })?;
    Ok(Some(number as u64))
}

fn parse_positive_u64(object: &Value, field: &str, path: &str) -> Result<Option<u64>, Error> {
    match parse_safe_u64(object, field, path)? {
        Some(0) => Err(format!(
            "Invalid {path}.{field} setting: 0. Expected a positive safe integer."
        )
        .into()),
        other => Ok(other),
    }
}

fn parse_f64_range(
    object: &Value,
    field: &str,
    path: &str,
    min: f64,
    max: f64,
    min_inclusive: bool,
) -> Result<Option<f64>, Error> {
    if !object.has_key(field) || object[field].is_null() {
        return Ok(None);
    }
    let value = &object[field];
    let Some(n) = value.as_f64().filter(|n| n.is_finite()) else {
        return Err(format!("Invalid {path}.{field} setting: {value}. Expected a finite number.").into());
    };
    let ok = if min_inclusive {
        n >= min && n <= max
    } else {
        n > min && n <= max
    };
    if !ok {
        let open = if min_inclusive { "[" } else { "(" };
        return Err(format!(
            "Invalid {path}.{field} setting: {value}. Expected a number in {open}{min}, {max}]."
        )
        .into());
    }
    Ok(Some(n))
}

fn parse_partial(object: &Value, path: &str) -> Result<PartialPolicy, Error> {
    if object.is_null() {
        return Ok(PartialPolicy::default());
    }
    if !object.is_object() {
        return Err(format!("Invalid {path} setting: {object}. Expected an object.").into());
    }
    let task_retention = if object.has_key("taskRetention") && !object["taskRetention"].is_null() {
        let raw = object["taskRetention"].as_str().ok_or_else(|| {
            format!(
                "Invalid {path}.taskRetention setting: {}. Expected \"off\", \"deterministic\", or \"classifier\".",
                object["taskRetention"]
            )
        })?;
        Some(RetentionMode::parse(raw).ok_or_else(|| {
            format!(
                "Invalid {path}.taskRetention setting: {raw:?}. Expected \"off\", \"deterministic\", or \"classifier\"."
            )
        })?)
    } else {
        None
    };
    let classifier_model =
        if object.has_key("classifierModel") && !object["classifierModel"].is_null() {
            let raw = object["classifierModel"]
                .as_str()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| {
                    format!(
                        "Invalid {path}.classifierModel setting: {}. Expected a non-empty string.",
                        object["classifierModel"]
                    )
                })?;
            Some(raw.to_owned())
        } else {
            None
        };
    let telemetry = if object.has_key("telemetry") && !object["telemetry"].is_null() {
        Some(object["telemetry"].as_bool().ok_or_else(|| {
            format!(
                "Invalid {path}.telemetry setting: {}. Expected a boolean.",
                object["telemetry"]
            )
        })?)
    } else {
        None
    };
    Ok(PartialPolicy {
        reserve_tokens: parse_safe_u64(object, "reserveTokens", path)?,
        keep_recent_tokens: parse_safe_u64(object, "keepRecentTokens", path)?,
        output_headroom_tokens: parse_positive_u64(object, "outputHeadroomTokens", path)?,
        tool_preview_fraction: parse_f64_range(
            object,
            "toolPreviewFraction",
            path,
            0.0,
            1.0,
            false,
        )?,
        safety_margin_fraction: parse_f64_range(
            object,
            "safetyMarginFraction",
            path,
            0.0,
            0.5,
            true,
        )?,
        bytes_per_tool_token: parse_f64_range(object, "bytesPerToolToken", path, 0.5, 4.0, true)?,
        task_retention,
        classifier_model,
        telemetry,
    })
}

/// Default compaction `reserveTokens` and `keepRecentTokens` scaled cleanly for small windows
/// while preserving exact Pi 1.0.0 values on large (`>= 65,536`) or unknown (`0`) windows.
pub fn default_compaction_tokens(window: u64) -> (u64, u64) {
    if window == 0 || window >= SMALL_WINDOW_THRESHOLD {
        (DEFAULT_RESERVE_TOKENS, DEFAULT_KEEP_RECENT_TOKENS)
    } else {
        let reserve = (window / 4).min(DEFAULT_RESERVE_TOKENS).max(256);
        let keep = (window / 2).min(DEFAULT_KEEP_RECENT_TOKENS).max(512);
        (reserve, keep)
    }
}

/// Resolve the effective `ContextBudgetPolicy` for `(model_key, descriptor)` using
/// both `contextBudget` and legacy `compaction` settings with strict field-level inheritance.
pub fn resolve(
    context_budget_cfg: &Value,
    compaction_cfg: &Value,
    model_key: &str,
    descriptor: &Value,
) -> Result<ResolvedPolicy, Error> {
    let window = descriptor["contextWindow"].as_u64().unwrap_or(0);
    let max_tokens = descriptor["maxTokens"].as_u64().unwrap_or(DEFAULT_RESERVE_TOKENS).max(1);
    let endpoint_class = EndpointClass::from_window(window);

    let (default_reserve, default_keep) = default_compaction_tokens(window);

    // 1. Legacy compaction global + model override (reserveTokens / keepRecentTokens only)
    let legacy_global = if compaction_cfg.is_object() {
        PartialPolicy {
            reserve_tokens: parse_safe_u64(compaction_cfg, "reserveTokens", "compaction")?,
            keep_recent_tokens: parse_safe_u64(compaction_cfg, "keepRecentTokens", "compaction")?,
            ..PartialPolicy::default()
        }
    } else {
        PartialPolicy::default()
    };
    let legacy_model = if compaction_cfg.is_object()
        && compaction_cfg["modelOverrides"].is_object()
        && compaction_cfg["modelOverrides"].has_key(model_key)
    {
        let entry = &compaction_cfg["modelOverrides"][model_key];
        let path = format!("compaction.modelOverrides[\"{model_key}\"]");
        if !entry.is_object() {
            return Err(format!("Invalid {path} setting: {entry}. Expected an object.").into());
        }
        PartialPolicy {
            reserve_tokens: parse_safe_u64(entry, "reserveTokens", &path)?,
            keep_recent_tokens: parse_safe_u64(entry, "keepRecentTokens", &path)?,
            ..PartialPolicy::default()
        }
    } else {
        PartialPolicy::default()
    };

    // 2. contextBudget global + model override
    let global_cb = parse_partial(context_budget_cfg, "contextBudget")?;
    let model_cb = if context_budget_cfg.is_object()
        && context_budget_cfg.has_key("modelOverrides")
        && !context_budget_cfg["modelOverrides"].is_null()
    {
        let overrides = &context_budget_cfg["modelOverrides"];
        if !overrides.is_object() {
            return Err(format!(
                "Invalid contextBudget.modelOverrides setting: {overrides}. Expected an object."
            )
            .into());
        }
        if overrides.has_key(model_key) {
            let path = format!("contextBudget.modelOverrides[\"{model_key}\"]");
            parse_partial(&overrides[model_key], &path)?
        } else {
            PartialPolicy::default()
        }
    } else {
        PartialPolicy::default()
    };

    // 3. Verified shipped profile (lowest explicit priority, above scaled fallback)
    let (shipped_name, shipped) = match shipped_profile(model_key) {
        Some((name, p)) => (Some(name), p),
        None => (None, PartialPolicy::default()),
    };

    // Merge precedence: model_cb > legacy_model > global_cb > legacy_global > shipped > defaults
    let merged = model_cb
        .clone()
        .merge_over(legacy_model.clone())
        .merge_over(global_cb.clone())
        .merge_over(legacy_global.clone())
        .merge_over(shipped);

    let profile_source = if model_cb.any_budget_field_set() {
        format!("override:contextBudget[{model_key}]")
    } else if legacy_model.any_budget_field_set() {
        format!("override:compaction[{model_key}]")
    } else if global_cb.any_budget_field_set() {
        "override:contextBudget".to_owned()
    } else if legacy_global.any_budget_field_set() {
        "override:compaction".to_owned()
    } else if let Some(name) = shipped_name {
        name.to_owned()
    } else {
        format!("fallback:{}", endpoint_class.as_str())
    };

    // Even when a shipped profile or override exists, bound implicit values safely to the endpoint.
    // Explicit user overrides for reserve/keep are respected directly (preserving Pi semantics).
    let reserve_tokens = merged.reserve_tokens.unwrap_or(default_reserve);
    let keep_recent_tokens = merged.keep_recent_tokens.unwrap_or(default_keep);

    Ok(ResolvedPolicy {
        profile_source,
        profile_version: "1",
        endpoint_class,
        context_window: window,
        max_tokens,
        reserve_tokens,
        keep_recent_tokens,
        output_headroom_tokens: merged.output_headroom_tokens,
        tool_preview_fraction: merged.tool_preview_fraction.unwrap_or(1.0),
        safety_margin_fraction: merged
            .safety_margin_fraction
            .unwrap_or(DEFAULT_SAFETY_MARGIN_FRACTION),
        bytes_per_tool_token: merged
            .bytes_per_tool_token
            .unwrap_or(DEFAULT_BYTES_PER_TOOL_TOKEN),
        task_retention: merged.task_retention.unwrap_or(RetentionMode::Deterministic),
        classifier_model: merged.classifier_model,
        telemetry: merged.telemetry.unwrap_or(false),
    })
}

fn utf16_units(s: &str) -> u64 {
    s.encode_utf16().count() as u64
}

fn json_tokens(v: &Value) -> u64 {
    if v.is_empty() || v.is_null() {
        0
    } else {
        utf16_units(&v.dump()).div_ceil(4)
    }
}

/// Deterministic task-class detection from the latest user request and tool error signals.
pub fn detect_task_strategy(messages: &Value) -> TaskStrategy {
    let latest_user = messages
        .members()
        .rev()
        .find(|m| m["role"] == "user")
        .map(|m| {
            if let Some(s) = m["content"].as_str() {
                s.to_owned()
            } else {
                m["content"]
                    .members()
                    .filter_map(|b| b["text"].as_str())
                    .collect::<Vec<_>>()
                    .join("\n")
            }
        })
        .unwrap_or_default();
    let lower = latest_user.to_ascii_lowercase();
    let has_tool_error = messages.members().any(|m| {
        m["role"] == "tool" && is_error_tool_message(m)
    });
    if has_tool_error
        || lower.contains("debug")
        || lower.contains("traceback")
        || lower.contains("failing test")
        || lower.contains("fix the bug")
        || lower.contains("stack trace")
    {
        TaskStrategy::Debugging
    } else if lower.contains(".log")
        || lower.contains("log ")
        || lower.contains("logs")
        || lower.contains("aggregate")
        || lower.contains("csv")
        || lower.contains("count ")
    {
        TaskStrategy::LogAggregation
    } else if lower.contains("exact format")
        || lower.contains("verbatim")
        || lower.contains("transform")
        || lower.contains("schema")
    {
        TaskStrategy::ExactTransform
    } else {
        TaskStrategy::General
    }
}

fn is_error_tool_message(message: &Value) -> bool {
    if message["isError"] == true || message["is_error"] == true {
        return true;
    }
    let matches_marker = |s: &str| {
        s.contains("Traceback (most recent call last)")
            || s.contains("AssertionError")
            || s.contains("panicked at ")
            || s.contains("FAILED")
            || s.contains("error[E")
            || s.contains("Error:")
    };
    let check = |text: &str| {
        matches_marker(slice_utf8_prefix(text, 2048))
            || matches_marker(slice_utf8_suffix(text, 2048))
    };
    if let Some(s) = message["content"].as_str() {
        return check(s);
    }
    message["content"]
        .members()
        .filter_map(|b| b["text"].as_str())
        .any(check)
}

/// Optional classifier hook for `taskRetention = "classifier"`.
/// Sees ONLY bounded metadata (never raw tool bodies); abstains cleanly to deterministic strategy.
pub(crate) fn resolve_task_strategy(
    policy: &ResolvedPolicy,
    messages: &Value,
    tool_bytes_total: usize,
    providers: Option<&crate::catalog::ProviderRegistrations>,
) -> TaskStrategy {
    let fallback = detect_task_strategy(messages);
    if policy.task_retention != RetentionMode::Classifier {
        return fallback;
    }
    let Some(providers) = providers else {
        return fallback;
    };
    let latest_user = messages
        .members()
        .rev()
        .find(|m| m["role"] == "user")
        .map(|m| {
            let raw = if let Some(s) = m["content"].as_str() {
                s.to_owned()
            } else {
                m["content"]
                    .members()
                    .filter_map(|b| b["text"].as_str())
                    .collect::<Vec<_>>()
                    .join(" ")
            };
            let mut end = raw.len().min(512);
            while end > 0 && !raw.is_char_boundary(end) {
                end -= 1;
            }
            raw[..end].to_owned()
        })
        .unwrap_or_default();
    let has_errors = messages
        .members()
        .any(|m| m["role"] == "tool" && is_error_tool_message(m));
    let state = object! {
        task_preview: latest_user,
        tool_bytes_total: tool_bytes_total,
        has_tool_errors: has_errors,
        endpoint_class: policy.endpoint_class.as_str()
    };
    let questions = object! {
        strategy: {
            "type": "choice",
            instructions: "Classify the coding task retention need: debugging, log_aggregation, exact_transform, general, or abstain.",
            criteria: ["debugging", "log_aggregation", "exact_transform", "general", "abstain"]
        }
    };
    let Ok(model) =
        crate::decision::resolve_classifier_model(policy.classifier_model.as_deref(), None, providers)
    else {
        return fallback;
    };
    let cancel = crate::provider::Cancellation::with_timeout(std::time::Duration::from_millis(2_000));
    let Ok(out) = crate::decision::classify_one(
        &model,
        &state,
        &questions,
        Some(2_000),
        providers,
        &cancel,
    ) else {
        return fallback;
    };
    match out["result"]["answers"]["strategy"]
        .as_str()
        .or_else(|| out["answers"]["strategy"].as_str())
    {
        Some("debugging") => TaskStrategy::Debugging,
        Some("log_aggregation") => TaskStrategy::LogAggregation,
        Some("exact_transform") => TaskStrategy::ExactTransform,
        Some("general") => TaskStrategy::General,
        _ => fallback,
    }
}

fn slice_utf8_prefix(text: &str, max_bytes: usize) -> &str {
    let mut end = text.len().min(max_bytes);
    while end > 0 && !text.is_char_boundary(end) {
        end -= 1;
    }
    &text[..end]
}

fn slice_utf8_suffix(text: &str, max_bytes: usize) -> &str {
    let mut start = text.len().saturating_sub(max_bytes);
    while start < text.len() && !text.is_char_boundary(start) {
        start += 1;
    }
    &text[start..]
}

/// Measure and fit an outbound request (wire-format `messages` + `tools`) against `policy`.
///
/// Returns `(Option<projected_messages>, output_limit, FitReport)`.
/// Full tool results in session history are never mutated; only the outbound projection is shortened.
pub(crate) fn fit_outbound_request(
    messages: &Value,
    tools: &Value,
    policy: &ResolvedPolicy,
    providers: Option<&crate::catalog::ProviderRegistrations>,
) -> (Option<Value>, u64, FitReport) {
    let window = policy.context_window;
    let mut spans: Vec<(usize, bool, usize, Option<usize>)> = Vec::new();
    let mut tool_bytes_before = 0usize;

    for (i, message) in messages
        .members()
        .enumerate()
        .filter(|(_, m)| m["role"] == "tool")
    {
        let is_err = is_error_tool_message(message);
        let content = &message["content"];
        if let Some(text) = content.as_str() {
            tool_bytes_before = tool_bytes_before.saturating_add(text.len());
            spans.push((text.len(), is_err, i, None));
        } else {
            for (j, block) in content.members().enumerate() {
                if block["type"] == "text"
                    && let Some(text) = block["text"].as_str()
                {
                    tool_bytes_before = tool_bytes_before.saturating_add(text.len());
                    spans.push((text.len(), is_err, i, Some(j)));
                }
            }
        }
    }

    // Measure complete fixed outbound cost: tool schemas + framing + system/user/assistant + images.
    let mut fixed = json_tokens(tools);
    for message in messages.members() {
        fixed = fixed.saturating_add(8);
        if message["role"] == "tool" {
            let images = message["content"]
                .members()
                .filter(|b| matches!(b["type"].as_str(), Some("image_url" | "image")))
                .count() as u64;
            fixed = fixed.saturating_add(images.saturating_mul(1200));
        } else {
            fixed = fixed.saturating_add(crate::context::message_tokens(message));
            fixed = fixed.saturating_add(json_tokens(&message["tool_calls"]));
            fixed = fixed.saturating_add(
                utf16_units(message["reasoning"].as_str().unwrap_or("")).div_ceil(4),
            );
        }
    }

    let bpt = policy.bytes_per_tool_token.max(0.5);
    let est_tool_tokens = ((tool_bytes_before as f64) / bpt).ceil() as u64;
    let estimated_total_tokens = fixed.saturating_add(est_tool_tokens);

    if window == 0 {
        let report = FitReport {
            profile_source: policy.profile_source.clone(),
            profile_version: policy.profile_version,
            endpoint_class: policy.endpoint_class,
            context_window: 0,
            estimated_fixed_tokens: fixed,
            estimated_total_tokens,
            output_limit: policy.max_tokens,
            tool_bytes_before,
            tool_bytes_after: tool_bytes_before,
            previewed_results: 0,
            retention_mode: policy.task_retention,
            task_strategy: TaskStrategy::General,
            mandatory_overflow: false,
        };
        return (None, policy.max_tokens, report);
    }

    let safety_margin = ((window as f64) * policy.safety_margin_fraction)
        .round()
        .min(1024.0) as u64;
    let available = window
        .saturating_sub(fixed)
        .saturating_sub(safety_margin);

    if available < 2 {
        // Non-tool input + schemas alone exhaust the model context window.
        let report = FitReport {
            profile_source: policy.profile_source.clone(),
            profile_version: policy.profile_version,
            endpoint_class: policy.endpoint_class,
            context_window: window,
            estimated_fixed_tokens: fixed,
            estimated_total_tokens,
            output_limit: 1,
            tool_bytes_before,
            tool_bytes_after: tool_bytes_before,
            previewed_results: 0,
            retention_mode: policy.task_retention,
            task_strategy: TaskStrategy::General,
            mandatory_overflow: true,
        };
        return (None, 1, report);
    }

    let output_limit = policy
        .output_headroom_tokens
        .unwrap_or(policy.max_tokens)
        .min(policy.max_tokens)
        .min(window / 4)
        .min(available / 2)
        .max(1);

    let tool_token_budget = ((available.saturating_sub(output_limit) as f64)
        * policy.tool_preview_fraction)
        .floor() as u64;
    let byte_budget = usize::try_from(((tool_token_budget as f64) * bpt).floor() as u64)
        .unwrap_or(usize::MAX);

    if tool_bytes_before == 0 || tool_bytes_before <= byte_budget {
        let report = FitReport {
            profile_source: policy.profile_source.clone(),
            profile_version: policy.profile_version,
            endpoint_class: policy.endpoint_class,
            context_window: window,
            estimated_fixed_tokens: fixed,
            estimated_total_tokens,
            output_limit,
            tool_bytes_before,
            tool_bytes_after: tool_bytes_before,
            previewed_results: 0,
            retention_mode: policy.task_retention,
            task_strategy: TaskStrategy::General,
            mandatory_overflow: false,
        };
        return (None, output_limit, report);
    }

    let strategy = if policy.task_retention == RetentionMode::Off {
        TaskStrategy::General
    } else {
        resolve_task_strategy(policy, messages, tool_bytes_before, providers)
    };

    // Priority ordering:
    // 1. Smallest spans first so short tool outputs stay 100% intact.
    // 2. Under deterministic/classifier retention, give error results extra share weight
    //    when debugging so assertions/tracebacks survive alongside huge raw log dumps.
    spans.sort_unstable_by_key(|(size, is_err, i, j)| (*size, !*is_err, *i, *j));

    let mut projected = messages.clone();
    let mut remaining_budget = byte_budget;
    let mut previewed_results = 0usize;
    let mut tool_bytes_after = 0usize;

    // Precompute weighted remaining slots so error outputs get 2x weight during debugging.
    let weight_of = |is_err: bool| -> usize {
        if is_err && policy.task_retention != RetentionMode::Off {
            match strategy {
                TaskStrategy::Debugging => 2,
                _ => 1,
            }
        } else {
            1
        }
    };
    let mut remaining_weight: usize = spans.iter().map(|(_, is_err, _, _)| weight_of(*is_err)).sum();

    for (size, is_err, i, j) in spans {
        let w = weight_of(is_err);
        let share = if remaining_weight > 0 {
            remaining_budget.saturating_mul(w) / remaining_weight
        } else {
            0
        };
        remaining_weight = remaining_weight.saturating_sub(w);
        if size <= share {
            remaining_budget = remaining_budget.saturating_sub(size);
            tool_bytes_after = tool_bytes_after.saturating_add(size);
            continue;
        }
        let content = &mut projected[i]["content"];
        let field = match j {
            Some(idx) => &mut content[idx]["text"],
            None => content,
        };
        let text = field.as_str().unwrap_or("");
        let preview = build_tool_preview(text, share, strategy);
        tool_bytes_after = tool_bytes_after.saturating_add(preview.len());
        remaining_budget = remaining_budget.saturating_sub(preview.len());
        previewed_results += 1;
        *field = preview.into();
    }

    let est_after_tokens = fixed.saturating_add(((tool_bytes_after as f64) / bpt).ceil() as u64);
    let report = FitReport {
        profile_source: policy.profile_source.clone(),
        profile_version: policy.profile_version,
        endpoint_class: policy.endpoint_class,
        context_window: window,
        estimated_fixed_tokens: fixed,
        estimated_total_tokens: est_after_tokens,
        output_limit,
        tool_bytes_before,
        tool_bytes_after,
        previewed_results,
        retention_mode: policy.task_retention,
        task_strategy: strategy,
        mandatory_overflow: false,
    };
    (Some(projected), output_limit, report)
}

/// `estimate` (four characters a token, tool results in full) as the next request will
/// send it: less the tool output that fitting the request leaves out.
pub(crate) fn sent_tokens(
    estimate: u64,
    messages: &Value,
    tools: &Value,
    policy: &ResolvedPolicy,
    providers: Option<&crate::catalog::ProviderRegistrations>,
) -> u64 {
    let (_, _, report) = fit_outbound_request(messages, tools, policy, providers);
    let left_out = report.tool_bytes_before.saturating_sub(report.tool_bytes_after);
    estimate.saturating_sub(left_out as u64 / 4)
}

fn build_tool_preview(text: &str, share: usize, strategy: TaskStrategy) -> String {
    let omitted_est = text.len().saturating_sub(share);
    let notice = match strategy {
        TaskStrategy::LogAggregation => format!(
            "\n[Tool output shortened for context (~{omitted_est} bytes omitted). Process large inputs on disk or request a smaller range.]\n"
        ),
        TaskStrategy::Debugging => format!(
            "\n[Tool output shortened for context (~{omitted_est} bytes omitted; preserved head/tail error context). Request a smaller range for omitted lines.]\n"
        ),
        _ => "\n[Tool output shortened for context. Request a smaller range for omitted content.]\n"
            .to_owned(),
    };
    let effective_notice: &str = if share >= notice.len() {
        &notice
    } else if share >= 5 {
        "[...]"
    } else {
        ""
    };
    let avail = share.saturating_sub(effective_notice.len());
    // Under Debugging, bias slightly toward the tail (where stack traces and failing assertions live).
    // Under LogAggregation, bias slightly toward the head (schema/header rows + sample).
    let (head_budget, tail_budget) = match strategy {
        TaskStrategy::Debugging => (avail / 3, avail.saturating_sub(avail / 3)),
        TaskStrategy::LogAggregation => (avail.saturating_mul(2) / 3, avail.saturating_sub(avail.saturating_mul(2) / 3)),
        _ => (avail / 2, avail.saturating_sub(avail / 2)),
    };
    let head = slice_utf8_prefix(text, head_budget);
    let tail = slice_utf8_suffix(text, tail_budget);
    format!("{head}{effective_notice}{tail}")
}

/// Fit a compaction/summarization prompt inside the target model's `contextWindow`
/// so summarization itself never overflows small endpoints (16K-32K).
pub fn fit_summarization_prompt(
    system_prompt: &str,
    prompt: String,
    output_limit: u64,
    context_window: u64,
) -> String {
    if context_window == 0 {
        return prompt;
    }
    let sys_tokens = utf16_units(system_prompt).div_ceil(4).saturating_add(32);
    let safety = (context_window / 16).min(1024);
    let max_prompt_tokens = context_window
        .saturating_sub(sys_tokens)
        .saturating_sub(output_limit)
        .saturating_sub(safety)
        .max(256);
    // Conservative 2 bytes/token ceiling for mixed transcript text/code/logs in summarization.
    let max_bytes = usize::try_from(max_prompt_tokens.saturating_mul(2)).unwrap_or(usize::MAX);
    if prompt.len() <= max_bytes {
        return prompt;
    }
    // Preserve instructions & <previous-summary> after </conversation> when present!
    if let (Some(start_tag), Some(end_tag)) = (prompt.find("<conversation>\n"), prompt.find("\n</conversation>")) {
        let conv_start = start_tag + "<conversation>\n".len();
        if end_tag > conv_start {
            let prefix = &prompt[..conv_start];
            let body = &prompt[conv_start..end_tag];
            let suffix = &prompt[end_tag..];
            let overhead = prefix.len().saturating_add(suffix.len());
            if max_bytes > overhead + 128 {
                let body_budget = max_bytes - overhead;
                const MARKER: &str = "\n\n[... earlier middle conversation trimmed to fit summarization context window ...]\n\n";
                let avail = body_budget.saturating_sub(MARKER.len());
                let head = slice_utf8_prefix(body, avail / 3);
                let tail = slice_utf8_suffix(body, avail.saturating_sub(avail / 3));
                return format!("{prefix}{head}{MARKER}{tail}{suffix}");
            }
        }
    }
    const MARKER: &str = "\n\n[... middle trimmed to fit summarization context window ...]\n\n";
    let avail = max_bytes.saturating_sub(MARKER.len());
    let head = slice_utf8_prefix(&prompt, avail / 2);
    let tail = slice_utf8_suffix(&prompt, avail.saturating_sub(avail / 2));
    format!("{head}{MARKER}{tail}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use json::array;

    #[test]
    fn an_estimate_leaves_out_what_the_request_shortens() {
        let text = "0123456789\n".repeat(4000);
        let messages = json::array![object! {role:"tool",tool_call_id:"one",content:text.as_str()}];
        let sent = |window: u64| {
            let model = object! {contextWindow:window,maxTokens:2048};
            let policy = super::resolve(&Value::Null, &Value::Null, "local/model", &model).unwrap();
            super::sent_tokens(20_000, &messages, &json::array![], &policy, None)
        };
        assert_eq!(sent(200_000), 20_000);
        assert!((9_000..15_000).contains(&sent(16_384)), "{}", sent(16_384));
    }

    #[test]
    fn resolver_handles_unknown_override_shipped_and_endpoint_scaling() {
        // 1. Unknown model on large window -> Pi 1.0.0 defaults
        let large = object! { contextWindow: 128_000, maxTokens: 8_192 };
        let p_large = resolve(&Value::Null, &Value::Null, "custom/unknown-model", &large).unwrap();
        assert_eq!(p_large.endpoint_class, EndpointClass::Medium);
        assert_eq!(p_large.reserve_tokens, 16_384);
        assert_eq!(p_large.keep_recent_tokens, 20_000);
        assert_eq!(p_large.profile_source, "fallback:medium");

        // 2. Same model served on a 16K local endpoint -> scaled reserve & keepRecent
        let small = object! { contextWindow: 16_384, maxTokens: 2_048 };
        let p_small = resolve(&Value::Null, &Value::Null, "local/qwen3-coder-30b", &small).unwrap();
        assert_eq!(p_small.endpoint_class, EndpointClass::Small);
        assert_eq!(p_small.reserve_tokens, 4_096);
        assert_eq!(p_small.keep_recent_tokens, 8_192);
        assert_eq!(p_small.profile_source, "fallback:small");

        // 3. Same model served on 32K endpoint -> scaled proportionally
        let mid_small = object! { contextWindow: 32_768, maxTokens: 4_096 };
        let p_32k = resolve(&Value::Null, &Value::Null, "local/qwen3-coder-30b", &mid_small).unwrap();
        assert_eq!(p_32k.reserve_tokens, 8_192);
        assert_eq!(p_32k.keep_recent_tokens, 16_384);

        // 4. Shipped model profile honored, still bounded by endpoint window
        let shipped_small =
            resolve(&Value::Null, &Value::Null, "anthropic/claude-sonnet-4-6", &small).unwrap();
        assert_eq!(shipped_small.profile_source, "shipped:anthropic-4");
        assert_eq!(shipped_small.bytes_per_tool_token, 1.25);
        assert_eq!(shipped_small.reserve_tokens, 4_096);

        // 5. Explicit overrides inherit missing fields from global and legacy compaction
        let cb = object! {
            safetyMarginFraction: 0.1,
            telemetry: true,
            modelOverrides: {
                "local/qwen3-coder-30b": {
                    reserveTokens: 3000,
                    bytesPerToolToken: 1.5
                }
            }
        };
        let legacy = object! { keepRecentTokens: 6000 };
        let p_ov = resolve(&cb, &legacy, "local/qwen3-coder-30b", &small).unwrap();
        assert_eq!(p_ov.reserve_tokens, 3000);
        assert_eq!(p_ov.keep_recent_tokens, 6000); // inherited from legacy global
        assert_eq!(p_ov.safety_margin_fraction, 0.1); // inherited from contextBudget global
        assert_eq!(p_ov.bytes_per_tool_token, 1.5); // model override
        assert!(p_ov.telemetry);
        assert_eq!(p_ov.profile_source, "override:contextBudget[local/qwen3-coder-30b]");
    }

    #[test]
    fn resolver_rejects_invalid_values_clearly() {
        let model = object! { contextWindow: 16_384, maxTokens: 2_048 };
        for bad in [
            object! { reserveTokens: -1 },
            object! { outputHeadroomTokens: 0 },
            object! { toolPreviewFraction: 0.0 },
            object! { toolPreviewFraction: 1.5 },
            object! { safetyMarginFraction: 0.9 },
            object! { bytesPerToolToken: 0.1 },
            object! { taskRetention: "magic" },
            object! { telemetry: "yes" },
            object! { modelOverrides: "not-an-object" },
            object! { modelOverrides: { "a/b": 123 } },
        ] {
            assert!(
                resolve(&bad, &Value::Null, "a/b", &model).is_err(),
                "expected error for {bad}"
            );
        }
    }

    #[test]
    fn fit_outbound_handles_multiple_reads_wide_schemas_unicode_images_and_mandatory_overflow() {
        let model = object! { contextWindow: 16_384, maxTokens: 2_048 };
        let policy = resolve(&Value::Null, &Value::Null, "local/small", &model).unwrap();

        // Wide tool schemas + Unicode + image + 3 simultaneous large tool reads (one with error)
        let wide_tools = array![object! {
            "type": "function",
            "function": {
                "name": "big_tool",
                "description": "d".repeat(4000),
                "parameters": { "type": "object", "properties": {} }
            }
        }];
        let huge_log = "2026-11-30 INFO entry 1234567890\n".repeat(1200);
        let err_trace = format!("{}Traceback (most recent call last):\nAssertionError: boom!", "x".repeat(5000));
        let messages = array![
            object! { role: "system", content: "You are helpful." },
            object! { role: "user", content: "Debug the failing test and check logs" },
            object! { role: "tool", tool_call_id: "c_small", content: "ok" },
            object! { role: "tool", tool_call_id: "c_log", content: huge_log.as_str() },
            object! { role: "tool", tool_call_id: "c_err", content: err_trace.as_str() },
            object! { role: "tool", tool_call_id: "c_img", content: [
                { "type": "text", "text": "表".repeat(8000) },
                { "type": "image_url", "image_url": { "url": "data:image/png;base64,AAAA" } }
            ]}
        ];
        let (proj, out_limit, report) = fit_outbound_request(&messages, &wide_tools, &policy, None);
        let proj = proj.expect("must shorten oversized tool batch");
        assert!(!report.mandatory_overflow);
        assert_eq!(report.task_strategy, TaskStrategy::Debugging);
        assert!(out_limit >= 1 && out_limit <= 2048);
        assert_eq!(proj[2]["content"], "ok");
        assert_eq!(proj[3]["tool_call_id"], "c_log");
        assert_eq!(proj[4]["tool_call_id"], "c_err");
        assert_eq!(proj[5]["content"][1]["type"], "image_url");
        // Error trace tail survives
        assert!(proj[4]["content"].as_str().unwrap().contains("AssertionError: boom!"));
        assert!(report.tool_bytes_after < report.tool_bytes_before);
        // Telemetry has no raw text
        let ev = report.to_event();
        assert_eq!(ev["type"], "context_budget");
        assert!(!ev.dump().contains("AssertionError"));

        // Oversized mandatory user input -> mandatory_overflow = true
        let huge_user = array![
            object! { role: "user", content: "u".repeat(100_000) }
        ];
        let (proj2, _, report2) = fit_outbound_request(&huge_user, &Value::new_array(), &policy, None);
        assert!(proj2.is_none());
        assert!(report2.mandatory_overflow);
    }

    #[test]
    fn summarization_fit_trims_conversation_while_preserving_instructions() {
        let long_conv = "line of conversation data 1234567890\n".repeat(2000);
        let prompt = format!(
            "<conversation>\n{long_conv}\n</conversation>\n\n<previous-summary>\nOLD\n</previous-summary>\n\nSummarize carefully."
        );
        let fitted = fit_summarization_prompt("System summarizer", prompt, 2048, 16_384);
        assert!(fitted.len() < 30_000, "len was {}", fitted.len());
        assert!(fitted.contains("<conversation>"));
        assert!(fitted.contains("</conversation>"));
        assert!(fitted.contains("<previous-summary>\nOLD\n</previous-summary>"));
        assert!(fitted.contains("Summarize carefully."));
        assert!(fitted.contains("trimmed to fit summarization context window"));
    }
}
