//! `/panel`: one screen to see and control everything Typo is doing.
//!
//! - `source` is what it reads, `git` is the only slow part and has its own thread.
//! - `now`, `changes`, `schedule`, `mcp`, `skills` and `permissions` turn that into rows
//!   of plain data. Agents reuses the `/tasks` view.
//! - `view` draws rows and says where they can be clicked.
//! - This file owns the terminal: keys, mouse, dialogs, and running an [`Act`].
//!
//! Each row lists its own [`Action`]s, and the keys, the hints and the click areas all
//! come from that list. Actions that change the agent are ordinary slash commands: between
//! turns the caller runs them and opens the panel again, during a turn they are queued.

mod changes;
mod git;
mod mcp;
mod now;
pub(crate) mod open;
pub(crate) mod permissions;
pub(crate) mod schedule;
mod skills;
mod source;
pub(crate) mod view;

pub(crate) use source::{Cost, Source};
pub(crate) use open::{idle, kept, live, open_first, parse, tell_kept};

use crate::Error;
use crate::interactive::tasks;
use crate::modal::{self, Layout, Modal};
use crate::subagent::SubagentSnapshot;
use crate::terminal::{Key, Mode, Terminal};
use std::io::Write;
use std::time::{Duration, Instant};
use view::{Hit, Item, Line, Target, Tone};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Section {
    #[default]
    Now,
    Agents,
    Changes,
    Schedule,
    Mcp,
    Skills,
    Permissions,
}

impl Section {
    pub(crate) const ALL: [Self; 7] =
        [Self::Now, Self::Agents, Self::Changes, Self::Schedule, Self::Mcp, Self::Skills, Self::Permissions];

    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Now => "Now",
            Self::Agents => "Agents",
            Self::Changes => "Changes",
            Self::Schedule => "Schedule",
            Self::Mcp => "MCP",
            Self::Skills => "Skills",
            Self::Permissions => "Permissions",
        }
    }

    /// The name on a tab when the full names do not fit.
    pub(crate) fn short_name(self) -> &'static str {
        match self {
            Self::Schedule => "Sched",
            Self::Permissions => "Perms",
            other => other.name(),
        }
    }

    pub(crate) fn about(self) -> &'static str {
        match self {
            Self::Now => "What needs you and what is running",
            Self::Agents => "Watch, message and stop agents",
            Self::Changes => "Read, stage and commit changed files",
            Self::Schedule => "Prompts that run later",
            Self::Mcp => "MCP servers and their tools",
            Self::Skills => "Read and use skills",
            Self::Permissions => "What Typo may do without asking",
        }
    }

    pub(crate) fn from_arg(arg: &str) -> Option<Self> {
        let arg = arg.trim();
        if arg.is_empty() {
            return Some(Self::Now);
        }
        Self::ALL.into_iter().find(|s| s.name().eq_ignore_ascii_case(arg))
    }

    fn at(self, step: isize) -> Self {
        let n = Self::ALL.len() as isize;
        Self::ALL[(self as isize + step).rem_euclid(n) as usize]
    }
}

const USAGE: &str = "Usage: /panel [now|agents|changes|schedule|mcp|skills|permissions]";

/// What an action does.
#[derive(Clone, Debug)]
pub(crate) enum Act {
    /// Show the detail over the whole screen.
    Open,
    Go(Section, String),
    /// A slash command that changes the agent.
    Command(String),
    /// Go back to the chat with this in front of the draft.
    Draft(String),
    Answer,
    ClearGoal,
    StopShell(String),
    Loop(String, bool),
    DropLoop(String),
    Job(String, bool),
    DropJob(String),
    Stage(String, bool),
    AskCommit,
}

