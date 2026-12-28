import assert from 'node:assert/strict';
import test from 'node:test';
import { getFixtureById } from './fixtures';
import { buildExportMarkdown, buildIncidentReportJson, rankCandidates, runIsolation } from './reducer';

test('itinerary-simple isolates src/cache.rs as verified_for_check with 2/2 controls', () => {
  const scenario = getFixtureById('itinerary-simple');
  const result = runIsolation(scenario);

  assert.equal(result.evidence, 'verified_for_check');
  assert.deepEqual(result.candidateFiles, ['src/cache.rs']);
  assert.deepEqual(result.discardedFiles, ['src/routes.rs']);
  assert.equal(result.oneChangeMinimal, true);
  assert.equal(result.controls.failing, '2/2 matched');
  assert.equal(result.controls.passing, '2/2 passed');
  assert.equal(result.controls.subset, '2/2 passed');
  assert.equal(result.controls.empty, '2/2 matched');
  assert.ok(result.trialsUsed <= result.trialsLimit);

  // Required repeat controls bypass cache
  const controlTrials = result.trials.filter((t) => t.phase.startsWith('control_') || t.phase.startsWith('verify_'));
  assert.ok(controlTrials.every((t) => !t.cached));
});

test('coupled-pair keeps both src/token.rs and src/validator.rs as a minimal pair', () => {
  const scenario = getFixtureById('coupled-pair');
  const result = runIsolation(scenario);

  assert.equal(result.evidence, 'verified_for_check');
  assert.deepEqual(result.candidateFiles, ['src/token.rs', 'src/validator.rs']);
  assert.deepEqual(result.discardedFiles, ['src/metrics.rs']);
  assert.equal(result.oneChangeMinimal, true);
});

test('flaky-probe never returns verified_for_check', () => {
  const scenario = getFixtureById('flaky-probe');
  const result = runIsolation(scenario);

  assert.equal(result.evidence, 'inconclusive');
  assert.equal(result.oneChangeMinimal, false);
  assert.match(result.reason.toLowerCase(), /flaky|reproduce|consistent/);
});

test('timeout-probe never returns verified_for_check', () => {
  const scenario = getFixtureById('timeout-probe');
  const result = runIsolation(scenario);

  assert.equal(result.evidence, 'inconclusive');
  assert.match(result.reason.toLowerCase(), /timed out|timeout/);
});

test('budget-3 exhausts budget and returns inconclusive', () => {
  const scenario = getFixtureById('budget-3');
  const result = runIsolation(scenario);

  assert.equal(result.evidence, 'inconclusive');
  assert.equal(result.trialsUsed, 3);
  assert.equal(result.trialsLimit, 3);
  assert.ok(result.bestTestedSet.length > 0);
});

test('unrelated-error does not claim verified when intermediate subset changes signature', () => {
  const scenario = getFixtureById('unrelated-error');
  const result = runIsolation(scenario);

  assert.equal(result.evidence, 'inconclusive');
  assert.ok(result.trials.some((t) => t.outcome === 'different_failure'));
});

test('cancellation halts safely and marks inconclusive', () => {
  const scenario = getFixtureById('itinerary-simple');
  const result = runIsolation(scenario, { cancelAfterTrials: 2 });

  assert.equal(result.evidence, 'inconclusive');
  assert.equal(result.cancelled, true);
  assert.equal(result.trialsUsed, 2);
});

test('secret-sentinel never leaks into JSON or Markdown exports', () => {
  const scenario = getFixtureById('secret-sentinel');
  const sentinel = scenario.secretSentinels![0];
  const result = runIsolation(scenario);
  const jsonStr = JSON.stringify(buildIncidentReportJson(scenario, result));
  const mdStr = buildExportMarkdown(scenario, result);

  assert.equal(jsonStr.includes(sentinel), false);
  assert.equal(mdStr.includes(sentinel), false);
  assert.match(mdStr, /incomplete/i);
});

test('candidate ranking explains error-path ahead of route comment delta', () => {
  const scenario = getFixtureById('itinerary-simple');
  const ranked = rankCandidates(scenario);
  assert.equal(ranked[0].path, 'src/cache.rs');
  assert.equal(ranked[0].basis, 'error-path');
  assert.equal(ranked[1].path, 'src/routes.rs');
  assert.equal(ranked[1].basis, 'tested-route');
});
