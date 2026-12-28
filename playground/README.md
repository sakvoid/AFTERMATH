# AFTERMATH Browser Playground (Simulation Reference)

> **Optional simulation prototype only.** This React + TypeScript web application is NOT the production AFTERMATH product. It is preserved as a reference implementation for the isolation reducer algorithms, fixture scenarios, Braille/ASCII scene mathematics, palette tokens, and unit tests.

The production product is the native Rust binary `aftermath` at the repository root.

## Running reference tests

```sh
# Requires Node.js / npx
npx tsx --test src/engine/policy.test.ts src/engine/reducer.test.ts src/scenes/scenes.test.ts
```

## Optional browser preview

```sh
npm install
npm run dev
```

All container replay actions inside this playground are simulated in memory. Never treat playground output as real container isolation or real filesystem capture.
