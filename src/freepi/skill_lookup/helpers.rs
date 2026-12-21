//! Materializes only reviewed FreePi skill-helper assets for guide placeholders.
//! The three added helpers are copied from FreePi CLI source commit
//! 73259a06b9eaa05860ff34d0a646d72c9e2cbaf5, covered by the bundled MIT license.

use crate::Error;
use std::{
    fs::{self, OpenOptions},
    io::{self, Write},
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
};

const SCHEMA: (&str, &[u8]) = (
    "report-schema.json",
    include_bytes!("../../builtin_skills/freepi/skill-helpers/report-schema.json"),
);
const HELPERS: &[(&str, &[u8])] = &[
    (
        "geometry-audit.js",
        include_bytes!("../../builtin_skills/freepi/skills/ux-walker/references/geometry-audit.js"),
    ),
    (
        "layout-audit.js",
        include_bytes!("../../builtin_skills/freepi/skills/ux-visual/references/layout-audit.js"),
    ),
    (
        "validate-coverage-ledger.cjs",
        include_bytes!("../../builtin_skills/freepi/skill-helpers/validate-coverage-ledger.cjs"),
    ),
    (
        "validate-findings.cjs",
        include_bytes!("../../builtin_skills/freepi/skill-helpers/validate-findings.cjs"),
    ),
    SCHEMA,
];
static TEMP_SEQUENCE: AtomicU64 = AtomicU64::new(0);

pub(super) fn expand(content: &str) -> Result<String, Error> {
    if !content.contains("{{helper") {
        return Ok(content.to_owned());
    }
    expand_in(content, &crate::resources::agent_dir()?)
}

fn expand_in(content: &str, agent_dir: &Path) -> Result<String, Error> {
    let mut out = String::with_capacity(content.len());
    let mut rest = content;
    while let Some(start) = rest.find("{{helper") {
        out.push_str(&rest[..start]);
        let token = &rest[start..];
        let Some(body) = token.strip_prefix("{{helper:") else {
            return Err("Malformed helper placeholder.".into());
        };
        let Some(end) = body.find("}}") else {
            return Err("Malformed helper placeholder.".into());
        };
        let name = &body[..end];
        let Some((_, bytes)) = HELPERS.iter().find(|(allowed, _)| *allowed == name) else {
            return Err("Unsupported skill helper.".into());
        };
        // validate-findings resolves the schema relative to __dirname even
        // when the guide mentions only the validation command.
        if name == "validate-findings.cjs" {
            materialize(agent_dir, SCHEMA.0, SCHEMA.1)?;
        }
        let path = materialize(agent_dir, name, bytes)?;
        out.push_str(&shell_quote(&path));
        rest = &body[end + 2..];
    }
    out.push_str(rest);
    Ok(out)
}

