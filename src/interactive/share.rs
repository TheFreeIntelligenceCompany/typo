//! Export and share the active session branch through Radius or a secret gist.
use crate::{
    Error,
    agent::Agent,
    upload::{Directory, capture},
};
use std::{io, path::Path, process::Stdio};
fn radius(dir: &Path, token: &str) -> Result<Option<String>, Error> {
    if token.chars().any(char::is_control) {
        return Err("Invalid Radius authorization header".into());
    }
    let config = format!(
        "header = {}\n",
        crate::provider::config_value(&format!("Authorization: Bearer {token}"))
    );
    let mut cmd = crate::process_env::command("curl");
    cmd.current_dir(dir).args([
        "--disable",
        "--silent",
        "--show-error",
        "--globoff",
        "--config",
        "-",
        "--header",
        "Content-Type: application/x-ndjson",
        "--data-binary",
        "@session.jsonl",
        "--write-out",
        "\n%{http_code}",
        "https://radius.pi.dev/v1/artifacts?visibility=organization&title=Pi+session",
    ]);
    let Some(out) = capture(&mut cmd, dir, "Uploading to Radius...", Some(config))? else {
        return Ok(None);
    };
    let failure =
        |message: &str| -> Error { format!("Failed to upload Radius artifact: {message}").into() };
    if !out.status.success() {
        return Err(failure(&out.stderr));
    }
    let (body, status) = out
        .stdout
        .rsplit_once('\n')
        .ok_or_else(|| failure("Missing HTTP status"))?;
    let response = json::parse(body).unwrap_or(json::JsonValue::Null);
    let url = response["artifact"]["canonical_url"].as_str();
    if let Some(url) = url.filter(|_| {
        status
            .parse::<u16>()
            .is_ok_and(|code| (200..300).contains(&code))
    }) {
        Ok(Some(format!("Share URL: {url}")))
    } else {
        Err(failure(response["error"].as_str().unwrap_or(status)))
    }
}

fn gist(agent: &Agent, dir: &Path, theme: Option<&str>) -> Result<Option<String>, Error> {
    let auth = crate::process_env::command("gh")
        .args(["auth", "status"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
    match auth {
        Ok(s) if s.success() => {}
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            return Err(
                "GitHub CLI (gh) is not installed. Install it from https://cli.github.com/".into(),
            );
        }
        _ => return Err("GitHub CLI is not logged in. Run 'gh auth login' first.".into()),
    }
    let file = dir.join("session.html");
    agent
        .export_html(
            Some(file.to_str().ok_or("Invalid temporary directory")?),
            theme,
        )
        .map_err(|e| format!("Failed to export session: {e}"))?;
    let mut cmd = crate::process_env::command("gh");
    cmd.args(["gist", "create", "--public=false"])
        .arg(file)
        .stdin(Stdio::null());
    let Some(out) = capture(&mut cmd, dir, "Creating gist...", None)? else {
        return Ok(None);
    };
    if !out.status.success() {
        return Err(format!(
            "Failed to create gist: {}",
            if out.stderr.is_empty() {
                "Unknown error"
            } else {
                &out.stderr
            }
        )
        .into());
    }
    let id = out
        .stdout
        .rsplit('/')
        .next()
        .filter(|s| !s.is_empty())
        .ok_or("Failed to parse gist ID from gh output")?;
    let viewer = std::env::var("PI_SHARE_VIEWER_URL")
        .ok()
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "https://pi.dev/session/".into());
    Ok(Some(format!(
        "Share URL: {viewer}#{id}\nGist: {}",
        out.stdout
    )))
}

pub(super) fn run(agent: &Agent, theme: Option<&str>, fullscreen: bool) -> Result<(), Error> {
    let dir = Directory::create("pi-share")?;
    let path = dir.0.join("session.jsonl");
    crate::export::branch_jsonl(
        agent.session.as_ref().ok_or("Missing session")?,
        path.to_str().ok_or("Invalid temporary directory")?,
        Some(agent.export_context()),
    )
    .map_err(|e| format!("Failed to export session: {e}"))?;
    let message = if let Some(token) = crate::connection::stored_token(
        "radius",
        &agent.prompt_resources.providers,
        Some(crate::extensions::oauth::Validity::require(300_000)),
        &Default::default(),
    )? {
        radius(&dir.0, &token)?
    } else {
        gist(agent, &dir.0, theme)?
    };
    drop(dir);
    let message = super::printable(message.as_deref().unwrap_or("Share cancelled"));
    // Fullscreen redraws the screen after this command; a notice survives that.
    if fullscreen {
        super::emit_notice(true, message);
    } else {
        println!("{message}");
    }
    Ok(())
}
