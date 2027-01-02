//! Claude's accounts on `/provider`: use, sign in, rename, add and remove. Typo lends the
//! terminal to the unmodified `claude auth login` and asks `claude auth status` afterwards; it
//! never reads, copies or stores a Claude credential.
use crate::accounts::{self, Accounts, Entry};
use crate::claude_code::{self, PROVIDER};
use crate::terminal::{Key, Mode, Terminal};
use crate::Error;
use std::path::{Path, PathBuf};

/// What Enter on an account does next.
pub(super) enum Then {
    Nothing,
    Model,
    Payer,
}

const NEW: &str = "Sign in to a new one";

/// One change of the saved accounts, applied to what the file holds now, under its lock.
fn change<T>(dir: &Path, apply: impl FnOnce(&mut Accounts) -> Result<T, Error>) -> Result<T, Error> {
    accounts::change(dir, PROVIDER, apply)
}

fn gone() -> Error {
    "That Claude account is no longer saved.".into()
}

/// The menu's lines: the account's entries, then what pays; with one account and the question
/// on what pays not answered yet, that question comes first, as before there were accounts.
fn ordered(entries: &[Entry], payer: &[&'static str], unanswered: bool, single: bool) -> Vec<(String, Option<Entry>)> {
    let own = entries.iter().map(|e| (e.label().to_owned(), Some(*e)));
    let pays = payer.iter().map(|p| ((*p).to_owned(), None));
    if unanswered && single { pays.chain(own).collect() } else { own.chain(pays).collect() }
}

/// The menu of account `id`. `payer` are today's entries about what pays; `unanswered`: the
/// question on what pays waits for an answer.
pub(super) fn menu(fullscreen: bool, id: Option<&str>, has_models: bool, payer: &[&'static str], unanswered: bool) -> Result<(Then, Option<String>), Error> {
    let dir = crate::resources::agent_dir()?;
    // A damaged accounts.json is said here, before anything is offered.
    let all = accounts::try_load(&dir, PROVIDER, accounts::FIRST_NAME)?;
    let id = id.filter(|id| all.list.iter().any(|a| &a.id == id)).unwrap_or(&all.active).to_owned();
    let status = claude_code::status_of(&id);
    let entries = accounts::menu(&all, &id, status.as_ref().map(|s| s.signed_in), has_models);
    let lines = ordered(&entries, payer, unanswered, all.list.len() == 1);
    let labels: Vec<String> = lines.iter().map(|(label, _)| label.clone()).collect();
    let name = accounts::label("Claude", &all, &id);
    let words = status.as_ref().map(accounts::Status::words).filter(|w| !w.is_empty());
    let title = match words {
        Some(words) => format!("{name}\n{}", capitalised(&words)),
        None => name.clone(),
    };
    let _esc = crate::modal::esc_says("back");
    let Some(picked) = crate::session_picker::select_provider(&title, &labels, "")? else { return Ok((Then::Nothing, None)) };
    let Some(entry) = lines.get(picked).and_then(|(_, entry)| *entry) else { return Ok((Then::Payer, None)) };
    let account = all.list.iter().find(|a| a.id == id).cloned().unwrap_or_else(|| all.in_use().clone());
    let note = match entry {
        Entry::Model => return Ok((Then::Model, None)),
        Entry::Use => {
            change(&dir, |now| if now.choose(&id) { Ok(()) } else { Err(gone()) })?;
            claude_code::read_limits_soon();
            Some(format!("{name} is used from your next message."))
        }
        Entry::SignIn => {
            let (good, words) = sign_in(account.dir.as_deref(), &account.id).said(&name);
            if !good {
                super::super::emit_notice(fullscreen, crate::canvas::warning(&words));
                return Ok((Then::Nothing, Some(words)));
            }
            Some(words)
        }
        Entry::Rename => match ask_name(&format!("Rename {name}"), &account.name)? {
            Some(new) => {
                let now = change(&dir, |now| if now.rename(&id, &new) { Ok(now.clone()) } else { Err(gone()) })?;
                Some(format!("Renamed to {}.", accounts::label("Claude", &now, &id)))
            }
            None => None,
        },
        Entry::Add => match add(&dir, &all)? {
            Some((false, words)) => {
                super::super::emit_notice(fullscreen, crate::canvas::warning(&words));
                return Ok((Then::Nothing, Some(words)));
            }
            other => other.map(|(_, words)| words),
        },
        Entry::Remove => remove(&dir, &all, &id)?,
    };
    if let Some(note) = &note {
        super::super::emit_notice(fullscreen, crate::canvas::success(note));
    }
    Ok((Then::Nothing, note))
}

fn capitalised(text: &str) -> String {
    let mut chars = text.chars();
    chars.next().map(|c| c.to_uppercase().chain(chars).collect()).unwrap_or_default()
}

pub(super) fn ask_name(title: &str, prefill: &str) -> Result<Option<String>, Error> {
    // A text field: Ctrl+U, Ctrl+A and the other editing keys work as in Typo's other fields
    // (in the tree's mode they would filter the tree).
    let mut term = Terminal::open(Mode::DialogInput)?;
    let head: [crate::session_picker::HeadRow; 1] = [(crate::canvas::bold_accent, title.to_owned())];
    let hint = format!("{} save   {} cancel", term.key_label(Key::Enter, "Enter"), term.key_label(Key::Cancel, "Esc"));
    let typed = crate::session_picker::line_input(&mut term, &head, "› ", &hint, prefill, false)?;
    Ok(typed.map(|name| accounts::clean_name(&name)).filter(|name| !name.is_empty()))
}

/// How a sign-in ended: told apart, so that only a real sign-in is shown as one.
#[derive(Debug, PartialEq)]
enum Login {
    SignedIn,
    /// `claude auth login` ended well, but Claude Code says the folder is not signed in.
    NotSignedIn,
    /// Ctrl+C or Esc ended it.
    Cancelled,
    /// It could not run or ended with an error; the words are safe to show.
    Failed(String),
}

impl Login {
    /// From how `claude auth login` ended and what `claude auth status` says afterwards.
    fn of(code: Option<i32>, by_signal: bool, signed_in: bool) -> Self {
        match (signed_in, code) {
            (true, _) => Login::SignedIn,
            // 130 is how a program says Ctrl+C ended it.
            (false, Some(130)) => Login::Cancelled,
            (false, None) if by_signal => Login::Cancelled,
            (false, Some(0)) => Login::NotSignedIn,
            (false, Some(code)) => Login::Failed(format!("claude auth login ended with code {code}.")),
            (false, None) => Login::Failed("claude auth login ended unexpectedly.".to_owned()),
        }
    }

    /// The note after a sign-in of `name`, and whether it is good news.
    fn said(&self, name: &str) -> (bool, String) {
        match self {
            Login::SignedIn => (true, format!("{name} is signed in.")),
            Login::NotSignedIn => (false, format!("{name} is not signed in.")),
            Login::Cancelled => (false, format!("The sign-in to {name} was cancelled.")),
            Login::Failed(why) => (false, format!("The sign-in to {name} failed: {}", crate::interactive::strip_ansi_and_controls(why, false))),
        }
    }
}

/// Lends the terminal to `claude auth login` in the account's folder, then asks `claude auth
/// status`. Ctrl+C ends the sign-in, not Typo, and the terminal is Typo's again afterwards.
fn sign_in(config: Option<&Path>, id: &str) -> Login {
    let mut command = match claude_code::auth_command(config, "login") {
        Ok(command) => command,
        Err(error) => return Login::Failed(error.to_string()),
    };
    let ran = match Terminal::open(Mode::TreeSelector) {
        // `term` is dropped, and with it the terminal given back, also when it failed.
        Ok(mut term) => term.foreground(|| crate::editor::sparing_typo(|| command.status())),
        Err(error) => return Login::Failed(error.to_string()),
    };
    claude_code::forget_status(id);
    let status = match ran {
        Ok(Ok(status)) => status,
        Ok(Err(error)) => return Login::Failed(error.to_string()),
        Err(error) => return Login::Failed(error.to_string()),
    };
    #[cfg(unix)]
    let by_signal = std::os::unix::process::ExitStatusExt::signal(&status).is_some();
    #[cfg(not(unix))]
    let by_signal = false;
    let signed_in = claude_code::account_status(config, false).is_ok_and(|s| s.signed_in);
    Login::of(status.code(), by_signal, signed_in)
}

/// `claude auth status` of several folders in the background, at most [`AT_ONCE`] at a time;
/// each answer comes back by its index as it arrives (`None` where there was none). Dropping it
/// stops what still runs, with everything it started, and waits for its workers.
struct Asking {
    answers: std::sync::mpsc::Receiver<(usize, Option<accounts::Status>)>,
    stop: std::sync::Arc<std::sync::atomic::AtomicBool>,
    workers: Vec<std::thread::JoinHandle<()>>,
}

const AT_ONCE: usize = 3;

impl Asking {
    fn start(folders: Vec<(usize, Option<PathBuf>)>) -> Self {
        use std::sync::{Arc, Mutex, atomic::{AtomicBool, Ordering}};
        let (send, answers) = std::sync::mpsc::channel();
        let stop = Arc::new(AtomicBool::new(false));
        let queue = Arc::new(Mutex::new(std::collections::VecDeque::from(folders)));
        let workers = (0..AT_ONCE.min(queue.lock().map_or(0, |q| q.len()))).map(|_| {
            let (queue, stop, send) = (queue.clone(), stop.clone(), send.clone());
            std::thread::spawn(move || loop {
                let next = queue.lock().ok().and_then(|mut q| q.pop_front());
                let Some((at, folder)) = next.filter(|_| !stop.load(Ordering::SeqCst)) else { break };
                let status = claude_code::account_status_until(folder.as_deref(), || stop.load(Ordering::SeqCst)).ok();
                if send.send((at, status)).is_err() {
                    break;
                }
            })
        }).collect();
        Self { answers, stop, workers }
    }
}

impl Drop for Asking {
    fn drop(&mut self) {
        self.stop.store(true, std::sync::atomic::Ordering::SeqCst);
        for worker in self.workers.drain(..) {
            let _ = worker.join();
        }
    }
}

/// What the list of folders ends with.
enum Picked {
    Folder(usize, Option<accounts::Status>),
    New,
}

const ADD_TITLE: &str = "Add another Claude account";

/// The list's labels now: a folder's email once Claude Code said it, else its short path;
/// then the row to sign in to a new one.
fn labels_now(home: &Path, found: &[PathBuf], answers: &[Option<Option<accounts::Status>>]) -> Vec<String> {
    found.iter().enumerate().map(|(i, folder)| match answers[i].as_ref().and_then(|a| a.as_ref()).and_then(accounts::Status::email_shown) {
        Some(email) => email,
        None => shown(home, folder),
    }).chain([NEW.to_owned()]).collect()
}

fn title_now(answers: &[Option<Option<accounts::Status>>]) -> String {
    if answers.iter().any(Option::is_none) { format!("{ADD_TITLE}\nAsking Claude Code which account each folder holds…") } else { ADD_TITLE.to_owned() }
}

/// The saved accounts' answers known so far, by id.
type Known = Vec<(String, accounts::Status)>;

/// The list of folders, shown at once by their short paths, in the same menu as every other:
/// typing filters it. An email takes a path's place as Claude Code says it, and the selection
/// stays on its entry. Esc works throughout. After Enter on a folder, only what the check for an
/// account that is already here needs is waited for, and Esc still goes back.
fn pick(home: &Path, found: &[PathBuf], all: &Accounts) -> Result<Option<(Picked, Known)>, Error> {
    let total = found.len();
    // Saved accounts whose answer is not known yet are asked after the folders shown.
    let mut known_saved: Vec<(String, accounts::Status)> = Vec::new();
    let mut ask: Vec<(usize, Option<PathBuf>)> = found.iter().cloned().map(Some).enumerate().collect();
    let mut saved_ids: Vec<String> = Vec::new();
    for account in &all.list {
        match claude_code::status_of(&account.id) {
            Some(status) => known_saved.push((account.id.clone(), status)),
            None => {
                ask.push((total + saved_ids.len(), account.dir.clone()));
                saved_ids.push(account.id.clone());
            }
        }
    }
    let asking = Asking::start(ask);
    let mut answers: Vec<Option<Option<accounts::Status>>> = vec![None; total + saved_ids.len()];
    let picked = {
        let _esc = crate::modal::esc_says("back");
        let mut refresh = || {
            let mut changed = false;
            while let Ok((at, status)) = asking.answers.try_recv() {
                answers[at] = Some(status);
                changed = true;
            }
            changed.then(|| (title_now(&answers[..total]), labels_now(home, found, &answers)))
        };
        let first = (title_now(&vec![None; total]), labels_now(home, found, &vec![None; total]));
        crate::session_picker::select_live(&first.0, &first.1, &mut refresh)?
    };
    let Some(at) = picked else { return Ok(None) };
    if at == total {
        return Ok(Some((Picked::New, known_saved)));
    }
    // Enter on a folder: its answer, and the saved accounts' when it names an email.
    let mut term = Terminal::open(Mode::Selector)?;
    let _esc = crate::modal::esc_says("back");
    loop {
        while let Ok((i, status)) = asking.answers.try_recv() {
            answers[i] = Some(status);
        }
        match &answers[at] {
            // Without an email nothing can be the same account: no need to wait for the rest.
            Some(None) => return Ok(Some((Picked::Folder(at, None), known_saved))),
            Some(Some(status)) if status.email.is_none() || answers[total..].iter().all(Option::is_some) => {
                known_saved.extend(saved_ids.iter().zip(&answers[total..]).filter_map(|(id, answer)| Some((id.clone(), answer.clone()??))));
                return Ok(Some((Picked::Folder(at, Some(status.clone())), known_saved)));
            }
            _ => {}
        }
        let mut modal = crate::modal::Modal { title: ADD_TITLE.to_owned(), hint: format!("{} back", term.key_label(Key::Cancel, "Esc")), ..crate::modal::Modal::default() };
        modal.rows.push(crate::canvas::muted("Checking whether it is already here…"));
        modal.draw(&mut term)?;
        if matches!(term.wait_key(std::time::Duration::from_millis(100))?, Some(Key::Cancel | Key::Interrupt | Key::Eof)) {
            return Ok(None);
        }
    }
}

/// The page's own key for it: what to say on the page. A failure is said as one, in the chat.
pub(super) fn add_from_page(fullscreen: bool, dir: &Path) -> Result<String, Error> {
    // A damaged accounts.json is said on the page, before a folder is made or a sign-in runs.
    let all = match accounts::try_load(dir, PROVIDER, accounts::FIRST_NAME) {
        Ok(all) => all,
        Err(error) => return Ok(error.to_string()),
    };
    Ok(match add(dir, &all)? {
        Some((true, words)) => words,
        Some((false, words)) => {
            super::super::emit_notice(fullscreen, crate::canvas::warning(&words));
            String::new()
        }
        None => String::new(),
    })
}

/// "Add another account": a Claude Code folder found in the home directory, or a new sign-in.
/// The note says whether it is good news: a failed or cancelled sign-in is never shown as one.
fn add(dir: &Path, all: &Accounts) -> Result<Option<(bool, String)>, Error> {
    let home = crate::path_input::home_dir().unwrap_or_default();
    let found: Vec<PathBuf> = accounts::claude_folders_in(&home).into_iter()
        .filter(|folder| all.list.iter().all(|a| a.dir.as_ref() != Some(folder))).collect();
    let Some((picked, saved)) = pick(&home, &found, all)? else { return Ok(None) };
    if let Picked::Folder(at, status) = picked {
        let folder = &found[at];
        if let Some(here) = status.as_ref().and_then(|status| accounts::same_as(&saved, status)).map(|id| accounts::label("Claude", all, id)) {
            return Ok(Some((true, format!("Already here as {here}."))));
        }
        let (id, now) = change(dir, |now| {
            let id = now.add(&accounts::name_of_folder(folder), Some(folder.clone()));
            Ok((id, now.clone()))
        })?;
        claude_code::forget_status(&id);
        return Ok(Some((true, format!("Added {}.", accounts::label("Claude", &now, &id)))));
    }
    // A new random id, and its folder made by this step alone: an existing one is never used.
    let id = accounts::next_id(all);
    let folder = accounts::new_claude_folder(dir, &id)?;
    let signed = sign_in(Some(&folder), &id);
    if signed != Login::SignedIn {
        // Only this folder, just made here, and only when Claude Code says it is not signed in.
        if claude_code::account_status(Some(&folder), false).is_ok_and(|status| !status.signed_in) {
            let _ = std::fs::remove_dir_all(&folder);
        }
        return Ok(Some((false, match signed {
            Login::Cancelled => "The sign-in was cancelled; no account was added.".to_owned(),
            Login::Failed(why) => format!("The sign-in failed: {} No account was added.", crate::interactive::strip_ansi_and_controls(&why, false)),
            _ => "The sign-in did not finish; no account was added.".to_owned(),
        })));
    }
    if let Some(here) = already_here(all, &folder)? {
        // Claude Code signs its new folder out again, bounded as its status is; only then is the
        // folder Typo made removed.
        let _ = claude_code::sign_out(&folder);
        if claude_code::account_status(Some(&folder), false).is_ok_and(|status| !status.signed_in) {
            let _ = std::fs::remove_dir_all(&folder);
        }
        return Ok(Some((true, format!("Already here as {here}."))));
    }
    let suggested = format!("account {}", all.list.len() + 1);
    let name = ask_name("Name this account", &suggested)?.unwrap_or(suggested);
    let now = change(dir, |now| {
        now.add_as(&id, &name, Some(folder));
        Ok(now.clone())
    })?;
    Ok(Some((true, format!("Added {}.", accounts::label("Claude", &now, &id)))))
}

/// A folder as the list shows it when its email is not known: from the home directory.
fn shown(home: &Path, folder: &Path) -> String {
    let path = folder.strip_prefix(home).map(|rest| format!("~/{}", rest.display())).unwrap_or_else(|_| folder.display().to_string());
    crate::interactive::strip_ansi_and_controls(&path, false)
}

/// What the check after a new sign-in knows so far: `Some(Some(label))` it is an account already
/// here (the first match ends the check), `Some(None)` it is not, `None` not known yet.
/// `new` is the new folder's answer, `known` the saved accounts' answers so far, `pending` how
/// many are still asked.
fn decided(all: &Accounts, known: &[(String, accounts::Status)], new: Option<&Option<accounts::Status>>, pending: usize) -> Option<Option<String>> {
    let status = match new? {
        None => return Some(None),
        Some(status) => status,
    };
    if let Some(id) = accounts::same_as(known, status) {
        return Some(Some(accounts::label("Claude", all, id)));
    }
    (pending == 0).then_some(None)
}

/// The saved account that already is the one just signed in to in `folder`, by its label. Asked in
/// a loop that draws and reads keys: what the page already knows is used, the rest is asked a few
/// at a time, each bounded, and the first match ends it. Esc ends it too and keeps the new account.
fn already_here(all: &Accounts, folder: &Path) -> Result<Option<String>, Error> {
    let mut known: Vec<(String, accounts::Status)> = Vec::new();
    let new_at = all.list.len();
    let mut ask = vec![(new_at, Some(folder.to_path_buf()))];
    for (at, account) in all.list.iter().enumerate() {
        match claude_code::status_of(&account.id) {
            Some(status) => known.push((account.id.clone(), status)),
            None => ask.push((at, account.dir.clone())),
        }
    }
    let mut pending = ask.len() - 1;
    let asking = Asking::start(ask);
    let mut new = None;
    let mut term = Terminal::open(Mode::Selector)?;
    let _esc = crate::modal::esc_says("back");
    loop {
        while let Ok((at, answer)) = asking.answers.try_recv() {
            if at == new_at {
                new = Some(answer);
            } else {
                pending -= 1;
                if let Some(answer) = answer {
                    known.push((all.list[at].id.clone(), answer));
                }
            }
        }
        // In the accounts' order, so that the first counts first.
        known.sort_by_key(|(id, _)| all.list.iter().position(|a| &a.id == id));
        if let Some(found) = decided(all, &known, new.as_ref(), pending) {
            return Ok(found);
        }
        let mut modal = crate::modal::Modal { title: ADD_TITLE.to_owned(), hint: format!("{} keep it", term.key_label(Key::Cancel, "Esc")), ..crate::modal::Modal::default() };
        modal.rows.push(crate::canvas::muted("Checking whether it is already here…"));
        modal.draw(&mut term)?;
        if matches!(term.wait_key(std::time::Duration::from_millis(100))?, Some(Key::Cancel | Key::Interrupt | Key::Eof)) {
            return Ok(None);
        }
    }
}

/// Forgets the account; its folder stays, and Typo says where.
fn remove(dir: &Path, all: &Accounts, id: &str) -> Result<Option<String>, Error> {
    let name = accounts::label("Claude", all, id);
    let folder = all.list.iter().find(|a| a.id == id).and_then(|a| a.dir.clone()).unwrap_or_default();
    let shown = crate::interactive::strip_ansi_and_controls(&folder.display().to_string(), false);
    let title = format!("Remove {name} from Typo?\nIts folder stays where it is: {shown}");
    let labels = ["Keep it".to_owned(), "Remove from Typo".to_owned()];
    let _esc = crate::modal::esc_says("back");
    if crate::session_picker::select_provider(&title, &labels, "")? != Some(1) {
        return Ok(None);
    }
    // Only the account confirmed, by its id, from what the file holds now.
    change(dir, |now| now.remove(id).map(|_| ()).ok_or_else(gone))?;
    claude_code::forget_status(id);
    Ok(Some(format!("Removed {name} from Typo. Its folder is still at {shown}.")))
}

#[cfg(test)]
mod order_tests {
    use super::*;

    #[test]
    fn the_check_after_a_sign_in_ends_at_the_first_match() {
        let mut all = Accounts::first("personal");
        let work = all.add("work", Some(PathBuf::from("/made-up/work")));
        let me = |email: &str| accounts::Status { signed_in: true, email: Some(email.into()), plan: None, org: Some("o".into()) };
        let new = Some(me("me@work.example"));
        assert_eq!(decided(&all, &[], None, 2), None, "the new folder has not answered");
        assert_eq!(decided(&all, &[], Some(&None), 2), Some(None), "no answer from it: nothing to compare");
        assert_eq!(decided(&all, &[], Some(&new), 1), None, "others still asked");
        assert_eq!(decided(&all, &[(work.clone(), me("me@work.example"))], Some(&new), 1), Some(Some("Claude · work".into())), "a match ends it before the rest answer");
        assert_eq!(decided(&all, &[(work, me("other@work.example"))], Some(&new), 0), Some(None));
    }

    #[test]
    fn typing_in_the_add_list_finds_the_row_typed() {
        let home = Path::new("/home/me");
        let found = vec![home.join(".claude-work"), home.join(".claude-old")];
        let mut answers = vec![None, None];
        let labels = labels_now(home, &found, &answers);
        assert_eq!(labels, ["~/.claude-work", "~/.claude-old", NEW]);
        // As the menu filters: "Sign in to a new" leaves the row to sign in, not the first folder.
        assert_eq!(crate::session_picker::finds(&labels, "Sign in to a new"), [2]);
        // An email arrives: same rows in the same order, the new words found by the filter.
        answers[1] = Some(Some(accounts::Status { signed_in: true, email: Some("me@work.example".into()), plan: None, org: None }));
        let labels = labels_now(home, &found, &answers);
        assert_eq!(labels.len(), 3);
        assert_eq!(crate::session_picker::finds(&labels, "work.example"), [1]);
        assert!(title_now(&[None]).contains("Asking") && title_now(&[Some(None)]) == ADD_TITLE);
    }

    #[test]
    fn folders_are_asked_in_the_background_and_stop_when_the_list_closes() {
        // Real `claude auth status` where it is installed; without it each answer is "none" at once.
        let dir = std::env::temp_dir().join(format!("typo-asking-{}", std::process::id()));
        let folders: Vec<(usize, Option<PathBuf>)> = (0..5).map(|i| (i, Some(dir.join(format!("f{i}"))))).collect();
        let started = std::time::Instant::now();
        let asking = Asking::start(folders);
        assert!(asking.workers.len() <= AT_ONCE, "a few at a time");
        let first = asking.answers.recv_timeout(std::time::Duration::from_secs(25));
        assert!(first.is_ok_and(|(at, _)| at < 5));
        // Closing the list ends what still runs at once, not after every folder had its turn.
        drop(asking);
        assert!(started.elapsed() < std::time::Duration::from_secs(30));
    }

    #[test]
    fn a_sign_in_that_failed_or_was_cancelled_is_never_shown_as_done() {
        assert_eq!(Login::of(Some(0), false, true), Login::SignedIn);
        assert_eq!(Login::of(Some(0), false, false), Login::NotSignedIn);
        assert_eq!(Login::of(Some(130), false, false), Login::Cancelled);
        assert_eq!(Login::of(None, true, false), Login::Cancelled);
        assert_eq!(Login::of(Some(1), false, false), Login::Failed("claude auth login ended with code 1.".into()));
        assert!(Login::of(Some(0), false, true).said("Claude · work").0);
        for not in [Login::NotSignedIn, Login::Cancelled, Login::Failed("no\u{1b}[31m way\u{202E}".into())] {
            let (good, words) = not.said("Claude · work");
            assert!(!good && !words.contains('\u{1b}') && !words.contains('\u{202E}'), "{words}");
        }
    }

    #[test]
    fn with_one_account_an_unanswered_payer_question_comes_first() {
        let entries = [Entry::Model, Entry::Rename, Entry::Add];
        let first = |unanswered, single| ordered(&entries, &["Choose what pays for Claude Code"], unanswered, single)[0].0.clone();
        assert_eq!(first(true, true), "Choose what pays for Claude Code", "Enter answers it, as before accounts");
        assert_eq!(first(false, true), "Choose a model");
        assert_eq!(first(true, false), "Choose a model", "with several, the account's own entries first");
        let lines = ordered(&entries, &["Change what pays"], false, true);
        assert_eq!((lines.len(), lines[3].1), (4, None));
    }

    #[test]
    fn a_damaged_accounts_file_is_said_before_a_folder_or_a_sign_in() {
        let dir = std::env::temp_dir().join(format!("typo-add-damaged-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("accounts.json"), "{").unwrap();
        let said = add_from_page(false, &dir).unwrap();
        assert!(said.contains("accounts.json is damaged") && said.contains("fixed or removed"), "{said}");
        assert!(!dir.join("claude-accounts").exists());
        std::fs::remove_dir_all(dir).unwrap();
    }
}
