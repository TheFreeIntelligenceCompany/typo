//! Safe Rust X11 clipboard reader for Linux.
//!
//! Pi's Linux native clipboard helper is `native/linux/src/linux-platform-x11.c`
//! (MIT, `packages/tui/native/linux/README.md`). It connects directly to an X11
//! server through libxcb and reads the `CLIPBOARD` selection for text and
//! images, with a two-second deadline and a 50 MiB cap. That helper is the
//! specification for this module. The C implementation is not linked and is
//! not part of the production binary: this is an independent, `unsafe`-free
//! client for the small part of the X11 wire protocol the helper uses, so the
//! Rust port keeps `unsafe_code = "forbid"` and needs no Node host, shared
//! library, or prebuilt binary at runtime.
//!
//! Behaviour that intentionally matches the helper:
//!
//! * Only X11 selections are read natively. Wayland reads stay on `wl-paste`;
//!   command-line reads are attempted first and native X11 is the fallback.
//! * `native_available` is `DISPLAY` being set, rechecked on every read. The
//!   display connection itself is lazy: no socket is opened until a paste.
//! * A failed connection/handshake is "unavailable" (no contents), while a
//!   failed selection transfer is an error. Empty selections and text-only
//!   selections have no image.
//! * `TARGETS` is preferred, with the same text and image target order. If the
//!   owner refuses `TARGETS`, text falls back to `UTF8_STRING`; images do not.
//! * `STRING` is decoded as Latin-1; everything else is UTF-8 (lossy, as the
//!   helper's `napi_create_string_utf8` is).
//! * Incremental (`INCR`) transfers validate every property's metadata before
//!   appending, share the two-second deadline, and stop at 50 MiB.
//!
//! Upstream acceptance tests are `packages/tui/test/native-clipboard-linux.test.ts`
//! and `packages/tui/test/fixtures/clipboard-x11-test.c`. The Rust acceptance
//! test is `tests/clipboard_native_linux.rs`; it uses private Xvfb and Weston
//! servers, the upstream C selection owner, and real `xclip`/`wl-copy`
//! transfers, never command mocks. Missing display dependencies are reported
//! and skipped (or fail with `PI_CLIPBOARD_ACCEPTANCE_REQUIRED=1`). The
//! upstream C sources are copied verbatim under `tests/fixtures/upstream-tui/`
//! for that test only; the runtime never links them.

