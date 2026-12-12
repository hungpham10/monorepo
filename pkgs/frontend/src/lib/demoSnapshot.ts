//! Demo snapshot loader (client-safe): shape = backend `snapshot.json`
//! (`docs/08 §4.4`). The demo file is `demo/snapshot.json` — SSR pages read
//! it with `demoSnapshot.server.ts` and embed it as
//! `<script id="demo-snapshot">`; islands read it from the DOM here.
//! When Dot-3 backend lands, point `DEMO_SNAPSHOT` at the real snapshot
//! and flip `PUBLIC_USE_MOCK=false` — UI code does not change.
//!
//! Mock mode comes from `PUBLIC_USE_MOCK`: anything but `'false'` means
//! mock (the production image build sets it to `'false'`, see Earthfile).

import type { Product, NutritionProfile } from './mocks/products';
import type { FilterCategory } from './mocks/filters';

export interface DemoNavigationItem {
  label: string;
  url: string;
}

export interface DemoSiteInfo {
  copyright: string;
  announcement: string;
}

export interface DemoSnapshot {
  format: number;
  data_version: string;
  generated_at: string;
  products: Product[];
  filters: FilterCategory[];
  navigation: DemoNavigationItem[];
  site_info: DemoSiteInfo;
}

/** Demo mode on unless the build opted into the live API. */
export function isDemoMode(): boolean {
  return import.meta.env.PUBLIC_USE_MOCK !== 'false';
}

/** Dry-matter basis: `x / (100 - moisture) * 100` (`docs/08 §3.6`). */
export function dmb(value: number, moisture: number): number | undefined {
  if (!Number.isFinite(value) || moisture >= 100) return undefined;
  return Math.round((value / (100 - moisture)) * 1000) / 10;
}

/** Fill presentation fields (`protein_pct`, `carb_pct`) from nutrition (DMB). */
export function enrichProduct(p: Product): Product {
  const n = p.nutrition;
  if (!n) return p;
  const carb = (n as NutritionProfile & { carb?: number }).carb;
  return {
    ...p,
    protein_pct: p.protein_pct ?? dmb(n.protein, n.moisture),
    carb_pct: p.carb_pct ?? (carb != null ? dmb(carb, n.moisture) : undefined),
  };
}

export function enrichSnapshot(snap: DemoSnapshot): DemoSnapshot {
  return { ...snap, products: (snap.products ?? []).map(enrichProduct) };
}

let cached: DemoSnapshot | null = null;

/** Browser: parse the JSON embedded by `<DemoData>` (SSR). Null off-browser. */
export function clientSnapshot(): DemoSnapshot | null {
  if (cached) return cached;
  if (typeof document === 'undefined') return null;
  const el = document.getElementById('demo-snapshot');
  if (!el?.textContent) return null;
  try {
    cached = enrichSnapshot(JSON.parse(el.textContent) as DemoSnapshot);
  } catch {
    return null;
  }
  return cached;
}

/** Test helper: drop the cached snapshot. */
export function resetClientSnapshot() {
  cached = null;
}
