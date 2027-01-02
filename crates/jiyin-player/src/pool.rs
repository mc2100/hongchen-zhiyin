//! A two-tier lazy worker pool for playback-side jobs.
//!
//! Short control tasks (lyrics, remote state, played reporting) must never be
//! held up behind tasks that block on the network or decode audio, so the
//! pool keeps two separate queues:
//!
//! * [`CONTROL_WORKERS`] workers for control tasks ([`spawn`]);
//! * [`IO_WORKERS`] workers for potentially blocking IO/decoding tasks
//!   ([`spawn_io`]: opening a stream, ahead prefetch, download fetch,
//!   offline analysis, radio feed).
//!
//! Both tiers start lazily and reuse their workers; a burst of track changes
//! does not grow the thread count linearly.

use std::collections::VecDeque;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex, OnceLock};
use std::thread;

/// Workers for short control tasks (lyrics, remote state, played reporting).
pub(crate) const CONTROL_WORKERS: usize = 4;
/// Workers for tasks that may block on network or decode audio.
pub(crate) const IO_WORKERS: usize = 8;

enum Job {
    Run(Box<dyn FnOnce() + Send + 'static>),
}

struct PoolInner {
    queue: Mutex<VecDeque<Job>>,
    wake: Condvar,
    /// Actually alive workers (decremented when a worker exits).
    live: Arc<Mutex<usize>>,
    /// Jobs currently running.
    busy: AtomicUsize,
    cap: usize,
}

struct Pool {
    inner: OnceLock<Arc<PoolInner>>,
    spawned: AtomicUsize,
}

static CONTROL: Pool = Pool {
    inner: OnceLock::new(),
    spawned: AtomicUsize::new(0),
};
static IO: Pool = Pool {
    inner: OnceLock::new(),
    spawned: AtomicUsize::new(0),
};

struct LiveGuard {
    live: Arc<Mutex<usize>>,
}

impl Drop for LiveGuard {
    fn drop(&mut self) {
        if let Ok(mut guard) = self.live.lock() {
            *guard = guard.saturating_sub(1);
        }
    }
}

fn pool_inner(pool: &Pool, cap: usize) -> Arc<PoolInner> {
    pool.inner
        .get_or_init(|| {
            Arc::new(PoolInner {
                queue: Mutex::new(VecDeque::new()),
                wake: Condvar::new(),
                live: Arc::new(Mutex::new(0)),
                busy: AtomicUsize::new(0),
                cap,
            })
        })
        .clone()
}

fn ensure_worker(pool: &Pool, inner: &Arc<PoolInner>, prefix: &'static str) {
    let mut live = inner.live.lock().unwrap_or_else(|e| e.into_inner());
    let busy = inner.busy.load(Ordering::Relaxed);
    if *live > 0 && busy < *live {
        return;
    }
    if *live >= inner.cap {
        return;
    }
    *live += 1;
    let number = *live;
    drop(live);
    let inner_clone = inner.clone();
    let spawned = thread::Builder::new()
        .name(format!("{prefix}-{number}"))
        .spawn(move || worker_loop(inner_clone));
    if spawned.is_ok() {
        pool.spawned.fetch_add(1, Ordering::Relaxed);
    } else if let Ok(mut guard) = inner.live.lock() {
        *guard = guard.saturating_sub(1);
    }
}

fn worker_loop(inner: Arc<PoolInner>) {
    let _guard = LiveGuard {
        live: inner.live.clone(),
    };
    while let Some(Job::Run(job)) = inner.pop() {
        // A panicking job must not skip the busy decrement or take its worker
        // down with it; the guard above still accounts for a real exit.
        let _ = catch_unwind(AssertUnwindSafe(job));
        inner.busy.fetch_sub(1, Ordering::Relaxed);
    }
}

impl PoolInner {
    /// Pops one job. The busy count is incremented under the same queue lock
    /// the job was taken from, so no window exists where a worker looks idle
    /// while it is about to run a job.
    fn pop(&self) -> Option<Job> {
        let mut queue = self.queue.lock().unwrap_or_else(|e| e.into_inner());
        loop {
            if let Some(job) = queue.pop_front() {
                self.busy.fetch_add(1, Ordering::Relaxed);
                return Some(job);
            }
            queue = self.wake.wait(queue).unwrap_or_else(|e| e.into_inner());
        }
    }
}

fn push_and_wake(pool: &Pool, inner: &Arc<PoolInner>, job: Job, prefix: &'static str) {
    {
        let mut queue = inner.queue.lock().unwrap_or_else(|e| e.into_inner());
        queue.push_back(job);
    }
    inner.wake.notify_one();
    ensure_worker(pool, inner, prefix);
}

/// Runs a short control task on the control tier.
pub(crate) fn spawn(job: impl FnOnce() + Send + 'static) {
    let inner = pool_inner(&CONTROL, CONTROL_WORKERS);
    push_and_wake(&CONTROL, &inner, Job::Run(Box::new(job)), "jiyin-pool");
}

/// Runs a potentially blocking IO/decoding task on the IO tier.
pub(crate) fn spawn_io(job: impl FnOnce() + Send + 'static) {
    let inner = pool_inner(&IO, IO_WORKERS);
    push_and_wake(&IO, &inner, Job::Run(Box::new(job)), "jiyin-io");
}

#[cfg(test)]
fn counts(pool: &Pool) -> (usize, usize) {
    let live = pool
        .inner
        .get()
        .and_then(|inner| inner.live.lock().ok())
        .map(|guard| *guard)
        .unwrap_or(0);
    (pool.spawned.load(Ordering::Relaxed), live)
}

#[cfg(test)]
pub(crate) fn control_counts() -> (usize, usize) {
    counts(&CONTROL)
}

#[cfg(test)]
pub(crate) fn io_counts() -> (usize, usize) {
    counts(&IO)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicBool, AtomicU64};
    use std::time::{Duration, Instant};

