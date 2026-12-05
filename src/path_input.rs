//! Local path input conventions from Pi, shared by tools and session commands.
use crate::Error;
use std::path::{Component, Path, PathBuf};

#[cfg(any(windows, test))]
pub(crate) fn canonical_windows_path(path: &str) -> std::borrow::Cow<'_, str> {
    if let Some(network) = path.strip_prefix(r"\\?\UNC\") {
        std::borrow::Cow::Owned(format!(r"\\{network}"))
    } else {
        std::borrow::Cow::Borrowed(
            path.strip_prefix(r"\\?\")
                .filter(|path| path.as_bytes().get(1) == Some(&b':'))
                .unwrap_or(path),
        )
    }
}

fn resolve_home(
    explicit: Option<std::ffi::OsString>,
    fallback: Option<PathBuf>,
) -> Option<PathBuf> {
    explicit
        .filter(|home| !home.is_empty())
        .map(PathBuf::from)
        .or(fallback)
}

pub fn home_dir() -> Option<PathBuf> {
    resolve_home(std::env::var_os("HOME"), std::env::home_dir())
}

pub fn expand_home(input: &str) -> Option<PathBuf> {
    if (input == "~" || input.starts_with("~/") || (cfg!(windows) && input.starts_with("~\\")))
        && let Ok(rest) = Path::new(input).strip_prefix("~")
        && let Some(home) = home_dir()
    {
        return Some(home.join(rest));
    }
    None
}

pub fn normalize(input: &str) -> Result<PathBuf, Error> {
    #[cfg(windows)]
    if let Some(path) = windows_shell_path(input) {
        return Ok(path);
    }
    if let Some(path) = expand_home(input) {
        return Ok(path);
    }
    if input.starts_with("file://") {
        let url = url::Url::parse(input)?;
        let bytes = url.path().as_bytes();
        for (offset, byte) in bytes.iter().enumerate() {
            if *byte == b'%' {
                let escape = bytes.get(offset + 1..offset + 3).ok_or("URI malformed")?;
                if !escape.iter().all(u8::is_ascii_hexdigit) {
                    return Err("URI malformed".into());
                }
                if escape.eq_ignore_ascii_case(b"2f")
                    || (cfg!(windows) && escape.eq_ignore_ascii_case(b"5c"))
                {
                    return Err("File URL path contains an encoded path separator".into());
                }
            }
        }
        #[cfg(windows)]
        return windows_file_url(&url);
        #[cfg(not(windows))]
        {
            let path = url
                .to_file_path()
                .map_err(|_| "Invalid file URL path or host")?;
            path.to_str().ok_or("URI malformed")?;
            return Ok(path);
        }
    }
    Ok(input.into())
}

#[cfg(any(windows, test))]
fn windows_file_url(url: &url::Url) -> Result<PathBuf, Error> {
    let decoded = percent_encoding::percent_decode_str(url.path())
        .decode_utf8()
        .map_err(|_| "URI malformed")?;
    let pathname = decoded.replace('/', "\\");
    if let Some(host) = url.host_str() {
        return Ok(format!(r"\\{}{}", url::quirks::domain_to_unicode(host), pathname).into());
    }
    let bytes = pathname.as_bytes();
    if !bytes.get(1).is_some_and(u8::is_ascii_alphabetic) {
        return Err("File URL path must be absolute".into());
    }
    match bytes.get(2) {
        Some(b':') => Ok(pathname[1..].into()),
        Some(b'|') if url.path().as_bytes().get(2) == Some(&b'|') => {
            Ok(format!("{}:{}", &pathname[1..2], &pathname[3..]).into())
        }
        _ => Err("File URL path must be absolute".into()),
    }
}

#[cfg(any(windows, test))]
fn windows_shell_path(input: &str) -> Option<PathBuf> {
    let rest = input.strip_prefix('/')?;
    if rest.contains('\\') {
        return None;
    }
    let drive_path = match rest.split_once('/') {
        Some((prefix, path))
            if prefix.eq_ignore_ascii_case("mnt") || prefix.eq_ignore_ascii_case("cygdrive") =>
        {
            path
        }
        _ => rest,
    };
    let (drive, suffix) = drive_path.split_once('/').unwrap_or((drive_path, ""));
    (drive.len() == 1 && drive.as_bytes()[0].is_ascii_alphabetic()).then(|| {
        format!(
            "{}:\\{}",
            drive.to_ascii_uppercase(),
            suffix.replace('/', "\\")
        )
        .into()
    })
}

