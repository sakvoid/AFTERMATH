use std::time::Instant;

use ratatui::buffer::Buffer;
use ratatui::layout::{Constraint, Direction, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, BorderType, Borders, Clear, Padding, Paragraph, Wrap};
use ratatui::Frame;

use crate::config::render_appearance_toml;
use crate::policy::sanitise_single_line;
use crate::replay::ReplayCapability;
use crate::scenes::braille::Rgb;
use crate::scenes::{render_scene, theme_definition, ScenePalette, ThemeId};
use crate::term_fmt::{compact_clock, friendly_basis, human_phase, short_id, strip_session_prefix};
use crate::ui::state::{AppState, AppView, DemoAction, PALETTE_COMMANDS};

fn to_color(rgb: Rgb, no_color: bool) -> Color {
    if no_color {
        Color::Reset
    } else {
        Color::Rgb(rgb.r, rgb.g, rgb.b)
    }
}

fn fg_style(rgb: Rgb, no_color: bool) -> Style {
    if no_color {
        Style::default()
    } else {
        Style::default().fg(Color::Rgb(rgb.r, rgb.g, rgb.b))
    }
}

fn base_style(fg: Rgb, bg: Rgb, no_color: bool) -> Style {
    if no_color {
        Style::default()
    } else {
        Style::default()
            .fg(Color::Rgb(fg.r, fg.g, fg.b))
            .bg(Color::Rgb(bg.r, bg.g, bg.b))
    }
}

fn safe(s: &str) -> String {
    sanitise_single_line(s)
}

fn disp_w(s: &str) -> usize {
    unicode_width::UnicodeWidthStr::width(s)
}

fn put_str(buf: &mut Buffer, max_x: u16, x: u16, y: u16, text: &str, style: Style) {
    if y < buf.area.y || y >= buf.area.bottom() || x < buf.area.x || x >= max_x {
        return;
    }
    let avail = max_x.min(buf.area.right()).saturating_sub(x) as usize;
    if avail == 0 {
        return;
    }
    buf.set_stringn(x, y, text, avail, style);
}

fn wrapped_rows(text: &str, width: usize) -> usize {
    if width == 0 {
        return 1;
    }
    let w = disp_w(text);
    if w == 0 {
        1
    } else {
        w.div_ceil(width)
    }
}

fn line_display_width(line: &Line<'_>) -> usize {
    line.spans.iter().map(|s| disp_w(s.content.as_ref())).sum()
}

fn progress_bar(used: usize, limit: usize, width: usize) -> String {
    if limit == 0 || width == 0 {
        return "░".repeat(width);
    }
    let filled = ((used as f64 / limit as f64).clamp(0.0, 1.0) * width as f64).round() as usize;
    format!(
        "{}{}",
        "█".repeat(filled),
        "░".repeat(width.saturating_sub(filled))
    )
}

fn scrub_gauge(idx: usize, total: usize, width: usize) -> String {
    if width < 3 {
        return "●".to_string();
    }
    if total <= 1 {
        let mid = width / 2;
        return format!("{}●{}", "─".repeat(mid), "─".repeat(width - mid - 1));
    }
    let pos =
        ((idx.min(total - 1) as f64 / (total - 1) as f64) * (width - 1) as f64).round() as usize;
    format!("{}●{}", "━".repeat(pos), "─".repeat(width - pos - 1))
}

fn view_description(v: AppView) -> &'static str {
    match v {
        AppView::Start => "Save a safe before/after copy of your code",
        AppView::Investigate => "See what changed & which file likely broke it",
        AppView::Timeline => "Step back & forth — never edits your files",
        AppView::Recall => "Look up past bugs & fixes (never runs commands)",
        AppView::Review => "Summary of changed files & test results",
        AppView::Recovery => "Preview how to undo safely (never overwrites)",
        AppView::Isolate => "Test smaller edits in Docker to find the culprit",
        AppView::Verify => "See the proof & repeated control checks",
        AppView::Export => "Clean report ready for Slack, PRs or tickets",
        AppView::Overview => "Workspace home",
    }
}

fn view_step_tag(v: AppView) -> &'static str {
    match v {
        AppView::Start => "Step 1",
        AppView::Investigate => "Step 2",
        AppView::Timeline => "History",
        AppView::Recall => "Search",
        AppView::Review => "Summary",
        AppView::Recovery => "Undo",
        _ => "",
    }
}

fn friendly_evidence(ev: &str) -> &'static str {
    match ev {
        "verified_for_check" => "Proved for this check (removing it broke it again)",
        "reproduced" => "Bug re-confirmed in a clean container",
        "candidate" => "Possible cause — not yet proved by replay",
        "observed" => "Recorded only — no cause claimed yet",
        _ => "Not enough proof yet (inconclusive)",
    }
}

fn pill_span(label: &str, fg: Rgb, bg_accent: Rgb, nc: bool) -> Span<'static> {
    if nc {
        Span::styled(
            format!("[{label}]"),
            Style::default().add_modifier(Modifier::BOLD),
        )
    } else {
        Span::styled(
            format!(" {label} "),
            Style::default()
                .fg(to_color(fg, false))
                .bg(to_color(bg_accent, false))
                .add_modifier(Modifier::BOLD),
        )
    }
}

fn kv_line(label: &str, value: String, p: &ScenePalette, nc: bool) -> Line<'static> {
    Line::from(vec![
        Span::styled(format!("  {label:<14}"), fg_style(p.muted, nc)),
        Span::styled(value, fg_style(p.text, nc)),
    ])
}

fn section_header(title: &str, width: usize, p: &ScenePalette, nc: bool) -> Vec<Line<'static>> {
    vec![
        Line::from(Span::styled(
            title.to_string(),
            fg_style(p.primary, nc).add_modifier(Modifier::BOLD),
        )),
        Line::from(Span::styled(
            "─".repeat(width.saturating_sub(1).max(4)),
            fg_style(p.border, nc),
        )),
    ]
}

fn card_row(accent: Rgb, spans: Vec<Span<'static>>, p: &ScenePalette, nc: bool) -> Line<'static> {
    let bg = if nc {
        Color::Reset
    } else {
        to_color(p.surface_elevated, false)
    };
    let mut out = Vec::with_capacity(spans.len() + 1);
    out.push(Span::styled(
        "▌ ",
        fg_style(accent, nc).bg(bg).add_modifier(Modifier::BOLD),
    ));
    for mut s in spans {
        if !nc && s.style.bg.is_none() {
            s.style = s.style.bg(bg);
        }
        out.push(s);
    }
    Line::from(out)
}

fn outcome_badge(outcome: &str, p: &ScenePalette, nc: bool) -> (&'static str, Rgb) {
    let _ = nc;
    match outcome {
        "passed" => ("PASS", p.verified),
        "matched_failure" => ("BUG HIT", p.failure),
        "different_failure" => ("OTHER ERR", p.primary),
        "timeout" => ("TIMEOUT", p.failure),
        "harness_error" => ("ERROR", p.failure),
        "skipped_budget" => ("SKIPPED", p.muted),
        _ => ("UNKNOWN", p.muted),
    }
}

/// 3-line crisp geometric block wordmark decoded during the 2.4s launch splash.
const SPLASH_BANNER: [&str; 3] = [
    "▄▀█ █▀▀ ▀█▀ █▀▀ █▀█ █▀▄▀█ ▄▀█ ▀█▀ █ █",
    "█▀█ █▀   █  ██▄ █▀▄ █ ▀ █ █▀█  █  █▀█",
    "▀ ▀ ▀    ▀  ▀▀▀ ▀ ▀ ▀   ▀ ▀ ▀  ▀  ▀ ▀",
];
const BRAILLE_SCRAMBLE: [char; 8] = ['⠋', '⠙', '⠹', '⠸', '⠼', '⠴', '⠦', '⠧'];

/// Pure deterministic frame rendering matching AFTERMATH.md §6 layer order:
/// background -> art -> content -> status -> modal.
pub fn draw_frame(frame: &mut Frame<'_>, state: &AppState, now: Instant) {
    let area = frame.area();
    let theme_id = state.active_theme_id();
    let def = theme_definition(theme_id);
    let p = &def.palette;
    let nc = state.no_color;

    frame.render_widget(Block::default().style(base_style(p.text, p.bg, nc)), area);

    // Tiny terminal (<56x20)
    if area.width < 56 || area.height < 20 {
        let lines = vec![
            Line::from(Span::styled(
                "◉ AFTERMATH",
                fg_style(p.highlight, nc).add_modifier(Modifier::BOLD),
            )),
            Line::from(Span::styled(
                format!("Terminal {}x{} is below 56x20.", area.width, area.height),
                fg_style(p.muted, nc),
            )),
            Line::from("Resize to >= 78x24 (or 110x36 wide)."),
            Line::from(format!(
                "View: {} | [q] quit | [t] theme",
                state.view.label()
            )),
        ];
        frame.render_widget(
            Paragraph::new(lines)
                .block(Block::default().padding(Padding::uniform(1)))
                .wrap(Wrap { trim: true }),
            area,
        );
        return;
    }

    // 2.4s skippable per-theme splash choreography
    if let Some(progress) = state.splash_progress(now) {
        draw_splash(frame, area, state, theme_id, progress);
        return;
    }

    // Full-screen ambient art mode
    if state.ambient_mode {
        draw_ambient(frame, area, state, theme_id, now);
        if state.picker.open {
            draw_theme_picker(frame, area, state);
        }
        return;
    }

    // Reset hitboxes before painting this frame.
    {
        let mut h = state.hits.borrow_mut();
        h.art_canvas = Rect::default();
        h.right_panel = Rect::default();
        h.prev_theme = Rect::default();
        h.next_theme = Rect::default();
        h.swatches.clear();
        h.menu_rows.clear();
        h.demo_btn = Rect::default();
        h.demo_action = DemoAction::None;
    }

    // Keep last column safe from terminal auto-wrap.
    let safe_area = Rect {
        x: area.x,
        y: area.y,
        width: area.width.saturating_sub(1).max(1),
        height: area.height,
    };

    let rows = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(1),
            Constraint::Min(1),
            Constraint::Length(1),
        ])
        .split(safe_area);

    draw_header(frame, rows[0], state);

    // Keep the live interactive theme scene visible on the LEFT across all normal sizes (>= 60x18)
    // with the working options right beside it on the RIGHT.
    let can_split = safe_area.width >= 60 && safe_area.height >= 18;
    let show_art = state.active_appearance().art && can_split;
    let suppress_art = state.show_diff_modal;

    if show_art && !suppress_art {
        let art_pct = if state.view == AppView::Timeline {
            if safe_area.width >= 105 {
                40
            } else {
                34
            }
        } else if safe_area.width >= 96 {
            48
        } else {
            44
        };
        let cols = Layout::default()
            .direction(Direction::Horizontal)
            .constraints([
                Constraint::Percentage(art_pct),
                Constraint::Percentage(100 - art_pct),
            ])
            .split(rows[1]);
        draw_scene_panel(frame, cols[0], state, theme_id, now);
        draw_content_panel(frame, cols[1], state);
    } else {
        draw_content_panel(frame, rows[1], state);
    }

    draw_footer(frame, rows[2], state);

    // Modals (highest layer)
    if state.show_diff_modal {
        draw_diff_modal(frame, safe_area, state);
    }
    if state.palette.open {
        draw_command_palette(frame, safe_area, state);
    }
    if state.help_open {
        draw_help_modal(frame, safe_area, state);
    }
    if state.picker.open {
        draw_theme_picker(frame, safe_area, state);
    }
}

