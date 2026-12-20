//! `GET /robots.txt` — trỏ crawler tới `/sitemap.xml` SSR của đúng tenant
//! (theo Host). Nội dung cố ý tối thiểu; policy crawl theo path để ở edge.

import type { APIRoute } from 'astro';

export const GET: APIRoute = ({ locals, url }) => {
  if (!locals.site) return new Response('Not found', { status: 404 });

  const body = `User-agent: *\nAllow: /\nSitemap: ${url.origin}/sitemap.xml\n`;
  return new Response(body, {
    headers: {
      'Content-Type': 'text/plain; charset=utf-8',
      'Cache-Control': 'public, max-age=300, stale-while-revalidate=3600',
    },
  });
};
