//! Host → tenant qua bundle (backend sinh, docs/06). Đọc `BUNDLE_FILE` bằng
//! `fs` lúc chạy (không import lúc build, tránh config bị đóng băng vào bundle).
//!
//! Lưu ý: phải đọc `process.env` (env runtime của tiến trình Node SSR), KHÔNG
//! phải `import.meta.env` — Vite thay `import.meta.env.*` lúc build nên đường
//! dẫn file sẽ bị đóng băng/sai trong image.

import { BundleCache, normalizeHost } from './bundle';
import type { Bundle, Tenant } from './bundle';
import type { SiteConfig } from '../env.d.ts';

/// Env runtime của tiến trình Node (declared để không cần @types/node).
const runtimeEnv = (
  globalThis as { process?: { env?: Record<string, string | undefined> } }
).process?.env;

let _cache: BundleCache | null = null;

function getCache(): BundleCache {
  if (!_cache) {
    // Image: BUNDLE_FILE=/var/lib/lazycat/bundle.json; dev: ./bundle.json
    const filePath = runtimeEnv?.BUNDLE_FILE ?? './bundle.json';
    _cache = new BundleCache(filePath);
  }
  return _cache;
}

function toSiteConfig(slug: string, tenant: Tenant, hosts: string[]): SiteConfig {
  return {
    slug,
    tenantId: tenant.tenant_id,
    hosts,
    brand: tenant.brand,
    staticCacheTtlSecs: tenant.static_cache_ttl_secs ?? 60,
    theme: { tokens: tenant.theme?.tokens ?? {} },
    rules: tenant.rules ?? [],
    files: tenant.files ?? [],
    sitemap: tenant.sitemap?.entries ?? [],
  };
}

function hostsForSlug(bundle: Bundle, slug: string): string[] {
  return Object.keys(bundle.hosts).filter((h) => bundle.hosts[h] === slug);
}

/// Tra site theo hostname. Trả null nếu host không thuộc tenant nào
/// (middleware → 404, fail closed). `www` không nằm trong bundle —
/// edge redirect www → apex trước khi request tới đây (Đợt 5).
///
/// Dev/demo ngoại lệ (`docs/01`): khi mock ON (`PUBLIC_USE_MOCK != 'false'`,
/// production build set `'false'`), host không nằm trong bundle (vd
/// `127.0.0.1`, IP LAN) → tenant mặc định `DEFAULT_SITE` (env runtime),
/// thiếu thì tenant đầu tiên trong bundle. Nhánh này không chạy ở
/// production nên tính fail-closed không đổi.
export function siteByHost(hostname: string): SiteConfig | null {
  const bundle = getCache().get();
  if (!bundle) return null;
  const slug = bundle.hosts[normalizeHost(hostname)];
  if (slug) {
    const tenant = bundle.tenants[slug];
    if (!tenant) return null;
    return toSiteConfig(slug, tenant, hostsForSlug(bundle, slug));
  }
  const mockFlag = import.meta.env.PUBLIC_USE_MOCK ?? runtimeEnv?.PUBLIC_USE_MOCK;
  if (mockFlag !== 'false') {
    const fallback = runtimeEnv?.DEFAULT_SITE ?? Object.keys(bundle.tenants)[0];
    const tenant = fallback ? bundle.tenants[fallback] : undefined;
    if (tenant) return toSiteConfig(fallback, tenant, hostsForSlug(bundle, fallback));
  }
  return null;
}

/// Lấy toàn bộ danh sách tenant (dùng khi cần liệt kê, ví dụ sitemap).
export function listTenants(): SiteConfig[] {
  const bundle = getCache().get();
  if (!bundle) return [];
  return Object.keys(bundle.tenants).map((slug) =>
    toSiteConfig(slug, bundle.tenants[slug], hostsForSlug(bundle, slug)),
  );
}

/// Bundle hiện tại trong RAM (null nếu chưa load được) — render resolver đọc `ui`.
export function getBundle(): Bundle | null {
  return getCache().get();
}

/// Version của bundle đang giữ trong RAM (0 nếu chưa load được). Cho test reload.
export function getBundleVersion(): number {
  return getCache().get()?.version ?? 0;
}
