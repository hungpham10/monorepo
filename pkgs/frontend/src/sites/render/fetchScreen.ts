//! Server-side screen fetch (docs/10 §8 fallback chain, §13 bundle-only).
//! Mock mode resolves from the bundle + demo snapshot (no backend); live
//! mode calls GraphQL with a 1.5 s timeout, then falls back to the bundle,
//! then `null` (page renders its static markup).

import { getBundle } from '../registry';
import { graphqlUrl } from '../../lib/api';
import { screenFromBundleStored } from './mergeProps';
import type { ResolvedScreen, ScreenParams } from './types';

const runtimeEnv = (
  globalThis as { process?: { env?: Record<string, string | undefined> } }
).process?.env;
export const GRAPHQL_BASE =
  runtimeEnv?.INTERNAL_GRAPHQL_URL ?? 'http://127.0.0.1:80';

const USE_MOCK = import.meta.env.PUBLIC_USE_MOCK !== 'false';

export interface FetchScreenCtx {
  slug: string;
}

const SCREEN_QUERY = `
  query Screen($id: ID!, $params: ScreenParams) {
    screen(id: $id, params: $params) {
      id route title version tokens
      sections {
        id screenId component hydration props
        slots {
          name
          sections {
            id screenId component hydration props
            slots {
              name
              sections { id screenId component hydration props slots { name sections { id } } }
            }
          }
        }
      }
    }
  }
`;

/**
 * Fetch a resolved screen. `params` comes from the page (`Astro.url`).
 * Never throws for composition failures — returns `null` so the page can
 * render its static fallback.
 */
export async function fetchScreen(
  ctx: FetchScreenCtx,
  screenId: string,
  params: ScreenParams = {},
): Promise<ResolvedScreen | null> {
  const { slug } = ctx;

  if (USE_MOCK) {
    const { resolveScreenFromBundle } = await import('./resolveBundle');
    return resolveScreenFromBundle(slug, screenId, params);
  }

  try {
    const timeout =
      typeof AbortSignal !== 'undefined' && 'timeout' in AbortSignal
        ? (AbortSignal as { timeout: (ms: number) => AbortSignal }).timeout(1500)
        : undefined;
    const res = await fetch(`${GRAPHQL_BASE}${graphqlUrl(slug)}`, {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({
        query: SCREEN_QUERY,
        // async-graphql camelCases ScreenParams fields (healthNeed, priceMin…).
        variables: {
          id: screenId,
          params: {
            q: params.q,
            type: params.type,
            lifeStage: params.life_stage,
            healthNeed: params.health_need,
            species: params.species,
            brand: params.brand,
            priceMin: params.price_min,
            priceMax: params.price_max,
            limit: params.limit,
            offset: params.offset,
          },
        },
      }),
      signal: timeout,
    });
    if (!res.ok) throw new Error(`graphql ${res.status}`);
    const json = (await res.json()) as { data?: { screen?: ResolvedScreen | null } };
    const screen = json?.data?.screen ?? null;
    if (screen) return screen;
  } catch (e) {
    console.warn(
      `[render] screen "${screenId}" slug=${slug} graphql failed (${(e as Error).message}); bundle fallback`,
    );
  }
  return screenFromBundleStored(getBundle(), slug, screenId);
}
