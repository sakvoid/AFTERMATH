use std::f64::consts::PI;

use crate::scenes::braille::{fbm2, DotBuffer, Rgb, Rng};
use crate::scenes::effects::{draw_signal_overlays, draw_stars, TILT_EH};
use crate::scenes::{ScenePalette, SceneSignals};

/// Hourglass — ornate brass frame, curved glass bulbs, packed honey sand, and reversible stream.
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
    draw_stars(buf, seed, clock, 36, p.muted, p.highlight, 0.55, 0.0);

    let h = (buf.dot_h as f64 * 0.41).max(r_core * 1.9);
    let w = (buf.dot_w as f64 * 0.25).min(h * 0.72);
    let cap_w = w * 1.18;
    let neck_w = (w * 0.10).max(2.2);

    // Ornate brass top & bottom pedestals
    for (dir, base_y) in [(-1.0_f64, cy - h), (1.0_f64, cy + h)] {
        buf.draw_thick_line(
            cx - cap_w,
            base_y,
            cx + cap_w,
            base_y,
            2.5,
            0.96,
            p.highlight,
        );
        buf.draw_thick_line(
            cx - cap_w * 0.96,
            base_y + dir * 3.8,
            cx + cap_w * 0.96,
            base_y + dir * 3.8,
            1.6,
            0.78,
            p.primary,
        );
        // Side finials
        buf.plot_glow(cx - cap_w, base_y + dir * 1.5, 0.92, p.highlight);
        buf.plot_glow(cx + cap_w, base_y + dir * 1.5, 0.92, p.highlight);
    }

    // Slender brass vertical frame rods
    for side in [-1.0_f64, 1.0] {
        let px = cx + side * cap_w * 0.92;
        buf.draw_thick_line(px, cy - h + 4.0, px, cy + h - 4.0, 1.2, 0.56, p.secondary);
    }

    // Helper for glass contour width at normalized height `norm` in [0=neck, 1=cap]
    let bulb_hw = |norm: f64| -> f64 { neck_w + (w - neck_w) * norm.powf(0.62) };

    // Smooth curved double-walled glass bulbs + specular reflection arc on left
    let y0 = (cy - h + 5.0).round() as i32;
    let y1 = (cy + h - 5.0).round() as i32;

    // Sand flow level responds smoothly to timeline scrub + subtle live drift
    let splash_mod = signals.splash_progress.unwrap_or(1.0);
    let flow = (signals.scrub_progress * 0.72 + (clock * 0.05).rem_euclid(0.22) * splash_mod)
        .clamp(0.16, 0.88);
    let upper_top = cy - h + 7.0 + (h - 14.0) * flow * 0.78;
    let pile_h = (h - 8.0) * (0.24 + flow * 0.66);

    for yi in y0..=y1 {
        let y = yi as f64;
        let t = (y - (cy - h)) / (2.0 * h);
        let norm = ((t - 0.5).abs() * 2.0).clamp(0.0, 1.0);
        let hw = bulb_hw(norm);

        // Glass walls (thickened smoothly)
        buf.plot(cx - hw, y, 0.92, p.primary);
        buf.plot(cx - hw + 1.0, y, 0.48, p.highlight);
        buf.plot(cx + hw, y, 0.92, p.primary);
        buf.plot(cx + hw - 1.0, y, 0.42, p.secondary);

        // Specular vertical highlight band on left side of bulb
        if norm > 0.28 && norm < 0.88 {
            buf.plot(cx - hw * 0.76, y, 0.36, p.highlight);
        }

        // Packed honey sand inside upper bulb with subtle concave funnel dip at center
        if y >= upper_top && y < cy - 2.0 {
            let max_x = (hw - 2.8).max(0.0);
            let y_rel = (y - upper_top) / (cy - upper_top).max(1.0);
            let mut x = -max_x;
            while x <= max_x {
                let x_norm = if max_x > 0.0 { x.abs() / max_x } else { 0.0 };
                let funnel_dip = (1.0 - x_norm).powf(2.0) * 6.5 * (1.0 - y_rel * 0.7);
                if y >= upper_top + funnel_dip {
                    let stripe = if (y as i32 + (x * 0.2) as i32) % 3 == 0 {
                        p.highlight
                    } else if x > max_x * 0.35 {
                        p.secondary
                    } else {
                        p.primary
                    };
                    let shade = 0.65 + 0.32 * (1.0 - x_norm * 0.55);
                    buf.plot(cx + x, y, shade, stripe);
                }
                x += 1.0;
            }
        }

        // Packed smooth conical mound in lower bulb
        let bottom_y = cy + h - 5.5;
        if y > cy + 2.0 && y <= bottom_y {
            let dy_up = bottom_y - y; // 0 at bottom, pile_h at apex
            if dy_up <= pile_h {
                let cone_frac = 1.0 - (dy_up / pile_h.max(1.0)).powf(1.15);
                let cone_hw = ((hw - 2.8).min(w * 0.90) * cone_frac).max(0.0);
                let mut x = -cone_hw;
                while x <= cone_hw {
                    let x_norm = if cone_hw > 0.0 {
                        x.abs() / cone_hw
                    } else {
                        0.0
                    };
                    let col = if dy_up > pile_h * 0.76 || (x < 0.0 && dy_up > pile_h * 0.4) {
                        p.highlight
                    } else if x > cone_hw * 0.45 {
                        p.secondary
                    } else {
                        p.primary
                    };
                    let shade = 0.68 + 0.3 * (1.0 - x_norm * 0.48);
                    buf.plot(cx + x, y, shade, col);
                    x += 1.0;
                }
            }
        }
    }

    // Crisp luminous falling grain stream through the neck
    let stream_end = cy + h - 5.5 - pile_h;
    if stream_end > cy {
        let len = (stream_end - (cy - 2.0)).max(1.0);
        for i in 0..((len * 1.1) as usize) {
            let frac = ((i as f64 / (len * 1.1)) + clock * 0.9).rem_euclid(1.0);
            let sy = cy - 2.0 + frac * len;
            let wob = (sy * 0.25 + clock * 5.0).sin() * 0.6;
            buf.plot(cx + wob, sy, 0.96, p.highlight);
        }
        buf.plot_glow(cx, stream_end, 0.95, p.highlight);
    }

    draw_signal_overlays(buf, cx, cy, r_core * 1.2, signals, p.verified, p.failure);
}

