//! Multi-site theo Host: resolve hostname → site, gắn `Astro.locals.site`.
//!
//! Page của tenant nằm trong `src/pages/<slug>/`; URL công khai giữ dạng
//! phẳng và được rewrite sang `/<slug><path>` (xem `sites/routes.ts`).

import { defineMiddleware } from 'astro:middleware';
import { getBundle, siteByHost } from './sites/registry';
import { isDirectTenantPath, isSharedPath, tenantInternalPath } from './sites/routes';
import type { SiteConfig } from './env.d.ts';

const tenantSlugs = (): string[] => Object.keys(getBundle()?.tenants ?? {});

export const onRequest = defineMiddleware(async (ctx, next) => {
  const site = siteByHost(ctx.url.hostname);
  if (!site) return new Response('Not found', { status: 404 });

  ctx.locals.site = site as SiteConfig;

  const path = ctx.url.pathname;
  // URL nội bộ (`/petverse/home`) chỉ dùng cho rewrite, không phục vụ trực tiếp.
  if (isDirectTenantPath(path, tenantSlugs())) {
    return new Response('Not found', { status: 404 });
  }

  const rewrite = isSharedPath(path)
    ? undefined
    : tenantInternalPath(path, site.slug, ctx.url.search);
  const res = await next(rewrite);

  // M2.1 cache policy (HTML): public pages cache 60 s + SWR (nginx WEBSITE
  // cache honors X-Accel-Expires); /search bypasses (high cardinality).
  // Assets (_astro) keep Astro's own immutable headers.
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
