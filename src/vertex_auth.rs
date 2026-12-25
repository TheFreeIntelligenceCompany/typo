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
        let broken = |error: &dyn std::fmt::Display| {
            format!(
                "Could not read the Google credentials file {}: {error}. Run gcloud auth application-default login, or fix GOOGLE_APPLICATION_CREDENTIALS.",
                self.file.display()
            )
        };
        let text = fs::read_to_string(&self.file).map_err(|error| broken(&error))?;
        let document = json::parse(&text).map_err(|error| broken(&error))?;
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
                    |e| format!("Could not resolve Vertex credentials with gcloud: {e}. Run gcloud auth application-default login."),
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
            "--max-time",
            "30",
            "--write-out",
            "\n%{http_code}",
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
        return Err("Could not reach Google (oauth2.googleapis.com) to renew the Vertex sign-in. Check your connection, then try again.".into());
    }
    let response = token_reply(std::str::from_utf8(&response.stdout)?)?;
    Ok((
        response["access_token"]
            .as_str()
            .ok_or("Google OAuth response missing access_token")?
            .to_owned(),
        response["expires_in"].as_u64().unwrap_or(0),
    ))
}

/// The token reply in curl's output, whose last line is the HTTP status.
fn token_reply(output: &str) -> Result<Value, Error> {
    let (body, status) = output.rsplit_once('\n').unwrap_or(("", output));
    match status.parse::<u16>() {
        Ok(200..=299) => Ok(json::parse(body)?),
        Ok(status @ 400..=499) => {
            let reason = json::parse(body).ok().and_then(|reply| reply["error"].as_str().map(str::to_owned));
            let reason = reason.map_or_else(|| status.to_string(), |reason| format!("{status} {reason}"));
            Err(format!("Google refused the saved Vertex sign-in ({reason}). Run gcloud auth application-default login.").into())
        }
        _ => Err(format!("Google could not renew the Vertex sign-in (HTTP {status}). Try again.").into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_broken_credentials_file_is_named() {
        let path = std::env::temp_dir().join(format!("typo-adc-{}.json", std::process::id()));
        std::fs::write(&path, "garbage").unwrap();
        let vars = json::object! {GOOGLE_CLOUD_PROJECT:"p", GOOGLE_CLOUD_LOCATION:"us-central1", GOOGLE_APPLICATION_CREDENTIALS:path.to_str().unwrap()};
        let error = Credentials::discover(&vars).unwrap().token().err().unwrap().to_string();
        std::fs::remove_file(&path).unwrap();
        assert!(error.contains(path.to_str().unwrap()), "{error}");
    }

    #[test]
    fn a_refused_sign_in_says_how_to_sign_in_again() {
        let error = token_reply("{\"error\":\"invalid_grant\"}\n400").unwrap_err().to_string();
        assert!(error.contains("invalid_grant") && error.contains("gcloud auth application-default login"), "{error}");
        assert!(token_reply("{\"access_token\":\"t\"}\n200").is_ok());
    }
}
