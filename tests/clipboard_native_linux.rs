//! Real-display acceptance tests for the Linux native clipboard fallback.
//!
//! The native backend is a private X11 client (`src/clipboard_native_linux.rs`),
//! so the only meaningful validation uses a real X server. Each test starts its
//! own Xvfb display, writes selections with real `xclip` or the upstream C
//! selection owner, and reads them through a child process that includes the
//! production module. Wayland coverage starts a private Weston compositor and
//! exercises the real `wl-copy`/`wl-paste` command path, which native reads must
//! not replace.
//!
//! Missing `cc`, XCB headers, `Xvfb`, `xclip`, or Weston are reported. They make
//! the test skip unless `PI_CLIPBOARD_ACCEPTANCE_REQUIRED=1`, which turns a
//! missing dependency into a failure instead of counting a mock as validation.
//!
//! Upstream specification: `packages/tui/test/native-clipboard-linux.test.ts`
//! and `packages/tui/test/fixtures/clipboard-x11-test.c` (vendored, test-only,
//! under `tests/fixtures/upstream-tui/`).

#![cfg(target_os = "linux")]

#[path = "../src/clipboard_command.rs"]
#[allow(dead_code)]
mod clipboard_command;

#[path = "../src/clipboard_native_linux.rs"]
#[allow(dead_code)]
mod clipboard_native_linux;

use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread;
use std::time::{Duration, Instant};

const FIXTURE_SOURCE: &str = "tests/fixtures/upstream-tui/test/fixtures/clipboard-x11-test.c";
const CHILD_TEST: &str = "read_selection_child";

static NEXT_DIRECTORY: AtomicUsize = AtomicUsize::new(0);

fn required() -> bool {
    std::env::var_os("PI_CLIPBOARD_ACCEPTANCE_REQUIRED").is_some()
}

/// Report a missing dependency. Returning `true` means the caller should stop.
fn skip(reason: &str) -> bool {
    if required() {
        panic!("missing display dependency: {reason}");
    }
    eprintln!("skipped Linux clipboard acceptance test: {reason}");
    true
}

fn command_exists(program: &str) -> bool {
    Command::new("sh")
        .args(["-c", &format!("command -v -- {program}")])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|status| status.success())
}

fn xcb_headers_available() -> bool {
    Command::new("pkg-config")
        .args(["--exists", "xcb"])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|status| status.success())
}

fn supported_architecture() -> bool {
    cfg!(any(target_arch = "x86_64", target_arch = "aarch64"))
}

fn x11_dependencies(reason: &str) -> bool {
    if !supported_architecture() {
        return skip(&format!("{reason}: unsupported Linux architecture"));
    }
    for program in ["cc", "Xvfb", "xclip"] {
        if !command_exists(program) {
            return skip(&format!("{reason}: {program} is unavailable"));
        }
    }
    if !xcb_headers_available() {
        return skip(&format!("{reason}: pkg-config xcb headers are unavailable"));
    }
    false
}

fn wayland_dependencies(reason: &str) -> bool {
    if !supported_architecture() {
        return skip(&format!("{reason}: unsupported Linux architecture"));
    }
    for program in ["Xvfb", "weston", "wl-copy", "wl-paste"] {
        if !command_exists(program) {
            return skip(&format!("{reason}: {program} is unavailable"));
        }
    }
    false
}

fn temporary_directory(prefix: &str) -> PathBuf {
    let serial = NEXT_DIRECTORY.fetch_add(1, Ordering::Relaxed);
    let path = std::env::temp_dir().join(format!("pi-{prefix}-{}-{serial}", std::process::id()));
    let _ = fs::remove_dir_all(&path);
    fs::create_dir_all(&path).expect("create isolated clipboard test directory");
    path
}

struct Xvfb {
    child: Child,
    display: String,
}

impl Xvfb {
    fn start(work: &Path) -> Self {
        let mut child = Command::new("Xvfb")
            .args([
                "-displayfd",
                "1",
                "-screen",
                "0",
                "640x480x24",
                "-nolisten",
                "tcp",
                "-noreset",
            ])
            .stdout(Stdio::piped())
            .stderr(Stdio::from(
                fs::File::create(work.join("xvfb.log")).expect("Xvfb log"),
            ))
            .spawn()
            .expect("start Xvfb");
        let stdout = child.stdout.take().expect("Xvfb stdout");
        let mut reader = BufReader::new(stdout);
        let mut line = String::new();
        let read = reader.read_line(&mut line).expect("read Xvfb display");
        if read == 0 {
            let status = child.wait();
            panic!("Xvfb exited before publishing a display: {status:?}");
        }
        let display = format!(":{}", line.trim());
        Self { child, display }
    }

