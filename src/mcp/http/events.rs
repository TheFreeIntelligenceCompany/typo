use super::{Endpoint, HttpError, MAX_MESSAGE, Message, Response, Transfer, safe_value};
use crate::Error;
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
    let mut pending_id: Option<String> = None;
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
            // Accept an unterminated but complete reply for compatibility.
            // Partial frames must be replayed from the prior cursor.
            if eof && !answered {
                return Ok(());
            }
            if let Some(id) = pending_id.take() {
                cursor.id = (!id.is_empty()).then_some(id);
            }
            cursor.received |= !data.is_empty();
            if message {
                cursor.answered |= answered;
                data.pop();
                if send.send(Ok(std::mem::take(&mut data))).is_err() {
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
            "id" if safe_value(value) => pending_id = Some(value.into()),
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
}

impl Listener {
    pub(super) fn start(
        endpoint: Endpoint,
        initial: Option<(u64, Transfer, BufReader<ChildStdout>)>,
    ) -> Self {
        let (request_id, transfer, mut initial_body) = match initial {
            Some((id, transfer, body)) => (Some(id), Some(transfer), Some(body)),
            None => (None, None, None),
        };
        let state = Arc::new(Mutex::new(ListenerState {
            closed: false,
            transfer,
        }));
        let shared = Arc::clone(&state);
        let (send, events) = sync_channel(16);
        let (stop, stopped) = std::sync::mpsc::channel();
        let worker = thread::spawn(move || {
            let mut cursor = Cursor {
                request_id,
                ..Cursor::default()
            };
            let mut attempt = 0u32;
            loop {
                let opened = Instant::now();
                let result = (|| -> Result<bool, Error> {
                    if let Some(mut body) = initial_body.take() {
                        read_events(&mut body, &send, &mut cursor)?;
                        return Ok(true);
                    }
                    let (_, mut response) = endpoint.authorized(|token| {
                        let body = {
                            let mut state = shared.lock().unwrap();
                            if state.closed {
                                return Err(io::Error::new(
                                    io::ErrorKind::Interrupted,
                                    "MCP listener closed",
                                )
                                .into());
                            }
                            let (transfer, body) =
                                endpoint.start("GET", None, cursor.id.as_deref(), token)?;
                            state.transfer = Some(transfer);
                            body
                        };
                        Ok(((), Response::read(body)?))
                    })?;
                    if response.status == 405 {
                        return Ok(false);
                    }
                    if !(200..300).contains(&response.status) {
                        return Err(HttpError {
                            status: Some(response.status),
                            message: "MCP server event stream failed".into(),
                        }
                        .into());
                    }
                    endpoint.capture_session(&response)?;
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
                    Ok(false) => return,
                    Ok(true) => {}
                    Err(e)
                        if e.downcast_ref::<HttpError>()
                            .is_some_and(HttpError::transient)
                            || e.downcast_ref::<io::Error>().is_some_and(|e| {
                                matches!(
                                    e.kind(),
                                    io::ErrorKind::UnexpectedEof
                                        | io::ErrorKind::ConnectionReset
                                        | io::ErrorKind::Interrupted
                                )
                            }) => {}
                    Err(e) => {
                        if request_id.is_some() {
                            let _ = send.send(Err(io::Error::other(e.to_string())));
                        } else {
                            eprintln!("Warning: MCP server event stream: {e}");
                        }
                        return;
                    }
                }
                if request_id.is_some() && cursor.id.is_none() {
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
                let delay = cursor
                    .retry
                    .unwrap_or(Duration::from_secs((1 << attempt).min(30)));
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
        }
    }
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
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn incomplete_frame_keeps_prior_cursor_and_empty_id_clears_it() {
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
        assert_eq!(recv.try_recv().unwrap().unwrap(), "one");
        assert!(recv.try_recv().is_err());
        assert_eq!(cursor.id.as_deref(), Some("first"));
        read_events(&mut &b"id:\rdata: two\r\r"[..], &send, &mut cursor).unwrap();
        assert_eq!(recv.try_recv().unwrap().unwrap(), "two");
        assert!(cursor.id.is_none());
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
        let message = recv.try_recv().unwrap().unwrap();
        assert_eq!(json::parse(&message).unwrap()["id"], 9);
        assert!(recv.try_recv().is_err());
    }
}
