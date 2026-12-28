import type { RenderedSceneGrid, SceneSignals, ThemeId } from '../engine/types';
import { DotBuffer, createRng } from './brailleBuffer';
import { getThemeById } from './themes';

const TILT_EH = (-12 * Math.PI) / 180; // -12 degrees per §2
const COS_EH = Math.cos(TILT_EH);
const SIN_EH = Math.sin(TILT_EH);

/** Helper to draw quiet background star field */
function drawStars(
  buf: DotBuffer,
  seed: number,
  clock: number,
  count: number,
  colorDim: string,
  colorBright: string,
  visibility = 1,
  driftFactor = 0.04
): Array<{ x: number; y: number }> {
  const rng = createRng(seed + 17);
  const stars: Array<{ x: number; y: number }> = [];
  for (let i = 0; i < count; i += 1) {
    const baseX = rng() * buf.dotW;
    const baseY = rng() * buf.dotH;
    const bright = 0.25 + rng() * 0.65;
    const twinkle = 0.8 + 0.2 * Math.sin(clock * (0.4 + rng() * 0.7) + i * 2.1);
    const x = (baseX + clock * driftFactor * (i % 3 === 0 ? 1 : -0.4) + buf.dotW * 4) % buf.dotW;
    const y = baseY;
    const threshold = (i % 10) / 10;
    if (visibility < threshold) continue;
    const c = bright > 0.72 ? colorBright : colorDim;
    buf.plot(x, y, bright * twinkle * Math.min(1, visibility * 1.4), c);
    if (i < 16) stars.push({ x, y });
  }
  return stars;
}

/** Draw verified golden ring connecting 4 halo stars OR single muted rose failure ring */
function drawSignalOverlays(
  buf: DotBuffer,
  cx: number,
  cy: number,
  r: number,
  signals: SceneSignals,
  _stars: Array<{ x: number; y: number }>,
  verifiedColor: string,
  failureColor: string
): void {
  if (signals.evidence === 'verified_for_check' || signals.lastVerdict === 'pass') {
    buf.drawArc(cx, cy, r * 2.02, r * 1.94, 0, Math.PI * 2, 0.88, verifiedColor, 140);
    buf.drawArc(cx, cy, r * 2.12, r * 2.04, 0, Math.PI * 2, 0.28, verifiedColor, 90);
    // Connect 4 balanced halo anchor stars around the ring (never slashing across corners)
    const anchors = [-0.55, 0.65, 2.35, 3.65].map((a, idx) => ({
      x: cx + Math.cos(a) * r * (2.32 + (idx % 2) * 0.22),
      y: cy + Math.sin(a) * r * (2.18 + ((idx + 1) % 2) * 0.16),
    }));
    for (let i = 0; i < 4; i += 1) {
      const a = anchors[i];
      const b = anchors[(i + 1) % 4];
      buf.drawLine(a.x, a.y, b.x, b.y, 0.34, verifiedColor, 5);
      buf.plotGlow(a.x, a.y, 0.92, verifiedColor);
    }
  } else if (signals.lastVerdict === 'fail') {
    // One calm, muted rose dashed ring outside the primary inner highlight
    for (let i = 0; i < 16; i += 1) {
      const a0 = (i / 16) * Math.PI * 2;
      const a1 = a0 + (Math.PI * 2) / 26;
      buf.drawArc(cx, cy, r * 1.98, r * 1.9, a0, a1, 0.44, failureColor, 8);
    }
  }
}

