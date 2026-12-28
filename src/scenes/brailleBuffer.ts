import type { RenderedSceneGrid } from '../engine/types';

const BRAILLE_BITS: readonly number[][] = [
  [0x01, 0x08],
  [0x02, 0x10],
  [0x04, 0x20],
  [0x40, 0x80],
];

const ASCII_RAMP = ' .:-=+*#%@';

/** Deterministic mulberry32 PRNG */
export function createRng(seed: number): () => number {
  let a = seed >>> 0;
  return () => {
    a |= 0;
    a = (a + 0x6d2b79f5) | 0;
    let t = Math.imul(a ^ (a >>> 15), 1 | a);
    t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
}

/** 2x4 sub-character dot-grid framebuffer that emits Braille or ASCII rows */
export class DotBuffer {
  readonly cols: number;
  readonly rows: number;
  readonly dotW: number;
  readonly dotH: number;
  private readonly intensity: Float32Array;
  private readonly colorIdx: Int16Array;
  private readonly palette: string[] = [];
  private readonly paletteMap = new Map<string, number>();

  constructor(cols: number, rows: number) {
    this.cols = Math.max(8, Math.floor(cols));
    this.rows = Math.max(6, Math.floor(rows));
    this.dotW = this.cols * 2;
    this.dotH = this.rows * 4;
    const size = this.dotW * this.dotH;
    this.intensity = new Float32Array(size);
    this.colorIdx = new Int16Array(size).fill(-1);
  }

  private registerColor(hex: string): number {
    const existing = this.paletteMap.get(hex);
    if (existing !== undefined) return existing;
    const idx = this.palette.length;
    this.palette.push(hex);
    this.paletteMap.set(hex, idx);
    return idx;
  }

  /** Plot a dot at sub-pixel coordinates with brightness [0..1] */
  plot(x: number, y: number, brightness: number, colorHex: string): void {
    const ix = Math.round(x);
    const iy = Math.round(y);
    if (ix < 0 || ix >= this.dotW || iy < 0 || iy >= this.dotH) return;
    if (brightness <= 0.04) return;
    const clamped = brightness > 1 ? 1 : brightness;
    const idx = iy * this.dotW + ix;
    if (clamped >= this.intensity[idx]) {
      this.intensity[idx] = clamped;
      this.colorIdx[idx] = this.registerColor(colorHex);
    }
  }

  /** Softly plot a 2x2 splash for highlights */
  plotGlow(x: number, y: number, brightness: number, colorHex: string): void {
    this.plot(x, y, brightness, colorHex);
    this.plot(x + 1, y, brightness * 0.55, colorHex);
    this.plot(x, y + 1, brightness * 0.55, colorHex);
    this.plot(x - 1, y, brightness * 0.45, colorHex);
    this.plot(x, y - 1, brightness * 0.45, colorHex);
  }

  /** Clear pixels inside an ellipse (used for opaque silhouettes like black hole / moon / planet) */
  eraseEllipse(cx: number, cy: number, rx: number, ry: number): void {
    const x0 = Math.max(0, Math.floor(cx - rx - 1));
    const x1 = Math.min(this.dotW - 1, Math.ceil(cx + rx + 1));
    const y0 = Math.max(0, Math.floor(cy - ry - 1));
    const y1 = Math.min(this.dotH - 1, Math.ceil(cy + ry + 1));
    const invRx2 = 1 / Math.max(1e-4, rx * rx);
    const invRy2 = 1 / Math.max(1e-4, ry * ry);

    for (let y = y0; y <= y1; y += 1) {
      const dy = y - cy;
      const dy2 = dy * dy * invRy2;
      for (let x = x0; x <= x1; x += 1) {
        const dx = x - cx;
        if (dx * dx * invRx2 + dy2 <= 1) {
          const idx = y * this.dotW + x;
          this.intensity[idx] = 0;
          this.colorIdx[idx] = -1;
        }
      }
    }
  }

  /** Draw a dashed or solid line between two sub-pixel points */
  drawLine(
    x0: number,
    y0: number,
    x1: number,
    y1: number,
    brightness: number,
    colorHex: string,
    dashPeriod = 0
  ): void {
    const dx = x1 - x0;
    const dy = y1 - y0;
    const steps = Math.max(1, Math.ceil(Math.hypot(dx, dy)));
    for (let i = 0; i <= steps; i += 1) {
      if (dashPeriod > 0 && Math.floor(i / dashPeriod) % 2 === 1) continue;
      const t = i / steps;
      this.plot(x0 + dx * t, y0 + dy * t, brightness, colorHex);
    }
  }

  /** Draw an elliptical ring arc */
  drawArc(
    cx: number,
    cy: number,
    rx: number,
    ry: number,
    startRad: number,
    endRad: number,
    brightness: number,
    colorHex: string,
    steps = 120,
    rotation = 0
  ): void {
    const cosR = Math.cos(rotation);
    const sinR = Math.sin(rotation);
    for (let i = 0; i <= steps; i += 1) {
      const a = startRad + ((endRad - startRad) * i) / steps;
      const lx = Math.cos(a) * rx;
      const ly = Math.sin(a) * ry;
      const px = cx + lx * cosR - ly * sinR;
      const py = cy + lx * sinR + ly * cosR;
      this.plot(px, py, brightness, colorHex);
    }
  }

  /** Convert dot grid into Braille or ASCII character rows with brightest-sample foreground color */
  flush(mode: 'braille' | 'ascii', fallbackColor: string): RenderedSceneGrid {
    const outRows: string[] = [];
    const outColors: string[][] = [];

    for (let r = 0; r < this.rows; r += 1) {
      let rowStr = '';
      const rowCols: string[] = [];
      const baseY = r * 4;

      for (let c = 0; c < this.cols; c += 1) {
        const baseX = c * 2;
        let mask = 0;
        let maxB = 0;
        let sumB = 0;
        let bestColor = -1;

        for (let dy = 0; dy < 4; dy += 1) {
          const y = baseY + dy;
          const rowOffset = y * this.dotW;
          for (let dx = 0; dx < 2; dx += 1) {
            const idx = rowOffset + baseX + dx;
            const b = this.intensity[idx];
            if (b > 0.12) {
              mask |= BRAILLE_BITS[dy][dx];
              sumB += b;
              if (b > maxB) {
                maxB = b;
                bestColor = this.colorIdx[idx];
              }
            }
          }
        }

        if (mode === 'braille') {
          rowStr += mask === 0 ? ' ' : String.fromCharCode(0x2800 + mask);
        } else {
          if (sumB <= 0.12) {
            rowStr += ' ';
          } else {
            const norm = Math.min(1, sumB / 4.2);
            const charIdx = Math.min(ASCII_RAMP.length - 1, Math.max(1, Math.round(norm * (ASCII_RAMP.length - 1))));
            rowStr += ASCII_RAMP[charIdx];
          }
        }

        rowCols.push(bestColor >= 0 ? this.palette[bestColor] : fallbackColor);
      }

      outRows.push(rowStr);
      outColors.push(rowCols);
    }

    return {
      rows: outRows,
      colors: outColors,
      cols: this.cols,
      rowCount: this.rows,
    };
  }
}
