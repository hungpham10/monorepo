//! Bundle-only dev resolver (docs/10 §13): resolve a screen from
//! `bundle.json` (`ui`) + `demo/snapshot.json`, **without a backend**.
//! Dev-only — production builds (`PUBLIC_USE_MOCK=false`) dead-code-eliminate
//! this module (it is only reached via the dynamic import in `fetchScreen`).

import { getBundle } from '../registry';
import { serverSnapshot } from '../../lib/demoSnapshot.server';
import { filterDemoProducts } from '../../lib/api';
import { resolveScreenWithSources, type SourceValues } from './mergeProps';
import type { DemoSnapshot } from '../../lib/demoSnapshot';
import type { ResolvedScreen, ScreenParams } from './types';

/** Build named sources from the demo snapshot, applying `params` to `products`. */
export function sourcesFromSnapshot(
  snap: DemoSnapshot,
  params: ScreenParams,
  tokens: string[] = [],
): SourceValues {
  const products = filterDemoProducts(
    snap.products,
    {
      type: params.type,
      life_stage: params.life_stage,
      health_need: params.health_need,
      species: params.species,
      brand: params.brand,
      price_min: params.price_min,
      price_max: params.price_max,
    },
    tokens,
  );
  const limited =
    params.limit != null || params.offset != null
      ? products.slice(params.offset ?? 0, (params.offset ?? 0) + (params.limit ?? products.length))
      : products;
  return {
    products: limited,
    filters: snap.filters,
    navigation: snap.navigation,
    siteInfo: snap.site_info,
  };
}

/**
 * Resolve `screenId` for `slug` from bundle + demo snapshot.
 * Returns the same shape as GraphQL `screen(...)` (§4) or `null`.
 */
export function resolveScreenFromBundle(
  slug: string,
  screenId: string,
  params: ScreenParams = {},
  snap: DemoSnapshot | null = serverSnapshot(),
): ResolvedScreen | null {
  const bundle = getBundle();
  if (!bundle || !snap) return null;
  const tokens = (params.q ?? '').toLowerCase().split(/\s+/).filter(Boolean);
  const sources = sourcesFromSnapshot(snap, params, tokens);
  return resolveScreenWithSources(bundle, slug, screenId, sources);
}
