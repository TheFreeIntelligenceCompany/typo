//! Assertions from Pi 1.0.0 packages/coding-agent/test/clipboard-image.test.ts
//! and the native-error editor contract.
use super::*;
use std::time::Duration;

const PNG: &[u8] = &[
    0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0, 0, 0, 13, 0x49, 0x48, 0x44, 0x52,
];

#[derive(Clone)]
enum Native {
    Missing,
    Value(Option<Vec<u8>>),
    Error,
}

struct Fake {
    native: Native,
    paths: Option<Result<Option<Vec<String>>, String>>,
    text: Option<String>,
    handler: Box<dyn FnMut(&str, &[String]) -> Option<Vec<u8>>>,
    command_calls: Vec<(String, Vec<String>, Duration)>,
    native_calls: usize,
    text_calls: usize,
}

impl Fake {
    fn new(native: Native) -> Self {
        Self {
            native,
            paths: None,
            text: None,
            handler: Box::new(|_, _| None),
            command_calls: Vec::new(),
            native_calls: 0,
            text_calls: 0,
        }
    }

    fn handler(
        mut self,
        handler: impl FnMut(&str, &[String]) -> Option<Vec<u8>> + 'static,
    ) -> Self {
        self.handler = Box::new(handler);
        self
    }

    fn command_names(&self) -> Vec<&str> {
        self.command_calls
            .iter()
            .map(|(name, _, _)| name.as_str())
            .collect()
    }
}

impl ClipboardBackend for Fake {
    fn native_available(&mut self) -> bool {
        !matches!(self.native, Native::Missing)
    }

    fn native_image(&mut self) -> Result<Option<Vec<u8>>, String> {
        self.native_calls += 1;
        match &self.native {
            Native::Missing => Ok(None),
            Native::Value(value) => Ok(value.clone()),
            Native::Error => Err(NATIVE_ERROR.to_owned()),
        }
    }

    fn native_file_paths(&mut self) -> Result<Option<Vec<String>>, String> {
        self.paths.clone().unwrap_or(Ok(None))
    }

    fn native_text(&mut self) -> Option<String> {
        self.text_calls += 1;
        self.text.clone()
    }

    fn command(&mut self, program: &str, args: &[&str], timeout: Duration) -> Option<Vec<u8>> {
        let args: Vec<_> = args.iter().map(|arg| (*arg).to_owned()).collect();
        self.command_calls
            .push((program.to_owned(), args.clone(), timeout));
        (self.handler)(program, &args)
    }
}

fn env(host: Host) -> ClipboardEnv {
    ClipboardEnv {
        host,
        termux: false,
        wayland: false,
        display: false,
        wsl: false,
    }
}

fn png() -> Vec<u8> {
    PNG.to_vec()
}

fn image(bytes: &[u8]) -> Option<ClipboardImage> {
    Some(ClipboardImage {
        bytes: bytes.to_vec(),
        mime_type: "image/png".to_owned(),
    })
}

fn command_image(present: bool, backend: &str) {
    let command = if backend == "wayland" {
        "wl-paste"
    } else {
        "xclip"
    };
    let mut fake = Fake::new(Native::Value(Some(png()))).handler(move |name, args| {
        assert_eq!(name, command);
        let listing = args
            .iter()
            .any(|arg| arg == "--list-types" || arg == "TARGETS");
        let listed = if present {
            "text/plain\nimage/png\n"
        } else {
            "text/plain\n"
        };
        Some(if listing {
            listed.as_bytes().to_vec()
        } else {
            png()
        })
    });
    let mut environment = env(Host::Linux);
    if backend == "wayland" {
        environment.wayland = true;
        environment.display = true;
    } else {
        environment.display = true;
    }
    let result = read_clipboard_image_with(&mut fake, &environment).unwrap();
    assert_eq!(result, present.then(|| image(&png())).flatten());
    assert_eq!(fake.command_calls.len(), if present { 2 } else { 1 });
    assert_eq!(fake.native_calls, 0);
}