/** 1. EVENT HORIZON — exact §2 math: tilted lavender accretion disk, gravitational lens, dark core */
function drawEventHorizon(
  buf: DotBuffer,
  cx: number,
  cy: number,
  R: number,
  clock: number,
  seed: number,
  signals: SceneSignals,
  p: ReturnType<typeof getThemeById>['palette']
): void {
  // Splash choreography (0..1 over 2.4s):
  // 0.0-0.21 (0.5s): stars appear
  // 0.21-0.46 (1.1s): bend inward
  // 0.46-0.67 (1.6s): form disk
  // 0.67-0.83 (2.0s): rewind briefly
  // 0.83-1.00 (2.4s): settle/dock
  let starVis = 1;
  let gather = 1;
  let effClock = clock;
  if (signals.splashProgress !== undefined) {
    const s = signals.splashProgress;
    starVis = Math.min(1, s / 0.21);
    gather = s < 0.21 ? 0.15 : s < 0.46 ? 0.15 + ((s - 0.21) / 0.25) * 0.55 : s < 0.67 ? 0.7 + ((s - 0.46) / 0.21) * 0.3 : 1;
    effClock = s >= 0.67 && s < 0.83 ? clock - (s - 0.67) * 3.2 : clock;
  }

  const stars = drawStars(buf, seed, effClock, 115, p.muted, p.highlight, starVis, 0.06);

  // Sample 4 concentric particle bands from 1.22R to 2.75R
  const rng = createRng(seed + 101);
  const bands = 4;
  const particlesPerBand = 160;
  const speedScale = signals.sessionState === 'RECORDING' ? 1.55 : signals.sessionState === 'REPLAYING' ? 1.35 : 0.85;

  interface DiskPt {
    px: number;
    py: number;
    depth: number;
    b: number;
    color: string;
  }
  const farPts: DiskPt[] = [];
  const nearPts: DiskPt[] = [];

  for (let band = 0; band < bands; band += 1) {
    const bandFrac = band / (bands - 1);
    for (let i = 0; i < particlesPerBand; i += 1) {
      // Soft density peak near inner edge
      const radialJitter = Math.pow(rng(), 1.35);
      const rNorm = 1.22 + (2.75 - 1.22) * (0.68 * bandFrac + 0.32 * radialJitter);
      const r = rNorm * R * (signals.splashProgress !== undefined ? 1.55 - 0.55 * gather : 1);
      const phase = rng() * Math.PI * 2;
      const baseSpeed = (0.38 + rng() * 0.12) * speedScale;

      // Keplerian shear: angle = phase + clock * speed * (R / r)^1.5
      const angle = phase + effClock * baseSpeed * Math.pow(R / Math.max(0.5, r), 1.5) * 2.2;
      const lx = r * Math.cos(angle);
      const ly = 0.28 * r * Math.sin(angle);

      // Rotate by -12 degrees
      const rx = lx * COS_EH - ly * SIN_EH;
      const ry = lx * SIN_EH + ly * COS_EH;

      // Gravitational lensing on the far edge (sin(angle) < 0)
      const isFar = Math.sin(angle) < 0;
      let px = cx + rx;
      let py = cy + ry;
      if (isFar) {
        const horizRatio = Math.abs(lx) / Math.max(1, r);
        const bend = Math.max(0, 1 - horizRatio * 0.92);
        py -= bend * bend * R * 1.15 * gather;
      }

      // Dim discarded candidates subtly during isolation
      const keepMask = signals.discardedRatio > 0 && rng() < signals.discardedRatio * 0.38 ? 0.3 : 1;
      const innerPeak = 1 - Math.min(1, (rNorm - 1.22) / 1.55);
      const b = (0.3 + 0.7 * innerPeak) * keepMask * Math.min(1, starVis * 1.2);
      const color = innerPeak > 0.72 ? p.highlight : innerPeak > 0.35 ? p.primary : p.secondary;

      const pt: DiskPt = { px, py, depth: Math.sin(angle), b, color };
      if (isFar) farPts.push(pt);
      else nearPts.push(pt);
    }
  }

  // Paint order per §2: stars → far disk → dark silhouette → near disk → fine rim
  if (gather > 0.35) {
    // Upper lensed arc & dim mirror arc below
    buf.drawArc(cx, cy, R * 1.26, R * 1.18, Math.PI * 1.08, Math.PI * 1.92, 0.48 * gather, p.primary, 100, TILT_EH * 0.4);
    buf.drawArc(cx, cy, R * 1.18, R * 1.06, Math.PI * 0.14, Math.PI * 0.86, 0.24 * gather, p.secondary, 70, TILT_EH * 0.4);
  }

  for (const pt of farPts) buf.plot(pt.px, pt.py, pt.b * 0.78, pt.color);

  // Opaque central silhouette
  buf.eraseEllipse(cx, cy, R * 0.98, R * 0.94);

  // Near accretion disk crosses cleanly across the dark silhouette
  for (const pt of nearPts) buf.plot(pt.px, pt.py, pt.b, pt.color);

  // Fine inner photon rim
  buf.drawArc(cx, cy, R * 1.03, R * 0.99, 0, Math.PI * 2, 0.88 * gather, p.highlight, 130);

  drawSignalOverlays(buf, cx, cy, R, signals, stars, p.verified, p.failure);
}

