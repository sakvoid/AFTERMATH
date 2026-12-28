import { HelpCircle, Maximize2, Pause, Play, Palette, Square } from 'lucide-react';
import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { CommandPalette, HelpModal, type PaletteCommand } from './components/CommandPalette';
import { MENU_ITEMS, OverviewView, StartView, InvestigateView, IsolateView, TimelineView, formatEvidenceText } from './components/PrimaryViews';
import { SceneCanvas } from './components/SceneCanvas';
import { ExportView, RecallView, RecoveryView, ReviewView, VerifyView } from './components/SecondaryViews';
import { SplashOverlay } from './components/SplashOverlay';
import { ThemePickerModal } from './components/ThemePickerModal';
import { FIXTURE_SCENARIOS, getFixtureById } from './engine/fixtures';
import { DEFAULT_APPEARANCE, parseAppearanceConfig } from './engine/policy';
import { runIsolation } from './engine/reducer';
import type {
  AppearanceConfig,
  AppView,
  EvidenceLabel,
  IsolationResult,
  SceneSignals,
  SessionState,
  TimelineEvent,
  TrialRecord,
} from './engine/types';
import { THEMES, getThemeById } from './scenes/themes';

const APPEARANCE_STORAGE_KEY = 'aftermath:appearance:v1';
const SPLASH_SEEN_KEY = 'aftermath:splash_seen:v1';

function loadInitialAppearance(): { config: AppearanceConfig; warning: string | null } {
  try {
    return parseAppearanceConfig(localStorage.getItem(APPEARANCE_STORAGE_KEY));
  } catch {
    return { config: { ...DEFAULT_APPEARANCE }, warning: null };
  }
}

function shouldShowInitialSplash(motion: AppearanceConfig['motion']): boolean {
  if (motion === 'off') return false;
  try {
    const params = new URLSearchParams(window.location.search);
    if (params.get('autostart') === '1' || params.get('no-splash') === '1') {
      return false;
    }
    return localStorage.getItem(SPLASH_SEEN_KEY) !== '1';
  } catch {
    return false;
  }
}