use std::env;
use std::fs;
use std::io::{Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::time::{Duration, Instant};

const MAX_CLIPBOARD_BYTES: usize = 50 * 1024 * 1024;
const CLIPBOARD_TIMEOUT: Duration = Duration::from_secs(2);
const ERROR: &str = "Could not read X11 clipboard";

const ATOM_NONE: u32 = 0;
const ATOM_ATOM: u32 = 4;
const ATOM_STRING: u32 = 31;
const PROPERTY_CHANGE_MASK: u32 = 1 << 22;
const EVENT_MASK_ATTRIBUTE: u32 = 1 << 11;

const RESPONSE_ERROR: u8 = 0;
const RESPONSE_REPLY: u8 = 1;
const SELECTION_NOTIFY: u8 = 31;
const PROPERTY_NOTIFY: u8 = 28;
const PROPERTY_NEW_VALUE: u8 = 0;

const TEXT_TARGETS: [&str; 5] = [
    "text/plain;charset=utf-8",
    "text/plain;charset=UTF-8",
    "UTF8_STRING",
    "text/plain",
    "STRING",
];
const IMAGE_TARGETS: [&str; 6] = [
    "image/png",
    "image/jpeg",
    "image/webp",
    "image/gif",
    "image/bmp",
    "image/tiff",
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum X11Error {
    /// The display could not be reached or the setup handshake failed.
    Unavailable,
    /// The display answered, but the selection transfer failed or timed out.
    Transfer,
}

impl X11Error {
    fn transfer(self) -> String {
        match self {
            Self::Unavailable | Self::Transfer => ERROR.to_owned(),
        }
    }
}

/// True when Pi should try the native X11 helper. Mirrors
/// `getNativeClipboard()` on Linux: only `DISPLAY` is checked, and it is
/// rechecked on every read so a recovered display becomes usable again.
pub(crate) fn available() -> bool {
    cfg!(any(target_arch = "x86_64", target_arch = "aarch64")) && display_from_env().is_some()
}

/// Read clipboard text. `Ok(None)` means no text (including an unavailable
/// display); `Err` means the transfer failed.
pub(crate) fn read_text() -> Result<Option<String>, String> {
    match read_selection(false) {
        Ok(Some(contents)) => Ok(decode_text(&contents)),
        Ok(None) => Ok(None),
        Err(error) => Err(error.transfer()),
    }
}

/// Read clipboard image bytes. `Ok(None)` means no image; `Err` means the
/// transfer failed.
pub(crate) fn read_image() -> Result<Option<Vec<u8>>, String> {
    match read_selection(true) {
        Ok(Some(contents)) => Ok((!contents.data.is_empty()).then_some(contents.data)),
        Ok(None) => Ok(None),
        Err(error) => Err(error.transfer()),
    }
}

fn decode_text(contents: &Contents) -> Option<String> {
    if contents.data.is_empty() {
        return None;
    }
    if contents.latin1 {
        return Some(contents.data.iter().map(|byte| char::from(*byte)).collect());
    }
    Some(String::from_utf8_lossy(&contents.data).into_owned())
}

fn read_selection(image: bool) -> Result<Option<Contents>, X11Error> {
    if !available() {
        return Ok(None);
    }
    // One deadline covers connection setup, atom lookup, and the transfer.
    // Opening the display is the only step that can be "unavailable"; after
    // that every failure is a transfer error, matching the helper's
    // `open_clipboard` / `read_selection` split.
    let mut clipboard = match X11::open(Instant::now() + CLIPBOARD_TIMEOUT) {
        Ok(clipboard) => clipboard,
        Err(_) => return Ok(None),
    };
    clipboard.read(image)
}

#[derive(Debug)]
struct Contents {
    data: Vec<u8>,
    latin1: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Display {
    protocol: Option<DisplayProtocol>,
    host: String,
    number: u16,
    screen: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum DisplayProtocol {
    Unix,
    Tcp,
}

fn display_from_env() -> Option<Display> {
    let value = env::var("DISPLAY").ok()?;
    parse_display(&value)
}

fn parse_display(value: &str) -> Option<Display> {
    if value.is_empty() {
        return None;
    }
    let (protocol, rest) = match value.split_once('/') {
        Some((protocol, rest)) => (
            match protocol {
                "unix" => Some(DisplayProtocol::Unix),
                "tcp" | "inet" | "inet6" => Some(DisplayProtocol::Tcp),
                _ => return None,
            },
            rest,
        ),
        None => (None, value),
    };
    let colon = rest.rfind(':')?;
    let host = &rest[..colon];
    let after = &rest[colon + 1..];
    let (number, screen) = match after.split_once('.') {
        Some((number, screen)) => (number, screen),
        None => (after, "0"),
    };
    let number = number.parse().ok()?;
    let screen = screen.parse().ok()?;
    if host.is_empty() || host == "unix" {
        return Some(Display {
            protocol: Some(DisplayProtocol::Unix),
            host: String::new(),
            number,
            screen,
        });
    }
    if protocol == Some(DisplayProtocol::Unix) {
        return Some(Display {
            protocol,
            host: host.to_owned(),
            number,
            screen,
        });
    }
    Some(Display {
        protocol: protocol.or(Some(DisplayProtocol::Tcp)),
        host: host.trim_matches(['[', ']']).to_owned(),
        number,
        screen,
    })
}

enum Stream {
    Unix(UnixStream),
    Tcp(TcpStream),
}

impl Stream {
    fn set_read_timeout(&self, timeout: Duration) -> Result<(), ()> {
        match self {
            Self::Unix(stream) => stream.set_read_timeout(Some(timeout)).map_err(|_| ()),
            Self::Tcp(stream) => stream.set_read_timeout(Some(timeout)).map_err(|_| ()),
        }
    }

    fn set_write_timeout(&self, timeout: Duration) -> Result<(), ()> {
        match self {
            Self::Unix(stream) => stream.set_write_timeout(Some(timeout)).map_err(|_| ()),
            Self::Tcp(stream) => stream.set_write_timeout(Some(timeout)).map_err(|_| ()),
        }
    }
}

impl Read for Stream {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        match self {
            Self::Unix(stream) => stream.read(buf),
            Self::Tcp(stream) => stream.read(buf),
        }
    }
}

impl Write for Stream {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        match self {
            Self::Unix(stream) => stream.write(buf),
            Self::Tcp(stream) => stream.write(buf),
        }
    }

    fn flush(&mut self) -> std::io::Result<()> {
        match self {
            Self::Unix(stream) => stream.flush(),
            Self::Tcp(stream) => stream.flush(),
        }
    }
}

fn connect(display: &Display, deadline: Instant) -> Result<Stream, X11Error> {
    let tcp = match display.protocol {
        Some(DisplayProtocol::Unix) => false,
        Some(DisplayProtocol::Tcp) => true,
        None => !display.host.is_empty() && display.host != "unix",
    };
    if !tcp {
        let path = format!("/tmp/.X11-unix/X{}", display.number);
        return UnixStream::connect(path)
            .map(Stream::Unix)
            .map_err(|_| X11Error::Unavailable);
    }
    let port = 6000u16
        .checked_add(display.number)
        .ok_or(X11Error::Unavailable)?;
    let addresses = (display.host.as_str(), port)
        .to_socket_addrs()
        .map_err(|_| X11Error::Unavailable)?;
    let mut last = X11Error::Unavailable;
    for address in addresses {
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            break;
        }
        match TcpStream::connect_timeout(&address, remaining) {
            Ok(stream) => return Ok(Stream::Tcp(stream)),
            Err(_) => last = X11Error::Unavailable,
        }
    }
    Err(last)
}

struct X11 {
    stream: Stream,
    little: bool,
    root: u32,
    window: u32,
    clipboard: u32,
    property: u32,
    targets: u32,
    incr: u32,
    next_sequence: u16,
    deadline: Instant,
}

impl X11 {
    fn open(deadline: Instant) -> Result<Self, X11Error> {
        let display = display_from_env().ok_or(X11Error::Unavailable)?;
        let mut stream = connect(&display, deadline)?;
        let (little, root, base, _mask) = handshake(&mut stream, &display, deadline)?;
        let mut clipboard = Self {
            stream,
            little,
            root,
            window: base,
            clipboard: 0,
            property: 0,
            targets: 0,
            incr: 0,
            next_sequence: 0,
            deadline,
        };
        clipboard.clipboard = clipboard
            .intern("CLIPBOARD")
            .map_err(|_| X11Error::Unavailable)?;
        clipboard.property = clipboard
            .intern("PI_CLIPBOARD")
            .map_err(|_| X11Error::Unavailable)?;
        clipboard.targets = clipboard
            .intern("TARGETS")
            .map_err(|_| X11Error::Unavailable)?;
        clipboard.incr = clipboard
            .intern("INCR")
            .map_err(|_| X11Error::Unavailable)?;
        if [
            clipboard.clipboard,
            clipboard.property,
            clipboard.targets,
            clipboard.incr,
        ]
        .contains(&ATOM_NONE)
        {
            return Err(X11Error::Unavailable);
        }
        clipboard
            .create_window()
            .map_err(|_| X11Error::Unavailable)?;
        Ok(clipboard)
    }

    fn read(&mut self, image: bool) -> Result<Option<Contents>, X11Error> {
        let Some(target) = self.preferred_target(image)? else {
            return Ok(None);
        };
        let Some(property) = self.request_selection(target)? else {
            return Ok(None);
        };
        Ok(Some(Contents {
            latin1: property.kind == ATOM_STRING,
            data: property.data,
        }))
    }

    fn preferred_target(&mut self, image: bool) -> Result<Option<u32>, X11Error> {
        let names: &[&str] = if image { &IMAGE_TARGETS } else { &TEXT_TARGETS };
        let mut wanted = Vec::with_capacity(names.len());
        for name in names {
            let atom = self.intern(name);
            wanted.push(atom?);
        }
        if wanted.contains(&ATOM_NONE) {
            return Err(X11Error::Transfer);
        }
        let Some(targets) = self.request_selection(self.targets)? else {
            // A refused TARGETS is recoverable for text only. This mirrors
            // `preferred_target` in linux-platform-x11.c.
            return if image { Ok(None) } else { Ok(Some(wanted[2])) };
        };
        if targets.kind != ATOM_ATOM || targets.format != 32 {
            return Err(X11Error::Transfer);
        }
        let mut offered = Vec::with_capacity(targets.data.len() / 4);
        for chunk in targets.data.chunks_exact(4) {
            offered.push(u32::from_le_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]));
        }
        Ok(wanted.into_iter().find(|target| offered.contains(target)))
    }

    fn request_selection(&mut self, target: u32) -> Result<Option<Property>, X11Error> {
        self.delete_property()?;
        let sequence = self.send_convert_selection(target)?;
        let _ = sequence;
        loop {
            let event = self.wait_event(SELECTION_NOTIFY)?;
            let selection = self.u32(&event, 12).ok_or(X11Error::Transfer)?;
            let notified_target = self.u32(&event, 16).ok_or(X11Error::Transfer)?;
            if selection != self.clipboard || notified_target != target {
                continue;
            }
            let property = self.u32(&event, 20).ok_or(X11Error::Transfer)?;
            if property == ATOM_NONE {
                return Ok(None);
            }
            let property = self.get_property(false)?;
            if property.kind != self.incr {
                return Ok(Some(property));
            }
            // The INCR property itself is metadata, not clipboard data.
            // Deleting it tells the owner to send the first chunk; every
            // chunk is then deleted and validated in order.
            self.delete_property()?;
            return self.read_incremental_chunks().map(Some);
        }
    }

    fn read_incremental_chunks(&mut self) -> Result<Property, X11Error> {
        let mut result = Property {
            kind: ATOM_NONE,
            format: 0,
            items: 0,
            data: Vec::new(),
        };
        loop {
            let event = self.wait_event(PROPERTY_NOTIFY)?;
            let atom = self.u32(&event, 8).ok_or(X11Error::Transfer)?;
            let state = event.get(16).copied().ok_or(X11Error::Transfer)?;
            if atom != self.property || state != PROPERTY_NEW_VALUE {
                continue;
            }
            let chunk = self.get_property(true)?;
            append_property(&mut result, &chunk)?;
            if chunk.items == 0 {
                return Ok(result);
            }
        }
    }

    fn get_property(&mut self, delete: bool) -> Result<Property, X11Error> {
        let sequence = self.send_get_property(delete)?;
        let reply = self.wait_reply(sequence)?;
        let format = *reply.get(1).ok_or(X11Error::Transfer)?;
        let extra = self.u32(&reply, 4).ok_or(X11Error::Transfer)? as usize * 4;
        let kind = self.u32(&reply, 8).ok_or(X11Error::Transfer)?;
        let after = self.u32(&reply, 12).ok_or(X11Error::Transfer)?;
        let items = self.u32(&reply, 16).ok_or(X11Error::Transfer)?;
        let extra = extra.min(MAX_CLIPBOARD_BYTES + 64);
        if reply.len() < 32 + extra {
            return Err(X11Error::Transfer);
        }
        let length = (items as usize).saturating_mul(format as usize / 8);
        let valid = matches!(format, 8 | 16 | 32)
            && after == 0
            && kind != ATOM_NONE
            && length <= MAX_CLIPBOARD_BYTES
            && length <= extra;
        if !valid {
            return Err(X11Error::Transfer);
        }
        Ok(Property {
            kind,
            format,
            items,
            data: reply[32..32 + length].to_vec(),
        })
    }

    fn delete_property(&mut self) -> Result<(), X11Error> {
        let sequence = self.send_delete_property()?;
        let _ = sequence;
        Ok(())
    }

    fn create_window(&mut self) -> Result<(), X11Error> {
        let mut body = Writer::new(self.little);
        body.u32(self.window);
        body.u32(self.root);
        body.i16(0);
        body.i16(0);
        body.u16(1);
        body.u16(1);
        body.u16(0);
        body.u16(1); // InputOutput
        body.u32(0); // visual: CopyFromParent
        body.u32(EVENT_MASK_ATTRIBUTE);
        body.u32(PROPERTY_CHANGE_MASK);
        // CreateWindow carries the depth in the request's data byte.
        self.write_request(1, 0, &body.finish()).map(|_| ())
    }

    fn intern(&mut self, name: &str) -> Result<u32, X11Error> {
        let sequence = self.send_intern(name)?;
        let reply = self.wait_reply(sequence)?;
        self.u32(&reply, 8).ok_or(X11Error::Transfer)
    }

    fn send_intern(&mut self, name: &str) -> Result<u16, X11Error> {
        let mut body = Writer::new(self.little);
        body.u16(name.len() as u16);
        body.u16(0); // padding after the name length
        body.bytes(name.as_bytes());
        self.write_request(16, 0, &body.finish())
    }

    fn send_convert_selection(&mut self, target: u32) -> Result<u16, X11Error> {
        let mut body = Writer::new(self.little);
        body.u32(self.window);
        body.u32(self.clipboard);
        body.u32(target);
        body.u32(self.property);
        body.u32(0); // CurrentTime
        self.write_request(24, 0, &body.finish())
    }

    fn send_delete_property(&mut self) -> Result<u16, X11Error> {
        let mut body = Writer::new(self.little);
        body.u32(self.window);
        body.u32(self.property);
        self.write_request(19, 0, &body.finish())
    }

    fn send_get_property(&mut self, delete: bool) -> Result<u16, X11Error> {
        let mut body = Writer::new(self.little);
        body.u32(self.window);
        body.u32(self.property);
        body.u32(0); // AnyPropertyType
        body.u32(0); // offset
        body.u32((MAX_CLIPBOARD_BYTES / 4) as u32);
        self.write_request(20, u8::from(delete), &body.finish())
    }

    fn next_sequence(&mut self) -> u16 {
        self.next_sequence = self.next_sequence.wrapping_add(1);
        self.next_sequence
    }

    fn write_request(&mut self, opcode: u8, data: u8, body: &[u8]) -> Result<u16, X11Error> {
        let sequence = self.next_sequence();
        let length = 1 + body.len().div_ceil(4);
        if length > u16::MAX as usize {
            return Err(X11Error::Transfer);
        }
        let mut request = Vec::with_capacity(length * 4);
        request.push(opcode);
        request.push(data);
        if self.little {
            request.extend_from_slice(&(length as u16).to_le_bytes());
        } else {
            request.extend_from_slice(&(length as u16).to_be_bytes());
        }
        request.extend_from_slice(body);
        request.resize(length * 4, 0);
        write_all_deadline(&mut self.stream, &request, self.deadline)?;
        Ok(sequence)
    }

    fn wait_reply(&mut self, sequence: u16) -> Result<Vec<u8>, X11Error> {
        loop {
            let packet = self.read_packet()?;
            match packet.first().copied().unwrap_or(255) {
                RESPONSE_REPLY => {
                    let actual = self.u16(&packet, 2).ok_or(X11Error::Transfer)?;
                    if actual == sequence {
                        return Ok(packet);
                    }
                }
                RESPONSE_ERROR => {
                    let actual = self.u16(&packet, 2).ok_or(X11Error::Transfer)?;
                    if actual == sequence {
                        return Err(X11Error::Transfer);
                    }
                }
                // Events that arrive while waiting for a reply are stale:
                // selection requests are strictly sequential and a chunk
                // PropertyNotify cannot precede the GetProperty reply that
                // deleted the previous chunk.
                _ => {}
            }
        }
    }

    fn wait_event(&mut self, kind: u8) -> Result<Vec<u8>, X11Error> {
        loop {
            let packet = self.read_packet()?;
            let event = packet.first().copied().unwrap_or(255) & 0x7f;
            if event == kind {
                return Ok(packet);
            }
            // Ignore stale events; see wait_reply. SelectionNotify and
            // PropertyNotify are the only events this client waits for.
        }
    }

    fn read_packet(&mut self) -> Result<Vec<u8>, X11Error> {
        let mut header = [0u8; 8];
        read_exact_deadline(&mut self.stream, &mut header, self.deadline)?;
        // Only replies carry a length field at bytes 4..8. Core events and
        // errors are fixed 32-byte packets; those bytes are event data.
        let extra = if header[0] & 0x7f == RESPONSE_REPLY {
            self.u32(&header, 4).ok_or(X11Error::Transfer)? as usize * 4
        } else {
            0
        };
        if extra > MAX_CLIPBOARD_BYTES + 64 {
            return Err(X11Error::Transfer);
        }
        let mut packet = vec![0u8; 32 + extra];
        packet[..8].copy_from_slice(&header);
        read_exact_deadline(&mut self.stream, &mut packet[8..], self.deadline)?;
        Ok(packet)
    }

    fn u16(&self, bytes: &[u8], offset: usize) -> Option<u16> {
        read_u16(bytes, offset, self.little)
    }

    fn u32(&self, bytes: &[u8], offset: usize) -> Option<u32> {
        read_u32(bytes, offset, self.little)
    }
}

