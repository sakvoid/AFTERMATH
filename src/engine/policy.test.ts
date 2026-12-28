import assert from 'node:assert/strict';
import test from 'node:test';
import {
  buildRecoveryPreview,
  DEFAULT_APPEARANCE,
  evaluateCapturePolicy,
  parseAppearanceConfig,
  sanitiseText,
  serializeAppearanceToml,
  shortDigest,
  stripTerminalControls,
} from './policy';

test('capture policy refuses path traversal, symlinks, binaries, .env, and keys', () => {
  assert.equal(evaluateCapturePolicy('../etc/passwd', 'hello').allowed, false);
  assert.equal(evaluateCapturePolicy('/abs/path.rs', 'hello').allowed, false);
  assert.equal(evaluateCapturePolicy('src/link.rs', 'hello', { isSymlink: true }).allowed, false);
  assert.equal(evaluateCapturePolicy('src/bin.wasm', 'hello', { isBinary: true }).allowed, false);
  assert.equal(evaluateCapturePolicy('.env', 'FOO=bar').allowed, false);
  assert.equal(evaluateCapturePolicy('certs/server.key', 'content').allowed, false);
  assert.equal(evaluateCapturePolicy('src/app.rs', 'fn main() {}').allowed, true);
});

test('capture policy skips suspected secret-bearing content', () => {
  const res = evaluateCapturePolicy('src/config.rs', 'let t = "AM_SECRET_SENTINEL_9f3c2a";');
  assert.equal(res.allowed, false);
  assert.match(res.reason ?? '', /secret/i);
});

test('sanitiseText strips ANSI CSI/OSC sequences and redacts secret sentinels', () => {
  const raw = '\u001b[31mFAIL\u001b[0m \u001b]0;title\u0007 token=AM_SECRET_SENTINEL_9f3c2a';
  const clean = stripTerminalControls(raw);
  assert.equal(clean.includes('\u001b'), false);
  const redacted = sanitiseText(raw, ['AM_SECRET_SENTINEL_9f3c2a']);
  assert.equal(redacted.text.includes('AM_SECRET_SENTINEL_9f3c2a'), false);
  assert.ok(redacted.redactedCount >= 1);
  assert.match(redacted.text, /\[REDACTED\]/);
});

test('recovery preview detects three-way conflict when live digest differs', () => {
  const base = {
    'src/cache.rs': { path: 'src/cache.rs', content: 'v1', mode: '100644', digest: shortDigest('v1'), bytes: 2 },
  };
  const target = {
    'src/cache.rs': { path: 'src/cache.rs', content: 'v2', mode: '100644', digest: shortDigest('v2'), bytes: 2 },
  };

  const clean = buildRecoveryPreview(base, target, { 'src/cache.rs': shortDigest('v2') });
  assert.equal(clean[0].status, 'clean');

  const conflict = buildRecoveryPreview(base, target, { 'src/cache.rs': shortDigest('v3-edited') });
  assert.equal(conflict[0].status, 'conflict');
  assert.match(conflict[0].conflictReason ?? '', /Three-way conflict/);

  const missing = buildRecoveryPreview(base, target, { 'src/cache.rs': null });
  assert.equal(missing[0].status, 'missing_live');
});

test('appearance config falls back cleanly when theme is missing', () => {
  const { config, warning } = parseAppearanceConfig(JSON.stringify({ theme: 'nonexistent-theme' }));
  assert.equal(config.theme, 'event-horizon');
  assert.ok(warning && warning.includes('nonexistent-theme'));

  const toml = serializeAppearanceToml(DEFAULT_APPEARANCE);
  assert.match(toml, /theme = "event-horizon"/);
  assert.match(toml, /fps = 24/);
});
