/// <reference types="astro/client" />

interface ImportMetaEnv {
  readonly PUBLIC_API_BASE_URL?: string;    // để trống: same-origin, nginx proxy /api/<slug>/v1/* lên backend
  readonly PUBLIC_API_VERSION?: string;     // version segment của tenant API (mặc định 'v1', phải khớp backend API_VERSION)
  readonly INTERNAL_GRAPHQL_URL?: string;   // base-only (không chứa slug), ví dụ http://127.0.0.1:80
  readonly PUBLIC_USE_MOCK?: string;
  readonly BUNDLE_FILE?: string;            // đường dẫn bundle.json (backend sinh; registry.ts đọc bằng fs lúc chạy)
  readonly DEMO_SNAPSHOT?: string;          // đường dẫn demo/snapshot.json (chỉ dev/demo; demoSnapshot.server.ts đọc bằng fs)
  readonly DEFAULT_SITE?: string;           // chỉ bật trong dev, prod không set (fail-closed)
  readonly PUBLIC_IMAGE_PROXY?: string;      // 'none' → tắt proxy CDN ảnh (trả URL gốc)
  readonly PUBLIC_IMAGE_PROXY_BASE?: string; // mặc định https://wsrv.nl/
  readonly PUBLIC_IMAGE_PROXY_BYPASS_PREFIXES?: string; // comma-separated, vd /img/staff/
}

interface ImportMeta {
  readonly env: ImportMetaEnv;
}

declare namespace App {
  interface Locals {
    site: SiteConfig | null;
    user?: { id: string; roles: string[] };
  }
}

export interface SiteConfig {
  slug: string;
  tenantId: number;
  hosts: string[];
  brand: string;
  /** TTL HTML cache (giây) theo tenant từ bundle (0 = no-store). */
  staticCacheTtlSecs: number;
  theme: {
    tokens: Record<string, string>;
  };
  rules: import('./sites/bundle').Rule[];
  files: import('./sites/bundle').FileRule[];
  /** Public sitemap entries đã lọc hidden ở backend exporter (xem bundle.ts). */
  sitemap: import('./sites/bundle').SitemapEntry[];
}
