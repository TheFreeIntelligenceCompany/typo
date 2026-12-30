//! OAuth form transport keeps credentials in curl's stdin.
use crate::{Error, provider::config_value};
use json::JsonValue as Value;
use std::io::{BufRead, BufReader, Read};

pub(crate) fn request(
    url: &url::Url,
    fields: &[(&str, &str)],
    cancel: impl FnMut() -> bool,
    timeout: u16,
) -> Result<(u16, Value), Error> {
    let (status, body) = form_response(url, fields, cancel, timeout)?;
    Ok((status, json::parse(&body).unwrap_or(Value::Null)))
}

pub(crate) fn form_response(
    url: &url::Url,
    fields: &[(&str, &str)],
    cancel: impl FnMut() -> bool,
    timeout: u16,
) -> Result<(u16, String), Error> {
    if !matches!(url.scheme(), "http" | "https") {
        return Err("Invalid OAuth endpoint scheme".into());
    }
    let mut config = format!(
        "url = {}\nmax-time = {timeout}\n",
        config_value(url.as_str())
    );
    if !fields.is_empty() {
        let data = url::form_urlencoded::Serializer::new(String::new())
            .extend_pairs(fields.iter().copied())
            .finish();
        config.push_str(&format!(
            "header = \"Content-Type: application/x-www-form-urlencoded\"\ndata-binary = {}\n",
            config_value(&data)
        ));
    }
    crate::mcp::post_cancellable(&config, cancel)
}

/// What one token exchange of a refresh is given to stop on: `cancelled` counts when it is
/// asked first, right before the exchange is sent, and never after, so an exchange that was
/// sent runs to its time limit and the token it brings back is saved. Every further attempt,
/// retry, delay or discovery request asks the request's own cancellation again.
pub(crate) fn until_sent(mut cancelled: impl FnMut() -> bool) -> impl FnMut() -> bool {
    let mut asked = false;
    move || !std::mem::replace(&mut asked, true) && cancelled()
}

pub(crate) fn wait(
    duration: std::time::Duration,
    mut cancel: impl FnMut() -> bool,
) -> Result<(), Error> {
    let start = std::time::Instant::now();
    while start.elapsed() < duration {
        if cancel() {
            return Err("Login cancelled".into());
        }
        std::thread::sleep(
            std::time::Duration::from_millis(40).min(duration.saturating_sub(start.elapsed())),
        );
    }
    Ok(())
}

/// What every sign-in says when it runs out of time.
pub(crate) fn timed_out(who: &str, command: &str) -> String {
    format!("{who} sign-in timed out. Run {command} to try again.")
}

#[cfg(any(unix, windows))]
pub(crate) fn device_timeout(provider: &str, slowed: bool) -> Error {
    let mut message = timed_out(provider, "/login");
    if slowed {
        // The usual cause after a slow_down.
        message.push_str(" In WSL or a virtual machine, sync its clock first.");
    }
    message.into()
}

/// A failed sign-in names its next step, unless it already does or the user left it.
pub(crate) fn with_next_step(error: Error) -> Error {
    let message = error.to_string();
    if message.contains("/login") || message == "Login cancelled" {
        return error;
    }
    format!("{}. Run /login to try again.", message.trim_end_matches('.')).into()
}

/// Make an accepted callback connection wait for its request. macOS and Windows
/// hand out sockets that inherit the listener's nonblocking mode, where a read
/// timeout does nothing and a request still in flight fails at once.
pub(crate) fn prepare_callback(stream: &std::net::TcpStream) -> std::io::Result<()> {
    stream.set_nonblocking(false)?;
    stream.set_read_timeout(Some(std::time::Duration::from_millis(500)))
}

pub(crate) fn callback_request(stream: impl Read) -> Option<String> {
    let mut request = BufReader::new(stream.take(8192));
    let mut line = String::new();
    request.read_line(&mut line).ok()?;
    let mut header = Vec::new();
    loop {
        header.clear();
        if request.read_until(b'\n', &mut header).ok()? == 0 {
            return None;
        }
        if header == b"\r\n" || header == b"\n" {
            return Some(line);
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_sent_exchange_is_never_stopped_but_one_not_yet_sent_is() {
        let mut stopped = super::until_sent(|| true);
        assert!(stopped(), "asked before sending: the cancellation counts");
        assert!(!stopped(), "after sending: it runs to its end");
        let mut running = super::until_sent(|| false);
        assert!(!running() && !running());
    }

    use std::io::{Read, Write};

    #[test]
    fn a_failed_sign_in_names_its_next_step_once() {
        let next = |message: &str| super::with_next_step(message.into()).to_string();
        assert_eq!(next("Kimi Code login was denied."), "Kimi Code login was denied. Run /login to try again.");
        let timeout = super::timed_out("xAI", "/login");
        assert_eq!(timeout, "xAI sign-in timed out. Run /login to try again.");
        assert_eq!(next(&timeout), timeout);
        assert_eq!(next("Login cancelled"), "Login cancelled");
    }

    #[test]
    fn a_callback_socket_waits_for_a_request_that_arrives_late() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let browser = std::thread::spawn(move || {
            let mut client = std::net::TcpStream::connect(address).unwrap();
            std::thread::sleep(std::time::Duration::from_millis(100));
            client.write_all(b"GET").unwrap();
        });
        let (mut stream, _) = listener.accept().unwrap();
        // The mode macOS and Windows give a socket from a nonblocking listener.
        stream.set_nonblocking(true).unwrap();
        super::prepare_callback(&stream).unwrap();
        let mut request = [0; 3];
        stream.read_exact(&mut request).unwrap();
        assert_eq!(&request, b"GET");
        browser.join().unwrap();
    }
}
