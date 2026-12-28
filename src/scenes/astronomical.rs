use std::f64::consts::PI;

use crate::scenes::braille::{DotBuffer, Rgb, Rng};
use crate::scenes::effects::{draw_signal_overlays, draw_stars, TILT_EH};
use crate::scenes::{ScenePalette, SceneSessionState, SceneSignals};

/// 1. EVENT HORIZON — Tilted lavender accretion disk, gravitational lensing, opaque dark core.
#[allow(clippy::too_many_arguments)]
pub fn draw_event_horizon(
    buf: &mut DotBuffer,
    cx: f64,
    cy: f64,
    r_core: f64,
    clock: f64,
    seed: u64,
    signals: &SceneSignals,
    p: &ScenePalette,
) {
    let cos_eh = TILT_EH.cos();
    let sin_eh = TILT_EH.sin();

    let (star_vis, gather, eff_clock) = if let Some(s) = signals.splash_progress {
        let sv = (s / 0.21).min(1.0);
        let g = if s < 0.21 {
            0.15
        } else if s < 0.46 {
            0.15 + ((s - 0.21) / 0.25) * 0.55
        } else if s < 0.67 {
            0.7 + ((s - 0.46) / 0.21) * 0.3
        } else {
            1.0
        };
        let ec = if (0.67..0.83).contains(&s) {
            clock - (s - 0.67) * 3.2
        } else {
            clock
        };
        (sv, g, ec)
    } else {
        (1.0, 1.0, clock)
    };

    draw_stars(
        buf,
        seed,
        eff_clock,
        115,
        p.muted,
        p.highlight,
        star_vis,
        0.06,
    );

    let mut rng = Rng::new(seed.wrapping_add(101));
    let bands = 4;
    let particles_per_band = 160;
    let speed_scale = match signals.session_state {
        SceneSessionState::Recording => 1.55,
        SceneSessionState::Replaying => 1.35,
        SceneSessionState::Idle => 0.85,
    };

    struct DiskPt {
        px: f64,
        py: f64,
        b: f64,
        color: Rgb,
    }
    let mut far_pts = Vec::with_capacity(bands * particles_per_band / 2);
    let mut near_pts = Vec::with_capacity(bands * particles_per_band / 2);

    for band in 0..bands {
        let band_frac = (band as f64) / ((bands - 1) as f64);
        for _ in 0..particles_per_band {
            let radial_jitter = rng.next_f64().powf(1.35);
            let r_norm = 1.22 + (2.75 - 1.22) * (0.68 * band_frac + 0.32 * radial_jitter);
            let radius = r_norm
                * r_core
                * if signals.splash_progress.is_some() {
                    1.55 - 0.55 * gather
                } else {
                    1.0
                };
            let phase = rng.next_f64() * PI * 2.0;
            let base_speed = (0.38 + rng.next_f64() * 0.12) * speed_scale;
            let angle = phase + eff_clock * base_speed * (r_core / radius.max(0.5)).powf(1.5) * 2.2;
            let lx = radius * angle.cos();
            let ly = 0.28 * radius * angle.sin();
            let rx = lx * cos_eh - ly * sin_eh;
            let ry = lx * sin_eh + ly * cos_eh;

            let is_far = angle.sin() < 0.0;
            let px = cx + rx;
            let mut py = cy + ry;
            if is_far {
                let horiz_ratio = lx.abs() / radius.max(1.0);
                let bend = (1.0 - horiz_ratio * 0.92).max(0.0);
                py -= bend * bend * r_core * 1.15 * gather;
            }

            let keep_mask = if signals.discarded_ratio > 0.0
                && rng.next_f64() < signals.discarded_ratio * 0.38
            {
                0.3
            } else {
                1.0
            };
            let inner_peak = 1.0 - ((r_norm - 1.22) / 1.55).min(1.0);
            let b = (0.3 + 0.7 * inner_peak) * keep_mask * (star_vis * 1.2).min(1.0);
            let color = if inner_peak > 0.72 {
                p.highlight
            } else if inner_peak > 0.35 {
                p.primary
            } else {
                p.secondary
            };

            let pt = DiskPt { px, py, b, color };
            if is_far {
                far_pts.push(pt);
            } else {
                near_pts.push(pt);
            }
        }
    }

    if gather > 0.35 {
        buf.draw_arc(
            cx,
            cy,
            r_core * 1.26,
            r_core * 1.18,
            PI * 1.08,
            PI * 1.92,
            0.48 * gather,
            p.primary,
            100,
            TILT_EH * 0.4,
        );
        buf.draw_arc(
            cx,
            cy,
            r_core * 1.18,
            r_core * 1.06,
            PI * 0.14,
            PI * 0.86,
            0.24 * gather,
            p.secondary,
            70,
            TILT_EH * 0.4,
        );
    }

    for pt in far_pts {
        buf.plot(pt.px, pt.py, pt.b * 0.78, pt.color);
    }
    buf.erase_ellipse(cx, cy, r_core * 0.98, r_core * 0.94);
    for pt in near_pts {
        buf.plot(pt.px, pt.py, pt.b, pt.color);
    }
    buf.draw_arc(
        cx,
        cy,
        r_core * 1.03,
        r_core * 0.99,
        0.0,
        PI * 2.0,
        0.88 * gather,
        p.highlight,
        130,
        0.0,
    );
    draw_signal_overlays(buf, cx, cy, r_core, signals, p.verified, p.failure);
}

