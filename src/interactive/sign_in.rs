use crate::{
    Error,
    terminal::{Key, Terminal},
};
use std::io::Write;

const MAX_INPUT_BYTES: usize = 16 * 1024;

pub(crate) enum Decision<T> {
    Continue,
    Accepted(T),
    Cancelled,
}

pub(crate) struct Prompt {
    url: String,
    input: String,
    status: String,
}

impl Prompt {
    pub(crate) fn new(
        term: &mut Terminal,
        provider: &str,
        url: &str,
        guidance: &str,
        manual_hint: &str,
    ) -> Result<Self, Error> {
        let prompt = Self {
            url: url.to_owned(),
            input: String::new(),
            status: "Ready.".to_owned(),
        };
        write!(
            term.output,
            "\r\nSign in to {provider}\r\n{url}\r\n{guidance}\r\n{manual_hint}\r\nTab copies the full URL · Esc cancels\r\n\r\n"
        )?;
        prompt.render(term)?;
        Ok(prompt)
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
                self.status = if crate::clipboard::copy(&self.url).is_ok() {
                    "Copy requested. Paste in your browser."
                } else {
                    "Select the URL above to copy it."
                }
                .to_owned();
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
                let input = match normalize(&self.input) {
                    Ok(input) => input,
                    Err(_) => {
                        self.input.clear();
                        self.status = "Waiting for sign-in.".into();
                        self.render(term)?;
                        return Ok(Decision::Continue);
                    }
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
                        self.status = retry_message(&error.to_string());
                    }
                }
            }
            _ => {}
        }
        self.render(term)?;
        Ok(Decision::Continue)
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
        let width = term.width.saturating_sub(1).max(1);
        write!(term.output, "\r\x1b[2K{}\r\n", clipped(message, width))?;
        term.output.flush()?;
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

    fn render(&self, term: &mut Terminal) -> Result<(), Error> {
        let width = term.width.saturating_sub(1).max(1);
        let input = if self.input.is_empty() {
            "Input: none".to_owned()
        } else {
            format!("Input: {} characters (hidden)", self.input.chars().count())
        };
        write!(
            term.output,
            "\x1b[1A\r\x1b[2K{}\r\n\x1b[2KStatus: {}\r",
            clipped(&input, width),
            clipped(&self.status, width.saturating_sub(8).max(1)),
        )?;
        term.output.flush()?;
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
    if error.contains("state") {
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

fn clipped(text: &str, width: usize) -> String {
    text.chars().take(width).collect()
}

#[cfg(test)]
mod tests {
    use super::normalize;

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
