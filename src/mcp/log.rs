use json::JsonValue;
use std::{
    fs,
    io::{self, Write},
    path::Path,
};

pub(super) fn append(dir: &Path, server: &str, msg: &JsonValue) -> io::Result<()> {
    let params = &msg["params"];
    let level = params["level"].as_str().unwrap_or("info");
    let logger = params["logger"]
        .as_str()
        .filter(|s| !s.is_empty())
        .map(|s| format!(" {s}:"))
        .unwrap_or_default();
    let data = if params.is_object() {
        &params["data"]
    } else {
        params
    };
    let text = if !msg.has_key("params") || (params.is_object() && !params.has_key("data")) {
        "undefined".into()
    } else {
        data.as_str()
            .map(str::to_owned)
            .unwrap_or_else(|| data.dump())
    };
    let text = text.replace("\r\n", "\n").replace('\n', "\n    ");
    let now = crate::session::timestamp(crate::session::millis());
    let line = format!("{now} [{server}] {level}{logger} {text}\n");
    fs::create_dir_all(dir)?;
    let path = dir.join("mcp.log");
    if fs::metadata(&path).is_ok_and(|meta| meta.len() > 5 * 1024 * 1024) {
        fs::rename(&path, dir.join("mcp.log.1"))?;
    }
    let mut options = fs::OpenOptions::new();
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    options
        .create(true)
        .append(true)
        .open(path)?
        .write_all(line.as_bytes())
}
