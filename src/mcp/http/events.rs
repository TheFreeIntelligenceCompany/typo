use super::{
    Endpoint, HttpError, MAX_MESSAGE, Message, Response, Transfer, read_messages, safe_value,
};
use crate::Error;
use json::JsonValue as Value;
use std::{
    io::{self, BufRead, BufReader},
    process::ChildStdout,
    sync::{
        Arc, Mutex,
        mpsc::{Receiver, RecvTimeoutError, SyncSender, sync_channel},
    },
    thread,
    time::{Duration, Instant},
};

#[derive(Default)]
struct Cursor {
    id: Option<String>,
    retry: Option<Duration>,
    received: bool,
    request_id: Option<u64>,
    answered: bool,
}

// Consume one SSE line, including bare CR delimiters. Defer skipping the LF
// of a CRLF pair so a live stream ending in CR can dispatch immediately.
fn event_line(
    reader: &mut impl BufRead,
    line: &mut Vec<u8>,
    skip_lf: &mut bool,
) -> io::Result<bool> {
    line.clear();
    loop {
        let bytes = reader.fill_buf()?;
        if bytes.is_empty() {
            return Ok(!line.is_empty());
        }
        if std::mem::take(skip_lf) && bytes[0] == b'\n' {
            reader.consume(1);
            continue;
        }
        let end = bytes.iter().position(|&b| matches!(b, b'\r' | b'\n'));
        let len = end.unwrap_or(bytes.len());
        if line.len() + len > MAX_MESSAGE {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "MCP SSE line too large",
            ));
        }
        line.extend_from_slice(&bytes[..len]);
        if let Some(end) = end {
            *skip_lf = bytes[end] == b'\r';
            reader.consume(end + 1);
            return Ok(true);
        }
        reader.consume(len);
    }
}

fn read_events(
    reader: &mut impl BufRead,
    send: &SyncSender<Message>,
    cursor: &mut Cursor,
) -> io::Result<()> {
    let mut data = String::new();
    let mut event = String::new();
    let mut line = Vec::new();
    let mut first_line = true;
    let mut skip_lf = false;
    loop {
        let eof = !event_line(reader, &mut line, &mut skip_lf)?;
        let line = String::from_utf8_lossy(&line);
        let line = if std::mem::take(&mut first_line) {
            line.strip_prefix('\u{feff}').unwrap_or(&line)
        } else {
            &line
        };
        if line.is_empty() {
            let message = (event.is_empty() || event == "message") && !data.trim().is_empty();
            let answered = message
                && cursor.request_id.is_some_and(|id| {
                    json::parse(&data).is_ok_and(|msg| {
                        msg["id"].as_u64() == Some(id)
                            && !msg.has_key("method")
                            && (msg.has_key("result") || msg.has_key("error"))
                    })
                });
            // An incomplete payload never reaches the JSON-RPC receiver.
            if eof && !answered {
                return Ok(());
            }
            cursor.received |= !data.is_empty();
            if message {
                cursor.answered |= answered;
                data.pop();
                if send
                    .send(Ok((Instant::now(), std::mem::take(&mut data))))
                    .is_err()
                {
                    return Ok(());
                }
            }
            if eof {
                return Ok(());
            }
            data.clear();
            event.clear();
            continue;
        }
        let (field, value) = line.split_once(':').unwrap_or((line, ""));
        let value = value.strip_prefix(' ').unwrap_or(value);
        match field {
            // Pi records the cursor as soon as it reads the id field, even if
            // its payload is interrupted or the event contains no data.
            "id" if safe_value(value) => cursor.id = Some(value.into()),
            "retry" if !value.is_empty() && value.bytes().all(|b| b.is_ascii_digit()) => {
                if let Ok(ms) = value.parse() {
                    cursor.retry = Some(Duration::from_millis(ms));
                }
            }
            "event" => {
                event.clear();
                event.push_str(value);
            }
            "data" => {
                if data.len() + value.len() > MAX_MESSAGE {
                    return Err(io::Error::new(
                        io::ErrorKind::InvalidData,
                        "MCP SSE message too large",
                    ));
                }
                data.push_str(value);
                data.push('\n');
            }
            _ => {}
        }
    }
}

// Keep the process handle accessible while the reader is blocked on response headers or events.
#[derive(Default)]
struct ListenerState {
    closed: bool,
    transfer: Option<Transfer>,
}
pub(super) struct Listener {
    state: Arc<Mutex<ListenerState>>,
    pub(super) events: Receiver<Message>,
    stop: Option<std::sync::mpsc::Sender<()>>,
    worker: Option<thread::JoinHandle<()>>,
    join_on_drop: bool,
}

enum InitialResponse {
    Stream(BufReader<ChildStdout>),
    Post {
        message: Value,
        uses_auth_provider: bool,
    },
}

