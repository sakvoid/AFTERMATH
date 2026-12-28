use std::f64::consts::PI;

use crate::scenes::braille::{DotBuffer, Rng};
use crate::scenes::effects::{draw_signal_overlays, draw_stars, TILT_EH};
use crate::scenes::{LastVerdict, ScenePalette, SceneSessionState, SceneSignals};

/// Event Horizon — sculpted Gargantua black hole with opaque core, photon ring, lens arches, and tilted disk.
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

    // Unique 2.4s splash gesture: stars appear -> bend inward -> form disk -> brief rewind -> settle.
    let (star_vis, gather, eff_clock) = if let Some(s) = signals.splash_progress {
        let sv = (s / 0.21).min(1.0);
        let g = if s < 0.21 {
            0.12
        } else if s < 0.46 {
            0.12 + ((s - 0.21) / 0.25) * 0.52
        } else if s < 0.67 {
            0.64 + ((s - 0.46) / 0.21) * 0.36
        } else {
            1.0
        };
        let ec = if (0.67..0.83).contains(&s) {
            clock - (s - 0.67) * 3.8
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
        95,
        p.muted,
        p.highlight,
        star_vis,
        0.05,
    );

    let speed_scale = match signals.session_state {
        SceneSessionState::Recording => 1.55,
        SceneSessionState::Replaying => 1.35,
        SceneSessionState::Idle => 0.85,
    };

    let rot = |lx: f64, ly: f64| -> (f64, f64) {
        (
            cx + lx * cos_eh - ly * sin_eh,
            cy + lx * sin_eh + ly * cos_eh,
        )
    };

    // --- Far accretion disk & dense continuous upper/lower gravitational lensing arches ---
    let disk_rx_max = (buf.dot_w as f64 * 0.47).min(r_core * 2.85);
    let r_scale = r_core
        * if signals.splash_progress.is_some() {
            1.45 - 0.45 * gather
        } else {
            1.0
        };

    // Continuous sculpted lensed halo arches (upper strong warp + subtle lower mirror warp)
    if gather > 0.25 {
        for layer in 0..8 {
            let t = layer as f64 / 7.0;
            let arch_r = r_scale * (1.06 + t * 0.48);
            let b = (0.94 - t * 0.68) * gather;
            let col = if t < 0.28 {
                p.highlight
            } else if t < 0.68 {
                p.primary
            } else {
                p.secondary
            };
            // Upper bent arch curving smoothly over the shadow
            let steps = 180;
            for i in 0..=steps {
                let a = PI + (PI * i as f64 / steps as f64); // PI..2PI (top half)
                let lx = a.cos() * arch_r * (1.02 + t * 0.14);
                let sin_a = a.sin().abs(); // 0 at sides, 1 at top
                let ly = -sin_a.powf(0.82) * arch_r * (0.94 + t * 0.24);
                let (px, py) = rot(lx, ly);
                buf.plot(px, py, b * (0.55 + 0.45 * sin_a), col);
            }
            // Dimmer lower lensed mirror arch
            if layer < 5 {
                let lt = layer as f64 / 4.0;
                let lr = r_scale * (1.04 + lt * 0.30);
                let lb = (0.56 - lt * 0.38) * gather;
                let lcol = if lt < 0.35 { p.primary } else { p.secondary };
                for i in 0..=120 {
                    let a = PI * i as f64 / 120.0; // 0..PI (bottom half)
                    let lx = a.cos() * lr * 1.04;
                    let sin_a = a.sin().abs();
                    let ly = sin_a.powf(0.9) * lr * (0.72 + lt * 0.18);
                    let (px, py) = rot(lx, ly);
                    buf.plot(px, py, lb * (0.4 + 0.6 * sin_a), lcol);
                }
            }
        }
    }

    // Far disk spiral streaks (layered elliptical arcs behind the core)
    let bands = 11;
    let mut rng = Rng::new(seed.wrapping_add(101));
    for band in 0..bands {
        let bf = band as f64 / (bands - 1) as f64;
        let radius = r_scale * (1.08 + bf * ((disk_rx_max / r_core).max(2.0) - 1.08));
        let col = if bf < 0.22 {
            p.highlight
        } else if bf < 0.62 {
            p.primary
        } else {
            p.secondary
        };
        let b_band = (0.95 - bf * 0.58) * gather;
        let streaks = 18;
        for s in 0..streaks {
            let phase = (s as f64 / streaks as f64) * PI * 2.0 + rng.next_f64() * 0.3;
            let omega = eff_clock * 0.55 * speed_scale * (r_core / radius.max(1.0)).powf(1.35);
            let a_start = phase + omega;
            let arc_len = 0.28 + rng.next_f64() * 0.42;
            let samples = 24;
            for k in 0..=samples {
                let a = a_start + (k as f64 / samples as f64) * arc_len;
                if a.sin() >= 0.0 {
                    continue; // far side only before shadow cutout
                }
                if signals.discarded_ratio > 0.0
                    && ((s + band) % 5) as f64 / 5.0 < signals.discarded_ratio * 0.5
                {
                    continue;
                }
                let lx = a.cos() * radius;
                let ly = a.sin() * radius * 0.24;
                let fade = 1.0 - ((k as f64 / samples as f64) - 0.5).abs() * 1.4;
                let (px, py) = rot(lx, ly);
                buf.plot(px, py, b_band * fade.max(0.25) * 0.85, col);
            }
        }
    }

    // Crisp opaque dark event horizon silhouette
    buf.erase_ellipse(cx, cy, r_core * 0.96, r_core * 0.92);

    // Subtle double photon ring hugging the black hole shadow
    buf.draw_arc(
        cx,
        cy,
        r_core * 0.99,
        r_core * 0.95,
        0.0,
        PI * 2.0,
        0.98 * gather,
        p.highlight,
        180,
        TILT_EH,
    );
    buf.draw_arc(
        cx,
        cy,
        r_core * 1.045,
        r_core * 1.00,
        0.0,
        PI * 2.0,
        0.65 * gather,
        p.primary,
        160,
        TILT_EH,
    );

    // Near accretion disk crossing cleanly IN FRONT of the dark silhouette!
    for band in 0..bands {
        let bf = band as f64 / (bands - 1) as f64;
        let radius = r_scale * (1.02 + bf * ((disk_rx_max / r_core).max(2.0) - 1.02));
        let col = if bf < 0.20 {
            p.highlight
        } else if bf < 0.58 {
            p.primary
        } else {
            p.secondary
        };
        let base_b = (1.0 - bf * 0.52) * gather;
        let samples = 240;
        for k in 0..=samples {
            let a = PI * (k as f64 / samples as f64); // 0..PI (near side!)
            let shimmer = 0.72
                + 0.28
                    * (a * (4.0 + bf * 3.0) - eff_clock * speed_scale * (1.5 - bf * 0.6)
                        + bf * 5.0)
                        .sin();
            let lx = a.cos() * radius;
            // Slight graceful thickening near inner edge & front sweep
            let ly = a.sin() * radius * (0.24 + 0.04 * (1.0 - bf));
            let (px, py) = rot(lx, ly);
            buf.plot(px, py, base_b * shimmer, col);
        }
    }

    // Fine orbiting dust motes
    let mut prng = Rng::new(seed.wrapping_add(199));
    for _ in 0..180 {
        let r_norm = 1.15 + prng.next_f64() * 1.85;
        let rad = (r_scale * r_norm).min(disk_rx_max);
        let phase = prng.next_f64() * PI * 2.0;
        let a = phase + eff_clock * 0.6 * speed_scale * (r_core / rad.max(1.0)).powf(1.5);
        let lx = a.cos() * rad;
        let ly = a.sin() * rad * 0.25;
        if a.sin() < 0.0 && lx.abs() < r_core && ly.abs() < r_core {
            continue;
        }
        let (px, py) = rot(lx, ly);
        buf.plot(
            px,
            py,
            0.35 + prng.next_f64() * 0.55,
            if r_norm < 1.6 { p.highlight } else { p.primary },
        );
    }

    draw_signal_overlays(buf, cx, cy, r_core, signals, p.verified, p.failure);
}

