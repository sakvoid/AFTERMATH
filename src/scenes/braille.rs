//! Deterministic 2x4 sub-character dot-grid framebuffer producing Braille or ASCII cells
//! with smooth brightness-weighted foreground shading for atmospheric depth.

const BRAILLE_BITS: [[u8; 2]; 4] = [[0x01, 0x08], [0x02, 0x10], [0x04, 0x20], [0x40, 0x80]];
const ASCII_RAMP: &[u8] = b" .:-=+*#%@";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rgb {
    pub r: u8,
    pub g: u8,
    pub b: u8,
}

impl Rgb {
    pub const fn new(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b }
    }

    /// Linearly blend `self` toward `other` by `t` in `[0.0, 1.0]`.
    pub fn lerp(self, other: Rgb, t: f64) -> Rgb {
        let t = t.clamp(0.0, 1.0);
        let r = (self.r as f64 * (1.0 - t) + other.r as f64 * t).round() as u8;
        let g = (self.g as f64 * (1.0 - t) + other.g as f64 * t).round() as u8;
        let b = (self.b as f64 * (1.0 - t) + other.b as f64 * t).round() as u8;
        Rgb { r, g, b }
    }
}

/// Deterministic Mulberry32 PRNG matching the reference specification.
#[derive(Debug, Clone)]
pub struct Rng {
    state: u32,
}

impl Rng {
    pub fn new(seed: u64) -> Self {
        Self {
            state: (seed & 0xffff_ffff) as u32,
        }
    }

    pub fn next_f64(&mut self) -> f64 {
        self.state = self.state.wrapping_add(0x6d2b_79f5);
        let mut t = self.state;
        t = (t ^ (t >> 15)).wrapping_mul(1 | t);
        t = (t.wrapping_add((t ^ (t >> 7)).wrapping_mul(61 | t))) ^ t;
        let out = t ^ (t >> 14);
        (out as f64) / 4_294_967_296.0
    }
}

/// Fast deterministic 2D lattice hash in `[0.0, 1.0]`.
fn hash2(ix: i32, iy: i32, seed: u64) -> f64 {
    let mut h = (ix as u32)
        .wrapping_mul(0x27d4_eb2d)
        .wrapping_add((iy as u32).wrapping_mul(0x1656_67b1))
        .wrapping_add(seed as u32);
    h = (h ^ (h >> 15)).wrapping_mul(0x85eb_ca6b);
    h = (h ^ (h >> 13)).wrapping_mul(0xc2b2_ae35);
    ((h ^ (h >> 16)) as f64) / 4_294_967_296.0
}

/// Smooth bilinear value noise in `[0.0, 1.0]`.
pub fn value_noise2(x: f64, y: f64, seed: u64) -> f64 {
    let ix = x.floor() as i32;
    let iy = y.floor() as i32;
    let fx = x - ix as f64;
    let fy = y - iy as f64;
    let u = fx * fx * (3.0 - 2.0 * fx);
    let v = fy * fy * (3.0 - 2.0 * fy);
    let a = hash2(ix, iy, seed);
    let b = hash2(ix + 1, iy, seed);
    let c = hash2(ix, iy + 1, seed);
    let d = hash2(ix + 1, iy + 1, seed);
    a * (1.0 - u) * (1.0 - v) + b * u * (1.0 - v) + c * (1.0 - u) * v + d * u * v
}