#[test]
fn wayland_command_image_present_true_stops_fallback() {
    command_image(true, "wayland");
}

#[test]
fn wayland_command_image_present_false_stops_fallback() {
    command_image(false, "wayland");
}

#[test]
fn x11_command_image_present_true_stops_fallback() {
    command_image(true, "x11");
}

#[test]
fn x11_command_image_present_false_stops_fallback() {
    command_image(false, "x11");
}

#[test]
fn x11_does_not_probe_image_types_when_targets_fails() {
    let mut fake = Fake::new(Native::Value(None))
        .handler(|_, args| (!args.iter().any(|arg| arg == "TARGETS")).then(|| b"hello".to_vec()));
    let mut environment = env(Host::Linux);
    environment.display = true;
    assert_eq!(
        read_clipboard_image_with(&mut fake, &environment).unwrap(),
        None
    );
    assert_eq!(
        fake.command_calls,
        vec![(
            "xclip".to_owned(),
            ["-selection", "clipboard", "-t", "TARGETS", "-o"]
                .into_iter()
                .map(str::to_owned)
                .collect(),
            Duration::from_millis(1000),
        )]
    );
    assert_eq!(fake.native_calls, 1);
}

#[test]
fn x11_does_not_probe_unadvertised_image_types() {
    let mut fake = Fake::new(Native::Value(None)).handler(|_, args| {
        if args.iter().any(|arg| arg == "TARGETS") {
            Some(b"image/png\n".to_vec())
        } else if args.iter().any(|arg| arg == "image/png") {
            None
        } else {
            Some(b"hello".to_vec())
        }
    });
    let mut environment = env(Host::Linux);
    environment.display = true;
    assert_eq!(
        read_clipboard_image_with(&mut fake, &environment).unwrap(),
        None
    );
    assert_eq!(
        fake.command_calls
            .iter()
            .map(|(_, args, _)| args[3].as_str())
            .collect::<Vec<_>>(),
        ["TARGETS", "image/png"]
    );
    assert_eq!(fake.native_calls, 1);
}

fn native_x11_case(bytes: Native, expected: Option<ClipboardImage>) {
    let mut fake = Fake::new(bytes);
    let mut environment = env(Host::Linux);
    environment.display = true;
    assert_eq!(
        read_clipboard_image_with(&mut fake, &environment).unwrap(),
        expected
    );
    assert_eq!(fake.native_calls, 1);
    assert_eq!(fake.command_names(), ["xclip"]);
}

#[test]
fn native_x11_buffer_stops_fallback() {
    native_x11_case(Native::Value(Some(png())), image(&png()));
}

#[test]
fn native_x11_null_stops_fallback() {
    native_x11_case(Native::Value(None), None);
}

#[test]
fn native_x11_empty_stops_fallback() {
    native_x11_case(Native::Value(Some(Vec::new())), None);
}

#[test]
fn wayland_falls_back_to_x11_after_missing_module() {
    let mut fake = Fake::new(Native::Missing).handler(|name, args| {
        if name == "wl-paste" {
            None
        } else if args.iter().any(|arg| arg == "TARGETS") {
            Some(b"image/png\n".to_vec())
        } else {
            Some(png())
        }
    });
    let mut environment = env(Host::Linux);
    environment.wayland = true;
    assert_eq!(
        read_clipboard_image_with(&mut fake, &environment).unwrap(),
        image(&png())
    );
    assert_eq!(fake.native_calls, 0);
}

#[test]
fn wayland_falls_back_to_x11_after_unavailable_display() {
    let mut fake = Fake::new(Native::Value(None)).handler(|name, args| {
        if name == "wl-paste" {
            None
        } else if args.iter().any(|arg| arg == "TARGETS") {
            Some(b"image/png\n".to_vec())
        } else {
            Some(png())
        }
    });
    let mut environment = env(Host::Linux);
    environment.wayland = true;
    assert_eq!(
        read_clipboard_image_with(&mut fake, &environment).unwrap(),
        image(&png())
    );
    assert_eq!(fake.native_calls, 0);
}

