use crate::{
    Error,
    terminal::{Key, Terminal},
};

const MAX_INPUT_BYTES: usize = 16 * 1024;

pub(crate) enum Decision<T> {
    Continue,
    Accepted(T),
    Cancelled,
}

/// The sign-in box: the link, an optional code to confirm, an optional field for a
/// pasted answer, and what is happening now.
pub(crate) struct Prompt {
    title: String,
    guidance: String,
    url: String,
    code: String,
    input: String,
    /// What to paste, when the browser cannot return by itself.
    manual_hint: String,
    status: String,
    started: std::time::Instant,
    drawn: Option<u64>,
}

impl Prompt {
    pub(crate) fn new(
        term: &mut Terminal,
        provider: &str,
        url: &str,
        guidance: &str,
        manual_hint: &str,
    ) -> Result<Self, Error> {
        let mut prompt = Self::link(provider, url, "", guidance);
        prompt.manual_hint = manual_hint.to_owned();
        prompt.render(term)?;
        Ok(prompt)
    }

    /// A link (and code) to approve in the browser, with nothing to paste back.
    pub(crate) fn link(provider: &str, url: &str, code: &str, guidance: &str) -> Self {
        Self {
            title: format!("Sign in to {provider}"),
            guidance: guidance.to_owned(),
            url: url.to_owned(),
            code: code.to_owned(),
            input: String::new(),
            manual_hint: String::new(),
            status: "Waiting for your browser".to_owned(),
            started: std::time::Instant::now(),
            drawn: None,
        }
    }

    /// Show a device code and open its page. The provider reports the approval.
    pub(crate) fn device(term: &mut Terminal, provider: &str, url: &url::Url, code: &str) -> Result<Self, Error> {
        let guidance = "Approve this code in your browser to finish.";
        let mut prompt = Self::link(provider, url.as_str(), code, guidance);
        prompt.render(term)?;
        crate::mcp::open_browser(url);
        Ok(prompt)
    }

    /// Handle waiting keys and keep the elapsed time moving. Whether the user cancelled.
    pub(crate) fn cancelled(&mut self, term: &mut Terminal) -> bool {
        match term.poll_key() {
            Ok(Some(Key::Cancel | Key::Interrupt | Key::Eof)) | Err(_) => return true,
            Ok(Some(Key::Scope)) => {
                self.copy();
                self.drawn = None;
            }
            Ok(Some(Key::Resize)) => self.drawn = None,
            _ => {}
        }
        self.tick(term).is_err()
    }

    /// Redraw when the shown second changed.
    pub(crate) fn tick(&mut self, term: &mut Terminal) -> Result<(), Error> {
        if self.drawn == Some(self.started.elapsed().as_secs()) {
            return Ok(());
        }
        self.render(term)
    }

    fn copy(&mut self) {
        self.status = if crate::clipboard::copy(&self.url).is_ok() {
            "Link copied. Paste it in your browser"
        } else {
            "Could not copy. Select the link above"
        }
        .to_owned();
    }