/// 4-octave fractal Brownian motion noise in `[0.0, 1.0]`.
pub fn fbm2(x: f64, y: f64, seed: u64) -> f64 {
    let mut total = 0.0;
    let mut amp = 0.52;
    let mut freq = 1.0;
    let mut norm = 0.0;
    for oct in 0..4 {
        total += value_noise2(x * freq, y * freq, seed.wrapping_add(oct * 131)) * amp;
        norm += amp;
        amp *= 0.5;
        freq *= 2.05;
    }
    total / norm
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RenderedCell {
    pub ch: char,
    pub fg: Rgb,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RenderedSceneGrid {
    pub cols: usize,
    pub rows: usize,
    pub cells: Vec<RenderedCell>,
}

impl RenderedSceneGrid {
    pub fn cell(&self, col: usize, row: usize) -> Option<&RenderedCell> {
        if col >= self.cols || row >= self.rows {
            None
        } else {
            self.cells.get(row * self.cols + col)
        }
    }

    pub fn to_plain_rows(&self) -> Vec<String> {
        let mut out = Vec::with_capacity(self.rows);
        for r in 0..self.rows {
            let mut line = String::with_capacity(self.cols * 3);
            for c in 0..self.cols {
                line.push(self.cells[r * self.cols + c].ch);
            }
            out.push(line);
        }
        out
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RenderGlyphMode {
    Braille,
    Ascii,
}

pub struct DotBuffer {
    pub cols: usize,
    pub rows: usize,
    pub dot_w: usize,
    pub dot_h: usize,
    intensity: Vec<f32>,
    color_idx: Vec<i16>,
    palette: Vec<Rgb>,
}

impl DotBuffer {
    pub fn new(cols: usize, rows: usize) -> Self {
        let cols = cols.max(1);
        let rows = rows.max(1);
        let dot_w = cols * 2;
        let dot_h = rows * 4;
        let size = dot_w * dot_h;
        Self {
            cols,
            rows,
            dot_w,
            dot_h,
            intensity: vec![0.0; size],
            color_idx: vec![-1; size],
            palette: Vec::with_capacity(32),
        }
    }

    fn register_color(&mut self, color: Rgb) -> i16 {
        if let Some(pos) = self.palette.iter().position(|c| *c == color) {
            return pos as i16;
        }
        let idx = self.palette.len();
        if idx < i16::MAX as usize {
            self.palette.push(color);
            idx as i16
        } else {
            0
        }
    }

    pub fn plot(&mut self, x: f64, y: f64, brightness: f64, color: Rgb) {
        if !x.is_finite() || !y.is_finite() || brightness <= 0.04 {
            return;
        }
        let ix = x.round() as isize;
        let iy = y.round() as isize;
        if ix < 0 || iy < 0 || ix >= self.dot_w as isize || iy >= self.dot_h as isize {
            return;
        }
        let clamped = brightness.min(1.0) as f32;
        let idx = (iy as usize) * self.dot_w + (ix as usize);
        if clamped >= self.intensity[idx] {
            self.intensity[idx] = clamped;
            self.color_idx[idx] = self.register_color(color);
        }
    }

    /// Additive-feeling soft glow dot (max blend on brighter halo).
    pub fn plot_glow(&mut self, x: f64, y: f64, brightness: f64, color: Rgb) {
        self.plot(x, y, brightness, color);
        self.plot(x + 1.0, y, brightness * 0.62, color);
        self.plot(x - 1.0, y, brightness * 0.62, color);
        self.plot(x, y + 1.0, brightness * 0.62, color);
        self.plot(x, y - 1.0, brightness * 0.62, color);
        self.plot(x + 1.0, y + 1.0, brightness * 0.34, color);
        self.plot(x - 1.0, y - 1.0, brightness * 0.34, color);
        self.plot(x + 1.0, y - 1.0, brightness * 0.34, color);
        self.plot(x - 1.0, y + 1.0, brightness * 0.34, color);
    }

    /// Tiny crisp four-point star sparkle for hero stars & glints.
    pub fn plot_spark(&mut self, x: f64, y: f64, arm: f64, brightness: f64, color: Rgb) {
        self.plot_glow(x, y, brightness, color);
        let steps = (arm.ceil() as usize).max(1);
        for s in 1..=steps {
            let f = (1.0 - s as f64 / (steps as f64 + 0.5)) * brightness * 0.82;
            self.plot(x + s as f64, y, f, color);
            self.plot(x - s as f64, y, f, color);
            self.plot(x, y + s as f64 * 0.85, f * 0.9, color);
            self.plot(x, y - s as f64 * 0.85, f * 0.9, color);
        }
    }

    /// Opaque elliptical cutout (for black hole shadow, eclipsing moon, planet limb).
    pub fn erase_ellipse(&mut self, cx: f64, cy: f64, rx: f64, ry: f64) {
        let x0 = (cx - rx - 1.0).floor().max(0.0) as usize;
        let x1 = (cx + rx + 1.0).ceil().min((self.dot_w - 1) as f64) as usize;
        let y0 = (cy - ry - 1.0).floor().max(0.0) as usize;
        let y1 = (cy + ry + 1.0).ceil().min((self.dot_h - 1) as f64) as usize;
        let inv_rx2 = 1.0 / (rx * rx).max(1e-4);
        let inv_ry2 = 1.0 / (ry * ry).max(1e-4);

        for y in y0..=y1 {
            let dy = (y as f64) - cy;
            let dy2 = dy * dy * inv_ry2;
            let row_off = y * self.dot_w;
            for x in x0..=x1 {
                let dx = (x as f64) - cx;
                if dx * dx * inv_rx2 + dy2 <= 1.0 {
                    let idx = row_off + x;
                    self.intensity[idx] = 0.0;
                    self.color_idx[idx] = -1;
                }
            }
        }
    }

    /// Thick line segment between two sub-pixel coordinates.
    #[allow(clippy::too_many_arguments)]
    pub fn draw_line(
        &mut self,
        x0: f64,
        y0: f64,
        x1: f64,
        y1: f64,
        brightness: f64,
        color: Rgb,
        dash_period: usize,
    ) {
        let dx = x1 - x0;
        let dy = y1 - y0;
        let steps = (dx.hypot(dy).ceil() as usize).max(1);
        for i in 0..=steps {
            if dash_period > 0 && (i / dash_period) % 2 == 1 {
                continue;
            }
            let t = (i as f64) / (steps as f64);
            self.plot(x0 + dx * t, y0 + dy * t, brightness, color);
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn draw_thick_line(
        &mut self,
        x0: f64,
        y0: f64,
        x1: f64,
        y1: f64,
        thickness: f64,
        brightness: f64,
        color: Rgb,
    ) {
        let dx = x1 - x0;
        let dy = y1 - y0;
        let len = dx.hypot(dy).max(1e-4);
        let nx = -dy / len;
        let ny = dx / len;
        let half = (thickness * 0.5).max(0.0);
        let layers = (half * 2.0).ceil() as i32;
        for l in -layers..=layers {
            let off = (l as f64) * 0.5;
            if off.abs() <= half {
                let falloff = 1.0 - (off.abs() / (half + 0.5)) * 0.25;
                self.draw_line(
                    x0 + nx * off,
                    y0 + ny * off,
                    x1 + nx * off,
                    y1 + ny * off,
                    brightness * falloff,
                    color,
                    0,
                );
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn draw_arc(
        &mut self,
        cx: f64,
        cy: f64,
        rx: f64,
        ry: f64,
        start_rad: f64,
        end_rad: f64,
        brightness: f64,
        color: Rgb,
        steps: usize,
        rotation: f64,
    ) {
        let steps = steps.max(1);
        let cos_r = rotation.cos();
        let sin_r = rotation.sin();
        for i in 0..=steps {
            let a = start_rad + (end_rad - start_rad) * (i as f64) / (steps as f64);
            let lx = a.cos() * rx;
            let ly = a.sin() * ry;
            let px = cx + lx * cos_r - ly * sin_r;
            let py = cy + lx * sin_r + ly * cos_r;
            self.plot(px, py, brightness, color);
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn draw_filled_circle(&mut self, cx: f64, cy: f64, r: f64, brightness: f64, color: Rgb) {
        let x0 = (cx - r).floor().max(0.0) as usize;
        let x1 = (cx + r).ceil().min((self.dot_w - 1) as f64) as usize;
        let y0 = (cy - r).floor().max(0.0) as usize;
        let y1 = (cy + r).ceil().min((self.dot_h - 1) as f64) as usize;
        let r2 = r * r;
        for y in y0..=y1 {
            let dy = y as f64 - cy;
            for x in x0..=x1 {
                let dx = x as f64 - cx;
                if dx * dx + dy * dy <= r2 {
                    self.plot(x as f64, y as f64, brightness, color);
                }
            }
        }
    }

    /// Convert dot grid into Braille/ASCII cells, optionally shading foreground brightness toward `bg`.
    pub fn flush(&self, mode: RenderGlyphMode, fallback: Rgb) -> RenderedSceneGrid {
        self.flush_with_bg(mode, fallback, None)
    }

    pub fn flush_with_bg(
        &self,
        mode: RenderGlyphMode,
        fallback: Rgb,
        shade_bg: Option<Rgb>,
    ) -> RenderedSceneGrid {
        let mut cells = Vec::with_capacity(self.cols * self.rows);
        for r in 0..self.rows {
            let base_y = r * 4;
            for c in 0..self.cols {
                let base_x = c * 2;
                let mut mask = 0u8;
                let mut max_b = 0.0f32;
                let mut sum_b = 0.0f32;
                let mut best_col: i16 = -1;

                for (dy, bits_row) in BRAILLE_BITS.iter().enumerate() {
                    let row_off = (base_y + dy) * self.dot_w;
                    for (dx, bit) in bits_row.iter().enumerate() {
                        let idx = row_off + base_x + dx;
                        let b = self.intensity[idx];
                        if b > 0.14 {
                            mask |= *bit;
                            sum_b += b;
                            if b > max_b {
                                max_b = b;
                                best_col = self.color_idx[idx];
                            }
                        }
                    }
                }

                let ch = match mode {
                    RenderGlyphMode::Braille => {
                        if mask == 0 {
                            ' '
                        } else {
                            char::from_u32(0x2800 + mask as u32).unwrap_or(' ')
                        }
                    }
                    RenderGlyphMode::Ascii => {
                        if sum_b <= 0.14 {
                            ' '
                        } else {
                            let norm = (sum_b / 4.8).min(1.0);
                            let idx = (norm * (ASCII_RAMP.len() - 1) as f32)
                                .round()
                                .clamp(1.0, (ASCII_RAMP.len() - 1) as f32)
                                as usize;
                            ASCII_RAMP[idx] as char
                        }
                    }
                };
                let raw_fg = if best_col >= 0 {
                    self.palette
                        .get(best_col as usize)
                        .copied()
                        .unwrap_or(fallback)
                } else {
                    fallback
                };
                let fg = match shade_bg {
                    Some(bg) if mask > 0 => {
                        // Gentle gamma so subtle nebulae/stars stay rich and readable on dark terminals.
                        let weight = 0.28 + 0.72 * (max_b as f64).powf(0.75);
                        bg.lerp(raw_fg, weight)
                    }
                    _ => raw_fg,
                };
                cells.push(RenderedCell { ch, fg });
            }
        }
        RenderedSceneGrid {
            cols: self.cols,
            rows: self.rows,
            cells,
        }
    }
}
