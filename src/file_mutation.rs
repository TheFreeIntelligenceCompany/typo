//! Serialize file mutations that resolve to the same file.
//!
//! Pi's `withFileMutationQueue` keys a process-wide queue by
//! `realpath(path.resolve(path))`, falling back to the resolved path when the
//! file is missing (`ENOENT`) or a path component is not a directory
//! (`ENOTDIR`). Other resolution failures surface as the tool error, with the
//! reference executable reporting the failed `lstat`. Write and edit tools
//! hold the queue for the whole read/modify/write so parallel calls through
//! relative, absolute and symlinked spellings cannot lose each other's work.

use crate::Error;
use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, LazyLock, Mutex};

#[derive(Default)]
struct FileQueue {
    order: Mutex<VecDeque<Arc<()>>>,
    changed: Condvar,
}

static QUEUES: LazyLock<Mutex<HashMap<PathBuf, Arc<FileQueue>>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

/// Resolve the queue key the way Pi does. Only a missing target (`ENOENT`) or a
/// non-directory ancestor (`ENOTDIR`) falls back to the requested path; any
/// other resolution error is reported before the tool runs.
pub fn queue_key(path: &Path) -> Result<PathBuf, Error> {
    let key = match std::fs::canonicalize(path) {
        Ok(key) => key,
        // Win32 accepts NUL through any directory, but its device handle has
        // no filesystem name for GetFinalPathNameByHandleW to return.
        #[cfg(windows)]
        Err(error)
            if error.kind() == std::io::ErrorKind::InvalidInput
                && path
                    .file_name()
                    .is_some_and(|name| name.eq_ignore_ascii_case("NUL")) =>
        {
            return Ok(PathBuf::from(r"\\.\NUL"));
        }
        Err(error)
            if matches!(
                error.kind(),
                std::io::ErrorKind::NotFound | std::io::ErrorKind::NotADirectory
            ) =>
        {
            path.to_owned()
        }
        Err(error) => return Err(crate::tools::fs_error(error, "lstat", Some(path))),
    };
    #[cfg(windows)]
    if let Some(text) = key.to_str() {
        return Ok(PathBuf::from(
            crate::path_input::canonical_windows_path(text).as_ref(),
        ));
    }
    Ok(key)
}

/// A reserved place in one file's mutation queue.
///
/// Call [`Reservation::wait`] on the executing thread, then drop the
/// reservation once the mutation has settled. Dropping releases the next
/// waiter even when the operation failed or was aborted.
pub struct Reservation {
    key: PathBuf,
    queue: Arc<FileQueue>,
    token: Arc<()>,
}

impl Reservation {
    pub fn wait(&self) {
        let order = self.queue.order.lock().unwrap();
        drop(
            self.queue
                .changed
                .wait_while(order, |order| {
                    !order
                        .front()
                        .is_some_and(|front| Arc::ptr_eq(front, &self.token))
                })
                .unwrap(),
        );
    }
}

impl Drop for Reservation {
    fn drop(&mut self) {
        // Registration and removal use the same lock order, including when the
        // last owner releases the key while a new caller is registering.
        let mut queues = QUEUES.lock().unwrap();
        let mut order = self.queue.order.lock().unwrap();
        let index = order
            .iter()
            .position(|slot| Arc::ptr_eq(slot, &self.token))
            .unwrap();
        order.remove(index);
        if order.is_empty() {
            queues.remove(&self.key);
        } else if index == 0 {
            self.queue.changed.notify_all();
        }
    }
}

pub fn reserve(path: &Path) -> Result<Reservation, Error> {
    let key = queue_key(path)?;
    let mut queues = QUEUES.lock().unwrap();
    let queue = queues.entry(key.clone()).or_default().clone();
    let token = Arc::new(());
    queue.order.lock().unwrap().push_back(token.clone());
    Ok(Reservation { key, queue, token })
}

/// Whether reading `metadata`'s file ends: a regular file, or `/dev/null`. A pipe can block
/// for ever and a device such as `/dev/zero` never runs out.
pub(crate) fn is_readable_to_end(metadata: &std::fs::Metadata) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::{FileTypeExt, MetadataExt};
        metadata.is_file()
            || metadata.file_type().is_char_device()
                && std::fs::metadata("/dev/null").is_ok_and(|null| null.rdev() == metadata.rdev())
    }
    #[cfg(not(unix))]
    {
        !metadata.is_dir()
    }
}