fn draw_splash(
    frame: &mut Frame<'_>,
    area: Rect,
    state: &AppState,
    theme_id: ThemeId,
    progress: f64,
) {
    let def = theme_definition(theme_id);
    let p = &def.palette;
    let nc = state.no_color;
    let idx_1 = ThemeId::ALL
        .iter()
        .position(|t| *t == theme_id)
        .unwrap_or(0)
        + 1;

    let mut signals = state.scene_signals(Instant::now());
    signals.splash_progress = Some(progress);

    // Phase 1: full-bleed live theme geometry plays its own 2.4s opening gesture.
    let art_area = Rect {
        x: area.x,
        y: area.y,
        width: area.width.saturating_sub(1).max(1),
        height: area.height.saturating_sub(1).max(1),
    };
    let grid = render_scene(
        theme_id,
        art_area.width as usize,
        art_area.height as usize,
        progress * 2.4,
        state.active_appearance().seed,
        &signals,
    );
    blit_scene_grid(frame.buffer_mut(), art_area, &grid, p.bg, nc);

    let buf = frame.buffer_mut();

    // Precision kinetic corner viewfinder brackets expanding cleanly to viewport edges.
    let inset_x = ((1.0 - (progress * 3.0).min(1.0)) * 8.0).round() as u16;
    let inset_y = ((1.0 - (progress * 3.0).min(1.0)) * 3.0).round() as u16;
    let bx0 = art_area.x + inset_x.min(art_area.width / 4);
    let bx1 = art_area.x
        + art_area
            .width
            .saturating_sub(1 + inset_x.min(art_area.width / 4));
    let by0 = art_area.y + inset_y.min(art_area.height / 4);
    let by1 = art_area.y
        + art_area
            .height
            .saturating_sub(2 + inset_y.min(art_area.height / 4));
    if bx1 > bx0 + 10 && by1 > by0 + 4 {
        let br_style = fg_style(p.primary, nc);
        let right = art_area.right();
        put_str(buf, right, bx0, by0, "╭───", br_style);
        put_str(buf, right, bx1.saturating_sub(3), by0, "───╮", br_style);
        put_str(buf, right, bx0, by1, "╰───", br_style);
        put_str(buf, right, bx1.saturating_sub(3), by1, "───╯", br_style);
    }

    // Top telemetry strip (subtle local-first badge + active scene tag).
    if progress > 0.14 && art_area.width >= 48 {
        let right = art_area.right();
        let left_tag = " INIT  local · no cloud · read-only working tree ";
        let right_tag = format!(" [ {} · {}/10 ] ", def.name.to_uppercase(), idx_1);
        let rw = disp_w(&right_tag) as u16;
        let rx = bx1.saturating_sub(rw + 2);
        put_str(
            buf,
            rx.max(bx0 + 2),
            bx0 + 2,
            by0,
            left_tag,
            base_style(p.muted, p.bg, nc),
        );
        if rx > bx0 + 12 {
            put_str(
                buf,
                right,
                rx,
                by0,
                &right_tag,
                base_style(p.highlight, p.bg, nc).add_modifier(Modifier::BOLD),
            );
        }
    }

    // Subtle horizontal scanline sweep during reveal phase (0.20..0.72).
    if (0.20..0.72).contains(&progress) && !nc {
        let scan_t = (progress - 0.20) / 0.52;
        let scan_y = art_area.y + (scan_t * art_area.height as f64) as u16;
        if scan_y < art_area.y + art_area.height.saturating_sub(1) {
            for x in art_area.x..art_area.x + art_area.width {
                if let Some(cell) = buf.cell_mut((x, scan_y)) {
                    cell.set_fg(to_color(p.highlight, false));
                }
            }
        }
    }

    // Phase 3 (0.38..1.00): Scrambling Braille-to-block wordmark plaque docked smoothly over lower center.
    if progress > 0.36 {
        let decode_t = ((progress - 0.36) / 0.42).clamp(0.0, 1.0);
        let use_banner = art_area.width >= 52 && art_area.height >= 14;
        let card_w: u16 = if use_banner { 50 } else { 30 };
        let card_h: u16 = if use_banner { 8 } else { 5 };
        let cx = art_area.x + art_area.width.saturating_sub(card_w) / 2;
        let cy = art_area.y + art_area.height.saturating_sub(card_h + 3);
        let card = Rect {
            x: cx,
            y: cy,
            width: card_w.min(art_area.width),
            height: card_h.min(art_area.height),
        };
        frame.render_widget(Clear, card);
        frame.render_widget(
            Block::default()
                .borders(Borders::ALL)
                .border_type(BorderType::Rounded)
                .border_style(fg_style(
                    if decode_t >= 0.99 {
                        p.verified
                    } else {
                        p.primary
                    },
                    nc,
                ))
                .style(base_style(p.text, p.bg, nc)),
            card,
        );

        let b = frame.buffer_mut();
        let card_inner_x = card.x + 1;
        let card_inner_right = card.right().saturating_sub(1);
        let card_inner_w = card_inner_right.saturating_sub(card_inner_x);
        if use_banner {
            let max_chars = SPLASH_BANNER[0].chars().count();
            for (row_idx, line_text) in SPLASH_BANNER.iter().enumerate() {
                let mut rendered = String::with_capacity(line_text.len());
                for (ci, ch) in line_text.chars().enumerate() {
                    let threshold = ci as f64 / max_chars.max(1) as f64;
                    if ch == ' ' {
                        rendered.push(' ');
                    } else if decode_t >= threshold {
                        rendered.push(ch);
                    } else {
                        let spin = ((progress * 42.0) as usize + ci + row_idx * 3)
                            % BRAILLE_SCRAMBLE.len();
                        rendered.push(BRAILLE_SCRAMBLE[spin]);
                    }
                }
                let col = if row_idx == 0 {
                    p.highlight
                } else if row_idx == 1 {
                    p.primary
                } else {
                    p.secondary
                };
                let lw = disp_w(&rendered) as u16;
                let lx = card_inner_x + card_inner_w.saturating_sub(lw) / 2;
                put_str(
                    b,
                    card_inner_right,
                    lx,
                    card.y + 1 + row_idx as u16,
                    &rendered,
                    fg_style(col, nc).add_modifier(Modifier::BOLD),
                );
            }
            if progress > 0.62 {
                let promise = "Find the exact file that fixed your bug.";
                let pw = disp_w(promise) as u16;
                let px = card_inner_x + card_inner_w.saturating_sub(pw) / 2;
                put_str(
                    b,
                    card_inner_right,
                    px,
                    card.y + 5,
                    promise,
                    fg_style(p.text, nc),
                );
            }
            if progress > 0.78 {
                let steps = "1 Record bug  →  2 Record fix  →  3 Prove";
                let sw = disp_w(steps) as u16;
                let sx = card_inner_x + card_inner_w.saturating_sub(sw) / 2;
                put_str(
                    b,
                    card_inner_right,
                    sx,
                    card.y + 6,
                    steps,
                    fg_style(p.verified, nc),
                );
            }
        } else {
            let title = "◉ AFTERMATH";
            let tw = disp_w(title) as u16;
            let tx = card_inner_x + card_inner_w.saturating_sub(tw) / 2;
            put_str(
                b,
                card_inner_right,
                tx,
                card.y + 1,
                title,
                fg_style(p.highlight, nc).add_modifier(Modifier::BOLD),
            );
            let sub = "Find the file that fixed it";
            let sw = disp_w(sub) as u16;
            let sx = card_inner_x + card_inner_w.saturating_sub(sw) / 2;
            put_str(
                b,
                card_inner_right,
                sx,
                card.y + 3,
                sub,
                fg_style(p.muted, nc),
            );
        }
    }

    // Bottom progress rail + skip prompt
    let bar_w = 28usize.min(area.width.saturating_sub(28).max(8) as usize);
    let filled = (progress.clamp(0.0, 1.0) * bar_w as f64).round() as usize;
    let bar = format!(
        "{}{}{}",
        "━".repeat(filled),
        if filled < bar_w { "╸" } else { "" },
        "─".repeat(bar_w.saturating_sub(filled + usize::from(filled < bar_w)))
    );
    let y_bar = area.y + area.height.saturating_sub(1);
    let bf = frame.buffer_mut();
    let max_x = area.right().saturating_sub(1);
    put_str(bf, max_x, area.x + 2, y_bar, &bar, fg_style(p.primary, nc));
    let skip = if area.width >= 76 {
        "[Any key] Skip  ·  [Shift+R] Replay anytime"
    } else {
        "[Any key] Skip"
    };
    let x_skip = max_x.saturating_sub(disp_w(skip) as u16 + 1);
    if x_skip > area.x + 3 + bar_w as u16 {
        put_str(bf, max_x, x_skip, y_bar, skip, fg_style(p.muted, nc));
    }
}

fn draw_ambient(
    frame: &mut Frame<'_>,
    area: Rect,
    state: &AppState,
    theme_id: ThemeId,
    now: Instant,
) {
    let def = theme_definition(theme_id);
    let p = &def.palette;
    let nc = state.no_color;
    let time =
        if state.paused || state.active_appearance().motion != crate::config::MotionMode::Full {
            0.0
        } else {
            now.saturating_duration_since(state.start_time)
                .as_secs_f64()
        };
    let signals = state.scene_signals(now);
    let art_area = Rect {
        x: area.x,
        y: area.y,
        width: area.width.saturating_sub(1).max(1),
        height: area.height.saturating_sub(1).max(1),
    };
    let grid = render_scene(
        theme_id,
        art_area.width as usize,
        art_area.height as usize,
        time,
        state.active_appearance().seed,
        &signals,
    );
    blit_scene_grid(frame.buffer_mut(), art_area, &grid, p.bg, nc);

    let job_note = state
        .active_job
        .as_ref()
        .map(|j| format!("  │  {}", safe(&j.status_line)))
        .unwrap_or_default();
    let status = format!(
        " ◉ AMBIENT · {} ({})  │  {}  │  [a/Esc] Exit  [t] Theme  [p] Pause{}",
        def.name,
        if state.paused { "PAUSED" } else { "LIVE" },
        def.scrub_hint,
        job_note
    );
    frame.buffer_mut().set_stringn(
        area.x,
        area.y + area.height.saturating_sub(1),
        &status,
        area.width.saturating_sub(1) as usize,
        base_style(p.muted, p.surface, nc),
    );
}

fn draw_header(frame: &mut Frame<'_>, area: Rect, state: &AppState) {
    let def = theme_definition(state.active_theme_id());
    let p = &def.palette;
    let nc = state.no_color;
    let state_word = if state.active_job.is_some() {
        "REPLAYING"
    } else if state.active_demo.is_some() {
        "DEMO SETUP"
    } else if state
        .data
        .session
        .as_ref()
        .is_some_and(|s| s.state == "RECORDING")
    {
        "RECORDING"
    } else {
        "IDLE"
    };
    let state_col = match state_word {
        "RECORDING" => p.failure,
        "REPLAYING" | "DEMO SETUP" => p.primary,
        _ => p.muted,
    };
    let runner_chip = match &state.data.replay_capability {
        ReplayCapability::Available { .. } => {
            if area.width < 92 {
                (" DOCKER ", p.verified)
            } else {
                (" DOCKER READY ", p.verified)
            }
        }
        ReplayCapability::Unavailable { .. } => {
            if area.width < 92 {
                (" BROWSE ", p.muted)
            } else {
                (" REVIEW-ONLY ", p.muted)
            }
        }
    };

    let sep = if area.width < 92 { " │ " } else { "  │  " };
    let mut spans = vec![
        Span::styled(" ◉ ", fg_style(p.primary, nc).add_modifier(Modifier::BOLD)),
        Span::styled(
            "AFTERMATH",
            fg_style(p.highlight, nc).add_modifier(Modifier::BOLD),
        ),
        Span::styled(sep, fg_style(p.border, nc)),
        Span::styled(safe(&state.data.project_alias), fg_style(p.text, nc)),
        Span::styled(" ", Style::default()),
        Span::styled(
            format!(" {state_word} "),
            if nc {
                Style::default().add_modifier(Modifier::BOLD)
            } else {
                Style::default()
                    .fg(to_color(p.bg, false))
                    .bg(to_color(state_col, false))
                    .add_modifier(Modifier::BOLD)
            },
        ),
        Span::styled(runner_chip.0, fg_style(runner_chip.1, nc)),
    ];
    if area.width >= 90 {
        spans.push(Span::styled(sep, fg_style(p.border, nc)));
        spans.push(Span::styled(
            def.name.to_uppercase(),
            fg_style(p.primary, nc),
        ));
    }
    if state_word == "RECORDING" && area.width >= 100 {
        spans.push(Span::styled(
            "   Stop: `aftermath stop`",
            fg_style(p.failure, nc),
        ));
    }
    let bar = Paragraph::new(Line::from(spans)).style(base_style(p.text, p.surface, nc));
    frame.render_widget(bar, area);
}

fn draw_scene_panel(
    frame: &mut Frame<'_>,
    area: Rect,
    state: &AppState,
    theme_id: ThemeId,
    now: Instant,
) {
    let def = theme_definition(theme_id);
    let p = &def.palette;
    let nc = state.no_color;
    let idx_1 = ThemeId::ALL
        .iter()
        .position(|t| *t == theme_id)
        .unwrap_or(0)
        + 1;
    let unsaved_tag = if state.is_theme_unsaved() {
        " · unsaved [s]"
    } else {
        ""
    };
    let border_col = if state.focused_pane == 0 {
        p.primary
    } else {
        p.border
    };
    let block = Block::default()
        .title(Span::styled(
            format!(" ◉ {} ({}/10){} ", def.name, idx_1, unsaved_tag),
            fg_style(p.highlight, nc).add_modifier(Modifier::BOLD),
        ))
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(fg_style(border_col, nc))
        .style(base_style(p.text, p.bg, nc));
    let inner = block.inner(area);
    frame.render_widget(block, area);
    if inner.width < 6 || inner.height < 6 {
        return;
    }

    let anim_time = if state.paused
        || !state.window_focused
        || state.active_appearance().motion != crate::config::MotionMode::Full
    {
        0.0
    } else {
        now.saturating_duration_since(state.start_time)
            .as_secs_f64()
    };
    let signals = state.scene_signals(now);
    let art_h = inner.height.saturating_sub(3).max(1);
    let art_rect = Rect {
        x: inner.x,
        y: inner.y,
        width: inner.width,
        height: art_h,
    };
    let grid = render_scene(
        theme_id,
        art_rect.width as usize,
        art_rect.height as usize,
        anim_time,
        state.active_appearance().seed,
        &signals,
    );
    blit_scene_grid(frame.buffer_mut(), art_rect, &grid, p.bg, nc);

    state.hits.borrow_mut().art_canvas = art_rect;

    // Divider above interactive theme rail.
    let div_y = inner.y + art_h;
    let div = "─".repeat(inner.width.saturating_sub(2) as usize);
    frame.buffer_mut().set_stringn(
        inner.x + 1,
        div_y,
        &div,
        inner.width.saturating_sub(2) as usize,
        fg_style(p.border, nc),
    );

    // Interactive clickable theme rail: ◀  1 2 3 4 5 6 7 8 9 0  ▶
    let rail_y = div_y + 1;
    let inner_right = inner.right();
    let mut cx = inner.x + 1;
    let prev_rect = Rect {
        x: cx,
        y: rail_y,
        width: 3.min(inner_right.saturating_sub(cx)),
        height: 1,
    };
    if rail_y < inner.bottom() {
        put_str(
            frame.buffer_mut(),
            inner_right,
            cx,
            rail_y,
            " ◀ ",
            fg_style(p.primary, nc).add_modifier(Modifier::BOLD),
        );
    }
    cx += 3;

    let swatch_w = if inner.width >= 44 { 3u16 } else { 2u16 };
    let mut swatch_hits = Vec::with_capacity(10);
    for (i, tid) in ThemeId::ALL.iter().enumerate() {
        if cx + swatch_w + 3 > inner_right || rail_y >= inner.bottom() {
            break;
        }
        let td = theme_definition(*tid);
        let active = *tid == theme_id;
        let key_ch = if i == 9 {
            '0'
        } else {
            (b'1' + i as u8) as char
        };
        let label = if swatch_w >= 3 {
            format!(" {key_ch} ")
        } else {
            format!("{key_ch} ")
        };
        let style = if active {
            if nc {
                Style::default().add_modifier(Modifier::REVERSED | Modifier::BOLD)
            } else {
                Style::default()
                    .fg(to_color(p.bg, false))
                    .bg(to_color(td.palette.primary, false))
                    .add_modifier(Modifier::BOLD)
            }
        } else {
            fg_style(td.palette.primary, nc)
        };
        put_str(frame.buffer_mut(), inner_right, cx, rail_y, &label, style);
        swatch_hits.push((
            Rect {
                x: cx,
                y: rail_y,
                width: swatch_w,
                height: 1,
            },
            *tid,
        ));
        cx += swatch_w;
    }

    let next_rect = Rect {
        x: cx,
        y: rail_y,
        width: 3.min(inner_right.saturating_sub(cx)),
        height: 1,
    };
    if next_rect.width >= 2 && rail_y < inner.bottom() {
        put_str(
            frame.buffer_mut(),
            inner_right,
            cx,
            rail_y,
            " ▶ ",
            fg_style(p.primary, nc).add_modifier(Modifier::BOLD),
        );
    }

    {
        let mut hits = state.hits.borrow_mut();
        hits.prev_theme = prev_rect;
        hits.next_theme = next_rect;
        hits.swatches = swatch_hits;
    }

    let hint_y = rail_y + 1;
    if hint_y < inner.bottom() {
        let caption = if inner.width >= 48 {
            " Click/1-0: theme · drag/wheel: scrub · Space: pulse"
        } else {
            " 1-0/‹› theme · Space pulse"
        };
        put_str(
            frame.buffer_mut(),
            inner_right,
            inner.x,
            hint_y,
            caption,
            fg_style(p.muted, nc),
        );
    }
}