    pub(crate) fn key<T>(
        &mut self,
        term: &mut Terminal,
        key: Key,
        parse: impl FnOnce(&str) -> Result<T, Error>,
    ) -> Result<Decision<T>, Error> {
        match key {
            Key::Cancel | Key::Interrupt | Key::Eof => {
                self.input.clear();
                return Ok(Decision::Cancelled);
            }
            Key::Scope => {
                self.copy();
            }
            Key::Text(ch) if !ch.is_control() => {
                if self.input.len() + ch.len_utf8() > MAX_INPUT_BYTES {
                    self.input.clear();
                    self.status = "Input too long. Cleared.".into();
                } else {
                    self.input.push(ch);
                    self.status = "Input hidden. Enter to validate.".into();
                }
            }
            Key::Paste => match term.paste_bytes() {
                Ok(bytes) => match String::from_utf8(bytes) {
                    Ok(pasted) => match normalize(&pasted) {
                        Ok(pasted) => {
                            self.set_input(pasted);
                        }
                        Err(_) => {
                            self.input.clear();
                            self.status = "Paste one complete URL or code.".into();
                        }
                    },
                    Err(_) => {
                        self.input.clear();
                        self.status = "Paste text only.".into();
                    }
                },
                Err(_) => {
                    self.input.clear();
                    self.status = "Paste unavailable. Type it instead.".into();
                }
            },
            Key::Erase => {
                self.input.pop();
                self.status = "Input hidden. Enter to validate.".into();
            }
            Key::Clear => {
                self.input.clear();
                self.status = "Input cleared.".into();
            }
            Key::Enter => {
                let Some(input) = self.submitted() else {
                    self.render(term)?;
                    return Ok(Decision::Continue);
                };
                match parse(&input) {
                    Ok(value) => {
                        self.input.clear();
                        self.status = "Input accepted.".into();
                        self.render(term)?;
                        return Ok(Decision::Accepted(value));
                    }
                    Err(error) => {
                        self.input.clear();
                        self.status = if input.trim().trim_matches(['"', '\'']).starts_with("sk-") {
                            "That is an API key. Esc, then Use an API key.".into()
                        } else {
                            retry_message(&error.to_string())
                        };
                    }
                }
            }
            _ => {}
        }
        self.render(term)?;
        Ok(Decision::Continue)
    }

    /// What Enter hands over. Text that cannot be read stays, with a message about it.
    fn submitted(&mut self) -> Option<String> {
        let input = normalize(&self.input).ok();
        if input.is_none() {
            self.status = if self.input.trim().is_empty() { "Waiting for your browser" } else { "Paste one complete URL or code." }.into();
        }
        input
    }

    pub(crate) fn notice(&mut self, term: &mut Terminal, status: &str) -> Result<(), Error> {
        self.status = status
            .chars()
            .filter(|ch| !ch.is_control())
            .take(160)
            .collect();
        self.render(term)
    }

    pub(crate) fn finish(&mut self, term: &mut Terminal, message: &str) -> Result<(), Error> {
        self.status = message.to_owned();
        self.render(term)?;
        self.input.clear();
        Ok(())
    }

    fn set_input(&mut self, input: String) {
        if input.len() > MAX_INPUT_BYTES {
            self.input.clear();
            self.status = "Input too long. Cleared.".into();
        } else if input.chars().any(char::is_control) {
            self.input.clear();
            self.status = "Control characters rejected.".into();
        } else {
            self.input = input;
            self.status = "Input hidden. Enter to validate.".into();
        }
    }

    fn render(&mut self, term: &mut Terminal) -> Result<(), Error> {
        use crate::canvas::{accent, bold_accent, muted};
        use crate::modal::{self, Layout, Modal};
        let layout = Layout::of(term);
        let w = layout.width;
        let seconds = self.started.elapsed().as_secs();
        self.drawn = Some(seconds);
        // Every row of a wrapped link opens the whole link.
        let chars: Vec<char> = self.url.chars().collect();
        let mut link: Vec<String> = chars
            .chunks(w)
            .map(|part| {
                let part: String = part.iter().collect();
                accent(&crate::terminal_image::hyperlink(&part, &self.url))
            })
            .collect();
        let mut rest = Vec::new();
        if !self.code.is_empty() {
            rest.push(format!("{} {}", muted("Code"), bold_accent(&self.code)));
        }
        if !self.manual_hint.is_empty() {
            let shown = if self.input.is_empty() {
                format!("\x1b[7m \x1b[27m{}", muted(&crate::session_picker::clipped_ellipsis(&self.manual_hint, w.saturating_sub(3))))
            } else {
                format!("{}\x1b[7m \x1b[27m", "•".repeat(self.input.chars().count().min(w.saturating_sub(3))))
            };
            rest.push(format!("{} {shown}", accent("›")));
        }
        let elapsed = format!("  {}:{:02}", seconds / 60, seconds % 60);
        rest.extend(status_rows(&self.status, &elapsed, w));
        // A long link is cut before what to do, the code or the status are: Tab copies all of it.
        let mut rows = modal::text(&self.guidance, w, muted);
        let room = layout.rows.saturating_sub(rest.len() + rows.len());
        if link.len() > room && room >= 2 {
            link.truncate(room - 1);
            link.push(muted(&clipped("… Tab copies the whole link.", w)));
        }
        let mut spare = layout.rows.saturating_sub(link.len() + rest.len());
        if spare < rows.len() {
            rows.clear();
        }
        spare -= rows.len();
        let roomy = spare >= 2;
        if roomy && !rows.is_empty() {
            rows.push(String::new());
        }
        rows.extend(link);
        rows.extend(roomy.then(String::new));
        rows.extend(rest);
        let submit = if self.manual_hint.is_empty() { "" } else { "Enter save   " };
        Modal {
            rows,
            hint: format!("{submit}Tab copy link   Esc cancel"),
            ..Modal::new(self.title.clone())
        }
        .draw(term)?;
        Ok(())
    }
}

