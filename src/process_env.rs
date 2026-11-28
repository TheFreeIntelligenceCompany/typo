//! Inherit Pi startup settings in child processes without changing the process environment.
use std::{
    env,
    ffi::{OsStr, OsString},
    process::Command,
    sync::OnceLock,
};

const CLI_IDENTITY: [(&str, &str); 2] = [("AI_AGENT", "pi"), ("PI_CODING_AGENT", "true")];

static OFFLINE: OnceLock<bool> = OnceLock::new();
static PROXY: OnceLock<String> = OnceLock::new();

pub(crate) fn offline_enabled() -> bool {
    OFFLINE
        .get()
        .copied()
        .unwrap_or_else(|| crate::resources::offline(false))
}

pub(crate) fn model_network_enabled() -> bool {
    !offline_enabled()
}

pub(crate) fn configure(args: &[String]) {
    let _ = OFFLINE.set(crate::resources::offline(
        args.iter().any(|arg| arg == "--offline"),
    ));
    if args.first().is_some_and(|arg| arg == "auth") {
        return;
    }

    if let Some(settings) = crate::resources::agent_dir()
        .ok()
        .and_then(|dir| crate::resources::config(&dir, "settings.json").ok())
        && let Some(proxy) = settings["httpProxy"]
            .as_str()
            .map(str::trim)
            .filter(|s| !s.is_empty())
    {
        let _ = PROXY.set(proxy.to_owned());
    }
}

pub(crate) fn var(name: &str) -> Option<OsString> {
    if let Some((_, value)) = CLI_IDENTITY.iter().find(|(key, _)| *key == name) {
        return Some(OsString::from(value));
    }
    env::var_os(name).or_else(|| match name {
        "HTTP_PROXY" | "HTTPS_PROXY" => PROXY.get().map(OsString::from),
        _ => None,
    })
}

pub(crate) fn command(program: impl AsRef<OsStr>) -> Command {
    let program = program.as_ref();
    let mut cmd = Command::new(program);
    cmd.envs(CLI_IDENTITY);
    if OFFLINE.get() == Some(&true) {
        cmd.env("PI_OFFLINE", "1").env("PI_SKIP_VERSION_CHECK", "1");
    }
    if let Some(proxy) = PROXY.get() {
        for key in ["HTTP_PROXY", "HTTPS_PROXY"] {
            if env::var_os(key).is_none() {
                cmd.env(key, proxy);
            }
        }
    }
    // curl only reads lowercase http_proxy. Native provider traffic follows
    // the same proxy precedence as the reference HTTP dispatcher.
    if std::path::Path::new(program)
        .file_name()
        .is_some_and(|name| name == "curl" || name == "curl.exe")
        && env::var_os("http_proxy").is_none()
        && let Some(http) = var("HTTP_PROXY")
    {
        cmd.env("http_proxy", http);
    }
    cmd
}
