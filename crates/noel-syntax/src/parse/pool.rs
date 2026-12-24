//! Shared background parsers. One ticket per buffer with an outstanding
//! parse. A ticket may have one running and one queued snapshot. Jobs
//! never wait for one another and only hold the queue lock for scheduling.

use std::collections::VecDeque;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::thread;

pub(super) fn ticket(visible: bool) -> Option<Ticket> {
    // Retry on the next overrun if no thread could be started.
    static POOL: Mutex<Option<Pool>> = Mutex::new(None);
    let mut pool = POOL.lock().unwrap();
    if pool.is_none() {
        let cores = thread::available_parallelism().map_or(1, usize::from);
        *pool = Pool::new(cores.saturating_sub(1).clamp(1, 4));
    }
    pool.as_ref().map(|pool| pool.ticket(visible))
}

struct Pool(Arc<Shared>);

struct Shared {
    limit: usize,
    queue: Mutex<Queue>,
    ready: Condvar,
}

#[derive(Default)]
struct Queue {
    pending: VecDeque<Job>,
    workers: usize,
    busy: usize,
    visible_run: usize,
    closed: bool,
}

struct Job {
    slot: Arc<Slot>,
    run: Box<dyn FnOnce() + Send>,
}

struct Slot {
    visible: AtomicBool,
    // Changed only under the queue lock.
    running: AtomicBool,
}

pub(super) struct Ticket {
    shared: Arc<Shared>,
    slot: Arc<Slot>,
    pub(super) cancel: Arc<AtomicBool>,
    protected: bool,
}

impl Pool {
    fn new(limit: usize) -> Option<Self> {
        let shared = Arc::new(Shared {
            limit,
            queue: Mutex::default(),
            ready: Condvar::new(),
        });
        shared.start(&mut shared.queue.lock().unwrap())?;
        Some(Self(shared))
    }

    fn ticket(&self, visible: bool) -> Ticket {
        Ticket {
            shared: self.0.clone(),
            slot: Arc::new(Slot {
                visible: AtomicBool::new(visible),
                running: AtomicBool::new(false),
            }),
            cancel: Arc::new(AtomicBool::new(false)),
            protected: false,
        }
    }
}

impl Drop for Pool {
    fn drop(&mut self) {
        self.0.queue.lock().unwrap().closed = true;
        self.0.ready.notify_all();
    }
}

impl Queue {
    fn position(&self, slot: &Arc<Slot>) -> Option<usize> {
        self.pending.iter().position(|j| Arc::ptr_eq(&j.slot, slot))
    }

    // FIFO within each class. Even with continuous visible work, serve a
    // hidden buffer at least once every four dispatches if one is ready.
    fn next(&mut self) -> Option<Job> {
        let prefer_visible = self.visible_run < 3;
        let mut other = None;
        let preferred = self.pending.iter().enumerate().find_map(|(i, job)| {
            if job.slot.running.load(Ordering::Relaxed) {
                return None;
            }
            if job.slot.visible.load(Ordering::Relaxed) == prefer_visible {
                return Some(i);
            }
            other.get_or_insert(i);
            None
        });
        let job = self.pending.remove(preferred.or(other)?)?;
        job.slot.running.store(true, Ordering::Relaxed);
        self.busy += 1;
        if job.slot.visible.load(Ordering::Relaxed) {
            self.visible_run = (self.visible_run + 1).min(3);
        } else {
            self.visible_run = 0;
        }
        Some(job)
    }
}

impl Shared {
    fn start(self: &Arc<Self>, queue: &mut Queue) -> Option<()> {
        let shared = self.clone();
        thread::Builder::new()
            .name(format!("noel-parse-{}", queue.workers))
            .spawn(move || shared.work())
            .ok()?;
        queue.workers += 1;
        Some(())
    }

    fn work(&self) {
        let mut queue = self.queue.lock().unwrap();
        while !queue.closed {
            let Some(job) = queue.next() else {
                queue = self.ready.wait(queue).unwrap();
                continue;
            };
            drop(queue);
            // A failed parse disconnects its receiver. Keep the thread
            // available for unrelated buffers, including after a bad waker.
            let _ = catch_unwind(AssertUnwindSafe(job.run));
            queue = self.queue.lock().unwrap();
            job.slot.running.store(false, Ordering::Relaxed);
            queue.busy -= 1;
        }
    }
}

impl Ticket {
    pub(super) fn set_visible(&self, visible: bool) {
        self.slot.visible.store(visible, Ordering::Relaxed);
    }

    /// Before replacing a snapshot. Cancel the first obsolete parse, but
    /// let a replacement that has started finish so even continuous typing
    /// makes progress. Its tree can be edited forward unless the change
    /// log has already moved past it.
    pub(super) fn supersede(&mut self, can_rebase: bool) -> bool {
        if self.protected && can_rebase {
            let queue = self.shared.queue.lock().unwrap();
            if queue.position(&self.slot).is_none() {
                return false;
            }
        }
        self.protected = true;
        self.cancel.store(true, Ordering::Relaxed);
        self.cancel = Arc::new(AtomicBool::new(false));
        true
    }