/// Open `path` for reading it whole, or `None` when it is not a file that can be. The type is
/// checked on the opened file, and opening never waits for the other end of a pipe.
pub(crate) fn open_readable(
    options: &mut std::fs::OpenOptions,
    path: &Path,
) -> std::io::Result<Option<std::fs::File>> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(rustix::fs::OFlags::NONBLOCK.bits() as i32);
    }
    let file = options.open(path)?;
    Ok(is_readable_to_end(&file.metadata()?).then_some(file))
}

/// Take the lock `edit` and `write` hold while they change a file. Another program may hold it
/// for as long as it likes, so the wait ends on cancel and after half a minute.
pub(crate) fn lock(
    file: &std::fs::File,
    name: &str,
    cancel: &crate::provider::Cancellation,
) -> Result<(), Error> {
    let started = std::time::Instant::now();
    loop {
        match file.try_lock() {
            Ok(()) => return Ok(()),
            Err(std::fs::TryLockError::Error(error)) => return Err(error.into()),
            Err(std::fs::TryLockError::WouldBlock) => {}
        }
        if cancel.aborted() {
            return Err("Operation aborted".into());
        }
        if started.elapsed() >= std::time::Duration::from_secs(30) {
            return Err(format!("Did not change {name}: another program holds a lock on it. Stop that program or wait for it to finish, then try again.").into());
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
}

/// Both built-ins keep their reservation through the last write and length update.
///
/// A regular file (`truncate`) is overwritten in place, which keeps hard links, locks and
/// permissions. So that a failure cannot leave a mix of old and new content, the space is
/// reserved before the first byte is written, and the bytes being replaced are kept to put
/// back if the write still fails. Pipes and devices are only written to.
pub(crate) fn write_contents(
    file: &mut std::fs::File,
    prefix: &[u8],
    content: &[u8],
    truncate: bool,
) -> Result<(), Error> {
    use std::io::Write;
    #[cfg(test)]
    BEFORE_WRITE.with(|hook| {
        if let Some(hook) = hook.take() {
            hook();
        }
    });
    let length = (prefix.len() + content.len()) as u64;
    let mut previous = None;
    if truncate {
        let old_length = file
            .metadata()
            .map_err(|error| crate::tools::fs_error(error, "fstat", None))?
            .len();
        // Only the overwritten range needs keeping: the rest is cut off after success.
        previous = read_start(file, old_length.min(length)).map(|bytes| (bytes, old_length));
        if let Err(error) = reserve_space(file, old_length, length) {
            // A failed reservation may already have grown the file.
            let _ = file.set_len(old_length);
            return Err(crate::tools::fs_error(error, "write", None));
        }
    }
    let written = file
        .write_all(prefix)
        .and_then(|()| file.write_all(content));
    if let Err(error) = written {
        if let Some((bytes, old_length)) = previous {
            restore(file, &bytes, old_length);
        }
        return Err(crate::tools::fs_error(error, "write", None));
    }
    if truncate {
        file.set_len(length)
            .map_err(|error| crate::tools::fs_error(error, "ftruncate", None))?;
    }
    Ok(())
}

/// The first `length` bytes of `file`, leaving its position at the start. `None` when the
/// file cannot be read; the caller then relies on the reservation alone.
fn read_start(file: &mut std::fs::File, length: u64) -> Option<Vec<u8>> {
    use std::io::{Read, Seek};
    let mut bytes = Vec::new();
    file.rewind().ok()?;
    let read = file.by_ref().take(length).read_to_end(&mut bytes);
    file.rewind().ok()?;
    read.ok().map(|_| bytes)
}

/// Allocate room for `length` bytes, so a full disk, quota or size limit is reported before
/// anything is overwritten. File systems without the operation are written as before.
fn reserve_space(file: &std::fs::File, old_length: u64, length: u64) -> std::io::Result<()> {
    // macOS truncates when the requested range is shorter than the file, so only ask to grow.
    #[cfg(any(target_os = "linux", target_os = "android", target_os = "freebsd", target_vendor = "apple"))]
    if length > 0 && (cfg!(not(target_vendor = "apple")) || length > old_length) {
        use rustix::{fs::FallocateFlags, io::Errno};
        loop {
            match rustix::fs::fallocate(file, FallocateFlags::empty(), 0, length) {
                Ok(()) => break,
                Err(Errno::INTR) => continue,
                Err(error @ (Errno::NOSPC | Errno::DQUOT | Errno::FBIG | Errno::IO)) => {
                    return Err(error.into());
                }
                Err(_) => break,
            }
        }
    }
    let _ = (file, old_length, length);
    Ok(())
}

/// Best effort: the original write error is what gets reported.
fn restore(file: &mut std::fs::File, bytes: &[u8], length: u64) {
    use std::io::{Seek, Write};
    // Under a size limit this write can fail too, after restoring every byte that changed.
    let _ = file.rewind().and_then(|()| file.write_all(bytes));
    let _ = file.set_len(length);
}

#[cfg(test)]
std::thread_local! {
    static BEFORE_WRITE: std::cell::Cell<Option<Box<dyn FnOnce()>>> = const { std::cell::Cell::new(None) };
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use std::sync::mpsc;

    fn temp_dir(label: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "pi-file-mutation-{label}-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[cfg(unix)]
    #[test]
    fn symlink_aliases_share_one_queue() {
        let dir = temp_dir("symlink");
        std::fs::write(dir.join("target"), "original").unwrap();
        std::os::unix::fs::symlink("target", dir.join("alias")).unwrap();
        assert_eq!(
            queue_key(&dir.join("target")).unwrap(),
            queue_key(&dir.join("alias")).unwrap()
        );
        let first = reserve(&dir.join("target")).unwrap();
        let alias = reserve(&dir.join("alias")).unwrap();
        let (send, recv) = mpsc::channel();
        std::thread::scope(|scope| {
            scope.spawn(move || {
                alias.wait();
                send.send(()).unwrap();
            });
            assert!(matches!(
                recv.recv_timeout(std::time::Duration::from_millis(30)),
                Err(mpsc::RecvTimeoutError::Timeout)
            ));
            drop(first);
            recv.recv_timeout(std::time::Duration::from_secs(5))
                .unwrap();
        });
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn missing_files_fall_back_to_the_resolved_path() {
        let dir = temp_dir("missing");
        assert_eq!(
            queue_key(&dir.join("missing")).unwrap(),
            dir.join("missing")
        );
        // ENOTDIR falls back too: a file used as a directory component.
        std::fs::write(dir.join("plain"), "").unwrap();
        assert_eq!(
            queue_key(&dir.join("plain").join("child")).unwrap(),
            dir.join("plain").join("child")
        );
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn resolution_failures_report_the_reference_lstat_error() {
        let dir = temp_dir("loop");
        std::os::unix::fs::symlink("loop", dir.join("loop")).unwrap();
        let error = queue_key(&dir.join("loop").join("file")).unwrap_err();
        let message = error.to_string();
        assert!(
            message.starts_with("ELOOP: too many symbolic links encountered, lstat '"),
            "{message}"
        );
        assert!(message.ends_with("loop/file'"), "{message}");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn different_files_do_not_wait() {
        let dir = temp_dir("parallel");
        let first = dir.join("first");
        let second = dir.join("second");
        std::fs::write(&first, "").unwrap();
        std::fs::write(&second, "").unwrap();
        let held = reserve(&first).unwrap();
        let (started, acquired) = mpsc::channel();
        std::thread::scope(|scope| {
            let second = second.clone();
            scope.spawn(move || {
                reserve(&second).unwrap().wait();
                started.send(()).unwrap();
            });
            acquired
                .recv_timeout(std::time::Duration::from_secs(5))
                .expect("a queued file waited for another file's mutation");
        });
        drop(held);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn reservations_run_in_registration_order() {
        let dir = temp_dir("order");
        let path = dir.join("file");
        std::fs::write(&path, "").unwrap();
        let log = Arc::new(Mutex::new(Vec::new()));
        std::thread::scope(|scope| {
            for index in 0..3 {
                let path = path.clone();
                let log = log.clone();
                let reservation = reserve(&path).unwrap();
                scope.spawn(move || {
                    reservation.wait();
                    log.lock().unwrap().push(index);
                    std::thread::sleep(std::time::Duration::from_millis(20));
                });
            }
        });
        assert_eq!(*log.lock().unwrap(), [0, 1, 2]);
        assert!(
            !QUEUES
                .lock()
                .unwrap()
                .contains_key(&queue_key(&path).unwrap())
        );
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn cancelling_a_waiter_leaves_the_active_mutation_ahead_of_every_successor() {
        let dir = temp_dir("cancel-waiter");
        let path = dir.join("file");
        let first = reserve(&path).unwrap();
        first.wait();
        let cancelled = reserve(&path).unwrap();
        let next = reserve(&path).unwrap();
        drop(cancelled);
        let (acquired, result) = mpsc::channel();
        std::thread::scope(|scope| {
            scope.spawn(move || {
                next.wait();
                acquired.send(()).unwrap();
            });
            assert!(matches!(
                result.recv_timeout(std::time::Duration::from_millis(50)),
                Err(mpsc::RecvTimeoutError::Timeout)
            ));
            drop(first);
            result
                .recv_timeout(std::time::Duration::from_secs(5))
                .unwrap();
        });
        std::fs::remove_dir_all(dir).unwrap();
    }

    fn overlap(
        first_op: (&str, json::JsonValue),
        second_op: (&str, json::JsonValue),
        abort_first: bool,
        initial: &str,
        expected: &str,
    ) {
        use crate::provider::Cancellation;
        use std::time::Duration;
        let dir = temp_dir(first_op.0);
        let path = dir.join("file.txt");
        std::fs::write(&path, initial).unwrap();
        let mut shell = crate::shell::Settings::default();
        shell.cwd.clone_from(&dir);
        let cancellation = Cancellation::default();
        let (first_writing, started) = mpsc::channel();
        let (finish_write, release) = mpsc::channel();
        let (second_writing, successor) = mpsc::channel();
        let limit = Duration::from_secs(5);
        std::thread::scope(|scope| {
            let run = |(tool, args): (&str, json::JsonValue), cancel: &Cancellation| {
                crate::tools::execute(tool, args, cancel, &json::JsonValue::Null, false, &shell)
                    .map_err(|error| error.to_string())
            };
            let cancelled = cancellation.clone();
            let first = scope.spawn(move || {
                BEFORE_WRITE.set(Some(Box::new(move || {
                    first_writing.send(()).unwrap();
                    release.recv_timeout(limit).unwrap();
                })));
                run(first_op, &cancelled)
            });
            started.recv_timeout(limit).unwrap();
            if abort_first {
                cancellation.abort();
            }
            let second = scope.spawn(move || {
                BEFORE_WRITE.set(Some(Box::new(move || second_writing.send(()).unwrap())));
                run(second_op, &Cancellation::default())
            });
            assert!(matches!(
                successor.recv_timeout(Duration::from_millis(20)),
                Err(mpsc::RecvTimeoutError::Timeout)
            ));
            finish_write.send(()).unwrap();
            let result = first.join().unwrap();
            if abort_first {
                assert_eq!(result.unwrap_err(), "Operation aborted");
            } else {
                result.unwrap();
            }
            successor.recv_timeout(limit).unwrap();
            second.join().unwrap().unwrap();
        });
        assert_eq!(std::fs::read_to_string(path).unwrap(), expected);
        std::fs::remove_dir_all(dir).unwrap();
    }

    fn edit(old: &str, new: &str) -> (&'static str, json::JsonValue) {
        (
            "edit",
            json::object! {path:"file.txt",edits:[{oldText:old,newText:new}]},
        )
    }

    fn write(text: &str) -> (&'static str, json::JsonValue) {
        ("write", json::object! {path:"file.txt",content:text})
    }

    #[test]
    fn parallel_edits_preserve_both_changes() {
        overlap(
            edit("alpha", "ALPHA"),
            edit("beta", "BETA"),
            false,
            "alpha\nbeta\ngamma\n",
            "ALPHA\nBETA\ngamma\n",
        );
    }

    #[test]
    fn edit_and_write_share_the_queue() {
        overlap(
            edit("original", "edited"),
            write("replacement\n"),
            false,
            "original\n",
            "replacement\n",
        );
    }

    #[test]
    fn write_keeps_the_queue_until_an_aborted_write_settles() {
        overlap(write("first\n"), write("second\n"), true, "", "second\n");
    }

    #[test]
    fn edit_keeps_the_queue_until_an_aborted_write_settles() {
        overlap(
            edit("alpha", "ALPHA"),
            edit("beta", "BETA"),
            true,
            "alpha\nbeta\n",
            "ALPHA\nBETA\n",
        );
    }

    #[test]
    fn dropping_a_reservation_releases_the_next_waiter() {
        let dir = temp_dir("release");
        let path = dir.join("file");
        std::fs::write(&path, "").unwrap();
        let first = reserve(&path).unwrap();
        let second = reserve(&path).unwrap();
        let mut file = std::fs::OpenOptions::new()
            .append(true)
            .open(&path)
            .unwrap();
        drop(first);
        second.wait();
        writeln!(file, "second").unwrap();
        drop(file);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
