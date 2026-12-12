//! Server-side demo snapshot loader: reads `demo/snapshot.json` with `fs`
//! at runtime (never imported at build time — same rule as `BUNDLE_FILE`
//! in `sites/registry.ts`). Cached by mtime; a read error returns `null`
//! and callers fall back to the TS mocks in `lib/mocks/`.

import fs from 'node:fs';
import path from 'node:path';
import { enrichSnapshot, type DemoSnapshot } from './demoSnapshot';

const runtimeEnv = (
  globalThis as { process?: { env?: Record<string, string | undefined> } }
).process?.env;

let cached: { mtimeMs: number; snap: DemoSnapshot } | null = null;

export function serverSnapshot(): DemoSnapshot | null {
  const file =
    runtimeEnv?.DEMO_SNAPSHOT ?? path.join(process.cwd(), 'demo', 'snapshot.json');
  try {
    const { mtimeMs } = fs.statSync(file);
    if (cached && cached.mtimeMs === mtimeMs) return cached.snap;
    const snap = enrichSnapshot(
      JSON.parse(fs.readFileSync(file, 'utf8')) as DemoSnapshot,
    );
    cached = { mtimeMs, snap };
    return snap;
  } catch {
    return null;
  }
}