impl Listener {
    pub(super) fn post(
        endpoint: Endpoint,
        id: Option<u64>,
        message: Value,
        uses_auth_provider: bool,
    ) -> Self {
        Self::start_with(
            endpoint,
            id,
            None,
            Some(InitialResponse::Post {
                message,
                uses_auth_provider,
            }),
        )
    }

    pub(super) fn is_finished(&self) -> bool {
        self.worker
            .as_ref()
            .is_none_or(thread::JoinHandle::is_finished)
    }

    pub(super) fn start(
        endpoint: Endpoint,
        initial: Option<(u64, Transfer, BufReader<ChildStdout>)>,
    ) -> Self {
        match initial {
            Some((id, transfer, body)) => Self::start_with(
                endpoint,
                Some(id),
                Some(transfer),
                Some(InitialResponse::Stream(body)),
            ),
            None => Self::start_with(endpoint, None, None, None),
        }
    }

    fn start_with(
        endpoint: Endpoint,
        request_id: Option<u64>,
        transfer: Option<Transfer>,
        mut initial: Option<InitialResponse>,
    ) -> Self {
        let state = Arc::new(Mutex::new(ListenerState {
            closed: false,
            transfer,
        }));
        let shared = Arc::clone(&state);
        let (send, events) = sync_channel(16);
        let (stop, stopped) = std::sync::mpsc::channel();
        let join_on_drop = !matches!(initial, Some(InitialResponse::Post { .. }));
        let worker = thread::spawn(move || {
            let mut response_stream = false;
            let mut failure = None;
            let mut cursor = Cursor {
                request_id,
                ..Cursor::default()
            };
            let mut attempt = 0u32;
            loop {
                let opened = Instant::now();
                let opening_post = matches!(initial, Some(InitialResponse::Post { .. }));
                let result = (|| -> Result<bool, Error> {
                    match initial.take() {
                        Some(InitialResponse::Stream(mut body)) => {
                            response_stream = true;
                            read_events(&mut body, &send, &mut cursor)?;
                            return Ok(true);
                        }
                        Some(InitialResponse::Post {
                            message,
                            uses_auth_provider,
                        }) => {
                            let mut response = open(
                                &endpoint,
                                &shared,
                                "POST",
                                Some(&message),
                                None,
                                request_id.is_some(),
                            )?;
                            endpoint.check_post(&mut response, uses_auth_provider)?;
                            if request_id.is_none() {
                                return Ok(false);
                            }
                            if response.reply_content_type()? == "application/json" {
                                read_messages(&mut response.body, &send)?;
                                return Ok(false);
                            }
                            response_stream = true;
                            read_events(&mut response.body, &send, &mut cursor)?;
                            return Ok(true);
                        }
                        None => {}
                    }
                    let mut response =
                        open(&endpoint, &shared, "GET", None, cursor.id.as_deref(), false)?;
                    if response.status == 405 {
                        return Ok(false);
                    }
                    if response.status == 404 && endpoint.session.lock().unwrap().is_some() {
                        return Err("MCP session expired".into());
                    }
                    endpoint.check_post(&mut response, false)?;
                    if response.content_type() != "text/event-stream" {
                        return Err("Expected text/event-stream for MCP GET".into());
                    }
                    read_events(&mut response.body, &send, &mut cursor)?;
                    Ok(true)
                })();
                let mut state = shared.lock().unwrap();
                state.transfer.take();
                if state.closed {
                    return;
                }
                drop(state);
                if cursor.answered {
                    return;
                }
                match result {
                    Ok(false) if !response_stream => return,
                    Ok(false) => {}
                    Ok(true) => failure = None,
                    Err(e)
                        if (!opening_post || cursor.id.is_some())
                            && (e
                                .downcast_ref::<HttpError>()
                                .is_some_and(|http| http.transient() || http.status == Some(501))
                                || e.downcast_ref::<io::Error>().is_some_and(|e| {
                                    matches!(
                                        e.kind(),
                                        io::ErrorKind::UnexpectedEof
                                            | io::ErrorKind::ConnectionReset
                                            | io::ErrorKind::Interrupted
                                    )
                                })) => failure = Some(e.to_string()),
                    Err(e) => {
                        if response_stream {
                            send_response_stream_failure(&send, Some(&e.to_string()));
                        } else if request_id.is_some() {
                            let _ = send.send(Err(io::Error::other(e.to_string())));
                        } else {
                            eprintln!("Warning: MCP server event stream: {e}");
                        }
                        return;
                    }
                }
                if response_stream && (cursor.id.is_none() || attempt >= 5) {
                    send_response_stream_failure(&send, failure.as_deref());
                    return;
                }
                if cursor.received || opened.elapsed() > Duration::from_secs(30) {
                    attempt = 0;
                }
                cursor.received = false;
                if attempt >= 5 {
                    eprintln!("Warning: MCP server event stream dropped and could not be reopened");
                    return;
                }
                let delay = reopen_delay(cursor.retry, attempt, opened.elapsed());
                attempt += 1;
                if stopped.recv_timeout(delay) != Err(RecvTimeoutError::Timeout) {
                    return;
                }
            }
        });
        Self {
            state,
            events,
            stop: Some(stop),
            worker: Some(worker),
            join_on_drop,
        }
    }
}