pub(crate) fn normalize(input: &str) -> Result<String, Error> {
    if input.len() > MAX_INPUT_BYTES {
        return Err("Sign-in input is too long".into());
    }
    let mut value = input.trim();
    loop {
        let first = value.chars().next();
        let last = value.chars().next_back();
        let pair = match (first, last) {
            (Some('<'), Some('>')) => Some(('<', '>')),
            (Some('\''), Some('\'')) => Some(('\'', '\'')),
            (Some('"'), Some('"')) => Some(('"', '"')),
            _ => None,
        };
        let Some((left, right)) = pair else {
            if matches!(first, Some('<' | '\'' | '"')) || matches!(last, Some('>' | '\'' | '"')) {
                return Err("Sign-in input has unmatched wrappers".into());
            }
            break;
        };
        value = value
            .strip_prefix(left)
            .and_then(|s| s.strip_suffix(right))
            .ok_or("Sign-in input has unmatched wrappers")?
            .trim();
    }
    if value.is_empty() {
        return Err("Sign-in input is empty".into());
    }
    if value.chars().any(char::is_control) {
        return Err("Sign-in input contains control characters".into());
    }
    if value.len() > MAX_INPUT_BYTES {
        return Err("Sign-in input is too long".into());
    }
    Ok(value.to_owned())
}

/// Claude and Codex support both pasted codes and full redirects. A URL is
/// always bound to this login, and a provider error never supplies a code.
pub(crate) fn authorization_code(
    input: &str,
    expected: &str,
    redirect: &url::Url,
) -> Result<String, Error> {
    let input = normalize(input)?;
    let parsed = url::Url::parse(&input).ok();
    let query = if let Some(url) = &parsed {
        if url.origin() != redirect.origin()
            || url.path() != redirect.path()
            || !url.username().is_empty()
            || url.password().is_some()
        {
            return Err("Paste the full callback URL from this sign-in".into());
        }
        Some(url.query().unwrap_or_default())
    } else if input.starts_with('?')
        || input.contains('=')
            && url::form_urlencoded::parse(input.as_bytes()).any(|(key, _)| {
                matches!(
                    key.as_ref(),
                    "code" | "state" | "error" | "error_description"
                )
            })
    {
        Some(input.trim_start_matches('?'))
    } else {
        None
    };

    let (code, state) = if let Some(query) = query {
        let mut code = None;
        let mut state = None;
        for (key, value) in url::form_urlencoded::parse(query.as_bytes()) {
            let field = match key.as_ref() {
                "error" | "error_description" => return Err("Sign-in was not completed".into()),
                "code" => &mut code,
                "state" => &mut state,
                _ => continue,
            };
            if field.replace(value.into_owned()).is_some() {
                return Err("The callback contains duplicate OAuth fields".into());
            }
        }
        (code.unwrap_or_default(), state)
    } else if let Some((code, state)) = input.split_once('#') {
        (code.to_owned(), Some(state.to_owned()))
    } else {
        (input, None)
    };
    if parsed.is_some() && state.is_none() {
        return Err("The callback URL is missing OAuth state".into());
    }
    if state.as_deref().is_some_and(|value| value != expected) {
        return Err("OAuth state mismatch".into());
    }
    if code.trim().is_empty() || code.chars().any(char::is_control) {
        return Err("Missing or invalid authorization code".into());
    }
    Ok(code)
}

