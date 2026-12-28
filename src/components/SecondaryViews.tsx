import { Check, Copy, Download, Search } from 'lucide-react';
import { useMemo, useState } from 'react';
import { RECALL_HISTORY } from '../engine/fixtures';
import { buildRecoveryPreview, sanitiseText, shortDigest } from '../engine/policy';
import { buildExportMarkdown, buildIncidentReportJson, computeCheckpointDiff } from '../engine/reducer';
import type {
  AppView,
  FixtureScenario,
  IsolationResult,
  ThemeDefinition,
} from '../engine/types';
import { formatEvidenceText } from './PrimaryViews';

interface VerifyViewProps {
  scenario: FixtureScenario;
  theme: ThemeDefinition;
  result: IsolationResult | null;
  onNavigate: (view: AppView) => void;
}

export function VerifyView({ scenario, theme, result, onNavigate }: VerifyViewProps) {
  if (!result) {
    return (
      <div className="space-y-4">
        <h2 className="text-base font-semibold">Verify</h2>
        <p className="text-xs leading-relaxed" style={{ color: theme.palette.muted }}>
          No isolation replay has completed for {scenario.incidentId} yet. Run isolation first to populate the clean control matrix and link a verdict to this check.
        </p>
        <button
          type="button"
          onClick={() => onNavigate('isolate')}
          className="px-4 py-2 text-xs font-medium rounded cursor-pointer"
          style={{ backgroundColor: theme.palette.primary, color: theme.palette.bg }}
        >
          Go to Isolate
        </button>
      </div>
    );
  }

  const isVerified = result.evidence === 'verified_for_check';

  return (
    <div className="space-y-5">
      <div className="flex flex-wrap items-start justify-between gap-3 border-b pb-3" style={{ borderColor: theme.palette.border }}>
        <div>
          <h2 className="text-base font-semibold">Verification · {result.incidentId}</h2>
          <p className="text-xs mt-0.5 am-mono" style={{ color: isVerified ? theme.palette.verified : theme.palette.failure }}>
            {formatEvidenceText(result.evidence)}
            {result.oneChangeMinimal ? ' · one-change minimal' : ''}
          </p>
        </div>
        <button
          type="button"
          onClick={() => onNavigate('export')}
          className="px-3.5 py-1.5 text-xs font-medium rounded cursor-pointer whitespace-nowrap shrink-0"
          style={{ backgroundColor: theme.palette.primary, color: theme.palette.bg }}
        >
          Preview export
        </button>
      </div>

      <p className="text-xs leading-relaxed" style={{ color: theme.palette.text }}>
        {sanitiseText(result.reason, scenario.secretSentinels).text}
      </p>

      {/* Control matrix */}
      <div className="grid grid-cols-2 sm:grid-cols-4 gap-3 text-xs">
        {[
          ['Failing input', result.controls.failing],
          ['Passing input', result.controls.passing],
          ['Proposed subset', result.controls.subset],
          ['Empty control', result.controls.empty],
        ].map(([label, val]) => (
          <div key={label} className="p-3 border rounded" style={{ borderColor: theme.palette.border, backgroundColor: theme.palette.surfaceElevated }}>
            <div className="text-[11px]" style={{ color: theme.palette.muted }}>
              {label}
            </div>
            <div className="am-mono text-sm font-semibold mt-1" style={{ color: theme.palette.text }}>
              {val}
            </div>
          </div>
        ))}
      </div>

      <div className="grid grid-cols-1 sm:grid-cols-2 gap-4 text-xs border-t pt-4" style={{ borderColor: theme.palette.border }}>
        <div>
          <div style={{ color: theme.palette.muted }}>Proposed subset</div>
          <div className="am-mono mt-1" style={{ color: isVerified ? theme.palette.verified : theme.palette.text }}>
            {result.candidateFiles.join(', ') || '(none)'}
          </div>
        </div>
        <div>
          <div style={{ color: theme.palette.muted }}>Discarded during shrinking</div>
          <div className="am-mono mt-1" style={{ color: theme.palette.muted }}>
            {result.discardedFiles.join(', ') || '(none)'}
          </div>
        </div>
      </div>

      <div className="space-y-1.5 text-xs border-t pt-4" style={{ borderColor: theme.palette.border }}>
        <div className="font-medium">Limitations &amp; scope</div>
        <ul className="space-y-1 list-disc list-inside" style={{ color: theme.palette.muted }}>
          {result.limits.map((lim) => (
            <li key={lim}>{sanitiseText(lim, scenario.secretSentinels).text}</li>
          ))}
        </ul>
      </div>
    </div>
  );
}

interface RecallViewProps {
  theme: ThemeDefinition;
}