#[derive(Clone, Debug)]
struct Property {
    kind: u32,
    format: u8,
    items: u32,
    data: Vec<u8>,
}

/// Validate and append one incremental chunk. Port of `append_property` in
/// linux-platform-x11.c, including the terminating-chunk checks.
fn append_property(result: &mut Property, chunk: &Property) -> Result<(), X11Error> {
    let bytes = chunk.items as usize * (chunk.format as usize / 8);
    if !matches!(chunk.format, 8 | 16 | 32)
        || chunk.kind == ATOM_NONE
        || bytes != chunk.data.len()
        || (result.kind != ATOM_NONE
            && (result.kind != chunk.kind || result.format != chunk.format))
        || chunk.items > u32::MAX - result.items
        || chunk.data.len() > MAX_CLIPBOARD_BYTES - result.data.len()
    {
        return Err(X11Error::Transfer);
    }
    result.kind = chunk.kind;
    result.format = chunk.format;
    result.items += chunk.items;
    result.data.extend_from_slice(&chunk.data);
    Ok(())
}

struct Writer {
    bytes: Vec<u8>,
    little: bool,
}

impl Writer {
    fn new(little: bool) -> Self {
        Self {
            bytes: Vec::new(),
            little,
        }
    }

    fn u16(&mut self, value: u16) {
        self.bytes.extend_from_slice(&if self.little {
            value.to_le_bytes()
        } else {
            value.to_be_bytes()
        });
    }

