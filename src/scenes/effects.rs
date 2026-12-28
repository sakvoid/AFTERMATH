use std::f64::consts::PI;

use crate::incident::EvidenceLabel;
use crate::scenes::braille::{DotBuffer, Rgb, Rng};
use crate::scenes::{LastVerdict, SceneSignals};

pub const TILT_EH: f64 = -12.0 * PI / 180.0;

#[allow(clippy::too_many_arguments)]
pub fn draw_stars(
    buf: &mut DotBuffer,
    seed: u64,
    clock: f64,
    count: usize,
    color_dim: Rgb,
    color_bright: Rgb,
    visibility: f64,
    drift_factor: f64,
) {
    let mut rng = Rng::new(seed.wrapping_add(17));
    let w = buf.dot_w as f64;
    let h = buf.dot_h as f64;
    for i in 0..count {
        let base_x = rng.next_f64() * w;
        let base_y = rng.next_f64() * h;
        let bright = 0.25 + rng.next_f64() * 0.65;
        let twinkle = 0.8 + 0.2 * (clock * (0.4 + rng.next_f64() * 0.7) + (i as f64) * 2.1).sin();
        let dir = if i % 3 == 0 { 1.0 } else { -0.4 };
        let x = (base_x + clock * drift_factor * dir + w * 4.0).rem_euclid(w);
        let threshold = ((i % 10) as f64) / 10.0;
        if visibility < threshold {
            continue;
        }
        let col = if bright > 0.72 {
            color_bright
        } else {
            color_dim
        };
        buf.plot(
            x,
            base_y,
            bright * twinkle * (visibility * 1.4).min(1.0),
            col,
        );
    }
}

/// Verified gold ring + 4 balanced halo anchor stars ONLY after actual verified replay results,
/// or a single calm muted rose dashed ring on failure.
pub fn draw_signal_overlays(
    buf: &mut DotBuffer,
    cx: f64,
    cy: f64,
    r: f64,
    signals: &SceneSignals,
    verified_color: Rgb,
    failure_color: Rgb,
) {
    if signals.evidence == EvidenceLabel::VerifiedForCheck
        || signals.last_verdict == LastVerdict::VerifiedPass
    {
        buf.draw_arc(
            cx,
            cy,
            r * 2.02,
            r * 1.94,
            0.0,
            PI * 2.0,
            0.88,
            verified_color,
            140,
            0.0,
        );
        buf.draw_arc(
            cx,
            cy,
            r * 2.12,
            r * 2.04,
            0.0,
            PI * 2.0,
            0.28,
            verified_color,
            90,
            0.0,
        );
        let angles = [-0.55_f64, 0.65, 2.35, 3.65];
        let mut anchors = [(0.0, 0.0); 4];
        for (idx, a) in angles.iter().enumerate() {
            let rx = r * (2.32 + ((idx % 2) as f64) * 0.22);
            let ry = r * (2.18 + (((idx + 1) % 2) as f64) * 0.16);
            anchors[idx] = (cx + a.cos() * rx, cy + a.sin() * ry);
        }
        for i in 0..4 {
            let a = anchors[i];
            let b = anchors[(i + 1) % 4];
            buf.draw_line(a.0, a.1, b.0, b.1, 0.34, verified_color, 5);
            buf.plot_glow(a.0, a.1, 0.92, verified_color);
        }
    } else if signals.last_verdict == LastVerdict::Fail {
        for i in 0..16 {
            let a0 = (i as f64 / 16.0) * PI * 2.0;
            let a1 = a0 + (PI * 2.0) / 26.0;
            buf.draw_arc(
                cx,
                cy,
                r * 1.98,
                r * 1.9,
                a0,
                a1,
                0.44,
                failure_color,
                8,
                0.0,
            );
        }
    }
}
