//! Assemble one consented bug report for ZIP export or multipart upload.
mod archive;
mod metadata;
use crate::{
    Error,
    agent::Agent,
    provider::config_value,
    upload::{Directory, capture},
};
use json::{JsonValue as Value, object};
use std::{
    fs,
    path::{Path, PathBuf},
};
use url::Url;

pub(crate) struct Report {
    id: String,
    metadata: Value,
    crashes: Value,
    directory: Directory,
    files: Vec<(String, PathBuf)>,
}

pub(crate) fn upload_endpoint() -> Result<Url, Error> {
    let gateway = std::env::var("PI_RADIUS_GATEWAY")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| "https://radius.pi.dev".into());
    let gateway = gateway.trim().trim_end_matches('/');
    let url = if gateway.contains("://") {
        Url::parse(gateway)?
    } else {
        Url::parse(&format!("https://{gateway}"))?
    };
    if !matches!(url.scheme(), "http" | "https")
        || !url.username().is_empty()
        || url.password().is_some()
    {
        return Err("Invalid Radius gateway URL".into());
    }
    Ok(url.join("/v1/bug-reports")?)
}

impl Report {
    pub(crate) fn collect(
        agent: &Agent,
        hint: Option<&str>,
        include_session: bool,
        summary: Option<&str>,
    ) -> Result<Self, Error> {
        let id = crate::session::uuid()?;
        let directory = Directory::create("pi-bug-report")?;
        let (metadata, diagnostics) =
            metadata::collect(agent, &id, hint, include_session, summary.is_some())?;
        let mut files = Vec::new();
        for (name, data) in [
            ("report.json", &metadata),
            ("diagnostics.json", &diagnostics),
        ] {
            let path = directory.0.join(name);
            fs::write(&path, format!("{}\n", data.pretty(2)))?;
            files.push((name.into(), path));
        }
        if include_session {
            let name = "session.jsonl";
            let path = directory.0.join(name);
            crate::export::branch_jsonl(
                agent.session.as_ref().ok_or("Missing session")?,
                path.to_str().ok_or("Invalid temporary directory")?,
                Some(agent.export_context()),
            )?;
            files.push((name.into(), path));
        }
        if let Some(summary) = summary {
            let name = "summary.md";
            let path = directory.0.join(name);
            fs::write(
                &path,
                if summary.ends_with('\n') {
                    summary.to_owned()
                } else {
                    format!("{summary}\n")
                },
            )?;
            files.push((name.into(), path));
        }
        Ok(Self {
            id,
            metadata,
            crashes: diagnostics["crashes"].clone(),
            directory,
            files,
        })
    }
    pub(crate) fn id(&self) -> &str {
        &self.id
    }
    pub(crate) fn write_zip(&self) -> Result<PathBuf, Error> {
        let path = std::env::current_dir()?.join(format!("pi-bug-report-{}.zip", self.id));
        archive::write(&path, &self.files)?;
        Ok(path)
    }
    pub(crate) fn upload(&self, agent: &Agent) -> Result<Option<String>, Error> {
        let url = upload_endpoint()?;
        let token = crate::connection::stored_token(
            "radius",
            &agent.prompt_resources.providers,
            Some(crate::extensions::oauth::Validity::require(300_000)),
            &Default::default(),
        )?;
        let config = if let Some(token) = token {
            if token.chars().any(char::is_control) {
                return Err("Invalid Radius authorization header".into());
            }
            format!(
                "header = {}\n",
                config_value(&format!("Authorization: Bearer {token}"))
            )
        } else {
            String::new()
        };
        let mut curl = crate::process_env::command("curl");
        curl.current_dir(&self.directory.0).args([
            "--disable",
            "--silent",
            "--show-error",
            "--globoff",
            "--config",
            "-",
            "--write-out",
            "\n%{http_code}",
        ]);
        for (name, _) in &self.files {
            let mime = match name.as_str() {
                "session.jsonl" => "application/x-ndjson",
                "summary.md" => "text/markdown",
                _ => "application/json",
            };
            curl.arg("--form")
                .arg(format!("{name}=@{name};type={mime}"));
        }
        curl.arg(url.as_str());
        let Some(reply) = capture(
            &mut curl,
            &self.directory.0,
            "Uploading bug report...",
            Some(config),
        )?
        else {
            return Ok(None);
        };
        if !reply.status.success() {
            return Err(format!("Bug report upload failed: {}", reply.stderr).into());
        }
        let (body, status) = reply
            .stdout
            .rsplit_once('\n')
            .ok_or("Missing bug report HTTP status")?;
        let response = json::parse(body).unwrap_or(Value::Null);
        if status
            .parse::<u16>()
            .is_ok_and(|code| (200..300).contains(&code))
            && response["ok"] == true
            && let Some(id) = response["bug_report"]["id"].as_str()
        {
            return Ok(Some(id.to_owned()));
        }
        Err(format!(
            "Bug report upload failed: {}",
            response["description"]
                .as_str()
                .or(response["error"].as_str())
                .unwrap_or(status)
        )
        .into())
    }
    pub(crate) fn record(&self, agent: &mut Agent, path: Option<&Path>) -> Result<(), Error> {
        let mut data = object! {id:self.id.as_str(),createdAt:self.metadata["createdAt"].clone(),hint:self.metadata["hint"].clone(),sessionIncluded:self.metadata["session"]["included"].clone(),summaryIncluded:self.metadata["session"]["summaryIncluded"].clone(),delivery:if path.is_some(){"zip"}else{"upload"}};
        if let Some(path) = path {
            data["path"] = path.to_string_lossy().as_ref().into();
        }
        agent
            .session
            .as_mut()
            .ok_or("Missing session")?
            .append_entry(object! {type:"custom",customType:"pi.bug-report",data:data})?;
        if !self.crashes.is_empty() {
            let dir = crate::resources::agent_dir()?;
            crate::resources::update_json_if(
                &dir,
                "crashes.json",
                || crate::resources::config(&dir, "crashes.json"),
                |current| {
                    let remaining: Vec<_> = current
                        .members()
                        .filter(|crash| {
                            let mut record = (*crash).clone();
                            record.remove("notified");
                            !self.crashes.members().any(|reported| reported == &record)
                        })
                        .cloned()
                        .collect();
                    if current.len() == remaining.len() {
                        return Ok(false);
                    }
                    *current = remaining.into();
                    Ok(true)
                },
            )?;
        }
        Ok(())
    }
}
