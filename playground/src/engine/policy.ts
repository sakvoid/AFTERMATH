import type {
  AppearanceConfig,
  CapturedFile,
  GlyphMode,
  MotionMode,
  RecoveryPatchItem,
  SplashMode,
  ThemeId,
} from './types';

export const VALID_THEME_IDS: readonly ThemeId[] = [
  'event-horizon',
  'supernova',
  'andromeda',
  'eclipse',
  'singularity',
  'hourglass',
  'saturn',
  'clockwork',
  'butterfly',
  'nebula',
] as const;

export const DEFAULT_APPEARANCE: AppearanceConfig = {
  version: 1,
  theme: 'event-horizon',
  splash: 'first-launch',
  motion: 'full',
  glyphs: 'auto',
  art: true,
  highContrast: false,
  fps: 24,
  seed: 331,
};

export const MAX_FILE_KIB = 256;
export const MAX_SESSION_MIB = 64;
export const RETENTION_DAYS = 14;

/** Deterministic FNV-1a 32-bit digest formatted as compact hex for browser/Node portability */
export function shortDigest(input: string): string {
  let hash = 0x811c9dc5;
  for (let i = 0; i < input.length; i += 1) {
    hash ^= input.charCodeAt(i);
    hash = Math.imul(hash, 0x01000193);
  }
  return (hash >>> 0).toString(16).padStart(8, '0');
}

const SENSITIVE_PATH_PATTERNS: readonly RegExp[] = [
  /(^|\/)\.env($|\.)/i,
  /(^|\/)\.git(\/|$)/i,
  /(^|\/)\.ssh(\/|$)/i,
  /(^|\/)\.aws(\/|$)/i,
  /\.(pem|key|p12|pfx|crt|jks|keystore)$/i,
  /(^|\/)(id_rsa|id_ed25519|credentials\.json|secrets?\.(toml|yaml|yml|json))$/i,
  /(^|\/)(target|node_modules|dist|build)\//i,
];