/** 2. SUPERNOVA — Rose and amber expanding shockwave shell */
function drawSupernova(
  buf: DotBuffer,
  cx: number,
  cy: number,
  R: number,
  clock: number,
  seed: number,
  signals: SceneSignals,
  p: ReturnType<typeof getThemeById>['palette']
): void {
  const stars = drawStars(buf, seed, clock, 90, p.muted, p.highlight, 1, 0.02);
  const rng = createRng(seed + 202);
  const shellPhase = ((clock * 0.25) % 1 + 1) % 1;
  const radiusScale = signals.splashProgress !== undefined ? 0.2 + signals.splashProgress * 1.5 : 0.95 + shellPhase * 1.5;

  for (let i = 0; i < 480; i += 1) {
    const theta = rng() * Math.PI * 2;
    const band = 0.75 + rng() * 0.45;
    const r = R * radiusScale * band * (0.88 + 0.14 * Math.sin(theta * 5 + clock * 0.6));
    const px = cx + Math.cos(theta) * r;
    const py = cy + Math.sin(theta) * r * 0.88;
    const col = band > 1.02 ? p.primary : band > 0.88 ? p.secondary : p.highlight;
    const b = Math.max(0.18, 0.92 - Math.abs(band - 0.96) * 2.1);
    buf.plot(px, py, b, col);
  }

  // Bright core filament cross
  const coreR = R * (signals.lastVerdict === 'pass' ? 0.42 : 0.34);
  for (let i = 0; i < 120; i += 1) {
    const a = rng() * Math.PI * 2;
    const rr = rng() * coreR;
    buf.plot(cx + Math.cos(a) * rr, cy + Math.sin(a) * rr, 1 - rr / coreR * 0.5, p.highlight);
  }
  buf.drawLine(cx - coreR * 2.2, cy, cx + coreR * 2.2, cy, 0.45, p.highlight, 2);
  buf.drawLine(cx, cy - coreR * 1.9, cx, cy + coreR * 1.9, 0.45, p.highlight, 2);

  drawSignalOverlays(buf, cx, cy, R, signals, stars, p.verified, p.failure);
}

/** 3. ANDROMEDA — Four indigo logarithmic spiral arms */
function drawAndromeda(
  buf: DotBuffer,
  cx: number,
  cy: number,
  R: number,
  clock: number,
  seed: number,
  signals: SceneSignals,
  p: ReturnType<typeof getThemeById>['palette']
): void {
  const stars = drawStars(buf, seed, clock, 100, p.muted, p.highlight, 1, 0.02);
  const rng = createRng(seed + 303);
  const twist = clock * 0.35;
  const open = signals.splashProgress !== undefined ? 0.15 + signals.splashProgress * 0.85 : 1;

  for (let arm = 0; arm < 4; arm += 1) {
    const baseAngle = (arm * Math.PI) / 2;
    for (let i = 0; i < 170; i += 1) {
      const t = (i / 170) * open;
      const spread = (rng() - 0.5) * 0.35 * (0.3 + t);
      const theta = baseAngle + twist + t * 3.8 + spread;
      const r = R * (0.25 + t * 2.55);
      const lx = Math.cos(theta) * r;
      const ly = Math.sin(theta) * r * 0.52;
      const px = cx + lx * COS_EH - ly * SIN_EH;
      const py = cy + lx * SIN_EH + ly * COS_EH;
      const col = t < 0.25 ? p.highlight : t < 0.65 ? p.primary : p.secondary;
      buf.plot(px, py, (1 - t * 0.65) * (0.55 + rng() * 0.45), col);
    }
  }

  buf.drawArc(cx, cy, R * 0.35, R * 0.25, 0, Math.PI * 2, 0.9, p.highlight, 48);
  drawSignalOverlays(buf, cx, cy, R, signals, stars, p.verified, p.failure);
}

