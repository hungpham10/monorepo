//! Sinh `sitemap.xml` lúc runtime từ `sys_sitemap` (đã qua bundle exporter).
//!
//! Nguồn sự thật vẫn là Postgres `sys_sitemap` → bundle exporter lọc
//! `hidden` ra khỏi entries và biến chúng thành `protected` rules →
//! Astro SSR chỉ render lại. Không dùng `@astrojs/sitemap`: integration đó
//! sinh file lúc build từ route tĩnh, không resolve được tenant theo Host
//! và đóng băng danh sách URL vào artifact.

import type { Rule, SitemapEntry } from '../sites/bundle';

const XML_ESCAPES: Record<string, string> = {
  '&': '&amp;',
  '<': '&lt;',
  '>': '&gt;',
  '"': '&quot;',
  "'": '&apos;',
};

export function escapeXml(value: string): string {
  return value.replace(/[&<>"']/g, (c) => XML_ESCAPES[c]);
}

/** Loc tuyệt đối từ origin runtime (nginx rewrite Host) + path tương đối. */
export function absoluteLoc(origin: string, loc: string): string {
  const base = origin.replace(/\/+$/, '');
  return loc.startsWith('/') ? `${base}${loc}` : `${base}/${loc}`;
}

/**
 * Entries đưa vào sitemap: bỏ loc trùng (giữ bản đầu), bỏ loc nằm dưới
 * prefix `protected` (phòng thủ lớp 2 — exporter đã loại hidden khỏi
 * entries, nhưng rule vẫn chặn được URL động merge ở phase sau).
 */
export function visibleSitemapEntries(
  entries: SitemapEntry[],
  rules: Rule[] = [],
): SitemapEntry[] {
  const seen = new Set<string>();
  const protectedPrefixes = rules
    .filter((r) => r.mode === 'protected')
    .map((r) => r.prefix);
  return entries.filter((e) => {
    if (seen.has(e.loc)) return false;
    seen.add(e.loc);
    return !protectedPrefixes.some(
      (p) => e.loc === p || e.loc.startsWith(`${p}/`),
    );
  });
}

/**
 * Render XML. Không có `<lastmod>`: bundle không mang timestamp từng entry
 * (dùng `generated_at` của bundle sẽ thay đổi mỗi lần export dù URL không đổi).
 */
export function buildSitemapXml(
  entries: SitemapEntry[],
  origin: string,
  rules: Rule[] = [],
): string {
  const urls = visibleSitemapEntries(entries, rules)
    .map((e) => {
      const loc = escapeXml(absoluteLoc(origin, e.loc));
      const lines = [`    <loc>${loc}</loc>`];
      if (e.freq) lines.push(`    <changefreq>${escapeXml(e.freq)}</changefreq>`);
      if (Number.isFinite(e.priority)) {
        lines.push(`    <priority>${e.priority.toFixed(1)}</priority>`);
      }
      return `  <url>\n${lines.join('\n')}\n  </url>`;
    })
    .join('\n');
  return `<?xml version="1.0" encoding="UTF-8"?>\n<urlset xmlns="http://www.sitemaps.org/schemas/sitemap/0.9">\n${urls}\n</urlset>\n`;
}