/// Saturn — banded bronze globe with limb shading and icy rings split by the Cassini division.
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
    let tilt = -18.0 * PI / 180.0;
    let cos_t = tilt.cos();
    let sin_t = tilt.sin();
    let rot = |lx: f64, ly: f64| -> (f64, f64) {
        (cx + lx * cos_t - ly * sin_t, cy + lx * sin_t + ly * cos_t)
    };

    draw_stars(buf, seed, clock, 85, p.muted, p.highlight, 1.0, 0.015);

    let planet_r = (buf.dot_w.min(buf.dot_h) as f64 * 0.22).max(r_core * 0.95);
    let ring_max = (buf.dot_w as f64 * 0.48).min(planet_r * 2.55);
    let ring_min = planet_r * 1.28;
    let open = signals.splash_progress.map_or(1.0, |s| 0.35 + s * 0.65);

    // Draw a ring band slice (far=true behind globe, far=false in front)
    let draw_rings = |buf: &mut DotBuffer, far_pass: bool| {
        let bands = 18;
        for b_idx in 0..bands {
            let f = b_idx as f64 / (bands - 1) as f64;
            // Razor-clear Cassini division gap
            if (0.58..0.67).contains(&f) {
                continue;
            }
            let rad = (ring_min + f * (ring_max - ring_min)) * open;
            let (col, bright) = if f < 0.16 {
                (p.secondary, 0.38) // C ring (faint inner)
            } else if f < 0.58 {
                (
                    if b_idx % 2 == 0 {
                        p.highlight
                    } else {
                        p.primary
                    },
                    0.92 - (f - 0.36).abs() * 0.3,
                ) // B ring (bright dense)
            } else if f < 0.93 {
                (p.secondary, 0.72) // A ring (icy blue-silver)
            } else {
                (p.highlight, 0.48) // F ring outer thread
            };
            let steps = 260;
            for i in 0..=steps {
                let a = (i as f64 / steps as f64) * PI * 2.0 + clock * 0.18;
                let is_far = a.sin() < 0.0;
                if is_far != far_pass {
                    continue;
                }
                let shimmer = 0.85 + 0.15 * (a * 6.0 - clock * 0.5).sin();
                let lx = a.cos() * rad;
                let ly = a.sin() * rad * 0.28;
                let (px, py) = rot(lx, ly);
                buf.plot(
                    px,
                    py,
                    bright * shimmer * if far_pass { 0.84 } else { 1.0 },
                    col,
                );
            }
        }
    };

    // 1. Far rings behind globe
    draw_rings(buf, true);

    // 2. Smooth banded bronze sphere (oblate slightly like Saturn!)
    let rx = planet_r;
    let ry = planet_r * 0.90;
    buf.erase_ellipse(cx, cy, rx, ry);
    let mut dy = -ry;
    while dy <= ry {
        let yn = dy / ry;
        let half_x = (1.0 - yn * yn).max(0.0).sqrt() * rx;
        let lat_band = (yn * 9.5).sin();
        let lat_col = if lat_band > 0.35 {
            p.highlight
        } else if lat_band > -0.25 {
            p.primary
        } else {
            p.secondary
        };
        let mut dx = -half_x;
        while dx <= half_x {
            let xn = dx / rx;
            let nz = (1.0 - xn * xn - yn * yn).max(0.0).sqrt();
            // Sunlit from upper-right; smooth terminator shadow on lower-left
            let light = (xn * 0.52 - yn * 0.28 + nz * 0.65).clamp(0.14, 1.0);
            let col = if light > 0.82 { p.highlight } else { lat_col };
            let (px, py) = rot(dx, dy);
            buf.plot(px, py, light, col);
            dx += 1.0;
        }
        dy += 1.0;
    }

    // Fine rim highlight on sunlit limb
    buf.draw_arc(
        cx,
        cy,
        rx,
        ry,
        -PI * 0.55,
        PI * 0.32,
        0.72,
        p.highlight,
        80,
        tilt,
    );

    // 3. Near rings sweeping in front of globe
    draw_rings(buf, false);

    draw_signal_overlays(buf, cx, cy, r_core, signals, p.verified, p.failure);
}