fn blit_scene_grid(
    buf: &mut Buffer,
    area: Rect,
    grid: &crate::scenes::braille::RenderedSceneGrid,
    bg: Rgb,
    no_color: bool,
) {
    let max_rows = (area.height as usize).min(grid.rows);
    let max_cols = (area.width as usize).min(grid.cols);
    for r in 0..max_rows {
        for c in 0..max_cols {
            let cell = &grid.cells[r * grid.cols + c];
            if let Some(buf_cell) = buf.cell_mut((area.x + c as u16, area.y + r as u16)) {
                buf_cell.set_char(cell.ch);
                if no_color {
                    buf_cell.set_fg(Color::Reset).set_bg(Color::Reset);
                } else {
                    buf_cell
                        .set_fg(to_color(cell.fg, false))
                        .set_bg(to_color(bg, false));
                }
            }
        }
    }
}

fn draw_content_panel(frame: &mut Frame<'_>, area: Rect, state: &AppState) {
    let def = theme_definition(state.active_theme_id());
    let p = &def.palette;
    let nc = state.no_color;
    let border_col = if state.focused_pane == 1 {
        p.primary
    } else {
        p.border
    };
    let pad = if area.height < 24 || area.width < 46 {
        Padding::new(1, 1, 0, 0)
    } else {
        Padding::new(2, 2, 1, 1)
    };
    state.hits.borrow_mut().right_panel = area;

    if state.view == AppView::Overview {
        let block = Block::default()
            .title(Span::styled(
                format!(" {} ", state.view.label()),
                fg_style(p.highlight, nc).add_modifier(Modifier::BOLD),
            ))
            .borders(Borders::ALL)
            .border_type(BorderType::Rounded)
            .border_style(fg_style(border_col, nc))
            .padding(pad)
            .style(base_style(p.text, p.surface, nc));
        let inner = block.inner(area);
        frame.render_widget(block, area);
        if inner.width >= 10 && inner.height >= 4 {
            draw_overview_dashboard(frame, inner, state, p, nc);
        }
        return;
    }

    let mut lines: Vec<Line<'_>> = Vec::new();
    if let Some(warn) = &state.appearance_warning {
        lines.push(Line::from(Span::styled(
            format!("⚠ Config warning: {}", safe(warn)),
            fg_style(p.verified, nc),
        )));
        lines.push(Line::from(""));
    }

    let est_inner_w = area.width.saturating_sub(if pad.left == 1 { 4 } else { 6 }) as usize;
    let mut timeline_sel_line: Option<usize> = None;
    match state.view {
        AppView::Overview => {}
        AppView::Start => build_start_lines(&mut lines, state, p, nc, est_inner_w),
        AppView::Timeline => {
            timeline_sel_line = build_timeline_lines(&mut lines, state, p, nc, est_inner_w);
        }
        AppView::Investigate => build_investigate_lines(&mut lines, state, p, nc, est_inner_w),
        AppView::Isolate => build_isolate_lines(&mut lines, state, p, nc, est_inner_w),
        AppView::Verify => build_verify_lines(&mut lines, state, p, nc, est_inner_w),
        AppView::Recall => build_recall_lines(&mut lines, state, p, nc, est_inner_w),
        AppView::Review => build_review_lines(&mut lines, state, p, nc, est_inner_w),
        AppView::Recovery => build_recovery_lines(&mut lines, state, p, nc, est_inner_w),
        AppView::Export => build_export_lines(&mut lines, state, p, nc, est_inner_w),
    }

    let inner_h = area.height.saturating_sub(2 + pad.top + pad.bottom).max(1) as usize;
    let total_visual_lines: usize = lines
        .iter()
        .map(|l| line_display_width(l).max(1).div_ceil(est_inner_w.max(1)))
        .sum();
    let max_scroll = total_visual_lines.saturating_sub(inner_h);
    state.last_max_scroll.set(max_scroll);

    let scroll = if let Some(sel_row) = timeline_sel_line {
        if sel_row < state.scroll_offset {
            sel_row.min(max_scroll)
        } else if sel_row >= state.scroll_offset + inner_h {
            (sel_row + 1).saturating_sub(inner_h).min(max_scroll)
        } else {
            state.scroll_offset.min(max_scroll)
        }
    } else {
        state.scroll_offset.min(max_scroll)
    };

    let title = if max_scroll > 0 {
        format!(
            " {} · ↑/↓ scroll ({}/{}) ",
            state.view.label(),
            scroll + 1,
            max_scroll + 1
        )
    } else {
        format!(" {} ", state.view.label())
    };
    let block = Block::default()
        .title(Span::styled(
            title,
            fg_style(p.highlight, nc).add_modifier(Modifier::BOLD),
        ))
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(fg_style(border_col, nc))
        .padding(pad)
        .style(base_style(p.text, p.surface, nc));
    let inner = block.inner(area);
    frame.render_widget(block, area);
    if inner.width < 10 || inner.height < 4 {
        return;
    }

    frame.render_widget(
        Paragraph::new(lines)
            .wrap(Wrap { trim: false })
            .scroll((scroll as u16, 0)),
        inner,
    );
}

fn draw_overview_dashboard(
    frame: &mut Frame<'_>,
    inner: Rect,
    state: &AppState,
    p: &ScenePalette,
    nc: bool,
) {
    let has_session = state.data.session.is_some();
    let has_fail = state
        .data
        .runs
        .iter()
        .any(|r| r.verdict == "fail" || r.verdict == "timeout");
    let has_pass = state.data.runs.iter().any(|r| r.verdict == "pass");
    let has_iso = state.data.isolation.is_some();
    let step1_done = has_session && has_fail && has_pass;
    let step2_done = has_iso;
    let compact = inner.height < 24;

    let (next_msg, action_line, btn_action) = if let Some(demo) = &state.active_demo {
        (
            demo.status_line.as_str(),
            " Running real temp demo... ",
            DemoAction::None,
        )
    } else if !has_session {
        (
            "New here? Try a real 1-min demo bug (safe temp repo).",
            " [d] Try 1-min demo ",
            DemoAction::RunDemo,
        )
    } else if state
        .data
        .session
        .as_ref()
        .is_some_and(|s| s.state == "RECORDING")
        && !has_fail
    {
        (
            "Recording active! Run `aftermath run --check <name>`.",
            " Waiting for failing check ",
            DemoAction::None,
        )
    } else if has_fail && !has_pass {
        (
            "Bug captured! Fix it, run checkpoint, re-run check, then stop.",
            " CLI: checkpoint -> run -> stop ",
            DemoAction::None,
        )
    } else if step1_done && !step2_done {
        (
            "Bug and fix captured! Ready to test smaller edits inside Docker.",
            " [i] Find culprit now ",
            DemoAction::OpenIsolate,
        )
    } else if let Some(iso) = &state.data.isolation {
        (
            friendly_evidence(iso.evidence.as_str()),
            " [e] Export clean report ",
            DemoAction::OpenExport,
        )
    } else {
        (
            "Browse Timeline or press [d] for a fresh real demo.",
            " [d] Try 1-min demo ",
            DemoAction::RunDemo,
        )
    };

    let card_inner_w = inner.width.saturating_sub(4) as usize;
    let msg_rows = wrapped_rows(next_msg, card_inner_w).min(if compact { 2 } else { 3 });
    let next_h: u16 = if compact {
        (2 + msg_rows + 1).min(5) as u16
    } else {
        (2 + msg_rows + 2).min(7) as u16
    };
    let hdr_h: u16 = if compact { 2 } else { 3 };
    let foot_h: u16 = if compact { 2 } else { 3 };

    let sections = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(hdr_h),
            Constraint::Length(next_h),
            Constraint::Min(6),
            Constraint::Length(foot_h),
        ])
        .split(inner);

    // 1. Friendly 3-step progress bar so anyone understands AFTERMATH in 2 seconds.
    let s1 = if step1_done {
        "✓ 1 Bug & fix"
    } else {
        "● 1 Bug & fix"
    };
    let s2 = if step2_done {
        "✓ 2 Culprit"
    } else if step1_done {
        "● 2 Culprit"
    } else {
        "○ 2 Culprit"
    };
    let s3 = if step2_done {
        "● 3 Share"
    } else {
        "○ 3 Share"
    };
    let mut hdr = vec![
        Line::from(Span::styled(
            if inner.width < 46 {
                "Find the exact file that fixed it."
            } else {
                "Find the exact file that fixed your bug — safe & local."
            },
            fg_style(p.highlight, nc).add_modifier(Modifier::BOLD),
        )),
        Line::from(vec![
            Span::styled(
                s1,
                fg_style(if step1_done { p.verified } else { p.primary }, nc),
            ),
            Span::styled(" → ", fg_style(p.muted, nc)),
            Span::styled(
                s2,
                fg_style(
                    if step2_done {
                        p.verified
                    } else if step1_done {
                        p.primary
                    } else {
                        p.muted
                    },
                    nc,
                ),
            ),
            Span::styled(" → ", fg_style(p.muted, nc)),
            Span::styled(
                s3,
                fg_style(if step2_done { p.primary } else { p.muted }, nc),
            ),
        ]),
    ];
    if !compact {
        hdr.push(Line::from(Span::styled(
            "─".repeat(sections[0].width as usize),
            fg_style(p.border, nc),
        )));
    }
    frame.render_widget(Paragraph::new(hdr), sections[0]);

    // 2. Plain-English "What to do next" card with accurate dynamic button hitbox!
    let next_block = Block::default()
        .title(Span::styled(
            " What to do next ",
            fg_style(p.verified, nc).add_modifier(Modifier::BOLD),
        ))
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(fg_style(
            if !has_session || (step1_done && !step2_done) {
                p.primary
            } else {
                p.border
            },
            nc,
        ))
        .padding(Padding::horizontal(1))
        .style(base_style(p.text, p.surface_elevated, nc));
    let next_inner = next_block.inner(sections[1]);
    frame.render_widget(next_block, sections[1]);

    let btn_row_offset: u16 = if compact {
        msg_rows.min(next_inner.height.saturating_sub(1) as usize) as u16
    } else {
        (msg_rows + 1).min(next_inner.height.saturating_sub(1) as usize) as u16
    };
    let btn_style = if !nc {
        Style::default()
            .fg(to_color(p.bg, false))
            .bg(to_color(
                if btn_action == DemoAction::None {
                    p.primary
                } else {
                    p.verified
                },
                false,
            ))
            .add_modifier(Modifier::BOLD)
    } else {
        Style::default().add_modifier(Modifier::REVERSED | Modifier::BOLD)
    };
    let msg_rect = Rect {
        x: next_inner.x,
        y: next_inner.y,
        width: next_inner.width,
        height: btn_row_offset.max(1).min(next_inner.height),
    };
    frame.render_widget(
        Paragraph::new(Line::from(Span::styled(next_msg, fg_style(p.text, nc))))
            .wrap(Wrap { trim: true }),
        msg_rect,
    );
    let btn_y = next_inner.y + btn_row_offset;
    if btn_y < next_inner.bottom() {
        let btn_rect = Rect {
            x: next_inner.x,
            y: btn_y,
            width: next_inner.width,
            height: 1,
        };
        frame.render_widget(
            Paragraph::new(Line::from(Span::styled(action_line, btn_style))),
            btn_rect,
        );
        if btn_action != DemoAction::None {
            let mut hits = state.hits.borrow_mut();
            hits.demo_btn = Rect {
                x: next_inner.x,
                y: btn_y,
                width: (disp_w(action_line) as u16).min(next_inner.width),
                height: 1,
            };
            hits.demo_action = btn_action;
        }
    }

    // 3. Styled plain-English menu (1-line rows in compact 80x24 so ALL 6 options fit!)
    let two_line_rows = sections[2].height >= (AppView::MENU.len() as u16) * 2;
    let mut menu_lines = Vec::new();
    for (idx, item) in AppView::MENU.iter().enumerate() {
        let sel = idx == state.menu_idx;
        let row_bg = if sel && !nc {
            to_color(p.surface_elevated, false)
        } else {
            to_color(p.surface, nc)
        };
        let bar = if sel { "▌ " } else { "  " };
        let title_line = Line::from(vec![
            Span::styled(bar, fg_style(p.primary, nc).bg(row_bg)),
            Span::styled(
                format!("{:02} ", idx + 1),
                fg_style(if sel { p.primary } else { p.muted }, nc).bg(row_bg),
            ),
            Span::styled(
                format!("{:<14}", item.label()),
                fg_style(if sel { p.highlight } else { p.text }, nc)
                    .bg(row_bg)
                    .add_modifier(if sel {
                        Modifier::BOLD
                    } else {
                        Modifier::empty()
                    }),
            ),
            Span::styled(
                format!("{:<8}", view_step_tag(*item)),
                fg_style(p.muted, nc).bg(row_bg),
            ),
            Span::styled(
                if sel && sections[2].width >= 34 {
                    "↵"
                } else {
                    ""
                },
                fg_style(p.verified, nc).bg(row_bg),
            ),
        ]);
        menu_lines.push(title_line);
        if two_line_rows {
            menu_lines.push(Line::from(vec![
                Span::styled(
                    if sel { "▌    " } else { "     " },
                    fg_style(p.primary, nc).bg(row_bg),
                ),
                Span::styled(view_description(*item), fg_style(p.muted, nc).bg(row_bg)),
            ]));
        }
    }
    let row_step: u16 = if two_line_rows { 2 } else { 1 };
    {
        let mut hits = state.hits.borrow_mut();
        for idx in 0..AppView::MENU.len() {
            let y = sections[2].y + (idx as u16) * row_step;
            if y < sections[2].bottom() {
                hits.menu_rows.push((
                    Rect {
                        x: sections[2].x,
                        y,
                        width: sections[2].width,
                        height: row_step.min(sections[2].bottom().saturating_sub(y)),
                    },
                    idx,
                ));
            }
        }
    }
    frame.render_widget(Paragraph::new(menu_lines), sections[2]);

    // 4. Compact status strip
    let runner_short = match &state.data.replay_capability {
        ReplayCapability::Available { .. } => "Docker ready",
        ReplayCapability::Unavailable { .. } => "Docker offline",
    };
    let last_short = state
        .data
        .runs
        .last()
        .map(|r| format!("Last: {} ({})", safe(&r.check_name), r.verdict))
        .unwrap_or_else(|| "No checks yet".to_string());
    let mut strip = Vec::new();
    if !compact {
        strip.push(Line::from(Span::styled(
            "─".repeat(sections[3].width as usize),
            fg_style(p.border, nc),
        )));
    }
    strip.push(Line::from(Span::styled(
        format!("{last_short} · {runner_short}"),
        fg_style(p.muted, nc),
    )));
    strip.push(Line::from(Span::styled(
        "[d] Demo · [i] Culprit · [e] Export · [R] Splash",
        fg_style(p.primary, nc),
    )));
    frame.render_widget(Paragraph::new(strip), sections[3]);
}