/// 2. SUPERNOVA — Radiant starburst core with diffraction spikes and sculpted expanding shockwave shell.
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
    draw_stars(buf, seed, clock, 80, p.muted, p.highlight, 1.0, 0.02);

    let max_r = (buf.dot_w.min(buf.dot_h) as f64) * 0.44;
    let expand = match signals.splash_progress {
        Some(s) => 0.12 + s.powf(0.65) * 0.88,
        None => 0.72 + 0.16 * (clock * 0.55).sin(),
    };
    let shell_r = (max_r * 0.88 * expand).max(r_core * 0.8);

    // Outer scalloped shockwave shell (dense layered filaments)
    for layer in 0..7 {
        let lf = layer as f64 / 6.0;
        let base_r = shell_r * (0.76 + lf * 0.28);
        let col = if lf > 0.72 {
            p.primary
        } else if lf > 0.35 {
            p.secondary
        } else {
            p.highlight
        };
        let b_layer = 0.88 - (lf - 0.55).abs() * 1.1;
        let steps = 280;
        for i in 0..=steps {
            let a = (i as f64 / steps as f64) * PI * 2.0;
            let scallop = 1.0
                + 0.085 * (a * 6.0 + clock * 0.4 + lf * 1.8).sin()
                + 0.045 * (a * 11.0 - clock * 0.25).cos();
            let rad = base_r * scallop;
            let wobble_b = 0.55 + 0.45 * (a * 9.0 + lf * 4.0 + clock * 0.5).sin().abs();
            buf.plot(
                cx + a.cos() * rad,
                cy + a.sin() * rad * 0.94,
                b_layer * wobble_b,
                col,
            );
        }
    }

    // Radial ejecta streaks flying outward from the core
    let mut rng = Rng::new(seed.wrapping_add(202));
    for i in 0..64 {
        let a = (i as f64 / 64.0) * PI * 2.0 + (rng.next_f64() - 0.5) * 0.08;
        let r0 = shell_r * (0.24 + rng.next_f64() * 0.16);
        let r1 = shell_r * (0.68 + rng.next_f64() * 0.42);
        let col = if i % 3 == 0 {
            p.highlight
        } else if i % 2 == 0 {
            p.primary
        } else {
            p.secondary
        };
        buf.draw_line(
            cx + a.cos() * r0,
            cy + a.sin() * r0 * 0.94,
            cx + a.cos() * r1,
            cy + a.sin() * r1 * 0.94,
            0.35 + rng.next_f64() * 0.45,
            col,
            0,
        );
    }

    // Luminous incandescent core with gentle pulsing glow
    let core_r = shell_r
        * if signals.last_verdict == LastVerdict::VerifiedPass {
            0.24
        } else {
            0.19
        };
    buf.draw_filled_circle(cx, cy, core_r * 0.55, 1.0, p.highlight);
    for ring in 1..=6 {
        let f = ring as f64 / 6.0;
        buf.draw_arc(
            cx,
            cy,
            core_r * (0.55 + f * 0.65),
            core_r * (0.52 + f * 0.62),
            0.0,
            PI * 2.0,
            0.95 - f * 0.55,
            if f < 0.4 { p.highlight } else { p.primary },
            96,
            0.0,
        );
    }

    // Crisp 4-axis diffraction spikes
    let spike_len = max_r * 1.02 * expand;
    for s in 0..=(spike_len as usize) {
        let t = s as f64 / spike_len.max(1.0);
        let b = (1.0 - t).powf(1.4);
        let col = if t < 0.35 { p.highlight } else { p.primary };
        buf.plot(cx + s as f64, cy, b, col);
        buf.plot(cx - s as f64, cy, b, col);
        buf.plot(cx, cy + s as f64 * 0.94, b, col);
        buf.plot(cx, cy - s as f64 * 0.94, b, col);
        if s < (spike_len * 0.62) as usize {
            let d = s as f64 * 0.707;
            let db = (1.0 - s as f64 / (spike_len * 0.62)).powf(1.6) * 0.72;
            buf.plot(cx + d, cy + d * 0.94, db, p.secondary);
            buf.plot(cx - d, cy - d * 0.94, db, p.secondary);
            buf.plot(cx + d, cy - d * 0.94, db, p.secondary);
            buf.plot(cx - d, cy + d * 0.94, db, p.secondary);
        }
    }

    draw_signal_overlays(buf, cx, cy, r_core, signals, p.verified, p.failure);
}

