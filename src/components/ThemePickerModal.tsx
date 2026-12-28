import { Check, Search, X } from 'lucide-react';
import { useEffect, useMemo, useRef, useState } from 'react';
import { serializeAppearanceToml } from '../engine/policy';
import type { AppearanceConfig, GlyphMode, MotionMode, ThemeId } from '../engine/types';
import { THEMES, getThemeById } from '../scenes/themes';

interface ThemePickerModalProps {
  savedConfig: AppearanceConfig;
  previewConfig: AppearanceConfig;
  onPreviewChange: (next: AppearanceConfig) => void;
  onSave: (next: AppearanceConfig) => void;
  onCancel: () => void;
  onReplaySplash: () => void;
  activeJobNote?: string | null;
}

/**
 * Searchable Theme Picker modal (triggered via 't').
 * Previews scenes live in the main viewport without interrupting any running job.
 * Enter saves and returns; Esc cancels and restores prior appearance.
 */
export function ThemePickerModal({
  savedConfig,
  previewConfig,
  onPreviewChange,
  onSave,
  onCancel,
  onReplaySplash,
  activeJobNote,
}: ThemePickerModalProps) {
  const [query, setQuery] = useState('');
  const [showToml, setShowToml] = useState(false);
  const inputRef = useRef<HTMLInputElement>(null);

  const filtered = useMemo(() => {
    const q = query.trim().toLowerCase();
    if (!q) return THEMES;
    return THEMES.filter(
      (t) =>
        t.id.toLowerCase().includes(q) ||
        t.name.toLowerCase().includes(q) ||
        t.tagline.toLowerCase().includes(q)
    );
  }, [query]);

  const currentIdx = Math.max(
    0,
    filtered.findIndex((t) => t.id === previewConfig.theme)
  );

  useEffect(() => {
    inputRef.current?.focus();
  }, []);

  // Auto-preview first matching theme when search query narrows out the currently previewed theme
  useEffect(() => {
    if (filtered.length > 0 && !filtered.some((t) => t.id === previewConfig.theme)) {
      onPreviewChange({ ...previewConfig, theme: filtered[0].id });
    }
  }, [filtered, onPreviewChange, previewConfig]);

  useEffect(() => {
    const handleKey = (e: KeyboardEvent) => {
      const inSearch = document.activeElement === inputRef.current;

      if (e.key === 'Escape') {
        e.preventDefault();
        e.stopPropagation();
        onCancel();
        return;
      }

      if (e.key === 'Enter') {
        e.preventDefault();
        e.stopPropagation();
        const chosen = filtered[currentIdx]?.id ?? previewConfig.theme;
        onSave({ ...previewConfig, theme: chosen });
        return;
      }

      if (e.key === 'ArrowDown' || (!inSearch && e.key === 'j')) {
        e.preventDefault();
        e.stopPropagation();
        if (filtered.length === 0) return;
        const next = filtered[(currentIdx + 1) % filtered.length];
        onPreviewChange({ ...previewConfig, theme: next.id });
        return;
      }

      if (e.key === 'ArrowUp' || (!inSearch && e.key === 'k')) {
        e.preventDefault();
        e.stopPropagation();
        if (filtered.length === 0) return;
        const next = filtered[(currentIdx - 1 + filtered.length) % filtered.length];
        onPreviewChange({ ...previewConfig, theme: next.id });
      }
    };

    window.addEventListener('keydown', handleKey, true);
    return () => window.removeEventListener('keydown', handleKey, true);
  }, [currentIdx, filtered, onCancel, onPreviewChange, onSave, previewConfig]);

  const theme = getThemeById(previewConfig.theme);

  const cycleMotion = () => {
    const order: MotionMode[] = ['full', 'reduced', 'off'];
    const next = order[(order.indexOf(previewConfig.motion) + 1) % order.length];
    onPreviewChange({ ...previewConfig, motion: next });
  };

  const toggleAscii = () => {
    const next: GlyphMode = previewConfig.glyphs === 'ascii' ? 'braille' : 'ascii';
    onPreviewChange({ ...previewConfig, glyphs: next });
  };

  const selectTheme = (id: ThemeId) => {
    onPreviewChange({ ...previewConfig, theme: id });
  };

  return (
    <div
      className="fixed inset-0 z-40 flex items-center justify-end p-4 md:p-8 pointer-events-none"
      role="dialog"
      aria-modal="true"
      aria-label="Theme Picker"
    >
      <div
        className="pointer-events-auto w-full max-w-[520px] max-h-[86vh] flex flex-col border rounded-lg overflow-hidden shadow-2xl"
        style={{
          backgroundColor: theme.palette.surface,
          borderColor: theme.palette.border,
          color: theme.palette.text,
        }}
      >
        <div
          className="flex items-center justify-between gap-4 px-5 py-3.5 border-b"
          style={{ borderColor: theme.palette.border }}
        >
          <div>
            <h2 className="text-sm font-semibold tracking-tight">Theme &amp; Appearance</h2>
            <p className="text-xs mt-0.5" style={{ color: theme.palette.muted }}>
              Live preview on viewport · saved locally
            </p>
          </div>
          <button
            type="button"
            onClick={onCancel}
            aria-label="Close theme picker"
            className="p-1.5 rounded hover:bg-white/5 cursor-pointer"
            style={{ color: theme.palette.muted }}
          >
            <X className="w-4 h-4" />
          </button>
        </div>

        {activeJobNote && (
          <div
            className="px-5 py-2 text-xs am-mono border-b"
            style={{
              borderColor: theme.palette.border,
              color: theme.palette.verified,
              backgroundColor: theme.palette.surfaceElevated,
            }}
          >
            Background job active: {activeJobNote}
          </div>
        )}

        <div className="px-5 py-3 border-b" style={{ borderColor: theme.palette.border }}>
          <div
            className="flex items-center gap-2 px-3 py-2 border rounded"
            style={{
              borderColor: theme.palette.border,
              backgroundColor: theme.palette.bg,
            }}
          >
            <Search className="w-3.5 h-3.5 shrink-0" style={{ color: theme.palette.muted }} />
            <input
              ref={inputRef}
              type="text"
              value={query}
              onChange={(e) => setQuery(e.target.value)}
              placeholder="Filter 10 built-in scenes..."
              aria-label="Search themes"
              className="w-full bg-transparent text-xs outline-none placeholder:opacity-60"
              style={{ color: theme.palette.text }}
            />
          </div>
        </div>

        <div className="flex-1 overflow-y-auto px-3 py-2 space-y-0.5" role="listbox" aria-label="Built-in themes">
          {filtered.length === 0 ? (
            <div className="px-3 py-6 text-xs text-center" style={{ color: theme.palette.muted }}>
              No scene matches "{query}".
            </div>
          ) : (
            filtered.map((t, index) => {
              const isSelected = t.id === previewConfig.theme;
              const isSaved = t.id === savedConfig.theme;
              return (
                <button
                  key={t.id}
                  type="button"
                  role="option"
                  aria-selected={isSelected}
                  onClick={() => selectTheme(t.id)}
                  onDoubleClick={() => onSave({ ...previewConfig, theme: t.id })}
                  className="w-full text-left px-3 py-2.5 rounded flex items-start justify-between gap-3 transition-colors cursor-pointer"
                  style={{
                    backgroundColor: isSelected ? theme.palette.surfaceElevated : 'transparent',
                    border: `1px solid ${isSelected ? t.palette.primary : 'transparent'}`,
                  }}
                >
                  <div className="min-w-0">
                    <div className="flex items-center gap-2">
                      <span className="am-mono text-xs" style={{ color: t.palette.primary }}>
                        {String(index + 1).padStart(2, '0')}
                      </span>
                      <span className="text-xs font-medium">{t.name}</span>
                      {isSaved && (
                        <span className="text-[11px] am-mono" style={{ color: theme.palette.verified }}>
                          · Saved
                        </span>
                      )}
                    </div>
                    <div className="text-[11px] mt-0.5 truncate" style={{ color: theme.palette.muted }}>
                      {t.tagline}
                    </div>
                  </div>
                  <div className="flex items-center gap-1.5 shrink-0 pt-1">
                    <span
                      className="w-2.5 h-2.5 rounded-sm"
                      style={{ backgroundColor: t.palette.primary }}
                      aria-hidden="true"
                    />
                    <span
                      className="w-2.5 h-2.5 rounded-sm"
                      style={{ backgroundColor: t.palette.secondary }}
                      aria-hidden="true"
                    />
                    {isSelected && <Check className="w-3.5 h-3.5 ml-0.5" style={{ color: t.palette.highlight }} />}
                  </div>
                </button>
              );
            })
          )}
        </div>

        {/* Appearance preferences */}
        <div
          className="px-5 py-3.5 border-t space-y-2.5"
          style={{ borderColor: theme.palette.border, backgroundColor: theme.palette.surfaceElevated }}
        >
          <div className="flex flex-wrap gap-2">
            <button
              type="button"
              onClick={cycleMotion}
              className="px-2.5 py-1.5 text-xs border rounded cursor-pointer whitespace-nowrap shrink-0"
              style={{
                borderColor: theme.palette.border,
                backgroundColor: theme.palette.bg,
                color: theme.palette.text,
              }}
            >
              Motion: {previewConfig.motion}
            </button>
            <button
              type="button"
              onClick={toggleAscii}
              className="px-2.5 py-1.5 text-xs border rounded cursor-pointer whitespace-nowrap shrink-0"
              style={{
                borderColor: previewConfig.glyphs === 'ascii' ? theme.palette.primary : theme.palette.border,
                backgroundColor: theme.palette.bg,
                color: theme.palette.text,
              }}
            >
              Glyphs: {previewConfig.glyphs === 'ascii' ? 'ASCII only' : 'Braille'}
            </button>
            <button
              type="button"
              onClick={() => onPreviewChange({ ...previewConfig, highContrast: !previewConfig.highContrast })}
              className="px-2.5 py-1.5 text-xs border rounded cursor-pointer whitespace-nowrap shrink-0"
              style={{
                borderColor: previewConfig.highContrast ? theme.palette.primary : theme.palette.border,
                backgroundColor: theme.palette.bg,
                color: theme.palette.text,
              }}
            >
              High contrast: {previewConfig.highContrast ? 'On' : 'Off'}
            </button>
            <button
              type="button"
              onClick={() => onPreviewChange({ ...previewConfig, art: !previewConfig.art })}
              className="px-2.5 py-1.5 text-xs border rounded cursor-pointer whitespace-nowrap shrink-0"
              style={{
                borderColor: !previewConfig.art ? theme.palette.primary : theme.palette.border,
                backgroundColor: theme.palette.bg,
                color: theme.palette.text,
              }}
            >
              Hide artwork: {!previewConfig.art ? 'Yes' : 'No'}
            </button>
            <button
              type="button"
              onClick={onReplaySplash}
              className="px-2.5 py-1.5 text-xs border rounded cursor-pointer whitespace-nowrap shrink-0"
              style={{
                borderColor: theme.palette.border,
                backgroundColor: theme.palette.bg,
                color: theme.palette.primary,
              }}
            >
              Replay splash
            </button>
            <button
              type="button"
              onClick={() => setShowToml((v) => !v)}
              className="px-2.5 py-1.5 text-xs border rounded cursor-pointer whitespace-nowrap shrink-0"
              style={{
                borderColor: theme.palette.border,
                backgroundColor: theme.palette.bg,
                color: theme.palette.muted,
              }}
            >
              {showToml ? 'Hide config' : 'appearance.toml'}
            </button>
          </div>

          {showToml && (
            <pre
              className="am-mono text-[11px] p-2.5 rounded border overflow-x-auto leading-relaxed"
              style={{
                borderColor: theme.palette.border,
                backgroundColor: theme.palette.bg,
                color: theme.palette.muted,
              }}
            >
              {serializeAppearanceToml(previewConfig)}
            </pre>
          )}

          <div className="flex items-center justify-between gap-3 pt-1">
            <span className="text-[11px] am-mono whitespace-nowrap" style={{ color: theme.palette.muted }}>
              ↑/↓ preview · Enter save · Esc cancel
            </span>
            <div className="flex items-center gap-2">
              <button
                type="button"
                onClick={onCancel}
                className="px-3 py-1.5 text-xs border rounded cursor-pointer whitespace-nowrap shrink-0"
                style={{ borderColor: theme.palette.border, color: theme.palette.muted }}
              >
                Cancel
              </button>
              <button
                type="button"
                onClick={() => onSave(previewConfig)}
                className="px-3 py-1.5 text-xs font-medium rounded cursor-pointer whitespace-nowrap shrink-0"
                style={{
                  backgroundColor: theme.palette.primary,
                  color: theme.palette.bg,
                }}
              >
                Save theme
              </button>
            </div>
          </div>
        </div>
      </div>
    </div>
  );
}