const SECRET_VALUE_PATTERNS: readonly RegExp[] = [
  /AM_SECRET_SENTINEL_[A-Za-z0-9_]+/g,
  /sk-[A-Za-z0-9]{16,}/g,
  /ghp_[A-Za-z0-9]{20,}/g,
  /AKIA[0-9A-Z]{16}/g,
  /-----BEGIN [A-Z ]+ PRIVATE KEY-----[\s\S]*?-----END [A-Z ]+ PRIVATE KEY-----/g,
  /((?:API_KEY|SECRET|TOKEN|PASSWORD|PRIVATE_KEY)\s*=\s*["']?)[^\s"']+["']?/gi,
];

/** Strip ANSI CSI and OSC escape sequences and control bytes before rendering */
export function stripTerminalControls(raw: string): string {
  return raw
    // OSC sequences
    .replace(/\u001b\][^\u0007\u001b]*(?:\u0007|\u001b\\)/g, '')
    // CSI sequences
    .replace(/\u001b\[[0-?]*[ -/]*[@-~]/g, '')
    // Remaining ESC + C0 controls except \n and \t
    .replace(/[\u0000-\u0008\u000b\u000c\u000e-\u001f\u007f]/g, '');
}

/** Redact suspected secret tokens from error text, logs, summaries, and exports */
export function sanitiseText(raw: string, extraSentinels: string[] = []): {
  text: string;
  redactedCount: number;
} {
  let text = stripTerminalControls(raw);
  let redactedCount = 0;

  for (const sentinel of extraSentinels) {
    if (!sentinel) continue;
    const escaped = sentinel.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');
    const rx = new RegExp(escaped, 'g');
    const matches = text.match(rx);
    if (matches) {
      redactedCount += matches.length;
      text = text.replace(rx, '[REDACTED]');
    }
  }

  for (const pattern of SECRET_VALUE_PATTERNS) {
    text = text.replace(pattern, (match, prefix?: string) => {
      redactedCount += 1;
      if (prefix && pattern.source.includes('=')) {
        return `${prefix}[REDACTED]`;
      }
      return '[REDACTED]';
    });
  }

  return { text, redactedCount };
}

export interface PolicyEvaluation {
  allowed: boolean;
  reason?: string;
}

/** Evaluate whether a file path and content satisfy AFTERMATH's capture boundary policy */
export function evaluateCapturePolicy(
  path: string,
  content: string,
  options: {
    isSymlink?: boolean;
    isBinary?: boolean;
    maxFileBytes?: number;
    remainingSessionBytes?: number;
    extraSentinels?: string[];
  } = {}
): PolicyEvaluation {
  const maxFileBytes = options.maxFileBytes ?? MAX_FILE_KIB * 1024;
  const remaining = options.remainingSessionBytes ?? MAX_SESSION_MIB * 1024 * 1024;

  // Normalise and refuse path traversal or absolute paths
  const normalised = path.replace(/\\/g, '/');
  if (
    !normalised ||
    normalised.startsWith('/') ||
    normalised.includes('\0') ||
    /^[A-Za-z]:/.test(normalised) ||
    normalised.split('/').some((seg) => seg === '..')
  ) {
    return { allowed: false, reason: 'Path traversal or absolute path refused' };
  }

  if (options.isSymlink) {
    return { allowed: false, reason: 'Symlink refused' };
  }

  if (options.isBinary) {
    return { allowed: false, reason: 'Binary file refused' };
  }

  for (const rx of SENSITIVE_PATH_PATTERNS) {
    if (rx.test(normalised)) {
      return { allowed: false, reason: 'Sensitive or generated path excluded by policy' };
    }
  }

  const byteLen = new TextEncoder().encode(content).length;
  if (byteLen > maxFileBytes) {
    return {
      allowed: false,
      reason: `File exceeds ${Math.round(maxFileBytes / 1024)} KiB cap`,
    };
  }

  if (byteLen > remaining) {
    return { allowed: false, reason: 'Session storage budget exhausted' };
  }

  const scan = sanitiseText(content, options.extraSentinels);
  if (scan.redactedCount > 0) {
    return {
      allowed: false,
      reason: 'Suspected secret-bearing content skipped (coverage incomplete)',
    };
  }

  return { allowed: true };
}

/** Generate a clean unified inverse diff preview from post-change (target) back to pre-change (base) */
export function buildUnifiedInversePatch(
  path: string,
  baseContent: string,
  targetContent: string
): string {
  const baseLines = baseContent.split('\n');
  const targetLines = targetContent.split('\n');
  const out: string[] = [
    `--- a/${path} (current)`,
    `+++ b/${path} (restored)`,
  ];

  const maxLen = Math.max(baseLines.length, targetLines.length);
  let hunkStart = -1;
  const hunkLines: string[] = [];

  for (let i = 0; i < maxLen; i += 1) {
    const t = targetLines[i];
    const b = baseLines[i];
    if (t !== b) {
      if (hunkStart === -1) hunkStart = i + 1;
      if (t !== undefined) hunkLines.push(`-${t}`);
      if (b !== undefined) hunkLines.push(`+${b}`);
    } else if (hunkStart !== -1 && i < maxLen - 1) {
      // Keep small context line
      hunkLines.push(` ${t}`);
    }
  }

  if (hunkLines.length === 0) {
    return `${out.join('\n')}\n@@ -0,0 +0,0 @@\n (no textual delta)`;
  }

  out.push(`@@ -${hunkStart},${targetLines.length} +${hunkStart},${baseLines.length} @@`);
  out.push(...hunkLines);
  return out.join('\n');
}

/** Conflict-aware recovery preview between base (failing) and target (passing) against live files */
export function buildRecoveryPreview(
  baseFiles: Record<string, CapturedFile>,
  targetFiles: Record<string, CapturedFile>,
  liveDigests: Record<string, string | null>
): RecoveryPatchItem[] {
  const allPaths = Array.from(
    new Set([...Object.keys(baseFiles), ...Object.keys(targetFiles)])
  ).sort();

  const items: RecoveryPatchItem[] = [];
  for (const path of allPaths) {
    const base = baseFiles[path];
    const target = targetFiles[path];
    if (!base && !target) continue;
    if (base && target && base.digest === target.digest) continue;

    const baseDigest = base?.digest ?? 'absent';
    const targetDigest = target?.digest ?? 'absent';
    const liveDigest = Object.prototype.hasOwnProperty.call(liveDigests, path)
      ? liveDigests[path]
      : targetDigest;

    if (liveDigest === null) {
      items.push({
        path,
        status: 'missing_live',
        baseDigest,
        targetDigest,
        liveDigest: 'missing',
        patchText: buildUnifiedInversePatch(path, base?.content ?? '', target?.content ?? ''),
        conflictReason: 'Live file is missing from working tree; automatic apply refused.',
      });
      continue;
    }

    if (liveDigest !== targetDigest) {
      items.push({
        path,
        status: 'conflict',
        baseDigest,
        targetDigest,
        liveDigest,
        patchText: buildUnifiedInversePatch(path, base?.content ?? '', target?.content ?? ''),
        conflictReason: `Three-way conflict: live digest ${liveDigest} differs from recorded checkpoint ${targetDigest}.`,
      });
      continue;
    }

    items.push({
      path,
      status: 'clean',
      baseDigest,
      targetDigest,
      liveDigest,
      patchText: buildUnifiedInversePatch(path, base?.content ?? '', target?.content ?? ''),
    });
  }

  return items;
}

/** Count changed lines between two file contents */
export function countLineDelta(before: string, after: string): { added: number; removed: number } {
  const a = before.split('\n');
  const b = after.split('\n');
  const maxLen = Math.max(a.length, b.length);
  let added = 0;
  let removed = 0;
  for (let i = 0; i < maxLen; i += 1) {
    if (a[i] !== b[i]) {
      if (a[i] !== undefined) removed += 1;
      if (b[i] !== undefined) added += 1;
    }
  }
  return { added, removed };
}

/** Format appearance.toml matching §6 of the spec */
export function serializeAppearanceToml(cfg: AppearanceConfig): string {
  return [
    `version = ${cfg.version}`,
    `theme = "${cfg.theme}"`,
    `splash = "${cfg.splash}"`,
    `motion = "${cfg.motion}"`,
    `glyphs = "${cfg.glyphs}"`,
    `art = ${cfg.art}`,
    `high_contrast = ${cfg.highContrast}`,
    `fps = ${cfg.fps}`,
    `seed = ${cfg.seed}`,
  ].join('\n');
}

/** Parse and validate appearance config, gracefully falling back to event-horizon with a warning on missing/unknown theme */
export function parseAppearanceConfig(raw: string | null): {
  config: AppearanceConfig;
  warning: string | null;
} {
  if (!raw) return { config: { ...DEFAULT_APPEARANCE }, warning: null };
  try {
    const parsed = JSON.parse(raw) as Partial<AppearanceConfig>;
    let warning: string | null = null;
    let theme: ThemeId = DEFAULT_APPEARANCE.theme;
    if (parsed.theme && (VALID_THEME_IDS as readonly string[]).includes(parsed.theme)) {
      theme = parsed.theme;
    } else if (parsed.theme) {
      warning = `Saved theme "${parsed.theme}" is missing; using event-horizon for this run without overwriting.`;
    }

    const splash: SplashMode =
      parsed.splash === 'always' || parsed.splash === 'never' || parsed.splash === 'first-launch'
        ? parsed.splash
        : DEFAULT_APPEARANCE.splash;
    const motion: MotionMode =
      parsed.motion === 'reduced' || parsed.motion === 'off' || parsed.motion === 'full'
        ? parsed.motion
        : DEFAULT_APPEARANCE.motion;
    const glyphs: GlyphMode =
      parsed.glyphs === 'braille' || parsed.glyphs === 'ascii' || parsed.glyphs === 'auto'
        ? parsed.glyphs
        : DEFAULT_APPEARANCE.glyphs;

    return {
      config: {
        version: 1,
        theme,
        splash,
        motion,
        glyphs,
        art: typeof parsed.art === 'boolean' ? parsed.art : true,
        highContrast: typeof parsed.highContrast === 'boolean' ? parsed.highContrast : false,
        fps: typeof parsed.fps === 'number' && parsed.fps >= 4 && parsed.fps <= 30 ? parsed.fps : 24,
        seed: typeof parsed.seed === 'number' ? parsed.seed : 331,
      },
      warning,
    };
  } catch {
    return {
      config: { ...DEFAULT_APPEARANCE },
      warning: 'Appearance preferences could not be read; using defaults for this session.',
    };
  }
}

export function buildProjectConfigToml(projectAlias: string, checkName: string, marker: string): string {
  return [
    `version = 1`,
    `project = "${projectAlias}"`,
    `include = ["src/**", "tests/**", "Cargo.toml", "Cargo.lock"]`,
    `max_file_kib = ${MAX_FILE_KIB}`,
    `max_session_mib = ${MAX_SESSION_MIB}`,
    `retention_days = ${RETENTION_DAYS}`,
    `capture_output = "summary"`,
    ``,
    `[checks.${checkName}]`,
    `argv = ["/fixture/probe", "${checkName}"]`,
    `cwd = "."`,
    `timeout_s = 15`,
    `runner_image = "aftermath-fixture:local"`,
    `expected_exit = 0`,
    `failure_marker = "${marker}"`,
    ``,
    `[replay]`,
    `max_trials = 24`,
    `max_seconds = 180`,
    `repeats = 2`,
    `network = "none"`,
  ].join('\n');
}
