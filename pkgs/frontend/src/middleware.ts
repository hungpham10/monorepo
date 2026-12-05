//! Multi-site theo Host: resolve hostname → site, gắn `Astro.locals.site`.
//! Mức 1 (cùng pages, khác theme/data): KHÔNG rewrite — chỉ cần `next()`.
//! Rewrite `next(path)` chỉ dành cho mức 2 (site có route riêng).

import { defineMiddleware } from 'astro:middleware';
import { siteByHost } from './sites/registry';
import type { SiteConfig } from './env.d.ts';

export const onRequest = defineMiddleware((ctx, next) => {
  const site = siteByHost(ctx.url.hostname);
  if (!site) return new Response('Not found', { status: 404 });

  ctx.locals.site = site as SiteConfig;
  return next(); // KHÔNG rewrite ở mức 1
});
