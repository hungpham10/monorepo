//! Server-side screen fetch (docs/10 §8 fallback chain, §13 bundle-only).
//! Mock/offline tường minh (`PUBLIC_USE_MOCK='true'`) resolve từ bundle +
//! demo snapshot (no backend); mặc định live gọi GraphQL, fallback bundle,
//! rồi `null` (page render static fallback).

import { getBundle } from '../registry';
import { isDemoMode } from '../../lib/demoSnapshot';
import { graphqlUrl } from '../../lib/api';
import { screenFromBundleStored } from './mergeProps';
import type { ResolvedScreen, ScreenParams } from './types';

const runtimeEnv = (
  globalThis as { process?: { env?: Record<string, string | undefined> } }
).process?.env;
export const GRAPHQL_BASE =
  runtimeEnv?.INTERNAL_GRAPHQL_URL ?? 'http://127.0.0.1:80';

const USE_MOCK = isDemoMode();

export interface FetchScreenCtx {
  slug: string;
  /**
   * Public host của request (vd `localhost`, `petverse.vn`). SSR gọi API
   * nội bộ qua `127.0.0.1:80`; nginx resolve tenant từ header `Host`, nên
   * phải gửi host công khai — nếu không nginx trả "Tenant resolution failed"
   * và SSR rơi về bundle rỗng (grid trống).
   */
  host?: string;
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
    // SSR gọi API qua base nội bộ. Nếu có host công khai, dùng nó làm host
    // URL (không override header `Host` — undici coi đây là header cấm và
    // bỏ qua). nginx resolve tenant từ Host, nên phải trỏ đúng host tenant.
    const base = ctx.host
      ? GRAPHQL_BASE.replace(/^https?:\/\/[^/]+/, `http://${ctx.host}`)
      : GRAPHQL_BASE;
    const res = await fetch(`${base}${graphqlUrl(slug)}`, {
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