/// 2. SUPERNOVA — Rose and amber star expelling an expanding shockwave shell.
#[allow(clippy::too_many_arguments)]
pub fn draw_supernova(
    buf: &mut DotBuffer,
    cx: f64,
    cy: f64,
    r_core: f64,
    clock: f64,
    seed: u64,
    signals: &SceneSignals,
    p: &ScenePalette,
) {
    draw_stars(buf, seed, clock, 90, p.muted, p.highlight, 1.0, 0.02);
    let mut rng = Rng::new(seed.wrapping_add(202));
    let shell_phase = (clock * 0.25).rem_euclid(1.0);
    let radius_scale = match signals.splash_progress {
        Some(s) => 0.2 + s * 1.5,
        None => 0.95 + shell_phase * 1.5,
    };

    for _ in 0..480 {
        let theta = rng.next_f64() * PI * 2.0;
        let band = 0.75 + rng.next_f64() * 0.45;
        let rad = r_core * radius_scale * band * (0.88 + 0.14 * (theta * 5.0 + clock * 0.6).sin());
        let px = cx + theta.cos() * rad;
        let py = cy + theta.sin() * rad * 0.88;
        let col = if band > 1.02 {
            p.primary
        } else if band > 0.88 {
            p.secondary
        } else {
            p.highlight
        };
        let b = (0.92 - (band - 0.96).abs() * 2.1).max(0.18);
        buf.plot(px, py, b, col);
    }

    let core_r = r_core
        * if signals.last_verdict == crate::scenes::LastVerdict::VerifiedPass {
            0.42
        } else {
            0.34
        };
    for _ in 0..120 {
        let a = rng.next_f64() * PI * 2.0;
        let rr = rng.next_f64() * core_r;
        buf.plot(
            cx + a.cos() * rr,
            cy + a.sin() * rr,
            1.0 - (rr / core_r) * 0.5,
            p.highlight,
        );
    }
    buf.draw_line(
        cx - core_r * 2.2,
        cy,
        cx + core_r * 2.2,
        cy,
        0.45,
        p.highlight,
        2,
    );
    buf.draw_line(
        cx,
        cy - core_r * 1.9,
        cx,
        cy + core_r * 1.9,
        0.45,
        p.highlight,
        2,
    );
    draw_signal_overlays(buf, cx, cy, r_core, signals, p.verified, p.failure);
}

/// 3. ANDROMEDA — Four indigo logarithmic spiral arms turning into view.
#[allow(clippy::too_many_arguments)]
pub fn draw_andromeda(
    buf: &mut DotBuffer,
    cx: f64,
    cy: f64,
    r_core: f64,
    clock: f64,
    seed: u64,
    signals: &SceneSignals,
    p: &ScenePalette,
) {
    let cos_eh = TILT_EH.cos();
    let sin_eh = TILT_EH.sin();
    draw_stars(buf, seed, clock, 100, p.muted, p.highlight, 1.0, 0.02);
    let mut rng = Rng::new(seed.wrapping_add(303));
    let twist = clock * 0.35;
    let open = signals.splash_progress.map_or(1.0, |s| 0.15 + s * 0.85);

    for arm in 0..4 {
        let base_angle = (arm as f64) * PI / 2.0;
        for i in 0..170 {
            let t = (i as f64 / 170.0) * open;
            let spread = (rng.next_f64() - 0.5) * 0.35 * (0.3 + t);
            let theta = base_angle + twist + t * 3.8 + spread;
            let rad = r_core * (0.25 + t * 2.55);
            let lx = theta.cos() * rad;
            let ly = theta.sin() * rad * 0.52;
            let px = cx + lx * cos_eh - ly * sin_eh;
            let py = cy + lx * sin_eh + ly * cos_eh;
            let col = if t < 0.25 {
                p.highlight
            } else if t < 0.65 {
                p.primary
            } else {
                p.secondary
            };
            buf.plot(
                px,
                py,
                (1.0 - t * 0.65) * (0.55 + rng.next_f64() * 0.45),
                col,
            );
        }
    }
    buf.draw_arc(
        cx,
        cy,
        r_core * 0.35,
        r_core * 0.25,
        0.0,
        PI * 2.0,
        0.9,
        p.highlight,
        48,
        0.0,
    );
    draw_signal_overlays(buf, cx, cy, r_core, signals, p.verified, p.failure);
}