/// 8. CLOCKWORK — Bold interlocking toothed brass gears, riveted hubs, escapement anchor, and sweep hands.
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
    draw_stars(buf, seed, clock, 28, p.muted, p.highlight, 0.45, 0.0);

    let draw_gear = |buf: &mut DotBuffer,
                     gx: f64,
                     gy: f64,
                     gr: f64,
                     teeth: usize,
                     angle: f64,
                     col: Rgb,
                     hub_col: Rgb| {
        let inner_r = gr * 0.78;
        let outer_r = gr * 1.16;
        // Solid machined rim annulus
        let mut dy = -gr;
        while dy <= gr {
            let mut dx = -gr;
            while dx <= gr {
                let d = dx.hypot(dy);
                if d >= inner_r && d <= gr {
                    let rim_b = if d > gr * 0.92 { 0.92 } else { 0.72 };
                    buf.plot(
                        gx + dx,
                        gy + dy,
                        rim_b,
                        if d > gr * 0.94 { hub_col } else { col },
                    );
                }
                dx += 1.0;
            }
            dy += 1.0;
        }
        // Crisp trapezoidal gear teeth
        for i in 0..teeth {
            let a_mid = angle + (i as f64 / teeth as f64) * PI * 2.0;
            let half_base = PI / teeth as f64 * 0.56;
            let half_tip = PI / teeth as f64 * 0.34;
            let p0 = (
                gx + (a_mid - half_base).cos() * gr,
                gy + (a_mid - half_base).sin() * gr,
            );
            let p1 = (
                gx + (a_mid - half_tip).cos() * outer_r,
                gy + (a_mid - half_tip).sin() * outer_r,
            );
            let p2 = (
                gx + (a_mid + half_tip).cos() * outer_r,
                gy + (a_mid + half_tip).sin() * outer_r,
            );
            let p3 = (
                gx + (a_mid + half_base).cos() * gr,
                gy + (a_mid + half_base).sin() * gr,
            );
            buf.draw_thick_line(p0.0, p0.1, p1.0, p1.1, 1.4, 0.9, col);
            buf.draw_thick_line(p1.0, p1.1, p2.0, p2.1, 1.6, 0.96, hub_col);
            buf.draw_thick_line(p2.0, p2.1, p3.0, p3.1, 1.4, 0.9, col);
        }
        // 5 machined spokes
        for s in 0..5 {
            let sa = angle + (s as f64 / 5.0) * PI * 2.0;
            buf.draw_thick_line(
                gx + sa.cos() * gr * 0.25,
                gy + sa.sin() * gr * 0.25,
                gx + sa.cos() * (inner_r + 1.0),
                gy + sa.sin() * (inner_r + 1.0),
                2.4,
                0.82,
                col,
            );
        }
        // Central riveted axle hub
        buf.draw_filled_circle(gx, gy, gr * 0.28, 0.9, hub_col);
        buf.erase_ellipse(gx, gy, gr * 0.11, gr * 0.11);
        buf.draw_arc(
            gx,
            gy,
            gr * 0.12,
            gr * 0.12,
            0.0,
            PI * 2.0,
            0.95,
            p.highlight,
            40,
            0.0,
        );
    };

    let scale = (buf.dot_w.min(buf.dot_h) as f64) * 0.0125;
    let r1 = (scale * 19.0).max(r_core * 0.85);
    let r2 = r1 * (10.0 / 16.0);
    let dist = r1 + r2 + r1 * 0.14;
    let mesh_angle: f64 = -0.34;
    let g1x = cx - dist * 0.34 * mesh_angle.cos();
    let g1y = cy - dist * 0.34 * mesh_angle.sin();
    let g2x = g1x + dist * mesh_angle.cos();
    let g2y = g1y + dist * mesh_angle.sin();

    // Subtle outer watchmaker dial bezel
    let bezel_r = (buf.dot_w.min(buf.dot_h) as f64) * 0.45;
    buf.draw_arc(
        cx,
        cy,
        bezel_r,
        bezel_r * 0.98,
        0.0,
        PI * 2.0,
        0.34,
        p.secondary,
        180,
        0.0,
    );
    for h_tick in 0..12 {
        let a = h_tick as f64 * PI / 6.0;
        buf.draw_line(
            cx + a.cos() * bezel_r * 0.93,
            cy + a.sin() * bezel_r * 0.91,
            cx + a.cos() * bezel_r,
            cy + a.sin() * bezel_r * 0.98,
            0.55,
            p.primary,
            0,
        );
    }

    // Discrete mechanical escapement tick-tock
    let tick_i = (clock * 2.0).floor();
    let frac = clock * 2.0 - tick_i;
    let tick_ease = tick_i + (frac * 3.0).min(1.0).powf(0.45) * 0.12;
    let theta1 = tick_ease * (PI * 2.0 / 16.0);
    let theta2 = -theta1 * (16.0 / 10.0) + PI / 10.0;

    draw_gear(buf, g1x, g1y, r1, 16, theta1, p.primary, p.highlight);
    draw_gear(buf, g2x, g2y, r2, 10, theta2, p.secondary, p.primary);

    // Rocking escapement anchor above main gear
    let pivot_x = g1x;
    let pivot_y = g1y - r1 * 1.48;
    let rock = (tick_i.rem_euclid(2.0) * 2.0 - 1.0) * 0.18;
    let left_tip = (
        pivot_x + (-2.4 + rock).cos() * r1 * 0.48,
        pivot_y + (-2.4 + rock).sin() * r1 * 0.48,
    );
    let right_tip = (
        pivot_x + (-0.7 + rock).cos() * r1 * 0.48,
        pivot_y + (-0.7 + rock).sin() * r1 * 0.48,
    );
    buf.draw_thick_line(
        pivot_x,
        pivot_y,
        left_tip.0,
        left_tip.1,
        1.5,
        0.9,
        p.highlight,
    );
    buf.draw_thick_line(
        pivot_x,
        pivot_y,
        right_tip.0,
        right_tip.1,
        1.5,
        0.9,
        p.highlight,
    );
    buf.plot_glow(pivot_x, pivot_y, 0.95, p.highlight);

    // Crisp aligned pointer hand sweeping main gear
    let hand_a = -PI / 2.0 + clock * 0.25;
    buf.draw_thick_line(
        g1x,
        g1y,
        g1x + hand_a.cos() * r1 * 1.28,
        g1y + hand_a.sin() * r1 * 1.28,
        1.6,
        1.0,
        p.highlight,
    );

    draw_signal_overlays(buf, cx, cy, r_core, signals, p.verified, p.failure);
}

