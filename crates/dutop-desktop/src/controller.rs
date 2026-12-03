use dutop_core::tree::Snapshot;
use std::{
    io,
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicUsize, Ordering},
        mpsc::{self, Receiver, TryRecvError},
    },
    thread,
};

struct Job {
    result: Receiver<io::Result<Snapshot>>,
    cancel: Arc<AtomicBool>,
    entries: Arc<AtomicUsize>,
}

#[derive(Default)]
pub struct Controller {
    pub snapshot: Option<Snapshot>,
    pub selected: usize,
    pub error: Option<String>,
    pub status: String,
    job: Option<Job>,
}

impl Controller {
    pub fn busy(&self) -> bool {
        self.job.is_some()
    }
    pub fn entries(&self) -> usize {
        self.job
            .as_ref()
            .map_or(0, |j| j.entries.load(Ordering::Relaxed))
    }
    pub fn cancel(&mut self) {
        if let Some(job) = &self.job {
            job.cancel.store(true, Ordering::Relaxed);
            self.status = "Cancelling…".into();
        }
    }
    pub fn start(&mut self, root: PathBuf) -> io::Result<()> {
        if self.busy() {
            return Err(io::Error::other("A scan is already running"));
        }
        let (tx, result) = mpsc::sync_channel(1);
        let cancel = Arc::new(AtomicBool::new(false));
        let entries = Arc::new(AtomicUsize::new(0));
        let worker_cancel = Arc::clone(&cancel);
        let worker_entries = Arc::clone(&entries);
        thread::Builder::new()
            .name("dutop-scan".into())
            .spawn(move || {
                let snapshot = Snapshot::scan_with(&root, &worker_cancel, &mut |n| {
                    worker_entries.store(n, Ordering::Relaxed);
                });
                let _ = tx.send(snapshot);
            })?;
        self.job = Some(Job {
            result,
            cancel,
            entries,
        });
        self.error = None;
        self.status = "Scanning… Previous results remain visible until complete.".into();
        Ok(())
    }
    /// True only when a new complete or explicitly partial observation replaces the view.
    pub fn poll(&mut self) -> bool {
        let Some(job) = &self.job else {
            return false;
        };
        let result = match job.result.try_recv() {
            Err(TryRecvError::Empty) => return false,
            Err(TryRecvError::Disconnected) => {
                Err(io::Error::other("Scan worker ended unexpectedly"))
            }
            Ok(result) => result,
        };
        let result = if job.cancel.load(Ordering::Relaxed) {
            Err(io::Error::new(io::ErrorKind::Interrupted, "Scan cancelled"))
        } else {
            result
        };
        self.job = None;
        match result {
            Ok(snapshot) => {
                self.status = if snapshot.partial {
                    format!("Partial scan · {} unreadable entries", snapshot.skipped)
                } else {
                    "Scan complete".into()
                };
                self.snapshot = Some(snapshot);
                self.selected = 0;
                true
            }
            Err(error) => {
                if error.kind() == io::ErrorKind::Interrupted {
                    self.status = "Scan cancelled · previous observation preserved".into();
                } else {
                    self.status = "Scan failed · previous observation preserved".into();
                    self.error = Some(error.to_string());
                }
                false
            }
        }
    }
}

impl Drop for Controller {
    fn drop(&mut self) {
        self.cancel();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cancellation_wins_over_a_completed_but_unconsumed_result() {
        let previous = tempfile::tempdir().unwrap();
        let replacement = tempfile::tempdir().unwrap();
        let cancel = Arc::new(AtomicBool::new(false));
        let (sender, receiver) = mpsc::sync_channel(1);
        sender
            .send(Snapshot::scan(replacement.path(), &cancel))
            .unwrap();
        let mut controller = Controller {
            snapshot: Some(Snapshot::scan(previous.path(), &cancel).unwrap()),
            job: Some(Job {
                result: receiver,
                cancel,
                entries: Arc::new(AtomicUsize::new(0)),
            }),
            selected: 0,
            error: None,
            status: String::new(),
        };
        let old_root = controller.snapshot.as_ref().unwrap().root.clone();
        controller.cancel();
        assert!(!controller.poll());
        assert_eq!(controller.snapshot.as_ref().unwrap().root, old_root);
        assert!(!controller.busy());
        assert!(controller.status.contains("cancelled"));
    }
}