fn materialize(agent_dir: &Path, name: &str, bytes: &[u8]) -> Result<PathBuf, Error> {
    let root_meta = fs::symlink_metadata(agent_dir)?;
    if !root_meta.is_dir() || root_meta.file_type().is_symlink() {
        return Err("Unsafe agent directory for skill helper.".into());
    }
    let dir = agent_dir.join("freepi-skill-helpers");
    match fs::symlink_metadata(&dir) {
        Ok(meta) if meta.is_dir() && !meta.file_type().is_symlink() => {}
        Ok(_) => return Err("Unsafe skill-helper directory.".into()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            let create = {
                #[cfg(unix)]
                {
                    use std::os::unix::fs::DirBuilderExt;
                    fs::DirBuilder::new().mode(0o700).create(&dir)
                }
                #[cfg(not(unix))]
                {
                    fs::create_dir(&dir)
                }
            };
            if let Err(error) = create {
                if error.kind() != io::ErrorKind::AlreadyExists {
                    return Err(error.into());
                }
                let meta = fs::symlink_metadata(&dir)?;
                if !meta.is_dir() || meta.file_type().is_symlink() {
                    return Err("Unsafe skill-helper directory.".into());
                }
            }
        }
        Err(e) => return Err(e.into()),
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if fs::metadata(&dir)?.permissions().mode() & 0o777 != 0o700 {
            fs::set_permissions(&dir, fs::Permissions::from_mode(0o700))?;
        }
    }
    let path = dir.join(name);
    for _ in 0..32 {
        match fs::symlink_metadata(&path) {
            Ok(meta) if meta.is_file() && !meta.file_type().is_symlink() => {
                if meta.len() != bytes.len() as u64 || fs::read(&path)? != bytes {
                    return Err(
                        "Existing skill helper differs from the trusted bundled file.".into(),
                    );
                }
                if link_count(&path, &meta)? != 1 {
                    return Err("Skill helper must be a private file.".into());
                }
                #[cfg(unix)]
                {
                    use std::os::unix::fs::PermissionsExt;
                    if meta.permissions().mode() & 0o777 != 0o600 {
                        fs::set_permissions(&path, fs::Permissions::from_mode(0o600))?;
                    }
                }
                return Ok(path);
            }
            Ok(_) => return Err("Unsafe existing skill-helper path.".into()),
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                match write_new(&path, bytes, |file, _temp_path, bytes| {
                    file.write_all(bytes)?;
                    Ok(())
                }) {
                    Ok(()) => return Ok(path),
                    Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
                    Err(error) => return Err(error.into()),
                }
            }
            Err(error) => return Err(error.into()),
        }
    }
    Err("Could not safely publish skill helper.".into())
}

fn write_new(
    path: &Path,
    bytes: &[u8],
    write: impl FnOnce(&mut fs::File, &Path, &[u8]) -> io::Result<()>,
) -> io::Result<()> {
    for _ in 0..32 {
        let temp_path = temp_path(path);
        let mut options = OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let mut file = match options.open(&temp_path) {
            Ok(file) => file,
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(error),
        };
        let written = write(&mut file, &temp_path, bytes).and_then(|()| file.sync_all());
        drop(file);
        let result = written.and_then(|()| publish_without_replacing(&temp_path, path));
        if result.is_err() {
            fs::remove_file(&temp_path)?;
        }
        return result;
    }
    Err(io::Error::new(
        io::ErrorKind::AlreadyExists,
        "Could not reserve a private helper temporary file",
    ))
}

