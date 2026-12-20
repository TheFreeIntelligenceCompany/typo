//! Origin-bound, symlink-safe `0600` credential, consent, and attribution storage.
//!
//! Credentials are stored in `<agent_dir>/credentials.json` (and also read from
//! legacy `~/.free-pi/agent/credentials.json` when no local Typo credential exists,
//! so existing `free-pi-cli` users transition seamlessly).

use crate::{Error, freepi};
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use json::{JsonValue as Value, object};
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
};

/// Stored FreePi credential record.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredCredential {
    pub token: String,
    pub issuer: Option<String>,
}

/// Unverified token kind extracted from the JWT payload.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TokenKind {
    Guest,
    User,
    Unknown,
}

/// First-touch signup attribution persisted across launches.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Attribution {
    pub referral_code: Option<String>,
    pub signup_src: Option<String>,
}

/// Path to `credentials.json` inside `agent_dir`.
pub fn credentials_path(agent_dir: &Path) -> PathBuf {
    agent_dir.join("credentials.json")
}

/// Path to `consent.json` inside `agent_dir`.
pub fn consent_path(agent_dir: &Path) -> PathBuf {
    agent_dir.join("consent.json")
}

/// Path to `attribution.json` inside `agent_dir`.
pub fn attribution_path(agent_dir: &Path) -> PathBuf {
    agent_dir.join("attribution.json")
}

/// Path to `pending-login.json` inside `agent_dir`.
pub fn pending_login_path(agent_dir: &Path) -> PathBuf {
    agent_dir.join("pending-login.json")
}

/// Legacy `free-pi-cli` agent directory (`~/.free-pi/agent`), if resolvable.
pub fn legacy_freepi_agent_dir() -> Option<PathBuf> {
    let home = std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from)?;
    Some(home.join(".free-pi").join("agent"))
}

/// Read a JSON file safely, refusing symlinks.
fn read_json_no_symlink(path: &Path) -> Option<Value> {
    let meta = fs::symlink_metadata(path).ok()?;
    if meta.file_type().is_symlink() || !meta.is_file() {
        return None;
    }
    let content = fs::read_to_string(path).ok()?;
    json::parse(&content).ok()
}

/// Atomically write a `0600` file (refusing to overwrite symlinks).
pub fn write_secret_file(path: &Path, content: &str) -> Result<(), Error> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    if let Ok(meta) = fs::symlink_metadata(path)
        && meta.file_type().is_symlink()
    {
        return Err(format!("Refusing to write through symlink: {}", path.display()).into());
    }
    let tmp = path.with_extension(format!("tmp.{}", crate::session::uuid_v4()?));
    let mut opts = fs::OpenOptions::new();
    opts.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    let mut file = opts.open(&tmp)?;
    let result = (|| -> std::io::Result<()> {
        file.write_all(content.as_bytes())?;
        file.sync_all()?;
        drop(file);
        fs::rename(&tmp, path)
    })();
    if result.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    result.map_err(Into::into)
}

/// Decode the unverified JWT payload object (middle base64url segment).
pub fn decode_jwt_payload(token: &str) -> Option<Value> {
    let payload_b64 = token.split('.').nth(1)?;
    let bytes = URL_SAFE_NO_PAD
        .decode(payload_b64.trim_end_matches('='))
        .ok()?;
    let text = std::str::from_utf8(&bytes).ok()?;
    let parsed = json::parse(text).ok()?;
    parsed.is_object().then_some(parsed)
}

/// Inspect the unverified JWT payload to distinguish guest vs signed-in user.
pub fn token_kind(token: &str) -> TokenKind {
    let Some(payload) = decode_jwt_payload(token) else {
        return TokenKind::Unknown;
    };
    if payload["guest"] == true || payload["role"].as_str() == Some("guest") {
        TokenKind::Guest
    } else if payload["sub"].is_string() {
        TokenKind::User
    } else {
        TokenKind::Unknown
    }
}