/// 3. ANDROMEDA — Iconic tilted spiral galaxy with dense glowing bulge and 4 continuous sweeping arms.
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
    let cos_t = (-22.0 * PI / 180.0).cos();
    let sin_t = (-22.0 * PI / 180.0).sin();
    let rot = |lx: f64, ly: f64| -> (f64, f64) {
        (cx + lx * cos_t - ly * sin_t, cy + lx * sin_t + ly * cos_t)
    };

    draw_stars(buf, seed, clock, 90, p.muted, p.highlight, 1.0, 0.015);

    let max_arm_r = (buf.dot_w as f64 * 0.48).min(buf.dot_h as f64 * 0.62);
    let twist = clock * 0.34;
    let open = signals.splash_progress.map_or(1.0, |s| 0.14 + s * 0.86);
    let mut rng = Rng::new(seed.wrapping_add(303));

    // Four lush logarithmic spiral arms with dense central lane + diffuse star haze + knots
    for arm in 0..4 {
        let base_a = arm as f64 * PI * 0.5;
        let samples = 260;
        for i in 0..samples {
            let t = (i as f64 / samples as f64) * open;
            let rad = max_arm_r * (0.06 + t.powf(0.92) * 0.94);
            let theta = base_a + twist + t * 3.4;
            let col = if t < 0.25 {
                p.highlight
            } else if t < 0.62 {
                p.primary
            } else {
                p.secondary
            };
            // Multi-strand width tapering smoothly outward
            let width = 3.0 + t * 7.5;
            for strand in -2_i32..=2 {
                let s_off = strand as f64 * 0.055 * (0.6 + t);
                let sr = rad + strand as f64 * width * 0.28;
                let lx = (theta + s_off).cos() * sr;
                let ly = (theta + s_off).sin() * sr * 0.48;
                let (px, py) = rot(lx, ly);
                let strand_fade = 1.0 - (strand.abs() as f64) * 0.28;
                let edge_fade = (1.0 - t * 0.62).max(0.18);
                buf.plot(px, py, strand_fade * edge_fade, col);
            }
            // Scattered luminous star-forming knots along the arm
            if i % 4 == 0 {
                let spread = (rng.next_f64() - 0.5) * width * 1.4;
                let lx = (theta + (rng.next_f64() - 0.5) * 0.22).cos() * (rad + spread);
                let ly = (theta + (rng.next_f64() - 0.5) * 0.22).sin() * (rad + spread) * 0.48;
                let (px, py) = rot(lx, ly);
                if i % 16 == 0 {
                    buf.plot_glow(px, py, 0.92 * (1.0 - t * 0.45), p.highlight);
                } else {
                    buf.plot(px, py, 0.58 + rng.next_f64() * 0.35, p.primary);
                }
            }
        }
    }

    // Glowing dense elliptical galactic core bulge
    let bulge_rx = max_arm_r * 0.20;
    let bulge_ry = bulge_rx * 0.58;
    let mut y = -bulge_ry;
    while y <= bulge_ry {
        let yn = y / bulge_ry;
        let max_x = (1.0 - yn * yn).max(0.0).sqrt() * bulge_rx;
        let mut x = -max_x;
        while x <= max_x {
            let d = (x / bulge_rx).hypot(y / bulge_ry);
            let b = (1.0 - d * 0.72).max(0.2);
            let (px, py) = rot(x, y);
            buf.plot(px, py, b, if d < 0.55 { p.highlight } else { p.primary });
            x += 1.0;
        }
        y += 1.0;
    }

    draw_signal_overlays(buf, cx, cy, r_core, signals, p.verified, p.failure);
}