fn temp_path(path: &Path) -> PathBuf {
    let sequence = TEMP_SEQUENCE.fetch_add(1, Ordering::Relaxed);
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    path.with_file_name(format!(".{name}.{}.{}.tmp", std::process::id(), sequence))
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
fn publish_without_replacing(source: &Path, destination: &Path) -> io::Result<()> {
    crate::resources::rename_without_replacing(source, destination)
}

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
fn publish_without_replacing(source: &Path, destination: &Path) -> io::Result<()> {
    fs::hard_link(source, destination)?;
    fs::remove_file(source)
}

fn link_count(path: &Path, meta: &fs::Metadata) -> io::Result<u64> {
    #[cfg(unix)]
    {
        let _ = path;
        Ok(std::os::unix::fs::MetadataExt::nlink(meta))
    }
    #[cfg(windows)]
    {
        let _ = meta;
        let file = OpenOptions::new().read(true).open(path)?;
        Ok(u64::from(winapi_util::file::information(&file)?.number_of_links()))
    }
    #[cfg(not(any(unix, windows)))]
    {
        let _ = (path, meta);
        Err(io::Error::other("Hard-link count is unavailable"))
    }
}

fn shell_quote(path: &Path) -> String {
    let path = path.to_string_lossy();
    #[cfg(windows)]
    {
        format!("\"{}\"", path.replace('"', "\\\""))
    }
    #[cfg(not(windows))]
    {
        format!("'{}'", path.replace('\'', "'\\''"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    struct Cleanup(std::path::PathBuf);

    impl Drop for Cleanup {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn temp_dir() -> std::path::PathBuf {
        let path = std::env::temp_dir().join(format!(
            "typo-skill-helper-{}-{}",
            std::process::id(),
            crate::freepi::new_uuid()
        ));
        fs::create_dir(&path).unwrap();
        path
    }

    #[test]
    fn ordinary_text_is_unchanged_without_filesystem_writes() {
        let dir = temp_dir();
        let text = "Run this task using the project files.";
        assert_eq!(expand_in(text, &dir).unwrap(), text);
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 0);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn valid_placeholder_materializes_a_private_quoted_local_file() {
        let dir = temp_dir();
        let expanded = expand_in("Use {{helper:report-schema.json}}", &dir).unwrap();
        let path = dir.join("freepi-skill-helpers").join("report-schema.json");
        assert_eq!(expanded, format!("Use {}", shell_quote(&path)));
        assert_eq!(
            fs::read(path).unwrap(),
            include_bytes!("../../builtin_skills/freepi/skill-helpers/report-schema.json")
        );
        assert_eq!(
            expand_in("Use {{helper:report-schema.json}}", &dir).unwrap(),
            expanded
        );
        assert_eq!(
            fs::read_dir(&dir.join("freepi-skill-helpers"))
                .unwrap()
                .count(),
            1
        );
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn validator_installs_its_adjacent_schema_when_used_alone() {
        let dir = temp_dir();
        let output = expand_in("{{helper:validate-findings.cjs}}", &dir).unwrap();
        let folder = dir.join("freepi-skill-helpers");
        assert_eq!(output, shell_quote(&folder.join("validate-findings.cjs")));
        let schema = fs::read(folder.join("report-schema.json"));
        fs::remove_dir_all(dir).unwrap();
        assert_eq!(
            schema.unwrap(),
            include_bytes!("../../builtin_skills/freepi/skill-helpers/report-schema.json")
        );
    }

    #[test]
    fn unknown_malformed_and_unsafe_placeholders_are_rejected() {
        let dir = temp_dir();
        for input in [
            "{{helper:unknown.js}}",
            "{{helper:../report-schema.json}}",
            "{{helper:report-schema.json",
            "{{helper: report-schema.json}}",
        ] {
            assert!(expand_in(input, &dir).is_err(), "accepted {input:?}");
        }
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 0);
        fs::remove_dir_all(dir).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn helper_symlinks_are_rejected_without_touching_the_target() {
        use std::os::unix::fs::symlink;
        let dir = temp_dir();
        let helper_dir = dir.join("freepi-skill-helpers");
        fs::create_dir(&helper_dir).unwrap();
        let target = dir.join("protected");
        fs::write(&target, b"keep").unwrap();
        symlink(&target, helper_dir.join("report-schema.json")).unwrap();
        assert!(expand_in("{{helper:report-schema.json}}", &dir).is_err());
        assert_eq!(fs::read(target).unwrap(), b"keep");
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn interrupted_helper_write_does_not_block_a_later_install() {
        let dir = temp_dir();
        let _cleanup = Cleanup(dir.clone());
        let helper_dir = dir.join("freepi-skill-helpers");
        fs::create_dir(&helper_dir).unwrap();
        let path = helper_dir.join("report-schema.json");
        let bytes = SCHEMA.1;
        let interrupted = write_new(&path, bytes, |file, temp_path, bytes| {
            let split = bytes.len() / 2;
            file.write_all(&bytes[..split])?;
            file.sync_all()?;
            let mut read_only = OpenOptions::new().read(true).open(temp_path)?;
            read_only.write_all(&bytes[split..])?;
            Ok(())
        });
        assert!(interrupted.is_err());
        assert_eq!(fs::read_dir(&helper_dir).unwrap().count(), 0);

        let expanded = expand_in("{{helper:report-schema.json}}", &dir);
        assert!(expanded.is_ok(), "a later install must recover cleanly");
        assert_eq!(fs::read(path).unwrap(), bytes);
    }
}
