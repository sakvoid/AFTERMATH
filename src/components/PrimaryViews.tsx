import { ArrowRight, Play, Square } from 'lucide-react';
import { useMemo, useState } from 'react';
import { FIXTURE_SCENARIOS } from '../engine/fixtures';
import { buildProjectConfigToml, sanitiseText } from '../engine/policy';
import { computeCheckpointDiff, rankCandidates } from '../engine/reducer';
import type {
  AppView,
  EvidenceLabel,
  FixtureScenario,
  IsolationResult,
  SessionState,
  ThemeDefinition,
  TimelineEvent,
  TrialRecord,
} from '../engine/types';

function evidenceColor(label: EvidenceLabel, theme: ThemeDefinition): string {
  switch (label) {
    case 'verified_for_check':
      return theme.palette.verified;
    case 'inconclusive':
      return theme.palette.failure;
    case 'reproduced':
      return theme.palette.highlight;
    default:
      return theme.palette.primary;
  }
}

export function formatEvidenceText(label: EvidenceLabel): string {
  switch (label) {
    case 'verified_for_check':
      return 'Verified for this check';
    case 'inconclusive':
      return 'Inconclusive';
    case 'reproduced':
      return 'Reproduced';
    case 'candidate':
      return 'Candidate';
    default:
      return 'Observed';
  }
}

interface OverviewViewProps {
  scenario: FixtureScenario;
  theme: ThemeDefinition;
  evidence: EvidenceLabel;
  isolationResult: IsolationResult | null;
  sessionState: SessionState;
  onSelectFixture: (id: string) => void;
  onNavigate: (view: AppView) => void;
  selectedMenuIdx: number;
  onMenuHover: (idx: number) => void;
}

export const MENU_ITEMS: Array<{ view: AppView; label: string; hint: string; summary: string }> = [
  { view: 'start', label: 'Start session', hint: 'scope & consent', summary: 'Preview included paths, exclusions, cap and explicit check capture.' },
  { view: 'investigate', label: 'Investigate', hint: 'matched pair', summary: 'Inspect fail/pass fingerprint, runtime facts and ranked candidates.' },
  { view: 'timeline', label: 'Timeline', hint: 'scrub read-only', summary: 'Ordered events, sequence numbers, failure filter and diff inspector.' },
  { view: 'recall', label: 'Recall', hint: 'local index', summary: 'Search sanitised prior errors without executing archived commands.' },
  { view: 'review', label: 'Review', hint: 'file outcomes', summary: 'Compare observed deltas: recovered, failing, unchanged and untested.' },
  { view: 'recovery', label: 'Recovery', hint: 'inverse patch', summary: 'Three-way conflict-aware patch preview with no direct overwrite.' },
];

