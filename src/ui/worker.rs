use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, SyncSender};
use std::sync::Arc;
use std::thread;

use crate::reduce::{run_isolation, IsolationRequest, IsolationResult, TrialRecord};
use crate::replay::ReplayRunner;

#[derive(Debug, Clone)]
pub enum WorkerEvent {
    TrialUpdate {
        job_id: u64,
        trial: TrialRecord,
    },
    Finished {
        job_id: u64,
        result: Box<IsolationResult>,
    },
    Failed {
        job_id: u64,
        error: String,
    },
}

pub struct ActiveJobHandle {
    pub job_id: u64,
    pub cancel: Arc<AtomicBool>,
    pub rx: Receiver<WorkerEvent>,
    pub completed: bool,
    pub live_trials: Vec<TrialRecord>,
    pub status_line: String,
}

impl ActiveJobHandle {
    pub fn request_cancel(&self) {
        self.cancel.store(true, Ordering::SeqCst);
    }

    /// Spawn a background isolation job using a bounded channel (`cap = 64`).
    /// Never blocks rendering or interrupts active work when themes change.
    pub fn spawn(job_id: u64, req: IsolationRequest, runner: Arc<dyn ReplayRunner>) -> Self {
        let (tx, rx): (SyncSender<WorkerEvent>, Receiver<WorkerEvent>) = mpsc::sync_channel(64);
        let cancel = Arc::new(AtomicBool::new(false));
        let cancel_worker = Arc::clone(&cancel);

        let check_name = req.check_name.clone();
        thread::spawn(move || {
            let tx_trial = tx.clone();
            let outcome = run_isolation(&req, runner.as_ref(), cancel_worker.as_ref(), |trial| {
                // Non-blocking send on bounded channel so worker never deadlocks UI.
                let _ = tx_trial.try_send(WorkerEvent::TrialUpdate {
                    job_id,
                    trial: trial.clone(),
                });
            });
            match outcome {
                Ok(res) => {
                    let _ = tx.send(WorkerEvent::Finished {
                        job_id,
                        result: Box::new(res),
                    });
                }
                Err(e) => {
                    let _ = tx.send(WorkerEvent::Failed {
                        job_id,
                        error: e.message,
                    });
                }
            }
        });

        Self {
            job_id,
            cancel,
            rx,
            completed: false,
            live_trials: Vec::new(),
            status_line: format!("Running job #{job_id} ({check_name})"),
        }
    }
}