export function RecallView({ theme }: RecallViewProps) {
  const [query, setQuery] = useState('');
  const [outcomeFilter, setOutcomeFilter] = useState<'all' | 'verified_for_check' | 'inconclusive'>('all');

  const results = useMemo(() => {
    const q = query.trim().toLowerCase();
    return RECALL_HISTORY.filter((r) => {
      if (outcomeFilter !== 'all' && r.evidence !== outcomeFilter) return false;
      if (!q) return true;
      return (
        r.errorMarker.toLowerCase().includes(q) ||
        r.projectAlias.toLowerCase().includes(q) ||
        r.checkName.toLowerCase().includes(q) ||
        r.contextSummary.toLowerCase().includes(q) ||
        r.candidateFiles.some((f) => f.toLowerCase().includes(q))
      );
    });
  }, [outcomeFilter, query]);

  return (
    <div className="space-y-4">
      <div className="border-b pb-3" style={{ borderColor: theme.palette.border }}>
        <h2 className="text-base font-semibold">Local recall</h2>
        <p className="text-xs mt-0.5" style={{ color: theme.palette.muted }}>
          Search sanitised error tokens, projects and outcomes. Read-only: old commands are never executed from search results.
        </p>
      </div>

      <div className="flex flex-wrap items-center gap-2">
        <div
          className="flex-1 min-w-[200px] flex items-center gap-2 px-3 py-2 border rounded"
          style={{ borderColor: theme.palette.border, backgroundColor: theme.palette.bg }}
        >
          <Search className="w-3.5 h-3.5 shrink-0" style={{ color: theme.palette.muted }} />
          <input
            type="text"
            aria-label="Search local recall index"
            value={query}
            onChange={(e) => setQuery(e.target.value)}
            placeholder="e.g. cache miss, TOKEN_MISMATCH, itinerary..."
            className="w-full bg-transparent text-xs outline-none"
            style={{ color: theme.palette.text }}
          />
        </div>
        <div className="flex items-center gap-1 p-1 rounded border" style={{ borderColor: theme.palette.border, backgroundColor: theme.palette.surfaceElevated }}>
          {(['all', 'verified_for_check', 'inconclusive'] as const).map((f) => (
            <button
              key={f}
              type="button"
              onClick={() => setOutcomeFilter(f)}
              className="px-2.5 py-1 text-[11px] rounded cursor-pointer whitespace-nowrap shrink-0"
              style={{
                backgroundColor: outcomeFilter === f ? theme.palette.bg : 'transparent',
                color: outcomeFilter === f ? theme.palette.highlight : theme.palette.muted,
              }}
            >
              {f === 'all' ? 'All' : f === 'verified_for_check' ? 'Verified' : 'Inconclusive'}
            </button>
          ))}
        </div>
      </div>

      <div className="border rounded divide-y" style={{ borderColor: theme.palette.border }}>
        {results.length === 0 ? (
          <div className="p-6 text-center text-xs" style={{ color: theme.palette.muted }}>
            No prior records match "{query}".
          </div>
        ) : (
          results.map((rec) => (
            <div key={rec.id} className="p-3.5 space-y-1" style={{ borderColor: theme.palette.border }}>
              <div className="flex flex-wrap items-center justify-between gap-2 text-xs">
                <span className="am-mono font-medium" style={{ color: theme.palette.text }}>
                  {rec.errorMarker} · {rec.projectAlias} / {rec.checkName}
                </span>
                <span
                  className="am-mono text-[11px]"
                  style={{
                    color: rec.evidence === 'verified_for_check' ? theme.palette.verified : rec.evidence === 'inconclusive' ? theme.palette.failure : theme.palette.primary,
                  }}
                >
                  {formatEvidenceText(rec.evidence)} · {rec.date}
                </span>
              </div>
              <div className="text-xs" style={{ color: theme.palette.muted }}>
                {rec.contextSummary}
              </div>
              <div className="text-[11px] am-mono" style={{ color: theme.palette.muted }}>
                {rec.sessionId} · files: {rec.candidateFiles.join(', ')} · {rec.runtimeSummary}
              </div>
            </div>
          ))
        )}
      </div>
    </div>
  );
}

interface ReviewViewProps {
  scenario: FixtureScenario;
  theme: ThemeDefinition;
  result: IsolationResult | null;
}

