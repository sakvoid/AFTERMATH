import assert from 'node:assert/strict';
import test from 'node:test';
import { VALID_THEME_IDS } from '../engine/policy';
import type { SceneSignals } from '../engine/types';
import { renderScene } from './renderer';

const BASE_SIGNALS: SceneSignals = {
  sessionState: 'IDLE',
  evidence: 'candidate',
  scrubProgress: 0.5,
  lastVerdict: 'none',
  discardedRatio: 0,
  trialPulse: 0,
  highContrast: false,
  glyphMode: 'braille',
};

test('every theme renders deterministically with fixed seed and timestamp', () => {
  for (const id of VALID_THEME_IDS) {
    const a = renderScene(id, 40, 18, 2.5, 331, BASE_SIGNALS);
    const b = renderScene(id, 40, 18, 2.5, 331, BASE_SIGNALS);
    assert.deepEqual(a.rows, b.rows, `${id} should be deterministic`);
    assert.equal(a.rows.length, 18);
    assert.equal(a.rows[0].length, 40);
    // Ensure valid Braille or space chars only, zero ANSI/control chars
    for (const row of a.rows) {
      for (const ch of row) {
        const cp = ch.codePointAt(0)!;
        assert.ok(cp === 0x20 || (cp >= 0x2800 && cp <= 0x28ff), `Unexpected glyph ${cp}`);
      }
    }
  }
});

test('all ten themes produce distinct geometry, not mere colour swaps', () => {
  const frames = new Map<string, string>();
  for (const id of VALID_THEME_IDS) {
    const rendered = renderScene(id, 44, 20, 1.25, 331, BASE_SIGNALS);
    const joined = rendered.rows.join('\n');
    assert.ok(joined.trim().length > 20, `${id} frame should not be blank`);
    assert.equal(frames.has(joined), false, `${id} duplicates another scene frame`);
    frames.set(joined, id);
  }
});

test('ASCII mode emits only printable ASCII density ramp characters', () => {
  const rendered = renderScene('event-horizon', 36, 16, 1.0, 331, {
    ...BASE_SIGNALS,
    glyphMode: 'ascii',
  });
  for (const row of rendered.rows) {
    assert.match(row, /^[ .:\-=+*#%@]+$/);
  }
});

test('verified and failure overlays alter the rendered scene frame', () => {
  const idle = renderScene('event-horizon', 44, 20, 1.0, 331, BASE_SIGNALS).rows.join('');
  const verified = renderScene('event-horizon', 44, 20, 1.0, 331, {
    ...BASE_SIGNALS,
    evidence: 'verified_for_check',
    lastVerdict: 'pass',
  }).rows.join('');
  const failed = renderScene('event-horizon', 44, 20, 1.0, 331, {
    ...BASE_SIGNALS,
    lastVerdict: 'fail',
  }).rows.join('');

  assert.notEqual(idle, verified);
  assert.notEqual(idle, failed);
  assert.notEqual(verified, failed);
});
