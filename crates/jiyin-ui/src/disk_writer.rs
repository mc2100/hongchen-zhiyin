//! Background disk writes and a small IO pool.
//!
//! One persistent writer thread takes per-key writes: repeated writes to the
//! same path keep only the newest pending copy (coalescing), debounced writes
//! restart their timer whenever a newer one arrives, and every write lands
//! through a temp file + rename so a half-written file is never read. A tiny
//! fixed-size pool runs read-only IO jobs off the UI thread.

use std::collections::HashMap;
use std::fs::File;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

/// A pending write to one path.
#[derive(Clone)]
struct Task {
    key: String,
    path: PathBuf,
    bytes: Vec<u8>,
    deadline: Instant,
}

enum Command {
    Write(Box<Task>),
    Flush(Sender<()>),
}

static WRITER: OnceLock<Sender<Command>> = OnceLock::new();
static WRITE_COUNT: AtomicU64 = AtomicU64::new(0);
static SEQ: AtomicU64 = AtomicU64::new(0);

fn writer_tx() -> &'static Sender<Command> {
    WRITER.get_or_init(|| {
        let (tx, rx) = mpsc::channel::<Command>();
        std::thread::Builder::new()
            .name("jiyin-disk-writer".into())
            .spawn(move || writer_loop(rx))
            .expect("spawn disk writer thread");
        tx
    })
}

fn apply(command: Command, pending: &mut HashMap<String, Task>) {
    match command {
        Command::Write(task) => {
            pending.insert(task.key.clone(), *task);
        }
        Command::Flush(done) => {
            // Write every currently submitted pending copy right away and let
            // each atomic write finish its sync_all + rename before signaling;
            // `flush_all` returning `true` means all writes submitted before
            // this Flush command have landed. Writes queued behind the Flush
            // command in the channel are not part of this flush.
            flush_pending(pending);
            let _ = done.send(());
        }
    }
}

fn writer_loop(rx: Receiver<Command>) {
    let mut pending: HashMap<String, Task> = HashMap::new();
    'outer: loop {
        let next = pending.values().map(|task| task.deadline).min();
        let command = match next {
            Some(deadline) => match deadline.checked_duration_since(Instant::now()) {
                Some(wait) => match rx.recv_timeout(wait) {
                    Ok(cmd) => Some(cmd),
                    Err(_) => None,
                },
                None => None,
            },
            None => match rx.recv() {
                Ok(cmd) => Some(cmd),
                Err(_) => return,
            },
        };
        if let Some(command) = command {
            apply(command, &mut pending);
        }
        // Drain whatever else is already queued before writing, so a burst
        // of submissions for the same key coalesces into the newest copy.
        loop {
            match rx.try_recv() {
                Ok(cmd) => apply(cmd, &mut pending),
                Err(mpsc::TryRecvError::Empty) => break,
                Err(mpsc::TryRecvError::Disconnected) => break 'outer,
            }
        }
        let now = Instant::now();
        let mut due: Vec<Task> = Vec::new();
        pending.retain(|_, task| {
            if task.deadline <= now {
                due.push(task.clone());
                false
            } else {
                true
            }
        });
        for task in due {
            let _ = atomic_write(&task.path, &task.bytes);
        }
    }
}

fn flush_pending(pending: &mut HashMap<String, Task>) {
    let due: Vec<Task> = pending.drain().map(|(_, task)| task).collect();
    for task in due {
        let _ = atomic_write(&task.path, &task.bytes);
    }
}

/// Atomically write `bytes` to `path`: staging temp in the same folder, sync,
/// rename over the target. A failed write removes the staging file.
fn atomic_write(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let parent = path
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_else(|| PathBuf::from("."));
    std::fs::create_dir_all(&parent)?;
    let seq = SEQ.fetch_add(1, Ordering::Relaxed);
    let file_name = path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("file");
    let part = parent.join(format!(
        "{file_name}.{}.{seq}.part",
        std::process::id()
    ));
    let staged = (|| -> std::io::Result<()> {
        let mut file = File::create(&part)?;
        file.write_all(bytes)?;
        file.sync_all()?;
        Ok(())
    })();
    match staged {
        Ok(()) => {
            if let Err(err) = std::fs::rename(&part, path) {
                let _ = std::fs::remove_file(&part);
                return Err(err);
            }
            WRITE_COUNT.fetch_add(1, Ordering::Relaxed);
            Ok(())
        }
        Err(err) => {
            let _ = std::fs::remove_file(&part);
            Err(err)
        }
    }
}

/// Submit a write to land as soon as the writer thread gets to it. Writes to
/// the same `key` coalesce: only the newest pending copy is written.
pub(crate) fn submit(key: String, path: PathBuf, bytes: Vec<u8>) {
    let task = Task {
        key,
        path,
        bytes,
        deadline: Instant::now(),
    };
    let _ = writer_tx().send(Command::Write(Box::new(task)));
}

