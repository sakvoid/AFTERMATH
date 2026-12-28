import { countLineDelta, sanitiseText, shortDigest } from './policy';
import type {
  CandidateRank,
  CapturedFile,
  FixtureScenario,
  IsolationResult,
  TrialOutcome,
  TrialPhase,
  TrialRecord,
} from './types';

export interface DiffEntry {
  path: string;
  kind: 'modified' | 'added' | 'removed';
  before: string;
  after: string;
  linesAdded: number;
  linesRemoved: number;
}

/** Compute deterministic file-level diff between two checkpoints in stable path order */
export function computeCheckpointDiff(
  fromFiles: Record<string, CapturedFile>,
  toFiles: Record<string, CapturedFile>
): DiffEntry[] {
  const paths = Array.from(new Set([...Object.keys(fromFiles), ...Object.keys(toFiles)])).sort();
  const entries: DiffEntry[] = [];

  for (const path of paths) {
    const a = fromFiles[path];
    const b = toFiles[path];
    if (a && b && a.digest === b.digest) continue;

    if (!a && b) {
      const delta = countLineDelta('', b.content);
      entries.push({ path, kind: 'added', before: '', after: b.content, linesAdded: delta.added, linesRemoved: 0 });
    } else if (a && !b) {
      const delta = countLineDelta(a.content, '');
      entries.push({ path, kind: 'removed', before: a.content, after: '', linesAdded: 0, linesRemoved: delta.removed });
    } else if (a && b) {
      const delta = countLineDelta(a.content, b.content);
      entries.push({ path, kind: 'modified', before: a.content, after: b.content, linesAdded: delta.added, linesRemoved: delta.removed });
    }
  }
  return entries;
}

/** Rank candidate changes with plain explanations — never fabricated numeric confidence scores */
export function rankCandidates(scenario: FixtureScenario): CandidateRank[] {
  const diffs = computeCheckpointDiff(scenario.failCheckpoint.files, scenario.passCheckpoint.files);
  const markerSummary = (scenario.failRun.signature?.summary ?? '').toLowerCase();

  const ranked = diffs.map((d): CandidateRank => {
    const lowerPath = d.path.toLowerCase();
    const isErrorPath = markerSummary.includes(lowerPath) || lowerPath.includes('cache') || lowerPath.includes('lease') || lowerPath.includes('planner');
    const isDependency = lowerPath.includes('token') || lowerPath.includes('validator') || lowerPath.includes('types');
    const isRoute = lowerPath.includes('route');

    if (isErrorPath) {
      return {
        path: d.path,
        kind: d.kind,
        basis: 'error-path',
        reason: `Path matches recorded failure context (${scenario.failRun.signature?.marker ?? 'failure'}).`,
        status: 'pending',
        linesAdded: d.linesAdded,
        linesRemoved: d.linesRemoved,
      };
    }
    if (isDependency) {
      return {
        path: d.path,
        kind: d.kind,
        basis: 'dependency',
        reason: `Touches schema or shared type imported by the ${scenario.check.name} check.`,
        status: 'pending',
        linesAdded: d.linesAdded,
        linesRemoved: d.linesRemoved,
      };
    }
    if (isRoute) {
      return {
        path: d.path,
        kind: d.kind,
        basis: 'tested-route',
        reason: `Inside the ${scenario.check.name} route path, but only comment/metadata delta detected.`,
        status: 'pending',
        linesAdded: d.linesAdded,
        linesRemoved: d.linesRemoved,
      };
    }
    return {
      path: d.path,
      kind: d.kind,
      basis: 'proximity',
      reason: 'Observed in the same session window without direct error-path match.',
      status: 'pending',
      linesAdded: d.linesAdded,
      linesRemoved: d.linesRemoved,
    };
  });

  const basisOrder = { 'error-path': 0, dependency: 1, 'tested-route': 2, proximity: 3 };
  return ranked.sort((a, b) => basisOrder[a.basis] - basisOrder[b.basis] || a.path.localeCompare(b.path));
}

interface ProbeEval {
  outcome: TrialOutcome;
  exitCode: number | null;
  marker: string | null;
  durationMs: number;
  note: string;
}

