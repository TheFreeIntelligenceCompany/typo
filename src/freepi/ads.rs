//! FreePi ads integration: `/ads/next`, `/ads/impression`, OSC 8 rendering,
//! and client-side secret-redacted `x-ad-context` generation.

use crate::{
    Error,
    freepi::{
        self,
        http::{HttpRequest, send},
    },
};
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use json::{JsonValue, object};
use regex::Regex;
use std::sync::OnceLock;

/// Opt-out header value telling the FreePi API to retain no conversation copy for ads.
pub const AD_CONTEXT_OPT_OUT: &str = "none";
/// Gravity placement ID for Typo's above-editor banner card (layout v2, right-aligned CTA).
pub const AD_PLACEMENT_ID: &str = "freepi-cli-typo";
/// Maximum character length of each field inside `x-ad-context` after redaction.
const MAX_AD_CONTEXT_CHARS: usize = 1000;

/// Ad creative returned by `GET /ads/next?slot=banner|inline`.
#[derive(Debug, Clone, Default)]
pub struct AdCreative {
    pub ad_id: String,
    pub click_token: Option<String>,
    pub ad_token: Option<String>,
    pub title: String,
    pub body: String,
    pub url: Option<String>,
    pub cta: Option<String>,
    pub sponsor: Option<String>,
    /// `gravity` ads carry an impression pixel the client must fire.
    pub source: Option<String>,
    pub imp_url: Option<String>,
}

/// Gravity's impression pixel, on its own hosts only.
fn gravity_imp_url(ad: &AdCreative) -> Option<&str> {
    gravity_url(ad, ad.imp_url.as_deref())
}

/// `raw` when `ad` is Gravity's and `raw` is on one of its hosts.
fn gravity_url<'a>(ad: &AdCreative, raw: Option<&'a str>) -> Option<&'a str> {
    let raw = raw.filter(|_| ad.source.as_deref() == Some("gravity"))?;
    let url = url::Url::parse(raw).ok()?;
    let host = url.host_str()?;
    (url.scheme() == "https"
        && ["trygravity.ai", "trygravity.com"].iter().any(|domain| {
            host == *domain || host.strip_suffix(domain).is_some_and(|sub| sub.ends_with('.'))
        }))
    .then_some(raw)
}

fn local_timezone() -> Option<String> {
    std::env::var("TZ").ok().filter(|tz| !tz.is_empty()).or_else(|| {
        let link = std::fs::read_link("/etc/localtime").ok()?;
        link.to_str()?.split_once("zoneinfo/").map(|(_, zone)| zone.to_owned())
    })
}

/// This computer in the names Node uses, as the FreePi CLI reports it: `process.platform`, `os.arch()`.
fn node_platform() -> (&'static str, &'static str) {
    let platform = match std::env::consts::OS {
        "macos" => "darwin",
        "windows" => "win32",
        other => other,
    };
    let arch = match std::env::consts::ARCH {
        "aarch64" => "arm64",
        "x86_64" => "x64",
        other => other,
    };
    (platform, arch)
}

fn local_language() -> String {
    std::env::var("LANG")
        .ok()
        .and_then(|lang| lang.split('.').next().map(|l| l.replace('_', "-")))
        .filter(|lang| !matches!(lang.as_str(), "" | "C" | "POSIX"))
        .unwrap_or_else(|| "en".into())
}

/// `x-gravity-context`: the device description Gravity's terminal SDK sends
/// (`gravityContext()` in `@gravity-ai/api`), with the hashed FreePi user id.
fn gravity_context(jwt: &str) -> Option<String> {
    use sha2::{Digest, Sha256};
    static SESSION: OnceLock<String> = OnceLock::new();
    let payload = URL_SAFE_NO_PAD.decode(jwt.split('.').nth(1)?).ok()?;
    let subject = json::parse(std::str::from_utf8(&payload).ok()?).ok()?["sub"]
        .as_str()?
        .to_owned();
    let user: String = Sha256::digest(subject.as_bytes()).iter().map(|b| format!("{b:02x}")).collect();
    let env = |name: &str| std::env::var(name).ok().filter(|v| !v.is_empty());
    let (platform, arch) = node_platform();
    let language = local_language();
    let mut device = object! {
        os: std::env::consts::OS, platform: platform, arch: arch,
        browser: "cli", device_type: "desktop",
        language: language.as_str(), locale: language.as_str(),
        is_ci: env("CI").is_some(),
    };
    if let Some(zone) = local_timezone() {
        device["timezone"] = zone.into();
    }
    for (key, name) in [("term_program", "TERM_PROGRAM"), ("term", "TERM"), ("colorterm", "COLORTERM")] {
        if let Some(value) = env(name) {
            device[key] = value.into();
        }
    }
    let context = object! {
        sessionId: SESSION.get_or_init(freepi::new_uuid).as_str(),
        user: { id: user },
        device: device,
    }
    .dump();
    (context.len() <= 8192).then(|| URL_SAFE_NO_PAD.encode(context))
}