/// Butterfly — morpho butterfly with veined wings, rim dots, and assembling fragment splash.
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
    draw_stars(buf, seed, clock, 50, p.muted, p.highlight, 0.72, 0.015);
    let assemble = signals.splash_progress.map_or(1.0, |s| s.powf(0.6));
    let flap = 0.80 + 0.20 * (clock * 1.4).cos();
    let max_span = (buf.dot_w.min(buf.dot_h) as f64) * 0.145;
    let mut rng = Rng::new(seed.wrapping_add(909));
    let w = buf.dot_w as f64;
    let h = buf.dot_h as f64;

    // Parametric butterfly wing curve (Temple Fay equation)
    let wing_pt = |t: f64, radial_fill: f64| -> (f64, f64) {
        let rad = t.cos().exp() - 2.0 * (4.0 * t).cos() + (t / 12.0).sin().powi(5);
        let scale = max_span * radial_fill;
        (t.sin() * rad * scale * flap, -t.cos() * rad * scale * 0.92)
    };

    // Dense interior iridescent crystalline wing surface (multiple concentric fill shells)
    for shell in 1..=10 {
        let rf = shell as f64 / 10.0;
        let is_edge = shell == 10;
        let is_inner_band = (0.72..0.90).contains(&rf);
        let samples = 420;
        for i in 0..samples {
            let t = (i as f64 / samples as f64) * PI * 2.0;
            let (tx, ty) = wing_pt(t, rf);
            let col = if is_edge {
                p.highlight
            } else if is_inner_band || rf > 0.42 {
                p.primary
            } else {
                p.secondary
            };
            let b = if is_edge {
                0.96
            } else if rf < 0.3 {
                0.78
            } else {
                0.42 + rf * 0.44
            };
            if assemble >= 0.99 {
                buf.plot(cx + tx, cy + ty, b, col);
            } else {
                let sx = (rng.next_f64() - 0.5) * w * 0.9;
                let sy = (rng.next_f64() - 0.5) * h * 0.9;
                buf.plot(
                    cx + tx * assemble + sx * (1.0 - assemble),
                    cy + ty * assemble + sy * (1.0 - assemble),
                    b,
                    col,
                );
            }
        }
    }

    // Crisp glowing wing veins radiating from thorax to outer scalloped margins
    if assemble > 0.55 {
        for v in 0..16 {
            let t = (v as f64 / 16.0) * PI * 2.0;
            let (ex, ey) = wing_pt(t, 0.98);
            if ex.hypot(ey) < max_span * 1.1 {
                continue;
            }
            buf.draw_line(
                cx,
                cy,
                cx + ex * assemble,
                cy + ey * assemble,
                0.62 * assemble,
                p.highlight,
                0,
            );
            // Tiny luminous rim pearl dots on wing tips
            buf.plot_glow(
                cx + ex * assemble,
                cy + ey * assemble,
                0.85 * assemble,
                p.highlight,
            );
        }
    }

    // Sleek central body (thorax + tapered abdomen) + curved delicate antennae
    let body_h = max_span * 1.55;
    buf.draw_thick_line(
        cx,
        cy - body_h * 0.52,
        cx,
        cy + body_h * 0.72,
        2.6,
        0.96,
        p.highlight,
    );
    for side in [-1.0_f64, 1.0] {
        for s in 0..22 {
            let t = s as f64 / 21.0;
            let ax = cx + side * (t * 0.95).powf(0.85) * max_span * 0.85 * flap;
            let ay = cy - body_h * 0.52 - t * max_span * 0.92;
            buf.plot(ax, ay, 0.85, p.primary);
            if s == 21 {
                buf.plot_glow(ax, ay, 0.95, p.highlight);
            }
        }
    }

    draw_signal_overlays(buf, cx, cy, r_core, signals, p.verified, p.failure);
}