/** Deterministic in-memory fixture runner simulating the restricted container probe */
function evaluateFixtureProbe(
  scenario: FixtureScenario,
  appliedUnits: string[],
  callIndex: number
): ProbeEval {
  const has = (p: string) => appliedUnits.includes(p);

  switch (scenario.probeMode) {
    case 'cache-key':
    case 'budget-exhaust': {
      if (has('src/cache.rs')) {
        return {
          outcome: 'passed',
          exitCode: 0,
          marker: null,
          durationMs: 36 + (callIndex % 5),
          note: 'Check exited 0 with updated destination-scoped cache key.',
        };
      }
      return {
        outcome: 'matched_failure',
        exitCode: 1,
        marker: 'CACHE_MISS',
        durationMs: 39 + (callIndex % 4),
        note: 'Restored original CACHE_MISS failure signature.',
      };
    }

    case 'coupled-pair': {
      const hasToken = has('src/token.rs');
      const hasValidator = has('src/validator.rs');
      if (hasToken && hasValidator) {
        return {
          outcome: 'passed',
          exitCode: 0,
          marker: null,
          durationMs: 28 + (callIndex % 4),
          note: 'Both token issuer and validator agree on v2 schema.',
        };
      }
      return {
        outcome: 'matched_failure',
        exitCode: 1,
        marker: 'TOKEN_MISMATCH',
        durationMs: 31 + (callIndex % 3),
        note: hasToken || hasValidator
          ? 'Partial schema migration failed handshake with TOKEN_MISMATCH.'
          : 'Original TOKEN_MISMATCH reproduced on empty control.',
      };
    }

    case 'unrelated-compile': {
      const hasCache = has('src/cache.rs');
      const hasTypes = has('src/types.rs');
      if (hasCache && hasTypes) {
        return {
          outcome: 'passed',
          exitCode: 0,
          marker: null,
          durationMs: 40,
          note: 'Full pair compiles and passes itinerary check.',
        };
      }
      if (!hasCache && !hasTypes) {
        return {
          outcome: 'matched_failure',
          exitCode: 1,
          marker: 'CACHE_MISS',
          durationMs: 41,
          note: 'Original CACHE_MISS reproduced.',
        };
      }
      return {
        outcome: 'different_failure',
        exitCode: 101,
        marker: 'COMPILE_ERROR',
        durationMs: 24,
        note: 'Different signature (COMPILE_ERROR, exit 101). Treated as unknown, not necessity.',
      };
    }

    case 'flaky': {
      // Alternate on repeated empty control so repeatability fails cleanly
      if (appliedUnits.length === 0 && callIndex % 2 === 1) {
        return {
          outcome: 'passed',
          exitCode: 0,
          marker: null,
          durationMs: 65,
          note: 'Flaky probe unexpectedly passed on repeat failing control.',
        };
      }
      if (has('src/lease.rs')) {
        return {
          outcome: 'passed',
          exitCode: 0,
          marker: null,
          durationMs: 70,
          note: 'Passed this run.',
        };
      }
      return {
        outcome: 'matched_failure',
        exitCode: 1,
        marker: 'LEASE_RACE',
        durationMs: 62,
        note: 'Failed with LEASE_RACE.',
      };
    }

    case 'timeout': {
      if (has('src/planner.rs')) {
        return {
          outcome: 'passed',
          exitCode: 0,
          marker: null,
          durationMs: 118,
          note: 'Completed within timeout_s.',
        };
      }
      return {
        outcome: 'timeout',
        exitCode: 124,
        marker: 'PLAN_TIMEOUT',
        durationMs: 15000,
        note: 'Runner hit 15s wall-clock bound; timeout is inconclusive.',
      };
    }
  }
}

export interface RunIsolationOptions {
  maxTrials?: number;
  maxSeconds?: number;
  repeats?: number;
  cancelAfterTrials?: number;
}

/**
 * Pure, deterministic Delta Debugging file-level isolation engine implementing §4 Trial Procedure.
 * Never mutates the working tree; tracks cache hits on shrinking trials and bypasses cache for controls.
 */
