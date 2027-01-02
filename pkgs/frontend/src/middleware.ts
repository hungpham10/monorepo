//! Multi-site theo Host: resolve hostname → site, gắn `Astro.locals.site`.
//!
//! Page của tenant nằm trong `src/pages/<slug>/`; URL công khai giữ dạng
//! phẳng và được rewrite sang `/<slug><path>` (xem `sites/routes.ts`).

import { defineMiddleware } from 'astro:middleware';
import { getBundle, siteByHost } from './sites/registry';
import { isDirectTenantPath, isSharedPath, tenantInternalPath } from './sites/routes';
import type { SiteConfig } from './env.d.ts';

const tenantSlugs = (): string[] => Object.keys(getBundle()?.tenants ?? {});

function isProtectedPath(path: string, site: SiteConfig): boolean {
  return (site.rules ?? []).some((rule) => {
    if (rule.mode !== 'protected') return false;
    const prefix = rule.prefix;
    if (path === prefix) return true;
    return path.startsWith(prefix.endsWith('/') ? prefix : `${prefix}/`);
  });
}

export const onRequest = defineMiddleware(async (ctx, next) => {
  const site = siteByHost(ctx.url.hostname);
  if (!site) return new Response('Not found', { status: 404 });

  ctx.locals.site = site as SiteConfig;

  const path = ctx.url.pathname;

  // Protect /admin/* routes: require OAuth2 session (handled by edge lua-resty-openidc)
  // If no user session, redirect to /login. The edge will set X-User-Id header.
  // Here we just check the header set by nginx after successful auth.
  if (path.startsWith('/admin/')) {
    const userId = ctx.request.headers.get('x-edge-user-id') || '';
    const userRoles = ctx.request.headers.get('x-edge-user-roles') || '';
    if (!userId) {
      const loginUrl = new URL('/login', ctx.url.origin);
      loginUrl.searchParams.set('redirect', path);
      return new Response('', { status: 302, headers: { Location: loginUrl.pathname } });
    }
    // Forward identity to Astro locals for downstream use
    ctx.locals.user = { id: userId, roles: userRoles.split(',').filter(Boolean) };
  }
  // URL nội bộ (`/petverse/home`) chỉ dùng cho rewrite, không phục vụ trực tiếp.
  if (isDirectTenantPath(path, tenantSlugs())) {
    return new Response('Not found', { status: 404 });
  }

  const rewrite = isSharedPath(path)
    ? undefined
    : tenantInternalPath(path, site.slug, ctx.url.search);
  const res = await next(rewrite);

  // Cache policy (HTML): public pages dùng TTL tĩnh theo tenant từ bundle
  // (`static_cache_ttl_secs`, mặc định 60s, 0 = no-store). nginx WEBSITE cache
  // đọc X-Accel-Expires; /search luôn bypass (high cardinality).
  // Assets (_astro) keep Astro's own immutable headers.
  const isAsset = path.startsWith('/_astro/');
  const isHtml = (res.headers.get('content-type') ?? '').includes('text/html');
  if (!isAsset && isHtml && ctx.request.method === 'GET') {
    const ttlRaw = site.staticCacheTtlSecs ?? 60;
    const ttl = Number.isFinite(ttlRaw)
      ? Math.min(604_800, Math.max(0, Math.floor(ttlRaw)))
      : 60;
    if (
      path === '/search' ||
      path.startsWith('/search/') ||
      path === '/admin' ||
      path.startsWith('/admin/') ||
      isProtectedPath(path, site) ||
      ttl <= 0
    ) {
      res.headers.set('Cache-Control', 'no-store');
      res.headers.set('X-Accel-Expires', '0');
    } else {
      res.headers.set(
        'Cache-Control',
        `public, max-age=${ttl}, stale-while-revalidate=300`,
      );
      res.headers.set('X-Accel-Expires', String(ttl));
    }
  }
  return res;
});
