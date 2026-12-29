//! Section 4: prompts that run later. `/loop` jobs end with the session; `typo cron`
//! jobs belong to this computer.

use super::view::{Item, Line, Tone, dim, head, plain};
use super::{Act, Action, Ctx};
use crate::automation;

fn switch(on: bool, act: impl Fn(bool) -> Act) -> Action {
    Action::new("Space", if on { "pause" } else { "resume" }, act(!on))
}

/// What a `/loop` job is called: its name, or the first line of its prompt.
pub(crate) fn title(job: &crate::tasks_loop::CronJob) -> String {
    job.name.clone().unwrap_or_else(|| super::now::first(&job.prompt))
}

pub(super) fn items(ctx: &Ctx) -> Vec<Item> {
    let now = crate::session::millis();
    let note = |on: bool, next: u64, raw: &str| {
        if on { (Tone::Good, format!("{} · {raw}", if next <= now { "due now".to_owned() } else { automation::relative(next, now) })) } else { (Tone::Dim, format!("paused · {raw}")) }
    };
    let mark = |on: bool| if on { (Tone::Good, "●") } else { (Tone::Dim, "○") };
    let delete = |act: Act, name: &str| Action::new("X", "delete", act).ask(&format!("Delete \"{name}\"?"), "It will not run again.", "delete");
    let mut items: Vec<Item> = ctx
        .src
        .crons
        .lock()
        .unwrap()
        .list()
        .into_iter()
        .map(|job| {
            let title = title(&job);
            Item {
                id: format!("loop:{}", job.id),
                group: "While this session is open".into(),
                mark: mark(job.enabled),
                note: note(job.enabled, job.next_fire_ms, &job.schedule_raw),
                actions: vec![
                    Action::open("open"),
                    switch(job.enabled, |on| Act::Loop(job.id.clone(), on)),
                    delete(Act::DropLoop(job.id.clone()), &title),
                ],
                title, meter: None
            }
        })
        .collect();
    match &ctx.jobs {
        Ok(jobs) => items.extend(jobs.iter().map(|job| {
            let failed = job.last.as_ref().is_some_and(|l| l.status != "ok");
            Item {
                id: format!("cron:{}", job.id),
                group: "Always, on this computer".into(),
                mark: if failed { (Tone::Bad, "!") } else { mark(job.enabled) },
                title: job.name.clone(),
                note: note(job.enabled, job.next_fire_ms, &job.schedule),
                actions: vec![
                    Action::open("open"),
                    switch(job.enabled, |on| Act::Job(job.id.clone(), on)),
                    delete(Act::DropJob(job.id.clone()), &job.name),
                ], meter: None
            }
        })),
        Err(e) => items.push(Item {
            id: "broken".into(),
            group: "Always, on this computer".into(),
            mark: (Tone::Bad, "!"),
            title: "Scheduled jobs can't be read".into(),
            note: (Tone::Bad, e.clone()),
            actions: vec![Action::open("open")], meter: None
        }),
    }
    items
}

pub(super) fn detail(ctx: &Ctx, id: &str) -> Vec<Line> {
    match id.split_once(':') {
        Some(("loop", id)) => {
            let jobs = ctx.src.crons.lock().unwrap().list();
            let Some(job) = jobs.into_iter().find(|j| j.id == id) else { return Vec::new() };
            vec![dim(format!("Schedule: {} · has run {}", job.schedule_raw, times(job.runs as u64))), plain(""), head("Prompt"), plain(job.prompt)]
        }
        Some(("cron", id)) => {
            let Some(job) = ctx.jobs.as_ref().ok().and_then(|jobs| jobs.iter().find(|j| j.id == id)) else { return Vec::new() };
            let mut lines = Vec::new();
            if !ctx.scheduler {
                lines.push((Tone::Warn, "The scheduler is not installed, so this will not run. In a terminal, run: typo cron install".to_owned()));
                lines.push(plain(""));
            }
            let mode = crate::permissions::PermissionMode::parse(&job.permission_mode).map_or("", crate::permissions::PermissionMode::name);
            lines.push(dim(format!("In {} · {mode}", crate::interactive::startup::display_path(&job.cwd))));
            lines.extend([plain(""), head("Prompt"), plain(job.prompt.clone()), plain("")]);
            if job.last.is_none() {
                lines.push(dim("It has not run yet."));
            } else {
                lines.push(head(format!("Last run: {}", automation::last_summary(job, crate::session::millis()))));
                let log = automation::latest_logs(id, 1).unwrap_or_else(|e| e.to_string());
                lines.extend(log.lines().map(plain));
            }
            lines
        }
        _ => ctx.jobs.as_ref().err().map(|e| vec![(Tone::Bad, e.clone())]).unwrap_or_default(),
    }
}

fn times(n: u64) -> String {
    if n == 1 { "once".into() } else { format!("{n} times") }
}

pub(super) fn empty() -> Vec<Line> {
    vec![
        plain("Nothing is scheduled."),
        plain(""),
        dim("Press N and say what should run and when. Typo sets it up."),
        plain(""),
        dim("Or do it yourself."),
        dim("In the chat, while this session is open:"),
        plain("  /loop 30m check the build and tell me if it broke"),
        dim("In a terminal, also when Typo is closed:"),
        plain("  typo cron add '0 9 * * 1-5' 'summarize new issues'"),
    ]
}