export function OverviewView({
  scenario,
  theme,
  evidence,
  isolationResult,
  sessionState,
  onSelectFixture,
  onNavigate,
  selectedMenuIdx,
  onMenuHover,
}: OverviewViewProps) {
  return (
    <div className="flex flex-col h-full justify-between gap-6">
      <div className="space-y-6">
        <div className="space-y-1.5">
          <div className="text-xs am-mono" style={{ color: theme.palette.muted }}>
            {scenario.projectAlias} · {scenario.incidentId} · explicit checkpoint mode
          </div>
          <h1 className="text-xl font-semibold tracking-tight" style={{ color: theme.palette.text }}>
            {scenario.title}
          </h1>
          <p className="text-xs leading-relaxed max-w-[60ch]" style={{ color: theme.palette.muted }}>
            {scenario.description}
          </p>
        </div>

        {/* Primary menu matching §2 Right pane */}
        <nav aria-label="Workspace actions" className="border-t border-b divide-y" style={{ borderColor: theme.palette.border }}>
          {MENU_ITEMS.map((item, idx) => {
            const focused = idx === selectedMenuIdx;
            return (
              <button
                key={item.view}
                type="button"
                onClick={() => onNavigate(item.view)}
                onMouseEnter={() => onMenuHover(idx)}
                className="w-full py-3 px-3 flex items-center justify-between gap-4 text-left transition-colors cursor-pointer"
                style={{
                  borderColor: theme.palette.border,
                  backgroundColor: focused ? theme.palette.surfaceElevated : 'transparent',
                }}
              >
                <div className="min-w-0">
                  <div className="flex items-center gap-3">
                    <span className="am-mono text-xs w-4" style={{ color: focused ? theme.palette.primary : theme.palette.muted }}>
                      {focused ? '›' : String(idx + 1)}
                    </span>
                    <span className="text-sm font-medium" style={{ color: focused ? theme.palette.highlight : theme.palette.text }}>
                      {item.label}
                    </span>
                  </div>
                  <div className="pl-7 text-[11px] mt-0.5 truncate" style={{ color: theme.palette.muted }}>
                    {item.summary}
                  </div>
                </div>
                <span className="am-mono text-[11px] whitespace-nowrap shrink-0 hidden sm:inline" style={{ color: focused ? theme.palette.primary : theme.palette.muted }}>
                  {item.hint}
                </span>
              </button>
            );
          })}
        </nav>

        {/* Secondary direct actions: Isolate & Export */}
        <div className="flex flex-wrap items-center gap-3">
          <button
            type="button"
            onClick={() => onNavigate('isolate')}
            className="px-4 py-2 text-xs font-medium rounded flex items-center gap-2 cursor-pointer whitespace-nowrap shrink-0 transition-opacity hover:opacity-90"
            style={{
              backgroundColor: theme.palette.primary,
              color: theme.palette.bg,
            }}
          >
            <Play className="w-3.5 h-3.5" />
            {isolationResult ? 'Re-run isolation' : 'Isolate change'}
          </button>
          {isolationResult && (
            <button
              type="button"
              onClick={() => onNavigate('verify')}
              className="px-3.5 py-2 text-xs border rounded cursor-pointer whitespace-nowrap shrink-0"
              style={{ borderColor: theme.palette.border, color: theme.palette.text }}
            >
              Verify verdict
            </button>
          )}
          <button
            type="button"
            onClick={() => onNavigate('export')}
            className="px-3.5 py-2 text-xs border rounded cursor-pointer whitespace-nowrap shrink-0"
            style={{ borderColor: theme.palette.border, color: theme.palette.muted }}
          >
            Export report
          </button>
        </div>

        {/* Last recorded check and evidence label below menu per §2 */}
        <div className="pt-4 border-t space-y-1.5" style={{ borderColor: theme.palette.border }}>
          <div className="text-[11px] am-mono" style={{ color: theme.palette.muted }}>
            Last recorded check · {scenario.failCheckpoint.id} → {scenario.passCheckpoint.id} · runner: fixture-runner
          </div>
          <div className="flex flex-wrap items-baseline justify-between gap-2">
            <div className="text-xs am-mono" style={{ color: theme.palette.text }}>
              {scenario.check.name} · fail {scenario.failRun.signature?.marker ?? 'ERR'} (exit {scenario.failRun.exitCode}) · pass exit 0
            </div>
            <div className="text-xs font-medium am-mono" style={{ color: evidenceColor(evidence, theme) }}>
              {formatEvidenceText(evidence)}
            </div>
          </div>
          {isolationResult && (
            <div className="text-xs pt-1" style={{ color: theme.palette.muted }}>
              {sanitiseText(isolationResult.reason, scenario.secretSentinels).text}
            </div>
          )}
        </div>
      </div>

      {/* Fixture switcher strip */}
      <div className="pt-3 border-t space-y-2" style={{ borderColor: theme.palette.border }}>
        <div className="flex items-center justify-between text-[11px]" style={{ color: theme.palette.muted }}>
          <span>Fixture scenario ({FIXTURE_SCENARIOS.length} loaded)</span>
          <span className="am-mono">state: {sessionState}</span>
        </div>
        <div className="flex flex-wrap gap-1.5">
          {FIXTURE_SCENARIOS.map((f) => {
            const active = f.id === scenario.id;
            return (
              <button
                key={f.id}
                type="button"
                onClick={() => onSelectFixture(f.id)}
                className="px-2.5 py-1 text-[11px] border rounded cursor-pointer whitespace-nowrap shrink-0 transition-colors"
                style={{
                  borderColor: active ? theme.palette.primary : theme.palette.border,
                  backgroundColor: active ? theme.palette.surfaceElevated : 'transparent',
                  color: active ? theme.palette.highlight : theme.palette.muted,
                }}
              >
                {f.id}
              </button>
            );
          })}
        </div>
      </div>
    </div>
  );
}

interface StartViewProps {
  scenario: FixtureScenario;
  theme: ThemeDefinition;
  sessionState: SessionState;
  events: TimelineEvent[];
  onStartRecording: (label: string) => void;
  onStopRecording: () => void;
  onManualCheckpoint: (label: string) => void;
  onManualRun: (pass: boolean) => void;
  onBack: () => void;
}