#[cfg(windows)]
fn windows_unc_with_repeated_separators(path: &Path) -> Option<PathBuf> {
    let raw = path.to_str()?;
    let separator = |ch: char| matches!(ch, '/' | '\\');
    if !raw.get(..2)?.chars().all(separator) {
        return None;
    }
    let (server, tail) = raw[2..].split_once(separator)?;
    let share = tail.trim_start_matches(separator);
    if server.is_empty() || share.is_empty() || share.len() == tail.len() {
        return None;
    }
    Some(format!(r"\\{server}\{share}").into())
}

#[cfg(windows)]
fn join_windows(cwd: &Path, path: &Path) -> Result<PathBuf, Error> {
    use std::path::Prefix;

    let mut relative = path.components();
    let first = relative.next();
    if first == Some(Component::RootDir) {
        if let Some(unc) = windows_unc_with_repeated_separators(path) {
            return Ok(unc);
        }
        // node:path.resolve uses the process drive for a rooted path without a device.
        let process_cwd = std::env::current_dir()?;
        let mut joined = process_cwd
            .components()
            .next()
            .filter(|component| matches!(component, Component::Prefix(_)))
            .ok_or("Current Windows directory has no device")?
            .as_os_str()
            .to_os_string();
        joined.push(path);
        return Ok(joined.into());
    }
    let mut base = cwd.components();
    if !path.has_root()
        && let Some(Component::Prefix(requested)) = first
        && let Prefix::Disk(drive) = requested.kind()
        && let Some(Component::Prefix(base_drive)) = base.next()
        && base_drive.kind() == Prefix::Disk(drive)
    {
        // A same-drive relative path uses the supplied directory and keeps its drive spelling.
        let base = base.as_path();
        let mut joined = requested.as_os_str().to_os_string();
        joined.push(base);
        if !base.as_os_str().is_empty()
            && !matches!(joined.as_encoded_bytes().last(), Some(b'\\' | b'/'))
        {
            joined.push("\\");
        }
        joined.push(relative.as_path());
        return Ok(joined.into());
    }
    if let Some(unc) = windows_unc_with_repeated_separators(cwd) {
        return Ok(unc.join(path));
    }
    Ok(cwd.join(path))
}

#[cfg(windows)]
fn resolve_windows(cwd: &Path, path: &Path) -> Result<PathBuf, Error> {
    use std::path::Prefix;

    let joined = join_windows(cwd, path)?;
    let absolute = if joined.is_absolute() {
        joined
    } else {
        std::path::absolute(joined)?
    };
    let requested = match path.components().next() {
        Some(Component::Prefix(prefix)) if matches!(prefix.kind(), Prefix::Disk(_)) => Some(prefix),
        _ => None,
    };
    let mut resolved = PathBuf::new();
    for component in absolute.components() {
        match component {
            Component::Prefix(prefix) => {
                let spelling = requested
                    .filter(|request| request.kind() == prefix.kind())
                    .unwrap_or(prefix);
                resolved.as_mut_os_string().push(spelling.as_os_str());
            }
            Component::RootDir => resolved.as_mut_os_string().push("\\"),
            Component::Normal(name) => {
                // Keep literal components such as `C:` inside a rooted pathname.
                if !resolved.as_os_str().as_encoded_bytes().ends_with(b"\\") {
                    resolved.as_mut_os_string().push("\\");
                }
                resolved.as_mut_os_string().push(name);
            }
            Component::ParentDir => {
                resolved.pop();
            }
            Component::CurDir => {}
        }
    }
    Ok(resolved)
}