#[test]
fn wsl_tries_powershell_before_a_broken_native_x11_bridge() {
    let tmp_file = std::rc::Rc::new(std::cell::RefCell::new(None::<PathBuf>));
    let closure_file = std::rc::Rc::clone(&tmp_file);
    let mut fake = Fake::new(Native::Error).handler(move |name, args| {
        if name == "wl-paste" || name == "xclip" {
            return None;
        }
        if name == "wslpath" {
            assert_eq!(args[0], "-w");
            *closure_file.borrow_mut() = Some(PathBuf::from(&args[1]));
            return Some(b"C:\\Users\\O'Hare\\clip.png\n".to_vec());
        }
        if name == "powershell.exe" {
            assert!(args[2].contains("$path = 'C:\\Users\\O''Hare\\clip.png'"));
            fs::write(closure_file.borrow().as_ref().unwrap(), png()).unwrap();
            return Some(b"ok\n".to_vec());
        }
        panic!("Unexpected command: {name}");
    });
    let mut environment = env(Host::Linux);
    environment.wsl = true;
    assert_eq!(
        read_clipboard_image_with(&mut fake, &environment).unwrap(),
        image(&png())
    );
    assert_eq!(fake.native_calls, 0);
    assert_eq!(
        fake.command_names(),
        ["wl-paste", "xclip", "wslpath", "powershell.exe"]
    );
    if let Some(path) = tmp_file.borrow().as_ref() {
        let _ = fs::remove_file(path);
    }
}

fn native_image_once(host: Host, bytes: Option<Vec<u8>>, expected: Option<ClipboardImage>) {
    let value = bytes.clone();
    let mut fake = Fake::new(Native::Value(value)).handler(|name, _| {
        panic!("unexpected command: {name}");
    });
    assert_eq!(
        read_clipboard_image_with(&mut fake, &env(host)).unwrap(),
        expected
    );
    assert_eq!(fake.native_calls, 1);
    assert!(fake.command_calls.is_empty());
}

#[test]
fn darwin_reads_native_image_buffer_once() {
    native_image_once(Host::Darwin, Some(png()), image(&png()));
}

#[test]
fn darwin_reads_native_image_null_once() {
    native_image_once(Host::Darwin, None, None);
}

#[test]
fn darwin_reads_native_image_empty_once() {
    native_image_once(Host::Darwin, Some(Vec::new()), None);
}

#[test]
fn darwin_reads_native_image_unavailable_once() {
    native_image_once(Host::Darwin, None, None);
}

#[test]
fn win32_reads_native_image_buffer_once() {
    native_image_once(Host::Windows, Some(png()), image(&png()));
}

#[test]
fn win32_reads_native_image_null_once() {
    native_image_once(Host::Windows, None, None);
}

#[test]
fn win32_reads_native_image_empty_once() {
    native_image_once(Host::Windows, Some(Vec::new()), None);
}

#[test]
fn win32_reads_native_image_unavailable_once() {
    native_image_once(Host::Windows, None, None);
}

#[test]
fn returns_null_without_a_native_helper() {
    let mut fake = Fake::new(Native::Missing);
    assert_eq!(
        read_clipboard_image_with(&mut fake, &env(Host::Windows)).unwrap(),
        None
    );
    assert_eq!(fake.native_calls, 0);
}

#[test]
fn linux_propagates_native_transfer_errors_without_fallback() {
    let mut fake = Fake::new(Native::Error);
    let mut environment = env(Host::Linux);
    environment.wayland = true;
    environment.display = true;
    assert_eq!(
        read_clipboard_image_with(&mut fake, &environment),
        Err(NATIVE_ERROR.to_owned())
    );
    assert_eq!(fake.command_names(), ["wl-paste", "xclip"]);
}

