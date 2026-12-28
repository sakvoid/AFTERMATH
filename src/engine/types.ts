export type ThemeId =
  | 'event-horizon'
  | 'supernova'
  | 'andromeda'
  | 'eclipse'
  | 'singularity'
  | 'hourglass'
  | 'saturn'
  | 'clockwork'
  | 'butterfly'
  | 'nebula';

export type SplashMode = 'first-launch' | 'always' | 'never';
export type MotionMode = 'full' | 'reduced' | 'off';
export type GlyphMode = 'auto' | 'braille' | 'ascii';

export interface AppearanceConfig {
  version: 1;
  theme: ThemeId;
  splash: SplashMode;
  motion: MotionMode;
  glyphs: GlyphMode;
  art: boolean;
  highContrast: boolean;
  fps: number;
  seed: number;
}

export interface ThemeDefinition {
  id: ThemeId;
  name: string;
  tagline: string;
  scrubHint: string;
  verifyHint: string;
  palette: {
    bg: string;
    surface: string;
    surfaceElevated: string;
    border: string;
    primary: string;
    secondary: string;
    highlight: string;
    verified: string;
    failure: string;
    text: string;
    muted: string;
  };
}

export type SessionState = 'IDLE' | 'RECORDING' | 'REPLAYING';

export type EvidenceLabel =
  | 'observed'
  | 'candidate'
  | 'reproduced'
  | 'verified_for_check'
  | 'inconclusive';

export interface CheckDefinition {
  name: string;
  argv: string[];
  cwd: string;
  timeoutS: number;
  runnerImage: string;
  expectedExit: number;
  failureMarker: string;
}

export interface FailureSignature {
  exit: number;
  marker: string;
  summary: string;
}

export interface CapturedFile {
  path: string;
  content: string;
  mode: string;
  digest: string;
  bytes: number;
  isSymlink?: boolean;
  isBinary?: boolean;
  skippedReason?: string;
}

export interface RuntimeFacts {
  os: string;
  runnerMode: 'fixture-runner' | 'container-unavailable';
  runnerImage: string;
  imageId: string;
  cwd: string;
  envPresent: string[]; // Approved variable names only — never values
}

export interface Checkpoint {
  id: string;
  sessionId: string;
  label: string;
  seq: number;
  timestamp: string;
  completeness: 'complete' | 'incomplete';
  omittedPaths: { path: string; reason: string }[];
  files: Record<string, CapturedFile>;
  runtime: RuntimeFacts;
  manifestDigest: string;
  bytesUsed: number;
}

export interface CheckRun {
  id: string;
  checkpointId: string;
  checkName: string;
  checkDigest: string;
  imageId: string;
  seq: number;
  timestamp: string;
  verdict: 'pass' | 'fail' | 'timeout' | 'error';
  durationMs: number;
  signature: FailureSignature | null;
  sanitisedSummary: string;
  exitCode: number;
}

export type TimelineEventKind =
  | 'session_start'
  | 'checkpoint'
  | 'check_run'
  | 'isolation_start'
  | 'isolation_end'
  | 'session_stop'
  | 'policy_skip';

export interface TimelineEvent {
  seq: number;
  timestamp: string;
  kind: TimelineEventKind;
  summary: string;
  checkpointId?: string;
  runId?: string;
  verdict?: 'pass' | 'fail' | 'timeout' | 'error' | 'info';
  detail?: string;
}

export interface CandidateRank {
  path: string;
  kind: 'modified' | 'added' | 'removed' | 'renamed';
  reason: string;
  basis: 'error-path' | 'dependency' | 'tested-route' | 'proximity';
  status: 'pending' | 'kept' | 'discarded' | 'required' | 'unknown';
  linesAdded: number;
  linesRemoved: number;
  note?: string;
}

export type TrialPhase =
  | 'control_fail'
  | 'control_pass'
  | 'reduce'
  | 'verify_subset'
  | 'verify_empty'
  | 'minimality';

export type TrialOutcome =
  | 'passed'
  | 'matched_failure'
  | 'different_failure'
  | 'timeout'
  | 'harness_error'
  | 'skipped_budget';

export interface TrialRecord {
  id: number;
  phase: TrialPhase;
  appliedFiles: string[];
  removedFiles: string[];
  outcome: TrialOutcome;
  exitCode: number | null;
  marker: string | null;
  durationMs: number;
  cached: boolean;
  inputDigest: string;
  note: string;
}

export interface IsolationControls {
  failing: string;
  passing: string;
  subset: string;
  empty: string;
}

export interface IsolationResult {
  incidentId: string;
  checkName: string;
  fromCheckpointId: string;
  toCheckpointId: string;
  evidence: EvidenceLabel;
  failure: FailureSignature;
  candidateFiles: string[];
  bestTestedSet: string[];
  discardedFiles: string[];
  trials: TrialRecord[];
  trialsUsed: number;
  trialsLimit: number;
  elapsedMs: number;
  timeLimitMs: number;
  controls: IsolationControls;
  oneChangeMinimal: boolean;
  limits: string[];
  reason: string;
  cancelled?: boolean;
}

export interface RecallRecord {
  id: string;
  sessionId: string;
  projectAlias: string;
  date: string;
  checkName: string;
  errorMarker: string;
  runtimeSummary: string;
  evidence: EvidenceLabel;
  candidateFiles: string[];
  contextSummary: string;
}

export interface RecoveryPatchItem {
  path: string;
  status: 'clean' | 'conflict' | 'missing_live' | 'untracked';
  baseDigest: string;
  targetDigest: string;
  liveDigest: string;
  patchText: string;
  conflictReason?: string;
}

export interface FixtureScenario {
  id: string;
  title: string;
  shortLabel: string;
  description: string;
  projectAlias: string;
  sessionId: string;
  incidentId: string;
  check: CheckDefinition;
  maxTrials: number;
  maxSeconds: number;
  repeats: number;
  failCheckpoint: Checkpoint;
  passCheckpoint: Checkpoint;
  failRun: CheckRun;
  passRun: CheckRun;
  earlierPassRun?: CheckRun;
  events: TimelineEvent[];
  secretSentinels?: string[];
  envValuesDoNotStore?: Record<string, string>;
  confounders?: string[];
  missingEvidence?: string[];
  expectedEvidenceHint: string;
  /** Deterministic probe evaluator simulating /fixture/probe inside the clean runner */
  probeMode:
    | 'cache-key'
    | 'coupled-pair'
    | 'unrelated-compile'
    | 'flaky'
    | 'timeout'
    | 'budget-exhaust';
}

export type AppView =
  | 'overview'
  | 'start'
  | 'timeline'
  | 'investigate'
  | 'isolate'
  | 'verify'
  | 'recall'
  | 'review'
  | 'recovery'
  | 'export';

export interface SceneSignals {
  sessionState: SessionState;
  evidence: EvidenceLabel;
  scrubProgress: number; // 0..1 across session
  lastVerdict: 'none' | 'pass' | 'fail' | 'inconclusive';
  discardedRatio: number; // 0..1 during isolation
  trialPulse: number; // increments when replay result arrives
  highContrast: boolean;
  glyphMode: 'braille' | 'ascii';
  splashProgress?: number; // 0..1 during 2.4s splash, undefined otherwise
}

export interface RenderedSceneGrid {
  rows: string[];
  colors: string[][]; // per-cell hex color
  cols: number;
  rowCount: number;
}