fn build_start_lines(
    lines: &mut Vec<Line<'static>>,
    state: &AppState,
    p: &ScenePalette,
    nc: bool,
    width: usize,
) {
    lines.push(Line::from(Span::styled(
        "Preview which tracked files AFTERMATH saves before recording starts.",
        fg_style(p.muted, nc),
    )));
    lines.push(Line::from(""));

    let session_badge = match state.data.session.as_ref().map(|s| s.state.as_str()) {
        Some("RECORDING") => pill_span("RECORDING", p.bg, p.failure, nc),
        Some("STOPPED") => pill_span("STOPPED", p.bg, p.verified, nc),
        _ => pill_span("READY", p.bg, p.primary, nc),
    };
    lines.push(card_row(
        p.primary,
        vec![
            session_badge,
            Span::styled("  ", Style::default()),
            Span::styled(
                safe(&state.data.project_alias),
                fg_style(p.highlight, nc).add_modifier(Modifier::BOLD),
            ),
        ],
        p,
        nc,
    ));
    lines.push(card_row(
        p.primary,
        vec![
            Span::styled("Included: ", fg_style(p.muted, nc)),
            Span::styled(
                format!("{} file(s)", state.data.scope_included.len()),
                fg_style(p.verified, nc).add_modifier(Modifier::BOLD),
            ),
            Span::styled("   Excluded: ", fg_style(p.muted, nc)),
            Span::styled(
                format!("{} file(s)", state.data.scope_omitted.len()),
                fg_style(
                    if state.data.scope_omitted.is_empty() {
                        p.muted
                    } else {
                        p.failure
                    },
                    nc,
                ),
            ),
        ],
        p,
        nc,
    ));
    lines.push(Line::from(""));

    lines.extend(section_header("Capture policy", width, p, nc));
    lines.push(kv_line(
        "Mode",
        "Explicit checkpoints only (no shell hooks)".into(),
        p,
        nc,
    ));
    lines.push(kv_line(
        "Trust store",
        "Saved outside repository (app-private data dir)".into(),
        p,
        nc,
    ));
    lines.push(Line::from(""));

    lines.extend(section_header(
        &format!(
            "Included tracked files ({})",
            state.data.scope_included.len()
        ),
        width,
        p,
        nc,
    ));
    if state.data.scope_included.is_empty() {
        lines.push(Line::from(Span::styled(
            "  (No project scope loaded — press [d] on Overview for the 1-min demo.)",
            fg_style(p.muted, nc),
        )));
    } else {
        for path in &state.data.scope_included {
            lines.push(Line::from(vec![
                Span::styled(
                    "  + ",
                    fg_style(p.verified, nc).add_modifier(Modifier::BOLD),
                ),
                Span::styled(safe(path), fg_style(p.text, nc)),
            ]));
        }
    }
    if !state.data.scope_omitted.is_empty() {
        lines.push(Line::from(""));
        lines.extend(section_header(
            &format!("Excluded by policy ({})", state.data.scope_omitted.len()),
            width,
            p,
            nc,
        ));
        for (path, reason) in &state.data.scope_omitted {
            lines.push(Line::from(vec![
                Span::styled("  - ", fg_style(p.failure, nc).add_modifier(Modifier::BOLD)),
                Span::styled(safe(path), fg_style(p.text, nc)),
                Span::styled(format!("  ({})", safe(reason)), fg_style(p.muted, nc)),
            ]));
        }
    }
    lines.push(Line::from(""));
    lines.push(Line::from(vec![
        Span::styled(
            "▸ CLI  ",
            fg_style(p.primary, nc).add_modifier(Modifier::BOLD),
        ),
        Span::styled(
            "aftermath start --label \"my bug\"",
            fg_style(p.highlight, nc),
        ),
    ]));
}

fn build_timeline_lines(
    lines: &mut Vec<Line<'static>>,
    state: &AppState,
    p: &ScenePalette,
    nc: bool,
    width: usize,
) -> Option<usize> {
    lines.push(Line::from(Span::styled(
        "Read-only session replay log — scrubbing never edits your working tree.",
        fg_style(p.muted, nc),
    )));
    let total_cp = state.data.checkpoints.len();
    let gauge = scrub_gauge(
        state.scrub_cp_idx,
        total_cp,
        width.saturating_sub(28).clamp(10, 42),
    );
    lines.push(Line::from(vec![
        Span::styled("Scrub  ", fg_style(p.muted, nc)),
        Span::styled(gauge, fg_style(p.primary, nc)),
        Span::styled(
            format!(
                "  {}/{}",
                if total_cp == 0 {
                    0
                } else {
                    state.scrub_cp_idx + 1
                },
                total_cp
            ),
            fg_style(p.highlight, nc).add_modifier(Modifier::BOLD),
        ),
        Span::styled(
            format!(
                "   [f] failures: {}",
                if state.filter_failures { "ON" } else { "OFF" }
            ),
            fg_style(
                if state.filter_failures {
                    p.failure
                } else {
                    p.muted
                },
                nc,
            ),
        ),
    ]));

    let sid = state
        .data
        .session
        .as_ref()
        .map(|s| s.id.as_str())
        .unwrap_or("");
    if let Some(cp) = state.data.checkpoints.get(state.scrub_cp_idx) {
        lines.push(card_row(
            p.verified,
            vec![
                pill_span(short_id(&cp.id, sid), p.bg, p.verified, nc),
                Span::styled(
                    format!("  {}  ", safe(&cp.label)),
                    fg_style(p.highlight, nc).add_modifier(Modifier::BOLD),
                ),
                Span::styled(
                    format!("({})", safe(&cp.completeness)),
                    fg_style(p.muted, nc),
                ),
            ],
            p,
            nc,
        ));
    }
    lines.push(Line::from(""));

    let events = state.filtered_events();
    if events.is_empty() {
        lines.push(Line::from(Span::styled(
            "No timeline events recorded yet. Press [d] on Overview to load the demo.",
            fg_style(p.muted, nc),
        )));
        return None;
    }

    lines.extend(section_header(
        "Events  (↑/↓ select · ←/→ scrub · Enter diff)",
        width,
        p,
        nc,
    ));
    let mut selected_visual_row = None;
    for (idx, ev) in events.iter().enumerate() {
        let sel = idx == state.selected_event_idx;
        if sel {
            selected_visual_row = Some(lines.len());
        }
        let (tag, col) = match (ev.kind.as_str(), ev.verdict.as_deref()) {
            ("check_run", Some("pass")) => ("PASS ", p.verified),
            ("check_run", Some("fail")) => ("FAIL ", p.failure),
            ("check_run", Some("timeout")) => ("TIME ", p.failure),
            ("check_run", _) => ("RUN  ", p.primary),
            ("checkpoint", _) => ("SNAP ", p.primary),
            ("session_start", _) => ("START", p.secondary),
            ("session_stop", _) => ("STOP ", p.muted),
            ("policy_skip", _) => ("SKIP ", p.failure),
            _ => ("EVENT", p.muted),
        };
        let row_bg = if sel && !nc {
            to_color(p.surface_elevated, false)
        } else {
            to_color(p.surface, nc)
        };
        let clean_summary = strip_session_prefix(&safe(&ev.summary), sid);
        lines.push(Line::from(vec![
            Span::styled(
                if sel { "▌ " } else { "  " },
                fg_style(p.primary, nc).bg(row_bg),
            ),
            Span::styled(
                format!("{} ", compact_clock(&ev.time)),
                fg_style(p.muted, nc).bg(row_bg),
            ),
            Span::styled(
                format!("[{tag}] "),
                fg_style(col, nc).bg(row_bg).add_modifier(Modifier::BOLD),
            ),
            Span::styled(
                clean_summary,
                fg_style(if sel { p.highlight } else { p.text }, nc)
                    .bg(row_bg)
                    .add_modifier(if sel {
                        Modifier::BOLD
                    } else {
                        Modifier::empty()
                    }),
            ),
        ]));
    }

    if let Some(ev) = events.get(state.selected_event_idx) {
        lines.push(Line::from(""));
        lines.extend(section_header("Selected event", width, p, nc));
        lines.push(kv_line(
            "Event",
            format!("#{:02} · {} ({})", ev.seq, ev.kind, compact_clock(&ev.time)),
            p,
            nc,
        ));
        if let Some(cp_id) = &ev.checkpoint_id {
            lines.push(kv_line("Checkpoint", safe(cp_id), p, nc));
        }
        if let Some(run_id) = &ev.run_id {
            lines.push(kv_line("Run ID", safe(run_id), p, nc));
        }
        if let Some(detail) = &ev.detail {
            lines.push(kv_line("Detail", safe(detail), p, nc));
        }
    }
    selected_visual_row
}

fn build_investigate_lines(
    lines: &mut Vec<Line<'static>>,
    state: &AppState,
    p: &ScenePalette,
    nc: bool,
    width: usize,
) {
    lines.push(Line::from(Span::styled(
        "Compare the failing snapshot with the passing one to rank likely edits.",
        fg_style(p.muted, nc),
    )));
    lines.push(Line::from(""));

    let sid = state
        .data
        .session
        .as_ref()
        .map(|s| s.id.as_str())
        .unwrap_or("");
    if let Some(pair) = &state.data.paired_incident {
        lines.push(card_row(
            p.failure,
            vec![
                pill_span("FAIL", p.bg, p.failure, nc),
                Span::styled(
                    format!(
                        "  {}  ·  exit {}  ·  {}",
                        safe(&pair.check_name),
                        pair.failure_signature.exit,
                        safe(&pair.failure_signature.marker)
                    ),
                    fg_style(p.highlight, nc).add_modifier(Modifier::BOLD),
                ),
            ],
            p,
            nc,
        ));
        let pass_desc = pair
            .pass_run
            .as_ref()
            .map(|r| {
                format!(
                    "{} ({})",
                    short_id(&r.id, sid),
                    short_id(&r.checkpoint_id, sid)
                )
            })
            .unwrap_or_else(|| "OPEN — no passing run yet".to_string());
        lines.push(card_row(
            p.failure,
            vec![
                Span::styled("Pair: ", fg_style(p.muted, nc)),
                Span::styled(
                    format!(
                        "{} ({})  →  {pass_desc}",
                        short_id(&pair.fail_run.id, sid),
                        short_id(&pair.fail_run.checkpoint_id, sid)
                    ),
                    fg_style(p.text, nc),
                ),
            ],
            p,
            nc,
        ));
        lines.push(Line::from(""));

        lines.extend(section_header(
            &format!(
                "Ranked candidate files ({}) — explanations, not proof",
                state.data.candidates.len()
            ),
            width,
            p,
            nc,
        ));
        if state.data.candidates.is_empty() {
            lines.push(Line::from(Span::styled(
                "  No file differences found between the paired snapshots.",
                fg_style(p.muted, nc),
            )));
        }
        for (i, c) in state.data.candidates.iter().enumerate() {
            let badge_col = if c.basis == "error-path" {
                p.verified
            } else if c.basis == "dependency" || c.basis == "tested-route" {
                p.primary
            } else {
                p.muted
            };
            lines.push(Line::from(vec![
                Span::styled(format!("  {}. ", i + 1), fg_style(p.muted, nc)),
                pill_span(friendly_basis(&c.basis), p.bg, badge_col, nc),
                Span::styled(
                    format!("  {}", safe(&c.path)),
                    fg_style(p.highlight, nc).add_modifier(Modifier::BOLD),
                ),
                Span::styled(format!("  +{}", c.lines_added), fg_style(p.verified, nc)),
                Span::styled(format!("/-{}", c.lines_removed), fg_style(p.failure, nc)),
            ]));
            lines.push(Line::from(Span::styled(
                format!("     {}", safe(&c.reason)),
                fg_style(p.muted, nc),
            )));
        }
        if !pair.confounders.is_empty() || !pair.missing_evidence.is_empty() {
            lines.push(Line::from(""));
            lines.extend(section_header("Notes & caveats", width, p, nc));
            for conf in &pair.confounders {
                lines.push(Line::from(Span::styled(
                    format!("  ⚠ {}", safe(conf)),
                    fg_style(p.primary, nc),
                )));
            }
            for miss in &pair.missing_evidence {
                lines.push(Line::from(Span::styled(
                    format!("  · {}", safe(miss)),
                    fg_style(p.muted, nc),
                )));
            }
        }
        lines.push(Line::from(""));
        lines.push(Line::from(vec![
            Span::styled(
                "▸ Next  ",
                fg_style(p.primary, nc).add_modifier(Modifier::BOLD),
            ),
            Span::styled(
                "Press [Enter] or [i] to test smaller edits inside Docker.",
                fg_style(p.verified, nc),
            ),
        ]));
    } else {
        lines.push(Line::from(Span::styled(
            "No failing check run recorded to investigate yet.",
            fg_style(p.muted, nc),
        )));
        lines.push(Line::from(
            "Press [d] on Overview for a safe 1-min demo, or run `aftermath start`.",
        ));
    }
}

