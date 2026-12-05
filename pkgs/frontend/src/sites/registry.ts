//! Nguồn sự thật hostname → tenant: đọc `tenants.toml` bằng `fs` lúc chạy
//! (không import lúc build, tránh config bị đóng băng vào bundle).
//! Biến env `TENANTS_FILE` chỉ đường dẫn file; mặc định `./tenants.toml`
//! relative to process.cwd().
//!
//! Lưu ý: phải đọc `process.env` (env runtime của tiến trình Node SSR), KHÔNG
//! phải `import.meta.env` — Vite thay `import.meta.env.*` lúc build nên đường
//! dẫn file sẽ bị đóng băng/sai trong image.

import fs from 'node:fs';
import path from 'node:path';
import toml from 'toml';
import type { SiteConfig } from '../env.d.ts';

/// Env runtime của tiến trình Node (declared để không cần @types/node).
const runtimeEnv = (
  globalThis as { process?: { env?: Record<string, string | undefined> } }
).process?.env;

let _cache: Map<string, SiteConfig> | null = null;

function loadTenantsFile(filePath: string): Map<string, SiteConfig> {
  const resolved = path.isAbsolute(filePath)
    ? filePath
    : path.resolve(process.cwd(), filePath);

  const text = fs.readFileSync(resolved, 'utf-8');
  const parsed: Record<string, any> = toml.parse(text);

  const map = new Map<string, SiteConfig>();
  for (const [key, raw] of Object.entries(parsed)) {
    const cfg = raw as {
      hosts?: string[];
      slug?: string;
      brand?: string;
      theme?: { tokens?: Record<string, unknown> };
    };
    const slug = cfg.slug ?? key;
    if (!slug || !Array.isArray(cfg.hosts) || cfg.hosts.length === 0) {
      continue;
    }
    map.set(slug, {
      slug,
      hosts: cfg.hosts,
      brand: cfg.brand ?? slug,
      theme: { tokens: cfg.theme?.tokens ?? {} },
    });
    // 각 hostname trỏ vào cùng slug
    for (const host of cfg.hosts) {
      // Lưu lại bằng host key để tra nhanh (xem siteByHost bên dưới)
      map.set(host, map.get(slug)!);
    }
  }
  return map;
}

function getCache(): Map<string, SiteConfig> {
  if (!_cache) {
    // Image: TENANTS_FILE=/etc/lazycat/tenants.toml; dev: ./tenants.toml
    const filePath = runtimeEnv?.TENANTS_FILE ?? './tenants.toml';
    _cache = loadTenantsFile(filePath);
  }
  return _cache;
}

/// Tra site theo hostname. Trả null nếu host không thuộc tenant nào.
export function siteByHost(hostname: string): SiteConfig | null {
  const cache = getCache();
  // Loại port nếu có (VD petverse.vn:4321 → petverse.vn)
  const host = hostname.split(':')[0];
  return cache.get(host) ?? null;
}

/// Lấy toàn bộ danh sách tenant (dùng khi cần liệt kê, ví dụ sitemap).
export function listTenants(): SiteConfig[] {
  const cache = getCache();
  const seen = new Set<string>();
  const result: SiteConfig[] = [];
  for (const [, cfg] of cache) {
    if (seen.has(cfg.slug)) continue;
    seen.add(cfg.slug);
    result.push(cfg);
  }
  return result;
}