/// Extract the JWT `sub` claim (unverified), if present.
pub fn jwt_sub(token: &str) -> Option<String> {
    decode_jwt_payload(token)?["sub"]
        .as_str()
        .map(str::to_owned)
}

/// Extract the JWT `iss` claim (unverified), if present.
pub fn jwt_iss(token: &str) -> Option<String> {
    decode_jwt_payload(token)?["iss"]
        .as_str()
        .map(str::to_owned)
}

/// Load a stored credential from `path` if its origin matches `base_url`.
fn load_from_path(path: &Path, base_url: &str) -> Option<StoredCredential> {
    let val = read_json_no_symlink(path)?;
    let token = val["token"].as_str()?.trim();
    if token.is_empty() {
        return None;
    }
    let expected_origin = freepi::normalize_origin(base_url)?;
    let recorded_issuer = val["issuer"]
        .as_str()
        .map(str::to_owned)
        .or_else(|| jwt_iss(token));

    if let Some(ref iss) = recorded_issuer {
        // Origin-bind: refuse to send a credential minted for a different origin.
        if let Some(iss_origin) = freepi::normalize_origin(iss)
            && iss_origin != expected_origin
        {
            return None;
        }
    }

    Some(StoredCredential {
        token: token.to_owned(),
        issuer: recorded_issuer,
    })
}

/// True when the caller explicitly isolated Typo's agent directory via env var,
/// in which case we must not silently inherit credentials/consent from `~/.free-pi/agent`.
fn explicit_agent_dir_override() -> bool {
    ["TYPO_AGENT_DIR", "PI_CODING_AGENT_DIR"]
        .iter()
        .any(|k| std::env::var_os(k).is_some_and(|v| !v.is_empty()))
}

/// Load the FreePi JWT for `base_url` from `agent_dir` (falling back to legacy
/// `~/.free-pi/agent/credentials.json` when not explicitly isolated via env var).
pub fn load_credential(agent_dir: &Path, base_url: &str) -> Option<StoredCredential> {
    if let Some(cred) = load_from_path(&credentials_path(agent_dir), base_url) {
        return Some(cred);
    }
    if !explicit_agent_dir_override()
        && let Some(legacy_dir) = legacy_freepi_agent_dir()
        && legacy_dir != agent_dir
        && let Some(cred) = load_from_path(&credentials_path(&legacy_dir), base_url)
    {
        return Some(cred);
    }
    None
}

/// Whether a guest trial would shadow a current or legacy FreePi credential.
/// Only FreePi's own credential paths and provider record are inspected; the
/// caller uses this before a non-idempotent guest-start request.
pub fn guest_credential_conflict(agent_dir: &Path) -> Result<bool, Error> {
    let (_auth_path, _lock) = crate::resources::lock_auth_json(agent_dir, || false)?;
    if freepi_credential_file_exists(agent_dir)? {
        return Ok(true);
    }
    let auth = crate::resources::auth_config(agent_dir)?;
    if !auth.is_object() {
        return Err("Cannot start a guest trial because auth.json is not an object.".into());
    }
    Ok(!auth[freepi::PROVIDER_ID].is_null())
}

fn freepi_credential_file_exists(agent_dir: &Path) -> Result<bool, Error> {
    let mut paths = vec![credentials_path(agent_dir)];
    if !explicit_agent_dir_override()
        && let Some(legacy_dir) = legacy_freepi_agent_dir()
        && legacy_dir != agent_dir
    {
        paths.push(credentials_path(&legacy_dir));
    }
    for path in paths {
        match fs::symlink_metadata(path) {
            Ok(_) => return Ok(true),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(error.into()),
        }
    }
    Ok(false)
}

/// Keep the standard auth.json mirror bound to the same origin as credentials.json.
pub(crate) fn account_record(token: &str, base_url: &str) -> Value {
    object! {
        type: "api_key", key: token,
        freepiIssuer: freepi::normalize_origin(base_url).unwrap_or_else(|| base_url.to_owned()),
    }
}