fn build_isolate_lines(
    lines: &mut Vec<Line<'static>>,
    state: &AppState,
    p: &ScenePalette,
    nc: bool,
    width: usize,
) {
    lines.push(Line::from(Span::styled(
        "Runs small subsets of your fix inside locked-down Docker containers.",
        fg_style(p.muted, nc),
    )));
    match &state.data.replay_capability {
        ReplayCapability::Available {
            runner_kind,
            image,
            image_id,
        } => {
            lines.push(Line::from(vec![
                pill_span("DOCKER READY", p.bg, p.verified, nc),
                Span::styled(
                    format!(
                        "  {} · {} ({})",
                        safe(runner_kind),
                        safe(image),
                        safe(&image_id[..image_id.len().min(19)])
                    ),
                    fg_style(p.muted, nc),
                ),
            ]));
        }
        ReplayCapability::Unavailable { reason } => {
            lines.push(Line::from(vec![
                pill_span("OFFLINE", p.bg, p.failure, nc),
                Span::styled(format!("  {}", safe(reason)), fg_style(p.failure, nc)),
            ]));
            lines.push(Line::from(Span::styled(
                "Unisolated host execution is disabled. Timeline & review stay usable.",
                fg_style(p.muted, nc),
            )));
        }
    }
    lines.push(Line::from(""));

    if let Some(job) = &state.active_job {
        let used = job.live_trials.len();
        let limit = state
            .data
            .pending_isolation
            .as_ref()
            .map(|r| r.max_trials)
            .unwrap_or(24);
        let bar = progress_bar(used, limit, width.saturating_sub(24).clamp(10, 30));
        lines.push(card_row(
            p.primary,
            vec![
                pill_span("REPLAYING", p.bg, p.primary, nc),
                Span::styled(
                    format!("  {bar}  {used}/{limit}"),
                    fg_style(p.highlight, nc),
                ),
            ],
            p,
            nc,
        ));
        lines.push(Line::from(Span::styled(
            format!("  {}  ·  [Esc] Cancel safely", safe(&job.status_line)),
            fg_style(p.muted, nc),
        )));
        lines.push(Line::from(""));
        lines.extend(section_header("Live container trials", width, p, nc));
        for t in job.live_trials.iter().rev() {
            let (lbl, col) = outcome_badge(t.outcome.as_str(), p, nc);
            lines.push(Line::from(vec![
                Span::styled(format!("  #{:02} ", t.id), fg_style(p.muted, nc)),
                Span::styled(
                    format!("{:<12} ", human_phase(t.phase.as_str())),
                    fg_style(p.text, nc),
                ),
                pill_span(lbl, p.bg, col, nc),
                Span::styled(
                    format!(
                        "  {}ms{}",
                        t.duration_ms,
                        if t.cached { " (cached)" } else { "" }
                    ),
                    fg_style(p.muted, nc),
                ),
            ]));
        }
    } else if let Some(iso) = &state.data.isolation {
        let is_verified = iso.evidence.as_str() == "verified_for_check";
        let badge_col = if is_verified { p.verified } else { p.primary };
        let bar = progress_bar(
            iso.trials_used,
            iso.trials_limit,
            width.saturating_sub(26).clamp(10, 28),
        );
        lines.push(card_row(
            badge_col,
            vec![
                pill_span(
                    if is_verified {
                        "VERIFIED"
                    } else {
                        "INCONCLUSIVE"
                    },
                    p.bg,
                    badge_col,
                    nc,
                ),
                Span::styled(
                    format!("  {bar}  {}/{}", iso.trials_used, iso.trials_limit),
                    fg_style(p.highlight, nc).add_modifier(Modifier::BOLD),
                ),
            ],
            p,
            nc,
        ));
        lines.push(card_row(
            badge_col,
            vec![Span::styled(safe(&iso.reason), fg_style(p.text, nc))],
            p,
            nc,
        ));
        lines.push(Line::from(""));

        lines.extend(section_header("Result files", width, p, nc));
        if iso.candidate_files.is_empty() {
            lines.push(kv_line("Kept", "(none isolated)".into(), p, nc));
        } else {
            for f in &iso.candidate_files {
                lines.push(Line::from(vec![
                    Span::styled(
                        "  ✓ KEEP     ",
                        fg_style(p.verified, nc).add_modifier(Modifier::BOLD),
                    ),
                    Span::styled(
                        safe(f),
                        fg_style(p.highlight, nc).add_modifier(Modifier::BOLD),
                    ),
                ]));
            }
        }
        for f in &iso.discarded_files {
            lines.push(Line::from(vec![
                Span::styled("  · DISCARD  ", fg_style(p.muted, nc)),
                Span::styled(safe(f), fg_style(p.muted, nc)),
            ]));
        }

        if !iso.trials.is_empty() {
            lines.push(Line::from(""));
            lines.extend(section_header(
                &format!("Trial log ({})", iso.trials.len()),
                width,
                p,
                nc,
            ));
            for t in &iso.trials {
                let (lbl, col) = outcome_badge(t.outcome.as_str(), p, nc);
                let cache_tag = if t.cached { " · cached" } else { "" };
                lines.push(Line::from(vec![
                    Span::styled(format!("  #{:02} ", t.id), fg_style(p.muted, nc)),
                    Span::styled(
                        format!("{:<12} ", human_phase(t.phase.as_str())),
                        fg_style(p.text, nc),
                    ),
                    pill_span(lbl, p.bg, col, nc),
                    Span::styled(
                        format!("  {}ms{cache_tag}", t.duration_ms),
                        fg_style(p.muted, nc),
                    ),
                ]));
            }
        }
        lines.push(Line::from(""));
        lines.push(Line::from(vec![
            Span::styled(
                "▸ Next  ",
                fg_style(p.primary, nc).add_modifier(Modifier::BOLD),
            ),
            Span::styled(
                "[Enter] Open Verify proof  ·  [r] Re-run Docker  ·  [e] Export",
                fg_style(p.verified, nc),
            ),
        ]));
    } else if state.data.pending_isolation.is_some()
        && matches!(
            state.data.replay_capability,
            ReplayCapability::Available { .. }
        )
    {
        lines.push(card_row(
            p.primary,
            vec![Span::styled(
                "Ready to run restricted container replay (--network=none, no host mounts).",
                fg_style(p.highlight, nc).add_modifier(Modifier::BOLD),
            )],
            p,
            nc,
        ));
        lines.push(Line::from(""));
        lines.push(Line::from(vec![
            Span::styled("▸ Press ", fg_style(p.muted, nc)),
            pill_span("Enter", p.bg, p.verified, nc),
            Span::styled(
                " to start finding the minimal culprit file.",
                fg_style(p.text, nc),
            ),
        ]));
    } else {
        lines.push(Line::from(Span::styled(
            "Need both a failing and passing snapshot before Docker isolation can run.",
            fg_style(p.muted, nc),
        )));
        lines.push(Line::from(
            "Press [d] on Overview for the 1-min demo, or run `aftermath isolate latest --budget 24`.",
        ));
    }
}

fn build_verify_lines(
    lines: &mut Vec<Line<'static>>,
    state: &AppState,
    p: &ScenePalette,
    nc: bool,
    width: usize,
) {
    lines.push(Line::from(Span::styled(
        "Repeated clean-container control checks confirming the isolated change.",
        fg_style(p.muted, nc),
    )));
    lines.push(Line::from(""));

    if let Some(iso) = &state.data.isolation {
        let is_verified = iso.evidence.as_str() == "verified_for_check";
        let accent = if is_verified { p.verified } else { p.primary };
        let badge_txt = if is_verified {
            "VERIFIED FOR CHECK"
        } else {
            "INCONCLUSIVE"
        };
        lines.push(card_row(
            accent,
            vec![
                pill_span(badge_txt, p.bg, accent, nc),
                Span::styled(
                    format!("  {}", safe(&iso.incident_id)),
                    fg_style(p.muted, nc),
                ),
            ],
            p,
            nc,
        ));
        lines.push(card_row(
            accent,
            vec![Span::styled(
                friendly_evidence(iso.evidence.as_str()),
                fg_style(p.highlight, nc).add_modifier(Modifier::BOLD),
            )],
            p,
            nc,
        ));
        lines.push(card_row(
            accent,
            vec![
                Span::styled("Culprit file(s): ", fg_style(p.muted, nc)),
                Span::styled(
                    if iso.candidate_files.is_empty() {
                        "(none)".to_string()
                    } else {
                        iso.candidate_files.join(", ")
                    },
                    fg_style(accent, nc).add_modifier(Modifier::BOLD),
                ),
            ],
            p,
            nc,
        ));
        lines.push(Line::from(""));

        lines.extend(section_header(
            "4 clean-container control checks",
            width,
            p,
            nc,
        ));
        let rows = [
            (
                "Original bug still fails",
                iso.controls.failing.as_str(),
                "matched",
            ),
            (
                "Full fix still passes",
                iso.controls.passing.as_str(),
                "passed",
            ),
            (
                "Isolated fix alone passes",
                iso.controls.subset.as_str(),
                "passed",
            ),
            (
                "Without fix it fails again",
                iso.controls.empty.as_str(),
                "matched",
            ),
        ];
        for (label, val, good_word) in rows {
            let ok = val.contains(good_word);
            let sym = if ok { "✓" } else { "·" };
            let col = if ok { p.verified } else { p.failure };
            lines.push(Line::from(vec![
                Span::styled(
                    format!("  {sym} "),
                    fg_style(col, nc).add_modifier(Modifier::BOLD),
                ),
                Span::styled(format!("{label:<28}"), fg_style(p.text, nc)),
                Span::styled(safe(val), fg_style(col, nc).add_modifier(Modifier::BOLD)),
            ]));
        }
        lines.push(Line::from(""));

        lines.extend(section_header("Summary", width, p, nc));
        lines.push(kv_line(
            "Check",
            format!(
                "{} (exit {} · {})",
                safe(&iso.check_name),
                iso.failure.exit,
                safe(&iso.failure.marker)
            ),
            p,
            nc,
        ));
        lines.push(kv_line(
            "Trials used",
            format!("{} / {}", iso.trials_used, iso.trials_limit),
            p,
            nc,
        ));
        lines.push(kv_line(
            "Minimality",
            if iso.one_change_minimal {
                "Yes — removing any single file breaks the check".into()
            } else {
                "Not proved within trial budget".into()
            },
            p,
            nc,
        ));
        lines.push(Line::from(""));

        lines.extend(section_header("Known limits", width, p, nc));
        for l in &iso.limits {
            lines.push(Line::from(Span::styled(
                format!("  · {}", safe(l)),
                fg_style(p.muted, nc),
            )));
        }
        lines.push(Line::from(""));
        lines.push(Line::from(vec![
            Span::styled(
                "▸ Next  ",
                fg_style(p.primary, nc).add_modifier(Modifier::BOLD),
            ),
            Span::styled(
                "Press [e] to preview a clean shareable report (no source code).",
                fg_style(p.verified, nc),
            ),
        ]));
    } else {
        lines.push(Line::from(Span::styled(
            "No verification result yet. Press [i] to run Docker isolation first.",
            fg_style(p.muted, nc),
        )));
    }
}

fn build_recall_lines(
    lines: &mut Vec<Line<'static>>,
    state: &AppState,
    p: &ScenePalette,
    nc: bool,
    width: usize,
) {
    lines.push(Line::from(Span::styled(
        "Read-only local memory of past incidents (never stores source or runs commands).",
        fg_style(p.muted, nc),
    )));
    lines.push(Line::from(""));
    lines.push(card_row(
        if state.recall_typing {
            p.verified
        } else {
            p.primary
        },
        vec![
            Span::styled(
                "Search [/]  ",
                fg_style(p.primary, nc).add_modifier(Modifier::BOLD),
            ),
            Span::styled(
                if state.recall_query.is_empty() && !state.recall_typing {
                    "(press / to filter by error, file, or project)".to_string()
                } else {
                    format!(
                        "{}{}",
                        safe(&state.recall_query),
                        if state.recall_typing { "▏" } else { "" }
                    )
                },
                fg_style(
                    if state.recall_query.is_empty() && !state.recall_typing {
                        p.muted
                    } else {
                        p.highlight
                    },
                    nc,
                ),
            ),
        ],
        p,
        nc,
    ));
    lines.push(Line::from(""));

    let items = state.filtered_recall();
    lines.extend(section_header(
        &format!("Matches ({})", items.len()),
        width,
        p,
        nc,
    ));
    if items.is_empty() {
        lines.push(Line::from(Span::styled(
            "  No matching prior incidents in local recall index.",
            fg_style(p.muted, nc),
        )));
        return;
    }
    for r in &items {
        let ev_col = if r.evidence == "verified_for_check" {
            p.verified
        } else {
            p.primary
        };
        lines.push(Line::from(vec![
            Span::styled("  ", Style::default()),
            pill_span(
                &if r.evidence == "verified_for_check" {
                    "VERIFIED".to_string()
                } else {
                    safe(&r.evidence).to_ascii_uppercase()
                },
                p.bg,
                ev_col,
                nc,
            ),
            Span::styled(
                format!("  {}  ", safe(&r.error_marker)),
                fg_style(p.highlight, nc).add_modifier(Modifier::BOLD),
            ),
            Span::styled(
                format!("{} · {}", safe(&r.project_alias), safe(&r.date)),
                fg_style(p.muted, nc),
            ),
        ]));
        if !r.candidate_files.is_empty() {
            lines.push(Line::from(Span::styled(
                format!("    Files: {}", safe(&r.candidate_files.join(", "))),
                fg_style(p.primary, nc),
            )));
        }
        lines.push(Line::from(Span::styled(
            format!("    {}", safe(&r.context_summary)),
            fg_style(p.muted, nc),
        )));
        lines.push(Line::from(""));
    }
}