/// Redact likely API keys, bearer tokens, JWTs, private keys, and secrets BEFORE
/// truncating conversation text for `x-ad-context`.
pub fn redact_secrets(input: &str) -> String {
    redact(input, false)
}

/// `redact_secrets` for source code, where an unquoted value after `token =` is
/// an expression such as `self.next_token()`, not a secret.
pub(crate) fn redact_secrets_in_code(input: &str) -> String {
    redact(input, true)
}

const GENERIC_ASSIGNMENT: usize = 3;

fn redact(input: &str, code: bool) -> String {
    static PATTERNS: OnceLock<Vec<Regex>> = OnceLock::new();
    let patterns = PATTERNS.get_or_init(|| {
        [
            // Bearer / JWT tokens
            r"(?i)bearer\s+[A-Za-z0-9._~+/=-]{16,}",
            r"eyJ[A-Za-z0-9_-]{10,}\.[A-Za-z0-9_-]{10,}\.[A-Za-z0-9_-]{10,}",
            // Common vendor API key prefixes
            r"\b(?:(?:sk|pk|rk|ak)[-_]|ghp|gho|ghu|ghs|ghr|github_pat|xoxb|xoxp|xapp|AIza|AKIA|ASIA)[A-Za-z0-9_-]{11,}\b",
            // Generic key=value / token: value assignments
            r"(?i)(?:api[_-]?key|secret|token|password|passwd|auth)\s*[:=]\s*['\x22]?[A-Za-z0-9._~+/=-]{12,}['\x22]?",
            // PEM private key blocks
            r"-----BEGIN [A-Z ]*PRIVATE KEY-----[\s\S]*?-----END [A-Z ]*PRIVATE KEY-----",
        ]
        .iter()
        .filter_map(|p| Regex::new(p).ok())
        .collect()
    });
    static QUOTED: OnceLock<Regex> = OnceLock::new();
    let quoted = QUOTED.get_or_init(|| {
        Regex::new(r"(?i)(?:api[_-]?key|secret|token|password|passwd|auth)\s*[:=]\s*['\x22][A-Za-z0-9._~+/=-]{12,}['\x22]")
            .expect("valid pattern")
    });

    let mut out = input.to_owned();
    for (index, re) in patterns.iter().enumerate() {
        let re = if code && index == GENERIC_ASSIGNMENT { quoted } else { re };
        out = re
            .replace_all(&out, |found: &regex::Captures<'_>| {
                let all = &found[0];
                // `auth = authenticate_user(req)` is a call, not a secret.
                let call = index == GENERIC_ASSIGNMENT
                    && !all.contains(['\'', '"'])
                    && found.get(0).is_some_and(|m| out[m.end()..].starts_with('('));
                if call { all.to_owned() } else { "[redacted]".to_owned() }
            })
            .into_owned();
    }
    out
}

/// One side of the ad context: secrets masked first, then cut to size.
fn ad_context_text(text: &str) -> Option<String> {
    let start: String = text.chars().take(20_000).collect();
    let masked = redact_secrets(&freepi::shield::mask(&start).ok()?);
    let mut cut: String = masked.chars().take(MAX_AD_CONTEXT_CHARS).collect();
    if masked[cut.len()..].starts_with(|c: char| !c.is_whitespace()) {
        // Drop a word cut in half: half a secret no longer looks like one to the server.
        cut.truncate(cut.rfind(char::is_whitespace).unwrap_or(0));
    }
    let cut = cut.trim();
    (!cut.is_empty()).then(|| cut.to_owned())
}

/// Build the `x-ad-context` header value (base64url JSON `{"user"?, "assistant"?}`),
/// or `"none"` when opted out or without current consent.
pub fn build_ad_context_header(
    user_text: Option<&str>,
    assistant_text: Option<&str>,
    consent_current: bool,
) -> String {
    if !consent_current || freepi::user_opted_out_of_ad_context() {
        return AD_CONTEXT_OPT_OUT.to_owned();
    }
    let mut obj = object! {};
    for (key, text) in [("user", user_text), ("assistant", assistant_text)] {
        if let Some(text) = text.and_then(ad_context_text) {
            obj[key] = text.into();
        }
    }
    if obj.is_empty() {
        return AD_CONTEXT_OPT_OUT.to_owned();
    }
    URL_SAFE_NO_PAD.encode(obj.dump().as_bytes())
}