export function ReviewView({ scenario, theme, result }: ReviewViewProps) {
  const diffs = useMemo(
    () => computeCheckpointDiff(scenario.failCheckpoint.files, scenario.passCheckpoint.files),
    [scenario]
  );

  const unchangedFiles = useMemo(
    () =>
      Object.keys(scenario.passCheckpoint.files).filter(
        (p) => !diffs.some((d) => d.path === p)
      ),
    [diffs, scenario]
  );

  return (
    <div className="space-y-5">
      <div className="border-b pb-3" style={{ borderColor: theme.palette.border }}>
        <h2 className="text-base font-semibold">Session review · {scenario.sessionId}</h2>
        <p className="text-xs mt-0.5" style={{ color: theme.palette.muted }}>
          Changes below are labeled "observed during session" — timing never establishes human or agent authorship.
        </p>
      </div>

      <div className="grid grid-cols-2 sm:grid-cols-4 gap-3 text-xs">
        <div className="p-3 border rounded" style={{ borderColor: theme.palette.border, backgroundColor: theme.palette.surfaceElevated }}>
          <div className="text-[11px]" style={{ color: theme.palette.muted }}>Recovered checks</div>
          <div className="am-mono text-base font-semibold mt-1" style={{ color: theme.palette.verified }}>1</div>
        </div>
        <div className="p-3 border rounded" style={{ borderColor: theme.palette.border, backgroundColor: theme.palette.surfaceElevated }}>
          <div className="text-[11px]" style={{ color: theme.palette.muted }}>Newly failing</div>
          <div className="am-mono text-base font-semibold mt-1">0</div>
        </div>
        <div className="p-3 border rounded" style={{ borderColor: theme.palette.border, backgroundColor: theme.palette.surfaceElevated }}>
          <div className="text-[11px]" style={{ color: theme.palette.muted }}>Modified files</div>
          <div className="am-mono text-base font-semibold mt-1">{diffs.length}</div>
        </div>
        <div className="p-3 border rounded" style={{ borderColor: theme.palette.border, backgroundColor: theme.palette.surfaceElevated }}>
          <div className="text-[11px]" style={{ color: theme.palette.muted }}>Unchanged files</div>
          <div className="am-mono text-base font-semibold mt-1">{unchangedFiles.length}</div>
        </div>
      </div>

      <div className="border rounded divide-y" style={{ borderColor: theme.palette.border }}>
        {diffs.map((d) => {
          const kept = result?.evidence === 'verified_for_check' && result.candidateFiles.includes(d.path);
          return (
            <div key={d.path} className="px-3.5 py-2.5 flex items-center justify-between gap-3 text-xs" style={{ borderColor: theme.palette.border }}>
              <div>
                <div className="am-mono" style={{ color: theme.palette.text }}>
                  {d.path}
                </div>
                <div className="text-[11px]" style={{ color: theme.palette.muted }}>
                  observed during session · +{d.linesAdded} / -{d.linesRemoved} lines
                </div>
              </div>
              <span className="am-mono text-[11px]" style={{ color: kept ? theme.palette.verified : theme.palette.muted }}>
                {kept ? 'required for check' : result ? 'discarded / optional' : 'untested'}
              </span>
            </div>
          );
        })}
        {unchangedFiles.map((path) => (
          <div key={path} className="px-3.5 py-2.5 flex items-center justify-between gap-3 text-xs" style={{ borderColor: theme.palette.border }}>
            <span className="am-mono" style={{ color: theme.palette.muted }}>{path}</span>
            <span className="am-mono text-[11px]" style={{ color: theme.palette.muted }}>unchanged</span>
          </div>
        ))}
      </div>
    </div>
  );
}

interface RecoveryViewProps {
  scenario: FixtureScenario;
  theme: ThemeDefinition;
}

export function RecoveryView({ scenario, theme }: RecoveryViewProps) {
  const [simulateDrift, setSimulateDrift] = useState(false);

  const patchItems = useMemo(() => {
    const liveDigests: Record<string, string | null> = {};
    const passKeys = Object.keys(scenario.passCheckpoint.files);
    passKeys.forEach((p, idx) => {
      liveDigests[p] =
        simulateDrift && idx === 0
          ? shortDigest('local-uncommitted-edit')
          : scenario.passCheckpoint.files[p].digest;
    });
    return buildRecoveryPreview(
      scenario.failCheckpoint.files,
      scenario.passCheckpoint.files,
      liveDigests
    );
  }, [scenario, simulateDrift]);

  return (
    <div className="space-y-4">
      <div className="flex flex-wrap items-start justify-between gap-3 border-b pb-3" style={{ borderColor: theme.palette.border }}>
        <div>
          <h2 className="text-base font-semibold">Recovery patch preview</h2>
          <p className="text-xs mt-0.5" style={{ color: theme.palette.muted }}>
            Inverse patch from {scenario.passCheckpoint.id} back to {scenario.failCheckpoint.id}. Read-only preview — no direct overwrite.
          </p>
        </div>
        <label className="flex items-center gap-2 text-xs cursor-pointer">
          <input
            type="checkbox"
            checked={simulateDrift}
            onChange={(e) => setSimulateDrift(e.target.checked)}
          />
          <span style={{ color: simulateDrift ? theme.palette.failure : theme.palette.muted }}>
            Simulate live-file drift
          </span>
        </label>
      </div>

      <div className="space-y-3">
        {patchItems.map((item) => (
          <div key={item.path} className="border rounded overflow-hidden" style={{ borderColor: item.status === 'conflict' ? theme.palette.failure : theme.palette.border }}>
            <div className="px-3.5 py-2 flex items-center justify-between gap-3 text-xs border-b" style={{ borderColor: theme.palette.border, backgroundColor: theme.palette.surfaceElevated }}>
              <span className="am-mono font-medium">{item.path}</span>
              <span className="am-mono text-[11px]" style={{ color: item.status === 'clean' ? theme.palette.verified : theme.palette.failure }}>
                {item.status === 'clean' ? 'digest match (clean)' : 'CONFLICT · apply refused'}
              </span>
            </div>
            {item.conflictReason && (
              <div className="px-3.5 py-2 text-xs" style={{ color: theme.palette.failure }}>
                {item.conflictReason}
              </div>
            )}
            <pre
              className="am-mono text-[11px] p-3 overflow-x-auto leading-relaxed"
              style={{ backgroundColor: theme.palette.bg, color: theme.palette.muted }}
            >
              {sanitiseText(item.patchText, scenario.secretSentinels).text}
            </pre>
          </div>
        ))}
      </div>
    </div>
  );
}