    fn display(&self) -> &str {
        &self.display
    }

    fn kill(&mut self) {
        if self.child.try_wait().ok().flatten().is_none() {
            let _ = self.child.kill();
        }
        let _ = self.child.wait();
    }
}

impl Drop for Xvfb {
    fn drop(&mut self) {
        self.kill();
    }
}

struct X11Fixture {
    directory: PathBuf,
    binary: PathBuf,
}

impl X11Fixture {
    fn build() -> Self {
        let directory = temporary_directory("clipboard-x11");
        let binary = directory.join("x11-test");
        let source = Path::new(env!("CARGO_MANIFEST_DIR")).join(FIXTURE_SOURCE);
        let status = Command::new("cc")
            .args([
                "-std=c11",
                "-D_POSIX_C_SOURCE=200809L",
                "-Wall",
                "-Wextra",
                "-Werror",
                "-pthread",
            ])
            .arg(source)
            .args(["-lxcb", "-ldl", "-o"])
            .arg(&binary)
            .status()
            .expect("run the C compiler");
        assert!(status.success(), "compile the upstream X11 fixture");
        Self { directory, binary }
    }

    fn binary(&self) -> &Path {
        &self.binary
    }

    fn check_metadata(&self) {
        let output = Command::new(&self.binary)
            .arg("metadata")
            .output()
            .expect("run upstream metadata fixture");
        assert!(output.status.success(), "upstream metadata fixture failed");
        assert_eq!(String::from_utf8_lossy(&output.stdout).trim(), "validated");
    }
}

impl Drop for X11Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.directory);
    }
}

struct Owner {
    child: Child,
    stdout: BufReader<std::process::ChildStdout>,
}

impl Owner {
    fn start(binary: &Path, mode: &str, display: &str) -> Self {
        let mut child = Command::new(binary)
            .arg(mode)
            .env("DISPLAY", display)
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .expect("start X11 selection owner");
        let stdout = child.stdout.take().expect("owner stdout");
        let mut owner = Self {
            child,
            stdout: BufReader::new(stdout),
        };
        assert_eq!(owner.next_line(), "ready");
        owner
    }

    fn next_line(&mut self) -> String {
        let mut line = String::new();
        let read = self.stdout.read_line(&mut line).expect("read owner output");
        assert!(read > 0, "selection owner exited unexpectedly");
        line.trim().to_owned()
    }

    fn wait_for_request(&mut self) {
        while self.next_line() != "requested" {}
    }
}

