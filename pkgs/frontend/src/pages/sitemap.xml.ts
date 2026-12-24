//! `GET /sitemap.xml` — SSR theo Host: middleware đã gắn `Astro.locals.site`
//! (404 với host lạ trước khi tới đây), endpoint render entries public của
//! tenant hiện tại từ bundle (reload trong tối đa `BUNDLE_TTL_MS` sau khi
//! backend export lại, không cần rebuild/redeploy Astro).
//!
//! Origin lấy từ request URL: nginx rewrite `Host` = $host của tenant và
//! astro.config không đặt `site` tĩnh (đa tenant theo Host).

import type { APIRoute } from 'astro';
import { buildSitemapXml } from '../lib/sitemap';
import { findailyHiddenPrefixes } from '../sites/findaily/config';

export const GET: APIRoute = ({ locals, url }) => {
  const site = locals.site;
  if (!site) return new Response('Not found', { status: 404 });

  // Route đang tắt tạm của findaily trả 404 → không quảng bá trong sitemap.
  const entries =
    site.slug === 'findaily'
      ? site.sitemap.filter(
          (e) =>
            !findailyHiddenPrefixes.some(
              (p) => e.loc === p || e.loc.startsWith(`${p}/`),
            ),
        )
      : site.sitemap;

  const body = buildSitemapXml(entries, url.origin, site.rules);
  return new Response(body, {
    headers: {
      'Content-Type': 'application/xml; charset=utf-8',
      // Sitemap đổi theo bundle export; cache vừa đủ để giảm tải SSR mà
      // vẫn thấy thay đổi trong vài phút (middleware HTML cache không áp
      // cho application/xml).
      'Cache-Control': 'public, max-age=300, stale-while-revalidate=3600',
    },
  });
};