fn build_review_lines(
    lines: &mut Vec<Line<'static>>,
    state: &AppState,
    p: &ScenePalette,
    nc: bool,
    width: usize,
) {
    lines.push(Line::from(Span::styled(
        "Side-by-side summary of checks run and files edited during this session.",
        fg_style(p.muted, nc),
    )));
    lines.push(Line::from(""));

    if let Some(rev) = &state.data.review {
        let total_add: usize = rev.changed_files.iter().map(|d| d.lines_added).sum();
        let total_del: usize = rev.changed_files.iter().map(|d| d.lines_removed).sum();
        lines.push(card_row(
            p.primary,
            vec![
                pill_span("SUMMARY", p.bg, p.primary, nc),
                Span::styled(
                    format!("  {} file(s) changed  ", rev.changed_files.len()),
                    fg_style(p.highlight, nc).add_modifier(Modifier::BOLD),
                ),
                Span::styled(format!("+{total_add}"), fg_style(p.verified, nc)),
                Span::styled(format!("/-{total_del}"), fg_style(p.failure, nc)),
            ],
            p,
            nc,
        ));
        lines.push(Line::from(Span::styled(
            format!("  {}", safe(&rev.authorship_note)),
            fg_style(p.muted, nc),
        )));
        lines.push(Line::from(""));

        lines.extend(section_header("Check comparisons", width, p, nc));
        for cmp in &rev.check_comparisons {
            let col = match cmp.status.as_str() {
                "recovered" | "unchanged_pass" => p.verified,
                "newly_failing" | "unchanged_fail" => p.failure,
                _ => p.primary,
            };
            lines.push(Line::from(vec![
                Span::styled("  ", Style::default()),
                pill_span(
                    &cmp.status.replace('_', " ").to_ascii_uppercase(),
                    p.bg,
                    col,
                    nc,
                ),
                Span::styled(
                    format!("  {}  ", safe(&cmp.check_name)),
                    fg_style(p.highlight, nc).add_modifier(Modifier::BOLD),
                ),
                Span::styled(safe(&cmp.note), fg_style(p.muted, nc)),
            ]));
        }
        lines.push(Line::from(""));

        lines.extend(section_header(
            &format!("Observed file deltas ({})", rev.changed_files.len()),
            width,
            p,
            nc,
        ));
        for d in &rev.changed_files {
            let col = match d.kind.as_str() {
                "added" => p.verified,
                "removed" => p.failure,
                _ => p.primary,
            };
            lines.push(Line::from(vec![
                Span::styled("  ", Style::default()),
                pill_span(&d.kind.to_ascii_uppercase(), p.bg, col, nc),
                Span::styled(format!("  {}  ", safe(&d.path)), fg_style(p.text, nc)),
                Span::styled(format!("+{}", d.lines_added), fg_style(p.verified, nc)),
                Span::styled(format!("/-{}", d.lines_removed), fg_style(p.failure, nc)),
            ]));
        }
    } else {
        lines.push(Line::from(Span::styled(
            "No session review available yet. Press [d] on Overview for the 1-min demo.",
            fg_style(p.muted, nc),
        )));
    }
}

fn build_recovery_lines(
    lines: &mut Vec<Line<'static>>,
    state: &AppState,
    p: &ScenePalette,
    nc: bool,
    width: usize,
) {
    lines.push(card_row(
        p.verified,
        vec![
            pill_span("SAFE PREVIEW", p.bg, p.verified, nc),
            Span::styled(
                "  Direct overwrite is disabled in v0.1.",
                fg_style(p.highlight, nc).add_modifier(Modifier::BOLD),
            ),
        ],
        p,
        nc,
    ));
    lines.push(Line::from(""));
    if state.data.recovery_items.is_empty() {
        lines.push(Line::from(Span::styled(
            "No inverse patch delta between checkpoints.",
            fg_style(p.muted, nc),
        )));
        return;
    }
    for item in &state.data.recovery_items {
        let is_clean = item.status == "clean";
        let col = if is_clean { p.verified } else { p.failure };
        lines.extend(section_header(&safe(&item.path), width, p, nc));
        lines.push(Line::from(vec![
            Span::styled("  ", Style::default()),
            pill_span(if is_clean { "CLEAN" } else { "CONFLICT" }, p.bg, col, nc),
            Span::styled(
                format!(
                    "  {}",
                    if is_clean {
                        "Matches snapshot — safe to export as patch"
                    } else {
                        "Live file drifted since snapshot"
                    }
                ),
                fg_style(if is_clean { p.muted } else { p.failure }, nc),
            ),
        ]));
        if let Some(reason) = &item.conflict_reason {
            lines.push(Line::from(Span::styled(
                format!("  ⚠ {}", safe(reason)),
                fg_style(p.failure, nc),
            )));
        }
        for pline in item.patch_text.lines() {
            let lcol = if pline.starts_with('+') && !pline.starts_with("+++") {
                p.verified
            } else if pline.starts_with('-') && !pline.starts_with("---") {
                p.failure
            } else if pline.starts_with("@@") {
                p.primary
            } else {
                p.muted
            };
            lines.push(Line::from(Span::styled(
                format!("  {}", safe(pline)),
                fg_style(lcol, nc),
            )));
        }
        lines.push(Line::from(""));
    }
    lines.push(Line::from(vec![
        Span::styled(
            "▸ CLI  ",
            fg_style(p.primary, nc).add_modifier(Modifier::BOLD),
        ),
        Span::styled(
            "aftermath recover --export-patch undo.patch",
            fg_style(p.highlight, nc),
        ),
    ]));
}

fn build_export_lines(
    lines: &mut Vec<Line<'static>>,
    state: &AppState,
    p: &ScenePalette,
    nc: bool,
    width: usize,
) {
    lines.push(card_row(
        p.primary,
        vec![
            pill_span("SANITISED", p.bg, p.primary, nc),
            Span::styled(
                "  Source contents & secrets omitted by default.",
                fg_style(p.highlight, nc).add_modifier(Modifier::BOLD),
            ),
        ],
        p,
        nc,
    ));
    lines.push(Line::from(""));
    let mut in_code = false;
    for raw_line in state.data.export_markdown.lines() {
        let l = safe(raw_line);
        if l.starts_with("```") {
            in_code = !in_code;
            lines.push(Line::from(Span::styled(
                format!("  {}", "─".repeat(width.saturating_sub(4).max(8))),
                fg_style(p.border, nc),
            )));
            continue;
        }
        if in_code {
            lines.push(card_row(
                p.primary,
                vec![Span::styled(format!("  {l}"), fg_style(p.highlight, nc))],
                p,
                nc,
            ));
        } else if let Some(h) = l.strip_prefix("# ") {
            lines.push(Line::from(Span::styled(
                h.to_string(),
                fg_style(p.highlight, nc).add_modifier(Modifier::BOLD),
            )));
            lines.push(Line::from(Span::styled(
                "═".repeat(width.saturating_sub(2).max(8)),
                fg_style(p.primary, nc),
            )));
        } else if let Some(h) = l.strip_prefix("## ") {
            lines.push(Line::from(Span::styled(
                h.to_string(),
                fg_style(p.primary, nc).add_modifier(Modifier::BOLD),
            )));
        } else if let Some(item) = l.strip_prefix("- ") {
            if let Some((k, v)) = item.split_once(": ") {
                lines.push(Line::from(vec![
                    Span::styled("  • ", fg_style(p.primary, nc)),
                    Span::styled(format!("{k:<18}"), fg_style(p.muted, nc)),
                    Span::styled(v.replace('`', "").replace("**", ""), fg_style(p.text, nc)),
                ]));
            } else {
                lines.push(Line::from(vec![
                    Span::styled("  • ", fg_style(p.primary, nc)),
                    Span::styled(item.to_string(), fg_style(p.text, nc)),
                ]));
            }
        } else if l.starts_with('_') && l.ends_with('_') {
            lines.push(Line::from(Span::styled(
                l.trim_matches('_').to_string(),
                fg_style(p.muted, nc),
            )));
        } else {
            lines.push(Line::from(Span::styled(l, fg_style(p.text, nc))));
        }
    }
    lines.push(Line::from(""));
    lines.push(Line::from(vec![
        Span::styled(
            "▸ CLI  ",
            fg_style(p.primary, nc).add_modifier(Modifier::BOLD),
        ),
        Span::styled(
            "aftermath export --format markdown  |  --format json",
            fg_style(p.highlight, nc),
        ),
    ]));
}

fn draw_footer(frame: &mut Frame<'_>, area: Rect, state: &AppState) {
    let p = &theme_definition(state.active_theme_id()).palette;
    let nc = state.no_color;
    // Active toast or demo progress always gets full-width footer visibility (never clipped at 80 cols).
    if let Some((toast, _)) = &state.toast {
        let style = if nc {
            Style::default().add_modifier(Modifier::REVERSED | Modifier::BOLD)
        } else {
            Style::default()
                .fg(to_color(p.bg, false))
                .bg(to_color(p.verified, false))
                .add_modifier(Modifier::BOLD)
        };
        frame.render_widget(
            Paragraph::new(Line::from(Span::styled(
                format!(" {} ", safe(toast)),
                style,
            )))
            .style(base_style(p.bg, p.verified, nc)),
            area,
        );
        return;
    }
    if let Some(demo) = &state.active_demo {
        frame.render_widget(
            Paragraph::new(Line::from(Span::styled(
                format!(" {}  [Esc] Cancel ", safe(&demo.status_line)),
                fg_style(p.primary, nc).add_modifier(Modifier::BOLD),
            )))
            .style(base_style(p.text, p.surface, nc)),
            area,
        );
        return;
    }
    let spans = if area.width < 88 {
        if state.view == AppView::Overview {
            vec![
                Span::styled(" [↑↓]", fg_style(p.primary, nc)),
                Span::styled(" Move ", fg_style(p.muted, nc)),
                Span::styled("[↵]", fg_style(p.primary, nc)),
                Span::styled(" Open ", fg_style(p.muted, nc)),
                Span::styled("[d]", fg_style(p.primary, nc)),
                Span::styled(" Demo ", fg_style(p.muted, nc)),
                Span::styled("[1-0]", fg_style(p.primary, nc)),
                Span::styled(" Theme ", fg_style(p.muted, nc)),
                Span::styled("[R]", fg_style(p.primary, nc)),
                Span::styled(" Splash ", fg_style(p.muted, nc)),
                Span::styled("[?]", fg_style(p.primary, nc)),
                Span::styled(" Help ", fg_style(p.muted, nc)),
                Span::styled("[q]", fg_style(p.primary, nc)),
                Span::styled(" Quit", fg_style(p.muted, nc)),
            ]
        } else {
            vec![
                Span::styled(" [Esc]", fg_style(p.primary, nc)),
                Span::styled(" Back ", fg_style(p.muted, nc)),
                Span::styled("[↑↓]", fg_style(p.primary, nc)),
                Span::styled(" Scroll ", fg_style(p.muted, nc)),
                Span::styled("[Tab]", fg_style(p.primary, nc)),
                Span::styled(" Pane ", fg_style(p.muted, nc)),
                Span::styled("[1-0]", fg_style(p.primary, nc)),
                Span::styled(" Theme ", fg_style(p.muted, nc)),
                Span::styled("[i]", fg_style(p.primary, nc)),
                Span::styled(" Isolate ", fg_style(p.muted, nc)),
                Span::styled("[q]", fg_style(p.primary, nc)),
                Span::styled(" Quit", fg_style(p.muted, nc)),
            ]
        }
    } else if state.view == AppView::Overview {
        vec![
            Span::styled(" [↑/↓]", fg_style(p.primary, nc)),
            Span::styled(" Move  ", fg_style(p.muted, nc)),
            Span::styled("[↵]", fg_style(p.primary, nc)),
            Span::styled(" Open  ", fg_style(p.muted, nc)),
            Span::styled("[d]", fg_style(p.primary, nc)),
            Span::styled(" Demo  ", fg_style(p.muted, nc)),
            Span::styled("[1-0]", fg_style(p.primary, nc)),
            Span::styled(" Theme  ", fg_style(p.muted, nc)),
            Span::styled("[R]", fg_style(p.primary, nc)),
            Span::styled(" Splash  ", fg_style(p.muted, nc)),
            Span::styled("[?]", fg_style(p.primary, nc)),
            Span::styled(" Guide  ", fg_style(p.muted, nc)),
            Span::styled("[q]", fg_style(p.primary, nc)),
            Span::styled(" Quit", fg_style(p.muted, nc)),
        ]
    } else {
        vec![
            Span::styled(" [Esc]", fg_style(p.primary, nc)),
            Span::styled(" Back  ", fg_style(p.muted, nc)),
            Span::styled("[Tab]", fg_style(p.primary, nc)),
            Span::styled(" Switch pane  ", fg_style(p.muted, nc)),
            Span::styled("[1-0]", fg_style(p.primary, nc)),
            Span::styled(" Theme  ", fg_style(p.muted, nc)),
            Span::styled("[i]", fg_style(p.primary, nc)),
            Span::styled(" Find culprit  ", fg_style(p.muted, nc)),
            Span::styled("[?]", fg_style(p.primary, nc)),
            Span::styled(" Guide  ", fg_style(p.muted, nc)),
            Span::styled("[q]", fg_style(p.primary, nc)),
            Span::styled(" Quit", fg_style(p.muted, nc)),
        ]
    };
    frame.render_widget(
        Paragraph::new(Line::from(spans)).style(base_style(p.muted, p.surface, nc)),
        area,
    );
}

fn centered_rect(percent_x: u16, percent_y: u16, r: Rect) -> Rect {
    let vert = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Percentage((100 - percent_y) / 2),
            Constraint::Percentage(percent_y),
            Constraint::Percentage((100 - percent_y) / 2),
        ])
        .split(r);
    Layout::default()
        .direction(Direction::Horizontal)
        .constraints([
            Constraint::Percentage((100 - percent_x) / 2),
            Constraint::Percentage(percent_x),
            Constraint::Percentage((100 - percent_x) / 2),
        ])
        .split(vert[1])[1]
}

