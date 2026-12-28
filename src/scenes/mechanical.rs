use std::f64::consts::PI;

use crate::scenes::braille::{DotBuffer, Rgb, Rng};
use crate::scenes::effects::{draw_signal_overlays, draw_stars, TILT_EH};
use crate::scenes::{ScenePalette, SceneSignals};

/// 6. HOURGLASS — Honey-coloured sand falling between curved glass bulbs.
#[allow(clippy::too_many_arguments)]
pub fn draw_hourglass(
    buf: &mut DotBuffer,
    cx: f64,
    cy: f64,
    r_core: f64,
    clock: f64,
    seed: u64,
    signals: &SceneSignals,
    p: &ScenePalette,
) {
    draw_stars(buf, seed, clock, 45, p.muted, p.highlight, 0.7, 0.0);
    let h = r_core * 2.15;
    let w = r_core * 1.42;

    buf.draw_line(
        cx - w * 1.1,
        cy - h,
        cx + w * 1.1,
        cy - h,
        0.95,
        p.highlight,
        0,
    );
    buf.draw_line(
        cx - w * 1.1,
        cy + h,
        cx + w * 1.1,
        cy + h,
        0.95,
        p.highlight,
        0,
    );
    buf.draw_line(
        cx - w * 1.1,
        cy - h + 3.0,
        cx + w * 1.1,
        cy - h + 3.0,
        0.55,
        p.secondary,
        0,
    );
    buf.draw_line(
        cx - w * 1.1,
        cy + h - 3.0,
        cx + w * 1.1,
        cy + h - 3.0,
        0.55,
        p.secondary,
        0,
    );

    for i in 0..=80 {
        let t = i as f64 / 80.0;
        let y = cy - h + t * 2.0 * h;
        let norm = (t - 0.5).abs() * 2.0;
        let half_w = r_core * 0.14 + (w - r_core * 0.14) * norm.powf(0.68);
        buf.plot(cx - half_w, y, 0.85, p.primary);
        buf.plot(cx + half_w, y, 0.85, p.primary);
        if norm > 0.35 && i % 3 == 0 {
            buf.plot(cx - half_w + 4.0, y, 0.35, p.highlight);
        }
    }

    let flow = signals.scrub_progress * 0.75 + (clock * 0.06).rem_euclid(0.25);
    let clamped = flow.clamp(0.12, 0.92);
    let mut rng = Rng::new(seed.wrapping_add(606));

    let upper_top = cy - h + h * clamped * 0.75;
    let upper_bottom = cy - r_core * 0.12;
    for _ in 0..240 {
        let y = upper_top + rng.next_f64() * (upper_bottom - upper_top);
        let t = (y - (cy - h)) / (2.0 * h);
        let norm = (t - 0.5).abs() * 2.0;
        let max_w = (r_core * 0.08 + (w - r_core * 0.18) * norm.powf(0.68)) * 0.86;
        let x = cx + (rng.next_f64() * 2.0 - 1.0) * max_w;
        let col = if rng.next_f64() > 0.3 {
            p.primary
        } else {
            p.highlight
        };
        buf.plot(x, y, 0.6 + rng.next_f64() * 0.35, col);
    }

    let stream_count = 26;
    for i in 0..stream_count {
        let g = ((i as f64 / stream_count as f64) + clock * 0.85).rem_euclid(1.0);
        let gy = cy - r_core * 0.1 + g * (h - r_core * 0.12);
        let wobble = (g * 12.0 + i as f64).sin() * 1.2;
        buf.plot(cx + wobble, gy, 0.95, p.highlight);
    }

    let pile_h = h * (0.28 + clamped * 0.62);
    for _ in 0..260 {
        let fy = rng.next_f64();
        let y = cy + h - 4.0 - fy * pile_h;
        let cone_w = w * 0.82 * (1.0 - fy * 0.88);
        let x = cx + (rng.next_f64() * 2.0 - 1.0) * cone_w;
        let col = if fy > 0.75 { p.highlight } else { p.primary };
        buf.plot(x, y, 0.6 + rng.next_f64() * 0.38, col);
    }

    draw_signal_overlays(buf, cx, cy, r_core * 1.25, signals, p.verified, p.failure);
}