    fn i16(&mut self, value: i16) {
        self.u16(value as u16);
    }

    fn u32(&mut self, value: u32) {
        self.bytes.extend_from_slice(&if self.little {
            value.to_le_bytes()
        } else {
            value.to_be_bytes()
        });
    }

    fn bytes(&mut self, value: &[u8]) {
        self.bytes.extend_from_slice(value);
    }

    fn finish(self) -> Vec<u8> {
        self.bytes
    }
}

fn read_u16(bytes: &[u8], offset: usize, little: bool) -> Option<u16> {
    let value: [u8; 2] = bytes.get(offset..offset + 2)?.try_into().ok()?;
    Some(if little {
        u16::from_le_bytes(value)
    } else {
        u16::from_be_bytes(value)
    })
}

fn read_u32(bytes: &[u8], offset: usize, little: bool) -> Option<u32> {
    let value: [u8; 4] = bytes.get(offset..offset + 4)?.try_into().ok()?;
    Some(if little {
        u32::from_le_bytes(value)
    } else {
        u32::from_be_bytes(value)
    })
}

fn read_exact_deadline(
    stream: &mut Stream,
    mut buffer: &mut [u8],
    deadline: Instant,
) -> Result<(), X11Error> {
    while !buffer.is_empty() {
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            return Err(X11Error::Transfer);
        }
        stream
            .set_read_timeout(remaining)
            .map_err(|_| X11Error::Transfer)?;
        match stream.read(buffer) {
            Ok(0) => return Err(X11Error::Transfer),
            Ok(count) => {
                let (_, rest) = buffer.split_at_mut(count);
                buffer = rest;
            }
            Err(error) if error.kind() == std::io::ErrorKind::Interrupted => {}
            Err(_) => return Err(X11Error::Transfer),
        }
    }
    Ok(())
}