fn draw_theme_picker(frame: &mut Frame<'_>, area: Rect, state: &AppState) {
    let preview_id = state.active_theme_id();
    let p = &theme_definition(preview_id).palette;
    let nc = state.no_color;
    let modal = if area.width >= 90 {
        Rect {
            x: area.x + area.width.saturating_sub(56),
            y: area.y + 2,
            width: 54.min(area.width),
            height: area.height.saturating_sub(4).max(16),
        }
    } else {
        centered_rect(94, 92, area)
    };
    frame.render_widget(Clear, modal);
    let compact = modal.height < 26;

    let block = Block::default()
        .title(Span::styled(
            " Theme & Appearance (live preview) ",
            fg_style(p.highlight, nc).add_modifier(Modifier::BOLD),
        ))
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(fg_style(p.primary, nc))
        .padding(if compact {
            Padding::new(1, 1, 0, 0)
        } else {
            Padding::new(2, 2, 1, 1)
        })
        .style(base_style(p.text, p.surface, nc));
    let inner = block.inner(modal);
    frame.render_widget(block, modal);

    let mut lines = Vec::new();
    if let Some(job) = &state.active_job {
        lines.push(Line::from(Span::styled(
            format!("Active job preserved: {}", safe(&job.status_line)),
            fg_style(p.verified, nc),
        )));
    }
    lines.push(Line::from(vec![
        Span::styled("Filter  ", fg_style(p.muted, nc)),
        Span::styled(
            format!("{}▏", safe(&state.picker.query)),
            fg_style(p.highlight, nc),
        ),
    ]));
    lines.push(Line::from(Span::styled(
        "─".repeat(inner.width as usize),
        fg_style(p.border, nc),
    )));

    let filtered = state.picker.filtered_themes();
    for (idx, tid) in filtered.iter().enumerate() {
        let def = theme_definition(*tid);
        let sel = idx == state.picker.cursor;
        let is_saved = state.picker.saved_config.theme == tid.as_str();
        let row_bg = if sel && !nc {
            to_color(p.surface_elevated, false)
        } else {
            to_color(p.surface, nc)
        };
        let saved_mark = if is_saved { "  ✓ Saved" } else { "" };
        lines.push(Line::from(vec![
            Span::styled(
                if sel { "▌ " } else { "  " },
                fg_style(def.palette.primary, nc).bg(row_bg),
            ),
            Span::styled(format!("{:02} ", idx + 1), fg_style(p.muted, nc).bg(row_bg)),
            Span::styled("██", fg_style(def.palette.primary, nc).bg(row_bg)),
            Span::styled("▓", fg_style(def.palette.secondary, nc).bg(row_bg)),
            Span::styled(
                format!("  {}", def.name),
                fg_style(if sel { def.palette.highlight } else { p.text }, nc)
                    .bg(row_bg)
                    .add_modifier(if sel {
                        Modifier::BOLD
                    } else {
                        Modifier::empty()
                    }),
            ),
            Span::styled(saved_mark, fg_style(p.verified, nc).bg(row_bg)),
        ]));
        if sel && !compact {
            lines.push(Line::from(Span::styled(
                format!("      {}", def.tagline),
                fg_style(p.muted, nc).bg(row_bg),
            )));
        }
    }

    if !compact {
        lines.push(Line::from(""));
    }
    let cfg = &state.picker.preview_config;
    lines.push(Line::from(Span::styled(
        format!(
            "[Ctrl+M] Motion:{}  [Ctrl+G] Glyphs:{}",
            cfg.motion.as_str(),
            cfg.glyphs.as_str()
        ),
        fg_style(p.text, nc),
    )));
    lines.push(Line::from(Span::styled(
        format!(
            "[Ctrl+H] Contrast:{}  [Ctrl+V] Art:{}  [Ctrl+R] Splash",
            if cfg.high_contrast { "high" } else { "std" },
            if cfg.art { "on" } else { "off" }
        ),
        fg_style(p.text, nc),
    )));
    if state.picker.show_toml {
        lines.push(Line::from(""));
        for l in render_appearance_toml(cfg).lines() {
            lines.push(Line::from(Span::styled(
                l.to_string(),
                fg_style(p.muted, nc),
            )));
        }
    }
    if !compact {
        lines.push(Line::from(""));
    }
    lines.push(Line::from(Span::styled(
        "↑/↓ j/k Preview · Enter Save · Esc Cancel · Ctrl+O TOML",
        fg_style(p.muted, nc),
    )));

    frame.render_widget(Paragraph::new(lines).wrap(Wrap { trim: true }), inner);
}

fn draw_command_palette(frame: &mut Frame<'_>, area: Rect, state: &AppState) {
    let p = &theme_definition(state.active_theme_id()).palette;
    let nc = state.no_color;
    let modal = centered_rect(64, 60, area);
    frame.render_widget(Clear, modal);
    let block = Block::default()
        .title(" Command Palette (Ctrl+P) ")
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(fg_style(p.primary, nc))
        .padding(Padding::new(2, 2, 1, 1))
        .style(base_style(p.text, p.surface, nc));
    let inner = block.inner(modal);
    frame.render_widget(block, modal);

    let q = state.palette.query.trim().to_ascii_lowercase();
    let mut lines = vec![
        Line::from(format!("> {}▏", safe(&state.palette.query))),
        Line::from(Span::styled(
            "─".repeat(inner.width as usize),
            fg_style(p.border, nc),
        )),
    ];
    for (idx, (_, label)) in PALETTE_COMMANDS
        .iter()
        .filter(|(id, label)| {
            q.is_empty() || id.contains(&q) || label.to_ascii_lowercase().contains(&q)
        })
        .enumerate()
    {
        let sel = idx == state.palette.cursor;
        let row_bg = if sel && !nc {
            to_color(p.surface_elevated, false)
        } else {
            to_color(p.surface, nc)
        };
        lines.push(Line::from(Span::styled(
            format!("{}{}", if sel { "▌ " } else { "  " }, label),
            fg_style(if sel { p.highlight } else { p.text }, nc)
                .bg(row_bg)
                .add_modifier(if sel {
                    Modifier::BOLD
                } else {
                    Modifier::empty()
                }),
        )));
    }
    frame.render_widget(Paragraph::new(lines), inner);
}

fn draw_help_modal(frame: &mut Frame<'_>, area: Rect, state: &AppState) {
    let p = &theme_definition(state.active_theme_id()).palette;
    let nc = state.no_color;
    let modal = centered_rect(72, 68, area);
    frame.render_widget(Clear, modal);
    let block = Block::default()
        .title(" Guide · Keys & CLI Quick Reference ")
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(fg_style(p.primary, nc))
        .padding(Padding::new(2, 2, 1, 1))
        .style(base_style(p.text, p.surface, nc));
    let inner = block.inner(modal);
    frame.render_widget(block, modal);
    let lines = vec![
        Line::from(Span::styled(
            "1. Workflow",
            fg_style(p.primary, nc).add_modifier(Modifier::BOLD),
        )),
        Line::from("  [d] Load safe 1-min demo bug     [i] Isolate culprit in Docker"),
        Line::from("  [e] Preview clean report         [↑/↓] Scroll long screens"),
        Line::from("  [/] Search past incidents        [Ctrl+P] Command palette"),
        Line::from(""),
        Line::from(Span::styled(
            "2. Live Theme Canvas (left side)",
            fg_style(p.primary, nc).add_modifier(Modifier::BOLD),
        )),
        Line::from("  1-9, 0 / [ ] / click pills       Switch all 10 live themes"),
        Line::from("  Drag or scroll on artwork        Scrub time backward/forward"),
        Line::from("  Space · s · R · t · a · p        Pulse · Save · Splash · Picker"),
        Line::from(""),
        Line::from(Span::styled(
            "3. CLI Commands",
            fg_style(p.primary, nc).add_modifier(Modifier::BOLD),
        )),
        Line::from("  aftermath init | start | run | checkpoint | stop"),
        Line::from("  aftermath timeline | investigate | isolate | verify | export"),
        Line::from("  aftermath review | recall <q> | recover | forget <id>"),
        Line::from(""),
        Line::from(Span::styled(
            "Press [Esc] or [?] to close.",
            fg_style(p.verified, nc),
        )),
    ];
    frame.render_widget(Paragraph::new(lines).wrap(Wrap { trim: true }), inner);
}