/// The server's `retry` or a backoff. After a stream that ended at once, never less than half a
/// second: `retry: 0` would otherwise start a new curl over and over without pause.
fn reopen_delay(retry: Option<Duration>, attempt: u32, lasted: Duration) -> Duration {
    let delay = retry.unwrap_or(Duration::from_secs((1 << attempt).min(30)));
    if lasted < Duration::from_secs(1) {
        delay.max(Duration::from_millis(500))
    } else {
        delay
    }
}

fn send_response_stream_failure(send: &SyncSender<Message>, reason: Option<&str>) {
    let reason = reason.unwrap_or("stream ended without a response");
    let _ = send.send(Err(io::Error::other(format!(
        "MCP response stream failed: {reason}"
    ))));
}

fn open(
    endpoint: &Endpoint,
    shared: &Mutex<ListenerState>,
    method: &str,
    message: Option<&Value>,
    cursor: Option<&str>,
    deadline_managed_by_client: bool,
) -> Result<Response, Error> {
    let (_, response) = endpoint.authorized(|token| {
        let body = {
            let mut state = shared.lock().unwrap();
            if state.closed {
                return Err(
                    io::Error::new(io::ErrorKind::Interrupted, "MCP listener closed").into(),
                );
            }
            let (transfer, body) =
                endpoint.start(method, message, cursor, token, deadline_managed_by_client)?;
            state.transfer = Some(transfer);
            body
        };
        Ok(((), Response::read(body)?))
    })?;
    Ok(response)
}

impl Drop for Listener {
    fn drop(&mut self) {
        {
            let mut state = self.state.lock().unwrap();
            state.closed = true;
            state.transfer.take();
        }
        self.stop.take();
        // Release a writer backpressured on a full event queue before joining it.
        let (_, closed) = sync_channel(0);
        drop(std::mem::replace(&mut self.events, closed));
        // A new POST may still be resolving credentials. Closing the state
        // prevents a later transfer without waiting for the token lookup.
        if let Some(worker) = self.worker.take()
            && self.join_on_drop
        {
            let _ = worker.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_stream_that_ends_at_once_is_not_reopened_without_pause() {
        let now = Duration::ZERO;
        assert_eq!(reopen_delay(Some(now), 0, now), Duration::from_millis(500));
        assert_eq!(reopen_delay(Some(now), 0, Duration::from_secs(2)), now);
        assert_eq!(reopen_delay(Some(Duration::from_secs(3)), 0, now), Duration::from_secs(3));
    }
    #[test]
    fn incomplete_frame_advances_the_cursor_and_empty_id_is_preserved() {
        let (send, recv) = sync_channel(2);
        let mut cursor = Cursor::default();
        // Single-byte buffers split every CRLF, including the event boundary.
        let stream = b"id: first\r\ndata: one\r\n\r\nid: lost\rdata: partial";
        read_events(
            &mut BufReader::with_capacity(1, &stream[..]),
            &send,
            &mut cursor,
        )
        .unwrap();
        assert_eq!(recv.try_recv().unwrap().unwrap().1, "one");
        assert!(recv.try_recv().is_err());
        assert_eq!(cursor.id.as_deref(), Some("lost"));
        read_events(&mut &b"id:\rdata: two\r\r"[..], &send, &mut cursor).unwrap();
        assert_eq!(recv.try_recv().unwrap().unwrap().1, "two");
        assert_eq!(cursor.id.as_deref(), Some(""));
    }

    #[test]
    fn event_stream_tracks_cursor_and_dispatches_final_unterminated_reply() {
        let data = "\u{feff}id: cursor-1\r\nretry: 42\r\n\r\nevent: custom\ndata: skip\n\ndata: {\"jsonrpc\":\"2.0\",\ndata: \"id\":9,\"result\":{}}";
        let (send, recv) = sync_channel(2);
        let mut cursor = Cursor {
            request_id: Some(9),
            ..Cursor::default()
        };
        read_events(&mut data.as_bytes(), &send, &mut cursor).unwrap();
        assert_eq!(cursor.id.as_deref(), Some("cursor-1"));
        assert_eq!(cursor.retry, Some(Duration::from_millis(42)));
        assert!(cursor.answered);
        let message = recv.try_recv().unwrap().unwrap().1;
        assert_eq!(json::parse(&message).unwrap()["id"], 9);
        assert!(recv.try_recv().is_err());
    }
}
