//! Search GGUF repositories and ask the configured llama.cpp router to download a model.
mod hub;
use crate::{
    Error,
    llama::{Client, watch},
    modal::{self, Layout, Modal},
    session_picker,
    terminal::{Key, Mode, Terminal},
};
use hub::{Hub, Model};
use json::{JsonValue as Value, object};
use std::{
    collections::HashMap,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    time::{Duration, Instant},
};

struct Stop(Arc<AtomicBool>);
impl Stop {
    fn new() -> Self {
        Self(Default::default())
    }
}
impl Drop for Stop {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Release)
    }
}
fn line(value: &str) -> String {
    value.chars().filter(|c| !c.is_control()).collect()
}
fn direct(q: &str) -> bool {
    let Some((owner, rest)) = q.split_once('/') else {
        return false;
    };
    let mut parts = rest.split(':');
    !owner.is_empty()
        && !q.chars().any(char::is_whitespace)
        && parts.next().is_some_and(|p| !p.is_empty())
        && parts.next().is_none_or(|p| !p.is_empty())
        && parts.next().is_none()
}
/// What Enter picks: a typed `owner/repository`, unless the arrows chose a row.
fn picked(q: &str, moved: bool, row: Option<&str>) -> Option<String> {
    if direct(q) && !(moved && row.is_some()) {
        return Some(q.to_owned());
    }
    row.map(str::to_owned)
}
#[derive(Default)]
pub(super) struct SearchCache(HashMap<String, Vec<Model>>);

fn compact_count(value: u64) -> String {
    let (unit, scale, precision) = match value {
        10_000_000.. => ("M", 1_000_000., 0),
        1_000_000.. => ("M", 1_000_000., 1),
        100_000.. => ("k", 1_000., 0),
        1_000.. => ("k", 1_000., 1),
        _ => return value.to_string(),
    };
    format!("{:.*}{unit}", precision, value as f64 / scale)
}