#[derive(Clone, Debug)]
pub(crate) struct Action {
    /// As written in the hint: `Enter`, `Space` or a letter.
    key: &'static str,
    label: String,
    act: Act,
    /// Title, body and the word for yes, when it must be confirmed.
    ask: Option<(String, String, &'static str)>,
}

impl Action {
    fn new(key: &'static str, label: &str, act: Act) -> Self {
        Self { key, label: label.to_owned(), act, ask: None }
    }
    fn open(label: &str) -> Self {
        Self::new("Enter", label, Act::Open)
    }
    fn go(label: &str, section: Section, id: &str) -> Self {
        Self::new("Enter", label, Act::Go(section, id.to_owned()))
    }
    fn ask(mut self, title: &str, body: &str, yes: &'static str) -> Self {
        self.ask = Some((title.to_owned(), body.to_owned(), yes));
        self
    }
    fn hint(&self) -> String {
        format!("{} {}", self.key, self.label)
    }
}

/// Everything a section may look at, read once per refresh.
struct Ctx<'a> {
    src: &'a Source,
    git: GitView,
    waiting: Vec<(u64, String)>,
    jobs: Result<Vec<crate::automation::Job>, String>,
    scheduler: bool,
}

struct GitView {
    status: Option<Result<git::Status, String>>,
    working: Option<&'static str>,
}

enum Dialog {
    Confirm { title: String, body: String, yes: &'static str, act: Act },
    /// `refused` says why the last try did not commit.
    Commit { text: String, refused: Option<String> },
}

/// How the panel was left.
pub(crate) enum Outcome {
    Close,
    /// Run this and open the panel again.
    Command(String),
    Draft(String),
    /// The turn it was opened in is over, or a scheduled prompt is due: let that happen
    /// and open the panel again after it.
    Leave,
}

/// The panel between two openings: it comes back where it was.
pub(crate) struct Panel {
    pub section: Section,
    picked: [String; Section::ALL.len()],
    index: usize,
    full: bool,
    scroll: usize,
    filter: String,
    filtering: bool,
    pub notice: Option<Line>,
    /// Commands chosen during a turn, to run when it ends.
    pub queued: Vec<String>,
    agents: tasks::BrowserState,
    dialog: Option<Dialog>,
}

/// Approval questions wait in line while the panel has the keyboard.
struct HoldQuestions;
impl HoldQuestions {
    fn start() -> Self {
        crate::permissions::hold_questions(true);
        Self
    }
}
impl Drop for HoldQuestions {
    fn drop(&mut self) {
        crate::permissions::hold_questions(false);
    }
}

impl Panel {
    pub(crate) fn new(section: Section, filter: tasks::TaskFilter) -> Self {
        Self {
            section,
            picked: Default::default(),
            index: 0,
            full: false,
            scroll: 0,
            filter: String::new(),
            filtering: false,
            notice: None,
            queued: Vec::new(),
            agents: tasks::BrowserState::new(filter),
            dialog: None,
        }
    }

    /// `fresh` gives newer facts when it can; it is asked while MCP servers are starting.
    pub(crate) fn run(&mut self, src: Source, fresh: &mut dyn FnMut() -> Option<Source>) -> Result<Outcome, Error> {
        let mut term = Terminal::open(Mode::TreeSelector)?;
        term.wheel(true)?;
        let held = HoldQuestions::start();
        let result = self.drive(&mut term, src, fresh);
        drop(held);
        modal::forget();
        term.wheel(false)?;
        result
    }