export function StartView({
  scenario,
  theme,
  sessionState,
  events,
  onStartRecording,
  onStopRecording,
  onManualCheckpoint,
  onManualRun,
  onBack,
}: StartViewProps) {
  const [label, setLabel] = useState(`${scenario.check.name} regression`);
  const [cpLabel, setCpLabel] = useState('manual edit checkpoint');
  const [consented, setConsented] = useState(false);
  const [showConfig, setShowConfig] = useState(false);
  const [refusalNotice, setRefusalNotice] = useState<string | null>(null);

  const isRecording = sessionState === 'RECORDING';

  return (
    <div className="space-y-5">
      <div className="flex items-start justify-between gap-4 border-b pb-3" style={{ borderColor: theme.palette.border }}>
        <div>
          <h2 className="text-base font-semibold">Start session &amp; capture scope</h2>
          <p className="text-xs mt-1" style={{ color: theme.palette.muted }}>
            Explicit checkpoint capture only. No shell hooks, keystrokes, clipboard, or raw environment values.
          </p>
        </div>
        <button
          type="button"
          onClick={onBack}
          className="text-xs am-mono px-2.5 py-1 border rounded cursor-pointer whitespace-nowrap shrink-0"
          style={{ borderColor: theme.palette.border, color: theme.palette.muted }}
        >
          Back
        </button>
      </div>

      {/* Scope preview table */}
      <div className="grid grid-cols-1 sm:grid-cols-2 gap-x-6 gap-y-3 text-xs border-b pb-4" style={{ borderColor: theme.palette.border }}>
        <div>
          <div style={{ color: theme.palette.muted }}>Project alias</div>
          <div className="am-mono mt-0.5">{scenario.projectAlias}</div>
        </div>
        <div>
          <div style={{ color: theme.palette.muted }}>Storage cap &amp; retention</div>
          <div className="am-mono mt-0.5">256 KiB / file · 64 MiB / session · 14 days</div>
        </div>
        <div>
          <div style={{ color: theme.palette.muted }}>Included paths</div>
          <div className="am-mono mt-0.5">src/**, tests/**, Cargo.toml, Cargo.lock</div>
        </div>
        <div>
          <div style={{ color: theme.palette.muted }}>Refused paths</div>
          <div className="am-mono mt-0.5">.env*, *.key, *.pem, symlinks, binaries, ../</div>
        </div>
        <div className="sm:col-span-2">
          <div style={{ color: theme.palette.muted }}>Configured check command</div>
          <div className="am-mono mt-0.5">
            {scenario.check.argv.join(' ')} · cwd: {scenario.check.cwd} · timeout: {scenario.check.timeoutS}s · runner: {scenario.check.runnerImage}
          </div>
          <div className="text-[11px] mt-1" style={{ color: theme.palette.verified }}>
            Sandbox status: Linux container image unavailable in browser; using deterministic fixture-runner.
          </div>
        </div>
      </div>

      {!isRecording ? (
        <div className="space-y-4">
          <div className="space-y-1.5">
            <label htmlFor="session-label" className="block text-xs" style={{ color: theme.palette.muted }}>
              Session label
            </label>
            <input
              id="session-label"
              type="text"
              value={label}
              onChange={(e) => setLabel(e.target.value)}
              className="w-full px-3 py-2 text-xs am-mono border rounded outline-none"
              style={{
                backgroundColor: theme.palette.bg,
                borderColor: theme.palette.border,
                color: theme.palette.text,
              }}
            />
          </div>

          <label className="flex items-start gap-2.5 text-xs cursor-pointer">
            <input
              type="checkbox"
              checked={consented}
              onChange={(e) => setConsented(e.target.checked)}
              className="mt-0.5"
            />
            <span style={{ color: theme.palette.text }}>
              I have reviewed the capture paths, exclusions, literal check command, and storage limits for this local session.
            </span>
          </label>

          <div className="flex flex-wrap items-center gap-3">
            <button
              type="button"
              disabled={!consented || !label.trim()}
              onClick={() => onStartRecording(label.trim())}
              className="px-4 py-2 text-xs font-medium rounded cursor-pointer disabled:opacity-40 disabled:cursor-not-allowed whitespace-nowrap shrink-0"
              style={{
                backgroundColor: theme.palette.primary,
                color: theme.palette.bg,
              }}
            >
              Start recording
            </button>
            <button
              type="button"
              onClick={() => setShowConfig((v) => !v)}
              className="px-3 py-2 text-xs border rounded cursor-pointer whitespace-nowrap shrink-0"
              style={{ borderColor: theme.palette.border, color: theme.palette.muted }}
            >
              {showConfig ? 'Hide aftermath.toml' : 'Preview aftermath.toml'}
            </button>
          </div>
        </div>
      ) : (
        <div className="space-y-4">
          <div
            className="p-3.5 border rounded space-y-3"
            style={{ borderColor: theme.palette.primary, backgroundColor: theme.palette.surfaceElevated }}
          >
            <div className="flex items-center justify-between gap-3">
              <div className="text-xs font-medium am-mono" style={{ color: theme.palette.highlight }}>
                RECORDING · {scenario.sessionId} · {events.length} events captured
              </div>
              <button
                type="button"
                onClick={onStopRecording}
                className="px-3 py-1.5 text-xs font-medium rounded flex items-center gap-1.5 cursor-pointer whitespace-nowrap shrink-0"
                style={{ backgroundColor: theme.palette.failure, color: '#08090F' }}
              >
                <Square className="w-3 h-3" />
                Stop capture
              </button>
            </div>

            <div className="flex flex-wrap gap-2 items-center pt-1">
              <input
                type="text"
                aria-label="Checkpoint label"
                value={cpLabel}
                onChange={(e) => setCpLabel(e.target.value)}
                className="flex-1 min-w-[180px] px-2.5 py-1.5 text-xs am-mono border rounded outline-none"
                style={{ backgroundColor: theme.palette.bg, borderColor: theme.palette.border, color: theme.palette.text }}
              />
              <button
                type="button"
                onClick={() => onManualCheckpoint(cpLabel.trim() || 'manual checkpoint')}
                className="px-3 py-1.5 text-xs border rounded cursor-pointer whitespace-nowrap shrink-0"
                style={{ borderColor: theme.palette.border, color: theme.palette.text }}
              >
                Record checkpoint
              </button>
              <button
                type="button"
                onClick={() => onManualRun(false)}
                className="px-3 py-1.5 text-xs border rounded cursor-pointer whitespace-nowrap shrink-0"
                style={{ borderColor: theme.palette.failure, color: theme.palette.failure }}
              >
                Run check (fail)
              </button>
              <button
                type="button"
                onClick={() => onManualRun(true)}
                className="px-3 py-1.5 text-xs border rounded cursor-pointer whitespace-nowrap shrink-0"
                style={{ borderColor: theme.palette.verified, color: theme.palette.verified }}
              >
                Run check (pass)
              </button>
            </div>

            <div className="pt-1 flex items-center justify-between gap-2">
              <button
                type="button"
                onClick={() =>
                  setRefusalNotice(
                    `Refused: an active session (${scenario.sessionId}) is already open for ${scenario.projectAlias}. Stop capture before starting another.`
                  )
                }
                className="text-[11px] underline underline-offset-2 cursor-pointer"
                style={{ color: theme.palette.muted }}
              >
                Test duplicate-session guard
              </button>
            </div>
            {refusalNotice && (
              <div className="text-xs am-mono pt-1" style={{ color: theme.palette.failure }}>
                {refusalNotice}
              </div>
            )}
          </div>
        </div>
      )}

      {showConfig && (
        <pre
          className="am-mono text-[11px] p-3 border rounded overflow-x-auto leading-relaxed"
          style={{ borderColor: theme.palette.border, backgroundColor: theme.palette.bg, color: theme.palette.muted }}
        >
          {buildProjectConfigToml(scenario.projectAlias, scenario.check.name, scenario.check.failureMarker)}
        </pre>
      )}
    </div>
  );
}

interface TimelineViewProps {
  scenario: FixtureScenario;
  theme: ThemeDefinition;
  events: TimelineEvent[];
  scrubProgress: number;
  onScrubChange: (next: number) => void;
  filterFailures: boolean;
  onToggleFilterFailures: () => void;
  onNavigate: (view: AppView) => void;
}

export function TimelineView({
  scenario,
  theme,
  events,
  scrubProgress,
  onScrubChange,
  filterFailures,
  onToggleFilterFailures,
  onNavigate,
}: TimelineViewProps) {
  const [selectedSeq, setSelectedSeq] = useState<number>(events[events.length - 1]?.seq ?? 1);

  const visibleEvents = useMemo(
    () => (filterFailures ? events.filter((e) => e.verdict === 'fail' || e.verdict === 'timeout') : events),
    [events, filterFailures]
  );

  const selectedEvent = visibleEvents.find((e) => e.seq === selectedSeq) ?? visibleEvents[0];
  const diffs = useMemo(
    () => computeCheckpointDiff(scenario.failCheckpoint.files, scenario.passCheckpoint.files),
    [scenario]
  );

  return (
    <div className="space-y-4">
      <div className="flex flex-wrap items-center justify-between gap-3 border-b pb-3" style={{ borderColor: theme.palette.border }}>
        <div>
          <h2 className="text-base font-semibold">Timeline</h2>
          <p className="text-[11px] mt-0.5 am-mono" style={{ color: theme.palette.muted }}>
            Monotonic sequence + local time · scrubbing is read-only (never alters files)
          </p>
        </div>
        <div className="flex items-center gap-2">
          <button
            type="button"
            onClick={onToggleFilterFailures}
            className="px-2.5 py-1 text-xs am-mono border rounded cursor-pointer whitespace-nowrap shrink-0"
            style={{
              borderColor: filterFailures ? theme.palette.failure : theme.palette.border,
              color: filterFailures ? theme.palette.failure : theme.palette.muted,
            }}
          >
            {filterFailures ? 'Failures only (f)' : 'All events (f)'}
          </button>
          <button
            type="button"
            onClick={() => onNavigate('overview')}
            className="px-2.5 py-1 text-xs am-mono border rounded cursor-pointer whitespace-nowrap shrink-0"
            style={{ borderColor: theme.palette.border, color: theme.palette.muted }}
          >
            Back
          </button>
        </div>
      </div>

      {/* Read-only scrub control */}
      <div className="space-y-1.5">
        <div className="flex items-center justify-between text-[11px] am-mono" style={{ color: theme.palette.muted }}>
          <label htmlFor="timeline-scrubber">Checkpoint scrub clock ({scenario.failCheckpoint.id} → {scenario.passCheckpoint.id})</label>
          <span>{Math.round(scrubProgress * 100)}%</span>
        </div>
        <input
          id="timeline-scrubber"
          type="range"
          min={0}
          max={100}
          value={Math.round(scrubProgress * 100)}
          onChange={(e) => onScrubChange(Number(e.target.value) / 100)}
          className="w-full accent-[#B4A1FF] cursor-pointer"
        />
      </div>

      {/* Two-column Timeline: events left, candidate diff & next test right */}
      <div className="grid grid-cols-1 lg:grid-cols-2 gap-4">
        <div className="border rounded divide-y overflow-hidden" style={{ borderColor: theme.palette.border }}>
          {visibleEvents.length === 0 ? (
            <div className="p-4 text-xs" style={{ color: theme.palette.muted }}>
              No failing events match the current filter.
            </div>
          ) : (
            visibleEvents.map((ev) => {
              const active = selectedEvent?.seq === ev.seq;
              const verdictColor =
                ev.verdict === 'fail' || ev.verdict === 'timeout'
                  ? theme.palette.failure
                  : ev.verdict === 'pass'
                  ? theme.palette.verified
                  : theme.palette.muted;
              return (
                <button
                  key={ev.seq}
                  type="button"
                  onClick={() => {
                    setSelectedSeq(ev.seq);
                    const idx = events.findIndex((x) => x.seq === ev.seq);
                    if (idx >= 0 && events.length > 1) {
                      onScrubChange(idx / (events.length - 1));
                    }
                  }}
                  className="w-full text-left px-3 py-2.5 flex items-start gap-3 transition-colors cursor-pointer"
                  style={{
                    borderColor: theme.palette.border,
                    backgroundColor: active ? theme.palette.surfaceElevated : 'transparent',
                  }}
                >
                  <span className="am-mono text-[11px] shrink-0 pt-0.5" style={{ color: theme.palette.muted }}>
                    #{String(ev.seq).padStart(2, '0')}
                  </span>
                  <div className="min-w-0 flex-1">
                    <div className="flex items-center justify-between gap-2">
                      <span className="text-[11px] am-mono" style={{ color: verdictColor }}>
                        {ev.verdict ? ev.verdict.toUpperCase() : ev.kind}
                      </span>
                      <span className="text-[11px] am-mono" style={{ color: theme.palette.muted }}>
                        {ev.timestamp}
                      </span>
                    </div>
                    <div className="text-xs mt-0.5 leading-snug" style={{ color: theme.palette.text }}>
                      {sanitiseText(ev.summary, scenario.secretSentinels).text}
                    </div>
                  </div>
                </button>
              );
            })
          )}
        </div>

        <div className="space-y-3">
          <div className="p-3 border rounded space-y-2" style={{ borderColor: theme.palette.border, backgroundColor: theme.palette.surfaceElevated }}>
            <div className="text-xs font-medium" style={{ color: theme.palette.text }}>
              Selected event #{String(selectedEvent?.seq ?? 0).padStart(2, '0')}
            </div>
            <div className="text-xs" style={{ color: theme.palette.muted }}>
              {selectedEvent?.detail
                ? sanitiseText(selectedEvent.detail, scenario.secretSentinels).text
                : sanitiseText(selectedEvent?.summary ?? '', scenario.secretSentinels).text}
            </div>
          </div>

          <div className="p-3 border rounded space-y-2" style={{ borderColor: theme.palette.border }}>
            <div className="flex items-center justify-between text-xs">
              <span className="font-medium">Candidate diff ({diffs.length} files)</span>
              <button
                type="button"
                onClick={() => onNavigate('investigate')}
                className="text-[11px] am-mono flex items-center gap-1 cursor-pointer"
                style={{ color: theme.palette.primary }}
              >
                Investigate <ArrowRight className="w-3 h-3" />
              </button>
            </div>
            <div className="space-y-2 max-h-[240px] overflow-y-auto">
              {diffs.map((d) => (
                <div key={d.path} className="space-y-1">
                  <div className="flex items-center justify-between text-[11px] am-mono">
                    <span style={{ color: theme.palette.text }}>{d.path}</span>
                    <span style={{ color: theme.palette.muted }}>
                      +{d.linesAdded} / -{d.linesRemoved}
                    </span>
                  </div>
                  <pre
                    className="am-mono text-[10.5px] p-2 rounded overflow-x-auto leading-snug"
                    style={{ backgroundColor: theme.palette.bg, color: theme.palette.muted }}
                  >
                    {sanitiseText(d.after, scenario.secretSentinels).text}
                  </pre>
                </div>
              ))}
            </div>
          </div>
        </div>
      </div>
    </div>
  );
}