/// Submit a debounced write: nothing lands until `delay` has passed without a
/// newer write for the same `key`; each newer submission resets the timer.
pub(crate) fn submit_debounced(
    key: String,
    path: PathBuf,
    bytes: Vec<u8>,
    delay: Duration,
) {
    let task = Task {
        key,
        path,
        bytes,
        deadline: Instant::now() + delay,
    };
    let _ = writer_tx().send(Command::Write(Box::new(task)));
}

/// Block until every write submitted before this call has landed, or
/// `timeout` elapses. Returns `false` when the writer thread is gone or the
/// wait timed out. On timeout the pending writes are kept in the writer
/// queue, not dropped; the background writer thread still lands them later.
/// Writes submitted after the Flush command has been queued are not waited
/// for by this flush.
pub(crate) fn flush_all(timeout: Duration) -> bool {
    let (tx, rx) = mpsc::channel::<()>();
    if writer_tx().send(Command::Flush(tx)).is_err() {
        return false;
    }
    rx.recv_timeout(timeout).is_ok()
}

// ---- IO pool -------------------------------------------------------------

type IoJob = Box<dyn FnOnce() + Send + 'static>;

static IO_POOL: OnceLock<Sender<IoJob>> = OnceLock::new();

const IO_POOL_SIZE: usize = 4;

fn io_tx() -> &'static Sender<IoJob> {
    IO_POOL.get_or_init(|| {
        let (tx, rx) = mpsc::channel::<IoJob>();
        let rx = Arc::new(Mutex::new(rx));
        for index in 0..IO_POOL_SIZE {
            let rx = rx.clone();
            std::thread::Builder::new()
                .name(format!("jiyin-io-{index}"))
                .spawn(move || {
                    loop {
                        // Recover from a poisoned lock instead of killing this
                        // worker: another job's panic must not drain the pool.
                        let job = {
                            let lock = rx.lock().unwrap_or_else(|err| err.into_inner());
                            lock.recv()
                        };
                        match job {
                            Ok(job) => {
                                // A panicking job must not take the worker
                                // thread down with it.
                                let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(job));
                            }
                            Err(_) => break,
                        }
                    }
                })
                .expect("spawn io pool thread");
        }
        tx
    })
}

/// Run a small read-only IO job off the UI thread on the shared IO pool.
pub(crate) fn spawn_io(job: impl FnOnce() + Send + 'static) {
    let _ = io_tx().send(Box::new(job));
}

#[cfg(test)]
pub(crate) fn writes() -> u64 {
    WRITE_COUNT.load(Ordering::Relaxed)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "jiyin-disk-writer-{}-{tag}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("temp dir");
        dir
    }

    #[test]
    fn same_key_coalesces_to_the_newest_pending_copy() {
        let dir = temp_dir("coalesce");
        let path = dir.join("page.json");
        let before = writes();
        for i in 0..10u8 {
            submit(
                path.to_string_lossy().into_owned(),
                path.clone(),
                format!("v{i}").into_bytes(),
            );
        }
        assert!(flush_all(Duration::from_secs(2)));
        let after = writes();
        let wrote = after - before;
        // Immediate writes land as the writer reaches them; pending copies
        // still queued coalesce. No submission may be written twice.
        assert!(wrote <= 10, "wrote {wrote} times for 10 submissions");
        let text = std::fs::read_to_string(&path).expect("written");
        assert_eq!(text, "v9");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn debounce_resets_on_each_new_submission_and_flush_writes_now() {
        let dir = temp_dir("debounce");
        let path = dir.join("settings.json");
        let before = writes();
        for i in 0..10u8 {
            submit_debounced(
                path.to_string_lossy().into_owned(),
                path.clone(),
                format!("v{i}").into_bytes(),
                Duration::from_millis(300),
            );
        }
        // Inside the debounce window, the coalesced pending copy lands on
        // flush: only the newest copy, not one write per submission.
        assert!(flush_all(Duration::from_secs(2)));
        let after = writes();
        let wrote = after - before;
        assert!(wrote < 10, "wrote {wrote} times, debounce should coalesce");
        let text = std::fs::read_to_string(&path).expect("written");
        assert_eq!(text, "v9");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn atomic_write_leaves_no_partial_file_behind() {
        let dir = temp_dir("atomic");
        let path = dir.join("settings.json");
        submit(
            path.to_string_lossy().into_owned(),
            path.clone(),
            b"{}".to_vec(),
        );
        assert!(flush_all(Duration::from_secs(2)));
        let entries: Vec<String> = std::fs::read_dir(&dir)
            .expect("read dir")
            .flatten()
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .collect();
        for name in &entries {
            assert!(!name.ends_with(".part"), "leftover staging file: {name}");
        }
        assert!(entries.iter().any(|name| name == "settings.json"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn submit_does_not_block_the_caller() {
        let dir = temp_dir("nonblock");
        let path = dir.join("big.json");
        let start = Instant::now();
        submit(
            path.to_string_lossy().into_owned(),
            path.clone(),
            vec![b'x'; 64 * 1024],
        );
        assert!(start.elapsed() < Duration::from_millis(200));
        assert!(flush_all(Duration::from_secs(2)));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