    fn drive(&mut self, term: &mut Terminal, mut src: Source, fresh: &mut dyn FnMut() -> Option<Source>) -> Result<Outcome, Error> {
        let git = git::Git::of(&src.cwd);
        let started = Instant::now();
        let scheduler = crate::automation::installed();
        self.agents.start(&src.subagents);
        // Permissions opens on the mode in use.
        let mode = &mut self.picked[Section::Permissions as usize];
        if mode.is_empty() && src.policy.broken.is_none() {
            src.policy.mode.as_str().clone_into(mode);
        }
        let (mut drawn, mut box_drawn) = (Vec::new(), Vec::new());
        let mut size = (0, 0);
        let mut read_at: Option<Instant> = None;
        let mut items: Vec<Item> = Vec::new();
        let mut detail: Vec<Line> = Vec::new();
        let mut empty: Vec<Line> = Vec::new();
        let mut status: Option<Line> = None;
        let mut waiting = 0;
        let (mut hits, mut max_scroll, mut space): (Vec<Hit>, usize, (usize, usize)) = Default::default();
        loop {
            if term.is_covered() {
                // An approval is on top; it owns the screen until it is answered.
                drawn.clear();
                box_drawn.clear();
                read_at = None;
                term.wait_key(Duration::from_millis(100))?;
                continue;
            }
            if src.must_leave() && !self.typing() {
                return Ok(Outcome::Leave);
            }
            term.refresh_dimensions();
            let resized = size != (term.width, term.height);
            size = (term.width, term.height);

            let stale = read_at.is_none_or(|at| at.elapsed() > Duration::from_millis(500));
            if stale {
                read_at = Some(Instant::now());
                if src.mcp.iter().any(|s| s.state == "starting")
                    && let Some(newer) = fresh()
                {
                    src = newer;
                    // Connecting may have printed a warning over the panel.
                    drawn.clear();
                }
                let src = &src;
                let ctx = Ctx {
                    src,
                    git: {
                        let mut state = git.state();
                        if let Some(notice) = state.notice.take() {
                            self.notice = Some(notice);
                        }
                        // A refused commit comes back with what was typed and why.
                        if self.section == Section::Changes && self.dialog.is_none()
                            && let Some(why) = state.refused.take()
                        {
                            self.dialog = Some(Dialog::Commit { text: state.draft.clone(), refused: Some(why) });
                        }
                        GitView { status: state.status.clone(), working: state.working }
                    },
                    waiting: crate::permissions::waiting_questions(),
                    jobs: if self.section == Section::Schedule { crate::automation::jobs().map_err(|e| e.to_string()) } else { Ok(Vec::new()) },
                    scheduler,
                };
                waiting = ctx.waiting.len();
                items = self.items(&ctx);
                self.follow(&items);
                empty = self.empty(&ctx);
                let id = items.get(self.index).map(|i| i.id.as_str());
                detail = match (self.section, id) {
                    (Section::Changes, Some(id)) => git.detail(id),
                    (_, Some(id)) => self.detail(&ctx, id),
                    _ => Vec::new(),
                };
                status = if self.section == Section::Changes { changes::notice(&ctx) } else { src.as_of().filter(|_| matches!(self.section, Section::Mcp | Section::Permissions)) };
                if matches!(self.section, Section::Now | Section::Changes) {
                    git.refresh(id.filter(|_| self.section == Section::Changes));
                }
            }

            let snap = src.subagents.snapshot();
            // Agents move all the time; the rest changes with a key or a new reading.
            let rows = (stale || resized || self.section == Section::Agents).then(|| {
                space = (size.0.saturating_sub(2), size.1.saturating_sub(view::CHROME));
                let mut body = if self.section == Section::Agents {
                    let tick = (started.elapsed().as_millis() / 120) as usize;
                    self.agents.body(&snap, space.0, space.1, tick)
                } else {
                    let list = view::List { items: &items, selected: self.index, detail: &detail, full: self.full, scroll: self.scroll, empty: &empty };
                    view::body(&list, space.0, space.1)
                };
                max_scroll = body.max_scroll;
                if self.section != Section::Agents {
                    body.keys = self.hints(&items, max_scroll);
                    self.scroll = self.scroll.min(max_scroll);
                }
                let typed = self.filtering.then(|| view::plain(format!("Find: {}\u{2588}", self.filter)));
                let found = (!self.filter.is_empty()).then(|| view::dim(format!("Showing \"{}\" · Esc shows all", self.filter)));
                let notice = typed.or(self.notice.clone()).or(found).or(status.clone());
                let rows;
                (rows, hits) = view::screen(self.section, waiting, body, notice.as_ref(), size.0, size.1);
                rows
            });

            let dialog = self.dialog_box(&snap, &git, Layout::of(term).width);
            // Behind a dialog the panel holds still, so the box never flickers.
            if let Some(rows) = rows
                && (dialog.is_none() || resized)
                && (rows != drawn || resized)
            {
                term.output.write_all(view::frame(&rows, size.0).as_bytes())?;
                term.output.flush()?;
                drawn = rows;
                box_drawn.clear();
                modal::forget();
            }
            if let Some(dialog) = &dialog
                && dialog.rows != box_drawn
            {
                dialog.draw(term)?;
                box_drawn.clone_from(&dialog.rows);
            }

            let Some(mut key) = term.wait_key(Duration::from_millis(100))? else { continue };
            if matches!(key, Key::Resize) {
                size = (0, 0);
                continue;
            }
            read_at = None;
            if let Some(dialog) = dialog {
                if let Key::Mouse(mouse) = key {
                    let hit = modal::hint_row(Layout::of(term)).and_then(|(y, x)| click(&view::hint_hits(&dialog.hint, y, x), mouse));
                    let Some(Target::Key(clicked)) = hit else { continue };
                    key = clicked;
                }
                self.dialog_key(term, &src, &git, &snap, key)?;
                if self.dialog.is_none() && !self.agents.asking() {
                    drawn.clear();
                    modal::forget();
                }
                continue;
            }
            if let Key::Mouse(mouse) = key {
                let list = hits.iter().any(|h| h.x.contains(&mouse.x) && matches!(h.target, Target::Row(_) | Target::Agent(tasks::Click::Entry(_))));
                match (mouse.wheel(), click(&hits, mouse)) {
                    // The wheel moves the pane under the pointer.
                    (Some(step), _) if list && mouse.y + 2 < size.1 && self.over_list(&hits, mouse) => {
                        let step = if step < 0 { Key::Up } else { Key::Down };
                        let edge = if step == Key::Up { self.at_top(&items) } else { self.at_end(&items, &snap) };
                        if edge {
                            continue;
                        }
                        key = step;
                    }
                    (Some(_), _) => {}
                    (None, Some(Target::Section(section))) => {
                        self.open(section, "");
                        continue;
                    }
                    (None, Some(Target::Row(i))) => {
                        if i != self.index {
                            self.select(&items, i);
                            continue;
                        }
                        key = Key::Enter;
                    }
                    (None, Some(Target::Agent(target))) => {
                        self.agents.click(&snap, target);
                        continue;
                    }
                    (None, Some(Target::Key(clicked))) => key = clicked,
                    (None, None) => continue,
                }
            }
            if let Some(outcome) = self.key(term, &src, &git, &items, &snap, key, waiting, max_scroll, space)? {
                return Ok(outcome);
            }
        }
    }