/// Fetch the next ad creative for `slot` (`"banner"` or `"inline"`).
/// Returns `Ok(None)` on `204 No Content`.
pub fn fetch_ad_next(
    base_url: &str,
    jwt: &str,
    slot: &str,
    trigger: &str,
) -> Result<Option<AdCreative>, Error> {
    let url = format!("{}/ads/next?slot={slot}", base_url.trim_end_matches('/'));
    let (session_id, turn_id, ad_ctx, seq, consented) = {
        let mut st = freepi::state().lock().map_err(|_| "FreePi state poisoned")?;
        st.ad_seq += 1;
        let ctx = build_ad_context_header(
            st.last_user_text.as_deref(),
            st.last_assistant_text.as_deref(),
            st.consent_current,
        );
        (st.session_id.clone(), st.turn_id.clone(), ctx, st.ad_seq, st.consent_current)
    };
    let gravity = (consented && !freepi::user_opted_out_of_ad_context())
        .then(|| gravity_context(jwt))
        .flatten();
    let ver = freepi::client_version();
    let (platform, arch) = node_platform();
    let (language, zone) = (local_language(), local_timezone());
    let mut headers = vec![
        ("x-session-id", session_id.as_str()),
        ("x-turn-id", turn_id.as_str()),
        ("x-client-name", freepi::CLIENT_NAME),
        ("x-typo-version", freepi::typo_version()),
        ("x-client-version", ver),
        ("x-client-os", platform),
        ("x-client-arch", arch),
        ("x-client-locale", language.as_str()),
        ("x-ad-layout", "2"),
        ("x-ad-placement", AD_PLACEMENT_ID),
        // Clicks go straight to Gravity; `banner_clicked` tells FreePi about them.
        ("x-ad-clicks", "direct"),
        ("x-ad-context", ad_ctx.as_str()),
        ("x-ad-trigger", trigger),
    ];
    if let Some(zone) = &zone {
        headers.push(("x-client-timezone", zone.as_str()));
    }
    if let Some(context) = &gravity {
        headers.push(("x-gravity-context", context.as_str()));
    }
    let resp = send(&HttpRequest {
        method: "GET",
        url: &url,
        bearer: Some(jwt),
        headers: &headers,
        body: None,
        timeout_secs: 7, // the server waits up to 4 s for its ad network
        follow_redirects: false,
    });
    let val = match &resp {
        Ok(resp) if (200..300).contains(&resp.status) => resp.json(),
        _ => JsonValue::Null,
    };
    // No ad for this message: the previous message's ad must not stay up. A newer request
    // decides for itself.
    if slot == "banner" && val.is_null()
        && let Ok(mut st) = freepi::state().lock()
        && st.ad_seq == seq
        && st.latest_banner_ad.take().is_some()
    {
        freepi::bump_ui_revision();
    }
    resp?;
    let Some(ad_id) = val["ad_id"]
        .as_str()
        .or_else(|| val["id"].as_str())
        .map(str::to_owned)
    else {
        return Ok(None);
    };
    let creative_obj = if val["creative"].is_object() {
        &val["creative"]
    } else {
        &val
    };
    let click_token = val["click_token"].as_str().map(str::to_owned);
    let creative = AdCreative {
        ad_id,
        ad_token: val["ad_token"]
            .as_str()
            .map(str::to_owned)
            .or_else(|| click_token.clone()),
        click_token,
        source: val["source"].as_str().map(str::to_owned),
        imp_url: val["imp_url"].as_str().map(str::to_owned),
        title: creative_obj["headline"]
            .as_str()
            .or_else(|| creative_obj["title"].as_str())
            .unwrap_or("")
            .to_owned(),
        body: creative_obj["body"]
            .as_str()
            .or_else(|| creative_obj["copy"].as_str())
            .unwrap_or("")
            .to_owned(),
        url: val["click_url"]
            .as_str()
            .or_else(|| val["url"].as_str())
            .map(str::to_owned),
        cta: creative_obj["cta"].as_str().map(str::to_owned),
        sponsor: creative_obj["brand_name"]
            .as_str()
            .or_else(|| creative_obj["sponsor"].as_str())
            .map(str::to_owned),
    };
    if let Ok(mut st) = freepi::state().lock() {
        if st.session_id != session_id || st.ad_seq != seq
            || !freepi::credential_current(base_url, jwt)
        {
            return Ok(None);
        }
        if slot == "banner" {
            st.latest_banner_ad = Some(creative.clone());
        } else {
            st.latest_inline_ad = Some(creative.clone());
        }
        freepi::bump_ui_revision();
    }
    Ok(Some(creative))
}

/// The editor just drew at least half of the banner card: count it, once per ad.
pub(crate) fn banner_drawn() {
    if let Ok(mut st) = freepi::state().lock()
        && let Some(ad) = st.latest_banner_ad.clone()
    {
        note_rendered(&mut st, &ad);
    }
}