fn write_all_deadline(
    stream: &mut Stream,
    mut buffer: &[u8],
    deadline: Instant,
) -> Result<(), X11Error> {
    while !buffer.is_empty() {
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            return Err(X11Error::Transfer);
        }
        stream
            .set_write_timeout(remaining)
            .map_err(|_| X11Error::Transfer)?;
        match stream.write(buffer) {
            Ok(0) => return Err(X11Error::Transfer),
            Ok(count) => buffer = &buffer[count..],
            Err(error) if error.kind() == std::io::ErrorKind::Interrupted => {}
            Err(_) => return Err(X11Error::Transfer),
        }
    }
    Ok(())
}

fn handshake(
    stream: &mut Stream,
    display: &Display,
    deadline: Instant,
) -> Result<(bool, u32, u32, u32), X11Error> {
    let (name, cookie) = authorization(display.number).unwrap_or_default();
    let mut request = Vec::new();
    request.push(b'l'); // little-endian client
    request.push(0); // unused
    request.extend_from_slice(&11u16.to_le_bytes());
    request.extend_from_slice(&0u16.to_le_bytes());
    request.extend_from_slice(&(name.len() as u16).to_le_bytes());
    request.extend_from_slice(&(cookie.len() as u16).to_le_bytes());
    request.extend_from_slice(&[0, 0]);
    request.extend_from_slice(&name);
    request.resize(request.len().div_ceil(4) * 4, 0);
    request.extend_from_slice(&cookie);
    request.resize(request.len().div_ceil(4) * 4, 0);
    write_all_deadline(stream, &request, deadline).map_err(|_| X11Error::Unavailable)?;

    let mut prefix = [0u8; 8];
    read_exact_deadline(stream, &mut prefix, deadline).map_err(|_| X11Error::Unavailable)?;
    if prefix[0] != 1 {
        // Failed setup: no retry is useful, and the helper reports an
        // unavailable display.
        return Err(X11Error::Unavailable);
    }
    let little = true;
    let additional = read_u16(&prefix, 6, little).ok_or(X11Error::Unavailable)? as usize * 4;
    if additional > 65536 {
        return Err(X11Error::Unavailable);
    }
    let mut setup = vec![0u8; additional];
    read_exact_deadline(stream, &mut setup, deadline).map_err(|_| X11Error::Unavailable)?;
    let (root, base, mask) = parse_setup(&setup, little, display.screen)?;
    Ok((little, root, base, mask))
}