// Pi uses node:path.resolve, which collapses ".." before touching the filesystem.
pub fn resolve(cwd: &Path, path: &Path) -> Result<PathBuf, Error> {
    #[cfg(windows)]
    return resolve_windows(cwd, path);
    #[cfg(not(windows))]
    {
        let mut resolved = PathBuf::new();
        for part in std::path::absolute(cwd.join(path))?.components() {
            if part == Component::ParentDir {
                resolved.pop();
            } else if part != Component::CurDir {
                resolved.push(part);
            }
        }
        Ok(resolved)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn home_lookup_prefers_explicit_home_and_falls_back_to_the_platform_home() {
        let fallback = PathBuf::from("/platform/home");
        assert_eq!(
            resolve_home(Some("/explicit/home".into()), Some(fallback.clone())),
            Some(PathBuf::from("/explicit/home"))
        );
        assert_eq!(
            resolve_home(Some("".into()), Some(fallback.clone())),
            Some(fallback.clone())
        );
        assert_eq!(resolve_home(None, Some(fallback.clone())), Some(fallback));
        assert_eq!(resolve_home(None, None), None);
    }

    #[test]
    fn shell_drive_prefixes_are_case_insensitive() {
        for input in ["/MNT/c/project/file", "/CygDrive/C/project/file"] {
            assert_eq!(
                windows_shell_path(input).unwrap(),
                Path::new(r"C:\project\file")
            );
            #[cfg(windows)]
            assert_eq!(normalize(input).unwrap(), Path::new(r"C:\project\file"));
        }
        assert_eq!(windows_shell_path("//server/share"), None);
        assert_eq!(windows_shell_path(r"/c/project\file"), None);
    }

    // Mirrors upstream `normalizeWindowsShellPath` cases in
    // packages/coding-agent/test/paths.test.ts (v1.0.0).
    #[test]
    fn windows_shell_paths_match_upstream_conversion_table() {
        for (input, expected) in [
            ("/c/Users/example/project", r"C:\Users\example\project"),
            ("/cygdrive/d/work", r"D:\work"),
            ("/mnt/e/source", r"E:\source"),
            ("/c", r"C:\"),
            ("/C", r"C:\"),
            ("/mnt/c", r"C:\"),
            ("/cygdrive/D", r"D:\"),
        ] {
            assert_eq!(
                windows_shell_path(input).unwrap().as_os_str(),
                expected,
                "{input}"
            );
        }
        for input in [
            "C:/Users/example",
            r"C:\Users\example",
            "//server/share/file",
            r"/c/Users\example",
            "relative/file",
            "/tmp/file",
            "/mnt/",
            "/ab/work",
            "/1/work",
            "/",
        ] {
            assert_eq!(windows_shell_path(input), None, "{input}");
        }
    }

    #[test]
    #[cfg(windows)]
    fn same_drive_relative_paths_use_the_supplied_directory() {
        let cwd = Path::new(r"C:\project\sub");
        for (input, expected) in [
            ("C:notes.txt", r"C:\project\sub\notes.txt"),
            ("C:D:notes.txt", r"C:\project\sub\D:notes.txt"),
            (r"c:..\notes.txt", r"c:\project\notes.txt"),
            ("C:", r"C:\project\sub"),
            (r"C:\root\notes.txt", r"C:\root\notes.txt"),
        ] {
            assert_eq!(
                resolve(cwd, Path::new(input)).unwrap().as_os_str(),
                expected,
                "{input}"
            );
        }
    }

    #[test]
    #[cfg(windows)]
    fn unc_paths_allow_repeated_separators_between_server_and_share() {
        let cwd = Path::new(r"C:\project");
        for path in [
            "//server//share//folder/../note.txt",
            r"\\server\\share\folder\..\note.txt",
        ] {
            assert_eq!(
                resolve(cwd, Path::new(path)).unwrap(),
                Path::new(r"\\server\share\note.txt"),
                "{path}"
            );
        }
        assert_eq!(
            resolve(
                Path::new("//server//share/folder"),
                Path::new("../note.txt")
            )
            .unwrap(),
            Path::new(r"\\server\share\note.txt")
        );
    }

    #[test]
    #[cfg(windows)]
    fn rooted_windows_paths_use_the_process_device() {
        let process = std::env::current_dir().unwrap();
        let cwd = Path::new(r"E:\project");
        for (input, expected) in [
            (r"\notes.txt", process.join(r"\notes.txt")),
            ("/C:/dir/notes.txt", process.join(r"\C:\dir\notes.txt")),
        ] {
            assert_eq!(resolve(cwd, Path::new(input)).unwrap(), expected);
        }
    }

    #[test]
    fn windows_file_urls_are_decoded_without_a_filesystem_lookup() {
        let cases = [
            ("file:///C|/docs/name.txt", "C:\\docs\\name.txt"),
            ("file:///C:/docs/%00txt", "C:\\docs\\\0txt"),
            ("file://server/", "\\\\server\\"),
            ("file:///c:/docs/name.txt", "c:\\docs\\name.txt"),
        ];
        for (input, expected) in cases {
            let url = url::Url::parse(input).unwrap();
            assert_eq!(
                windows_file_url(&url).unwrap().as_os_str(),
                expected,
                "{input}"
            );
            #[cfg(windows)]
            assert_eq!(normalize(input).unwrap().as_os_str(), expected, "{input}");
        }
        assert!(windows_file_url(&url::Url::parse("file:///C%7C/docs/name.txt").unwrap()).is_err());
        assert!(windows_file_url(&url::Url::parse("file:///docs/name.txt").unwrap()).is_err());
        #[cfg(windows)]
        {
            let cwd = Path::new(r"E:\project");
            let local = normalize("file:///C:/docs/%00txt").unwrap();
            assert_eq!(resolve(cwd, &local).unwrap(), local);
            assert!(normalize("file:///C%7C/docs/name.txt").is_err());
        }
    }
}