#[test]
fn win32_propagates_native_transfer_errors_without_fallback() {
    let mut fake = Fake::new(Native::Error);
    let mut environment = env(Host::Windows);
    environment.wayland = true;
    environment.display = true;
    assert_eq!(
        read_clipboard_image_with(&mut fake, &environment),
        Err(NATIVE_ERROR.to_owned())
    );
    assert!(fake.command_calls.is_empty());
}

#[test]
fn termux_does_not_read_image_clipboards() {
    let mut fake = Fake::new(Native::Value(Some(png()))).handler(|_, _| panic!("command called"));
    let mut environment = env(Host::Linux);
    environment.termux = true;
    assert_eq!(
        read_clipboard_image_with(&mut fake, &environment).unwrap(),
        None
    );
    assert_eq!(fake.native_calls, 0);
    assert!(fake.command_calls.is_empty());
}

#[test]
fn native_image_errors_abort_paste_without_reading_text_or_changing_the_editor() {
    let mut fake = Fake::new(Native::Error);
    fake.text = Some("clipboard text".to_owned());
    assert_eq!(
        paste_changes_with(&mut fake, &env(Host::Windows), "keep", ""),
        Err(NATIVE_ERROR.to_owned())
    );
    assert_eq!(fake.text_calls, 0);
    assert_eq!(fake.native_calls, 1);
}

#[test]
fn file_paths_reject_control_characters_and_quote_in_bash_mode() {
    let mut fake = Fake::new(Native::Value(None));
    fake.paths = Some(Ok(Some(vec!["/tmp/My File.png".to_owned()])));
    let changes = paste_changes_with(&mut fake, &env(Host::Darwin), "!echo ", "").unwrap();
    assert!(matches!(
        &changes[..],
        [EditorChange::Paste(text)] if text == "'/tmp/My File.png'"
    ));

    fake.paths = Some(Ok(Some(vec!["/tmp/bad\nname".to_owned()])));
    assert_eq!(
        paste_changes_with(&mut fake, &env(Host::Darwin), "", ""),
        Err("Clipboard file path contains control characters".to_owned())
    );

    // Finder paths arrive as JSON so an embedded newline is preserved for the
    // control-character check instead of being mistaken for a second path.
    assert_eq!(
        super::parse_native_paths(r#"["/tmp/bad\nname"]"#),
        Some(vec!["/tmp/bad\nname".to_owned()])
    );
    assert_eq!(super::parse_native_paths("PI_CLIPBOARD_NO_FILES"), None);
}

#[test]
fn text_paste_normalizes_tabs_and_line_endings_at_the_cursor() {
    let mut fake = Fake::new(Native::Missing);
    fake.text = Some("B\tC\r\nD".to_owned());
    let changes = paste_changes_with(&mut fake, &env(Host::Darwin), "a", "c").unwrap();
    assert!(matches!(
        &changes[..],
        [EditorChange::Paste(text)] if text == "B    C\nD"
    ));
}

#[test]
fn unsupported_native_image_is_converted_to_png() {
    let bmp = image_codec::RgbaImage::from_pixel(1, 1, image_codec::Rgba([1, 2, 3, 255]));
    let mut encoded = Vec::new();
    image_codec::DynamicImage::ImageRgba8(bmp)
        .write_to(
            &mut std::io::Cursor::new(&mut encoded),
            image_codec::ImageOutputFormat::Bmp,
        )
        .unwrap();
    let mut fake = Fake::new(Native::Value(Some(encoded)));
    let result = read_clipboard_image_with(&mut fake, &env(Host::Windows))
        .unwrap()
        .unwrap();
    assert_eq!(result.mime_type, "image/png");
    assert_eq!(crate::image::mime(&result.bytes), Some("image/png"));
}