/// 7. SATURN — Bronze banded globe behind icy tilted rings with Cassini division.
#[allow(clippy::too_many_arguments)]
pub fn draw_saturn(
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
    draw_stars(buf, seed, clock, 95, p.muted, p.highlight, 1.0, 0.02);
    let planet_r = r_core * 0.92;
    let mut rng = Rng::new(seed.wrapping_add(707));

    struct RingPt {
        x: f64,
        y: f64,
        far: bool,
        b: f64,
        col: Rgb,
    }
    let mut ring_pts = Vec::with_capacity(520);
    for _ in 0..520 {
        let r_norm = 1.38 + rng.next_f64() * 1.28;
        if (2.02..2.16).contains(&r_norm) {
            continue;
        }
        let a = rng.next_f64() * PI * 2.0 + clock * 0.25;
        let lx = a.cos() * r_core * r_norm;
        let ly = a.sin() * r_core * r_norm * 0.29;
        let px = cx + lx * cos_eh - ly * sin_eh;
        let py = cy + lx * sin_eh + ly * cos_eh;
        ring_pts.push(RingPt {
            x: px,
            y: py,
            far: a.sin() < 0.0,
            b: if r_norm < 2.02 { 0.78 } else { 0.56 },
            col: if r_norm < 1.8 {
                p.highlight
            } else {
                p.secondary
            },
        });
    }

    for pt in &ring_pts {
        if pt.far {
            buf.plot(pt.x, pt.y, pt.b * 0.7, pt.col);
        }
    }

    buf.erase_ellipse(cx, cy, planet_r, planet_r * 0.92);
    let mut dy = -planet_r;
    while dy <= planet_r {
        let y_norm = dy / planet_r;
        if y_norm.abs() <= 0.92 {
            let half_x = (1.0 - (y_norm / 0.92).powi(2)).max(0.0).sqrt() * planet_r;
            let band = if (y_norm * 11.0).sin() > 0.0 {
                p.primary
            } else {
                p.secondary
            };
            let mut dx = -half_x;
            while dx <= half_x {
                let shade = 0.35 + 0.65 * (0.7 + (dx / planet_r) * 0.45).max(0.0);
                let col = if dx > half_x * 0.35 {
                    p.highlight
                } else {
                    band
                };
                buf.plot(cx + dx, cy + dy, shade, col);
                dx += 2.0;
            }
        }
        dy += 2.0;
    }

    for pt in &ring_pts {
        if !pt.far {
            buf.plot(pt.x, pt.y, pt.b, pt.col);
        }
    }
    draw_signal_overlays(buf, cx, cy, r_core, signals, p.verified, p.failure);
}

/// 8. CLOCKWORK — Brass escapement and two meshing toothed gears ticking discretely.
#[allow(clippy::too_many_arguments)]
pub fn draw_clockwork(
    buf: &mut DotBuffer,
    cx: f64,
    cy: f64,
    r_core: f64,
    clock: f64,
    seed: u64,
    signals: &SceneSignals,
    p: &ScenePalette,
) {
    draw_stars(buf, seed, clock, 35, p.muted, p.highlight, 0.55, 0.0);

    let draw_gear =
        |buf: &mut DotBuffer, gx: f64, gy: f64, gr: f64, teeth: usize, angle: f64, col: Rgb| {
            for i in 0..teeth {
                let a0 = angle + (i as f64 / teeth as f64) * PI * 2.0;
                let a1 = angle + ((i as f64 + 0.45) / teeth as f64) * PI * 2.0;
                let outer = gr * 1.18;
                buf.draw_line(
                    gx + a0.cos() * gr,
                    gy + a0.sin() * gr,
                    gx + a0.cos() * outer,
                    gy + a0.sin() * outer,
                    0.85,
                    col,
                    0,
                );
                buf.draw_line(
                    gx + a0.cos() * outer,
                    gy + a0.sin() * outer,
                    gx + a1.cos() * outer,
                    gy + a1.sin() * outer,
                    0.9,
                    p.highlight,
                    0,
                );
                buf.draw_line(
                    gx + a1.cos() * outer,
                    gy + a1.sin() * outer,
                    gx + a1.cos() * gr,
                    gy + a1.sin() * gr,
                    0.85,
                    col,
                    0,
                );
            }
            buf.draw_arc(gx, gy, gr, gr, 0.0, PI * 2.0, 0.82, col, 90, 0.0);
            buf.draw_arc(
                gx,
                gy,
                gr * 0.45,
                gr * 0.45,
                0.0,
                PI * 2.0,
                0.6,
                p.secondary,
                50,
                0.0,
            );
            for s in 0..4 {
                let sa = angle + (s as f64) * PI / 2.0;
                buf.draw_line(
                    gx + sa.cos() * gr * 0.45,
                    gy + sa.sin() * gr * 0.45,
                    gx + sa.cos() * gr * 0.95,
                    gy + sa.sin() * gr * 0.95,
                    0.7,
                    col,
                    0,
                );
            }
        };

    let tick = (clock * 2.0).floor() * 0.22 + ((clock * 2.0) - (clock * 2.0).floor()) * 0.04;
    draw_gear(
        buf,
        cx - r_core * 0.58,
        cy + r_core * 0.15,
        r_core * 1.05,
        12,
        tick,
        p.primary,
    );
    draw_gear(
        buf,
        cx + r_core * 0.92,
        cy - r_core * 0.42,
        r_core * 0.65,
        8,
        -tick * 1.5 + 0.35,
        p.secondary,
    );

    let pointer_a = -PI / 2.0 + clock * 0.25;
    buf.draw_line(
        cx - r_core * 0.58,
        cy + r_core * 0.15,
        cx - r_core * 0.58 + pointer_a.cos() * r_core * 1.4,
        cy + r_core * 0.15 + pointer_a.sin() * r_core * 1.4,
        0.95,
        p.highlight,
        0,
    );
    draw_signal_overlays(buf, cx, cy, r_core, signals, p.verified, p.failure);
}