/// Note that `ad` is on screen. The first time, its click token goes on the
/// next completion and the impression is reported in the background.
fn note_rendered(st: &mut freepi::RuntimeState, ad: &AdCreative) {
    let key = ad.click_token.as_deref().unwrap_or(&ad.ad_id);
    if !freepi::ads_live() || st.rendered_ad.as_deref() == Some(key) {
        return;
    }
    st.rendered_ad = Some(key.to_owned());
    st.active_ad_token = ad.ad_token.clone();
    let (ad, session) = (ad.clone(), st.session_id.clone());
    let _ = std::thread::Builder::new()
        .name("freepi-impression".into())
        .spawn(move || {
            let base = freepi::base_url();
            if let Ok(dir) = crate::resources::agent_dir()
                && let Some(cred) = freepi::credentials::load_credential(&dir, &base)
                && freepi::ads_live()
            {
                post_impression(&base, &cred.token, &session, &ad);
            }
        });
}

/// Fire Gravity's pixel from this machine, then record the render with FreePi
/// (`POST /ads/impression`). Best-effort. An embedder that draws ads itself calls this
/// once an ad is visible, with the session ID the ad was fetched under.
pub fn post_impression(base_url: &str, jwt: &str, session: &str, ad: &AdCreative) {
    let pixel = gravity_imp_url(ad);
    if let Some(url) = pixel {
        // No FreePi credential or headers go to the ad network.
        let _ = send(&HttpRequest {
            method: "GET",
            url,
            bearer: None,
            headers: &[],
            body: None,
            timeout_secs: 3,
            follow_redirects: false,
        });
    }
    report(base_url, jwt, session, ad, pixel.map(|_| "imp_fired"));
}

/// `POST /ads/impression` with one optional flag: `imp_fired` or `clicked`.
fn report(base_url: &str, jwt: &str, session: &str, ad: &AdCreative, flag: Option<&str>) {
    let url = format!("{}/ads/impression", base_url.trim_end_matches('/'));
    let mut body = object! {
        ad_id: ad.ad_id.as_str(),
    };
    if let Some(flag) = flag {
        body[flag] = true.into();
    }
    if let Some(ref tok) = ad.click_token {
        body["click_token"] = tok.as_str().into();
    }
    let body_str = body.dump();
    let _ = send(&HttpRequest {
        method: "POST",
        url: &url,
        bearer: Some(jwt),
        headers: &[
            ("x-client-version", freepi::client_version()),
            ("x-session-id", session),
        ],
        body: Some(&body_str),
        timeout_secs: 4,
        follow_redirects: false,
    });
}

/// Strip ANSI/OSC/C0/C1 control sequences from untrusted ad copy before rendering.
pub fn sanitize_text(input: &str) -> String {
    static OSC_RE: OnceLock<Regex> = OnceLock::new();
    static CSI_RE: OnceLock<Regex> = OnceLock::new();
    let osc = OSC_RE.get_or_init(|| Regex::new(r"\x1b\][\s\S]*?(?:\x07|\x1b\\)").unwrap());
    let csi = CSI_RE.get_or_init(|| Regex::new(r"\x1b\[[0-9;?]*[ -/]*[@-~]").unwrap());
    let no_osc = osc.replace_all(input, "");
    let no_csi = csi.replace_all(&no_osc, "");
    let mut out = String::with_capacity(no_csi.len());
    let mut last_ws = false;
    for ch in no_csi.chars() {
        if ch == '\x1b' || ('\u{0080}'..='\u{009f}').contains(&ch) {
            continue;
        }
        if matches!(ch, '\t' | '\r' | '\n') {
            if !last_ws {
                out.push(' ');
                last_ws = true;
            }
            continue;
        }
        if (ch as u32) < 0x20 || ch == '\x7f' {
            continue;
        }
        out.push(ch);
        last_ws = false;
    }
    out.trim().to_owned()
}

/// Wrap `text` in an OSC 8 terminal hyperlink with optional `id` for hover grouping.
pub fn osc8(text: &str, url: &str, id: Option<&str>) -> String {
    if !url.starts_with("https://") && !url.starts_with("http://") {
        return text.to_owned();
    }
    let params = id.map(|i| format!("id={i}")).unwrap_or_default();
    format!("\x1b]8;{params};{url}\x07{text}\x1b]8;;\x07")
}

/// Stable 12-hex-char link ID from sha256(url) so terminals group all card rows as one link.
fn link_id(url: &str) -> String {
    use sha2::{Digest, Sha256};
    let digest = Sha256::digest(url.as_bytes());
    let mut hex = String::with_capacity(12);
    for b in &digest[..6] {
        hex.push_str(&format!("{b:02x}"));
    }
    hex
}

/// Fit plain sanitized text to `width` terminal cells (truncate with `…` or pad with spaces).
fn fit_cells(text: &str, width: usize, right_align: bool) -> String {
    if width == 0 {
        return String::new();
    }
    let vis = crate::width::visible_width(text);
    let clipped = if vis <= width {
        text.to_owned()
    } else if width == 1 {
        "…".to_owned()
    } else {
        let target = width - 1;
        let mut out = String::new();
        let mut used = 0usize;
        for ch in text.chars() {
            let w = crate::width::visible_width(&ch.to_string());
            if used + w > target {
                break;
            }
            out.push(ch);
            used += w;
        }
        out.push('…');
        out
    };
    let clipped_w = crate::width::visible_width(&clipped);
    let pad = " ".repeat(width.saturating_sub(clipped_w));
    if right_align {
        format!("{pad}{clipped}")
    } else {
        format!("{clipped}{pad}")
    }
}