    /// Something half typed or half answered must not be lost.
    fn typing(&self) -> bool {
        self.dialog.is_some() || self.filtering || self.agents.asking()
    }

    fn items(&self, ctx: &Ctx) -> Vec<Item> {
        let mut items = match self.section {
            Section::Now => now::items(ctx),
            Section::Agents => Vec::new(),
            Section::Changes => changes::items(ctx),
            Section::Schedule => schedule::items(ctx),
            Section::Mcp => mcp::items(ctx),
            Section::Skills => skills::items(ctx),
            Section::Permissions => permissions::items(ctx),
        };
        for item in &mut items {
            if item.actions.iter().any(|a| matches!(&a.act, Act::Command(c) if self.queued.contains(c))) {
                item.note = (Tone::Warn, "when this turn ends".to_owned());
            }
        }
        if !self.filter.is_empty() {
            let wanted = self.filter.to_lowercase();
            items.retain(|i| i.title.to_lowercase().contains(&wanted) || i.note.1.to_lowercase().contains(&wanted));
        }
        items
    }

    fn detail(&self, ctx: &Ctx, id: &str) -> Vec<Line> {
        match self.section {
            Section::Now => now::detail(ctx, id),
            Section::Schedule => schedule::detail(ctx, id),
            Section::Mcp => mcp::detail(ctx, id),
            Section::Skills => skills::detail(ctx, id),
            Section::Permissions => permissions::detail(ctx, id),
            Section::Agents | Section::Changes => Vec::new(),
        }
    }

