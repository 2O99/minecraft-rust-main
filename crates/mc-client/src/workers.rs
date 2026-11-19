//! Background threads for the chunk work the game thread hands off.
//!
//! Vanilla 1.7.10 does this work on two threads: the integrated server's
//! (chunk generation) and the client's (`WorldRenderer.updateRenderer`,
//! meshing at most a few render chunks per frame). Here both are spread
//! over worker threads, scheduled by the OS like any other thread; what
//! they produce is the same.

use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;

/// Workers for a pool of chunk jobs: as many as the CPU profile gives them
/// (one per E-core thread on an Intel hybrid CPU...), else every hardware
/// thread but the game thread's and one more (the GPU driver's), at least
/// two.
pub fn worker_count() -> usize {
    crate::cpu_profile::worker_threads(
        std::thread::available_parallelism()
            .map_or(4, |n| n.get())
            .saturating_sub(2)
            .max(2),
    )
}

/// Threads running the same function on each job sent to them; results
/// come back in the order they finish.
pub struct Pool<J, R> {
    jobs: Option<Sender<J>>,
    results: Receiver<R>,
    threads: Vec<JoinHandle<()>>,
}

impl<J: Send + 'static, R: Send + 'static> Pool<J, R> {
    /// Start `n` threads named `name-i` running `work`.
    pub fn new(name: &str, n: usize, work: impl Fn(J) -> R + Send + Sync + 'static) -> Self {
        Self::with_stack(name, n, None, work)
    }

    /// [`Pool::new`] with threads of `stack` bytes of stack, for work that
    /// recurses deeper than the default allows.
    pub fn with_stack(
        name: &str,
        n: usize,
        stack: Option<usize>,
        work: impl Fn(J) -> R + Send + Sync + 'static,
    ) -> Self {
        let (job_tx, job_rx) = mpsc::channel::<J>();
        let (res_tx, res_rx) = mpsc::channel::<R>();
        let job_rx = Arc::new(Mutex::new(job_rx));
        let work = Arc::new(work);
        let mut threads = Vec::with_capacity(n);
        for i in 0..n {
            let (rx, tx, work) = (Arc::clone(&job_rx), res_tx.clone(), Arc::clone(&work));
            let mut builder = std::thread::Builder::new().name(format!("{name}-{i}"));
            if let Some(size) = stack {
                builder = builder.stack_size(size);
            }
            let spawned = builder.spawn(move || {
                crate::cpu_profile::on_worker_start();
                loop {
                    // One worker waits on the channel at a time; the
                    // others wait for the lock.
                    let next = match rx.lock() {
                        Ok(r) => r.recv(),
                        Err(_) => break,
                    };
                    let Ok(job) = next else { break };
                    if tx.send(work(job)).is_err() {
                        break;
                    }
                }
            });
            match spawned {
                Ok(h) => threads.push(h),
                Err(e) => tracing::error!("couldn't start a {name} thread: {e}"),
            }
        }
        Pool {
            jobs: Some(job_tx),
            results: res_rx,
            threads,
        }
    }

    /// How many threads are running.
    pub fn threads(&self) -> usize {
        self.threads.len()
    }

    /// Queue a job. False when no thread is left to run it.
    pub fn send(&self, job: J) -> bool {
        !self.threads.is_empty() && self.jobs.as_ref().is_some_and(|t| t.send(job).is_ok())
    }

    /// A finished result, if one is waiting.
    pub fn try_recv(&self) -> Option<R> {
        self.results.try_recv().ok()
    }

    /// The next result, waiting at most `timeout` for it.
    pub fn recv_timeout(&self, timeout: Duration) -> Option<R> {
        // Timed out, or every worker gone: nothing either way.
        self.results.recv_timeout(timeout).ok()
    }
}

impl<J, R> Drop for Pool<J, R> {
    fn drop(&mut self) {
        // Closing the job channel stops the threads once they are idle.
        self.jobs = None;
        for t in self.threads.drain(..) {
            // A thread may be blocked handing in a result: keep draining.
            while !t.is_finished() {
                while self.results.try_recv().is_ok() {}
                std::thread::yield_now();
            }
            let _ = t.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_job_comes_back_once() {
        let pool = Pool::new("test", 4, |n: u32| n * 2);
        for n in 0..100 {
            assert!(pool.send(n));
        }
        let mut got: Vec<u32> = (0..100)
            .map(|_| pool.recv_timeout(Duration::from_secs(5)).expect("result"))
            .collect();
        got.sort_unstable();
        assert_eq!(got, (0..100).map(|n| n * 2).collect::<Vec<_>>());
        assert!(pool.try_recv().is_none());
    }
}