interface InvestigateViewProps {
  scenario: FixtureScenario;
  theme: ThemeDefinition;
  isolationResult: IsolationResult | null;
  onNavigate: (view: AppView) => void;
}

export function InvestigateView({ scenario, theme, isolationResult, onNavigate }: InvestigateViewProps) {
  const ranked = useMemo(() => rankCandidates(scenario), [scenario]);
  const discardedSet = new Set(isolationResult?.discardedFiles ?? []);
  const keptSet = new Set(isolationResult?.candidateFiles ?? []);

  return (
    <div className="space-y-5">
      <div className="flex items-start justify-between gap-4 border-b pb-3" style={{ borderColor: theme.palette.border }}>
        <div>
          <h2 className="text-base font-semibold">Investigate · {scenario.incidentId}</h2>
          <p className="text-xs mt-0.5 am-mono" style={{ color: theme.palette.muted }}>
            Pair: {scenario.failCheckpoint.id} (fail) → {scenario.passCheckpoint.id} (pass) · check: {scenario.check.name}
          </p>
        </div>
        <button
          type="button"
          onClick={() => onNavigate('isolate')}
          className="px-3.5 py-1.5 text-xs font-medium rounded cursor-pointer whitespace-nowrap shrink-0"
          style={{ backgroundColor: theme.palette.primary, color: theme.palette.bg }}
        >
          Proceed to isolate
        </button>
      </div>

      {/* Error fingerprint & runtime facts */}
      <div className="grid grid-cols-1 sm:grid-cols-2 gap-4 text-xs border-b pb-4" style={{ borderColor: theme.palette.border }}>
        <div className="space-y-1">
          <div style={{ color: theme.palette.muted }}>Failure signature</div>
          <div className="am-mono" style={{ color: theme.palette.failure }}>
            exit {scenario.failRun.signature?.exit ?? 1} · {scenario.failRun.signature?.marker ?? 'UNKNOWN'}
          </div>
          <div className="text-[11px]" style={{ color: theme.palette.muted }}>
            {sanitiseText(scenario.failRun.signature?.summary ?? '', scenario.secretSentinels).text}
          </div>
        </div>
        <div className="space-y-1">
          <div style={{ color: theme.palette.muted }}>Runtime facts</div>
          <div className="am-mono">{scenario.failCheckpoint.runtime.os}</div>
          <div className="text-[11px] am-mono" style={{ color: theme.palette.muted }}>
            image: {scenario.failCheckpoint.runtime.imageId} · cwd: {scenario.failCheckpoint.runtime.cwd}
          </div>
          <div className="text-[11px]" style={{ color: theme.palette.muted }}>
            Approved env present: {scenario.failCheckpoint.runtime.envPresent.join(', ')} (values never stored)
          </div>
        </div>
      </div>

      {/* Ranked candidates with explanations — zero fake confidence percentages */}
      <div className="space-y-2.5">
        <div className="flex items-center justify-between text-xs">
          <span className="font-medium">Ranked candidate changes</span>
          <span className="text-[11px]" style={{ color: theme.palette.muted }}>
            Explanations only — no invented numeric confidence
          </span>
        </div>
        <div className="border rounded divide-y" style={{ borderColor: theme.palette.border }}>
          {ranked.map((c, idx) => {
            const isDiscarded = discardedSet.has(c.path);
            const isKept = keptSet.has(c.path) && isolationResult?.evidence === 'verified_for_check';
            return (
              <div
                key={c.path}
                className="px-3.5 py-3 flex items-start justify-between gap-4 transition-opacity"
                style={{
                  borderColor: theme.palette.border,
                  opacity: isDiscarded ? 0.52 : 1,
                }}
              >
                <div className="min-w-0 space-y-1">
                  <div className="flex items-center gap-2 text-xs">
                    <span className="am-mono" style={{ color: theme.palette.muted }}>
                      {String(idx + 1).padStart(2, '0')}
                    </span>
                    <span className="am-mono font-medium" style={{ color: isKept ? theme.palette.verified : theme.palette.text }}>
                      {c.path}
                    </span>
                    <span className="text-[11px] am-mono" style={{ color: theme.palette.muted }}>
                      · {c.basis} · +{c.linesAdded}/-{c.linesRemoved}
                    </span>
                  </div>
                  <div className="text-xs pl-6" style={{ color: theme.palette.muted }}>
                    {c.reason}
                  </div>
                </div>
                <span
                  className="text-[11px] am-mono shrink-0"
                  style={{
                    color: isKept
                      ? theme.palette.verified
                      : isDiscarded
                      ? theme.palette.muted
                      : theme.palette.primary,
                  }}
                >
                  {isKept ? 'verified set' : isDiscarded ? 'discarded' : 'candidate'}
                </span>
              </div>
            );
          })}
        </div>
      </div>

      {/* Confounders & missing evidence */}
      {(scenario.confounders?.length || scenario.missingEvidence?.length || scenario.failCheckpoint.omittedPaths.length > 0) ? (
        <div className="space-y-2 text-xs pt-1">
          <div className="font-medium" style={{ color: theme.palette.text }}>Missing evidence &amp; confounders</div>
          <ul className="space-y-1 list-disc list-inside" style={{ color: theme.palette.muted }}>
            {(scenario.confounders ?? []).map((item) => (
              <li key={item}>{item}</li>
            ))}
            {(scenario.missingEvidence ?? []).map((item) => (
              <li key={item}>{item}</li>
            ))}
            {scenario.failCheckpoint.omittedPaths.map((op) => (
              <li key={op.path}>
                Excluded <span className="am-mono">{op.path}</span>: {op.reason}
              </li>
            ))}
          </ul>
        </div>
      ) : null}
    </div>
  );
}