/** 4. ECLIPSE — Dark disc crossing a pearl sun with radiant corona */
function drawEclipse(
  buf: DotBuffer,
  cx: number,
  cy: number,
  R: number,
  clock: number,
  seed: number,
  signals: SceneSignals,
  p: ReturnType<typeof getThemeById>['palette']
): void {
  const stars = drawStars(buf, seed, clock, 75, p.muted, p.highlight, 1, 0.01);
  const sunR = R * 1.18;

  // Corona rays radiating outward
  for (let i = 0; i < 64; i += 1) {
    const a = (i / 64) * Math.PI * 2 + clock * 0.06;
    const len = sunR * (1.15 + 0.55 * (0.5 + 0.5 * Math.sin(i * 3.7 + clock * 0.4)));
    buf.drawLine(
      cx + Math.cos(a) * sunR * 0.95,
      cy + Math.sin(a) * sunR * 0.95,
      cx + Math.cos(a) * len,
      cy + Math.sin(a) * len,
      0.32 + 0.25 * ((i % 3) === 0 ? 1 : 0.4),
      i % 2 === 0 ? p.primary : p.secondary,
      i % 4 === 0 ? 0 : 3
    );
  }

  // Pearl solar limb
  buf.drawArc(cx, cy, sunR, sunR, 0, Math.PI * 2, 0.95, p.highlight, 160);
  buf.drawArc(cx, cy, sunR * 1.07, sunR * 1.07, 0, Math.PI * 2, 0.55, p.primary, 140);

  // Dark eclipsing moon offset by scrub / clock
  const eclipseOffset =
    signals.splashProgress !== undefined
      ? (1 - signals.splashProgress) * sunR * 1.6
      : (signals.scrubProgress - 0.5) * sunR * 0.65;
  buf.eraseEllipse(cx + eclipseOffset, cy, sunR * 0.94, sunR * 0.94);
  buf.drawArc(cx + eclipseOffset, cy, sunR * 0.95, sunR * 0.95, 0, Math.PI * 2, 0.35, p.secondary, 120);

  // Diamond ring flare at totality edge
  const flareAngle = -Math.PI * 0.25 + clock * 0.1;
  buf.plotGlow(cx + Math.cos(flareAngle) * sunR, cy + Math.sin(flareAngle) * sunR, 1, p.highlight);

  drawSignalOverlays(buf, cx, cy, R, signals, stars, p.verified, p.failure);
}

/** 5. SINGULARITY — Silver orbital geometry and inscribed rotating polyhedral lines */
function drawSingularity(
  buf: DotBuffer,
  cx: number,
  cy: number,
  R: number,
  clock: number,
  seed: number,
  signals: SceneSignals,
  p: ReturnType<typeof getThemeById>['palette']
): void {
  const stars = drawStars(buf, seed, clock, 60, p.muted, p.highlight, 0.85, 0.01);
  const progress = signals.splashProgress !== undefined ? signals.splashProgress : 1;

  for (let i = 0; i < 4; i += 1) {
    const tilt = clock * (0.14 + i * 0.05) + (i * Math.PI) / 4;
    const rx = R * (1.1 + i * 0.42);
    const ry = R * (0.45 + i * 0.28);
    buf.drawArc(cx, cy, rx, ry, 0, Math.PI * 2 * progress, i === 0 ? 0.9 : 0.55, i % 2 === 0 ? p.highlight : p.primary, 120, tilt);
  }

  // Inscribed rotating hexagon
  const sides = 6;
  const polyR = R * 1.45 * progress;
  for (let i = 0; i < sides; i += 1) {
    const a1 = (i / sides) * Math.PI * 2 + clock * 0.2;
    const a2 = ((i + 2) / sides) * Math.PI * 2 + clock * 0.2;
    buf.drawLine(
      cx + Math.cos(a1) * polyR,
      cy + Math.sin(a1) * polyR,
      cx + Math.cos(a2) * polyR,
      cy + Math.sin(a2) * polyR,
      0.52,
      p.secondary,
      2
    );
  }

  buf.plotGlow(cx, cy, 1, p.highlight);
  drawSignalOverlays(buf, cx, cy, R, signals, stars, p.verified, p.failure);
}

