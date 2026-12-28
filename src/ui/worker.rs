use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, SyncSender};
use std::sync::Arc;
use std::thread;

use crate::config::AppDirs;
use crate::reduce::{run_isolation, IsolationRequest, IsolationResult, TrialRecord};
use crate::replay::ReplayRunner;
use crate::ui::state::LoadedWorkspaceData;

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

#[derive(Debug, Clone)]
pub enum DemoWorkerEvent {
    Progress(String),
    Finished {
        data: Box<LoadedWorkspaceData>,
        note: String,
    },
    Failed(String),
}

pub struct DemoJobHandle {
    pub cancel: Arc<AtomicBool>,
    pub rx: Receiver<DemoWorkerEvent>,
    pub status_line: String,
}

impl DemoJobHandle {
    pub fn request_cancel(&self) {
        self.cancel.store(true, Ordering::SeqCst);
    }

    /// Spawn guided demo initialization off the UI thread so the terminal stays responsive.
    pub fn spawn(dirs: AppDirs) -> Self {
        let (tx, rx): (SyncSender<DemoWorkerEvent>, Receiver<DemoWorkerEvent>) =
            mpsc::sync_channel(16);
        let cancel = Arc::new(AtomicBool::new(false));
        let cancel_worker = Arc::clone(&cancel);

        thread::spawn(move || {
            let tx_prog = tx.clone();
            let outcome = crate::cli::setup_and_load_demo_with_progress(
                &dirs,
                cancel_worker.as_ref(),
                |msg| {
                    let _ = tx_prog.try_send(DemoWorkerEvent::Progress(msg.to_string()));
                },
            );
            match outcome {
                Ok((data, note)) => {
                    let _ = tx.send(DemoWorkerEvent::Finished {
                        data: Box::new(data),
                        note,
                    });
                }
                Err(e) => {
                    let _ = tx.send(DemoWorkerEvent::Failed(e.message));
                }
            }
        });

        Self {
            cancel,
            rx,
            status_line: "Setting up real 1-min demo...".to_string(),
        }
    }
}