impl Drop for Owner {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[derive(Debug, PartialEq, Eq)]
enum Outcome {
    Bytes(Vec<u8>),
    Empty,
    Error(String),
}

impl Outcome {
    fn bytes(&self) -> Option<&[u8]> {
        match self {
            Self::Bytes(bytes) => Some(bytes),
            Self::Empty | Self::Error(_) => None,
        }
    }
}

struct ChildRead {
    available: bool,
    elapsed: Duration,
    outcome: Outcome,
}

fn read_through_child(
    display: Option<&str>,
    mode: &str,
    output: &Path,
    environment: &[(&str, &str)],
) -> ChildRead {
    let _ = fs::remove_file(output);
    let mut command = Command::new(std::env::current_exe().expect("test executable"));
    command
        .args(["--ignored", "--exact", CHILD_TEST, "--nocapture"])
        .env_remove("DISPLAY")
        .env_remove("WAYLAND_DISPLAY")
        .env_remove("XDG_RUNTIME_DIR")
        .env("PI_CLIPBOARD_CHILD", mode)
        .env("PI_CLIPBOARD_OUT", output);
    if let Some(display) = display {
        command.env("DISPLAY", display);
    }
    for (key, value) in environment {
        command.env(key, value);
    }
    let started = Instant::now();
    let result = command.output().expect("run clipboard reader child");
    let elapsed = started.elapsed();
    let stdout = String::from_utf8_lossy(&result.stdout);
    let stderr = String::from_utf8_lossy(&result.stderr);
    assert!(
        result.status.success(),
        "clipboard reader child failed: {stderr}\n{stdout}"
    );
    let available = stdout
        .lines()
        .find_map(|line| line.strip_prefix("AVAILABLE:"))
        .and_then(|value| match value {
            "1" => Some(true),
            "0" => Some(false),
            _ => None,
        })
        .expect("child reports native availability");
    let outcome = stdout
        .lines()
        .find_map(|line| line.strip_prefix("RESULT:"))
        .expect("child reports a result");
    let outcome = if outcome == "ok" {
        Outcome::Bytes(fs::read(output).expect("read child clipboard bytes"))
    } else if outcome == "empty" {
        Outcome::Empty
    } else if let Some(error) = outcome.strip_prefix("error:") {
        Outcome::Error(error.to_owned())
    } else {
        panic!("unknown child result: {outcome}");
    };
    ChildRead {
        available,
        elapsed,
        outcome,
    }
}

fn read_text(display: &str, output: &Path) -> ChildRead {
    read_through_child(Some(display), "text", output, &[])
}

fn read_image(display: &str, output: &Path) -> ChildRead {
    read_through_child(Some(display), "image", output, &[])
}

fn write_xclip(display: &str, target: &str, bytes: &[u8]) {
    let mut child = Command::new("xclip")
        .args(["-selection", "clipboard", "-in", "-t", target])
        .env("DISPLAY", display)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .expect("start xclip writer");
    child
        .stdin
        .take()
        .expect("xclip stdin")
        .write_all(bytes)
        .expect("write xclip selection");
    let status = child.wait().expect("wait for xclip");
    assert!(status.success(), "xclip failed for target {target}");
    wait_for_xclip_owner(display, target);
}

/// `xclip` forks its selection owner. Wait until the replacement owner
/// advertises the target so a read cannot race the previous selection.
fn wait_for_xclip_owner(display: &str, target: &str) {
    let deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < deadline {
        let types = Command::new("xclip")
            .args(["-selection", "clipboard", "-o", "-t", "TARGETS"])
            .env("DISPLAY", display)
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .output();
        if types.is_ok_and(|output| {
            output.status.success()
                && String::from_utf8_lossy(&output.stdout)
                    .lines()
                    .any(|line| line.trim() == target)
        }) {
            return;
        }
        thread::sleep(Duration::from_millis(10));
    }
    panic!("xclip did not advertise {target} before the deadline");
}

fn assert_bytes(read: &ChildRead, expected: &[u8], label: &str) {
    assert_bytes_with_availability(read, expected, label, true);
}

/// Mirrors the upstream assertion that a failed transfer is an exception and
/// not an unavailable display: the child reports the helper's transfer error.
fn assert_transfer_error(read: &ChildRead, label: &str) {
    match &read.outcome {
        Outcome::Error(message) => assert!(
            message.contains("X11 clipboard"),
            "{label}: unexpected error {message:?}"
        ),
        other => panic!("{label}: expected a transfer error, got {other:?}"),
    }
}

fn assert_bytes_with_availability(read: &ChildRead, expected: &[u8], label: &str, available: bool) {
    let actual = read
        .outcome
        .bytes()
        .unwrap_or_else(|| panic!("{label}: expected bytes, got {:?}", read.outcome));
    assert_eq!(actual.len(), expected.len(), "{label}: length");
    assert!(actual == expected, "{label}: contents differ");
    assert_eq!(read.available, available, "{label}: native availability");
}

#[test]
fn empty_selections_and_text_only_selections_have_no_image() {
    if x11_dependencies("empty selections") {
        return;
    }
    let work = temporary_directory("clipboard-empty");
    let xvfb = Xvfb::start(&work);
    let output = work.join("read.bin");

    let text = read_text(xvfb.display(), &output);
    assert!(text.available);
    assert_eq!(text.outcome, Outcome::Empty);

    let image = read_image(xvfb.display(), &output);
    assert!(image.available);
    assert_eq!(image.outcome, Outcome::Empty);

    write_xclip(xvfb.display(), "UTF8_STRING", b"text only");
    let image = read_image(xvfb.display(), &output);
    assert!(image.available);
    assert_eq!(image.outcome, Outcome::Empty);

    let _ = fs::remove_dir_all(work);
}

#[test]
fn native_available_requires_display() {
    if x11_dependencies("availability") {
        return;
    }
    let work = temporary_directory("clipboard-unavailable");
    let output = work.join("read.bin");
    let read = read_through_child(None, "text", &output, &[]);
    assert!(!read.available, "DISPLAY is required");
    assert_eq!(read.outcome, Outcome::Empty);
    let _ = fs::remove_dir_all(work);
}

#[test]
fn rejects_oversized_incremental_selections_and_reads_the_next_owner() {
    if x11_dependencies("selection size limit") {
        return;
    }
    let work = temporary_directory("clipboard-limit");
    let xvfb = Xvfb::start(&work);
    let output = work.join("read.bin");
    let oversized = vec![b'x'; 50 * 1024 * 1024 + 1];
    write_xclip(xvfb.display(), "UTF8_STRING", &oversized);
    let read = read_text(xvfb.display(), &output);
    assert!(read.available);
    assert!(matches!(read.outcome, Outcome::Error(_)));
    write_xclip(xvfb.display(), "UTF8_STRING", b"next owner");
    assert_bytes(&read_text(xvfb.display(), &output), b"next owner", "after oversized selection");
    let _ = fs::remove_dir_all(work);
}

#[test]
fn reads_utf8_latin1_and_large_incremental_text_and_images() {
    if x11_dependencies("text and image transfers") {
        return;
    }
    let work = temporary_directory("clipboard-transfers");
    let xvfb = Xvfb::start(&work);
    let output = work.join("read.bin");

    write_xclip(xvfb.display(), "UTF8_STRING", "café 日本語".as_bytes());
    let text = read_text(xvfb.display(), &output);
    assert_bytes(&text, "café 日本語".as_bytes(), "UTF-8 selection");

    write_xclip(
        xvfb.display(),
        "STRING",
        &"café £ÿ"
            .chars()
            .map(|c| c as u32 as u8)
            .collect::<Vec<_>>(),
    );
    let latin1 = read_text(xvfb.display(), &output);
    assert_bytes(&latin1, "café £ÿ".as_bytes(), "Latin-1 STRING");

    let large_text = vec![b'x'; 4 * 1024 * 1024];
    write_xclip(xvfb.display(), "UTF8_STRING", &large_text);
    let text = read_text(xvfb.display(), &output);
    assert_bytes(&text, &large_text, "incremental UTF-8 selection");

    let large_image = vec![123u8; 4 * 1024 * 1024];
    write_xclip(xvfb.display(), "image/png", &large_image);
    let image = read_image(xvfb.display(), &output);
    assert_bytes(&image, &large_image, "incremental image selection");

    let _ = fs::remove_dir_all(work);
}

#[test]
fn reads_utf8_string_when_targets_is_refused() {
    if x11_dependencies("refused TARGETS") {
        return;
    }
    let work = temporary_directory("clipboard-direct");
    let xvfb = Xvfb::start(&work);
    let fixture = X11Fixture::build();
    fixture.check_metadata();
    let _owner = Owner::start(fixture.binary(), "direct-text", xvfb.display());
    let output = work.join("read.bin");

    let text = read_text(xvfb.display(), &output);
    assert_bytes(&text, "café 日本語".as_bytes(), "direct UTF8_STRING");

    let _ = fs::remove_dir_all(work);
}

#[test]
fn stalled_connection_setup_is_unavailable_within_the_deadline() {
    if x11_dependencies("stalled setup") {
        return;
    }
    let work = temporary_directory("clipboard-stalled");
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind stalled X11 server");
    let port = listener.local_addr().expect("listener address").port();
    assert!(port > 6000, "X11 display port must exceed 6000");
    let display = format!("127.0.0.1:{}", port - 6000);
    let server = thread::spawn(move || {
        let mut observed = Vec::new();
        // Upstream runs the text and image reads against separate stalled
        // servers; one listener accepts both in sequence.
        for _ in 0..2 {
            let (mut stream, _) = listener.accept().expect("accept X11 setup");
            stream
                .set_read_timeout(Some(Duration::from_secs(5)))
                .expect("setup read timeout");
            let mut request = [0u8; 1024];
            let read = stream.read(&mut request).expect("read X11 setup request");
            // Accept setup bytes and never reply: the reader must time out and
            // close the failed connection instead of leaving it open.
            let mut closed = false;
            let wait = Instant::now() + Duration::from_secs(5);
            while Instant::now() < wait {
                match stream.read(&mut [0u8; 1]) {
                    Ok(0) => {
                        closed = true;
                        break;
                    }
                    Ok(_) => {}
                    Err(error)
                        if error.kind() == std::io::ErrorKind::WouldBlock
                            || error.kind() == std::io::ErrorKind::TimedOut => {}
                    Err(_) => break,
                }
            }
            observed.push((read, closed));
        }
        observed
    });
    let output = work.join("read.bin");
    let started = Instant::now();
    let text = read_text(&display, &output);
    let elapsed = started.elapsed();
    assert!(text.available, "DISPLAY is set");
    assert_eq!(
        text.outcome,
        Outcome::Empty,
        "setup failure is unavailable"
    );
    assert!(
        elapsed < Duration::from_millis(3500),
        "stalled setup took {elapsed:?}"
    );
    let started = Instant::now();
    let image = read_image(&display, &output);
    let elapsed = started.elapsed();
    assert!(image.available, "DISPLAY is set");
    assert_eq!(
        image.outcome,
        Outcome::Empty,
        "setup failure is unavailable for images"
    );
    assert!(
        elapsed < Duration::from_millis(3500),
        "stalled image setup took {elapsed:?}"
    );
    let observed = server.join().expect("stalled server");
    assert_eq!(observed.len(), 2, "both reads reached the stalled server");
    for (read, closed) in observed {
        assert!(read > 0, "the reader must reach the stalled X11 server");
        assert!(closed, "the failed connection must be closed");
    }
    let _ = fs::remove_dir_all(work);
}

#[test]
fn transfer_timeout_and_disconnect_are_errors_within_the_deadline() {
    if x11_dependencies("transfer deadlines") {
        return;
    }
    let work = temporary_directory("clipboard-deadline");
    let fixture = X11Fixture::build();
    let output = work.join("read.bin");

    let xvfb = Xvfb::start(&work);
    let _owner = Owner::start(fixture.binary(), "idle", xvfb.display());
    let started = Instant::now();
    let timeout = read_text(xvfb.display(), &output);
    let elapsed = started.elapsed();
    assert_transfer_error(&timeout, "idle transfer");
    assert!(
        elapsed < Duration::from_millis(3500),
        "idle transfer took {elapsed:?}"
    );

    let mut xvfb = Xvfb::start(&work);
    let mut owner = Owner::start(fixture.binary(), "idle", xvfb.display());
    let reader = thread::spawn({
        let display = xvfb.display().to_owned();
        let output = output.clone();
        move || read_text(&display, &output)
    });
    owner.wait_for_request();
    xvfb.kill();
    let disconnected = reader.join().expect("reader thread");
    assert_transfer_error(&disconnected, "disconnected transfer");
    assert!(
        disconnected.elapsed < Duration::from_millis(3500),
        "disconnected transfer took {:?}",
        disconnected.elapsed
    );

    let _ = fs::remove_dir_all(work);
}

#[test]
fn invalid_incremental_metadata_is_an_error_and_the_next_read_recovers() {
    if x11_dependencies("invalid incremental metadata") {
        return;
    }
    let work = temporary_directory("clipboard-invalid");
    let xvfb = Xvfb::start(&work);
    let fixture = X11Fixture::build();
    let output = work.join("read.bin");

    let owner = Owner::start(fixture.binary(), "invalid", xvfb.display());
    let invalid = read_text(xvfb.display(), &output);
    assert!(matches!(invalid.outcome, Outcome::Error(_)));
    assert!(invalid.elapsed < Duration::from_millis(3500));
    drop(owner);

    let owner = Owner::start(fixture.binary(), "invalid", xvfb.display());
    let invalid = read_image(xvfb.display(), &output);
    assert!(matches!(invalid.outcome, Outcome::Error(_)));
    assert!(invalid.elapsed < Duration::from_millis(3500));
    drop(owner);

    let image = vec![7u8; 4096];
    write_xclip(xvfb.display(), "image/png", &image);
    let recovered = read_image(xvfb.display(), &output);
    assert_bytes(&recovered, &image, "image read after invalid metadata");

    write_xclip(xvfb.display(), "UTF8_STRING", b"recovered");
    let recovered = read_text(xvfb.display(), &output);
    assert_bytes(&recovered, b"recovered", "text read after invalid metadata");

    let _ = fs::remove_dir_all(work);
}

#[test]
fn partial_incremental_transfer_times_out_and_the_next_read_recovers() {
    if x11_dependencies("partial incremental transfer") {
        return;
    }
    let work = temporary_directory("clipboard-partial");
    let xvfb = Xvfb::start(&work);
    let fixture = X11Fixture::build();
    let output = work.join("read.bin");

    let owner = Owner::start(fixture.binary(), "partial", xvfb.display());
    let partial = read_text(xvfb.display(), &output);
    assert_transfer_error(&partial, "partial text transfer");
    assert!(
        partial.elapsed < Duration::from_millis(3500),
        "partial text transfer took {:?}",
        partial.elapsed
    );
    drop(owner);

    let owner = Owner::start(fixture.binary(), "partial", xvfb.display());
    let partial = read_image(xvfb.display(), &output);
    assert_transfer_error(&partial, "partial image transfer");
    assert!(
        partial.elapsed < Duration::from_millis(3500),
        "partial image transfer took {:?}",
        partial.elapsed
    );
    drop(owner);

    let image = vec![9u8; 4096];
    write_xclip(xvfb.display(), "image/png", &image);
    let recovered = read_image(xvfb.display(), &output);
    assert_bytes(&recovered, &image, "image read after partial transfer");

    write_xclip(xvfb.display(), "UTF8_STRING", b"recovered");
    let recovered = read_text(xvfb.display(), &output);
    assert_bytes(&recovered, b"recovered", "text read after partial transfer");

    let _ = fs::remove_dir_all(work);
}

struct Weston {
    child: Child,
    runtime: PathBuf,
}

impl Weston {
    fn start(xvfb: &Xvfb, work: &Path) -> Self {
        use std::os::unix::fs::PermissionsExt;

        let runtime = work.join("wayland-runtime");
        fs::create_dir_all(&runtime).expect("create Wayland runtime directory");
        fs::set_permissions(&runtime, fs::Permissions::from_mode(0o700))
            .expect("secure Wayland runtime directory");
        let child = Command::new("weston")
            .args([
                "--backend=x11-backend.so",
                "--socket=wayland-pi-acceptance",
                "--width=320",
                "--height=240",
                "--idle-time=0",
            ])
            .env("DISPLAY", xvfb.display())
            .env("XDG_RUNTIME_DIR", &runtime)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .expect("start private Weston compositor");
        let socket = runtime.join("wayland-pi-acceptance");
        let deadline = Instant::now() + Duration::from_secs(5);
        while !socket.exists() {
            assert!(
                Instant::now() < deadline,
                "Weston did not publish its Wayland socket"
            );
            thread::sleep(Duration::from_millis(20));
        }
        Self { child, runtime }
    }
}

impl Drop for Weston {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn write_wayland(runtime: &Path, target: &str, bytes: &[u8]) {
    let mut child = Command::new("wl-copy")
        .args(["--type", target])
        .env("XDG_RUNTIME_DIR", runtime)
        .env("WAYLAND_DISPLAY", "wayland-pi-acceptance")
        .env_remove("DISPLAY")
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .expect("start wl-copy");
    child
        .stdin
        .take()
        .expect("wl-copy stdin")
        .write_all(bytes)
        .expect("write Wayland selection");
    let status = child.wait().expect("wait for wl-copy");
    assert!(status.success(), "wl-copy failed for target {target}");
    wait_for_wayland_owner(runtime, target);
}

/// `wl-copy` forks its selection owner. Wait until the new owner advertises the
/// target so a read cannot race the previous selection.
fn wait_for_wayland_owner(runtime: &Path, target: &str) {
    let deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < deadline {
        let types = Command::new("wl-paste")
            .arg("--list-types")
            .env("XDG_RUNTIME_DIR", runtime)
            .env("WAYLAND_DISPLAY", "wayland-pi-acceptance")
            .env_remove("DISPLAY")
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .output();
        if types.is_ok_and(|output| {
            output.status.success()
                && String::from_utf8_lossy(&output.stdout)
                    .lines()
                    .any(|line| line.trim() == target)
        }) {
            return;
        }
        thread::sleep(Duration::from_millis(10));
    }
    panic!("wl-copy did not advertise {target} before the deadline");
}

#[test]
fn wayland_external_commands_read_private_selections_without_native_x11() {
    if wayland_dependencies("Wayland command path") {
        return;
    }
    let work = temporary_directory("clipboard-wayland");

    // A display is required for Weston's X11 backend, but the reader child is
    // given only the Wayland socket, matching a Wayland session without XWayland.
    let xvfb = Xvfb::start(&work);
    let weston = Weston::start(&xvfb, &work);
    let output = work.join("read.bin");
    let environment = [
        (
            "XDG_RUNTIME_DIR",
            weston.runtime.to_str().expect("runtime path"),
        ),
        ("WAYLAND_DISPLAY", "wayland-pi-acceptance"),
    ];

    write_wayland(
        &weston.runtime,
        "text/plain;charset=utf-8",
        "café 日本語".as_bytes(),
    );
    let text = read_through_child(None, "wayland-text", &output, &environment);
    assert!(!text.available, "native X11 is unavailable without DISPLAY");
    assert_eq!(
        text.outcome,
        Outcome::Bytes("café 日本語".as_bytes().to_vec())
    );

    let expected = vec![42u8; 64 * 1024];
    write_wayland(&weston.runtime, "image/png", &expected);
    let image = read_through_child(None, "wayland-image", &output, &environment);
    assert!(
        !image.available,
        "native X11 is unavailable without DISPLAY"
    );
    assert_bytes_with_availability(&image, &expected, "Wayland image", false);

    drop(weston);
    drop(xvfb);
    let _ = fs::remove_dir_all(work);
}

/// Child-process entry point. The parent sets `DISPLAY` (or Wayland variables)
/// and runs this exact ignored test so environment changes never race with
/// other tests in the same process.
#[test]
#[ignore = "invoked as a subprocess by the display acceptance tests"]
fn read_selection_child() {
    let Ok(mode) = std::env::var("PI_CLIPBOARD_CHILD") else {
        return;
    };
    println!(
        "AVAILABLE:{}",
        u8::from(clipboard_native_linux::available())
    );
    let output = std::env::var_os("PI_CLIPBOARD_OUT").expect("child output path");
    let output = PathBuf::from(output);
    let result = match mode.as_str() {
        "text" => clipboard_native_linux::read_text().map(|text| text.map(String::into_bytes)),
        "image" => clipboard_native_linux::read_image(),
        "wayland-text" => clipboard_command::run(
            "wl-paste",
            &["--no-newline", "--type", "text"],
            Duration::from_secs(3),
        )
        .map(Some)
        .ok_or_else(|| "wl-paste failed".to_owned()),
        "wayland-image" => read_wayland_image(),
        other => panic!("unknown child mode: {other}"),
    };
    if matches!(mode.as_str(), "text" | "image") {
        let children = fs::read_to_string("/proc/thread-self/children")
            .expect("read clipboard caller's children before exit");
        assert!(children.trim().is_empty(), "clipboard read left children: {children}");
    }
    match result {
        Ok(Some(bytes)) => {
            fs::write(&output, &bytes).expect("write child clipboard bytes");
            println!("RESULT:ok");
        }
        Ok(None) => println!("RESULT:empty"),
        Err(error) => println!("RESULT:error:{}", error.replace('\n', " ")),
    }
}

fn read_wayland_image() -> Result<Option<Vec<u8>>, String> {
    let types = clipboard_command::run("wl-paste", &["--list-types"], Duration::from_secs(3))
        .ok_or_else(|| "wl-paste --list-types failed".to_owned())?;
    let types = String::from_utf8_lossy(&types);
    if !types.lines().any(|line| line.trim() == "image/png") {
        return Ok(None);
    }
    Ok(clipboard_command::run(
        "wl-paste",
        &["--no-newline", "--type", "image/png"],
        Duration::from_secs(3),
    ))
}