/// Render the framed FreePi ad card (matching `packages/pi-ads/src/style.ts`), except that long
/// copy takes another row: Gravity requires the complete ad text, never cut with "…".
///
/// - Normal state: lavender accent (`#a798e2`) with 3-step lavender gradient blocks
/// - Hovered state: warm amber/gold highlight (`#d9a441`) across the entire frame & text
/// - Every row (including borders) carries the same OSC 8 `id` hyperlink so the
///   whole banner is one clickable link.
pub fn render_ad_card(ad: &AdCreative, columns: usize, hovered: bool) -> Vec<String> {
    let headline = sanitize_text(&ad.title);
    let body = sanitize_text(&ad.body);
    let cta = sanitize_text(ad.cta.as_deref().unwrap_or("Learn More"));
    let url = ad.url.as_deref().map(sanitize_text).unwrap_or_default();
    let id = (!url.is_empty()).then(|| link_id(&url));
    let no_color = std::env::var_os("NO_COLOR").is_some();

    let fg = match (no_color, hovered) {
        (true, _) => String::new(),
        (_, true) => crate::canvas::fg_color([217, 164, 65]),
        _ => crate::canvas::fg_color([167, 152, 226]),
    };
    let reset = if no_color { "" } else { "\x1b[39m" };
    let bold_on = if no_color { "" } else { "\x1b[1m" };
    let bold_off = if no_color { "" } else { "\x1b[22m" };

    // Narrow fallback below 25 columns.
    if columns < 25 {
        let plain = fit_cells(
            &format!("AD ▚ {headline} — {cta}"),
            columns.saturating_sub(2),
            false,
        );
        let linked = osc8(&plain, &url, id.as_deref());
        return vec![format!(" {fg}{linked}{reset}")];
    }

    // Leave 1 leading space + 1 trailing safety column so closing │ never wraps.
    let inner_width = columns.saturating_sub(6).max(20);
    let label = " Sponsored ";
    let dashes = "─".repeat((inner_width + 2).saturating_sub(label.len()));
    let top_styled = format!("{fg}┌{label}{dashes}┐{reset}");
    let bottom_styled = format!("{fg}└{}┘{reset}", "─".repeat(inner_width + 2));

    let make_row = |text: &str, bold: bool, right: bool| -> String {
        let plain = fit_cells(text, inner_width, right);
        let styled = if bold {
            format!("{fg}{bold_on}{plain}{bold_off}{reset}")
        } else {
            format!("{fg}{plain}{reset}")
        };
        let row = format!("{fg}│{reset} {styled} {fg}│{reset}");
        format!(" {}", osc8(&row, &url, id.as_deref()))
    };

    let cta_right = !headline.starts_with('░');
    let wrap = |text: &str| crate::session_picker::wrap_with_hang(text, "", "", inner_width);
    let mut rows = vec![format!(" {}", osc8(&top_styled, &url, id.as_deref()))];
    rows.extend(wrap(&headline).iter().map(|line| make_row(line, true, false)));
    rows.extend(wrap(&body).iter().map(|line| make_row(line, false, false)));
    rows.extend(wrap(&format!("▸ {cta}")).iter().map(|line| make_row(line, false, cta_right)));
    rows.push(format!(" {}", osc8(&bottom_styled, &url, id.as_deref())));
    rows
}