fn parse_setup(setup: &[u8], little: bool, screen: usize) -> Result<(u32, u32, u32), X11Error> {
    let roots = *setup.get(20).ok_or(X11Error::Unavailable)? as usize;
    if screen >= roots {
        return Err(X11Error::Unavailable);
    }
    let base = read_u32(setup, 4, little).ok_or(X11Error::Unavailable)?;
    let mask = read_u32(setup, 8, little).ok_or(X11Error::Unavailable)?;
    let vendor = read_u16(setup, 16, little).ok_or(X11Error::Unavailable)? as usize;
    let formats = *setup.get(21).ok_or(X11Error::Unavailable)? as usize;
    let mut offset = 32usize.checked_add(vendor).ok_or(X11Error::Unavailable)?;
    offset = (offset + 3) & !3;
    offset = offset
        .checked_add(formats * 8)
        .ok_or(X11Error::Unavailable)?;
    for index in 0..=screen {
        if index == screen {
            let root = read_u32(setup, offset, little).ok_or(X11Error::Unavailable)?;
            return Ok((root, base, mask));
        }
        let depths = *setup.get(offset + 39).ok_or(X11Error::Unavailable)? as usize;
        let mut next = offset + 40;
        for _ in 0..depths {
            let visuals = read_u16(setup, next + 2, little).ok_or(X11Error::Unavailable)? as usize;
            next = next
                .checked_add(8 + visuals * 24)
                .ok_or(X11Error::Unavailable)?;
        }
        offset = next;
    }
    Err(X11Error::Unavailable)
}

