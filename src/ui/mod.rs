pub mod render;
pub mod state;
pub mod worker;

use std::io::{self, Stdout};
use std::panic;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use crossterm::event::{
    self, DisableFocusChange, DisableMouseCapture, EnableFocusChange, EnableMouseCapture, Event,
    KeyEventKind,
};
use crossterm::execute;
use crossterm::terminal::{
    disable_raw_mode, enable_raw_mode, EnterAlternateScreen, LeaveAlternateScreen,
};
use ratatui::backend::CrosstermBackend;
use ratatui::Terminal;

use crate::config::mark_splash_completed;
use crate::error::AppResult;
use crate::ui::render::draw_frame;
use crate::ui::state::AppState;

static TERMINAL_ACTIVE: AtomicBool = AtomicBool::new(false);

fn restore_terminal_raw() {
    if TERMINAL_ACTIVE.swap(false, Ordering::SeqCst) {
        let _ = disable_raw_mode();
        let mut stdout = io::stdout();
        let _ = execute!(
            stdout,
            DisableMouseCapture,
            DisableFocusChange,
            LeaveAlternateScreen
        );
        let _ = crossterm::execute!(stdout, crossterm::cursor::Show);
    }
}

/// RAII terminal guard guaranteeing restoration on normal exit, worker errors, and panics.
pub struct TerminalGuard {
    pub terminal: Terminal<CrosstermBackend<Stdout>>,
}

impl TerminalGuard {
    pub fn enter() -> AppResult<Self> {
        let prev_hook = panic::take_hook();
        panic::set_hook(Box::new(move |info| {
            restore_terminal_raw();
            prev_hook(info);
        }));

        enable_raw_mode()?;
        let mut stdout = io::stdout();
        if let Err(e) = execute!(
            stdout,
            EnterAlternateScreen,
            EnableFocusChange,
            EnableMouseCapture
        ) {
            let _ = disable_raw_mode();
            return Err(e.into());
        }
        TERMINAL_ACTIVE.store(true, Ordering::SeqCst);

        let backend = CrosstermBackend::new(stdout);
        let mut terminal = match Terminal::new(backend) {
            Ok(t) => t,
            Err(e) => {
                restore_terminal_raw();
                return Err(e.into());
            }
        };
        terminal.hide_cursor()?;
        terminal.clear()?;
        Ok(Self { terminal })
    }
}

impl Drop for TerminalGuard {
    fn drop(&mut self) {
        let _ = self.terminal.show_cursor();
        restore_terminal_raw();
    }
}

/// Run the interactive native Ratatui event loop with monotonic frame pacing (<=24 FPS),
/// immediate redraw on input, late-frame skipping, and clean shutdown on exit or error.
pub fn run_tui(state: &mut AppState) -> AppResult<()> {
    let mut guard = TerminalGuard::enter()?;
    let result = run_loop(&mut guard.terminal, state);
    if state.splash_completed_once && !state.preview_only_exit {
        let _ = mark_splash_completed(&state.dirs);
    }
    if let Some(job) = &state.active_job {
        job.request_cancel();
    }
    if let Some(demo) = &state.active_demo {
        demo.request_cancel();
    }
    drop(guard);
    result
}

fn run_loop(
    terminal: &mut Terminal<CrosstermBackend<Stdout>>,
    state: &mut AppState,
) -> AppResult<()> {
    let mut last_draw = Instant::now() - Duration::from_secs(1);
    let mut dirty = true;
    let _alive = Arc::new(AtomicBool::new(true));

    while !state.should_quit {
        let now = Instant::now();
        state.tick(now);

        let fps = state.active_appearance().fps.clamp(4, 24) as f64;
        let frame_budget = Duration::from_secs_f64(1.0 / fps);
        let animating = state.window_focused
            && !state.paused
            && (state.splash_started_at.is_some()
                || state.active_job.is_some()
                || state.active_demo.is_some()
                || state.active_appearance().motion == crate::config::MotionMode::Full);

        let should_draw =
            dirty || (animating && now.saturating_duration_since(last_draw) >= frame_budget);
        if should_draw {
            terminal.draw(|f| draw_frame(f, state, now))?;
            last_draw = Instant::now();
            dirty = false;
        }

        let wait = if animating {
            let elapsed = last_draw.elapsed();
            frame_budget
                .saturating_sub(elapsed)
                .min(Duration::from_millis(40))
        } else {
            Duration::from_millis(80)
        };

        if event::poll(wait)? {
            match event::read()? {
                Event::Key(key) => {
                    // Windows Crossterm emits Press, Repeat, and Release; ignore Release to stop double-firing.
                    if key.kind != KeyEventKind::Release {
                        state.handle_key(key);
                        dirty = true;
                    }
                }
                Event::Mouse(mouse) => {
                    if state.handle_mouse(mouse) {
                        dirty = true;
                    }
                }
                Event::Resize(_, _) => {
                    dirty = true;
                }
                Event::FocusGained => {
                    state.window_focused = true;
                    dirty = true;
                }
                Event::FocusLost => {
                    state.window_focused = false;
                }
                _ => {}
            }
        }
    }

    Ok(())
}