    fn empty(&self, ctx: &Ctx) -> Vec<Line> {
        if !self.filter.is_empty() {
            return vec![view::plain(format!("Nothing matches \"{}\".", self.filter))];
        }
        match self.section {
            Section::Changes => changes::empty(ctx),
            Section::Schedule => schedule::empty(),
            Section::Mcp => mcp::empty(ctx),
            Section::Skills => skills::empty(ctx),
            Section::Now | Section::Agents | Section::Permissions => Vec::new(),
        }
    }

    fn hints(&self, items: &[Item], max_scroll: usize) -> Vec<(String, u8)> {
        let mut keys: Vec<(String, u8)> = Vec::new();
        if self.full {
            if max_scroll > 0 {
                keys.push(("↑↓ scroll".into(), 4));
            }
        } else if items.len() > 1 {
            keys.push(("↑↓ move".into(), 5));
        }
        if let Some(item) = items.get(self.index) {
            keys.extend(item.actions.iter().filter(|a| !(self.full && matches!(a.act, Act::Open))).enumerate().map(|(i, a)| (a.hint(), i.min(3) as u8 + 1)));
        } else if self.section == Section::Schedule {
            keys.push(("N new".into(), 1));
        }
        if !self.full && (items.len() > 8 || !self.filter.is_empty()) {
            keys.push(("/ find".into(), 4));
        }
        if !self.full {
            keys.push(("1-7 section".into(), 6));
        }
        keys.push((if self.full || !self.filter.is_empty() { "Esc back" } else { "Esc close" }.into(), 0));
        keys
    }

    /// Keep the cursor on the same row, or on the same line when it left the list.
    fn follow(&mut self, items: &[Item]) {
        let picked = &mut self.picked[self.section as usize];
        match items.iter().position(|i| i.id == *picked) {
            Some(i) => self.index = i,
            None => {
                self.index = if picked.is_empty() { 0 } else { self.index.min(items.len().saturating_sub(1)) };
                // Its detail left with it.
                if !picked.is_empty() {
                    self.full = false;
                }
                *picked = items.get(self.index).map(|i| i.id.clone()).unwrap_or_default();
                self.scroll = 0;
            }
        }
    }

    fn select(&mut self, items: &[Item], index: usize) {
        self.index = index.min(items.len().saturating_sub(1));
        self.picked[self.section as usize] = items.get(self.index).map(|i| i.id.clone()).unwrap_or_default();
        self.scroll = 0;
        self.notice = None;
    }

    fn open(&mut self, section: Section, id: &str) {
        if section != self.section {
            self.index = 0;
        }
        self.section = section;
        if !id.is_empty() {
            id.clone_into(&mut self.picked[section as usize]);
        }
        self.full = false;
        self.scroll = 0;
        self.filter.clear();
        self.notice = None;
    }

    fn over_list(&self, hits: &[Hit], mouse: crate::terminal::Mouse) -> bool {
        // Stacked panes share columns, so the row counts too.
        let rows = hits.iter().filter(|h| matches!(h.target, Target::Row(_) | Target::Agent(tasks::Click::Entry(_))) && h.x.contains(&mouse.x));
        let (low, high) = rows.fold((usize::MAX, 0), |(a, b), h| (a.min(h.y), b.max(h.y)));
        !self.full && (low..=high).contains(&mouse.y)
    }

    fn at_top(&self, _items: &[Item]) -> bool {
        if self.section == Section::Agents { self.agents.selected == 0 } else { self.index == 0 }
    }