/// 4. ECLIPSE — Pearl sun corona with flowing curved magnetic plumes, opaque lunar disc, and diamond-ring flare.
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
    draw_stars(buf, seed, clock, 70, p.muted, p.highlight, 1.0, 0.01);

    let sun_r = (buf.dot_w.min(buf.dot_h) as f64 * 0.24).max(r_core * 1.15);

    // Sweeping soft atmospheric corona halo
    for ring in 0..16 {
        let f = ring as f64 / 15.0;
        let base_r = sun_r * (0.98 + f * 0.78);
        let b = (1.0 - f).powf(1.5) * 0.85;
        let col = if f < 0.28 {
            p.highlight
        } else if f < 0.65 {
            p.primary
        } else {
            p.secondary
        };
        let steps = 220;
        for i in 0..=steps {
            let a = (i as f64 / steps as f64) * PI * 2.0;
            // Equatorial coronal streamers elongate horizontally; subtle polar feathers top/bottom
            let eq = a.cos().abs().powf(1.6);
            let plume = 1.0 + f * (0.34 * eq + 0.09 * (a * 7.0 + clock * 0.25).sin());
            let rad = base_r * plume;
            buf.plot(cx + a.cos() * rad, cy + a.sin() * rad * 0.96, b, col);
        }
    }

    // Crisp equatorial helmet streamers curling outward
    for side in [-1.0_f64, 1.0] {
        for plume in -3_i32..=3 {
            let y_bias = plume as f64 * 0.14;
            let base_a = if side > 0.0 { y_bias } else { PI + y_bias };
            let len = sun_r * (1.72 + (3 - plume.abs()) as f64 * 0.14);
            for s in 0..70 {
                let t = s as f64 / 69.0;
                let rad = sun_r * 0.98 + t * (len - sun_r * 0.98);
                let curve =
                    base_a + y_bias * (1.0 - t) * 0.6 + (t * 2.4 + clock * 0.2).sin() * 0.06;
                let b = (1.0 - t).powf(1.35) * 0.62;
                buf.plot(
                    cx + curve.cos() * rad,
                    cy + curve.sin() * rad * 0.96,
                    b,
                    if t < 0.4 { p.primary } else { p.secondary },
                );
            }
        }
    }

    // Razor bright solar chromosphere limb
    buf.draw_arc(
        cx,
        cy,
        sun_r * 1.02,
        sun_r * 1.00,
        0.0,
        PI * 2.0,
        1.0,
        p.highlight,
        220,
        0.0,
    );
    buf.draw_arc(
        cx,
        cy,
        sun_r * 1.06,
        sun_r * 1.04,
        0.0,
        PI * 2.0,
        0.72,
        p.primary,
        200,
        0.0,
    );

    // Opaque eclipsing lunar disc sliding cleanly across scrub progress or splash
    let offset = match signals.splash_progress {
        Some(s) => (1.0 - s) * sun_r * 1.85,
        None => (signals.scrub_progress - 0.5) * sun_r * 0.72,
    };
    buf.erase_ellipse(cx + offset, cy, sun_r * 0.96, sun_r * 0.95);
    buf.draw_arc(
        cx + offset,
        cy,
        sun_r * 0.97,
        sun_r * 0.96,
        0.0,
        PI * 2.0,
        0.28,
        p.secondary,
        160,
        0.0,
    );

    // Iconic diamond-ring flare on the emerging sun limb
    let flare_a = -PI * 0.22 + clock * 0.08;
    let fx = cx + flare_a.cos() * sun_r * 1.01;
    let fy = cy + flare_a.sin() * sun_r * 0.99;
    buf.plot_spark(fx, fy, sun_r * 0.36, 1.0, p.highlight);

    draw_signal_overlays(buf, cx, cy, r_core, signals, p.verified, p.failure);
}

