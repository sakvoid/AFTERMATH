use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use crossterm::event::{
    KeyCode, KeyEvent, KeyEventKind, KeyModifiers, MouseButton, MouseEvent, MouseEventKind,
};
use ratatui::layout::Rect;

use crate::config::{
    save_appearance, AppDirs, AppearanceConfig, GlyphMode, MotionMode, SaveAppearanceOutcome,
    SplashMode,
};
use crate::incident::{EvidenceLabel, PairedIncident};
use crate::policy::sanitise_single_line;
use crate::rank::{CandidateRank, FileDiffEntry};
use crate::recover::RecoveryPatchItem;
use crate::reduce::IsolationResult;
use crate::replay::{ReplayCapability, ReplayRunner};
use crate::review::SessionReview;
use crate::scenes::{LastVerdict, SceneSessionState, SceneSignals, ThemeId};
use crate::store::{CheckpointRecord, EventRecord, RecallRecord, RunRecord, SessionRecord};
use crate::ui::worker::{ActiveJobHandle, DemoJobHandle, DemoWorkerEvent, WorkerEvent};

pub const SPLASH_DURATION: Duration = Duration::from_millis(2400);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AppView {
    Overview,
    Start,
    Timeline,
    Investigate,
    Isolate,
    Verify,
    Recall,
    Review,
    Recovery,
    Export,
}

impl AppView {
    pub const MENU: [AppView; 6] = [
        AppView::Start,
        AppView::Investigate,
        AppView::Timeline,
        AppView::Recall,
        AppView::Review,
        AppView::Recovery,
    ];

    pub fn label(self) -> &'static str {
        match self {
            AppView::Overview => "Overview",
            AppView::Start => "Start session",
            AppView::Timeline => "Timeline",
            AppView::Investigate => "Investigate",
            AppView::Isolate => "Isolate",
            AppView::Verify => "Verify",
            AppView::Recall => "Recall",
            AppView::Review => "Review",
            AppView::Recovery => "Recovery",
            AppView::Export => "Export",
        }
    }
}

#[derive(Debug, Clone)]
pub struct LoadedWorkspaceData {
    pub repo_root: Option<PathBuf>,
    pub project_alias: String,
    pub session: Option<SessionRecord>,
    pub events: Vec<EventRecord>,
    pub checkpoints: Vec<CheckpointRecord>,
    pub runs: Vec<RunRecord>,
    pub paired_incident: Option<PairedIncident>,
    pub diffs: Vec<FileDiffEntry>,
    pub candidates: Vec<CandidateRank>,
    pub isolation: Option<IsolationResult>,
    pub review: Option<SessionReview>,
    pub recall_items: Vec<RecallRecord>,
    pub recovery_items: Vec<RecoveryPatchItem>,
    pub export_markdown: String,
    pub scope_included: Vec<String>,
    pub scope_omitted: Vec<(String, String)>,
    pub replay_capability: ReplayCapability,
    pub pending_isolation: Option<crate::reduce::IsolationRequest>,
}

impl Default for LoadedWorkspaceData {
    fn default() -> Self {
        Self {
            repo_root: None,
            project_alias: "no-project".to_string(),
            session: None,
            events: Vec::new(),
            checkpoints: Vec::new(),
            runs: Vec::new(),
            paired_incident: None,
            diffs: Vec::new(),
            candidates: Vec::new(),
            isolation: None,
            review: None,
            recall_items: Vec::new(),
            recovery_items: Vec::new(),
            export_markdown: "No recorded session available to export yet.".to_string(),
            scope_included: Vec::new(),
            scope_omitted: Vec::new(),
            replay_capability: ReplayCapability::Unavailable {
                reason: "Replay capability not probed.".to_string(),
            },
            pending_isolation: None,
        }
    }
}

#[derive(Debug, Clone)]
pub struct ThemePickerState {
    pub open: bool,
    pub query: String,
    pub saved_config: AppearanceConfig,
    pub preview_config: AppearanceConfig,
    pub cursor: usize,
    pub show_toml: bool,
}

impl ThemePickerState {
    pub fn filtered_themes(&self) -> Vec<ThemeId> {
        let q = self.query.trim().to_ascii_lowercase();
        if q.is_empty() {
            return ThemeId::ALL.to_vec();
        }
        ThemeId::ALL
            .into_iter()
            .filter(|id| {
                let def = crate::scenes::theme_definition(*id);
                id.as_str().contains(&q)
                    || def.name.to_ascii_lowercase().contains(&q)
                    || def.tagline.to_ascii_lowercase().contains(&q)
            })
            .collect()
    }
}

#[derive(Debug, Clone)]
pub struct CommandPaletteState {
    pub open: bool,
    pub query: String,
    pub cursor: usize,
}