/// Best-effort `MIT-MAGIC-COOKIE-1` lookup. Xvfb in the acceptance fixture uses
/// no authority; real desktops use `$XAUTHORITY` or `~/.Xauthority`. A missing
/// or unreadable file simply means an empty authorization, as with libxcb.
fn authorization(display: u16) -> Option<(Vec<u8>, Vec<u8>)> {
    let path = env::var_os("XAUTHORITY")
        .map(PathBuf::from)
        .or_else(|| env::var_os("HOME").map(|home| PathBuf::from(home).join(".Xauthority")))?;
    let bytes = fs::read(path).ok()?;
    let wanted_number = display.to_string();
    let mut offset = 0usize;
    while offset + 2 <= bytes.len() {
        let family = read_u16(&bytes, offset, false)?;
        offset += 2;
        let address = read_field(&bytes, &mut offset)?;
        let number = read_field(&bytes, &mut offset)?;
        let name = read_field(&bytes, &mut offset)?;
        let data = read_field(&bytes, &mut offset)?;
        let _ = address;
        if name == b"MIT-MAGIC-COOKIE-1"
            && number == wanted_number.as_bytes()
            && matches!(family, 0 | 256 | 65535)
        {
            return Some((name.to_vec(), data.to_vec()));
        }
    }
    None
}