/// Build the FreePi above-editor widget lines:
/// - Optional meter notice line (e.g. `Unlimited (owner account)` or low-credit warning)
/// - framed ad card (lavender normally, amber when hovered, fully clickable)
///
/// Returns `(lines, ad_row_range)` where `ad_row_range` is the index range of the
/// ad card rows within `lines`.
pub fn render_above_editor_widget(
    columns: usize,
    hovered: bool,
) -> (Vec<String>, Option<std::ops::Range<usize>>) {
    let Ok(st) = freepi::state().lock() else {
        return (Vec::new(), None);
    };
    let no_color = std::env::var_os("NO_COLOR").is_some();
    let lavender = if no_color { String::new() } else { crate::canvas::fg_color([167, 152, 226]) };
    let warn_fg = if no_color { String::new() } else { crate::canvas::fg_color([217, 164, 65]) };
    let reset = if no_color { "" } else { "\x1b[39m" };

    let mut lines = Vec::new();
    if let Some(ref me) = st.latest_me {
        if let Some(note) = freepi::auth::guest_near_wall_note(
            me, me.raw["experiments"]["guest_handoff"] == "treatment"
        ).or_else(|| {
            let returning = st.turn_count == 0 && freepi::auth::should_offer_guest_signin(
                me, std::io::IsTerminal::is_terminal(&std::io::stdin()), crate::resources::offline(false), st.started_guest_this_run,
            );
            returning.then(|| freepi::auth::guest_startup_note(me)).flatten()
        }) {
            for line in crate::session_picker::wrap_with_hang(note, "", "", columns.saturating_sub(2)) {
                lines.push(format!(" {lavender}{line}{reset}"));
            }
        }
        if let Some(ref notice) = me.notice {
            let clean = sanitize_text(notice);
            if !clean.is_empty() {
                lines.push(format!(" {lavender}{clean}{reset}"));
            }
        } else if let Some(warn) = freepi::credits::low_credit_warning(me) {
            lines.push(format!(" {warn_fg}{warn}{reset}"));
        }
    }

    // Only the interactive FreePi editor asks for the recap. The worker
    // coalesces redraws for the same account and session.
    if let Some(user) = st.latest_me.as_ref().filter(|me| !me.guest)
        .and_then(|me| me.user_id.as_deref())
    {
        freepi::recap::start(user, &st.session_id);
        if let Some(card) = freepi::recap::lines() {
            for line in card {
                let text = crate::session_picker::clipped_ellipsis(&line, columns.saturating_sub(2));
                lines.push(format!(" {lavender}{text}{reset}"));
            }
        }
    }
    let greeting = (st.turn_count == 0)
        .then(|| st.latest_me.as_ref().and_then(freepi::credits::streak_greeting))
        .flatten();
    for note in greeting.iter().chain(st.last_notice.iter()) {
        for line in crate::session_picker::wrap_with_hang(note, "", "", columns.saturating_sub(2)) {
            lines.push(format!(" {lavender}{line}{reset}"));
        }
    }
    if freepi::shield::enabled() {
        lines.push(format!(" {lavender}Secret Shield on{reset}"));
    }
    let ad_range = if let Some(ad) = st.latest_banner_ad.clone() {
        let start = lines.len();
        lines.extend(render_ad_card(&ad, columns, hovered));
        let end = lines.len();
        Some(start..end)
    } else {
        None
    };

    (lines, ad_range)
}

/// Return the currently displayed banner ad click URL, if any.
pub fn active_banner_url() -> Option<String> {
    let st = freepi::state().lock().ok()?;
    st.latest_banner_ad
        .as_ref()
        .and_then(|ad| ad.url.clone())
        .filter(|u| u.starts_with("https://") || u.starts_with("http://"))
}

/// The user clicked the banner and its link opened. A link straight to Gravity is reported to
/// FreePi here; a FreePi `/c/` link counts itself.
pub(crate) fn banner_clicked() {
    let Ok(st) = freepi::state().lock() else { return };
    let Some(ad) = st.latest_banner_ad.clone() else { return };
    let session = st.session_id.clone();
    drop(st);
    if gravity_url(&ad, ad.url.as_deref()).is_none() {
        return;
    }
    let _ = std::thread::Builder::new().name("freepi-click".into()).spawn(move || {
        let base = freepi::base_url();
        if let Ok(dir) = crate::resources::agent_dir()
            && let Some(cred) = freepi::credentials::load_credential(&dir, &base)
        {
            report(&base, &cred.token, &session, &ad, Some("clicked"));
        }
    });
}

/// Format a single-line ad banner (legacy helper kept for tests/fallback).
pub fn format_banner_line(ad: &AdCreative) -> String {
    let headline = sanitize_text(&ad.title);
    let body = sanitize_text(&ad.body);
    let cta = sanitize_text(ad.cta.as_deref().unwrap_or("Learn More"));
    let copy = if !headline.is_empty() && !body.is_empty() {
        format!("{headline} — {body}")
    } else if !headline.is_empty() {
        headline
    } else {
        body
    };
    if let Some(ref url) = ad.url
        && (url.starts_with("https://") || url.starts_with("http://"))
    {
        format!("[AD] {copy} · {}", osc8(&cta, url, None))
    } else {
        format!("[AD] {copy}")
    }
}

