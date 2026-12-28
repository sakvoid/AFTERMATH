//! Deterministic 2x4 sub-character dot-grid framebuffer producing Braille or ASCII cells.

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
}

/// Deterministic Mulberry32 PRNG matching the reference TypeScript implementation.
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
            palette: Vec::with_capacity(16),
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

    pub fn plot_glow(&mut self, x: f64, y: f64, brightness: f64, color: Rgb) {
        self.plot(x, y, brightness, color);
        self.plot(x + 1.0, y, brightness * 0.55, color);
        self.plot(x, y + 1.0, brightness * 0.55, color);
        self.plot(x - 1.0, y, brightness * 0.45, color);
        self.plot(x, y - 1.0, brightness * 0.45, color);
    }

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

    pub fn flush(&self, mode: RenderGlyphMode, fallback: Rgb) -> RenderedSceneGrid {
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
                        if b > 0.12 {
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
                        if sum_b <= 0.12 {
                            ' '
                        } else {
                            let norm = (sum_b / 4.2).min(1.0);
                            let idx = (norm * (ASCII_RAMP.len() - 1) as f32)
                                .round()
                                .clamp(1.0, (ASCII_RAMP.len() - 1) as f32)
                                as usize;
                            ASCII_RAMP[idx] as char
                        }
                    }
                };
                let fg = if best_col >= 0 {
                    self.palette
                        .get(best_col as usize)
                        .copied()
                        .unwrap_or(fallback)
                } else {
                    fallback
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
