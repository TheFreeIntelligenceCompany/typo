//! Project-scoped Google Vertex requests authenticated with Application Default Credentials.
use crate::Error;
use json::JsonValue as Value;
use std::{
    env, fs,
    io::Write,
    path::PathBuf,
    process::Stdio,
    sync::Mutex,
    time::{Duration, Instant},
};

#[derive(Clone)]
pub struct Token {
    pub value: String,
    pub quota_project: Option<String>,
}

#[derive(Clone)]
pub struct Credentials {
    pub project: String,
    pub location: String,
    file: PathBuf,
    cached: std::sync::Arc<Mutex<Option<(Instant, Token)>>>,
}

fn setting(vars: &Value, name: &str) -> Option<String> {
    vars[name]
        .as_str()
        .map(str::to_owned)
        .or_else(|| env::var(name).ok())
        .filter(|s| !s.is_empty())
}

impl Credentials {
    pub fn discover(vars: &Value) -> Option<Self> {
        let project =
            setting(vars, "GOOGLE_CLOUD_PROJECT").or_else(|| setting(vars, "GCLOUD_PROJECT"))?;
        let location = setting(vars, "GOOGLE_CLOUD_LOCATION")?;
        let file = match setting(vars, "GOOGLE_APPLICATION_CREDENTIALS") {
            Some(path) => crate::path_input::normalize(&path).ok()?,
            None => env::home_dir()?.join(".config/gcloud/application_default_credentials.json"),
        };
        file.is_file().then(|| Self {
            project,
            location,
            file,
            cached: Default::default(),
        })
    }

    pub fn token(&self) -> Result<Token, Error> {
        let mut cached = self
            .cached
            .lock()
            .map_err(|_| "Vertex token cache unavailable")?;
        if let Some((until, token)) = cached.as_ref()
            && Instant::now() < *until
        {
            return Ok(token.clone());
        }
        let document = json::parse(&fs::read_to_string(&self.file)?)?;
        let (token, lifetime) = if document["type"] == "authorized_user" {
            refresh_user_token(&document)?
        } else {
            let mut command = crate::process_env::command("gcloud");
            command
                .args([
                    "auth",
                    "application-default",
                    "print-access-token",
                    "--quiet",
                ])
                .env("GOOGLE_APPLICATION_CREDENTIALS", &self.file);
            // gcloud emits only the token. Its expiry is unknown.
            (
                crate::connection::bounded_command(command, Duration::from_secs(30)).map_err(
                    |e| format!("Could not resolve Vertex credentials with gcloud: {e}"),
                )?,
                0,
            )
        };
        if token.is_empty()
            || token
                .bytes()
                .any(|b| b.is_ascii_whitespace() || b.is_ascii_control())
        {
            return Err("Invalid Vertex access token".into());
        }
        let token = Token {
            value: token,
            quota_project: env::var("GOOGLE_CLOUD_QUOTA_PROJECT")
                .ok()
                .filter(|s| !s.is_empty())
                .or_else(|| document["quota_project_id"].as_str().map(str::to_owned)),
        };
        if let Some(until) =
            Instant::now().checked_add(Duration::from_secs(lifetime.saturating_sub(60)))
        {
            *cached = Some((until, token.clone()));
        }
        Ok(token)
    }
}

fn refresh_user_token(credential: &Value) -> Result<(String, u64), Error> {
    let mut form = url::form_urlencoded::Serializer::new(String::new());
    form.append_pair("grant_type", "refresh_token");
    for name in ["client_id", "client_secret", "refresh_token"] {
        form.append_pair(
            name,
            credential[name]
                .as_str()
                .filter(|s| !s.is_empty())
                .ok_or_else(|| format!("Vertex credentials missing {name}"))?,
        );
    }
    let mut child = crate::process_env::command("curl")
        .args([
            "--disable",
            "--silent",
            "--fail",
            "--max-time",
            "30",
            "--data-binary",
            "@-",
            "https://oauth2.googleapis.com/token",
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()?;
    let sent = child
        .stdin
        .take()
        .expect("piped token request")
        .write_all(form.finish().as_bytes());
    let response = child.wait_with_output()?;
    sent?;
    if !response.status.success() {
        return Err("Google OAuth token refresh failed".into());
    }
    let response = json::parse(std::str::from_utf8(&response.stdout)?)?;
    Ok((
        response["access_token"]
            .as_str()
            .ok_or("Google OAuth response missing access_token")?
            .to_owned(),
        response["expires_in"].as_u64().unwrap_or(0),
    ))
}