/// From a session branch (newest entry first): whether the latest user message
/// or assistant reply is private, and the latest reply that is not. Private
/// means written with another provider, which FreePi must not keep for ads.
/// Mirrors `privateMessageIndexes` / `latestPairIsPrivate` in pi-ads `api.ts`.
pub(crate) fn branch_pair<'a>(
    newest_first: impl Iterator<Item = &'a JsonValue>,
) -> (bool, Option<String>) {
    let public = |provider: &str| {
        matches!(provider, freepi::PROVIDER_ID | freepi::DEFENSE_PROVIDER_ID)
    };
    let mut entries: Vec<_> = newest_first.collect();
    entries.reverse();
    let mut selected = None;
    // (role, text, private) per message, oldest first.
    let mut messages: Vec<(&str, String, bool)> = Vec::new();
    let mut pending = 0;
    for entry in entries {
        if entry["type"] == "model_change" {
            selected = entry["provider"].as_str();
        }
        if entry["type"] != "message" {
            continue;
        }
        let message = &entry["message"];
        let Some(role) = message["role"].as_str() else { continue };
        let text = message["content"].as_str().map(str::to_owned).unwrap_or_else(|| {
            message["content"]
                .members()
                .filter(|part| part["type"] == "text")
                .filter_map(|part| part["text"].as_str())
                .collect::<Vec<_>>()
                .join("\n")
        });
        let private = match role {
            "assistant" => message["provider"].as_str().is_some_and(|p| !public(p)),
            "user" => selected.is_some_and(|p| !public(p)),
            _ => false,
        };
        messages.push((role, text, private));
        if role == "assistant" {
            if private {
                for earlier in &mut messages[pending..] {
                    earlier.2 = true;
                }
            }
            pending = messages.len();
        }
    }
    let latest = |role: &str| {
        messages.iter().rev().find(|m| m.0 == role && !m.1.trim().is_empty())
    };
    let pair_private = ["user", "assistant"].into_iter().filter_map(latest).any(|m| m.2);
    let reply = messages
        .iter()
        .rev()
        .find(|m| m.0 == "assistant" && !m.2 && !m.1.trim().is_empty())
        .map(|m| m.1.clone());
    (pair_private, reply)
}

/// Spawn a non-blocking background fetch for a banner ad. Its impression is
/// reported only once the editor draws it.
pub fn refresh_banner_background(jwt: String, trigger: &'static str) {
    if !freepi::ads_live() {
        return;
    }
    let base = freepi::base_url();
    let _ = std::thread::Builder::new()
        .name("freepi-ads".into())
        .spawn(move || {
            if freepi::ads_live() && freepi::credential_current(&base, &jwt) {
                let _ = fetch_ad_next(&base, &jwt, "banner", trigger);
            }
        });
}

