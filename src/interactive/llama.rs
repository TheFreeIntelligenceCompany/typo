//! Manage the configured llama.cpp router from the terminal.
use crate::{
    Error,
    llama::{self, Client},
    modal::{self, Layout, Modal},
    provider::Cancellation,
    resources,
    session_picker::ExtensionSelector,
    terminal::{Mode, Terminal},
};
use json::{JsonValue as Value, object};
use std::{thread, time::Duration};

fn choose(title: &str, description: &str, options: &[String]) -> Result<Option<usize>, Error> {
    let mut dialog = ExtensionSelector::open(
        object! {method:"select",title:title,description:description,options:options.to_vec()},
    )?;
    loop {
        if let Some(value) = dialog.poll()? {
            return Ok(value["value"]
                .as_str()
                .and_then(|s| options.iter().position(|o| o == s)));
        }
        thread::sleep(Duration::from_millis(15));
    }
}
/// A wait the user can leave with the cancel key: what it is about and how far it is.
fn progress_modal(term: &mut Terminal, title: &str, subject: &str, status: &str) -> Result<(), Error> {
    let w = Layout::of(term).width;
    let mut rows = modal::text(subject, w, crate::session_picker::plain);
    rows.extend(modal::text(status, w, crate::canvas::muted));
    let hint = format!("{} cancel", term.key_label(crate::terminal::Key::Cancel, "Esc"));
    Modal { rows, hint, ..Modal::new(title) }.draw(term)?;
    Ok(())
}
fn loaded(model: &Value) -> bool {
    matches!(
        model["status"]["value"].as_str(),
        Some("loaded" | "sleeping")
    )
}
fn unload(client: &Client, id: &str) -> Result<(), Error> {
    client.request("/models/unload", Some(&object! {model:id}))?;
    loop {
        if client
            .list(false)?
            .iter()
            .find(|m| m["id"] == id)
            .is_none_or(|m| m["status"]["value"] == "unloaded")
        {
            return Ok(());
        }
        thread::sleep(Duration::from_millis(100));
    }
}
fn load(
    client: &Client,
    id: &str,
    cancel: &Cancellation,
    mut progress: impl FnMut(String),
) -> Result<(), Error> {
    let watcher = llama::watch::open(client).ok();
    client.request("/models/load", Some(&object! {model:id}))?;
    while !cancel.aborted() {
        let current = client.list(false)?;
        let model = current.iter().find(|m| m["id"] == id);
        if model.is_some_and(|m| m["status"]["value"] == "loaded") {
            return Ok(());
        }
        if let Some(model) = model.filter(|m| m["status"]["failed"] == true) {
            return Err(if model["status"]["exit_code"].is_number() {
                format!("Model exited with code {}", model["status"]["exit_code"])
            } else {
                "Model failed to load".into()
            }
            .into());
        }
        while let Some(event) = watcher.as_ref().and_then(|w| w.poll()) {
            if event["model"] != id
                || !matches!(
                    event["event"].as_str(),
                    Some("model_status" | "status_change")
                )
            {
                continue;
            }
            let data = &event["data"];
            if data["status"] == "unloaded" {
                return Err("Model failed to load".into());
            }
            if data["status"] == "loaded" && model.is_none() {
                return Ok(());
            }
            let details = &data["progress"];
            if let Some(stage) = details["current"]
                .as_str()
                .or_else(|| details["stage"].as_str())
            {
                progress(format!("Loading {}", stage.replace('_', " ")));
            }
        }
        thread::sleep(Duration::from_millis(250));
    }
    Ok(())
}
fn load_with_progress(client: &Client, id: &str) -> Result<bool, Error> {
    let mut term = Terminal::open(Mode::Selector)?;
    let cancel = Cancellation::default();
    let (updates, rx) = std::sync::mpsc::channel();
    let mut message = "Starting…".to_owned();
    thread::scope(|scope| -> Result<bool, Error> {
        let worker = scope.spawn(|| {
            load(client, id, &cancel, |msg| {
                let _ = updates.send(msg);
            })
            .map_err(|e| e.to_string())
        });
        let wait = (|| -> Result<bool, Error> {
            let mut redraw = true;
            loop {
                if redraw {
                    progress_modal(&mut term, "Loading model", &super::printable(id), &super::printable(&message))?;
                    redraw = false;
                }
                if worker.is_finished() {
                    return Ok(true);
                }
                if term.summary_cancelled()? {
                    if choose("Stop loading?", id, &["Yes".into(), "No".into()])? == Some(0) {
                        return Ok(false);
                    }
                    redraw = true;
                }
                if let Ok(update) = rx.recv_timeout(Duration::from_millis(80)) {
                    redraw |= message != update;
                    message = update;
                }
            }
        })();
        if !matches!(wait, Ok(true)) {
            cancel.abort();
            worker.join().map_err(|_| "Model loader stopped")?.ok();
            let cleanup = client.request("/models/unload", Some(&object! {model:id}));
            wait?;
            cleanup?;
            return Ok(false);
        }
        worker.join().map_err(|_| "Model loader stopped")??;
        Ok(true)
    })
}
/// What happened goes into the transcript: printed, full screen would paint over it.
fn toggle(client: &Client, catalog: &[Value], model: &Value, fullscreen: bool) -> Result<(), Error> {
    let id = model["id"].as_str().ok_or("Missing model ID")?;
    if loaded(model) {
        if choose("Unload model?", id, &["Yes".into(), "No".into()])? == Some(0) {
            unload(client, id)?;
            super::emit_notice(fullscreen, format!("Unloaded {}", super::printable(id)));
        }
        return Ok(());
    }
    if model["status"]["value"] != "unloaded" {
        super::emit_notice(fullscreen, format!("{} is {}", super::printable(id), model["status"]["value"]));
        return Ok(());
    }
    let active: Vec<_> = catalog
        .iter()
        .filter(|m| loaded(m) && m["id"] != id)
        .filter_map(|m| m["id"].as_str())
        .collect();
    let replace = if active.is_empty() {
        false
    } else {
        let title = format!(
            "{} {} loaded",
            active.len(),
            if active.len() == 1 {
                "model is"
            } else {
                "models are"
            }
        );
        match choose(
            &title,
            "",
            &[
                "Unload all and load".into(),
                "Keep loaded and load".into(),
                "Cancel".into(),
            ],
        )? {
            Some(0) => true,
            Some(1) => false,
            _ => return Ok(()),
        }
    };
    let mut removed = Vec::new();
    let result = (|| -> Result<bool, Error> {
        if replace {
            for &id in &active {
                unload(client, id)?;
                removed.push(id);
            }
        }
        load_with_progress(client, id)
    })();
    if !matches!(result, Ok(true)) && !removed.is_empty() {
        super::emit_notice(fullscreen, "Restoring previously loaded models");
        for id in removed {
            let restored = load(client, id, &Cancellation::default(), |_| {});
            if result.is_ok() {
                restored?;
            }
        }
    }
    if result? {
        super::emit_notice(fullscreen, format!("Loaded {}", super::printable(id)));
    }
    Ok(())
}
pub(super) fn run(fullscreen: bool) -> Result<(), Error> {
    let dir = resources::agent_dir()?;
    let auth = resources::auth_config(&dir)?;
    let Some(client) = Client::with_stored_key(&auth[llama::ID])? else {
        super::emit_notice(fullscreen, "Configure llama.cpp with /login llama.cpp");
        return Ok(());
    };
    let mut search_cache = download::SearchCache::default();
    loop {
        let mut catalog = match client.list(false).and_then(|models| {
            client.refresh(&dir, &models)?;
            Ok(models)
        }) {
            Ok(models) => models,
            Err(e) => {
                if choose(
                    "llama.cpp unavailable",
                    &format!("{}\n{e}", client.url),
                    &["Retry".into(), "Close".into()],
                )? == Some(0)
                {
                    continue;
                }
                return Ok(());
            }
        };
        catalog.sort_by_cached_key(|m| {
            (
                m["status"]["value"] != "loaded",
                m["id"].to_string().to_lowercase(),
            )
        });
        let mut labels: Vec<_> = catalog
            .iter()
            .map(|m| {
                let id = m["id"].as_str().unwrap_or("");
                let status = m["status"]["value"].as_str().unwrap_or("");
                if loaded(m) {
                    let context = m["meta"]["n_ctx"]
                        .as_u64()
                        .or_else(|| m["meta"]["n_ctx_train"].as_u64());
                    let detail = context.map_or(String::new(), |n| {
                        format!(
                            " · {} context",
                            if n >= 1000 {
                                format!("{}k", (n + 500) / 1000)
                            } else {
                                n.to_string()
                            }
                        )
                    });
                    format!("{id}    loaded{detail}")
                } else if status == "unloaded" {
                    id.into()
                } else {
                    format!("{id}    {status}")
                }
            })
            .collect();
        labels.push("Download model…".into());
        let Some(index) = choose("llama.cpp models", &client.url, &labels)? else {
            return Ok(());
        };
        if let Some(model) = catalog.get(index) {
            if let Err(e) = toggle(&client, &catalog, model, fullscreen) {
                super::emit_notice(fullscreen, super::printable(&e.to_string()));
            }
        } else if let Err(e) = download::run(&client, &mut search_cache) {
            super::emit_notice(fullscreen, super::printable(&e.to_string()));
        }
    }
}
mod download;