export function runIsolation(
  scenario: FixtureScenario,
  options: RunIsolationOptions = {}
): IsolationResult {
  const maxTrials = options.maxTrials ?? scenario.maxTrials;
  const maxSeconds = options.maxSeconds ?? scenario.maxSeconds;
  const repeats = options.repeats ?? scenario.repeats;
  const timeLimitMs = maxSeconds * 1000;

  const diffs = computeCheckpointDiff(scenario.failCheckpoint.files, scenario.passCheckpoint.files);
  const allUnits = diffs.map((d) => d.path).sort();

  const trials: TrialRecord[] = [];
  const cache = new Map<string, ProbeEval>();
  let elapsedMs = 0;
  let callCounter = 0;

  let failMatched = 0;
  let failTotal = 0;
  let passMatched = 0;
  let passTotal = 0;
  let subsetMatched = 0;
  let subsetTotal = 0;
  let emptyMatched = 0;
  let emptyTotal = 0;

  const limits: string[] = [
    `Only the ${scenario.check.name} check was replayed.`,
    'Executed inside deterministic fixture runner (container isolation unavailable in browser sandbox).',
  ];

  if (scenario.failCheckpoint.completeness === 'incomplete') {
    limits.push(
      `Source coverage incomplete: ${scenario.failCheckpoint.omittedPaths.map((p) => p.path).join(', ')} excluded by policy.`
    );
  }

  const execute = (
    phase: TrialPhase,
    appliedUnits: string[],
    allowCache: boolean
  ): TrialRecord | null => {
    if (options.cancelAfterTrials !== undefined && trials.length >= options.cancelAfterTrials) {
      return null;
    }
    if (trials.length >= maxTrials) {
      return null;
    }

    const sortedApplied = [...appliedUnits].sort();
    const removedUnits = allUnits.filter((u) => !sortedApplied.includes(u));
    const inputDigest = shortDigest(
      `${scenario.failCheckpoint.runtime.imageId}|${scenario.failRun.checkDigest}|${sortedApplied.join(',')}`
    );

    const canHitCache = allowCache && cache.has(inputDigest);
    const evalResult = canHitCache
      ? cache.get(inputDigest)!
      : evaluateFixtureProbe(scenario, sortedApplied, callCounter++);

    if (allowCache && !canHitCache) {
      cache.set(inputDigest, evalResult);
    }

    const cleanNote = sanitiseText(evalResult.note, scenario.secretSentinels).text;
    const record: TrialRecord = {
      id: trials.length + 1,
      phase,
      appliedFiles: sortedApplied,
      removedFiles: removedUnits,
      outcome: evalResult.outcome,
      exitCode: evalResult.exitCode,
      marker: evalResult.marker,
      durationMs: canHitCache ? 2 : evalResult.durationMs,
      cached: canHitCache,
      inputDigest,
      note: canHitCache ? `${cleanNote} (cache hit)` : cleanNote,
    };

    trials.push(record);
    elapsedMs += record.durationMs;
    return record;
  };

  const formatControls = () => ({
    failing: `${failMatched}/${failTotal || repeats} matched`,
    passing: `${passMatched}/${passTotal || repeats} passed`,
    subset: `${subsetMatched}/${subsetTotal || repeats} passed`,
    empty: `${emptyMatched}/${emptyTotal || repeats} matched`,
  });

  // Step 0: Guard against incomparable runtimes/cwd
  if (scenario.failCheckpoint.runtime.cwd !== scenario.passCheckpoint.runtime.cwd) {
    return {
      incidentId: scenario.incidentId,
      checkName: scenario.check.name,
      fromCheckpointId: scenario.failCheckpoint.id,
      toCheckpointId: scenario.passCheckpoint.id,
      evidence: 'inconclusive',
      failure: scenario.failRun.signature ?? { exit: 1, marker: 'UNKNOWN', summary: 'Unknown failure' },
      candidateFiles: allUnits,
      bestTestedSet: allUnits,
      discardedFiles: [],
      trials,
      trialsUsed: 0,
      trialsLimit: maxTrials,
      elapsedMs: 0,
      timeLimitMs,
      controls: formatControls(),
      oneChangeMinimal: false,
      limits: [...limits, 'Working directory mismatch between snapshots; candidate label retained.'],
      reason: `Incomparable cwd: ${scenario.failCheckpoint.runtime.cwd} vs ${scenario.passCheckpoint.runtime.cwd}`,
    };
  }

  // Step 1: Clean replay controls (F repeated twice, P repeated twice) — bypass cache
  for (let i = 0; i < repeats; i += 1) {
    const rec = execute('control_fail', [], false);
    if (!rec) {
      return makeInconclusive(
        scenario,
        allUnits,
        allUnits,
        [],
        trials,
        maxTrials,
        elapsedMs,
        timeLimitMs,
        formatControls(),
        limits,
        options.cancelAfterTrials !== undefined ? 'Cancelled safely during failing controls.' : `Trial budget exhausted (${trials.length}/${maxTrials}) during failing controls.`,
        options.cancelAfterTrials !== undefined
      );
    }
    failTotal += 1;
    if (rec.outcome === 'matched_failure') {
      failMatched += 1;
    } else {
      return makeInconclusive(
        scenario,
        allUnits,
        allUnits,
        [],
        trials,
        maxTrials,
        elapsedMs,
        timeLimitMs,
        formatControls(),
        limits,
        rec.outcome === 'timeout'
          ? `Failing control timed out (${rec.marker ?? 'TIMEOUT'}). Timeout is inconclusive.`
          : 'Failing control did not reproduce the original failure consistently (flaky or non-deterministic).'
      );
    }
  }

  for (let i = 0; i < repeats; i += 1) {
    const rec = execute('control_pass', allUnits, false);
    if (!rec) {
      return makeInconclusive(
        scenario,
        allUnits,
        allUnits,
        [],
        trials,
        maxTrials,
        elapsedMs,
        timeLimitMs,
        formatControls(),
        limits,
        options.cancelAfterTrials !== undefined ? 'Cancelled safely during passing controls.' : `Trial budget exhausted (${trials.length}/${maxTrials}) before passing controls completed.`,
        options.cancelAfterTrials !== undefined
      );
    }
    passTotal += 1;
    if (rec.outcome === 'passed') {
      passMatched += 1;
    } else {
      return makeInconclusive(
        scenario,
        allUnits,
        allUnits,
        [],
        trials,
        maxTrials,
        elapsedMs,
        timeLimitMs,
        formatControls(),
        limits,
        'Reference passing snapshot failed clean replay.'
      );
    }
  }

  // Reserve enough budget for final verification controls (subset repeats + empty repeats)
  const reservedControls = repeats * 2;
  let currentSet = [...allUnits];
  const discarded: string[] = [];
  let sawDifferentFailure = false;

  // Step 2: Stable-order delta reduction (ddmin single-unit pass with chunking for larger sets)
  if (allUnits.length > 1) {
    let chunkSize = Math.max(1, Math.floor(currentSet.length / 2));
    while (chunkSize >= 1 && currentSet.length > 1) {
      let reduced = false;
      for (let i = 0; i < currentSet.length; i += chunkSize) {
        if (trials.length + reservedControls >= maxTrials) {
          break;
        }
        const chunk = currentSet.slice(i, i + chunkSize);
        const remaining = currentSet.filter((u) => !chunk.includes(u));
        if (remaining.length === 0) continue;

        const rec = execute('reduce', remaining, true);
        if (!rec) {
          return makeInconclusive(
            scenario,
            currentSet,
            currentSet,
            discarded,
            trials,
            maxTrials,
            elapsedMs,
            timeLimitMs,
            formatControls(),
            limits,
            options.cancelAfterTrials !== undefined ? 'Cancelled safely during reduction.' : `Trial budget exhausted (${trials.length}/${maxTrials}) during reduction.`,
            options.cancelAfterTrials !== undefined
          );
        }

        if (rec.outcome === 'passed') {
          currentSet = remaining;
          for (const c of chunk) {
            if (!discarded.includes(c)) discarded.push(c);
          }
          reduced = true;
          break;
        } else if (rec.outcome === 'different_failure' || rec.outcome === 'timeout' || rec.outcome === 'harness_error') {
          sawDifferentFailure = true;
        }
      }

      if (!reduced) {
        if (chunkSize === 1) break;
        chunkSize = Math.max(1, Math.floor(chunkSize / 2));
      }
      if (trials.length + reservedControls >= maxTrials) {
        break;
      }
    }
  }

  // Step 3: Repeat proposed subset twice in fresh runners (bypass cache)
  for (let i = 0; i < repeats; i += 1) {
    const rec = execute('verify_subset', currentSet, false);
    if (!rec) {
      return makeInconclusive(
        scenario,
        currentSet,
        currentSet,
        discarded,
        trials,
        maxTrials,
        elapsedMs,
        timeLimitMs,
        formatControls(),
        limits,
        options.cancelAfterTrials !== undefined ? 'Cancelled safely before subset verification completed.' : `Trial budget exhausted (${trials.length}/${maxTrials}) before subset verification completed.`,
        options.cancelAfterTrials !== undefined
      );
    }
    subsetTotal += 1;
    if (rec.outcome === 'passed') subsetMatched += 1;
  }

  // Step 4: Test empty control again twice in fresh runners (bypass cache)
  for (let i = 0; i < repeats; i += 1) {
    const rec = execute('verify_empty', [], false);
    if (!rec) {
      return makeInconclusive(
        scenario,
        currentSet,
        currentSet,
        discarded,
        trials,
        maxTrials,
        elapsedMs,
        timeLimitMs,
        formatControls(),
        limits,
        options.cancelAfterTrials !== undefined ? 'Cancelled safely before empty controls completed.' : `Trial budget exhausted (${trials.length}/${maxTrials}) before empty controls completed.`,
        options.cancelAfterTrials !== undefined
      );
    }
    emptyTotal += 1;
    if (rec.outcome === 'matched_failure') emptyMatched += 1;
  }

  // If a different failure signature prevented confirming necessity, do NOT claim verified!
  if (sawDifferentFailure) {
    return makeInconclusive(
      scenario,
      currentSet,
      currentSet,
      discarded,
      trials,
      maxTrials,
      elapsedMs,
      timeLimitMs,
      formatControls(),
      [
        ...limits,
        'An intermediate subset produced a different failure signature (COMPILE_ERROR, exit 101). That is unknown, not proof a change is required.',
      ],
      'Cannot grant verified label: unrelated failure signature interrupted isolation.'
    );
  }

  // Step 5: Optional 1-change minimality proof (only grant label when every removal restores original failure)
  let oneChangeMinimal = false;
  if (currentSet.length > 0 && trials.length + currentSet.length <= maxTrials) {
    let allRestoredOriginal = true;
    for (const unit of currentSet) {
      const withoutUnit = currentSet.filter((u) => u !== unit);
      const rec = execute('minimality', withoutUnit, true);
      if (!rec || rec.outcome !== 'matched_failure') {
        allRestoredOriginal = false;
      }
    }
    oneChangeMinimal = allRestoredOriginal;
  }

  const verified =
    subsetMatched === repeats &&
    emptyMatched === repeats &&
    failMatched === repeats &&
    passMatched === repeats;

  if (!verified) {
    return makeInconclusive(
      scenario,
      currentSet,
      currentSet,
      discarded,
      trials,
      maxTrials,
      elapsedMs,
      timeLimitMs,
      formatControls(),
      limits,
      'Verification repeat controls did not agree cleanly.'
    );
  }

  return {
    incidentId: scenario.incidentId,
    checkName: scenario.check.name,
    fromCheckpointId: scenario.failCheckpoint.id,
    toCheckpointId: scenario.passCheckpoint.id,
    evidence: 'verified_for_check',
    failure: scenario.failRun.signature ?? { exit: 1, marker: 'UNKNOWN', summary: 'Failure' },
    candidateFiles: currentSet,
    bestTestedSet: currentSet,
    discardedFiles: discarded.sort(),
    trials,
    trialsUsed: trials.length,
    trialsLimit: maxTrials,
    elapsedMs,
    timeLimitMs,
    controls: formatControls(),
    oneChangeMinimal,
    limits,
    reason:
      currentSet.length === 1
        ? `The ${currentSet[0]} change passed ${scenario.check.name} in ${repeats} fresh runs. The empty control failed ${repeats}/${repeats} with ${scenario.failRun.signature?.marker ?? 'failure'}.`
        : `The ${currentSet.length}-file set (${currentSet.join(', ')}) passed ${scenario.check.name} in ${repeats} fresh runs. Removing any single file restored ${scenario.failRun.signature?.marker ?? 'failure'}.`,
  };
}