    fn at_end(&self, items: &[Item], snap: &SubagentSnapshot) -> bool {
        if self.section == Section::Agents {
            self.agents.selected + 1 >= tasks::visible_entries(snap, self.agents.filter).len()
        } else {
            self.index + 1 >= items.len()
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn key(
        &mut self,
        term: &mut Terminal,
        src: &Source,
        git: &git::Git,
        items: &[Item],
        snap: &SubagentSnapshot,
        key: Key,
        waiting: usize,
        max_scroll: usize,
        space: (usize, usize),
    ) -> Result<Option<Outcome>, Error> {
        if self.filtering {
            match key {
                Key::Enter | Key::Down | Key::Up => self.filtering = false,
                Key::Cancel | Key::Interrupt | Key::Eof => {
                    self.filtering = false;
                    self.filter.clear();
                }
                key => type_into(&mut self.filter, term, key)?,
            }
            return Ok(None);
        }
        let agents = self.section == Section::Agents;
        // Keys that mean the same in every section.
        match key {
            Key::Text('a' | 'A') if waiting > 0 => {
                crate::permissions::answer_next_question();
                return Ok(None);
            }
            Key::Text(c @ '1'..='7') => {
                self.open(Section::ALL[c as usize - '1' as usize], "");
                return Ok(None);
            }
            Key::Left | Key::Right | Key::Scope => {
                self.open(self.section.at(if key == Key::Left { -1 } else { 1 }), "");
                return Ok(None);
            }
            Key::Eof => return Ok(Some(Outcome::Close)),
            _ => {}
        }
        if agents {
            if matches!(key, Key::Text('n' | 'N')) && !self.agents.asking() && self.agents.offers_example(snap) {
                return Ok(Some(Outcome::Draft(format!("{} ", tasks::EXAMPLE))));
            }
            return Ok(self.agents.key(snap, key, space).then_some(Outcome::Close));
        }
        let page = space.1.saturating_sub(3).max(1);
        let at = self.scroll.min(max_scroll);
        let last = items.len().saturating_sub(1);
        match key {
            Key::Cancel | Key::Interrupt | Key::Text('q' | 'Q') => {
                self.notice = None;
                if self.full {
                    self.full = false;
                    self.scroll = 0;
                } else if !self.filter.is_empty() {
                    self.filter.clear();
                } else {
                    return Ok(Some(Outcome::Close));
                }
            }
            Key::Up | Key::Text('k') if self.full => self.scroll = at.saturating_sub(1),
            Key::Down | Key::Text('j') if self.full => self.scroll = (at + 1).min(max_scroll),
            Key::Up | Key::Text('k') => self.select(items, if self.index == 0 { last } else { self.index - 1 }),
            Key::Down | Key::Text('j') => self.select(items, if self.index >= last { 0 } else { self.index + 1 }),
            Key::PageUp => self.scroll = at.saturating_sub(page),
            Key::PageDown => self.scroll = (at + page).min(max_scroll),
            Key::Home if self.full => self.scroll = 0,
            Key::End if self.full => self.scroll = max_scroll,
            Key::Home => self.select(items, 0),
            Key::End => self.select(items, last),
            Key::Mouse(mouse) => match mouse.wheel() {
                Some(-1) => self.scroll = at.saturating_sub(3),
                Some(_) => self.scroll = (at + 3).min(max_scroll),
                None => {}
            },
            Key::Text('/') if !self.full => self.filtering = true,
            Key::Paste => {
                // Pasted text is never a row of commands.
                term.paste()?;
            }
            Key::Enter | Key::Text(_) => {
                let pressed = if let Key::Text(c) = key { Key::Text(c.to_ascii_lowercase()) } else { key };
                let action = items
                    .get(self.index)
                    .and_then(|i| i.actions.iter().find(|a| view::key_of(a.key) == Some(pressed)))
                    .cloned();
                match action {
                    Some(Action { ask: Some((title, body, yes)), act, .. }) => {
                        self.notice = None;
                        self.dialog = Some(Dialog::Confirm { title, body, yes, act });
                    }
                    Some(action) => return self.act(src, git, action.act),
                    None if pressed == Key::Text('n') && self.section == Section::Schedule => return self.act(src, git, Act::Draft("/loop ".into())),
                    None => {}
                }
            }
            _ => {}
        }
        Ok(None)
    }

    fn act(&mut self, src: &Source, git: &git::Git, act: Act) -> Result<Option<Outcome>, Error> {
        self.notice = None;
        let said = |result: Result<String, Error>| match result {
            Ok(text) => Some((Tone::Good, text)),
            Err(e) => Some((Tone::Bad, e.to_string())),
        };
        match act {
            Act::Open => {
                self.full = true;
                self.scroll = 0;
            }
            Act::Go(section, id) => self.open(section, &id),
            Act::Command(command) if src.busy() => {
                self.queued.retain(|c| *c != command);
                self.queued.push(command);
                self.notice = Some((Tone::Good, "Done when this turn ends.".to_owned()));
            }
            Act::Command(command) => return Ok(Some(Outcome::Command(command))),
            Act::Draft(text) => return Ok(Some(Outcome::Draft(text))),
            Act::Answer => crate::permissions::answer_next_question(),
            Act::ClearGoal => {
                crate::tasks_loop::cancel_goal(&src.todos, &src.goal);
                self.notice = Some((Tone::Good, "Goal cleared. Its task list is removed.".to_owned()));
            }
            Act::StopShell(id) => {
                let shells = crate::background_shells::manager();
                let name = shells.get(&id).map_or_else(|| id.clone(), |s| now::first(&s.command));
                self.notice = said(shells.stop(&id).map(|was| if was { format!("Stopped {name}.") } else { format!("{name} had already ended.") }));
            }
            Act::Loop(id, on) => {
                let result = src.crons.lock().unwrap().update(&id, None, None, Some(on), None, crate::session::millis());
                self.notice = said(result.map(|job| crate::automation::said_of(if on { "Resumed" } else { "Paused" }, &schedule::title(&job))));
            }
            Act::DropLoop(id) => {
                let mut crons = src.crons.lock().unwrap();
                let name = crons.list().iter().find(|j| j.id == id).map_or_else(|| id.clone(), schedule::title);
                let result = crons.delete(&id);
                drop(crons);
                self.notice = said(result.map(|_| crate::automation::said_of("Deleted", &name)));
            }
            Act::Job(id, on) => self.notice = said(crate::automation::set_enabled(&id, on)),
            Act::DropJob(id) => self.notice = said(crate::automation::remove(&id)),
            Act::Stage(path, on) => git.ask(git::Job::Stage(path, on)),
            Act::AskCommit if git.state().working.is_some() => {
                self.notice = Some((Tone::Warn, "The last commit is still running.".to_owned()));
            }
            Act::AskCommit => {
                let text = git.state().draft.clone();
                self.dialog = Some(Dialog::Commit { text, refused: None });
            }
        }
        Ok(None)
    }

    fn dialog_box(&self, snap: &SubagentSnapshot, git: &git::Git, width: usize) -> Option<Modal> {
        if self.section == Section::Agents {
            return self.agents.dialog_box(snap, width);
        }
        Some(match self.dialog.as_ref()? {
            Dialog::Confirm { title, body, yes, .. } => Modal {
                rows: modal::text(&crate::interactive::strip_ansi_and_controls(body, true), width, str::to_owned),
                hint: format!("Enter {yes}   Esc cancel"),
                tone: modal::Tone::Caution,
                ..Modal::new(crate::interactive::strip_ansi_and_controls(title, false))
            },
            Dialog::Commit { text, refused } => {
                let state = git.state();
                let (staged, all, names, branch) = match &state.status {
                    Some(Ok(s)) => {
                        let staged = s.files.iter().filter(|f| f.staged()).count();
                        let names: Vec<String> = s
                            .files
                            .iter()
                            .filter(|f| staged == 0 || f.staged())
                            .map(|f| crate::interactive::strip_ansi_and_controls(&f.path, false))
                            .collect();
                        (staged, s.files.len() + s.more, names, s.branch.split(" · ").next().unwrap_or("").to_owned())
                    }
                    _ => (0, 0, Vec::new(), String::new()),
                };
                let n = if staged > 0 { staged } else { all };
                let mut rows = modal::text(&format!("> {text}\u{2588}"), width, str::to_owned);
                rows.drain(..rows.len().saturating_sub(4));
                rows.push(String::new());
                if let Some(why) = refused {
                    rows.extend(modal::text(why, width, crate::canvas::warning));
                    rows.push(String::new());
                }
                rows.extend(names.iter().take(6).map(|name| crate::canvas::muted(&crate::session_picker::tail_ellipsis(name, width))));
                if n > 6 {
                    rows.push(crate::canvas::muted(&format!("and {} more", n - 6)));
                }
                let what = if staged > 0 { "" } else { "all " };
                Modal {
                    rows,
                    min_rows: 3,
                    hint: "Enter commit   Esc cancel".to_owned(),
                    ..Modal::new(format!("Commit {what}{n} {} on {branch}: what changed?", if n == 1 { "file" } else { "files" }))
                }
            }
        })
    }

    fn dialog_key(&mut self, term: &mut Terminal, src: &Source, git: &git::Git, snap: &SubagentSnapshot, key: Key) -> Result<(), Error> {
        if self.section == Section::Agents {
            return self.agents.dialog_key(term, &src.subagents, snap, key);
        }
        let Some(mut dialog) = self.dialog.take() else { return Ok(()) };
        if matches!(key, Key::Cancel | Key::Interrupt | Key::Eof) {
            if let Dialog::Commit { text, .. } = dialog {
                git.state().draft = text;
            }
            return Ok(());
        }
        match &mut dialog {
            Dialog::Confirm { act, .. } => match key {
                Key::Enter | Key::Text('y' | 'Y') => {
                    // Nothing that is confirmed leaves the panel.
                    self.act(src, git, act.clone())?;
                    return Ok(());
                }
                Key::Text('n' | 'N' | 'q' | 'Q') => return Ok(()),
                Key::Paste => {
                    term.paste()?;
                }
                _ => {}
            },
            Dialog::Commit { text, .. } => match key {
                Key::Enter if !text.trim().is_empty() => {
                    git.state().draft.clone_from(text);
                    git.state().working = Some("Committing…");
                    let staged_only = matches!(&git.state().status, Some(Ok(s)) if s.files.iter().any(git::File::staged));
                    git.ask(git::Job::Commit(text.trim().to_owned(), staged_only));
                    return Ok(());
                }
                key => type_into(text, term, key)?,
            },
        }
        self.dialog = Some(dialog);
        Ok(())
    }
}

/// Where a left click landed.
fn click(hits: &[Hit], mouse: crate::terminal::Mouse) -> Option<Target> {
    mouse.left_press().then(|| hits.iter().find(|h| h.y == mouse.y && h.x.contains(&mouse.x)).map(|h| h.target.clone()))?
}

/// A key in a one-line text field.
pub(crate) fn type_into(text: &mut String, term: &mut Terminal, key: Key) -> Result<(), Error> {
    match key {
        Key::Text(c) if !c.is_control() => text.push(c),
        Key::Paste => text.push_str(&crate::interactive::strip_ansi_and_controls(&term.paste()?.replace(['\r', '\n', '\t'], " "), false)),
        Key::Erase | Key::Delete => {
            text.pop();
        }
        Key::WordErase => {
            let kept = text.trim_end().rfind(' ').map_or(0, |i| i + 1);
            text.truncate(kept);
        }
        // Ctrl+U arrives as a tree filter key in this mode.
        Key::Clear | Key::TreeFilter(2) => text.clear(),
        _ => {}
    }
    Ok(())
}
