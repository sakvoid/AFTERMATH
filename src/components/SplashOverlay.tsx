import { useEffect, useState } from 'react';
import type { GlyphMode, ThemeId } from '../engine/types';
import { getThemeById } from '../scenes/themes';
import { SceneCanvas } from './SceneCanvas';

interface SplashOverlayProps {
  themeId: ThemeId;
  seed: number;
  glyphMode: GlyphMode;
  highContrast: boolean;
  onComplete: () => void;
}

const SPLASH_DURATION_MS = 2400;

/**
 * 2.4-second opening splash choreography matching §2:
 * 0.0-0.5s stars appear · 0.5-1.1s bend inward · 1.1-1.6s disk forms ·
 * 1.6-2.0s rewind briefly · 2.0-2.4s wordmark reveals & docks.
 * Any key or click skips immediately and consumes the event.
 */
export function SplashOverlay({
  themeId,
  seed,
  glyphMode,
  highContrast,
  onComplete,
}: SplashOverlayProps) {
  const [progress, setProgress] = useState(0);
  const theme = getThemeById(themeId);

  useEffect(() => {
    const start = performance.now();
    let rafId = 0;

    const tick = (now: number) => {
      const p = Math.min(1, (now - start) / SPLASH_DURATION_MS);
      setProgress(p);
      if (p >= 1) {
        onComplete();
      } else {
        rafId = requestAnimationFrame(tick);
      }
    };

    rafId = requestAnimationFrame(tick);

    const handleSkipKey = (e: KeyboardEvent) => {
      e.preventDefault();
      e.stopPropagation();
      onComplete();
    };

    window.addEventListener('keydown', handleSkipKey, true);
    return () => {
      cancelAnimationFrame(rafId);
      window.removeEventListener('keydown', handleSkipKey, true);
    };
  }, [onComplete]);

  const showWordmark = progress > 0.72;
  const wordmarkOpacity = showWordmark ? Math.min(1, (progress - 0.72) / 0.2) : 0;

  return (
    <div
      role="dialog"
      aria-label="AFTERMATH launch sequence"
      onClick={(e) => {
        e.stopPropagation();
        onComplete();
      }}
      className="fixed inset-0 z-50 flex flex-col items-center justify-center cursor-pointer"
      style={{ backgroundColor: highContrast ? '#000000' : theme.palette.bg }}
    >
      <div className="w-full h-full max-w-[960px] max-h-[620px] relative flex items-center justify-center">
        <SceneCanvas
          themeId={themeId}
          seed={seed}
          motion="full"
          paused={false}
          fps={24}
          testId="splash-canvas"
          signals={{
            sessionState: 'IDLE',
            evidence: 'observed',
            scrubProgress: 0.5,
            lastVerdict: 'none',
            discardedRatio: 0,
            trialPulse: 0,
            highContrast,
            glyphMode: glyphMode === 'ascii' ? 'ascii' : 'braille',
            splashProgress: progress,
          }}
        />
        <div
          className="absolute inset-0 flex flex-col items-center justify-end pb-14 pointer-events-none transition-opacity duration-200"
          style={{ opacity: wordmarkOpacity }}
        >
          <div
            className="am-mono text-2xl font-semibold tracking-[0.26em]"
            style={{ color: theme.palette.highlight }}
          >
            AFTERMATH
          </div>
          <div className="mt-2 text-xs tracking-wide" style={{ color: theme.palette.muted }}>
            {theme.name} · {theme.tagline}
          </div>
        </div>
      </div>

      <button
        type="button"
        onClick={(e) => {
          e.stopPropagation();
          onComplete();
        }}
        className="fixed bottom-6 right-8 text-xs am-mono px-3 py-1.5 border rounded transition-colors cursor-pointer whitespace-nowrap shrink-0"
        style={{
          color: theme.palette.muted,
          borderColor: theme.palette.border,
          backgroundColor: theme.palette.surface,
        }}
      >
        Press any key or click to skip
      </button>
    </div>
  );
}