/// A mirror is never an independent API key. Older Typo builds did not mark
/// the mirror, so recognize the copy while the original record still exists.
pub(crate) fn is_account_mirror(dir: &Path, record: &Value) -> bool {
    record.has_key("freepiIssuer")
        || record["key"].as_str().is_some_and(|key| {
            read_json_no_symlink(&credentials_path(dir))
                .is_some_and(|original| original["token"].as_str() == Some(key))
        })
}

/// Save a FreePi JWT bound to `base_url`'s normalized origin into `agent_dir`.
pub fn save_credential(agent_dir: &Path, token: &str, base_url: &str) -> Result<(), Error> {
    let (auth_path, lock) = crate::resources::lock_auth_json(agent_dir, || false)?;
    let issuer = freepi::normalize_origin(base_url).unwrap_or_else(|| base_url.to_owned());
    let body = object! {
        token: token,
        issuer: issuer,
    };
    write_secret_file(&credentials_path(agent_dir), &body.dump())?;
    // Also mirror into auth.json so `typo auth check` and standard Typo provider
    // lookup recognize `free-pi` as authenticated.
    let _ = crate::resources::update_json_if_locked(
        &lock,
        &auth_path,
        "auth.json",
        || crate::resources::auth_config(agent_dir),
        |auth| {
            if !auth.is_object() {
                return Err("Expected auth.json to contain an object".into());
            }
            auth[freepi::PROVIDER_ID] = account_record(token, base_url);
            Ok(true)
        },
    );
    Ok(())
}

/// Create a guest credential only when neither FreePi credential store already
/// contains an entry. The auth JSON lock serializes this check and update with
/// Typo's other auth.json writers, and the credential file itself uses
/// `create_new` so an existing file is never replaced.
pub fn save_guest_credential_if_missing(
    agent_dir: &Path,
    token: &str,
    base_url: &str,
) -> Result<(), Error> {
    let (auth_path, lock) = crate::resources::lock_auth_json(agent_dir, || false)?;
    let auth = crate::resources::auth_config(agent_dir)?;
    if !auth.is_object() {
        return Err("Cannot start a guest trial because auth.json is not an object.".into());
    }

    let path = credentials_path(agent_dir);
    let credentials_exist = freepi_credential_file_exists(agent_dir)?;
    let provider_entry_exists = !auth[freepi::PROVIDER_ID].is_null();
    if guest_store_conflict(credentials_exist, provider_entry_exists) {
        return Err(
            "A FreePi credential is already stored. Guest sign-in left it unchanged.".into(),
        );
    }

    let issuer = freepi::normalize_origin(base_url).unwrap_or_else(|| base_url.to_owned());
    let body = object! {
        token: token,
        issuer: issuer,
    };
    write_secret_file_new(&path, &body.dump())?;
    let result = crate::resources::update_json_if_locked(
        &lock,
        &auth_path,
        "auth.json",
        || crate::resources::auth_config(agent_dir),
        |auth| {
            if !auth.is_object() {
                return Err(
                    "Cannot store the FreePi guest because auth.json is not an object.".into(),
                );
            }
            if !auth[freepi::PROVIDER_ID].is_null() {
                return Err(
                    "A FreePi credential appeared during guest sign-in. Nothing was replaced."
                        .into(),
                );
            }
            auth[freepi::PROVIDER_ID] = account_record(token, base_url);
            Ok(true)
        },
    );
    if let Err(error) = result {
        return Err(format!(
            "Guest trial was saved in credentials.json, but auth.json could not be updated: {error}. Run /login free-pi to finish setup."
        ).into());
    }
    Ok(())
}