fn retry_message(error: &str) -> String {
    let error = error.to_ascii_lowercase();
    if error.contains("declined") {
        "Declined in the browser. Esc, then /login.".into()
    } else if error.contains("state") {
        "Wrong login. Use the latest link.".into()
    } else if error.contains("origin")
        || error.contains("callback url")
        || error.contains("redirect url")
        || error.contains("client id")
    {
        "Paste the full callback URL.".into()
    } else {
        "Try the latest code or URL.".into()
    }
}

pub(crate) const DECLINED: &str = "Sign-in was declined in the browser. Run /login to try again.";

/// Whether a callback link for this sign-in says access was denied, which no retry of
/// the same link can change.
pub(crate) fn declined(input: &str, state: &str, redirect: &url::Url) -> bool {
    normalize(input).ok().and_then(|input| url::Url::parse(&input).ok()).is_some_and(|url| {
        let has = |name: &str, value: &str| url.query_pairs().any(|(key, found)| key == name && found == value);
        url.origin() == redirect.origin() && url.path() == redirect.path() && has("state", state) && has("error", "access_denied")
    })
}

/// The status, wrapped and never cut, with the time on its last row.
fn status_rows(status: &str, elapsed: &str, width: usize) -> Vec<String> {
    let mut rows = crate::modal::text(status, width.saturating_sub(elapsed.len()), str::to_owned);
    match rows.last_mut() {
        Some(last) => last.push_str(&crate::canvas::muted(elapsed)),
        None => rows.push(crate::canvas::muted(elapsed)),
    }
    rows
}

fn clipped(text: &str, width: usize) -> String {
    text.chars().take(width).collect()
}

#[cfg(test)]
mod tests {
    use super::{normalize, status_rows};

    #[test]
    fn a_long_status_is_wrapped_and_keeps_its_instruction() {
        let status = "Callback listener failed. Paste the final URL from the browser.";
        let rows = status_rows(status, "  0:05", 52);
        assert!(rows.len() > 1 && rows.iter().all(|row| crate::width::visible_width(row) <= 52), "{rows:?}");
        let shown = rows.join(" ");
        assert!(shown.contains("from the browser") && shown.contains("0:05"), "{shown}");
    }

    #[test]
    fn strips_only_balanced_surrounding_quotes_and_angle_brackets() {
        assert_eq!(
            normalize(" \t<'https://example.test/callback?code=abc'>\r\n").unwrap(),
            "https://example.test/callback?code=abc"
        );
        assert!(normalize("<https://example.test/callback?code=abc").is_err());
        assert!(normalize("<https://example.test/callback?code=ab\u{1b}[2Jc>").is_err());
    }
}

#[cfg(test)]
mod declined_and_unreadable_tests {
    use super::*;

    #[test]
    fn a_denial_for_this_sign_in_is_recognised_and_others_are_not() {
        let redirect = url::Url::parse("http://localhost:1455/auth/callback").unwrap();
        let link = "http://localhost:1455/auth/callback?error=access_denied&state=current";
        assert!(declined(link, "current", &redirect));
        assert!(!declined(link, "another", &redirect));
        assert!(!declined("http://localhost:1455/auth/callback?code=a&state=current", "current", &redirect));
        assert!(retry_message(DECLINED).starts_with("Declined"));
    }

    #[test]
    fn enter_keeps_what_cannot_be_read_and_says_so() {
        let mut prompt = Prompt::link("Codex", "https://example.test", "", "");
        prompt.input = "<abc".into();
        assert_eq!(prompt.submitted(), None);
        assert_eq!((prompt.input.as_str(), prompt.status.as_str()), ("<abc", "Paste one complete URL or code."));
    }
}