/// 9. BUTTERFLY — Blue crystalline fragments assembling into twin parametric wings.
#[allow(clippy::too_many_arguments)]
pub fn draw_butterfly(
    buf: &mut DotBuffer,
    cx: f64,
    cy: f64,
    r_core: f64,
    clock: f64,
    seed: u64,
    signals: &SceneSignals,
    p: &ScenePalette,
) {
    draw_stars(buf, seed, clock, 65, p.muted, p.highlight, 0.85, 0.02);
    let assemble = signals.splash_progress.unwrap_or(1.0);
    let mut rng = Rng::new(seed.wrapping_add(909));
    let flap = 0.82 + 0.18 * (clock * 1.4).cos();
    let w = buf.dot_w as f64;
    let h = buf.dot_h as f64;

    for _ in 0..420 {
        let t = rng.next_f64() * PI * 2.0;
        let rad = t.cos().exp() - 2.0 * (4.0 * t).cos() + (t / 12.0).sin().powi(5);
        let scale = r_core * 0.72 * (0.4 + 0.6 * rng.next_f64());
        let tx = t.sin() * rad * scale * flap;
        let ty = -t.cos() * rad * scale;
        let sx = (rng.next_f64() - 0.5) * w * 0.9;
        let sy = (rng.next_f64() - 0.5) * h * 0.9;
        let px = cx + tx * assemble + sx * (1.0 - assemble);
        let py = cy + ty * assemble + sy * (1.0 - assemble);
        let col = if rad.abs() > 1.8 {
            p.highlight
        } else if rad.abs() > 1.0 {
            p.primary
        } else {
            p.secondary
        };
        buf.plot(px, py, 0.55 + rng.next_f64() * 0.45, col);
    }

    buf.draw_line(
        cx,
        cy - r_core * 0.8,
        cx,
        cy + r_core * 0.9,
        0.9,
        p.highlight,
        0,
    );
    draw_signal_overlays(buf, cx, cy, r_core, signals, p.verified, p.failure);
}

/// 10. NEBULA — Teal and violet gas clouds blooming around constellation stars.
#[allow(clippy::too_many_arguments)]
pub fn draw_nebula(
    buf: &mut DotBuffer,
    cx: f64,
    cy: f64,
    r_core: f64,
    clock: f64,
    seed: u64,
    signals: &SceneSignals,
    p: &ScenePalette,
) {
    draw_stars(buf, seed, clock, 120, p.muted, p.highlight, 1.0, 0.03);
    let mut rng = Rng::new(seed.wrapping_add(1010));
    let bloom = signals.splash_progress.map_or(1.0, |s| 0.25 + s * 0.75);

    for i in 0..650 {
        let lobe = i % 3;
        let (ox, oy) = match lobe {
            0 => (-r_core * 0.75, -r_core * 0.25),
            1 => (r_core * 0.7, r_core * 0.35),
            _ => (0.0, -r_core * 0.55),
        };
        let dir = if lobe % 2 == 0 { 1.0 } else { -1.0 };
        let a = rng.next_f64() * PI * 2.0 + clock * 0.08 * dir;
        let dist = rng.next_f64().powf(0.7) * r_core * 1.55 * bloom;
        let px = cx + ox + a.cos() * dist * 1.15;
        let py = cy + oy + a.sin() * dist * 0.78;
        let col = match lobe {
            0 => p.primary,
            1 => p.secondary,
            _ => p.highlight,
        };
        buf.plot(
            px,
            py,
            (1.0 - dist / (r_core * 1.8)) * (0.45 + rng.next_f64() * 0.45),
            col,
        );
    }

    let nodes = [
        (cx - r_core * 0.85, cy - r_core * 0.3),
        (cx - r_core * 0.2, cy - r_core * 0.75),
        (cx + r_core * 0.55, cy - r_core * 0.15),
        (cx + r_core * 0.9, cy + r_core * 0.55),
    ];
    for i in 0..nodes.len() - 1 {
        buf.draw_line(
            nodes[i].0,
            nodes[i].1,
            nodes[i + 1].0,
            nodes[i + 1].1,
            0.55,
            p.highlight,
            3,
        );
    }
    for n in nodes {
        buf.plot_glow(n.0, n.1, 1.0, p.highlight);
    }
    draw_signal_overlays(buf, cx, cy, r_core, signals, p.verified, p.failure);
}