fn write_secret_file_new(path: &Path, content: &str) -> Result<(), Error> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let mut opts = fs::OpenOptions::new();
    opts.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    let mut file = opts.open(path)?;
    if let Err(error) = file.write_all(content.as_bytes()) {
        return Err(format!(
            "Could not finish writing new guest credentials: {error}. The new credential file may be incomplete; no existing file was replaced."
        ).into());
    }
    if let Err(error) = file.sync_all() {
        return Err(format!(
            "Could not sync new guest credentials: {error}. The new credential file may be incomplete; no existing file was replaced."
        ).into());
    }
    Ok(())
}

fn guest_store_conflict(credentials_file_exists: bool, provider_entry_exists: bool) -> bool {
    credentials_file_exists || provider_entry_exists
}

/// Remove stored FreePi credentials, pending-login, and attribution markers.
pub fn clear_credentials(agent_dir: &Path) -> Result<(), Error> {
    for path in [
        credentials_path(agent_dir),
        pending_login_path(agent_dir),
        attribution_path(agent_dir),
    ] {
        let _ = fs::remove_file(path);
    }
    let _ = crate::resources::update_json(agent_dir, "auth.json", |auth| {
        auth.remove(freepi::PROVIDER_ID);
        Ok(())
    });
    Ok(())
}

/// Returns `true` when a local consent receipt matches `CONSENT_VERSION`.
pub fn has_current_consent_receipt(agent_dir: &Path) -> bool {
    let check = |dir: &Path| {
        read_json_no_symlink(&consent_path(dir))
            .and_then(|v| v["version"].as_str().map(|s| s == freepi::CONSENT_VERSION))
            .unwrap_or(false)
    };
    if check(agent_dir) {
        return true;
    }
    if explicit_agent_dir_override() {
        return false;
    }
    legacy_freepi_agent_dir()
        .filter(|d| d != agent_dir)
        .is_some_and(|d| check(&d))
}

/// Persist local proof that the user accepted `version` of FreePi consent.
pub fn save_consent_receipt(agent_dir: &Path, version: &str) -> Result<(), Error> {
    let now_ms = crate::session::millis();
    let body = object! {
        version: version,
        accepted_at_ms: now_ms,
    };
    write_secret_file(&consent_path(agent_dir), &body.dump())
}

/// Save first-touch referral/source attribution if not already stored.
pub fn save_attribution(
    agent_dir: &Path,
    referral_code: Option<&str>,
    signup_src: Option<&str>,
) -> Result<(), Error> {
    if referral_code.is_none() && signup_src.is_none() {
        return Ok(());
    }
    let mut existing = load_attribution(agent_dir);
    if existing.referral_code.is_none() {
        existing.referral_code = referral_code.map(str::to_owned);
    }
    if existing.signup_src.is_none() {
        existing.signup_src = signup_src.map(str::to_owned);
    }
    let mut obj = object! {};
    if let Some(ref r) = existing.referral_code {
        obj["referral_code"] = r.as_str().into();
    }
    if let Some(ref s) = existing.signup_src {
        obj["signup_src"] = s.as_str().into();
    }
    write_secret_file(&attribution_path(agent_dir), &obj.dump())
}

