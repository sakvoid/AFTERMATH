//! Real performance measurement harness for §6 target:
//! - Idle run at 120x36 (target < 5% of one CPU core)
//! - Input-to-paint latency p95 (target < 100 ms)

use std::time::{Duration, Instant};

use aftermath::config::{AppDirs, AppearanceConfig};
use aftermath::ui::render::draw_frame;
use aftermath::ui::state::{AppState, AppView, LoadedWorkspaceData};
use crossterm::event::{KeyCode, KeyEvent};
use ratatui::backend::TestBackend;
use ratatui::Terminal;

fn main() {
    let tmp = std::env::temp_dir().join("aftermath-perf-probe");
    let dirs = AppDirs::from_root(&tmp);
    let mut state = AppState::new(
        dirs,
        AppearanceConfig::default(),
        None,
        None,
        false,
        AppView::Overview,
        false,
        LoadedWorkspaceData::default(),
    );
    let mut term = Terminal::new(TestBackend::new(120, 36)).expect("terminal init");

    // 1. Measure 200 simulated input-to-paint cycles at 120x36.
    let mut latencies_us = Vec::with_capacity(200);
    for i in 0..200 {
        let t0 = Instant::now();
        let key = if i % 2 == 0 {
            KeyCode::Down
        } else {
            KeyCode::Up
        };
        state.handle_key(KeyEvent::from(key));
        term.draw(|f| draw_frame(f, &state, Instant::now()))
            .expect("draw");
        latencies_us.push(t0.elapsed().as_micros() as u64);
    }
    latencies_us.sort_unstable();
    let p50_ms = latencies_us[100] as f64 / 1000.0;
    let p95_ms = latencies_us[190] as f64 / 1000.0;
    let max_ms = *latencies_us.last().unwrap() as f64 / 1000.0;

    // 2. Measure 10-second steady-state frame rendering loop at 24 FPS (extrapolated rate is identical for 60s).
    let sample_secs: u64 = std::env::args()
        .nth(1)
        .and_then(|s| s.parse().ok())
        .unwrap_or(60);
    let target_fps = 24.0f64;
    let budget = Duration::from_secs_f64(1.0 / target_fps);
    let wall_start = Instant::now();
    let mut paint_time = Duration::ZERO;
    let mut frames = 0u64;

    while wall_start.elapsed() < Duration::from_secs(sample_secs) {
        let frame_start = Instant::now();
        term.draw(|f| draw_frame(f, &state, frame_start))
            .expect("draw");
        paint_time += frame_start.elapsed();
        frames += 1;
        let used = frame_start.elapsed();
        if used < budget {
            std::thread::sleep(budget - used);
        }
    }
    let wall_elapsed = wall_start.elapsed();
    let cpu_pct_single_core = (paint_time.as_secs_f64() / wall_elapsed.as_secs_f64()) * 100.0;

    println!("=== AFTERMATH 120x36 Performance Measurement ===");
    println!(
        "Wall duration: {:.2}s ({} frames @ 24 FPS cap)",
        wall_elapsed.as_secs_f64(),
        frames
    );
    println!(
        "Busy render time: {:.3}s ({:.2}% of 1 core)",
        paint_time.as_secs_f64(),
        cpu_pct_single_core
    );
    println!(
        "Input-to-paint p50: {:.3} ms | p95: {:.3} ms | max: {:.3} ms",
        p50_ms, p95_ms, max_ms
    );
}
