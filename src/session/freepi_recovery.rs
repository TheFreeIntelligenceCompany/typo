use std::{
    fs::{self, OpenOptions},
    io::{self, Write},
    path::Path,
};

#[cfg(test)]
mod tests {
    use super::*;
    use crate::session::uuid;

    #[test]
    fn restores_missing_jsonl_and_never_replaces_a_file_that_wins_the_race() {
        let root = std::env::temp_dir().join(uuid().unwrap());
        std::fs::create_dir(&root).unwrap();
        let path = root.join("session.jsonl");
        let transcript = b"{\"type\":\"session\"}\n{\"type\":\"message\"}\n";

        assert_eq!(
            restore_missing_file(&path, transcript).unwrap(),
            transcript.len() as u64
        );
        assert_eq!(std::fs::read(&path).unwrap(), transcript);

        std::fs::remove_file(&path).unwrap();
        std::fs::write(&path, b"concurrent session data\n").unwrap();
        let err = restore_missing_file(&path, transcript).unwrap_err();
        assert!(matches!(
            err.kind(),
            std::io::ErrorKind::AlreadyExists | std::io::ErrorKind::PermissionDenied
        ));
        assert_eq!(std::fs::read(&path).unwrap(), b"concurrent session data\n");
        std::fs::remove_dir_all(root).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn refuses_a_symlink_at_the_session_path() {
        use std::os::unix::fs::symlink;

        let root = std::env::temp_dir().join(uuid().unwrap());
        std::fs::create_dir(&root).unwrap();
        let protected = root.join("protected.jsonl");
        let path = root.join("session.jsonl");
        std::fs::write(&protected, b"protected data\n").unwrap();
        symlink(&protected, &path).unwrap();
        assert!(restore_missing_file(&path, b"replacement\n").is_err());
        assert_eq!(std::fs::read(&protected).unwrap(), b"protected data\n");
        std::fs::remove_dir_all(root).unwrap();
    }
}

pub(super) fn restore_missing_file(path: &Path, contents: &[u8]) -> io::Result<u64> {
    let parent = path
        .parent()
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "session path has no parent"))?;
    fs::create_dir_all(parent)?;
    match fs::symlink_metadata(path) {
        Ok(_) => {
            return Err(io::Error::new(
                io::ErrorKind::AlreadyExists,
                "session path exists",
            ));
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => return Err(error),
    }

    let suffix = crate::session::uuid().map_err(|error| io::Error::other(error.to_string()))?;
    let temporary = parent.join(format!(".typo-session-recovery-{suffix}.tmp"));
    let mut options = OpenOptions::new();
    options.create_new(true).write(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }

    let mut file = options.open(&temporary)?;
    let result = (|| {
        file.write_all(contents)?;
        file.sync_all()?;
        match fs::hard_link(&temporary, path) {
            Ok(()) => Ok(contents.len() as u64),
            Err(error)
                if error.kind() == io::ErrorKind::PermissionDenied
                    && fs::symlink_metadata(path).is_ok() =>
            {
                Err(io::Error::new(
                    io::ErrorKind::AlreadyExists,
                    "session path exists",
                ))
            }
            Err(error) => Err(error),
        }
    })();
    drop(file);
    let cleanup = fs::remove_file(&temporary);
    match result {
        Ok(size) => {
            let _ = cleanup;
            Ok(size)
        }
        Err(error) => {
            let _ = cleanup;
            Err(error)
        }
    }
}

pub(super) fn encode_jsonl(header: &json::JsonValue, entries: &[json::JsonValue]) -> String {
    let mut contents = String::new();
    contents.push_str(&header.dump());
    contents.push('\n');
    for entry in entries {
        contents.push_str(&entry.dump());
        contents.push('\n');
    }
    contents
}