interface IsolateViewProps {
  scenario: FixtureScenario;
  theme: ThemeDefinition;
  isRunning: boolean;
  liveTrials: TrialRecord[];
  result: IsolationResult | null;
  onStartIsolation: () => void;
  onCancelIsolation: () => void;
  onNavigate: (view: AppView) => void;
}

export function IsolateView({
  scenario,
  theme,
  isRunning,
  liveTrials,
  result,
  onStartIsolation,
  onCancelIsolation,
  onNavigate,
}: IsolateViewProps) {
  const displayTrials = isRunning ? liveTrials : result?.trials ?? [];
  const diffs = useMemo(
    () => computeCheckpointDiff(scenario.failCheckpoint.files, scenario.passCheckpoint.files),
    [scenario]
  );

  return (
    <div className="space-y-5">
      <div className="flex flex-wrap items-start justify-between gap-3 border-b pb-3" style={{ borderColor: theme.palette.border }}>
        <div>
          <h2 className="text-base font-semibold">Isolate · bounded file-level reducer</h2>
          <p className="text-xs mt-0.5 am-mono" style={{ color: theme.palette.muted }}>
            Budget: {displayTrials.length} / {scenario.maxTrials} trials · repeats: {scenario.repeats} · network: none
          </p>
        </div>
        <div className="flex items-center gap-2">
          {isRunning ? (
            <button
              type="button"
              onClick={onCancelIsolation}
              className="px-3.5 py-1.5 text-xs font-medium rounded cursor-pointer whitespace-nowrap shrink-0"
              style={{ backgroundColor: theme.palette.failure, color: '#08090F' }}
            >
              Cancel (Esc)
            </button>
          ) : (
            <button
              type="button"
              onClick={onStartIsolation}
              className="px-4 py-1.5 text-xs font-medium rounded cursor-pointer whitespace-nowrap shrink-0"
              style={{ backgroundColor: theme.palette.primary, color: theme.palette.bg }}
            >
              Confirm &amp; run isolation
            </button>
          )}
        </div>
      </div>

      {/* Pre-flight policy note */}
      <div className="text-xs leading-relaxed p-3 border rounded" style={{ borderColor: theme.palette.border, backgroundColor: theme.palette.surfaceElevated, color: theme.palette.muted }}>
        <span style={{ color: theme.palette.text }}>Execution plan:</span> replay {scenario.failCheckpoint.id} ({scenario.repeats}x) and {scenario.passCheckpoint.id} ({scenario.repeats}x) before shrinking {diffs.length} change unit(s): <span className="am-mono">{diffs.map((d) => d.path).join(', ')}</span>. Runs inside deterministic <span className="am-mono">fixture-runner</span>; container isolation (<span className="am-mono">{scenario.check.runnerImage}</span>) is unavailable in browser.
      </div>

      {/* Live / completed trials table */}
      <div className="border rounded overflow-x-auto" style={{ borderColor: theme.palette.border }}>
        <table className="w-full text-left border-collapse text-xs">
          <thead>
            <tr className="border-b am-mono text-[11px]" style={{ borderColor: theme.palette.border, color: theme.palette.muted }}>
              <th className="py-2 px-3 font-medium">#</th>
              <th className="py-2 px-3 font-medium">Phase</th>
              <th className="py-2 px-3 font-medium">Applied set</th>
              <th className="py-2 px-3 font-medium">Outcome</th>
              <th className="py-2 px-3 font-medium text-right">Time</th>
            </tr>
          </thead>
          <tbody className="divide-y" style={{ borderColor: theme.palette.border }}>
            {displayTrials.length === 0 ? (
              <tr>
                <td colSpan={5} className="py-6 px-3 text-center text-xs" style={{ color: theme.palette.muted }}>
                  No trials executed yet. Review the scope above and click "Confirm &amp; run isolation".
                </td>
              </tr>
            ) : (
              displayTrials.map((tr) => {
                const outcomeColor =
                  tr.outcome === 'passed'
                    ? theme.palette.verified
                    : tr.outcome === 'matched_failure'
                    ? theme.palette.primary
                    : theme.palette.failure;
                return (
                  <tr key={tr.id} style={{ borderColor: theme.palette.border }}>
                    <td className="py-2 px-3 am-mono" style={{ color: theme.palette.muted }}>
                      {String(tr.id).padStart(2, '0')}
                    </td>
                    <td className="py-2 px-3 am-mono whitespace-nowrap" style={{ color: theme.palette.text }}>
                      {tr.phase}
                    </td>
                    <td className="py-2 px-3 am-mono" style={{ color: theme.palette.muted }}>
                      {tr.appliedFiles.length === 0 ? '(empty control)' : tr.appliedFiles.join(', ')}
                      {tr.cached ? ' · cache' : ''}
                    </td>
                    <td className="py-2 px-3 am-mono whitespace-nowrap" style={{ color: outcomeColor }}>
                      {tr.outcome}
                      {tr.marker ? ` (${tr.marker})` : ''}
                    </td>
                    <td className="py-2 px-3 am-mono text-right whitespace-nowrap" style={{ color: theme.palette.muted }}>
                      {tr.durationMs}ms
                    </td>
                  </tr>
                );
              })
            )}
          </tbody>
        </table>
      </div>

      {/* Verdict banner when finished */}
      {!isRunning && result && (
        <div
          className="p-3.5 border rounded flex flex-wrap items-center justify-between gap-3"
          style={{
            borderColor: result.evidence === 'verified_for_check' ? theme.palette.verified : theme.palette.failure,
            backgroundColor: theme.palette.surfaceElevated,
          }}
        >
          <div className="space-y-1">
            <div
              className="text-xs font-semibold am-mono"
              style={{ color: result.evidence === 'verified_for_check' ? theme.palette.verified : theme.palette.failure }}
            >
              {formatEvidenceText(result.evidence)}
              {result.oneChangeMinimal ? ' · one-change minimal' : ''}
            </div>
            <div className="text-xs" style={{ color: theme.palette.text }}>
              {sanitiseText(result.reason, scenario.secretSentinels).text}
            </div>
          </div>
          <button
            type="button"
            onClick={() => onNavigate('verify')}
            className="px-3.5 py-1.5 text-xs border rounded cursor-pointer whitespace-nowrap shrink-0"
            style={{ borderColor: theme.palette.border, color: theme.palette.text }}
          >
            Inspect verification
          </button>
        </div>
      )}
    </div>
  );
}