/// Nebula — volumetric fBM cosmic gas clouds with dark dust rift and constellation web.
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
    draw_stars(buf, seed, clock, 110, p.muted, p.highlight, 1.0, 0.02);

    let bloom = signals.splash_progress.map_or(1.0, |s| 0.25 + s * 0.75);
    let breathe = 1.0 + 0.05 * (clock * 0.65).sin();
    let drift_x = clock * 0.14;
    let drift_y = -clock * 0.06;
    let inv_rx = 1.0 / ((buf.dot_w as f64 * 0.44) * bloom * breathe).max(1.0);
    let inv_ry = 1.0 / ((buf.dot_h as f64 * 0.42) * bloom * breathe).max(1.0);

    // Volumetric fBM density field filling smoothly with dark dust lanes carved naturally
    for y in 0..buf.dot_h {
        let ny = (y as f64 - cy) * inv_ry;
        if ny.abs() > 1.25 {
            continue;
        }
        for x in 0..buf.dot_w {
            let nx = (x as f64 - cx) * inv_rx;
            let dist = (nx * nx + ny * ny).sqrt();
            if dist > 1.25 {
                continue;
            }
            let radial = (1.0 - dist / 1.25).powf(1.25);
            let n1 = fbm2(
                nx * 2.2 + drift_x,
                ny * 2.2 + drift_y,
                seed.wrapping_add(1010),
            );
            let n2 = fbm2(
                nx * 3.1 - drift_x * 0.7 + 4.3,
                ny * 2.6 + drift_y * 0.8 + 1.9,
                seed.wrapping_add(2020),
            );
            let density = (n1 * 0.65 + n2 * 0.35) * radial;
            // Carve crisp dark cosmic dust lane filament across center
            let rift = ((ny + 0.18 * (nx * 3.0 + clock * 0.15).sin()).abs() * 6.0).min(1.0);
            let final_d = density * (0.35 + 0.65 * rift);
            if final_d < 0.25 {
                continue;
            }
            let col = if final_d > 0.56 {
                p.highlight
            } else if n1 >= n2 {
                p.primary
            } else {
                p.secondary
            };
            let b = ((final_d - 0.23) * 1.95).clamp(0.18, 0.96);
            buf.plot(x as f64, y as f64, b, col);
        }
    }

    // Crisp luminous constellation overlay anchored across the blooming nebula
    let scale = buf.dot_w.min(buf.dot_h) as f64 * 0.36 * bloom;
    let nodes = [
        (cx - scale * 0.95, cy - scale * 0.22),
        (cx - scale * 0.32, cy - scale * 0.68),
        (cx + scale * 0.26, cy - scale * 0.14),
        (cx + scale * 0.82, cy - scale * 0.42),
        (cx + scale * 0.56, cy + scale * 0.52),
    ];
    for i in 0..nodes.len() - 1 {
        buf.draw_line(
            nodes[i].0,
            nodes[i].1,
            nodes[i + 1].0,
            nodes[i + 1].1,
            0.52,
            p.highlight,
            4,
        );
    }
    for (idx, n) in nodes.iter().enumerate() {
        buf.plot_spark(n.0, n.1, if idx == 2 { 3.5 } else { 2.5 }, 1.0, p.highlight);
    }

    let _ = TILT_EH;
    draw_signal_overlays(buf, cx, cy, r_core, signals, p.verified, p.failure);
}