/// 4. ECLIPSE — Dark disc crossing a pearl sun with radiant corona.
#[allow(clippy::too_many_arguments)]
pub fn draw_eclipse(
    buf: &mut DotBuffer,
    cx: f64,
    cy: f64,
    r_core: f64,
    clock: f64,
    seed: u64,
    signals: &SceneSignals,
    p: &ScenePalette,
) {
    draw_stars(buf, seed, clock, 75, p.muted, p.highlight, 1.0, 0.01);
    let sun_r = r_core * 1.18;

    for i in 0..64 {
        let a = (i as f64 / 64.0) * PI * 2.0 + clock * 0.06;
        let len = sun_r * (1.15 + 0.55 * (0.5 + 0.5 * ((i as f64) * 3.7 + clock * 0.4).sin()));
        let col = if i % 2 == 0 { p.primary } else { p.secondary };
        let dash = if i % 4 == 0 { 0 } else { 3 };
        let b = 0.32 + 0.25 * if i % 3 == 0 { 1.0 } else { 0.4 };
        buf.draw_line(
            cx + a.cos() * sun_r * 0.95,
            cy + a.sin() * sun_r * 0.95,
            cx + a.cos() * len,
            cy + a.sin() * len,
            b,
            col,
            dash,
        );
    }

    buf.draw_arc(
        cx,
        cy,
        sun_r,
        sun_r,
        0.0,
        PI * 2.0,
        0.95,
        p.highlight,
        160,
        0.0,
    );
    buf.draw_arc(
        cx,
        cy,
        sun_r * 1.07,
        sun_r * 1.07,
        0.0,
        PI * 2.0,
        0.55,
        p.primary,
        140,
        0.0,
    );

    let offset = match signals.splash_progress {
        Some(s) => (1.0 - s) * sun_r * 1.6,
        None => (signals.scrub_progress - 0.5) * sun_r * 0.65,
    };
    buf.erase_ellipse(cx + offset, cy, sun_r * 0.94, sun_r * 0.94);
    buf.draw_arc(
        cx + offset,
        cy,
        sun_r * 0.95,
        sun_r * 0.95,
        0.0,
        PI * 2.0,
        0.35,
        p.secondary,
        120,
        0.0,
    );

    let flare = -PI * 0.25 + clock * 0.1;
    buf.plot_glow(
        cx + flare.cos() * sun_r,
        cy + flare.sin() * sun_r,
        1.0,
        p.highlight,
    );
    draw_signal_overlays(buf, cx, cy, r_core, signals, p.verified, p.failure);
}

/// 5. SINGULARITY — Silver orbital geometry and inscribed rotating polyhedral lines.
#[allow(clippy::too_many_arguments)]
pub fn draw_singularity(
    buf: &mut DotBuffer,
    cx: f64,
    cy: f64,
    r_core: f64,
    clock: f64,
    seed: u64,
    signals: &SceneSignals,
    p: &ScenePalette,
) {
    draw_stars(buf, seed, clock, 60, p.muted, p.highlight, 0.85, 0.01);
    let progress = signals.splash_progress.unwrap_or(1.0);

    for i in 0..4 {
        let tilt = clock * (0.14 + (i as f64) * 0.05) + (i as f64) * PI / 4.0;
        let rx = r_core * (1.1 + (i as f64) * 0.42);
        let ry = r_core * (0.45 + (i as f64) * 0.28);
        let b = if i == 0 { 0.9 } else { 0.55 };
        let col = if i % 2 == 0 { p.highlight } else { p.primary };
        buf.draw_arc(cx, cy, rx, ry, 0.0, PI * 2.0 * progress, b, col, 120, tilt);
    }

    let sides = 6;
    let poly_r = r_core * 1.45 * progress;
    for i in 0..sides {
        let a1 = (i as f64 / sides as f64) * PI * 2.0 + clock * 0.2;
        let a2 = ((i + 2) as f64 / sides as f64) * PI * 2.0 + clock * 0.2;
        buf.draw_line(
            cx + a1.cos() * poly_r,
            cy + a1.sin() * poly_r,
            cx + a2.cos() * poly_r,
            cy + a2.sin() * poly_r,
            0.52,
            p.secondary,
            2,
        );
    }
    buf.plot_glow(cx, cy, 1.0, p.highlight);
    draw_signal_overlays(buf, cx, cy, r_core, signals, p.verified, p.failure);
}