/** 6. HOURGLASS — Honey-coloured sand falling between curved glass bulbs */
function drawHourglass(
  buf: DotBuffer,
  cx: number,
  cy: number,
  R: number,
  clock: number,
  seed: number,
  signals: SceneSignals,
  p: ReturnType<typeof getThemeById>['palette']
): void {
  const stars = drawStars(buf, seed, clock, 45, p.muted, p.highlight, 0.7, 0.0);
  const h = R * 2.15;
  const w = R * 1.42;

  // Top and bottom brass caps
  buf.drawLine(cx - w * 1.1, cy - h, cx + w * 1.1, cy - h, 0.95, p.highlight);
  buf.drawLine(cx - w * 1.1, cy + h, cx + w * 1.1, cy + h, 0.95, p.highlight);
  buf.drawLine(cx - w * 1.1, cy - h + 3, cx + w * 1.1, cy - h + 3, 0.55, p.secondary);
  buf.drawLine(cx - w * 1.1, cy + h - 3, cx + w * 1.1, cy + h - 3, 0.55, p.secondary);

  // Curved glass silhouette
  for (let i = 0; i <= 80; i += 1) {
    const t = i / 80; // 0 = top, 1 = bottom
    const y = cy - h + t * 2 * h;
    const norm = Math.abs(t - 0.5) * 2; // 1 at caps, 0 at waist
    const halfW = R * 0.14 + (w - R * 0.14) * Math.pow(norm, 0.68);
    buf.plot(cx - halfW, y, 0.85, p.primary);
    buf.plot(cx + halfW, y, 0.85, p.primary);
    // Subtle inner glass specular highlight
    if (norm > 0.35 && i % 3 === 0) {
      buf.plot(cx - halfW + 4, y, 0.35, p.highlight);
    }
  }

  // Sand level responds to scrubProgress / clock (reversing scrub climbs sand!)
  const flow = signals.scrubProgress * 0.75 + (((clock * 0.06) % 0.25) + 0.25) % 0.25;
  const clampedFlow = Math.min(0.92, Math.max(0.12, flow));
  const rng = createRng(seed + 606);

  // Upper bulb sand
  const upperTop = cy - h + h * clampedFlow * 0.75;
  for (let i = 0; i < 240; i += 1) {
    const y = upperTop + rng() * (cy - R * 0.12 - upperTop);
    const t = (y - (cy - h)) / (2 * h);
    const norm = Math.abs(t - 0.5) * 2;
    const maxW = (R * 0.08 + (w - R * 0.18) * Math.pow(norm, 0.68)) * 0.86;
    const x = cx + (rng() * 2 - 1) * maxW;
    buf.plot(x, y, 0.6 + rng() * 0.35, rng() > 0.3 ? p.primary : p.highlight);
  }

  // Falling grain stream through neck
  const streamCount = 26;
  for (let i = 0; i < streamCount; i += 1) {
    const g = ((i / streamCount) + clock * 0.85) % 1;
    const gy = cy - R * 0.1 + g * (h - R * 0.12);
    const wobble = Math.sin(g * 12 + i) * 1.2;
    buf.plot(cx + wobble, gy, 0.95, p.highlight);
  }

  // Lower accumulating cone
  const pileH = h * (0.28 + clampedFlow * 0.62);
  for (let i = 0; i < 260; i += 1) {
    const fy = rng(); // 0 = base, 1 = apex
    const y = cy + h - 4 - fy * pileH;
    const coneW = w * 0.82 * (1 - fy * 0.88);
    const x = cx + (rng() * 2 - 1) * coneW;
    buf.plot(x, y, 0.6 + rng() * 0.38, fy > 0.75 ? p.highlight : p.primary);
  }

  drawSignalOverlays(buf, cx, cy, R * 1.25, signals, stars, p.verified, p.failure);
}