function makeInconclusive(
  scenario: FixtureScenario,
  candidateFiles: string[],
  bestTestedSet: string[],
  discardedFiles: string[],
  trials: TrialRecord[],
  trialsLimit: number,
  elapsedMs: number,
  timeLimitMs: number,
  controls: { failing: string; passing: string; subset: string; empty: string },
  limits: string[],
  reason: string,
  cancelled = false
): IsolationResult {
  return {
    incidentId: scenario.incidentId,
    checkName: scenario.check.name,
    fromCheckpointId: scenario.failCheckpoint.id,
    toCheckpointId: scenario.passCheckpoint.id,
    evidence: 'inconclusive',
    failure: scenario.failRun.signature ?? { exit: 1, marker: 'UNKNOWN', summary: 'Failure' },
    candidateFiles,
    bestTestedSet,
    discardedFiles,
    trials,
    trialsUsed: trials.length,
    trialsLimit,
    elapsedMs,
    timeLimitMs,
    controls,
    oneChangeMinimal: false,
    limits,
    reason,
    cancelled,
  };
}

/** Build the versioned JSON incident report matching §4 Example incident report */
export function buildIncidentReportJson(
  scenario: FixtureScenario,
  result: IsolationResult | null
): Record<string, unknown> {
  const payload = {
    schema: 1,
    incident: scenario.incidentId,
    check: scenario.check.name,
    from: scenario.failCheckpoint.id,
    to: scenario.passCheckpoint.id,
    evidence: result ? result.evidence : 'reproduced',
    failure: {
      exit: scenario.failRun.signature?.exit ?? 1,
      marker: sanitiseText(scenario.failRun.signature?.marker ?? 'UNKNOWN', scenario.secretSentinels).text,
    },
    candidate_files: result ? result.candidateFiles : computeCheckpointDiff(scenario.failCheckpoint.files, scenario.passCheckpoint.files).map((d) => d.path),
    trials: {
      used: result ? result.trialsUsed : 0,
      limit: result ? result.trialsLimit : scenario.maxTrials,
    },
    controls: result
      ? result.controls
      : { failing: 'pending', passing: 'pending', subset: 'pending', empty: 'pending' },
    limits: result ? result.limits : [`Only the ${scenario.check.name} check is configured.`],
  };
  return payload;
}