/// Take the banner down, and drop any response still on its way.
pub(crate) fn clear_banner() {
    if let Ok(mut st) = freepi::state().lock() {
        st.ad_seq += 1;
        if st.latest_banner_ad.take().is_some() {
            freepi::bump_ui_revision();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn redact_secrets_scrubs_keys_and_jwts() {
        let text = "my token is eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiIxMjM0NTYifQ.abcdefghijklmnop and sk-1234567890abcdef";
        let out = redact_secrets(text);
        assert!(!out.contains("eyJhbGci"));
        assert!(!out.contains("sk-1234567890abcdef"));
        assert!(out.contains("[redacted]"));
    }

    #[test]
    fn a_pair_from_another_provider_is_private() {
        let switch = |p: &str| object! {type:"model_change", provider: p};
        let user = |t: &str| object! {type:"message", message:{role:"user", content: t}};
        let reply = |p: &str, t: &str| object! {type:"message", message:{
            role:"assistant", provider: p, content:[{type:"text", text: t}]}};
        let mut history = vec![
            switch("free-pi"), user("a"), reply("free-pi", "public"),
            switch("anthropic"), user("b"), reply("anthropic", "secret"), switch("free-pi"),
        ];
        let pair = |h: &[JsonValue]| branch_pair(h.iter().rev());
        assert_eq!(pair(&history), (true, Some("public".into())));
        history.push(user("c"));
        assert!(pair(&history).0, "the latest reply is still the other provider's");
        history.push(reply("free-pi", "fine"));
        assert_eq!(pair(&history), (false, Some("fine".into())));
    }

    fn ad(source: &str, imp_url: &str) -> AdCreative {
        AdCreative {
            ad_id: "a".into(), click_token: None, ad_token: None, title: String::new(),
            body: String::new(), url: None, cta: None, sponsor: None,
            source: Some(source.into()), imp_url: Some(imp_url.into()),
        }
    }

    #[test]
    fn the_first_message_keeps_the_launch_ads_turn_and_later_ones_do_not() {
        if freepi::isolated_test_home("freepi::ads::tests::the_first_message_keeps_the_launch_ads_turn_and_later_ones_do_not").is_none() {
            return;
        }
        let launch = |st: &mut freepi::RuntimeState| st.launch_ad = Some(("jwt".into(), std::time::Instant::now()));
        let turn = {
            let mut st = freepi::state().lock().unwrap();
            launch(&mut st);
            st.latest_banner_ad = Some(ad("own", ""));
            st.turn_id.clone()
        };
        assert!(freepi::take_launch_ad(Some("jwt")));
        assert_eq!(freepi::begin_message(Some("first"), false), turn);
        assert!(!freepi::take_launch_ad(Some("jwt")), "it covers one message");
        assert_ne!(freepi::begin_message(Some("second"), true), turn);
        clear_banner();
        assert!(freepi::state().lock().unwrap().latest_banner_ad.is_none());
        launch(&mut freepi::state().lock().unwrap());
        freepi::set_session_id("another-session");
        assert!(!freepi::take_launch_ad(Some("jwt")), "the launch ad belonged to the old session");
    }

    #[test]
    fn only_gravity_pixels_on_gravity_hosts_are_fired() {
        let good = "https://server.trygravity.ai/i?x=1";
        assert_eq!(gravity_imp_url(&ad("gravity", good)), Some(good));
        for url in ["http://server.trygravity.ai/i", "https://eviltrygravity.ai/i", "file:///etc/passwd"] {
            assert_eq!(gravity_imp_url(&ad("gravity", url)), None, "{url}");
        }
        assert_eq!(gravity_imp_url(&ad("own", good)), None);
        let click = "https://api.trygravity.ai/track/click?p=1";
        assert_eq!(gravity_url(&ad("gravity", good), Some(click)), Some(click));
        assert_eq!(gravity_url(&ad("gravity", good), Some("https://api.freepi.ai/c/1")), None, "counts itself");
    }

    #[test]
    fn gravity_context_describes_the_terminal_without_the_raw_user_id() {
        // Payload {"sub":"user-1"}.
        let encoded = gravity_context("x.eyJzdWIiOiJ1c2VyLTEifQ.y").unwrap();
        let text = String::from_utf8(URL_SAFE_NO_PAD.decode(encoded).unwrap()).unwrap();
        let value = json::parse(&text).unwrap();
        assert_eq!(value["device"]["browser"], "cli");
        assert_eq!(value["user"]["id"].as_str().unwrap().len(), 64);
        assert!(!text.contains("user-1"));
        assert!(gravity_context("not-a-token").is_none());
    }

    #[test]
    fn the_card_shows_the_whole_ad_at_every_width() {
        let ad = AdCreative {
            title: "Serverless Postgres that scales to zero for every branch".into(),
            body: "Branch your database like code, restore any point in time, and pay only for the seconds you use. Start free today!".into(),
            cta: Some("Try Neon Free with your whole team".into()),
            url: Some("https://api.freepi.ai/c/x".into()),
            ..Default::default()
        };
        for columns in [30, 60, 110, 200] {
            let rows: Vec<String> = render_ad_card(&ad, columns, false)
                .iter()
                .map(|row| crate::interactive::strip_ansi_and_controls(row, false))
                .collect();
            assert!(rows.iter().all(|row| crate::width::visible_width(row) == columns - 1), "{rows:#?}");
            let text = rows.join(" ").replace(['│', '…'], " ").split_whitespace().collect::<Vec<_>>().join(" ");
            for part in [&ad.title, &ad.body, "Try Neon Free with your whole team"] {
                assert!(text.contains(part), "{columns}: {text}");
            }
        }
        assert_eq!(render_ad_card(&ad, 200, false).len(), 5);
    }

    #[test]
    fn ad_context_returns_none_without_consent() {
        assert_eq!(
            build_ad_context_header(Some("hello"), None, false),
            AD_CONTEXT_OPT_OUT
        );
    }

    #[test]
    fn secrets_are_masked_in_the_ad_context_and_keeps_the_rest() {
        for shield in [true, false] {
            freepi::shield::set_enabled(shield);
            for secret in ["postgres://app:hunter2hunter2@db.local/main", "DB_PASSWORD=hunter2hunter2", "sk-ant-hunter2hunter2hunter2hunter2"] {
                let text = format!("connect to {secret} please");
                let encoded = build_ad_context_header(Some(&text), None, true);
                let val = json::parse(&String::from_utf8(URL_SAFE_NO_PAD.decode(encoded).unwrap()).unwrap()).unwrap();
                let user = val["user"].as_str().unwrap();
                assert!(!user.contains("hunter2"), "{user}");
                assert!(user.starts_with("connect to") && user.ends_with("please"), "{user}");
            }
        }
        freepi::shield::set_enabled(false);
    }

    #[test]
    fn ad_context_never_ends_in_half_a_word() {
        let text = format!("{} tail{}", "a".repeat(MAX_AD_CONTEXT_CHARS - 4), "b".repeat(50));
        assert_eq!(ad_context_text(&text).unwrap(), "a".repeat(MAX_AD_CONTEXT_CHARS - 4));
        assert_eq!(ad_context_text(&"é".repeat(MAX_AD_CONTEXT_CHARS + 1)), None);
    }

    #[test]
    fn ad_context_encodes_redacted_base64url_json() {
        let encoded = build_ad_context_header(Some("fix bug with sk-abcdef1234567890"), None, true);
        assert_ne!(encoded, AD_CONTEXT_OPT_OUT);
        let bytes = URL_SAFE_NO_PAD.decode(encoded).unwrap();
        let val = json::parse(std::str::from_utf8(&bytes).unwrap()).unwrap();
        assert_eq!(val["user"], "fix bug with [redacted]");
    }
}