/** 7. SATURN — Bronze banded globe behind icy tilted rings with Cassini division */
function drawSaturn(
  buf: DotBuffer,
  cx: number,
  cy: number,
  R: number,
  clock: number,
  seed: number,
  signals: SceneSignals,
  p: ReturnType<typeof getThemeById>['palette']
): void {
  const stars = drawStars(buf, seed, clock, 95, p.muted, p.highlight, 1, 0.02);
  const planetR = R * 0.92;
  const rng = createRng(seed + 707);

  // Far ring particles
  const ringPts: Array<{ x: number; y: number; far: boolean; b: number; col: string }> = [];
  for (let i = 0; i < 520; i += 1) {
    const rNorm = 1.38 + rng() * 1.28;
    // Cassini division gap
    if (rNorm > 2.02 && rNorm < 2.16) continue;
    const a = rng() * Math.PI * 2 + clock * 0.25;
    const lx = Math.cos(a) * R * rNorm;
    const ly = Math.sin(a) * R * rNorm * 0.29;
    const px = cx + lx * COS_EH - ly * SIN_EH;
    const py = cy + lx * SIN_EH + ly * COS_EH;
    ringPts.push({
      x: px,
      y: py,
      far: Math.sin(a) < 0,
      b: rNorm < 2.02 ? 0.78 : 0.56,
      col: rNorm < 1.8 ? p.highlight : p.secondary,
    });
  }

  for (const pt of ringPts) if (pt.far) buf.plot(pt.x, pt.y, pt.b * 0.7, pt.col);

  // Bronze banded planet globe
  buf.eraseEllipse(cx, cy, planetR, planetR * 0.92);
  for (let dy = -planetR; dy <= planetR; dy += 2) {
    const yNorm = dy / planetR;
    if (Math.abs(yNorm) > 0.92) continue;
    const halfX = Math.sqrt(Math.max(0, 1 - (yNorm / 0.92) ** 2)) * planetR;
    const band = Math.sin(yNorm * 11) > 0 ? p.primary : p.secondary;
    for (let dx = -halfX; dx <= halfX; dx += 2) {
      const shade = 0.35 + 0.65 * Math.max(0, 0.7 + (dx / planetR) * 0.45);
      buf.plot(cx + dx, cy + dy, shade, dx > halfX * 0.35 ? p.highlight : band);
    }
  }

  for (const pt of ringPts) if (!pt.far) buf.plot(pt.x, pt.y, pt.b, pt.col);
  drawSignalOverlays(buf, cx, cy, R, signals, stars, p.verified, p.failure);
}

