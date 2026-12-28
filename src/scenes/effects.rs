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
        let bright = 0.2 + rng.next_f64() * 0.72;
        let twinkle =
            0.78 + 0.22 * (clock * (0.35 + rng.next_f64() * 0.8) + (i as f64) * 2.1).sin();
        let dir = if i % 3 == 0 { 1.0 } else { -0.35 };
        let x = (base_x + clock * drift_factor * dir + w * 4.0).rem_euclid(w);
        let threshold = ((i % 12) as f64) / 12.0;
        if visibility < threshold {
            continue;
        }
        let col = if bright > 0.72 {
            color_bright
        } else {
            color_dim
        };
        if i % 23 == 0 && bright > 0.75 {
            buf.plot_spark(x, base_y, 2.0, bright * twinkle * visibility.min(1.0), col);
        } else {
            buf.plot(
                x,
                base_y,
                bright * twinkle * (visibility * 1.3).min(1.0),
                col,
            );
        }
    }
}

/// Verified gold ring + 4 balanced halo anchor stars ONLY after actual verified replay results,
/// or a calm dashed rose failure ring.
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
        let ring_rx = (r * 1.98).min(buf.dot_w as f64 * 0.45);
        let ring_ry = (r * 1.92).min(buf.dot_h as f64 * 0.45);
        buf.draw_arc(
            cx,
            cy,
            ring_rx,
            ring_ry,
            0.0,
            PI * 2.0,
            0.92,
            verified_color,
            180,
            0.0,
        );
        buf.draw_arc(
            cx,
            cy,
            ring_rx * 1.045,
            ring_ry * 1.045,
            0.0,
            PI * 2.0,
            0.35,
            verified_color,
            120,
            0.0,
        );
        let angles = [-0.58_f64, 0.62, 2.38, 3.68];
        let mut anchors = [(0.0, 0.0); 4];
        for (idx, a) in angles.iter().enumerate() {
            let rx = (ring_rx * (1.13 + ((idx % 2) as f64) * 0.08)).min(buf.dot_w as f64 * 0.47);
            let ry =
                (ring_ry * (1.09 + (((idx + 1) % 2) as f64) * 0.06)).min(buf.dot_h as f64 * 0.47);
            anchors[idx] = (cx + a.cos() * rx, cy + a.sin() * ry);
        }
        for i in 0..4 {
            let a = anchors[i];
            let b = anchors[(i + 1) % 4];
            buf.draw_line(a.0, a.1, b.0, b.1, 0.36, verified_color, 5);
            buf.plot_spark(a.0, a.1, 3.0, 0.98, verified_color);
        }
    } else if signals.last_verdict == LastVerdict::Fail {
        let ring_rx = (r * 1.92).min(buf.dot_w as f64 * 0.44);
        let ring_ry = (r * 1.88).min(buf.dot_h as f64 * 0.44);
        for i in 0..18 {
            let a0 = (i as f64 / 18.0) * PI * 2.0;
            let a1 = a0 + (PI * 2.0) / 30.0;
            buf.draw_arc(
                cx,
                cy,
                ring_rx,
                ring_ry,
                a0,
                a1,
                0.48,
                failure_color,
                10,
                0.0,
            );
        }
    }
}