fn read_field<'a>(bytes: &'a [u8], offset: &mut usize) -> Option<&'a [u8]> {
    let length = read_u16(bytes, *offset, false)? as usize;
    *offset += 2;
    let value = bytes.get(*offset..*offset + length)?;
    *offset += length;
    Some(value)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chunk(kind: u32, format: u8, items: u32, data: Vec<u8>) -> Property {
        Property {
            kind,
            format,
            items,
            data,
        }
    }

    #[test]
    fn incremental_selection_accepts_the_limit_and_rejects_the_next_byte() {
        let mut selection = Property {
            kind: ATOM_STRING,
            format: 8,
            items: (MAX_CLIPBOARD_BYTES - 1) as u32,
            data: vec![0; MAX_CLIPBOARD_BYTES - 1],
        };
        let byte = Property {
            kind: ATOM_STRING,
            format: 8,
            items: 1,
            data: vec![42],
        };
        assert!(append_property(&mut selection, &byte).is_ok());
        assert_eq!(selection.data.len(), MAX_CLIPBOARD_BYTES);
        assert!(append_property(&mut selection, &byte).is_err());
        assert_eq!(selection.items as usize, MAX_CLIPBOARD_BYTES);
    }

    #[test]
    fn validates_incremental_property_metadata_before_accumulating() {
        let atom = ATOM_STRING.to_le_bytes();
        let mut result = chunk(ATOM_NONE, 0, 0, Vec::new());
        let valid = chunk(ATOM_ATOM, 32, 1, atom.to_vec());
        assert!(append_property(&mut result, &valid).is_ok());
        assert!(append_property(&mut result, &valid).is_ok());
        assert_eq!(result.data.len(), 8);
        assert_eq!(result.items, 2);

        let mut wrong_format = valid.clone();
        wrong_format.format = 8;
        wrong_format.items = 4;
        assert!(append_property(&mut result, &wrong_format).is_err());

        let mut wrong_type = valid.clone();
        wrong_type.kind = ATOM_STRING;
        assert!(append_property(&mut result, &wrong_type).is_err());

        let mut short = valid.clone();
        short.data.pop();
        assert!(append_property(&mut result, &short).is_err());
        assert_eq!(result.data.len(), 8);
        assert_eq!(result.items, 2);

        let mut wrong_terminator = chunk(ATOM_ATOM, 8, 0, Vec::new());
        assert!(append_property(&mut result, &wrong_terminator).is_err());
        wrong_terminator.format = 32;
        assert!(append_property(&mut result, &wrong_terminator).is_ok());
    }

    #[test]
    fn parses_display_addresses() {
        assert_eq!(
            parse_display(":99"),
            Some(Display {
                protocol: Some(DisplayProtocol::Unix),
                host: String::new(),
                number: 99,
                screen: 0
            })
        );
        assert_eq!(
            parse_display("unix:1.2"),
            Some(Display {
                protocol: Some(DisplayProtocol::Unix),
                host: String::new(),
                number: 1,
                screen: 2
            })
        );
        assert_eq!(
            parse_display("127.0.0.1:12"),
            Some(Display {
                protocol: Some(DisplayProtocol::Tcp),
                host: "127.0.0.1".to_owned(),
                number: 12,
                screen: 0
            })
        );
        assert_eq!(
            parse_display("tcp/localhost:13.1"),
            Some(Display {
                protocol: Some(DisplayProtocol::Tcp),
                host: "localhost".to_owned(),
                number: 13,
                screen: 1
            })
        );
        assert_eq!(parse_display(""), None);
        assert_eq!(parse_display("nonsense"), None);
    }

    #[test]
    fn decodes_string_targets_as_latin1() {
        let latin1 = Contents {
            data: "café £ÿ".chars().map(|c| c as u32 as u8).collect(),
            latin1: true,
        };
        assert_eq!(decode_text(&latin1).as_deref(), Some("café £ÿ"));
        let utf8 = Contents {
            data: "café 日本語".as_bytes().to_vec(),
            latin1: false,
        };
        assert_eq!(decode_text(&utf8).as_deref(), Some("café 日本語"));
        assert_eq!(
            decode_text(&Contents {
                data: Vec::new(),
                latin1: false
            }),
            None
        );
    }
}