fn draw_diff_modal(frame: &mut Frame<'_>, area: Rect, state: &AppState) {
    let p = &theme_definition(state.active_theme_id()).palette;
    let nc = state.no_color;
    let modal = centered_rect(86, 80, area);
    frame.render_widget(Clear, modal);
    let block = Block::default()
        .title(" Checkpoint Diff (Read-Only · art hidden) ")
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(fg_style(p.primary, nc))
        .padding(Padding::new(2, 2, 1, 1))
        .style(base_style(p.text, p.surface, nc));
    let inner = block.inner(modal);
    frame.render_widget(block, modal);

    let mut lines = Vec::new();
    if state.data.diffs.is_empty() {
        lines.push(Line::from(Span::styled(
            "No file delta between recorded checkpoints.",
            fg_style(p.muted, nc),
        )));
    } else {
        for d in &state.data.diffs {
            let col = match d.kind.as_str() {
                "added" => p.verified,
                "removed" => p.failure,
                _ => p.primary,
            };
            lines.push(Line::from(vec![
                pill_span(&d.kind.to_ascii_uppercase(), p.bg, col, nc),
                Span::styled(
                    format!("  {}  ", safe(&d.path)),
                    fg_style(p.highlight, nc).add_modifier(Modifier::BOLD),
                ),
                Span::styled(format!("+{}", d.lines_added), fg_style(p.verified, nc)),
                Span::styled(format!("/-{}", d.lines_removed), fg_style(p.failure, nc)),
            ]));
            for l in d.before.lines() {
                lines.push(Line::from(Span::styled(
                    format!("  - {}", safe(l)),
                    fg_style(p.failure, nc),
                )));
            }
            for l in d.after.lines() {
                lines.push(Line::from(Span::styled(
                    format!("  + {}", safe(l)),
                    fg_style(p.verified, nc),
                )));
            }
            lines.push(Line::from(""));
        }
    }
    lines.push(Line::from(Span::styled(
        "Press [Esc] or [Enter] to close.",
        fg_style(p.muted, nc),
    )));
    frame.render_widget(Paragraph::new(lines).wrap(Wrap { trim: false }), inner);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{AppDirs, AppearanceConfig};
    use crate::ui::state::LoadedWorkspaceData;
    use crossterm::event::{KeyCode, KeyEvent};
    use ratatui::backend::TestBackend;
    use ratatui::Terminal;
    use tempfile::tempdir;

    #[test]
    fn renders_all_ten_themes_at_documented_sizes_without_panicking() {
        let tmp = tempdir().unwrap();
        let dirs = AppDirs::from_root(tmp.path());
        for (w, h) in [
            (136u16, 42u16),
            (80u16, 24u16),
            (56u16, 20u16),
            (40u16, 15u16),
        ] {
            for id in ThemeId::ALL {
                let cfg = AppearanceConfig {
                    theme: id.as_str().to_string(),
                    ..Default::default()
                };
                let state = AppState::new(
                    dirs.clone(),
                    cfg,
                    None,
                    None,
                    false,
                    AppView::Overview,
                    false,
                    LoadedWorkspaceData::default(),
                );
                let backend = TestBackend::new(w, h);
                let mut term = Terminal::new(backend).unwrap();
                term.draw(|f| draw_frame(f, &state, Instant::now()))
                    .unwrap();
            }
        }
    }

    #[test]
    fn theme_picker_preserves_active_job_and_cancel_restores_theme() {
        let tmp = tempdir().unwrap();
        let dirs = AppDirs::from_root(tmp.path());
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
        state.splash_started_at = Some(Instant::now());
        state.handle_key(KeyEvent::from(KeyCode::Enter));
        assert!(state.splash_started_at.is_none());
        assert_eq!(state.view, AppView::Overview);

        state.open_theme_picker();
        state.handle_key(KeyEvent::from(KeyCode::Down));
        assert_eq!(state.active_theme_id(), ThemeId::Supernova);
        state.handle_key(KeyEvent::from(KeyCode::Esc));
        assert_eq!(state.active_theme_id(), ThemeId::EventHorizon);
    }

    #[test]
    fn no_color_mode_and_picker_overlay_render_cleanly() {
        let tmp = tempdir().unwrap();
        let dirs = AppDirs::from_root(tmp.path());
        let mut state = AppState::new(
            dirs,
            AppearanceConfig::default(),
            None,
            None,
            true,
            AppView::Overview,
            false,
            LoadedWorkspaceData::default(),
        );
        state.open_theme_picker();
        let backend = TestBackend::new(136, 42);
        let mut term = Terminal::new(backend).unwrap();
        term.draw(|f| draw_frame(f, &state, Instant::now()))
            .unwrap();
        let buf = term.backend().buffer();
        let joined: String = buf.content.iter().map(|c| c.symbol()).collect();
        assert!(joined.contains("Theme & Appearance"));
    }

    #[test]
    fn left_scene_stays_visible_and_interactive_beside_right_options() {
        use crossterm::event::{KeyModifiers, MouseButton, MouseEvent, MouseEventKind};

        let tmp = tempdir().unwrap();
        let dirs = AppDirs::from_root(tmp.path());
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
        // Even in compact 80x24 or 70x20 terminals, left live scene + right options both appear.
        let mut term = Terminal::new(TestBackend::new(80, 24)).unwrap();
        term.draw(|f| draw_frame(f, &state, Instant::now()))
            .unwrap();
        let hits = state.hits.borrow().clone();
        assert!(hits.art_canvas.width > 10 && hits.art_canvas.height > 8);
        assert_eq!(hits.swatches.len(), 10);

        // Direct key `9` jumps straight to Butterfly without opening a modal.
        state.handle_key(KeyEvent::from(KeyCode::Char('9')));
        assert_eq!(state.active_theme_id(), ThemeId::Butterfly);
        assert!(state.is_theme_unsaved());
        // `]` cycles to Nebula, `[` back to Butterfly.
        state.handle_key(KeyEvent::from(KeyCode::Char(']')));
        assert_eq!(state.active_theme_id(), ThemeId::Nebula);
        state.handle_key(KeyEvent::from(KeyCode::Char('[')));
        assert_eq!(state.active_theme_id(), ThemeId::Butterfly);

        // Space triggers non-verifying interactive pulse.
        state.handle_key(KeyEvent::from(KeyCode::Char(' ')));
        assert!(state.scene_signals(Instant::now()).pulse > 0.0);

        // Clicking swatch #6 switches straight to Hourglass.
        let (r6, tid6) = hits.swatches[5];
        assert_eq!(tid6, ThemeId::Hourglass);
        assert!(state.handle_mouse(MouseEvent {
            kind: MouseEventKind::Down(MouseButton::Left),
            column: r6.x,
            row: r6.y,
            modifiers: KeyModifiers::NONE,
        }));
        assert_eq!(state.active_theme_id(), ThemeId::Hourglass);

        // Clicking right menu row #2 (Timeline) opens Timeline view directly.
        let (mr, idx) = hits.menu_rows[2];
        assert_eq!(idx, 2);
        assert!(state.handle_mouse(MouseEvent {
            kind: MouseEventKind::Down(MouseButton::Left),
            column: mr.x + 1,
            row: mr.y,
            modifiers: KeyModifiers::NONE,
        }));
        assert_eq!(state.view, AppView::Timeline);
    }

    #[test]
    fn windows_key_release_and_repeat_do_not_double_fire() {
        use crossterm::event::{KeyEventKind, KeyEventState, KeyModifiers};

        let press_and_release = |code: KeyCode| {
            [
                KeyEvent {
                    code,
                    modifiers: KeyModifiers::NONE,
                    kind: KeyEventKind::Press,
                    state: KeyEventState::NONE,
                },
                KeyEvent {
                    code,
                    modifiers: KeyModifiers::NONE,
                    kind: KeyEventKind::Release,
                    state: KeyEventState::NONE,
                },
            ]
        };

        let tmp = tempdir().unwrap();
        let dirs = AppDirs::from_root(tmp.path());
        let mut state = AppState::new(
            dirs,
            AppearanceConfig::default(),
            None,
            None,
            false,
            AppView::Overview,
            true,
            LoadedWorkspaceData::default(),
        );
        // Enter on splash (Press + Release) skips splash and stays on Overview.
        for ev in press_and_release(KeyCode::Enter) {
            state.handle_key(ev);
        }
        assert!(state.splash_started_at.is_none());
        assert_eq!(state.view, AppView::Overview);

        // Shift+R (Press + Release) replays splash without immediately dismissing it.
        for ev in press_and_release(KeyCode::Char('R')) {
            state.handle_key(ev);
        }
        assert!(state.splash_started_at.is_some());
        state.handle_key(KeyEvent::from(KeyCode::Esc));
        assert!(state.splash_started_at.is_none());

        // Down moves exactly 1 item; p pauses once; ] cycles exactly 1 theme.
        for ev in press_and_release(KeyCode::Down) {
            state.handle_key(ev);
        }
        assert_eq!(state.menu_idx, 1);

        for ev in press_and_release(KeyCode::Char('p')) {
            state.handle_key(ev);
        }
        assert!(state.paused);

        for ev in press_and_release(KeyCode::Char(']')) {
            state.handle_key(ev);
        }
        assert_eq!(state.active_theme_id(), ThemeId::Supernova);

        // Repeat on toggle 'p' must NOT flip paused state back.
        state.handle_key(KeyEvent {
            code: KeyCode::Char('p'),
            modifiers: KeyModifiers::NONE,
            kind: KeyEventKind::Repeat,
            state: KeyEventState::NONE,
        });
        assert!(state.paused);

        // 'a' enters ambient once; 't' opens picker once.
        for ev in press_and_release(KeyCode::Char('a')) {
            state.handle_key(ev);
        }
        assert!(state.ambient_mode);
        for ev in press_and_release(KeyCode::Char('a')) {
            state.handle_key(ev);
        }
        assert!(!state.ambient_mode);
    }

    #[test]
    fn compact_overview_shows_all_six_rows_and_matches_card_action() {
        let tmp = tempdir().unwrap();
        let dirs = AppDirs::from_root(tmp.path());
        let mut data = LoadedWorkspaceData::default();
        let s = crate::store::SessionRecord {
            id: "s-1".into(),
            root_id: "r-1".into(),
            root_path: tmp.path().to_string_lossy().into_owned(),
            project_alias: "demo".into(),
            label: "demo".into(),
            mode: "explicit".into(),
            state: "STOPPED".into(),
            started_at: "2026-01-01T00:00:00Z".into(),
            stopped_at: Some("2026-01-01T00:01:00Z".into()),
            include_patterns: vec![],
            exclude_patterns: vec![],
            max_file_kib: 256,
            max_session_mib: 64,
            retention_days: 14,
            config_digest: "d".into(),
            bytes_used: 0,
        };
        data.session = Some(s);
        data.runs = vec![
            crate::store::RunRecord {
                id: "r1".into(),
                session_id: "s-1".into(),
                checkpoint_id: "c1".into(),
                seq: 1,
                time: "2026-01-01T00:00:10Z".into(),
                check_name: "itinerary".into(),
                check_digest: "d".into(),
                image_id: "sha256:x".into(),
                verdict: "fail".into(),
                exit_code: 1,
                duration_ms: 10,
                signature: Some("CACHE_MISS".into()),
                summary: "fail".into(),
            },
            crate::store::RunRecord {
                id: "r2".into(),
                session_id: "s-1".into(),
                checkpoint_id: "c2".into(),
                seq: 2,
                time: "2026-01-01T00:00:20Z".into(),
                check_name: "itinerary".into(),
                check_digest: "d".into(),
                image_id: "sha256:x".into(),
                verdict: "pass".into(),
                exit_code: 0,
                duration_ms: 10,
                signature: None,
                summary: "pass".into(),
            },
        ];
        let state = AppState::new(
            dirs,
            AppearanceConfig::default(),
            None,
            None,
            false,
            AppView::Overview,
            false,
            data,
        );
        let mut term = Terminal::new(TestBackend::new(80, 24)).unwrap();
        term.draw(|f| draw_frame(f, &state, Instant::now()))
            .unwrap();
        let hits = state.hits.borrow().clone();
        assert_eq!(hits.menu_rows.len(), 6);
        // Step 1 done, step 2 pending -> card button must open Isolate, NOT run demo!
        assert_eq!(hits.demo_action, DemoAction::OpenIsolate);
        let rendered: String = term
            .backend()
            .buffer()
            .content
            .iter()
            .map(|c| c.symbol())
            .collect();
        assert!(rendered.contains("Recovery"));
        assert!(rendered.contains("[i] Find culprit now"));
    }

    #[test]
    fn content_panel_scrolls_long_export_and_resets_on_view_switch() {
        let tmp = tempdir().unwrap();
        let dirs = AppDirs::from_root(tmp.path());
        let data = LoadedWorkspaceData {
            export_markdown: (0..40)
                .map(|i| format!("export-line-{i:02}"))
                .collect::<Vec<_>>()
                .join("\n"),
            ..Default::default()
        };
        let mut state = AppState::new(
            dirs,
            AppearanceConfig::default(),
            None,
            None,
            false,
            AppView::Export,
            false,
            data,
        );
        let mut term = Terminal::new(TestBackend::new(80, 24)).unwrap();
        term.draw(|f| draw_frame(f, &state, Instant::now()))
            .unwrap();
        assert!(state.last_max_scroll.get() > 10);
        state.handle_key(KeyEvent::from(KeyCode::PageDown));
        assert!(state.scroll_offset > 0);
        state.set_view(AppView::Overview);
        assert_eq!(state.scroll_offset, 0);
    }

    #[test]
    fn all_nine_content_views_render_clean_structured_cards() {
        let tmp = tempdir().unwrap();
        let dirs = AppDirs::from_root(tmp.path());
        let session = crate::store::SessionRecord {
            id: "s-20261228182352-aa13".into(),
            root_id: "r1".into(),
            root_path: tmp.path().to_string_lossy().into_owned(),
            project_alias: "itinerary-svc".into(),
            label: "demo".into(),
            mode: "explicit".into(),
            state: "STOPPED".into(),
            started_at: "2026-12-28T18:23:52Z".into(),
            stopped_at: Some("2026-12-28T18:25:23Z".into()),
            include_patterns: vec![],
            exclude_patterns: vec![],
            max_file_kib: 256,
            max_session_mib: 64,
            retention_days: 14,
            config_digest: "d".into(),
            bytes_used: 0,
        };
        let r1 = crate::store::RunRecord {
            id: "s-20261228182352-aa13-r01".into(),
            session_id: session.id.clone(),
            checkpoint_id: "s-20261228182352-aa13-c01".into(),
            seq: 1,
            time: "2026-12-28T18:24:00Z".into(),
            check_name: "itinerary".into(),
            check_digest: "d".into(),
            image_id: "sha256:abc".into(),
            verdict: "fail".into(),
            exit_code: 1,
            duration_ms: 410,
            signature: Some("CACHE_MISS".into()),
            summary: "Matched original failure".into(),
        };
        let r2 = crate::store::RunRecord {
            id: "s-20261228182352-aa13-r02".into(),
            session_id: session.id.clone(),
            checkpoint_id: "s-20261228182352-aa13-c02".into(),
            seq: 2,
            time: "2026-12-28T18:25:07Z".into(),
            check_name: "itinerary".into(),
            check_digest: "d".into(),
            image_id: "sha256:abc".into(),
            verdict: "pass".into(),
            exit_code: 0,
            duration_ms: 390,
            signature: None,
            summary: "Check exited 0".into(),
        };
        let pair = crate::incident::pair_incident(&[r1.clone(), r2.clone()], None, None, None);
        let data = LoadedWorkspaceData {
            session: Some(session.clone()),
            events: vec![crate::store::EventRecord {
                session_id: session.id.clone(),
                seq: 1,
                time: "2026-12-28T18:24:00Z".into(),
                kind: "check_run".into(),
                summary: "Run s-20261228182352-aa13-r01 itinerary fail".into(),
                checkpoint_id: Some("s-20261228182352-aa13-c01".into()),
                run_id: Some(r1.id.clone()),
                verdict: Some("fail".into()),
                detail: Some("CACHE_MISS".into()),
            }],
            checkpoints: vec![crate::store::CheckpointRecord {
                id: "s-20261228182352-aa13-c01".into(),
                session_id: session.id.clone(),
                seq: 1,
                label: "initial".into(),
                time: "2026-12-28T18:23:53Z".into(),
                manifest_digest: "m1".into(),
                completeness: "complete".into(),
                omitted_paths: vec![],
                runtime: crate::store::RuntimeFacts {
                    os: "windows".into(),
                    runner_mode: "docker-restricted".into(),
                    runner_image: "aftermath-fixture:local".into(),
                    image_id: "sha256:abc".into(),
                    cwd: ".".into(),
                    env_present: vec![],
                },
                bytes_used: 100,
            }],
            runs: vec![r1, r2],
            paired_incident: pair,
            isolation: Some(crate::reduce::IsolationResult {
                incident_id: "i-demo1234".into(),
                check_name: "itinerary".into(),
                from_checkpoint_id: "c01".into(),
                to_checkpoint_id: "c02".into(),
                image_id: "sha256:abc".into(),
                runner_mode: "docker-restricted".into(),
                evidence: crate::incident::EvidenceLabel::VerifiedForCheck,
                failure: crate::incident::FailureSignature {
                    exit: 1,
                    marker: "CACHE_MISS".into(),
                    summary: "CACHE_MISS".into(),
                },
                candidate_files: vec!["src/cache.rs".into()],
                best_tested_set: vec!["src/cache.rs".into()],
                discarded_files: vec!["src/routes.rs".into()],
                trials: vec![crate::reduce::TrialRecord {
                    id: 1,
                    phase: crate::reduce::TrialPhase::ControlFail,
                    applied_files: vec![],
                    removed_files: vec![],
                    outcome: crate::replay::TrialOutcome::MatchedFailure,
                    exit_code: Some(1),
                    marker: Some("CACHE_MISS".into()),
                    duration_ms: 420,
                    cached: false,
                    input_digest: "abc".into(),
                    container_id: None,
                    note: "matched".into(),
                }],
                trials_used: 11,
                trials_limit: 24,
                elapsed_ms: 420,
                time_limit_ms: 180000,
                controls: crate::export::ReportControls {
                    failing: "2/2 matched".into(),
                    passing: "2/2 passed".into(),
                    subset: "2/2 passed".into(),
                    empty: "2/2 matched".into(),
                },
                one_change_minimal: true,
                limits: vec!["Only itinerary replayed.".into()],
                reason: "src/cache.rs isolated cleanly.".into(),
                cancelled: false,
            }),
            recall_items: vec![crate::store::RecallRecord {
                id: "rc-1".into(),
                session_id: session.id.clone(),
                project_alias: "itinerary-svc".into(),
                date: "2026-12-28".into(),
                check_name: "itinerary".into(),
                error_marker: "CACHE_MISS".into(),
                runtime_summary: "windows".into(),
                evidence: "verified_for_check".into(),
                candidate_files: vec!["src/cache.rs".into()],
                context_summary: "Isolated key bug".into(),
            }],
            recovery_items: vec![crate::recover::RecoveryPatchItem {
                path: "src/cache.rs".into(),
                status: "clean".into(),
                base_digest: "b1".into(),
                target_digest: "t1".into(),
                live_digest: "t1".into(),
                conflict_reason: None,
                patch_text: "@@ -1 +1 @@\n-old\n+new".into(),
            }],
            review: Some(crate::review::SessionReview {
                session_id: session.id.clone(),
                from_checkpoint: Some("c01".into()),
                to_checkpoint: Some("c02".into()),
                authorship_note: "Observed deltas only.".into(),
                check_comparisons: vec![crate::review::CheckOutcomeComparison {
                    check_name: "itinerary".into(),
                    status: "recovered".into(),
                    earlier_verdict: Some("fail".into()),
                    latest_verdict: Some("pass".into()),
                    note: "fail -> pass".into(),
                }],
                changed_files: vec![crate::rank::FileDiffEntry {
                    path: "src/cache.rs".into(),
                    kind: "modified".into(),
                    before: "old".into(),
                    after: "new".into(),
                    lines_added: 1,
                    lines_removed: 1,
                }],
            }),
            export_markdown: "# AFTERMATH Incident Report\n\n- Evidence: **verified_for_check**\n\n```sh\naftermath verify i-demo1234\n```".into(),
            scope_included: vec!["src/cache.rs".into()],
            scope_omitted: vec![(".env".into(), "Sensitive path".into())],
            ..Default::default()
        };

        let views = [
            (AppView::Start, "Capture policy"),
            (AppView::Timeline, "Selected event"),
            (AppView::Investigate, "Ranked candidate files"),
            (AppView::Isolate, "Result files"),
            (AppView::Verify, "VERIFIED FOR CHECK"),
            (AppView::Recall, "Matches (1)"),
            (AppView::Review, "Check comparisons"),
            (AppView::Recovery, "SAFE PREVIEW"),
            (AppView::Export, "SANITISED"),
        ];
        for (v, expected) in views {
            let state = AppState::new(
                dirs.clone(),
                AppearanceConfig::default(),
                None,
                None,
                false,
                v,
                false,
                data.clone(),
            );
            let mut term = Terminal::new(TestBackend::new(136, 42)).unwrap();
            term.draw(|f| draw_frame(f, &state, Instant::now()))
                .unwrap();
            let rendered: String = term
                .backend()
                .buffer()
                .content
                .iter()
                .map(|c| c.symbol())
                .collect();
            assert!(
                rendered.contains(expected),
                "view {:?} missing `{expected}`",
                v
            );
        }
    }
}
