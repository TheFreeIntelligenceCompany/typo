//! Small file helpers shared by the vault, the job store, the trigger list and the update check.
use crate::Error;
use std::{fs, io::Write, path::Path};

/// Share a lock on `path` (created if need be, mode 0600) with other holders of this function. `None`
/// means that [`lock`] holds it. It ends when the file is dropped or the process ends, however it ends.
#[cfg(unix)]
pub(crate) fn lock_shared(path: &Path) -> Result<Option<fs::File>, Error> {
    use rustix::fs::{FlockOperation, flock};
    use std::os::unix::fs::OpenOptionsExt;
    let file = fs::OpenOptions::new().create(true).truncate(false).write(true).mode(0o600).open(path)?;
    match flock(&file, FlockOperation::NonBlockingLockShared) {
        Ok(()) => Ok(Some(file)),
        Err(rustix::io::Errno::WOULDBLOCK) => Ok(None),
        Err(error) => Err(error.into()),
    }
}

#[cfg(not(unix))]
pub(crate) fn lock_shared(path: &Path) -> Result<Option<fs::File>, Error> {
    std_lock(path, false, true)
}

/// Take an exclusive lock on `path` (created if need be, mode 0600). With `wait` it blocks until the
/// lock is free; without it, `None` means someone else holds it. The lock is released when the
/// returned file is dropped.
#[cfg(unix)]
pub(crate) fn lock(path: &Path, wait: bool) -> Result<Option<fs::File>, Error> {
    use rustix::fs::{FlockOperation, flock};
    use std::os::unix::fs::OpenOptionsExt;
    let file = fs::OpenOptions::new().create(true).truncate(false).write(true).mode(0o600).open(path)?;
    let operation = if wait { FlockOperation::LockExclusive } else { FlockOperation::NonBlockingLockExclusive };
    match flock(&file, operation) {
        Ok(()) => Ok(Some(file)),
        Err(error) if !wait && error == rustix::io::Errno::WOULDBLOCK => Ok(None),
        Err(error) => Err(error.into()),
    }
}

#[cfg(not(unix))]
pub(crate) fn lock(path: &Path, wait: bool) -> Result<Option<fs::File>, Error> {
    std_lock(path, wait, false)
}

/// [`lock`] and [`lock_shared`] where there is no `flock`: std's own file locks (`LockFileEx` on
/// Windows), with the same meaning. Built everywhere so that its tests run on every system.
#[cfg_attr(unix, allow(dead_code))]
fn std_lock(path: &Path, wait: bool, shared: bool) -> Result<Option<fs::File>, Error> {
    let file = fs::OpenOptions::new().create(true).truncate(false).write(true).open(path)?;
    let taken = match (wait, shared) {
        (true, false) => file.lock().map_err(fs::TryLockError::Error),
        (true, true) => file.lock_shared().map_err(fs::TryLockError::Error),
        (false, false) => file.try_lock(),
        (false, true) => file.try_lock_shared(),
    };
    match taken {
        Ok(()) => Ok(Some(file)),
        Err(fs::TryLockError::WouldBlock) => Ok(None),
        Err(fs::TryLockError::Error(error)) => Err(error.into()),
    }
}

/// Write `bytes` to `path` through a temporary file in the same folder, so a reader never sees a
/// half-written file. The file is readable by its owner only. A symlinked `path` stays a link and
/// its target is written; a link to a missing file is an error.
pub(crate) fn write_private(path: &Path, bytes: &[u8]) -> Result<(), Error> {
    let target = match path.canonicalize() {
        Ok(target) => target,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound && !path.is_symlink() => path.to_path_buf(),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return Err(format!("{} is a link to a missing file; create the file or remove the link", path.display()).into());
        }
        Err(error) => return Err(error.into()),
    };
    let path = target.as_path();
    let temporary = path.with_extension(format!("tmp.{}", std::process::id()));
    let mut options = fs::OpenOptions::new();
    options.create(true).truncate(true).write(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let written = options.open(&temporary).and_then(|mut file| {
        file.write_all(bytes)?;
        file.sync_all()?;
        fs::rename(&temporary, path)
    });
    if written.is_err() {
        // It may hold secrets: a failed write leaves nothing behind.
        let _ = fs::remove_file(&temporary);
    }
    Ok(written?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_lock_without_flock_really_locks() {
        let dir = std::env::temp_dir().join(format!("typo-std-lock-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("accounts.lock");
        let held = std_lock(&path, false, false).unwrap().expect("free");
        assert!(std_lock(&path, false, false).unwrap().is_none(), "a second holder waits");
        assert!(std_lock(&path, false, true).unwrap().is_none(), "a shared one too");
        drop(held);
        let shared = std_lock(&path, false, true).unwrap().expect("free again");
        assert!(std_lock(&path, false, true).unwrap().is_some(), "shared holders share");
        assert!(std_lock(&path, false, false).unwrap().is_none());
        drop(shared);
        assert!(std_lock(&path, true, false).unwrap().is_some(), "waiting takes it once free");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn writes_are_complete_private_and_replace_the_old_file() {
        let dir = std::env::temp_dir().join(format!("typo-fsutil-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let file = dir.join("data.json");
        write_private(&file, b"one").unwrap();
        write_private(&file, b"second").unwrap();
        assert_eq!(fs::read(&file).unwrap(), b"second");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(fs::metadata(&file).unwrap().permissions().mode() & 0o777, 0o600);
        }
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 1, "no temporary file is left behind");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_failed_write_leaves_no_temporary_file() {
        let dir = std::env::temp_dir().join(format!("typo-fsutil-fail-{}", std::process::id()));
        // The rename fails: the target is a folder with something in it.
        fs::create_dir_all(dir.join("data.json/inside")).unwrap();
        assert!(write_private(&dir.join("data.json"), b"secret").is_err());
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 1);
        let _ = fs::remove_dir_all(&dir);
    }

    #[cfg(unix)]
    #[test]
    fn a_held_lock_is_refused_without_waiting_and_granted_once_released() {
        let dir = std::env::temp_dir().join(format!("typo-fsutil-lock-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join(".lock");
        let held = lock(&path, false).unwrap().expect("first lock");
        assert!(lock(&path, false).unwrap().is_none(), "second lock must be refused");
        drop(held);
        // Another test starting a process can hold a copy of the lock until that process execs.
        let free = (0..100).any(|_| {
            lock(&path, false).unwrap().is_some() || {
                std::thread::sleep(std::time::Duration::from_millis(10));
                false
            }
        });
        assert!(free, "the lock is free once released");
        let _ = fs::remove_dir_all(&dir);
    }
}