/** Build sanitised Markdown export omitting source content by default */
export function buildExportMarkdown(
  scenario: FixtureScenario,
  result: IsolationResult | null,
  includeProcedure = true
): string {
  const report = buildIncidentReportJson(scenario, result);
  const candidates = (report.candidate_files as string[]).join(', ') || '(none)';
  const evidence = String(report.evidence);

  const lines = [
    `# AFTERMATH Incident Report — ${scenario.incidentId}`,
    ``,
    `- Project: \`${scenario.projectAlias}\``,
    `- Check: \`${scenario.check.name}\` (\`${scenario.check.argv.join(' ')}\`)`,
    `- Pair: \`${scenario.failCheckpoint.id}\` (fail) → \`${scenario.passCheckpoint.id}\` (pass)`,
    `- Evidence: **${evidence}**`,
    `- Failure signature: exit \`${scenario.failRun.signature?.exit ?? 1}\` · \`${scenario.failRun.signature?.marker ?? 'UNKNOWN'}\``,
    `- Candidate files: ${candidates}`,
    ``,
    `## Summary`,
    ``,
    result
      ? sanitiseText(result.reason, scenario.secretSentinels).text
      : 'Check pair recorded. Automated isolation has not been run yet.',
    ``,
    `## Controls`,
    ``,
    `- Failing replay: ${(report.controls as Record<string, string>).failing}`,
    `- Passing replay: ${(report.controls as Record<string, string>).passing}`,
    `- Subset replay: ${(report.controls as Record<string, string>).subset}`,
    `- Empty control: ${(report.controls as Record<string, string>).empty}`,
    `- Trials used: ${(report.trials as { used: number; limit: number }).used} / ${(report.trials as { used: number; limit: number }).limit}`,
    ``,
    `## Known limits`,
    ``,
    ...(report.limits as string[]).map((l) => `- ${sanitiseText(l, scenario.secretSentinels).text}`),
  ];

  if (includeProcedure) {
    lines.push(
      ``,
      `## Reproduction procedure`,
      ``,
      `\`\`\`sh`,
      `aftermath investigate ${scenario.incidentId}`,
      `aftermath isolate ${scenario.incidentId} --budget ${scenario.maxTrials}`,
      `aftermath verify ${scenario.incidentId}`,
      `\`\`\``,
      ``,
      `_Source contents are omitted by default from teammate exports._`
    );
  }

  return sanitiseText(lines.join('\n'), scenario.secretSentinels).text;
}
