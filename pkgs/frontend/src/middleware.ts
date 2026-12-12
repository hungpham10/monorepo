//! Multi-site theo Host: resolve hostname → site, gắn `Astro.locals.site`.
//! Mức 1 (cùng pages, khác theme/data): KHÔNG rewrite — chỉ cần `next()`.
//! Rewrite `next(path)` chỉ dành cho mức 2 (site có route riêng).

import { defineMiddleware } from 'astro:middleware';
import { siteByHost } from './sites/registry';
import type { SiteConfig } from './env.d.ts';

export const onRequest = defineMiddleware(async (ctx, next) => {
  const site = siteByHost(ctx.url.hostname);
  if (!site) return new Response('Not found', { status: 404 });

  ctx.locals.site = site as SiteConfig;
  const res = await next(); // KHÔNG rewrite ở mức 1

  // M2.1 cache policy (HTML): public pages cache 60 s + SWR (nginx WEBSITE
  // cache honors X-Accel-Expires); /search bypasses (high cardinality).
  // Assets (_astro) keep Astro's own immutable headers.
  const path = ctx.url.pathname;
  const isAsset = path.startsWith('/_astro/');
  const isHtml = (res.headers.get('content-type') ?? '').includes('text/html');
  if (!isAsset && isHtml && ctx.request.method === 'GET') {
    if (path === '/search' || path.startsWith('/search/')) {
      res.headers.set('Cache-Control', 'no-store');
    } else {
      res.headers.set(
        'Cache-Control',
        'public, max-age=60, stale-while-revalidate=300',
      );
      res.headers.set('X-Accel-Expires', '60');
    }
  }
  return res;
});
