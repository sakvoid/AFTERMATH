import { useEffect, useRef } from 'react';
import type { MotionMode, SceneSignals, ThemeId } from '../engine/types';
import { renderScene } from '../scenes/renderer';
import { getThemeById } from '../scenes/themes';

interface SceneCanvasProps {
  themeId: ThemeId;
  seed: number;
  motion: MotionMode;
  paused: boolean;
  fps: number;
  signals: SceneSignals;
  className?: string;
  compact?: boolean;
  testId?: string;
}

/**
 * High-DPI terminal Braille / ASCII canvas renderer.
 * Runs a capped RAF loop without calling React setState per frame.
 * Pauses automatically on reduced/off motion, hidden tab, or explicit freeze ('p').
 */
export function SceneCanvas({
  themeId,
  seed,
  motion,
  paused,
  fps,
  signals,
  className = '',
  compact = false,
  testId = 'scene-canvas',
}: SceneCanvasProps) {
  const containerRef = useRef<HTMLDivElement>(null);
  const canvasRef = useRef<HTMLCanvasElement>(null);

  // Store changing props in refs so the animation loop never tears down
  const stateRef = useRef({ themeId, seed, motion, paused, fps, signals, compact });
  stateRef.current = { themeId, seed, motion, paused, fps, signals, compact };

  const clockRef = useRef(0);
  const lastDrawMsRef = useRef(0);

  // Immediate redraw whenever visual props or discrete signals change
  const drawFrameRef = useRef<(timeSec: number) => void>(() => {});

  useEffect(() => {
    const draw = (timeSec: number) => {
      const container = containerRef.current;
      const canvas = canvasRef.current;
      if (!container || !canvas) return;

      const rect = container.getBoundingClientRect();
      if (rect.width < 20 || rect.height < 20) return;

      const { themeId: tid, seed: s, signals: sig, compact: isCompact } = stateRef.current;
      const theme = getThemeById(tid);
      const dpr = Math.min(2, window.devicePixelRatio || 1);
      const w = Math.floor(rect.width);
      const h = Math.floor(rect.height);

      if (canvas.width !== Math.floor(w * dpr) || canvas.height !== Math.floor(h * dpr)) {
        canvas.width = Math.floor(w * dpr);
        canvas.height = Math.floor(h * dpr);
      }

      const ctx = canvas.getContext('2d');
      if (!ctx) return;

      ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
      ctx.fillStyle = sig.highContrast ? '#000000' : theme.palette.bg;
      ctx.fillRect(0, 0, w, h);

      // Compute terminal character grid sizing keeping last column safe from auto-wrap
      const fontSize = isCompact ? 11 : w > 520 ? 13 : 12;
      const cellW = fontSize * 0.62;
      const cellH = fontSize * 1.05;
      const cols = Math.max(12, Math.floor((w - 12) / cellW));
      const rows = Math.max(8, Math.floor((h - 12) / cellH));

      const grid = renderScene(tid, cols, rows, timeSec, s, sig);

      ctx.font = `${fontSize}px "JetBrains Mono", ui-monospace, "Cascadia Mono", Menlo, monospace`;
      ctx.textBaseline = 'top';
      ctx.textAlign = 'left';

      const offsetX = Math.floor((w - cols * cellW) / 2);
      const offsetY = Math.floor((h - rows * cellH) / 2);

      for (let r = 0; r < grid.rowCount; r += 1) {
        const line = grid.rows[r];
        const rowColors = grid.colors[r];
        const y = offsetY + r * cellH;
        for (let c = 0; c < grid.cols; c += 1) {
          const ch = line[c];
          if (ch === ' ') continue;
          ctx.fillStyle = rowColors[c];
          ctx.fillText(ch, offsetX + c * cellW, y);
        }
      }
    };

    drawFrameRef.current = draw;
    draw(clockRef.current);

    let rafId = 0;
    let lastTick = performance.now();

    const loop = (now: number) => {
      rafId = requestAnimationFrame(loop);
      const { motion: m, paused: p, fps: targetFps, signals: sig } = stateRef.current;

      // Static frame when motion off/reduced, paused, or tab hidden (unless splash is actively playing)
      const isSplash = sig.splashProgress !== undefined;
      if (!isSplash && (m !== 'full' || p || document.hidden)) {
        lastTick = now;
        return;
      }

      const frameInterval = 1000 / Math.max(4, Math.min(24, targetFps));
      if (now - lastDrawMsRef.current < frameInterval) {
        return;
      }

      const dt = Math.min(0.1, (now - lastTick) / 1000);
      lastTick = now;
      lastDrawMsRef.current = now;
      clockRef.current += dt;
      draw(clockRef.current);
    };

    rafId = requestAnimationFrame(loop);

    const ro = new ResizeObserver(() => {
      draw(clockRef.current);
    });
    if (containerRef.current) ro.observe(containerRef.current);

    return () => {
      cancelAnimationFrame(rafId);
      ro.disconnect();
    };
  }, []);

  // Re-paint immediately on discrete signal/theme/scrub updates (even when motion is paused or reduced)
  useEffect(() => {
    drawFrameRef.current(clockRef.current);
  }, [themeId, seed, motion, paused, signals.evidence, signals.lastVerdict, signals.scrubProgress, signals.discardedRatio, signals.glyphMode, signals.highContrast, signals.sessionState, signals.splashProgress]);

  return (
    <div
      ref={containerRef}
      className={`relative w-full h-full overflow-hidden ${className}`}
      aria-label={`${getThemeById(themeId).name} ASCII and Braille scene`}
    >
      <canvas
        ref={canvasRef}
        data-testid={testId}
        data-theme={themeId}
        data-glyph={signals.glyphMode}
        className="block w-full h-full"
      />
    </div>
  );
}
