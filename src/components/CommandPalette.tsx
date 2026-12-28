import { Search, X } from 'lucide-react';
import { useEffect, useMemo, useRef, useState } from 'react';
import type { ThemeDefinition } from '../engine/types';

export interface PaletteCommand {
  id: string;
  label: string;
  hint?: string;
  group: string;
  action: () => void;
}

interface CommandPaletteProps {
  commands: PaletteCommand[];
  theme: ThemeDefinition;
  onClose: () => void;
}

export function CommandPalette({ commands, theme, onClose }: CommandPaletteProps) {
  const [query, setQuery] = useState('');
  const [activeIdx, setActiveIdx] = useState(0);
  const inputRef = useRef<HTMLInputElement>(null);

  const filtered = useMemo(() => {
    const q = query.trim().toLowerCase();
    if (!q) return commands;
    return commands.filter(
      (c) =>
        c.label.toLowerCase().includes(q) ||
        c.group.toLowerCase().includes(q) ||
        (c.hint ?? '').toLowerCase().includes(q)
    );
  }, [commands, query]);

  useEffect(() => {
    inputRef.current?.focus();
  }, []);

  useEffect(() => {
    setActiveIdx(0);
  }, [query]);

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key === 'Escape') {
        e.preventDefault();
        e.stopPropagation();
        onClose();
      } else if (e.key === 'ArrowDown') {
        e.preventDefault();
        if (filtered.length > 0) setActiveIdx((i) => (i + 1) % filtered.length);
      } else if (e.key === 'ArrowUp') {
        e.preventDefault();
        if (filtered.length > 0) setActiveIdx((i) => (i - 1 + filtered.length) % filtered.length);
      } else if (e.key === 'Enter' && filtered[activeIdx]) {
        e.preventDefault();
        filtered[activeIdx].action();
        onClose();
      }
    };
    window.addEventListener('keydown', onKey, true);
    return () => window.removeEventListener('keydown', onKey, true);
  }, [activeIdx, filtered, onClose]);

  return (
    <div
      className="fixed inset-0 z-50 flex items-start justify-center pt-24 px-4 bg-black/60"
      role="dialog"
      aria-modal="true"
      aria-label="Command Palette"
      onClick={onClose}
    >
      <div
        className="w-full max-w-[540px] border rounded-lg overflow-hidden shadow-2xl"
        style={{
          backgroundColor: theme.palette.surface,
          borderColor: theme.palette.border,
          color: theme.palette.text,
        }}
        onClick={(e) => e.stopPropagation()}
      >
        <div
          className="flex items-center gap-2.5 px-4 py-3 border-b"
          style={{ borderColor: theme.palette.border }}
        >
          <Search className="w-4 h-4 shrink-0" style={{ color: theme.palette.muted }} />
          <input
            ref={inputRef}
            type="text"
            value={query}
            onChange={(e) => setQuery(e.target.value)}
            placeholder="Jump to view, fixture, or action..."
            aria-label="Command palette search"
            className="w-full bg-transparent text-sm outline-none"
            style={{ color: theme.palette.text }}
          />
          <button
            type="button"
            onClick={onClose}
            aria-label="Close command palette"
            className="p-1 cursor-pointer"
            style={{ color: theme.palette.muted }}
          >
            <X className="w-4 h-4" />
          </button>
        </div>
        <div className="max-h-[340px] overflow-y-auto p-2">
          {filtered.length === 0 ? (
            <div className="py-8 text-center text-xs" style={{ color: theme.palette.muted }}>
              No matching commands.
            </div>
          ) : (
            filtered.map((cmd, idx) => (
              <button
                key={cmd.id}
                type="button"
                onClick={() => {
                  cmd.action();
                  onClose();
                }}
                onMouseEnter={() => setActiveIdx(idx)}
                className="w-full flex items-center justify-between gap-3 px-3 py-2 text-left text-xs rounded cursor-pointer"
                style={{
                  backgroundColor: idx === activeIdx ? theme.palette.surfaceElevated : 'transparent',
                  color: idx === activeIdx ? theme.palette.highlight : theme.palette.text,
                }}
              >
                <span className="truncate">
                  <span className="mr-2" style={{ color: theme.palette.muted }}>
                    {cmd.group}
                  </span>
                  {cmd.label}
                </span>
                {cmd.hint && (
                  <span className="am-mono text-[11px] shrink-0" style={{ color: theme.palette.muted }}>
                    {cmd.hint}
                  </span>
                )}
              </button>
            ))
          )}
        </div>
      </div>
    </div>
  );
}

interface HelpModalProps {
  theme: ThemeDefinition;
  onClose: () => void;
}

export function HelpModal({ theme, onClose }: HelpModalProps) {
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key === 'Escape' || e.key === '?') {
        e.preventDefault();
        e.stopPropagation();
        onClose();
      }
    };
    window.addEventListener('keydown', onKey, true);
    return () => window.removeEventListener('keydown', onKey, true);
  }, [onClose]);

  const bindings = [
    ['t', 'Open searchable theme picker (live preview)'],
    ['a', 'Toggle full-screen ambient artwork'],
    ['p', 'Freeze or resume decorative motion'],
    ['← / →', 'Scrub timeline scene clock (read-only)'],
    ['↑ / ↓ · j / k', 'Select menu item, timeline event, or theme'],
    ['f', 'Filter failures on Timeline'],
    ['Ctrl+P', 'Open command palette'],
    ['?', 'Toggle this keyboard reference'],
    ['Esc', 'Cancel isolation or close active overlay'],
  ];

  return (
    <div
      className="fixed inset-0 z-50 flex items-center justify-center p-4 bg-black/60"
      role="dialog"
      aria-modal="true"
      aria-label="Keyboard Help"
      onClick={onClose}
    >
      <div
        className="w-full max-w-[460px] border rounded-lg p-5 shadow-2xl"
        style={{
          backgroundColor: theme.palette.surface,
          borderColor: theme.palette.border,
          color: theme.palette.text,
        }}
        onClick={(e) => e.stopPropagation()}
      >
        <div className="flex items-center justify-between pb-3 border-b" style={{ borderColor: theme.palette.border }}>
          <h2 className="text-sm font-semibold">Keyboard reference</h2>
          <button
            type="button"
            onClick={onClose}
            aria-label="Close help"
            className="p-1 cursor-pointer"
            style={{ color: theme.palette.muted }}
          >
            <X className="w-4 h-4" />
          </button>
        </div>
        <div className="mt-3 space-y-2">
          {bindings.map(([key, desc]) => (
            <div key={key} className="flex items-center justify-between gap-4 text-xs">
              <span className="am-mono shrink-0" style={{ color: theme.palette.primary }}>
                {key}
              </span>
              <span className="text-right" style={{ color: theme.palette.muted }}>
                {desc}
              </span>
            </div>
          ))}
        </div>
        <p className="mt-4 pt-3 border-t text-[11px] leading-relaxed" style={{ borderColor: theme.palette.border, color: theme.palette.muted }}>
          AFTERMATH runs locally in a deterministic browser fixture runner. Container replay (aftermath-fixture:local) is unavailable in this sandbox. Moving the scrub cursor is read-only and never modifies files or replays checks.
        </p>
      </div>
    </div>
  );
}