    pub(super) fn submit(&self, run: impl FnOnce(&AtomicBool) + Send + 'static) {
        let stop = self.cancel.clone();
        let job = Job {
            slot: self.slot.clone(),
            run: Box::new(move || {
                if !stop.load(Ordering::Relaxed) {
                    run(&stop);
                }
            }),
        };
        let mut queue = self.shared.queue.lock().unwrap();
        // Replace in place, keeping the buffer's spot. Never destroy a
        // parser or a captured notifier while holding the queue lock.
        if let Some(i) = queue.position(&self.slot) {
            let old = std::mem::replace(&mut queue.pending[i], job);
            drop(queue);
            drop(old);
        } else {
            queue.pending.push_back(job);
            // One active buffer can use the same worker on every key.
            // Grow only for independent buffers. A replacement waiting
            // on its own running parse cannot use another worker.
            if queue.workers < self.shared.limit {
                let ready = queue
                    .pending
                    .iter()
                    .filter(|j| !j.slot.running.load(Ordering::Relaxed))
                    .count();
                if queue.busy + ready > queue.workers {
                    // Existing workers can drain the queue on failure.
                    let _ = self.shared.start(&mut queue);
                }
            }
            drop(queue);
            self.shared.ready.notify_one();
        }
    }
}

impl Drop for Ticket {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
        let mut queue = self.shared.queue.lock().unwrap();
        if let Some(i) = queue.position(&self.slot) {
            let old = queue.pending.remove(i);
            drop(queue);
            drop(old);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc;
    use std::time::Duration;

    use super::*;

    const WAIT: Duration = Duration::from_secs(10);

    // Hold a worker until the test releases it. Only the timeouts guard
    // against deadlock. No ordering assertion depends on elapsed time.
    fn block(task: &Ticket) -> mpsc::Sender<()> {
        let (started, ready) = mpsc::channel();
        let (release, gate) = mpsc::channel();
        task.submit(move |_| {
            started.send(()).unwrap();
            gate.recv_timeout(WAIT).unwrap();
        });
        ready.recv_timeout(WAIT).unwrap();
        release
    }

    #[test]
    fn concurrency_is_bounded_and_visibility_changes_reorder_waiting_jobs() {
        let pool = Pool::new(2).unwrap();
        let first = pool.ticket(false);
        let second = pool.ticket(false);
        let release = block(&first);
        assert_eq!(pool.0.queue.lock().unwrap().workers, 1);
        let last = block(&second);
        assert_eq!(pool.0.queue.lock().unwrap().workers, 2);
        let (tx, rx) = mpsc::channel();
        let jobs: Vec<_> = [false, true, true, true, true, false]
            .into_iter()
            .enumerate()
            .map(|(i, visible)| {
                let job = pool.ticket(visible);
                let tx = tx.clone();
                job.submit(move |_| tx.send(i).unwrap());
                job
            })
            .collect();
        assert_eq!(pool.0.queue.lock().unwrap().pending.len(), 6);
        jobs[0].set_visible(true);
        jobs[2].set_visible(false);
        release.send(()).unwrap();
        // FIFO within each class, including the older hidden job after
        // three visible jobs. The second worker is still occupied.
        for expected in [0, 1, 3, 2, 4, 5] {
            assert_eq!(rx.recv_timeout(WAIT).unwrap(), expected);
        }
        last.send(()).unwrap();
    }

    #[test]
    fn a_busy_buffer_keeps_only_the_latest_snapshot_and_can_make_progress() {
        let pool = Pool::new(2).unwrap();
        let mut task = pool.ticket(true);
        let (started, ready) = mpsc::channel();
        let (release, gate) = mpsc::channel();
        let (tx, rx) = mpsc::channel();
        let result = tx.clone();
        task.submit(move |cancel| {
            started.send(()).unwrap();
            gate.recv_timeout(WAIT).unwrap();
            result.send((0, cancel.load(Ordering::Relaxed))).unwrap();
        });
        ready.recv_timeout(WAIT).unwrap();
        for i in 1..100 {
            assert!(task.supersede(true));
            let tx = tx.clone();
            task.submit(move |_| tx.send((i, false)).unwrap());
        }
        // Superseding a busy buffer doesn't start a second worker.
        assert_eq!(pool.0.queue.lock().unwrap().workers, 1);
        // Closing a queued buffer removes its work.
        let other = pool.ticket(false);
        let end = block(&other);
        let abandoned = pool.ticket(false);
        abandoned.submit(move |_| tx.send((100, false)).unwrap());
        assert_eq!(pool.0.queue.lock().unwrap().pending.len(), 2);
        drop(abandoned);
        assert_eq!(pool.0.queue.lock().unwrap().pending.len(), 1);

        release.send(()).unwrap();
        assert_eq!(rx.recv_timeout(WAIT).unwrap(), (0, true));
        assert_eq!(rx.recv_timeout(WAIT).unwrap(), (99, false));
        end.send(()).unwrap();
    }

    #[test]
    fn an_active_replacement_runs_until_it_cannot_be_rebased() {
        let pool = Pool::new(1).unwrap();
        let mut task = pool.ticket(true);
        let first = block(&task);
        assert!(task.supersede(true));
        first.send(()).unwrap();
        let second = block(&task);
        let stop = task.cancel.clone();
        assert!(!task.supersede(true));
        assert!(!stop.load(Ordering::Relaxed));
        assert!(task.supersede(false));
        assert!(stop.load(Ordering::Relaxed));
        second.send(()).unwrap();
    }
}