/** 8. CLOCKWORK — Brass escapement and two meshing toothed gears */
function drawClockwork(
  buf: DotBuffer,
  cx: number,
  cy: number,
  R: number,
  clock: number,
  seed: number,
  signals: SceneSignals,
  p: ReturnType<typeof getThemeById>['palette']
): void {
  const stars = drawStars(buf, seed, clock, 35, p.muted, p.highlight, 0.55, 0);

  const drawGear = (gx: number, gy: number, gr: number, teeth: number, angle: number, col: string) => {
    for (let i = 0; i < teeth; i += 1) {
      const a0 = angle + (i / teeth) * Math.PI * 2;
      const a1 = angle + ((i + 0.45) / teeth) * Math.PI * 2;
      const outer = gr * 1.18;
      buf.drawLine(gx + Math.cos(a0) * gr, gy + Math.sin(a0) * gr, gx + Math.cos(a0) * outer, gy + Math.sin(a0) * outer, 0.85, col);
      buf.drawLine(gx + Math.cos(a0) * outer, gy + Math.sin(a0) * outer, gx + Math.cos(a1) * outer, gy + Math.sin(a1) * outer, 0.9, p.highlight);
      buf.drawLine(gx + Math.cos(a1) * outer, gy + Math.sin(a1) * outer, gx + Math.cos(a1) * gr, gy + Math.sin(a1) * gr, 0.85, col);
    }
    buf.drawArc(gx, gy, gr, gr, 0, Math.PI * 2, 0.82, col, 90);
    buf.drawArc(gx, gy, gr * 0.45, gr * 0.45, 0, Math.PI * 2, 0.6, p.secondary, 50);
    // Spokes
    for (let s = 0; s < 4; s += 1) {
      const sa = angle + (s * Math.PI) / 2;
      buf.drawLine(gx + Math.cos(sa) * gr * 0.45, gy + Math.sin(sa) * gr * 0.45, gx + Math.cos(sa) * gr * 0.95, gy + Math.sin(sa) * gr * 0.95, 0.7, col);
    }
  };

  // Discrete escapement tick feel
  const tick = Math.floor(clock * 2) * 0.22 + (clock * 2 - Math.floor(clock * 2)) * 0.04;
  drawGear(cx - R * 0.58, cy + R * 0.15, R * 1.05, 12, tick, p.primary);
  drawGear(cx + R * 0.92, cy - R * 0.42, R * 0.65, 8, -tick * 1.5 + 0.35, p.secondary);

  // Aligning pointer hand
  const pointerA = -Math.PI / 2 + clock * 0.25;
  buf.drawLine(cx - R * 0.58, cy + R * 0.15, cx - R * 0.58 + Math.cos(pointerA) * R * 1.4, cy + R * 0.15 + Math.sin(pointerA) * R * 1.4, 0.95, p.highlight);

  drawSignalOverlays(buf, cx, cy, R, signals, stars, p.verified, p.failure);
}

/** 9. BUTTERFLY — Blue crystalline fragments assembling into twin wings */
function drawButterfly(
  buf: DotBuffer,
  cx: number,
  cy: number,
  R: number,
  clock: number,
  seed: number,
  signals: SceneSignals,
  p: ReturnType<typeof getThemeById>['palette']
): void {
  const stars = drawStars(buf, seed, clock, 65, p.muted, p.highlight, 0.85, 0.02);
  const assemble = signals.splashProgress !== undefined ? signals.splashProgress : 1;
  const rng = createRng(seed + 909);
  const flap = 0.82 + 0.18 * Math.cos(clock * 1.4);

  for (let i = 0; i < 420; i += 1) {
    const t = rng() * Math.PI * 2;
    // Parametric butterfly curve
    const rad =
      Math.exp(Math.cos(t)) - 2 * Math.cos(4 * t) + Math.pow(Math.sin(t / 12), 5);
    const scale = R * 0.72 * (0.4 + 0.6 * rng());
    const tx = Math.sin(t) * rad * scale * flap;
    const ty = -Math.cos(t) * rad * scale;

    const scatterX = (rng() - 0.5) * buf.dotW * 0.9;
    const scatterY = (rng() - 0.5) * buf.dotH * 0.9;

    const px = cx + tx * assemble + scatterX * (1 - assemble);
    const py = cy + ty * assemble + scatterY * (1 - assemble);
    const col = Math.abs(rad) > 1.8 ? p.highlight : Math.abs(rad) > 1.0 ? p.primary : p.secondary;
    buf.plot(px, py, 0.55 + rng() * 0.45, col);
  }

  // Spine
  buf.drawLine(cx, cy - R * 0.8, cx, cy + R * 0.9, 0.9, p.highlight);
  drawSignalOverlays(buf, cx, cy, R, signals, stars, p.verified, p.failure);
}