/// 5. SINGULARITY — Precision silver astrolabe & orbital drafting geometry with rotating nodes.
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
    draw_stars(buf, seed, clock, 55, p.muted, p.highlight, 0.75, 0.01);
    let max_r = (buf.dot_w.min(buf.dot_h) as f64) * 0.43;
    let draw_frac = signals.splash_progress.unwrap_or(1.0);

    // Outer graduated dial ring with crisp precision tick marks
    buf.draw_arc(
        cx,
        cy,
        max_r,
        max_r * 0.98,
        0.0,
        PI * 2.0 * draw_frac,
        0.78,
        p.primary,
        220,
        0.0,
    );
    buf.draw_arc(
        cx,
        cy,
        max_r * 0.93,
        max_r * 0.91,
        0.0,
        PI * 2.0 * draw_frac,
        0.42,
        p.secondary,
        200,
        0.0,
    );
    for i in 0..48 {
        if (i as f64 / 48.0) > draw_frac {
            break;
        }
        let a = (i as f64 / 48.0) * PI * 2.0;
        let inner = if i % 4 == 0 {
            max_r * 0.87
        } else {
            max_r * 0.92
        };
        buf.draw_line(
            cx + a.cos() * inner,
            cy + a.sin() * inner * 0.98,
            cx + a.cos() * max_r,
            cy + a.sin() * max_r * 0.98,
            if i % 4 == 0 { 0.85 } else { 0.42 },
            if i % 4 == 0 { p.highlight } else { p.secondary },
            0,
        );
    }

    // Subtle orthogonal crosshair axes
    buf.draw_line(
        cx - max_r * 1.06,
        cy,
        cx + max_r * 1.06,
        cy,
        0.25,
        p.secondary,
        4,
    );
    buf.draw_line(
        cx,
        cy - max_r * 1.02,
        cx,
        cy + max_r * 1.02,
        0.25,
        p.secondary,
        4,
    );

    // Three tilted intersecting Keplerian orbits with bright orbiting satellite nodes
    let tilts = [0.35, -0.52, 1.18];
    let ratios = [(0.86, 0.34), (0.76, 0.46), (0.68, 0.28)];
    for (idx, ((rx_f, ry_f), base_tilt)) in ratios.iter().zip(tilts.iter()).enumerate() {
        let tilt = base_tilt + clock * (0.14 + idx as f64 * 0.06);
        let rx = max_r * rx_f;
        let ry = max_r * ry_f;
        let col = if idx == 0 { p.highlight } else { p.primary };
        buf.draw_arc(
            cx,
            cy,
            rx,
            ry,
            0.0,
            PI * 2.0 * draw_frac,
            if idx == 0 { 0.88 } else { 0.62 },
            col,
            180,
            tilt,
        );

        if draw_frac > 0.7 {
            let node_a = clock * (0.85 - idx as f64 * 0.22) + idx as f64 * 2.1;
            let lx = node_a.cos() * rx;
            let ly = node_a.sin() * ry;
            let nx = cx + lx * tilt.cos() - ly * tilt.sin();
            let ny = cy + lx * tilt.sin() + ly * tilt.cos();
            buf.plot_spark(nx, ny, 2.5, 1.0, p.highlight);
        }
    }

    // Inscribed counter-rotating hexagram sacred geometry
    let poly_r = max_r * 0.58 * draw_frac;
    for offset in [0.0, PI / 3.0] {
        let mut pts = [(0.0, 0.0); 3];
        for (i, pt) in pts.iter_mut().enumerate() {
            let a = offset
                + (i as f64 / 3.0) * PI * 2.0
                + clock * 0.16 * if offset == 0.0 { 1.0 } else { -1.0 };
            *pt = (cx + a.cos() * poly_r, cy + a.sin() * poly_r * 0.98);
        }
        for i in 0..3 {
            let a = pts[i];
            let b = pts[(i + 1) % 3];
            buf.draw_line(a.0, a.1, b.0, b.1, 0.68, p.primary, 0);
        }
    }

    // Point singularity star core
    buf.plot_spark(cx, cy, r_core * 0.45, 1.0, p.highlight);
    draw_signal_overlays(buf, cx, cy, r_core, signals, p.verified, p.failure);
}