    fn wait_count(done: &Arc<AtomicU64>, want: u64, timeout: Duration) {
        let deadline = Instant::now() + timeout;
        while done.load(Ordering::Relaxed) < want && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    #[test]
    fn control_jobs_run_and_stay_under_cap() {
        let done = Arc::new(AtomicU64::new(0));
        for _ in 0..40 {
            let done = done.clone();
            spawn(move || {
                std::thread::sleep(Duration::from_millis(1));
                done.fetch_add(1, Ordering::Relaxed);
            });
        }
        wait_count(&done, 40, Duration::from_secs(5));
        assert_eq!(done.load(Ordering::Relaxed), 40);
        let (_, live) = control_counts();
        assert!(live <= CONTROL_WORKERS);
    }

    #[test]
    fn io_jobs_run_and_stay_under_cap() {
        let done = Arc::new(AtomicU64::new(0));
        for _ in 0..40 {
            let done = done.clone();
            spawn_io(move || {
                std::thread::sleep(Duration::from_millis(1));
                done.fetch_add(1, Ordering::Relaxed);
            });
        }
        wait_count(&done, 40, Duration::from_secs(5));
        assert_eq!(done.load(Ordering::Relaxed), 40);
        let (_, live) = io_counts();
        assert!(live <= IO_WORKERS);
    }

    #[test]
    fn a_burst_does_not_grow_threads_beyond_the_pool() {
        let control_before = control_counts().0;
        let io_before = io_counts().0;
        let done = Arc::new(AtomicU64::new(0));
        for _ in 0..30 {
            let d1 = done.clone();
            spawn(move || {
                std::thread::sleep(Duration::from_millis(1));
                d1.fetch_add(1, Ordering::Relaxed);
            });
            let d2 = done.clone();
            spawn_io(move || {
                std::thread::sleep(Duration::from_millis(1));
                d2.fetch_add(1, Ordering::Relaxed);
            });
        }
        wait_count(&done, 60, Duration::from_secs(5));
        assert_eq!(done.load(Ordering::Relaxed), 60);
        let (control_spawned, control_live) = control_counts();
        let (io_spawned, io_live) = io_counts();
        assert!(control_live <= CONTROL_WORKERS);
        assert!(io_live <= IO_WORKERS);
        assert!(control_spawned - control_before <= CONTROL_WORKERS);
        assert!(io_spawned - io_before <= IO_WORKERS);
    }

    #[test]
    fn a_panicking_job_leaves_the_pool_usable() {
        let (_, control_before) = control_counts();
        spawn(|| panic!("boom"));
        // Let the worker unwind and carry on before the follow-up jobs.
        std::thread::sleep(Duration::from_millis(50));
        let done = Arc::new(AtomicU64::new(0));
        for _ in 0..10 {
            let d = done.clone();
            spawn(move || {
                d.fetch_add(1, Ordering::Relaxed);
            });
        }
        wait_count(&done, 10, Duration::from_secs(5));
        assert_eq!(done.load(Ordering::Relaxed), 10);
        let (_, live) = control_counts();
        assert!(live <= CONTROL_WORKERS);
        assert!(live >= control_before.min(1));
    }

    #[test]
    fn control_tier_is_not_blocked_by_a_stuffed_io_tier() {
        let gate = Arc::new(AtomicBool::new(false));
        let io_done = Arc::new(AtomicU64::new(0));
        // Fill every IO worker with a job that blocks until the gate opens.
        for _ in 0..IO_WORKERS {
            let gate = gate.clone();
            let io_done = io_done.clone();
            spawn_io(move || {
                while !gate.load(Ordering::Relaxed) {
                    std::thread::sleep(Duration::from_millis(2));
                }
                io_done.fetch_add(1, Ordering::Relaxed);
            });
        }
        // Let the IO pool accept all blocking jobs.
        std::thread::sleep(Duration::from_millis(30));
        let control_done = Arc::new(AtomicBool::new(false));
        let control = control_done.clone();
        spawn(move || control.store(true, Ordering::Relaxed));
        let deadline = Instant::now() + Duration::from_secs(2);
        while !control_done.load(Ordering::Relaxed) && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(2));
        }
        assert!(
            control_done.load(Ordering::Relaxed),
            "control job was blocked behind the stuffed IO tier"
        );
        gate.store(true, Ordering::Relaxed);
        wait_count(&io_done, IO_WORKERS as u64, Duration::from_secs(5));
    }
}