pub const PALETTE_COMMANDS: &[(&str, &str)] = &[
    ("overview", "Go to Overview"),
    ("start", "Open Start session scope preview"),
    ("timeline", "Open Timeline"),
    ("investigate", "Open Investigate incident pair"),
    ("isolate", "Open Isolate view"),
    ("verify", "Open Verify controls"),
    ("recall", "Open Recall search"),
    ("review", "Open Review comparison"),
    ("recovery", "Open Recovery patch preview"),
    ("export", "Open Export preview"),
    ("theme", "Open Theme & Appearance picker"),
    ("ambient", "Toggle Ambient art mode"),
    ("pause", "Pause / resume animation"),
    ("splash", "Replay 2.4s launch splash"),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DemoAction {
    #[default]
    None,
    RunDemo,
    OpenIsolate,
    OpenExport,
    OpenHelp,
}

#[derive(Debug, Clone, Default)]
pub struct HitRegions {
    pub art_canvas: Rect,
    pub right_panel: Rect,
    pub prev_theme: Rect,
    pub next_theme: Rect,
    pub swatches: Vec<(Rect, ThemeId)>,
    pub menu_rows: Vec<(Rect, usize)>,
    pub demo_btn: Rect,
    pub demo_action: DemoAction,
}

pub struct AppState {
    pub dirs: AppDirs,
    pub appearance: AppearanceConfig,
    pub appearance_hash: Option<String>,
    pub saved_theme_id: String,
    pub appearance_warning: Option<String>,
    pub no_color: bool,
    pub view: AppView,
    pub menu_idx: usize,
    pub focused_pane: usize,
    pub selected_event_idx: usize,
    pub scrub_cp_idx: usize,
    pub manual_scrub: Option<f64>,
    pub scroll_offset: usize,
    pub last_max_scroll: Cell<usize>,
    pub pulse_started_at: Option<Instant>,
    pub filter_failures: bool,
    pub show_diff_modal: bool,
    pub recall_query: String,
    pub recall_typing: bool,
    pub paused: bool,
    pub ambient_mode: bool,
    pub help_open: bool,
    pub window_focused: bool,
    pub splash_started_at: Option<Instant>,
    pub splash_completed_once: bool,
    pub start_time: Instant,
    pub should_quit: bool,
    pub toast: Option<(String, Instant)>,
    pub picker: ThemePickerState,
    pub palette: CommandPaletteState,
    pub data: LoadedWorkspaceData,
    pub next_job_id: u64,
    pub active_job: Option<ActiveJobHandle>,
    pub active_demo: Option<DemoJobHandle>,
    pub custom_status_note: Option<String>,
    pub preview_only_exit: bool,
    pub hits: RefCell<HitRegions>,
}

impl AppState {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        dirs: AppDirs,
        appearance: AppearanceConfig,
        appearance_hash: Option<String>,
        appearance_warning: Option<String>,
        no_color: bool,
        initial_view: AppView,
        show_splash: bool,
        data: LoadedWorkspaceData,
    ) -> Self {
        let now = Instant::now();
        let splash_started_at = if show_splash && appearance.motion != MotionMode::Off {
            Some(now)
        } else {
            None
        };
        let scrub_cp_idx = data.checkpoints.len().saturating_sub(1);
        let picker = ThemePickerState {
            open: false,
            query: String::new(),
            saved_config: appearance.clone(),
            preview_config: appearance.clone(),
            cursor: ThemeId::ALL
                .iter()
                .position(|t| t.as_str() == appearance.theme)
                .unwrap_or(0),
            show_toml: false,
        };
        let saved_theme_id = appearance.theme.clone();
        Self {
            dirs,
            appearance,
            appearance_hash,
            saved_theme_id,
            appearance_warning,
            no_color,
            view: initial_view,
            menu_idx: 0,
            focused_pane: 1,
            selected_event_idx: 0,
            scrub_cp_idx,
            manual_scrub: None,
            scroll_offset: 0,
            last_max_scroll: Cell::new(0),
            pulse_started_at: None,
            filter_failures: false,
            show_diff_modal: false,
            recall_query: String::new(),
            recall_typing: false,
            paused: false,
            ambient_mode: false,
            help_open: false,
            window_focused: true,
            splash_started_at,
            splash_completed_once: false,
            start_time: now,
            should_quit: false,
            toast: None,
            picker,
            palette: CommandPaletteState {
                open: false,
                query: String::new(),
                cursor: 0,
            },
            data,
            next_job_id: 1,
            hits: RefCell::new(HitRegions::default()),
            active_job: None,
            active_demo: None,
            custom_status_note: None,
            preview_only_exit: false,
        }
    }

    pub fn set_view(&mut self, next: AppView) {
        if self.view != next {
            self.view = next;
            self.scroll_offset = 0;
            self.last_max_scroll.set(0);
        }
    }

    pub fn active_appearance(&self) -> &AppearanceConfig {
        if self.picker.open {
            &self.picker.preview_config
        } else {
            &self.appearance
        }
    }

    pub fn active_theme_id(&self) -> ThemeId {
        ThemeId::parse(&self.active_appearance().theme).unwrap_or(ThemeId::EventHorizon)
    }

    pub fn splash_progress(&self, now: Instant) -> Option<f64> {
        let start = self.splash_started_at?;
        if self.active_appearance().motion == MotionMode::Off {
            return None;
        }
        let elapsed = now.saturating_duration_since(start);
        if elapsed >= SPLASH_DURATION {
            None
        } else {
            Some((elapsed.as_secs_f64() / SPLASH_DURATION.as_secs_f64()).clamp(0.0, 1.0))
        }
    }

    pub fn tick(&mut self, now: Instant) {
        if let Some(start) = self.splash_started_at {
            if now.saturating_duration_since(start) >= SPLASH_DURATION {
                self.splash_started_at = None;
                self.splash_completed_once = true;
            }
        }
        if let Some((_, expires)) = &self.toast {
            if now >= *expires {
                self.toast = None;
            }
        }
        self.poll_worker();
    }

    pub fn poll_worker(&mut self) {
        let mut finished: Option<IsolationResult> = None;
        let mut failed: Option<String> = None;
        if let Some(job) = self.active_job.as_mut() {
            while let Ok(ev) = job.rx.try_recv() {
                match ev {
                    WorkerEvent::TrialUpdate { trial, .. } => {
                        job.status_line = format!(
                            "Job #{} · trial {} ({})",
                            job.job_id,
                            trial.id,
                            trial.outcome.as_str()
                        );
                        job.live_trials.push(trial);
                    }
                    WorkerEvent::Finished { result, .. } => {
                        job.completed = true;
                        job.status_line = format!(
                            "Job #{} finished · {}",
                            job.job_id,
                            result.evidence.display_label()
                        );
                        finished = Some(*result);
                    }
                    WorkerEvent::Failed { error, .. } => {
                        job.completed = true;
                        job.status_line = format!("Job #{} failed: {}", job.job_id, error);
                        failed = Some(error);
                    }
                }
            }
        }

        if let Some(res) = finished {
            let label = res.evidence.display_label().to_string();
            let mut persist_err = None;
            if let (Some(session), Some(pair)) = (&self.data.session, &self.data.paired_incident) {
                match crate::store::Store::open(&self.dirs.db_path()) {
                    Ok(store) => {
                        if let Err(e) = crate::cli::persist_isolation_result(
                            &store,
                            session,
                            &pair.fail_run.id,
                            pair.pass_run.as_ref().map(|r| r.id.as_str()),
                            &res,
                        ) {
                            persist_err = Some(e.message);
                        }
                    }
                    Err(e) => persist_err = Some(e.message),
                }
            }
            self.data.isolation = Some(res);
            crate::cli::refresh_workspace_after_isolation(&self.dirs, &mut self.data);
            self.active_job = None;
            if let Some(e) = persist_err {
                self.set_toast(format!(
                    "Replay done ({label}), save error: {}",
                    sanitise_single_line(&e)
                ));
            } else {
                self.set_toast(format!("Replay finished: {label}"));
            }
        } else if let Some(err) = failed {
            self.custom_status_note = Some(err.clone());
            self.active_job = None;
            self.set_toast(format!("Replay error: {}", sanitise_single_line(&err)));
        }

        let mut demo_finished: Option<(LoadedWorkspaceData, String)> = None;
        let mut demo_failed: Option<String> = None;
        if let Some(demo) = self.active_demo.as_mut() {
            while let Ok(ev) = demo.rx.try_recv() {
                match ev {
                    DemoWorkerEvent::Progress(msg) => {
                        demo.status_line = msg;
                    }
                    DemoWorkerEvent::Finished { data, note } => {
                        demo_finished = Some((*data, note));
                    }
                    DemoWorkerEvent::Failed(err) => {
                        demo_failed = Some(err);
                    }
                }
            }
        }
        if let Some((new_data, note)) = demo_finished {
            self.scrub_cp_idx = new_data.checkpoints.len().saturating_sub(1);
            self.manual_scrub = None;
            self.selected_event_idx = 0;
            self.scroll_offset = 0;
            self.data = new_data;
            self.active_demo = None;
            self.set_toast(note);
        } else if let Some(err) = demo_failed {
            self.active_demo = None;
            self.set_toast(format!("Demo error: {}", sanitise_single_line(&err)));
        }
    }

    pub fn start_background_job(
        &mut self,
        req: crate::reduce::IsolationRequest,
        runner: Arc<dyn ReplayRunner>,
    ) -> u64 {
        let id = self.next_job_id;
        self.next_job_id += 1;
        let handle = ActiveJobHandle::spawn(id, req, runner);
        self.active_job = Some(handle);
        id
    }

    pub fn set_toast(&mut self, msg: impl Into<String>) {
        self.toast = Some((msg.into(), Instant::now() + Duration::from_secs(3)));
    }

    pub fn filtered_events(&self) -> Vec<&EventRecord> {
        if self.filter_failures {
            self.data
                .events
                .iter()
                .filter(|e| matches!(e.verdict.as_deref(), Some("fail") | Some("timeout")))
                .collect()
        } else {
            self.data.events.iter().collect()
        }
    }

    pub fn scene_signals(&self, now: Instant) -> SceneSignals {
        let app = self.active_appearance();
        let session_state = if self.active_job.is_some() {
            SceneSessionState::Replaying
        } else if self
            .data
            .session
            .as_ref()
            .is_some_and(|s| s.state == "RECORDING")
        {
            SceneSessionState::Recording
        } else {
            SceneSessionState::Idle
        };

        let (evidence, last_verdict, discarded_ratio) = if let Some(iso) = &self.data.isolation {
            let total = (iso.candidate_files.len() + iso.discarded_files.len()).max(1);
            let ratio = iso.discarded_files.len() as f64 / total as f64;
            let lv = match iso.evidence {
                EvidenceLabel::VerifiedForCheck => LastVerdict::VerifiedPass,
                EvidenceLabel::Inconclusive => LastVerdict::Inconclusive,
                _ => LastVerdict::None,
            };
            (iso.evidence, lv, ratio)
        } else if self.active_job.is_some() {
            (EvidenceLabel::Reproduced, LastVerdict::None, 0.0)
        } else if self
            .data
            .runs
            .iter()
            .any(|r| r.verdict == "fail" || r.verdict == "timeout")
        {
            (EvidenceLabel::Candidate, LastVerdict::Fail, 0.0)
        } else {
            (EvidenceLabel::Observed, LastVerdict::None, 0.0)
        };

        let cp_count = self.data.checkpoints.len();
        let scrub_progress = self.manual_scrub.unwrap_or_else(|| {
            if cp_count <= 1 {
                0.5
            } else {
                (self.scrub_cp_idx.min(cp_count - 1) as f64) / ((cp_count - 1) as f64)
            }
        });

        let pulse = match self.pulse_started_at {
            Some(t) => {
                let dt = now.saturating_duration_since(t).as_secs_f64();
                if dt >= 0.65 {
                    0.0
                } else {
                    (1.0 - dt / 0.65).powi(2)
                }
            }
            None => 0.0,
        };

        let glyph_mode = match app.glyphs {
            GlyphMode::Ascii => crate::scenes::braille::RenderGlyphMode::Ascii,
            GlyphMode::Auto | GlyphMode::Braille => {
                crate::scenes::braille::RenderGlyphMode::Braille
            }
        };

        SceneSignals {
            session_state,
            evidence,
            scrub_progress,
            last_verdict,
            discarded_ratio,
            high_contrast: app.high_contrast,
            glyph_mode,
            splash_progress: self.splash_progress(now),
            pulse,
        }
    }

    pub fn select_theme(&mut self, id: ThemeId) {
        self.appearance.theme = id.as_str().to_string();
        self.picker.preview_config.theme = id.as_str().to_string();
        if let Some(pos) = ThemeId::ALL.iter().position(|t| *t == id) {
            self.picker.cursor = pos;
        }
        self.trigger_pulse();
    }

    pub fn cycle_theme(&mut self, delta: isize) {
        let len = ThemeId::ALL.len() as isize;
        let cur = ThemeId::ALL
            .iter()
            .position(|t| *t == self.active_theme_id())
            .unwrap_or(0) as isize;
        let next = ((cur + delta).rem_euclid(len)) as usize;
        self.select_theme(ThemeId::ALL[next]);
    }

    pub fn trigger_pulse(&mut self) {
        self.pulse_started_at = Some(Instant::now());
    }

    pub fn save_current_theme(&mut self) {
        let next = self.appearance.clone();
        self.appearance_warning = None;
        match save_appearance(&self.dirs, &next, self.appearance_hash.as_deref()) {
            SaveAppearanceOutcome::Saved { new_hash } => {
                self.appearance_hash = Some(new_hash);
                self.saved_theme_id = next.theme.clone();
                self.picker.saved_config = next;
                self.set_toast("✓ Saved theme");
            }
            SaveAppearanceOutcome::SessionOnly { reason } => {
                self.set_toast(format!("Session only ({})", sanitise_single_line(&reason)));
            }
            SaveAppearanceOutcome::Conflict { message } => {
                self.appearance_warning = Some(message);
                self.set_toast("Session only (concurrent edit detected)");
            }
        }
    }

    pub fn is_theme_unsaved(&self) -> bool {
        self.active_appearance().theme != self.saved_theme_id
    }

    /// Handle direct mouse interaction with the left live theme panel and right working options.
    pub fn handle_mouse(&mut self, mouse: MouseEvent) -> bool {
        if self.splash_started_at.is_some()
            || self.picker.open
            || self.palette.open
            || self.help_open
            || self.show_diff_modal
        {
            return false;
        }
        let x = mouse.column;
        let y = mouse.row;
        let in_rect = |r: Rect| -> bool {
            r.width > 0
                && r.height > 0
                && x >= r.x
                && x < r.x + r.width
                && y >= r.y
                && y < r.y + r.height
        };
        let hits = self.hits.borrow().clone();

        match mouse.kind {
            MouseEventKind::Down(MouseButton::Left) => {
                if in_rect(hits.prev_theme) {
                    self.cycle_theme(-1);
                    return true;
                }
                if in_rect(hits.next_theme) {
                    self.cycle_theme(1);
                    return true;
                }
                for (rect, tid) in hits.swatches {
                    if in_rect(rect) {
                        self.select_theme(tid);
                        return true;
                    }
                }
                if in_rect(hits.art_canvas) {
                    self.focused_pane = 0;
                    let frac = ((x - hits.art_canvas.x) as f64)
                        / (hits.art_canvas.width.saturating_sub(1).max(1) as f64);
                    self.manual_scrub = Some(frac.clamp(0.0, 1.0));
                    self.trigger_pulse();
                    return true;
                }
                if in_rect(hits.demo_btn) && self.view == AppView::Overview {
                    match hits.demo_action {
                        DemoAction::RunDemo => {
                            self.launch_guided_demo();
                            return true;
                        }
                        DemoAction::OpenIsolate => {
                            self.set_view(AppView::Isolate);
                            return true;
                        }
                        DemoAction::OpenExport => {
                            self.set_view(AppView::Export);
                            return true;
                        }
                        DemoAction::OpenHelp => {
                            self.help_open = true;
                            return true;
                        }
                        DemoAction::None => {}
                    }
                }
                for (rect, idx) in hits.menu_rows {
                    if in_rect(rect) && self.view == AppView::Overview {
                        self.focused_pane = 1;
                        self.menu_idx = idx;
                        if let Some(target) = AppView::MENU.get(idx) {
                            self.set_view(*target);
                        }
                        return true;
                    }
                }
                false
            }
            MouseEventKind::Drag(MouseButton::Left) => {
                if in_rect(hits.art_canvas) {
                    let frac = ((x - hits.art_canvas.x) as f64)
                        / (hits.art_canvas.width.saturating_sub(1).max(1) as f64);
                    self.manual_scrub = Some(frac.clamp(0.0, 1.0));
                    return true;
                }
                false
            }
            MouseEventKind::ScrollUp => {
                if in_rect(hits.art_canvas) {
                    let cur = self.manual_scrub.unwrap_or(0.5);
                    self.manual_scrub = Some((cur - 0.06).clamp(0.0, 1.0));
                    return true;
                }
                if in_rect(hits.right_panel) && self.view != AppView::Overview {
                    self.scroll_offset = self.scroll_offset.saturating_sub(2);
                    return true;
                }
                false
            }
            MouseEventKind::ScrollDown => {
                if in_rect(hits.art_canvas) {
                    let cur = self.manual_scrub.unwrap_or(0.5);
                    self.manual_scrub = Some((cur + 0.06).clamp(0.0, 1.0));
                    return true;
                }
                if in_rect(hits.right_panel) && self.view != AppView::Overview {
                    let max_s = self.last_max_scroll.get();
                    self.scroll_offset = (self.scroll_offset + 2).min(max_s);
                    return true;
                }
                false
            }
            _ => false,
        }
    }

    pub fn open_theme_picker(&mut self) {
        self.palette.open = false;
        self.help_open = false;
        self.picker.saved_config = self.appearance.clone();
        self.picker.preview_config = self.appearance.clone();
        self.picker.query.clear();
        self.picker.cursor = ThemeId::ALL
            .iter()
            .position(|t| t.as_str() == self.appearance.theme)
            .unwrap_or(0);
        self.picker.open = true;
    }

    pub fn confirm_theme_picker(&mut self) {
        let filtered = self.picker.filtered_themes();
        if let Some(id) = filtered.get(self.picker.cursor) {
            self.picker.preview_config.theme = id.as_str().to_string();
        }
        let next = self.picker.preview_config.clone();
        self.appearance = next.clone();
        self.picker.saved_config = next.clone();
        self.picker.open = false;
        self.appearance_warning = None;

        match save_appearance(&self.dirs, &next, self.appearance_hash.as_deref()) {
            SaveAppearanceOutcome::Saved { new_hash } => {
                self.appearance_hash = Some(new_hash);
                self.saved_theme_id = next.theme.clone();
                self.set_toast("✓ Saved");
            }
            SaveAppearanceOutcome::SessionOnly { reason } => {
                self.set_toast(format!("Session only ({})", sanitise_single_line(&reason)));
            }
            SaveAppearanceOutcome::Conflict { message } => {
                self.appearance_warning = Some(message);
                self.set_toast("Session only (concurrent edit detected)");
            }
        }
    }

    pub fn cancel_theme_picker(&mut self) {
        self.appearance = self.picker.saved_config.clone();
        self.picker.open = false;
    }

    pub fn launch_guided_demo(&mut self) {
        if self.active_demo.is_some() {
            self.set_toast("Demo setup already running...");
            return;
        }
        if self.active_job.is_some() {
            self.set_toast("Wait for active replay to finish (or Esc to cancel).");
            return;
        }
        self.active_demo = Some(DemoJobHandle::spawn(self.dirs.clone()));
        self.set_toast("Setting up real 1-min demo...");
    }

    pub fn trigger_isolate_run(&mut self) {
        if self.active_job.is_some() {
            self.set_toast("Replay already running (Esc to cancel).");
            return;
        }
        if self.active_demo.is_some() {
            self.set_toast("Wait for demo setup to finish first.");
            return;
        }
        if !matches!(
            self.data.replay_capability,
            ReplayCapability::Available { .. }
        ) {
            self.set_toast("Docker offline — start Docker Desktop & rebuild image first.");
            return;
        }
        if let Some(req) = self.data.pending_isolation.clone() {
            let runner = Arc::new(crate::replay::docker::DockerRunner::new());
            let id = self.start_background_job(req, runner);
            self.set_toast(format!("Started restricted Docker replay #{id}"));
        } else {
            self.set_toast("Need both a failing and passing run before isolating.");
        }
    }

    fn sync_scrub_to_selected_event(&mut self) {
        let cp_id = self
            .filtered_events()
            .get(self.selected_event_idx)
            .and_then(|e| e.checkpoint_id.clone());
        if let Some(id) = cp_id {
            if let Some(idx) = self.data.checkpoints.iter().position(|c| c.id == id) {
                self.scrub_cp_idx = idx;
                self.manual_scrub = None;
            }
        }
    }

    pub fn replay_splash(&mut self) {
        self.picker.open = false;
        self.palette.open = false;
        self.help_open = false;
        self.splash_started_at = Some(Instant::now());
    }

    pub fn handle_key(&mut self, key: KeyEvent) {
        // Ignore key-release events (Windows Crossterm emits Press + Release per keypress).
        if key.kind == KeyEventKind::Release {
            return;
        }
        let is_repeat = key.kind == KeyEventKind::Repeat;

        // 1. Splash active: ANY fresh press skips and is consumed (never triggers menu actions underneath!)
        if self.splash_started_at.is_some() {
            if !is_repeat {
                self.splash_started_at = None;
                self.splash_completed_once = true;
            }
            return;
        }

        // Preview-only standalone mode exits cleanly on any quit key without saving.
        if self.preview_only_exit {
            if matches!(key.code, KeyCode::Esc | KeyCode::Char('q') | KeyCode::Enter)
                || (key.code == KeyCode::Char('c') && key.modifiers.contains(KeyModifiers::CONTROL))
            {
                self.should_quit = true;
            }
            return;
        }

        // Global Ctrl+C handling: cancel active job if running, else exit.
        if key.code == KeyCode::Char('c') && key.modifiers.contains(KeyModifiers::CONTROL) {
            if is_repeat {
                return;
            }
            if let Some(job) = &self.active_job {
                job.request_cancel();
                self.set_toast("Cancelling active replay safely...");
            } else if let Some(demo) = &self.active_demo {
                demo.request_cancel();
                self.set_toast("Cancelling demo setup...");
            } else {
                self.should_quit = true;
            }
            return;
        }

        // 2. Theme picker modal swallows all keys while open.
        if self.picker.open {
            self.handle_picker_key(key);
            return;
        }

        // 3. Command palette modal.
        if self.palette.open {
            self.handle_palette_key(key);
            return;
        }

        // 4. Help modal.
        if self.help_open {
            if matches!(
                key.code,
                KeyCode::Esc | KeyCode::Enter | KeyCode::Char('?') | KeyCode::Char('q')
            ) {
                self.help_open = false;
            }
            return;
        }

        // 5. Diff modal inside Timeline.
        if self.show_diff_modal {
            if matches!(key.code, KeyCode::Esc | KeyCode::Enter | KeyCode::Char('q')) {
                self.show_diff_modal = false;
            }
            return;
        }

        // 6. Recall text input mode (Ctrl+P opens palette instead of raw 't').
        if self.recall_typing {
            if key.code == KeyCode::Char('p') && key.modifiers.contains(KeyModifiers::CONTROL) {
                self.recall_typing = false;
                self.palette.open = true;
                self.palette.query.clear();
                self.palette.cursor = 0;
                return;
            }
            match key.code {
                KeyCode::Esc | KeyCode::Enter => {
                    self.recall_typing = false;
                }
                KeyCode::Backspace => {
                    self.recall_query.pop();
                }
                KeyCode::Char(ch) => {
                    self.recall_query.push(ch);
                }
                _ => {}
            }
            return;
        }

        // 7. Ambient full-screen mode.
        if self.ambient_mode {
            if is_repeat {
                return;
            }
            match key.code {
                KeyCode::Esc | KeyCode::Char('a') | KeyCode::Char('q') => {
                    self.ambient_mode = false;
                }
                KeyCode::Char('t') => self.open_theme_picker(),
                KeyCode::Char('p') => self.paused = !self.paused,
                _ => {}
            }
            return;
        }

        // Global shortcuts outside text input.
        if key.code == KeyCode::Char('p') && key.modifiers.contains(KeyModifiers::CONTROL) {
            if !is_repeat {
                self.palette.open = true;
                self.palette.query.clear();
                self.palette.cursor = 0;
            }
            return;
        }

        match key.code {
            KeyCode::Char('t') => {
                if !is_repeat {
                    self.open_theme_picker();
                }
                return;
            }
            KeyCode::Char('d') if self.view == AppView::Overview => {
                if !is_repeat {
                    self.launch_guided_demo();
                }
                return;
            }
            KeyCode::Char('i') => {
                if !is_repeat {
                    self.set_view(AppView::Isolate);
                }
                return;
            }
            KeyCode::Char('e') => {
                if !is_repeat {
                    self.set_view(AppView::Export);
                }
                return;
            }
            KeyCode::Char('R') => {
                if !is_repeat {
                    self.replay_splash();
                }
                return;
            }
            KeyCode::Char('[') => {
                self.cycle_theme(-1);
                return;
            }
            KeyCode::Char(']') => {
                self.cycle_theme(1);
                return;
            }
            KeyCode::Char('s') => {
                if !is_repeat {
                    self.save_current_theme();
                }
                return;
            }
            KeyCode::Char(' ') => {
                if !is_repeat {
                    self.trigger_pulse();
                }
                return;
            }
            KeyCode::Char(d @ '1'..='9') => {
                let idx = (d as u8 - b'1') as usize;
                self.select_theme(ThemeId::ALL[idx]);
                return;
            }
            KeyCode::Char('0') => {
                self.select_theme(ThemeId::ALL[9]);
                return;
            }
            KeyCode::Char('a') => {
                if !is_repeat {
                    self.ambient_mode = !self.ambient_mode;
                }
                return;
            }
            KeyCode::Char('p') => {
                if !is_repeat {
                    self.paused = !self.paused;
                    self.set_toast(if self.paused {
                        "Animation paused"
                    } else {
                        "Animation resumed"
                    });
                }
                return;
            }
            KeyCode::Char('?') => {
                if !is_repeat {
                    self.help_open = true;
                }
                return;
            }
            KeyCode::Tab | KeyCode::BackTab => {
                if !is_repeat {
                    self.focused_pane = (self.focused_pane + 1) % 2;
                }
                return;
            }
            KeyCode::Char('/') => {
                if !is_repeat {
                    self.set_view(AppView::Recall);
                    self.recall_typing = true;
                }
                return;
            }
            KeyCode::Esc => {
                if !is_repeat {
                    if let Some(job) = &self.active_job {
                        job.request_cancel();
                        self.set_toast("Cancellation requested; cleaning up...");
                    } else if let Some(demo) = &self.active_demo {
                        demo.request_cancel();
                        self.set_toast("Cancelling demo setup...");
                    } else if self.view != AppView::Overview {
                        self.set_view(AppView::Overview);
                    }
                }
                return;
            }
            KeyCode::Char('q') => {
                if !is_repeat {
                    if let Some(job) = &self.active_job {
                        job.request_cancel();
                        self.set_toast("Cancellation requested; waiting for safe cleanup...");
                    } else if let Some(demo) = &self.active_demo {
                        demo.request_cancel();
                        self.set_toast("Cancelling demo setup...");
                    } else {
                        self.should_quit = true;
                    }
                }
                return;
            }
            _ => {}
        }

        // When left live-theme pane is focused, arrows switch themes & scrub directly!
        if self.focused_pane == 0 {
            match key.code {
                KeyCode::Left | KeyCode::Char('h') => {
                    self.cycle_theme(-1);
                    return;
                }
                KeyCode::Right | KeyCode::Char('l') => {
                    self.cycle_theme(1);
                    return;
                }
                KeyCode::Up | KeyCode::Char('k') => {
                    let cur = self.manual_scrub.unwrap_or(0.5);
                    self.manual_scrub = Some((cur - 0.08).clamp(0.0, 1.0));
                    return;
                }
                KeyCode::Down | KeyCode::Char('j') => {
                    let cur = self.manual_scrub.unwrap_or(0.5);
                    self.manual_scrub = Some((cur + 0.08).clamp(0.0, 1.0));
                    return;
                }
                KeyCode::Enter => {
                    self.save_current_theme();
                    return;
                }
                _ => {}
            }
        }

        // View-specific navigation.
        match self.view {
            AppView::Overview => match key.code {
                KeyCode::Left | KeyCode::Char('h') => {
                    self.cycle_theme(-1);
                }
                KeyCode::Right | KeyCode::Char('l') => {
                    self.cycle_theme(1);
                }
                KeyCode::Up | KeyCode::Char('k') => {
                    self.menu_idx = (self.menu_idx + AppView::MENU.len() - 1) % AppView::MENU.len();
                }
                KeyCode::Down | KeyCode::Char('j') => {
                    self.menu_idx = (self.menu_idx + 1) % AppView::MENU.len();
                }
                KeyCode::Enter if !is_repeat => {
                    self.set_view(AppView::MENU[self.menu_idx]);
                }
                _ => {}
            },
            AppView::Timeline => match key.code {
                KeyCode::Up | KeyCode::Char('k') => {
                    if self.selected_event_idx > 0 {
                        self.selected_event_idx -= 1;
                        self.sync_scrub_to_selected_event();
                    }
                }
                KeyCode::Down | KeyCode::Char('j') => {
                    let count = self.filtered_events().len();
                    if self.selected_event_idx + 1 < count {
                        self.selected_event_idx += 1;
                        self.sync_scrub_to_selected_event();
                    }
                }
                KeyCode::Left | KeyCode::Char('h') => {
                    // Read-only checkpoint scrub backward (never touches working tree).
                    if self.scrub_cp_idx > 0 {
                        self.scrub_cp_idx -= 1;
                        self.manual_scrub = None;
                    }
                }
                KeyCode::Right | KeyCode::Char('l') => {
                    if self.scrub_cp_idx + 1 < self.data.checkpoints.len() {
                        self.scrub_cp_idx += 1;
                        self.manual_scrub = None;
                    }
                }
                KeyCode::PageUp => {
                    self.scroll_offset = self.scroll_offset.saturating_sub(8);
                }
                KeyCode::PageDown => {
                    self.scroll_offset = (self.scroll_offset + 8).min(self.last_max_scroll.get());
                }
                KeyCode::Char('f') => {
                    if !is_repeat {
                        self.filter_failures = !self.filter_failures;
                        self.selected_event_idx = 0;
                        self.scroll_offset = 0;
                    }
                }
                KeyCode::Enter if !is_repeat => {
                    self.show_diff_modal = true;
                }
                _ => {}
            },
            AppView::Investigate => match key.code {
                KeyCode::Enter if !is_repeat => self.set_view(AppView::Isolate),
                KeyCode::Up | KeyCode::Char('k') => {
                    self.scroll_offset = self.scroll_offset.saturating_sub(1);
                }
                KeyCode::Down | KeyCode::Char('j') => {
                    self.scroll_offset = (self.scroll_offset + 1).min(self.last_max_scroll.get());
                }
                KeyCode::PageUp => {
                    self.scroll_offset = self.scroll_offset.saturating_sub(8);
                }
                KeyCode::PageDown => {
                    self.scroll_offset = (self.scroll_offset + 8).min(self.last_max_scroll.get());
                }
                _ => {}
            },
            AppView::Isolate => match key.code {
                KeyCode::Enter if !is_repeat => {
                    if self.data.isolation.is_some() {
                        self.set_view(AppView::Verify);
                    } else {
                        self.trigger_isolate_run();
                    }
                }
                KeyCode::Char('r') if !is_repeat => {
                    self.trigger_isolate_run();
                }
                KeyCode::Up | KeyCode::Char('k') => {
                    self.scroll_offset = self.scroll_offset.saturating_sub(1);
                }
                KeyCode::Down | KeyCode::Char('j') => {
                    self.scroll_offset = (self.scroll_offset + 1).min(self.last_max_scroll.get());
                }
                _ => {}
            },
            AppView::Verify => match key.code {
                KeyCode::Enter if !is_repeat => self.set_view(AppView::Export),
                KeyCode::Up | KeyCode::Char('k') => {
                    self.scroll_offset = self.scroll_offset.saturating_sub(1);
                }
                KeyCode::Down | KeyCode::Char('j') => {
                    self.scroll_offset = (self.scroll_offset + 1).min(self.last_max_scroll.get());
                }
                _ => {}
            },
            _ => match key.code {
                KeyCode::Up | KeyCode::Char('k') => {
                    self.scroll_offset = self.scroll_offset.saturating_sub(1);
                }
                KeyCode::Down | KeyCode::Char('j') => {
                    self.scroll_offset = (self.scroll_offset + 1).min(self.last_max_scroll.get());
                }
                KeyCode::PageUp => {
                    self.scroll_offset = self.scroll_offset.saturating_sub(8);
                }
                KeyCode::PageDown => {
                    self.scroll_offset = (self.scroll_offset + 8).min(self.last_max_scroll.get());
                }
                KeyCode::Home => {
                    self.scroll_offset = 0;
                }
                KeyCode::End => {
                    self.scroll_offset = self.last_max_scroll.get();
                }
                _ => {}
            },
        }
    }

    fn handle_picker_key(&mut self, key: KeyEvent) {
        let filtered = self.picker.filtered_themes();
        match key.code {
            KeyCode::Esc => self.cancel_theme_picker(),
            KeyCode::Enter => self.confirm_theme_picker(),
            KeyCode::Up | KeyCode::Char('k')
                if self.picker.query.is_empty() || key.code == KeyCode::Up =>
            {
                if !filtered.is_empty() {
                    self.picker.cursor = (self.picker.cursor + filtered.len() - 1) % filtered.len();
                    let next = filtered[self.picker.cursor];
                    self.picker.preview_config.theme = next.as_str().to_string();
                }
            }
            KeyCode::Down | KeyCode::Char('j')
                if self.picker.query.is_empty() || key.code == KeyCode::Down =>
            {
                if !filtered.is_empty() {
                    self.picker.cursor = (self.picker.cursor + 1) % filtered.len();
                    let next = filtered[self.picker.cursor];
                    self.picker.preview_config.theme = next.as_str().to_string();
                }
            }
            KeyCode::Char('m') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                self.picker.preview_config.motion = self.picker.preview_config.motion.cycle();
            }
            KeyCode::Char('g') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                self.picker.preview_config.glyphs = match self.picker.preview_config.glyphs {
                    GlyphMode::Ascii => GlyphMode::Braille,
                    _ => GlyphMode::Ascii,
                };
            }
            KeyCode::Char('h') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                self.picker.preview_config.high_contrast =
                    !self.picker.preview_config.high_contrast;
            }
            KeyCode::Char('v') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                self.picker.preview_config.art = !self.picker.preview_config.art;
            }
            KeyCode::Char('r') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                self.picker.open = false;
                self.appearance = self.picker.preview_config.clone();
                self.splash_started_at = Some(Instant::now());
            }
            KeyCode::Backspace => {
                self.picker.query.pop();
                self.picker.cursor = 0;
                let nf = self.picker.filtered_themes();
                if let Some(id) = nf.first() {
                    self.picker.preview_config.theme = id.as_str().to_string();
                }
            }
            KeyCode::Char('1') if key.modifiers.contains(KeyModifiers::ALT) => {
                self.picker.preview_config.splash = SplashMode::Always;
            }
            KeyCode::Char('o') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                self.picker.show_toml = !self.picker.show_toml;
            }
            KeyCode::Char(ch) if !key.modifiers.contains(KeyModifiers::CONTROL) => {
                self.picker.query.push(ch);
                self.picker.cursor = 0;
                let nf = self.picker.filtered_themes();
                if let Some(id) = nf.first() {
                    self.picker.preview_config.theme = id.as_str().to_string();
                }
            }
            _ => {}
        }
    }

    fn handle_palette_key(&mut self, key: KeyEvent) {
        let filtered: Vec<&(&str, &str)> = PALETTE_COMMANDS
            .iter()
            .filter(|(id, label)| {
                let q = self.palette.query.trim().to_ascii_lowercase();
                q.is_empty() || id.contains(&q) || label.to_ascii_lowercase().contains(&q)
            })
            .collect();

        match key.code {
            KeyCode::Esc => {
                self.palette.open = false;
            }
            KeyCode::Up => {
                if !filtered.is_empty() {
                    self.palette.cursor =
                        (self.palette.cursor + filtered.len() - 1) % filtered.len();
                }
            }
            KeyCode::Down => {
                if !filtered.is_empty() {
                    self.palette.cursor = (self.palette.cursor + 1) % filtered.len();
                }
            }
            KeyCode::Enter => {
                if let Some((cmd, _)) = filtered.get(self.palette.cursor) {
                    let cmd = *cmd;
                    self.palette.open = false;
                    match cmd {
                        "overview" => self.set_view(AppView::Overview),
                        "start" => self.set_view(AppView::Start),
                        "timeline" => self.set_view(AppView::Timeline),
                        "investigate" => self.set_view(AppView::Investigate),
                        "isolate" => self.set_view(AppView::Isolate),
                        "verify" => self.set_view(AppView::Verify),
                        "recall" => self.set_view(AppView::Recall),
                        "review" => self.set_view(AppView::Review),
                        "recovery" => self.set_view(AppView::Recovery),
                        "export" => self.set_view(AppView::Export),
                        "theme" => self.open_theme_picker(),
                        "ambient" => self.ambient_mode = !self.ambient_mode,
                        "pause" => self.paused = !self.paused,
                        "splash" => self.splash_started_at = Some(Instant::now()),
                        _ => {}
                    }
                } else {
                    self.palette.open = false;
                }
            }
            KeyCode::Backspace => {
                self.palette.query.pop();
                self.palette.cursor = 0;
            }
            KeyCode::Char(ch) => {
                self.palette.query.push(ch);
                self.palette.cursor = 0;
            }
            _ => {}
        }
    }

    pub fn filtered_recall(&self) -> Vec<&RecallRecord> {
        let q = self.recall_query.trim().to_ascii_lowercase();
        if q.is_empty() {
            return self.data.recall_items.iter().collect();
        }
        self.data
            .recall_items
            .iter()
            .filter(|r| {
                let hay = format!(
                    "{} {} {} {} {}",
                    r.error_marker,
                    r.check_name,
                    r.project_alias,
                    r.context_summary,
                    r.candidate_files.join(" ")
                )
                .to_ascii_lowercase();
                q.split_whitespace().all(|tok| hay.contains(tok))
            })
            .collect()
    }

    pub fn filtered_diffs_map(&self) -> BTreeMap<&str, &FileDiffEntry> {
        let mut map = BTreeMap::new();
        for d in &self.data.diffs {
            map.insert(d.path.as_str(), d);
        }
        map
    }
}
