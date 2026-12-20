//! Read-only work that can wait for the filesystem. Only the command
//! that started a job can receive its result, and quitting drops the job
//! without waiting for a blocked system call to finish.

use std::sync::{Arc, Weak, mpsc};
use std::time::Duration;

use crate::{CmdError, CmdResult, Editor};

pub(crate) struct Cancel(Weak<()>);

impl Cancel {
    pub(crate) fn is_canceled(&self) -> bool {
        self.0.strong_count() == 0
    }

    pub(crate) fn check(&self) -> CmdResult {
        if self.is_canceled() {
            Err(CmdError::Quit)
        } else {
            Ok(())
        }
    }
}

/// Wait for a worker, checking for C-g as for a synchronous subprocess.
/// The worker should check its token between blocking operations.
pub(crate) fn run<T: Send + 'static>(
    ed: &mut Editor,
    work: impl FnOnce(Cancel) -> Result<T, CmdError> + Send + 'static,
) -> Result<T, CmdError> {
    let owner = Arc::new(());
    let cancel = Cancel(Arc::downgrade(&owner));
    let (tx, rx) = mpsc::channel();
    let worker = std::thread::Builder::new().spawn(move || {
        let _ = tx.send(work(cancel));
    })?;
    loop {
        ed.check_quit()?;
        match rx.recv_timeout(Duration::from_millis(10)) {
            Ok(result) => return result,
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => {
                // Let the editor's usual panic handler log a worker panic.
                if let Err(panic) = worker.join() {
                    std::panic::resume_unwind(panic);
                }
                return Err(CmdError::user("File worker stopped"));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::Harness;

    #[test]
    fn quitting_wakes_command_and_cancels_worker() {
        let mut h = Harness::new();
        let quit = h.frontend.state.borrow().interrupt.clone();
        let (tx, rx) = mpsc::channel();
        let result = run(&mut h.ed, move |cancel| {
            quit.store(true, std::sync::atomic::Ordering::SeqCst);
            while !cancel.is_canceled() {
                std::thread::sleep(Duration::from_millis(1));
            }
            tx.send(()).unwrap();
            Ok(())
        });
        assert!(matches!(result, Err(CmdError::Quit)));
        rx.recv_timeout(Duration::from_secs(5)).unwrap();
    }
}