/// Load persisted first-touch attribution, falling back to `FREEPI_REF` / `FREEPI_SRC`.
pub fn load_attribution(agent_dir: &Path) -> Attribution {
    let mut attr = Attribution::default();
    if let Some(val) = read_json_no_symlink(&attribution_path(agent_dir)) {
        attr.referral_code = val["referral_code"].as_str().map(str::to_owned);
        attr.signup_src = val["signup_src"].as_str().map(str::to_owned);
    }
    if attr.referral_code.is_none() {
        attr.referral_code = std::env::var("FREEPI_REF")
            .ok()
            .map(|s| s.trim().to_owned())
            .filter(|s| !s.is_empty());
    }
    if attr.signup_src.is_none() {
        attr.signup_src = std::env::var("FREEPI_SRC")
            .ok()
            .map(|s| s.trim().to_owned())
            .filter(|s| !s.is_empty());
    }
    attr
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(unix)]
    #[test]
    fn account_writes_never_follow_a_preexisting_temporary_symlink() {
        use std::os::unix::fs::{PermissionsExt, symlink};
        let dir = std::env::temp_dir().join(crate::session::uuid_v4().unwrap());
        fs::create_dir(&dir).unwrap();
        let path = credentials_path(&dir);
        let other = dir.join("keep");
        fs::write(&other, "unchanged").unwrap();
        symlink(
            &other,
            path.with_extension(format!("tmp.{}", std::process::id())),
        )
        .unwrap();
        let result = write_secret_file(&path, "{}");
        let untouched = fs::read_to_string(&other).unwrap();
        let output = fs::symlink_metadata(path).unwrap();
        fs::remove_dir_all(dir).unwrap();
        result.unwrap();
        assert_eq!(untouched, "unchanged");
        assert!(output.is_file());
        assert_eq!(output.permissions().mode() & 0o777, 0o600);
    }

    #[test]
    fn guest_and_signed_in_records_remember_their_issuer() {
        let Some(root) = freepi::isolated_test_home(
            "freepi::credentials::tests::guest_and_signed_in_records_remember_their_issuer",
        ) else {
            return;
        };
        for guest in [false, true] {
            let dir = root.join(freepi::new_uuid());
            fs::create_dir(&dir).unwrap();
            let id = freepi::new_uuid();
            let base = "https://example.org/gateway/";
            if guest {
                save_guest_credential_if_missing(&dir, &id, base).unwrap();
            } else {
                save_credential(&dir, &id, base).unwrap();
            }
            let auth = crate::resources::auth_config(&dir).unwrap();
            assert!(is_account_mirror(&dir, &auth[freepi::PROVIDER_ID]));
            assert!(is_account_mirror(
                &dir,
                &object! {type:"api_key", key:id.as_str()}
            ));
            assert!(load_from_path(&credentials_path(&dir), "https://example.com").is_none());
            fs::remove_dir_all(&dir).unwrap();
            assert_eq!(
                auth[freepi::PROVIDER_ID]["freepiIssuer"],
                "https://example.org"
            );
        }
    }

    #[test]
    fn guest_write_conflicts_with_any_existing_freepi_credential_record() {
        assert!(!guest_store_conflict(false, false));
        assert!(guest_store_conflict(true, false));
        assert!(guest_store_conflict(false, true));
        assert!(guest_store_conflict(true, true));
    }

    fn fake_jwt(payload_json: &str) -> String {
        let header = URL_SAFE_NO_PAD.encode(r#"{"alg":"HS256","typ":"JWT"}"#);
        let payload = URL_SAFE_NO_PAD.encode(payload_json);
        format!("{header}.{payload}.sig")
    }

    #[test]
    fn jwt_kind_distinguishes_guest_and_user() {
        let guest = fake_jwt(r#"{"sub":"g_1","guest":true}"#);
        let user = fake_jwt(r#"{"sub":"u_42","iss":"https://api.freepi.ai"}"#);
        assert_eq!(token_kind(&guest), TokenKind::Guest);
        assert_eq!(token_kind(&user), TokenKind::User);
        assert_eq!(jwt_sub(&user).as_deref(), Some("u_42"));
        assert_eq!(jwt_iss(&user).as_deref(), Some("https://api.freepi.ai"));
    }

    #[test]
    fn origin_binding_rejects_mismatched_issuer() {
        let dir = std::env::temp_dir().join(format!("typo-freepi-cred-{}", freepi::new_uuid()));
        fs::create_dir_all(&dir).unwrap();
        let tok = fake_jwt(r#"{"sub":"u_1"}"#);
        save_credential(&dir, &tok, "https://api.freepi.ai").unwrap();
        assert!(load_credential(&dir, "https://api.freepi.ai").is_some());
        assert!(load_credential(&dir, "https://staging.freepi.ai").is_none());
        let _ = fs::remove_dir_all(&dir);
    }
}