/** 10. NEBULA — Teal and violet gas clouds blooming around constellation stars */
function drawNebula(
  buf: DotBuffer,
  cx: number,
  cy: number,
  R: number,
  clock: number,
  seed: number,
  signals: SceneSignals,
  p: ReturnType<typeof getThemeById>['palette']
): void {
  const stars = drawStars(buf, seed, clock, 120, p.muted, p.highlight, 1, 0.03);
  const rng = createRng(seed + 1010);
  const bloom = signals.splashProgress !== undefined ? 0.25 + signals.splashProgress * 0.75 : 1;

  for (let i = 0; i < 650; i += 1) {
    const lobe = i % 3;
    const ox = lobe === 0 ? -R * 0.75 : lobe === 1 ? R * 0.7 : 0;
    const oy = lobe === 0 ? -R * 0.25 : lobe === 1 ? R * 0.35 : -R * 0.55;
    const a = rng() * Math.PI * 2 + clock * 0.08 * (lobe % 2 === 0 ? 1 : -1);
    const dist = Math.pow(rng(), 0.7) * R * 1.55 * bloom;
    const px = cx + ox + Math.cos(a) * dist * 1.15;
    const py = cy + oy + Math.sin(a) * dist * 0.78;
    const col = lobe === 0 ? p.primary : lobe === 1 ? p.secondary : p.highlight;
    buf.plot(px, py, (1 - dist / (R * 1.8)) * (0.45 + rng() * 0.45), col);
  }

  // Constellation overlay
  const nodes = [
    { x: cx - R * 0.85, y: cy - R * 0.3 },
    { x: cx - R * 0.2, y: cy - R * 0.75 },
    { x: cx + R * 0.55, y: cy - R * 0.15 },
    { x: cx + R * 0.9, y: cy + R * 0.55 },
  ];
  for (let i = 0; i < nodes.length - 1; i += 1) {
    buf.drawLine(nodes[i].x, nodes[i].y, nodes[i + 1].x, nodes[i + 1].y, 0.55, p.highlight, 3);
  }
  for (const n of nodes) buf.plotGlow(n.x, n.y, 1, p.highlight);

  drawSignalOverlays(buf, cx, cy, R, signals, stars, p.verified, p.failure);
}

/**
 * Pure deterministic scene entry point matching §6 Rendering Contract:
 * Scene::draw(area, time, seed, signals, buffer)
 */
export function renderScene(
  themeId: ThemeId,
  cols: number,
  rows: number,
  timeSec: number,
  seed: number,
  signals: SceneSignals
): RenderedSceneGrid {
  const theme = getThemeById(themeId);
  const p = signals.highContrast
    ? {
        ...theme.palette,
        bg: '#000000',
        primary: '#FFFFFF',
        secondary: '#C8CEE8',
        highlight: '#FFFFFF',
        text: '#FFFFFF',
      }
    : theme.palette;

  const buf = new DotBuffer(cols, rows);
  const cx = buf.dotW * 0.48;
  const cy = buf.dotH * 0.48;
  const minDim = Math.min(buf.dotW, buf.dotH);
  const R = minDim * 0.16;

  // Combine monotonic animation clock with read-only timeline scrub offset
  const clock = timeSec + (signals.scrubProgress - 0.5) * 8.0;

  switch (themeId) {
    case 'event-horizon':
      drawEventHorizon(buf, cx, cy, R, clock, seed, signals, p);
      break;
    case 'supernova':
      drawSupernova(buf, cx, cy, R, clock, seed, signals, p);
      break;
    case 'andromeda':
      drawAndromeda(buf, cx, cy, R, clock, seed, signals, p);
      break;
    case 'eclipse':
      drawEclipse(buf, cx, cy, R, clock, seed, signals, p);
      break;
    case 'singularity':
      drawSingularity(buf, cx, cy, R, clock, seed, signals, p);
      break;
    case 'hourglass':
      drawHourglass(buf, cx, cy, R, clock, seed, signals, p);
      break;
    case 'saturn':
      drawSaturn(buf, cx, cy, R, clock, seed, signals, p);
      break;
    case 'clockwork':
      drawClockwork(buf, cx, cy, R, clock, seed, signals, p);
      break;
    case 'butterfly':
      drawButterfly(buf, cx, cy, R, clock, seed, signals, p);
      break;
    case 'nebula':
      drawNebula(buf, cx, cy, R, clock, seed, signals, p);
      break;
  }

  return buf.flush(signals.glyphMode, p.primary);
}
