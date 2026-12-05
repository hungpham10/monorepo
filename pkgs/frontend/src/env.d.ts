/// <reference types="astro/client" />

interface ImportMetaEnv {
  readonly PUBLIC_API_BASE_URL?: string;    // để trống: same-origin, nginx proxy /api/<slug>/v1/* lên backend
  readonly INTERNAL_GRAPHQL_URL?: string;   // base-only (không chứa slug), ví dụ http://127.0.0.1:3000
  readonly PUBLIC_USE_MOCK?: string;
  readonly TENANTS_FILE?: string;           // đường dẫn tenants.toml (registry.ts đọc bằng fs lúc chạy)
  readonly DEFAULT_SITE?: string;           // chỉ bật trong dev, prod không set (fail-closed)
}

interface ImportMeta {
  readonly env: ImportMetaEnv;
}

declare namespace App {
  interface Locals {
    site: SiteConfig | null;
  }
}

export interface SiteConfig {
  slug: string;
  hosts: string[];
  brand: string;
  theme: {
    tokens: Record<string, unknown>;
  };
}