fn search(hub: &Hub, cache: &mut SearchCache) -> Result<Option<String>, Error> {
    let mut terminal = Terminal::open(Mode::Selector)?;
    let mut query = String::new();
    let mut choice = 0;
    // Up or Down was used since the query or the results last changed.
    let mut moved = false;
    let mut status = "Type at least 2 characters".to_string();
    let mut results: Vec<Model> = Vec::new();
    let (tx, rx) = mpsc::channel::<(String, Result<Vec<Model>, String>)>();
    let mut stop = None;
    let mut deadline = None;
    let mut repaint = true;
    loop {
        let q = query.trim();
        if deadline.is_some_and(|t| Instant::now() >= t) {
            deadline = None;
            let guard = Stop::new();
            let cancelled = guard.0.clone();
            stop = Some(guard);
            let hub = hub.clone();
            let input = q.to_owned();
            let tx = tx.clone();
            std::thread::Builder::new()
                .name("huggingface-search".into())
                .spawn(move || {
                    let result = hub
                        .search(&input, || cancelled.load(Ordering::Acquire))
                        .map_err(|e| e.to_string());
                    if !cancelled.load(Ordering::Acquire) {
                        let _ = tx.send((input, result));
                    }
                })?;
        }
        while let Ok((input, result)) = rx.try_recv() {
            if input != q {
                continue;
            }
            repaint = true;
            choice = 0;
            moved = false;
            match result {
                Ok(list) => {
                    status = if list.is_empty() {
                        "No GGUF models found".into()
                    } else {
                        String::new()
                    };
                    results = list;
                    cache.0.insert(q.to_lowercase(), results.clone());
                }
                Err(e) => {
                    results.clear();
                    status = e;
                }
            }
        }
        let words = crate::fuzzy::tokens(&q);
        let visible: Vec<_> = results
            .iter()
            .filter(|m| crate::fuzzy::score_tokens(&m.id.to_lowercase(), &words).is_some())
            .collect();
        choice = choice.min(visible.len().saturating_sub(1));
        if repaint {
            let layout = Layout::of(&terminal);
            let w = layout.width;
            let mut screen = Modal {
                title: "Download a model from Hugging Face".into(),
                counter: if visible.is_empty() { String::new() } else { format!("({}/{})", choice + 1, visible.len()) },
                rows: vec![modal::search(&query, w)],
                min_rows: layout.rows,
                hint: terminal.selection_hint("select", true),
                ..Modal::default()
            };
            if layout.rows >= 8 {
                screen.rows.insert(0, crate::canvas::muted("Model name or owner/repository[:quant]"));
            }
            let rows = layout.rows.saturating_sub(screen.rows.len()).clamp(1, 10);
            let start = choice
                .saturating_sub(rows / 2)
                .min(visible.len().saturating_sub(rows));
            for (i, m) in visible.iter().enumerate().skip(start).take(rows) {
                screen.rows.push(modal::choice(
                    &format!("{}  {} downloads", line(&m.id), compact_count(m.downloads)),
                    choice == i,
                    w,
                ));
            }
            if !status.is_empty() && (visible.is_empty() || status == "Searching Hugging Face…") {
                screen.rows.extend(modal::text(&line(&status), w, crate::canvas::muted));
            }
            screen.draw(&mut terminal)?;
            repaint = false;
        }
        let Some(key) = terminal.wait_key(Duration::from_millis(50))? else {
            continue;
        };
        repaint = true;
        match key {
            Key::Cancel | Key::Interrupt | Key::Eof => return Ok(None),
            Key::Enter => {
                if let Some(model) = picked(q, moved, visible.get(choice).map(|m| m.id.as_str())) {
                    return Ok(Some(model));
                }
                continue;
            }
            Key::Up if !visible.is_empty() => {
                choice = (choice + visible.len() - 1) % visible.len();
                moved = true;
                continue;
            }
            Key::Down if !visible.is_empty() => {
                choice = (choice + 1) % visible.len();
                moved = true;
                continue;
            }
            Key::Text(c) => query.push(c),
            Key::Paste => query.push_str(&line(&terminal.paste()?)),
            Key::Erase => {
                query.pop();
            }
            Key::Clear => query.clear(),
            Key::WordErase => {
                let new = query.trim_end().rfind(char::is_whitespace).unwrap_or(0);
                query.truncate(new);
            }
            _ => continue,
        }
        drop(stop.take());
        deadline = None;
        choice = 0;
        moved = false;
        let q = query.trim();
        if q.chars().count() < 2 {
            status = "Type at least 2 characters".into();
        } else if let Some(cached) = cache.0.get(&q.to_lowercase()) {
            results = cached.clone();
            status = if results.is_empty() {
                "No GGUF models found".into()
            } else {
                String::new()
            };
        } else {
            status = "Searching Hugging Face…".into();
            deadline = Some(Instant::now() + Duration::from_millis(500));
        }
    }
}
fn bytes(n: u64) -> String {
    if n < 1024 {
        return format!("{n} B");
    }
    let mut value = n as f64 / 1024.;
    let mut units = ["KiB", "MiB", "GiB", "TiB"].into_iter();
    let mut unit = units.next().unwrap();
    for next in units {
        if value < 1024. {
            break;
        }
        value /= 1024.;
        unit = next;
    }
    if value >= 10. {
        format!("{value:.1} {unit}")
    } else {
        format!("{value:.2} {unit}")
    }
}
fn progress(data: &Value) -> Option<String> {
    let files = if data["progress"].is_object() {
        &data["progress"]
    } else {
        data
    };
    let (done, total) = files
        .entries()
        .filter_map(|(_, f)| Some((f["done"].as_u64()?, f["total"].as_u64()?)))
        .fold((0u64, 0u64), |(d, t), (n, m)| {
            (d.saturating_add(n), t.saturating_add(m))
        });
    (total > 0).then(|| {
        format!(
            "{} / {} ({:.0}%)",
            bytes(done),
            bytes(total),
            100. * (done as f64) / (total as f64)
        )
    })
}
enum Update {
    Status(String),
    Done(Result<(), String>),
}
fn download(
    client: &Client,
    id: &str,
    cancel: &AtomicBool,
    tx: &mpsc::Sender<Update>,
) -> Result<(), Error> {
    let watcher = watch::open(client).ok();
    client.request("/models", Some(&object! {model:id}))?;
    let mut finished = false;
    let mut saw_downloading = false;
    let mut polls = 0;
    let mut next = Instant::now();
    while !cancel.load(Ordering::Acquire) {
        while let Some(event) = watcher.as_ref().and_then(watch::Watcher::poll) {
            if event["model"] != id {
                continue;
            }
            match event["event"].as_str() {
                Some("download_finished") => finished = true,
                Some("download_failed") => {
                    return Err(event["data"]["error"]["message"]
                        .as_str()
                        .or(event["data"]["message"].as_str())
                        .or(event["data"]["error"].as_str())
                        .unwrap_or("Download failed")
                        .to_owned()
                        .into());
                }
                Some("download_progress") => {
                    saw_downloading = true;
                    if let Some(p) = progress(&event["data"]) {
                        let _ = tx.send(Update::Status(p));
                    }
                }
                _ => {}
            }
        }
        if Instant::now() >= next {
            let entries = client.list(false)?;
            polls += 1;
            let entry = entries.iter().find(|m| m["id"] == id);
            if let Some(m) = entry.filter(|m| m["status"]["value"] == "downloading") {
                saw_downloading = true;
                if let Some(p) = progress(&m["status"]["progress"]) {
                    let _ = tx.send(Update::Status(p));
                }
            } else if finished || (entry.is_some() && (saw_downloading || polls >= 2)) {
                client.list(true)?;
                return Ok(());
            }
            next = Instant::now() + Duration::from_millis(500);
        }
        std::thread::sleep(Duration::from_millis(30));
    }
    Ok(())
}
fn wait(client: &Client, id: &str) -> Result<bool, Error> {
    let mut terminal = Terminal::open(Mode::Selector)?;
    let guard = Stop::new();
    let cancelled = guard.0.clone();
    let (tx, rx) = mpsc::channel();
    let remote = client.clone();
    let model = id.to_owned();
    let task = std::thread::Builder::new()
        .name("llama-download".into())
        .spawn(move || {
            let result = download(&remote, &model, &cancelled, &tx).map_err(|e| e.to_string());
            let _ = tx.send(Update::Done(result));
        })?;
    let mut status = Some("Starting…".to_owned());
    loop {
        while let Ok(event) = rx.try_recv() {
            match event {
                Update::Status(s) => status = Some(s),
                Update::Done(result) => {
                    result?;
                    return Ok(true);
                }
            }
        }
        if let Some(s) = status.take() {
            super::progress_modal(&mut terminal, "Downloading model", &line(id), &line(&s))?;
        }
        if let Some(Key::Cancel | Key::Interrupt | Key::Eof) =
            terminal.wait_key(Duration::from_millis(50))?
        {
            if session_picker::confirm(&format!("Stop download? {}", line(id)))? {
                guard.0.store(true, Ordering::Release);
                // Finish the initial POST before cancelling it at the router.
                let _ = task.join();
                client.request("/models/unload", Some(&object! {model:id}))?;
                return Ok(false);
            }
            status = Some("Downloading model".into());
        }
    }
}
pub(super) fn run(client: &Client, cache: &mut SearchCache) -> Result<(), Error> {
    let hub = Hub::new();
    let Some(selected) = search(&hub, cache)? else {
        return Ok(());
    };
    let (repo, quant) = selected
        .split_once(':')
        .map_or((selected.as_str(), None), |(r, q)| (r, Some(q)));
    // The request blocks and cannot be cancelled, so the box offers no key.
    let mut terminal = Terminal::open(Mode::Selector)?;
    let w = Layout::of(&terminal).width;
    Modal {
        rows: modal::text(&line(repo), w, crate::canvas::muted),
        hint: "Please wait…".into(),
        ..Modal::new("Loading model details")
    }
    .draw(&mut terminal)?;
    let details = hub.details(repo)?;
    drop(terminal);
    if let Some(gated) = details.gated {
        let approval = if gated == "manual" {
            "Manual approval is required"
        } else {
            "Accept the access terms"
        };
        let note = format!(
            "{}\n{approval} at https://huggingface.co/{}\nThe llama.cpp server needs HF_TOKEN with access.",
            line(&details.id),
            line(&details.id)
        );
        if super::choose("Hugging Face access required", &note, &["Continue".into(), "Back".into()])?
            != Some(0)
        {
            return Ok(());
        }
    }
    let quant = if quant.is_none() && !details.quants.is_empty() {
        let labels: Vec<_> = details
            .quants
            .iter()
            .map(|(name, size)| {
                let mut parts = vec![name.clone()];
                if let Some(size) = size {
                    parts.push(bytes(*size));
                }
                if name == "Q4_K_M" {
                    parts.push("recommended".into());
                }
                parts.join(" · ")
            })
            .collect();
        let Some(i) = session_picker::select_provider(
            &format!("Select quantization\r\n{}", line(&details.id)),
            &labels,
            "",
        )?
        else {
            return Ok(());
        };
        Some(details.quants[i].0.as_str())
    } else {
        quant
    };
    let model = quant
        .map(|q| format!("{}:{q}", details.id))
        .unwrap_or(details.id);
    if wait(client, &model)? {
        println!("Downloaded {}", line(&model));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::picked;

    #[test]
    fn enter_prefers_a_row_chosen_with_the_arrows_over_the_typed_name() {
        let row = Some("lab/other-GGUF");
        assert_eq!(picked("lab/otter", false, row).as_deref(), Some("lab/otter"));
        assert_eq!(picked("lab/otter", true, row).as_deref(), row);
        assert_eq!(picked("lab/otter", true, None).as_deref(), Some("lab/otter"));
        assert_eq!(picked("otter", false, row).as_deref(), row);
        assert_eq!(picked("otter", false, None), None);
    }
}