export default function App() {
  const initialLoaded = useMemo(() => loadInitialAppearance(), []);
  const [savedAppearance, setSavedAppearance] = useState<AppearanceConfig>(initialLoaded.config);
  const [previewAppearance, setPreviewAppearance] = useState<AppearanceConfig | null>(null);
  const [appearanceWarning, setAppearanceWarning] = useState<string | null>(initialLoaded.warning);
  const [savedToast, setSavedToast] = useState<string | null>(null);

  const [showSplash, setShowSplash] = useState<boolean>(() =>
    shouldShowInitialSplash(initialLoaded.config.motion)
  );
  const [themePickerOpen, setThemePickerOpen] = useState(false);
  const [paletteOpen, setPaletteOpen] = useState(false);
  const [helpOpen, setHelpOpen] = useState(false);
  const [ambientMode, setAmbientMode] = useState(false);
  const [paused, setPaused] = useState(false);

  const [fixtureId, setFixtureId] = useState<string>(FIXTURE_SCENARIOS[0].id);
  const [view, setView] = useState<AppView>('overview');
  const [selectedMenuIdx, setSelectedMenuIdx] = useState(0);
  const [scrubProgress, setScrubProgress] = useState(0.5);
  const [filterFailures, setFilterFailures] = useState(false);

  // Per-fixture session state
  const [sessionState, setSessionState] = useState<SessionState>('IDLE');
  const [customEvents, setCustomEvents] = useState<Record<string, TimelineEvent[]>>({});
  const [isolationResults, setIsolationResults] = useState<Record<string, IsolationResult>>({});

  // Active background isolation replay timer
  const [isIsolating, setIsIsolating] = useState(false);
  const [liveTrials, setLiveTrials] = useState<TrialRecord[]>([]);
  const [trialPulse, setTrialPulse] = useState(0);
  const isolationTimerRef = useRef<number | null>(null);
  const pendingResultRef = useRef<IsolationResult | null>(null);

  const scenario = useMemo(() => getFixtureById(fixtureId), [fixtureId]);
  const events = customEvents[scenario.id] ?? scenario.events;
  const activeResult = isolationResults[scenario.id] ?? null;

  const activeAppearance = previewAppearance ?? savedAppearance;
  const activeTheme = useMemo(() => getThemeById(activeAppearance.theme), [activeAppearance.theme]);

  // Derived evidence label for the scene and header
  const evidence: EvidenceLabel = useMemo(() => {
    if (isIsolating) return 'reproduced';
    if (activeResult) return activeResult.evidence;
    return 'candidate';
  }, [activeResult, isIsolating]);

  const lastVerdict: SceneSignals['lastVerdict'] = useMemo(() => {
    if (isIsolating) return 'none';
    if (activeResult) {
      return activeResult.evidence === 'verified_for_check' ? 'pass' : 'inconclusive';
    }
    return scenario.failRun.verdict === 'fail' || scenario.failRun.verdict === 'timeout' ? 'fail' : 'none';
  }, [activeResult, isIsolating, scenario.failRun.verdict]);

  const discardedRatio = useMemo(() => {
    const totalFiles = Object.keys(scenario.passCheckpoint.files).length || 1;
    if (activeResult) return Math.min(1, activeResult.discardedFiles.length / totalFiles);
    if (isIsolating && liveTrials.length > 0) {
      const latest = liveTrials[liveTrials.length - 1];
      if (latest.outcome === 'passed') {
        return Math.min(1, latest.removedFiles.length / totalFiles);
      }
    }
    return 0;
  }, [activeResult, isIsolating, liveTrials, scenario.passCheckpoint.files]);

  const sceneSignals: SceneSignals = useMemo(
    () => ({
      sessionState,
      evidence,
      scrubProgress,
      lastVerdict,
      discardedRatio,
      trialPulse,
      highContrast: activeAppearance.highContrast,
      glyphMode: activeAppearance.glyphs === 'ascii' ? 'ascii' : 'braille',
    }),
    [activeAppearance.glyphs, activeAppearance.highContrast, discardedRatio, evidence, lastVerdict, scrubProgress, sessionState, trialPulse]
  );

  // Sync root CSS variables so chrome matches the previewed or saved theme seamlessly
  useEffect(() => {
    const root = document.documentElement;
    const p = activeTheme.palette;
    root.style.setProperty('--am-bg', activeAppearance.highContrast ? '#000000' : p.bg);
    root.style.setProperty('--am-surface', activeAppearance.highContrast ? '#07080D' : p.surface);
    root.style.setProperty('--am-surface-elevated', activeAppearance.highContrast ? '#11131E' : p.surfaceElevated);
    root.style.setProperty('--am-border', activeAppearance.highContrast ? '#6D7496' : p.border);
    root.style.setProperty('--am-accent', p.primary);
    root.style.setProperty('--am-accent-deep', p.secondary);
    root.style.setProperty('--am-highlight', p.highlight);
    root.style.setProperty('--am-verified', p.verified);
    root.style.setProperty('--am-failure', p.failure);
    root.style.setProperty('--am-text', activeAppearance.highContrast ? '#FFFFFF' : p.text);
    root.style.setProperty('--am-muted', activeAppearance.highContrast ? '#C8CEE8' : p.muted);
  }, [activeAppearance.highContrast, activeTheme]);

  // Clear timer on unmount
  useEffect(() => {
    return () => {
      if (isolationTimerRef.current !== null) {
        window.clearInterval(isolationTimerRef.current);
      }
    };
  }, []);

  const showToast = useCallback((msg: string) => {
    setSavedToast(msg);
    window.setTimeout(() => {
      setSavedToast((prev) => (prev === msg ? null : prev));
    }, 2200);
  }, []);

  const completeSplash = useCallback(() => {
    setShowSplash(false);
    try {
      localStorage.setItem(SPLASH_SEEN_KEY, '1');
    } catch {
      // Ignore storage errors
    }
  }, []);

  const openThemePicker = useCallback(() => {
    setPaletteOpen(false);
    setHelpOpen(false);
    setPreviewAppearance(savedAppearance);
    setThemePickerOpen(true);
  }, [savedAppearance]);

  const cancelThemePicker = useCallback(() => {
    setPreviewAppearance(null);
    setThemePickerOpen(false);
  }, []);

  const saveThemePicker = useCallback(
    (next: AppearanceConfig) => {
      setSavedAppearance(next);
      setPreviewAppearance(null);
      setThemePickerOpen(false);
      setAppearanceWarning(null);
      try {
        localStorage.setItem(APPEARANCE_STORAGE_KEY, JSON.stringify(next));
        showToast('✓ Saved');
      } catch {
        showToast('Session only');
      }
    },
    [showToast]
  );

  const stopIsolationTimer = useCallback(() => {
    if (isolationTimerRef.current !== null) {
      window.clearInterval(isolationTimerRef.current);
      isolationTimerRef.current = null;
    }
  }, []);

  const cancelIsolation = useCallback(() => {
    if (!isIsolating) return;
    stopIsolationTimer();
    const cancelledRes = runIsolation(scenario, { cancelAfterTrials: Math.max(1, liveTrials.length) });
    setIsolationResults((prev) => ({ ...prev, [scenario.id]: cancelledRes }));
    setIsIsolating(false);
    setSessionState('IDLE');
    pendingResultRef.current = null;
    showToast('Isolation cancelled safely');
  }, [isIsolating, liveTrials.length, scenario, showToast, stopIsolationTimer]);

  const startIsolation = useCallback(() => {
    stopIsolationTimer();
    const fullResult = runIsolation(scenario);
    pendingResultRef.current = fullResult;
    setLiveTrials([]);
    setIsIsolating(true);
    setSessionState('REPLAYING');
    setView('isolate');

    if (fullResult.trials.length === 0) {
      setIsolationResults((prev) => ({ ...prev, [scenario.id]: fullResult }));
      setIsIsolating(false);
      setSessionState('IDLE');
      return;
    }

    let idx = 0;
    isolationTimerRef.current = window.setInterval(() => {
      idx += 1;
      setLiveTrials(fullResult.trials.slice(0, idx));
      setTrialPulse((p) => p + 1);
      if (idx >= fullResult.trials.length) {
        stopIsolationTimer();
        setIsolationResults((prev) => ({ ...prev, [scenario.id]: fullResult }));
        setIsIsolating(false);
        setSessionState('IDLE');
        pendingResultRef.current = null;
      }
    }, 180);
  }, [scenario, stopIsolationTimer]);

  const selectFixture = useCallback(
    (id: string) => {
      if (isIsolating) return;
      setFixtureId(id);
      setScrubProgress(0.5);
      setLiveTrials([]);
    },
    [isIsolating]
  );

  // Explicit recording session actions (M1)
  const handleStartRecording = useCallback(
    (label: string) => {
      const now = new Date().toTimeString().slice(0, 8);
      setSessionState('RECORDING');
      setCustomEvents((prev) => {
        const list = prev[scenario.id] ?? scenario.events;
        const seq = (list[list.length - 1]?.seq ?? 0) + 1;
        return {
          ...prev,
          [scenario.id]: [
            ...list,
            {
              seq,
              timestamp: now,
              kind: 'session_start',
              summary: `Started recording "${label}" (explicit checkpoint mode)`,
              verdict: 'info',
            },
          ],
        };
      });
      showToast('Recording started');
    },
    [scenario.events, scenario.id, showToast]
  );

  const handleStopRecording = useCallback(() => {
    const now = new Date().toTimeString().slice(0, 8);
    setSessionState('IDLE');
    setCustomEvents((prev) => {
      const list = prev[scenario.id] ?? scenario.events;
      const seq = (list[list.length - 1]?.seq ?? 0) + 1;
      return {
        ...prev,
        [scenario.id]: [
          ...list,
          {
            seq,
            timestamp: now,
            kind: 'session_stop',
            summary: 'Stopped capture boundary cleanly',
            verdict: 'info',
          },
        ],
      };
    });
    showToast('Capture stopped');
  }, [scenario.events, scenario.id, showToast]);

  const handleManualCheckpoint = useCallback(
    (label: string) => {
      const now = new Date().toTimeString().slice(0, 8);
      setCustomEvents((prev) => {
        const list = prev[scenario.id] ?? scenario.events;
        const seq = (list[list.length - 1]?.seq ?? 0) + 1;
        return {
          ...prev,
          [scenario.id]: [
            ...list,
            {
              seq,
              timestamp: now,
              kind: 'checkpoint',
              summary: `Captured checkpoint — ${label}`,
              verdict: 'info',
            },
          ],
        };
      });
      showToast('Checkpoint recorded');
    },
    [scenario.events, scenario.id, showToast]
  );

  const handleManualRun = useCallback(
    (pass: boolean) => {
      const now = new Date().toTimeString().slice(0, 8);
      setCustomEvents((prev) => {
        const list = prev[scenario.id] ?? scenario.events;
        const seq = (list[list.length - 1]?.seq ?? 0) + 1;
        return {
          ...prev,
          [scenario.id]: [
            ...list,
            {
              seq,
              timestamp: now,
              kind: 'check_run',
              summary: pass
                ? `Run ${scenario.check.name} · PASS exit 0`
                : `Run ${scenario.check.name} · FAIL exit 1 · ${scenario.check.failureMarker}`,
              verdict: pass ? 'pass' : 'fail',
            },
          ],
        };
      });
    },
    [scenario.check.failureMarker, scenario.check.name, scenario.events, scenario.id]
  );

  // Command palette actions
  const paletteCommands: PaletteCommand[] = useMemo(
    () => [
      ...MENU_ITEMS.map((item) => ({
        id: `nav-${item.view}`,
        group: 'View',
        label: item.label,
        hint: item.hint,
        action: () => setView(item.view),
      })),
      { id: 'nav-isolate', group: 'Action', label: 'Run file-level isolation', hint: scenario.incidentId, action: startIsolation },
      { id: 'nav-verify', group: 'View', label: 'Verify verdict', action: () => setView('verify') },
      { id: 'nav-export', group: 'View', label: 'Export report (JSON/Markdown)', action: () => setView('export') },
      { id: 'open-theme', group: 'Appearance', label: 'Open theme picker', hint: 't', action: openThemePicker },
      { id: 'toggle-ambient', group: 'Appearance', label: ambientMode ? 'Exit ambient art' : 'Full-screen ambient art', hint: 'a', action: () => setAmbientMode((v) => !v) },
      { id: 'toggle-pause', group: 'Appearance', label: paused ? 'Resume motion' : 'Freeze decorative motion', hint: 'p', action: () => setPaused((v) => !v) },
      { id: 'replay-splash', group: 'Appearance', label: 'Replay splash choreography', action: () => setShowSplash(true) },
      ...THEMES.map((t) => ({
        id: `theme-${t.id}`,
        group: 'Theme',
        label: t.name,
        hint: t.id,
        action: () => saveThemePicker({ ...savedAppearance, theme: t.id }),
      })),
      ...FIXTURE_SCENARIOS.map((f) => ({
        id: `fixture-${f.id}`,
        group: 'Fixture',
        label: f.title,
        hint: f.id,
        action: () => {
          selectFixture(f.id);
          setView('overview');
        },
      })),
    ],
    [ambientMode, openThemePicker, paused, saveThemePicker, savedAppearance, scenario.incidentId, selectFixture, startIsolation]
  );

  // Global keyboard contract matching §6
  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      if (showSplash || themePickerOpen || paletteOpen || helpOpen) return;

      const target = e.target as HTMLElement | null;
      const inTextInput =
        target?.tagName === 'INPUT' ||
        target?.tagName === 'TEXTAREA' ||
        target?.tagName === 'SELECT' ||
        target?.isContentEditable;

      if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === 'p') {
        e.preventDefault();
        setPaletteOpen(true);
        return;
      }

      if (e.key === 'Escape') {
        if (isIsolating) {
          cancelIsolation();
        } else if (ambientMode) {
          setAmbientMode(false);
        } else if (view !== 'overview') {
          setView('overview');
        }
        return;
      }

      if (inTextInput) return;

      if (e.key === 't') {
        e.preventDefault();
        openThemePicker();
      } else if (e.key === 'a') {
        e.preventDefault();
        setAmbientMode((v) => !v);
      } else if (e.key === 'p') {
        e.preventDefault();
        setPaused((v) => !v);
      } else if (e.key === '?') {
        e.preventDefault();
        setHelpOpen(true);
      } else if (e.key === 'f' && view === 'timeline') {
        e.preventDefault();
        setFilterFailures((v) => !v);
      } else if (e.key === 'ArrowLeft') {
        e.preventDefault();
        setScrubProgress((s) => Math.max(0, Math.round((s - 0.08) * 100) / 100));
      } else if (e.key === 'ArrowRight') {
        e.preventDefault();
        setScrubProgress((s) => Math.min(1, Math.round((s + 0.08) * 100) / 100));
      } else if (view === 'overview' && (e.key === 'ArrowDown' || e.key === 'j')) {
        e.preventDefault();
        setSelectedMenuIdx((i) => (i + 1) % MENU_ITEMS.length);
      } else if (view === 'overview' && (e.key === 'ArrowUp' || e.key === 'k')) {
        e.preventDefault();
        setSelectedMenuIdx((i) => (i - 1 + MENU_ITEMS.length) % MENU_ITEMS.length);
      } else if (view === 'overview' && e.key === 'Enter') {
        e.preventDefault();
        setView(MENU_ITEMS[selectedMenuIdx].view);
      } else if (e.key === 'q' && view !== 'overview' && !isIsolating) {
        setView('overview');
      }
    };

    window.addEventListener('keydown', onKeyDown);
    return () => window.removeEventListener('keydown', onKeyDown);
  }, [ambientMode, cancelIsolation, helpOpen, isIsolating, openThemePicker, paletteOpen, selectedMenuIdx, showSplash, themePickerOpen, view]);

  // Collapse artwork behind dense logs/diff/code views per §2
  const isDenseView =
    view === 'timeline' ||
    view === 'recall' ||
    view === 'review' ||
    view === 'recovery' ||
    view === 'export';

  const trialsUsed = isIsolating ? liveTrials.length : activeResult?.trialsUsed ?? 0;

  return (
    <div
      data-state={sessionState}
      className={`min-h-screen flex flex-col ${activeAppearance.highContrast ? 'am-hc' : ''}`}
      style={{ backgroundColor: 'var(--am-bg)', color: 'var(--am-text)' }}
    >
      {/* Full-screen 2.4s splash */}
      {showSplash && (
        <SplashOverlay
          themeId={activeAppearance.theme}
          seed={activeAppearance.seed}
          glyphMode={activeAppearance.glyphs}
          highContrast={activeAppearance.highContrast}
          onComplete={completeSplash}
        />
      )}

      {/* Full-screen Ambient Art ('a') */}
      {ambientMode && (
        <div
          className="fixed inset-0 z-30 flex flex-col"
          style={{ backgroundColor: 'var(--am-bg)' }}
        >
          <SceneCanvas
            themeId={activeAppearance.theme}
            seed={activeAppearance.seed}
            motion={activeAppearance.motion}
            paused={paused}
            fps={activeAppearance.fps}
            signals={sceneSignals}
            testId="ambient-canvas"
          />
          <div className="fixed bottom-6 left-8 right-8 flex items-center justify-between gap-4 text-xs am-mono pointer-events-none">
            <span style={{ color: 'var(--am-highlight)' }}>
              {activeTheme.name} · {sessionState} · {formatEvidenceText(evidence)}
              {isIsolating ? ` · trial ${liveTrials.length}/${scenario.maxTrials}` : ''}
            </span>
            <button
              type="button"
              onClick={() => setAmbientMode(false)}
              className="pointer-events-auto px-3 py-1.5 border rounded cursor-pointer"
              style={{
                backgroundColor: 'var(--am-surface)',
                borderColor: 'var(--am-border)',
                color: 'var(--am-text)',
              }}
            >
              Exit ambient (Esc)
            </button>
          </div>
        </div>
      )}

      {/* Header matching §2: Orbital mark · AFTERMATH · project alias · explicit state · Stop when recording */}
      <header
        className="flex items-center justify-between gap-6 px-5 h-12 border-b shrink-0"
        style={{ borderColor: 'var(--am-border)', backgroundColor: 'var(--am-surface)' }}
      >
        <div className="flex items-center gap-3 min-w-0">
          <button
            type="button"
            onClick={() => setView('overview')}
            className="flex items-center gap-2.5 cursor-pointer whitespace-nowrap shrink-0"
            aria-label="Return to AFTERMATH overview"
          >
            {/* Tiny orbital mark */}
            <svg width="16" height="16" viewBox="0 0 16 16" aria-hidden="true" className="shrink-0">
              <circle cx="8" cy="8" r="3.2" fill="var(--am-bg)" stroke="var(--am-highlight)" strokeWidth="1" />
              <ellipse
                cx="8"
                cy="8"
                rx="7"
                ry="2.3"
                transform="rotate(-12 8 8)"
                fill="none"
                stroke="var(--am-accent)"
                strokeWidth="1.2"
              />
            </svg>
            <span className="am-mono text-sm font-semibold tracking-[0.14em]" style={{ color: 'var(--am-highlight)' }}>
              AFTERMATH
            </span>
          </button>
          <span className="text-xs am-mono hidden sm:inline truncate" style={{ color: 'var(--am-muted)' }}>
            {scenario.projectAlias}
          </span>
          <span
            className="text-[11px] am-mono whitespace-nowrap shrink-0 font-medium"
            style={{
              color:
                sessionState === 'RECORDING'
                  ? 'var(--am-failure)'
                  : sessionState === 'REPLAYING'
                  ? 'var(--am-verified)'
                  : 'var(--am-muted)',
            }}
          >
            {sessionState}
          </span>
        </div>

        <div className="flex items-center gap-2 shrink-0">
          {sessionState === 'RECORDING' && (
            <button
              type="button"
              onClick={handleStopRecording}
              className="px-2.5 py-1 text-xs font-medium rounded flex items-center gap-1.5 cursor-pointer whitespace-nowrap shrink-0"
              style={{ backgroundColor: 'var(--am-failure)', color: '#08090F' }}
            >
              <Square className="w-3 h-3" />
              Stop
            </button>
          )}
          {savedToast && (
            <span className="text-xs am-mono whitespace-nowrap shrink-0" style={{ color: 'var(--am-verified)' }}>
              {savedToast}
            </span>
          )}
          <button
            type="button"
            onClick={openThemePicker}
            aria-label="Open theme picker"
            className="px-2.5 py-1 text-xs am-mono border rounded flex items-center gap-1.5 cursor-pointer whitespace-nowrap shrink-0 hover:bg-white/5"
            style={{ borderColor: 'var(--am-border)', color: 'var(--am-text)' }}
          >
            <Palette className="w-3.5 h-3.5" style={{ color: 'var(--am-accent)' }} />
            <span className="hidden md:inline">{activeTheme.name}</span>
            <span style={{ color: 'var(--am-muted)' }}>t</span>
          </button>
          <button
            type="button"
            onClick={() => setPaused((v) => !v)}
            aria-label={paused ? 'Resume animation' : 'Pause animation'}
            className="p-1.5 border rounded cursor-pointer hover:bg-white/5"
            style={{ borderColor: 'var(--am-border)', color: paused ? 'var(--am-verified)' : 'var(--am-muted)' }}
          >
            {paused ? <Play className="w-3.5 h-3.5" /> : <Pause className="w-3.5 h-3.5" />}
          </button>
          <button
            type="button"
            onClick={() => setAmbientMode(true)}
            aria-label="Full-screen ambient art"
            className="p-1.5 border rounded cursor-pointer hover:bg-white/5 hidden sm:inline-flex"
            style={{ borderColor: 'var(--am-border)', color: 'var(--am-muted)' }}
          >
            <Maximize2 className="w-3.5 h-3.5" />
          </button>
          <button
            type="button"
            onClick={() => setHelpOpen(true)}
            aria-label="Show keyboard help"
            className="p-1.5 border rounded cursor-pointer hover:bg-white/5"
            style={{ borderColor: 'var(--am-border)', color: 'var(--am-muted)' }}
          >
            <HelpCircle className="w-3.5 h-3.5" />
          </button>
        </div>
      </header>

      {appearanceWarning && (
        <div
          className="px-5 py-1.5 text-xs am-mono border-b flex items-center justify-between"
          style={{ borderColor: 'var(--am-border)', color: 'var(--am-verified)', backgroundColor: 'var(--am-surface-elevated)' }}
        >
          <span>{appearanceWarning}</span>
          <button type="button" onClick={() => setAppearanceWarning(null)} className="underline cursor-pointer">
            Dismiss
          </button>
        </div>
      )}

      {/* Main split workspace: Left 46% Braille/ASCII art, Right 54% crisp stationary pane */}
      <main className="flex-1 flex flex-col lg:flex-row min-h-0">
        {!isDenseView && activeAppearance.art && (
          <section
            aria-label="Procedural terminal visualization"
            className="lg:w-[46%] h-[280px] sm:h-[340px] lg:h-auto shrink-0 border-b lg:border-b-0 lg:border-r relative flex flex-col"
            style={{ borderColor: 'var(--am-border)', backgroundColor: 'var(--am-bg)' }}
          >
            <div className="flex-1 min-h-0">
              <SceneCanvas
                themeId={activeAppearance.theme}
                seed={activeAppearance.seed}
                motion={activeAppearance.motion}
                paused={paused}
                fps={activeAppearance.fps}
                signals={sceneSignals}
              />
            </div>
            {/* Quiet corner caption */}
            <div className="px-4 py-2.5 flex items-center justify-between gap-4 text-[11px] am-mono" style={{ color: 'var(--am-muted)' }}>
              <span>
                {activeTheme.name} · {activeAppearance.glyphs === 'ascii' ? 'ASCII' : '2×4 Braille'}
                {paused ? ' · paused' : ''}
              </span>
              <span>
                {activeResult?.evidence === 'verified_for_check'
                  ? activeTheme.verifyHint
                  : scrubProgress < 0.45
                  ? activeTheme.scrubHint
                  : `clock ${Math.round(scrubProgress * 100)}%`}
              </span>
            </div>
          </section>
        )}

        {/* Dense views collapse artwork to a small quiet orbit header */}
        <section className="flex-1 min-w-0 flex flex-col overflow-y-auto">
          {isDenseView && (
            <div
              className="px-5 py-2.5 border-b flex items-center justify-between gap-4 shrink-0"
              style={{ borderColor: 'var(--am-border)', backgroundColor: 'var(--am-bg)' }}
            >
              <div className="flex items-center gap-3 min-w-0">
                {activeAppearance.art && (
                  <div className="w-20 h-10 shrink-0 hidden sm:block">
                    <SceneCanvas
                      themeId={activeAppearance.theme}
                      seed={activeAppearance.seed}
                      motion="reduced"
                      paused={true}
                      fps={8}
                      compact={true}
                      testId="orbit-mini-canvas"
                      signals={sceneSignals}
                    />
                  </div>
                )}
                <div className="flex flex-wrap items-center gap-2 text-xs">
                  {(['overview', 'timeline', 'investigate', 'isolate', 'verify', 'recall', 'review', 'recovery', 'export'] as AppView[]).map((tab) => {
                    const active = view === tab;
                    return (
                      <button
                        key={tab}
                        type="button"
                        onClick={() => setView(tab)}
                        className="px-2 py-1 rounded text-[11px] am-mono cursor-pointer whitespace-nowrap shrink-0 capitalize"
                        style={{
                          backgroundColor: active ? 'var(--am-surface-elevated)' : 'transparent',
                          color: active ? 'var(--am-highlight)' : 'var(--am-muted)',
                        }}
                      >
                        {tab}
                      </button>
                    );
                  })}
                </div>
              </div>
              <span className="text-[11px] am-mono hidden md:inline whitespace-nowrap shrink-0" style={{ color: 'var(--am-muted)' }}>
                {scenario.incidentId} · {formatEvidenceText(evidence)}
              </span>
            </div>
          )}

          <div className="p-5 sm:p-6 lg:p-8 flex-1 max-w-[920px] w-full">
            {view === 'overview' && (
              <OverviewView
                scenario={scenario}
                theme={activeTheme}
                evidence={evidence}
                isolationResult={activeResult}
                sessionState={sessionState}
                onSelectFixture={selectFixture}
                onNavigate={setView}
                selectedMenuIdx={selectedMenuIdx}
                onMenuHover={setSelectedMenuIdx}
              />
            )}
            {view === 'start' && (
              <StartView
                scenario={scenario}
                theme={activeTheme}
                sessionState={sessionState}
                events={events}
                onStartRecording={handleStartRecording}
                onStopRecording={handleStopRecording}
                onManualCheckpoint={handleManualCheckpoint}
                onManualRun={handleManualRun}
                onBack={() => setView('overview')}
              />
            )}
            {view === 'timeline' && (
              <TimelineView
                scenario={scenario}
                theme={activeTheme}
                events={events}
                scrubProgress={scrubProgress}
                onScrubChange={setScrubProgress}
                filterFailures={filterFailures}
                onToggleFilterFailures={() => setFilterFailures((v) => !v)}
                onNavigate={setView}
              />
            )}
            {view === 'investigate' && (
              <InvestigateView
                scenario={scenario}
                theme={activeTheme}
                isolationResult={activeResult}
                onNavigate={setView}
              />
            )}
            {view === 'isolate' && (
              <IsolateView
                scenario={scenario}
                theme={activeTheme}
                isRunning={isIsolating}
                liveTrials={liveTrials}
                result={activeResult}
                onStartIsolation={startIsolation}
                onCancelIsolation={cancelIsolation}
                onNavigate={setView}
              />
            )}
            {view === 'verify' && (
              <VerifyView
                scenario={scenario}
                theme={activeTheme}
                result={activeResult}
                onNavigate={setView}
              />
            )}
            {view === 'recall' && <RecallView theme={activeTheme} />}
            {view === 'review' && (
              <ReviewView
                scenario={scenario}
                theme={activeTheme}
                result={activeResult}
              />
            )}
            {view === 'recovery' && (
              <RecoveryView scenario={scenario} theme={activeTheme} />
            )}
            {view === 'export' && (
              <ExportView
                scenario={scenario}
                theme={activeTheme}
                result={activeResult}
              />
            )}
          </div>
        </section>
      </main>

      {/* Footer matching §2: Session ID, current checkpoint, replay budget, context keys */}
      <footer
        className="px-5 py-2 border-t flex flex-wrap items-center justify-between gap-3 text-[11px] am-mono shrink-0"
        style={{
          borderColor: 'var(--am-border)',
          backgroundColor: 'var(--am-surface)',
          color: 'var(--am-muted)',
        }}
      >
        <div className="flex flex-wrap items-center gap-x-3 gap-y-1">
          <span>{scenario.sessionId}</span>
          <span aria-hidden="true">·</span>
          <span>
            {scenario.failCheckpoint.id} → {scenario.passCheckpoint.id}
          </span>
          <span aria-hidden="true">·</span>
          <span>
            budget {trialsUsed}/{scenario.maxTrials}
          </span>
        </div>
        <div className="hidden sm:flex items-center gap-3">
          <span>t theme</span>
          <span>a ambient</span>
          <span>p pause</span>
          <span>←/→ scrub</span>
          <span>Ctrl+P palette</span>
          <span>? help</span>
        </div>
      </footer>

      {/* Modals */}
      {themePickerOpen && (
        <ThemePickerModal
          savedConfig={savedAppearance}
          previewConfig={previewAppearance ?? savedAppearance}
          onPreviewChange={setPreviewAppearance}
          onSave={saveThemePicker}
          onCancel={cancelThemePicker}
          onReplaySplash={() => {
            setThemePickerOpen(false);
            setPreviewAppearance(null);
            setShowSplash(true);
          }}
          activeJobNote={
            isIsolating
              ? `Isolating ${scenario.incidentId} (${liveTrials.length}/${scenario.maxTrials} trials)`
              : null
          }
        />
      )}

      {paletteOpen && (
        <CommandPalette
          commands={paletteCommands}
          theme={activeTheme}
          onClose={() => setPaletteOpen(false)}
        />
      )}

      {helpOpen && <HelpModal theme={activeTheme} onClose={() => setHelpOpen(false)} />}
    </div>
  );
}