interface ExportViewProps {
  scenario: FixtureScenario;
  theme: ThemeDefinition;
  result: IsolationResult | null;
}

export function ExportView({ scenario, theme, result }: ExportViewProps) {
  const [format, setFormat] = useState<'markdown' | 'json'>('markdown');
  const [copied, setCopied] = useState(false);

  const output = useMemo(() => {
    if (format === 'json') {
      return JSON.stringify(buildIncidentReportJson(scenario, result), null, 2);
    }
    return buildExportMarkdown(scenario, result, true);
  }, [format, result, scenario]);

  const sentinelFound = (scenario.secretSentinels ?? []).some((s) => output.includes(s));

  const handleCopy = async () => {
    try {
      await navigator.clipboard.writeText(output);
      setCopied(true);
      window.setTimeout(() => setCopied(false), 1800);
    } catch {
      // Fallback ignored in sandbox without clipboard permission
    }
  };

  const handleDownload = () => {
    const ext = format === 'json' ? 'json' : 'md';
    const blob = new Blob([output], { type: 'text/plain;charset=utf-8' });
    const url = URL.createObjectURL(blob);
    const a = document.createElement('a');
    a.href = url;
    a.download = `aftermath-${scenario.incidentId}.${ext}`;
    a.click();
    URL.revokeObjectURL(url);
  };

  return (
    <div className="space-y-4">
      <div className="flex flex-wrap items-center justify-between gap-3 border-b pb-3" style={{ borderColor: theme.palette.border }}>
        <div>
          <h2 className="text-base font-semibold">Sanitised teammate export</h2>
          <p className="text-xs mt-0.5" style={{ color: theme.palette.muted }}>
            Source contents are omitted by default. Secret scan: {sentinelFound ? 'sentinel detected' : '0 sentinels leaked'}.
          </p>
        </div>
        <div className="flex items-center gap-2">
          <div className="flex items-center gap-1 p-1 border rounded" style={{ borderColor: theme.palette.border }}>
            {(['markdown', 'json'] as const).map((fmt) => (
              <button
                key={fmt}
                type="button"
                onClick={() => setFormat(fmt)}
                className="px-2.5 py-1 text-[11px] am-mono rounded cursor-pointer whitespace-nowrap shrink-0"
                style={{
                  backgroundColor: format === fmt ? theme.palette.surfaceElevated : 'transparent',
                  color: format === fmt ? theme.palette.highlight : theme.palette.muted,
                }}
              >
                {fmt}
              </button>
            ))}
          </div>
          <button
            type="button"
            onClick={handleCopy}
            className="px-2.5 py-1.5 text-xs border rounded flex items-center gap-1.5 cursor-pointer whitespace-nowrap shrink-0"
            style={{ borderColor: theme.palette.border, color: theme.palette.text }}
          >
            {copied ? <Check className="w-3.5 h-3.5" /> : <Copy className="w-3.5 h-3.5" />}
            {copied ? 'Copied' : 'Copy'}
          </button>
          <button
            type="button"
            onClick={handleDownload}
            className="px-2.5 py-1.5 text-xs border rounded flex items-center gap-1.5 cursor-pointer whitespace-nowrap shrink-0"
            style={{ borderColor: theme.palette.border, color: theme.palette.text }}
          >
            <Download className="w-3.5 h-3.5" />
            Save
          </button>
        </div>
      </div>

      <pre
        className="am-mono text-[11.5px] p-4 border rounded overflow-x-auto leading-relaxed max-h-[58vh]"
        style={{ borderColor: theme.palette.border, backgroundColor: theme.palette.bg, color: theme.palette.text }}
      >
        {output}
      </pre>
    </div>
  );
}
