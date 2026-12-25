//! Bundle loader phía TypeScript — mirror của Rust crate `bundle` (docs/06, X1.1/X1.2).
//!
//! Bundle là artifact backend sinh từ Postgres (exporter X1.3 là single writer);
//! frontend chỉ ĐỌC qua env `BUNDLE_FILE` bằng `fs` lúc chạy (không import lúc
//! build, tránh config bị đóng băng vào bundle SSR).
//!
//! Reload: cache theo mtime/size, kiểm tra lại mỗi `TTL_MS`. Reload lỗi → giữ
//! bundle cũ + log một dòng (fail safe, không crash SSR). Load lần đầu lỗi →
//! mọi host trả null → middleware 404 (fail closed).

import fs from 'node:fs';
import path from 'node:path';

export interface Theme {
  tokens: Record<string, string>;
}

export type RuleMode = 'protected' | 'public';

export interface Rule {
  prefix: string;
  mode: RuleMode;
  required_roles?: string[];
}

export interface Role {
  permissions?: string[];
}

export type FileMode = 's3' | 'redirect';

export interface FileRule {
  src: string;
  dest: string;
  mode?: FileMode;
  required_roles?: string[];
}

export interface SitemapEntry {
  loc: string;
  freq: string;
  priority: number;
}

export interface Sitemap {
  entries?: SitemapEntry[];
}

export interface OidcSecret {
  v: number;
  nonce: string;
  ct: string;
}

export interface Oidc {
  name: string;
  issuer: string;
  jwks_url: string;
  client_id: string;
  expected_alg?: string;
  secrets: {
    client_secret?: OidcSecret;
    session_secret?: OidcSecret;
  };
}

export type Hydration = 'none' | 'visible' | 'idle' | 'load';

export type DataSource = 'products' | 'filters' | 'navigation' | 'siteInfo';

export interface UiBinding {
  source: DataSource;
  path?: string;
}

export interface UiStyle {
  variant?: string;
  width?: number;
  height?: number;
  radius?: number;
  tokens?: Record<string, string>;
}

export interface UiSectionProps {
  content?: Record<string, unknown>;
  style?: UiStyle;
  layout?: Record<string, unknown>;
}

export interface UiSection {
  id: string;
  component: string;
  hydration?: Hydration;
  props?: UiSectionProps;
  bindings?: Record<string, UiBinding>;
  slots?: Record<string, UiSection[]>;
}

export interface UiScreen {
  id: string;
  route: string;
  title?: string;
  data?: DataSource[];
  tokens?: Record<string, string>;
  sections?: UiSection[];
}

export interface UiDoc {
  version: number;
  screens: Record<string, UiScreen>;
}

export interface Tenant {
  tenant_id: number;
  brand: string;
  /** TTL HTML cache phía nginx/Astro (giây); thiếu = 60 (bundle cũ), 0 = no-store. */
  static_cache_ttl_secs?: number;
  theme?: Theme;
  oidc?: Oidc;
  rules?: Rule[];
  roles?: Record<string, Role>;
  role_closure?: Record<string, string[]>;
  files?: FileRule[];
  sitemap?: Sitemap | null;
  ui?: UiDoc;
}

export interface Bundle {
  version: number;
  generated_at: string;
  hosts: Record<string, string>;
  tenants: Record<string, Tenant>;
}

/// Thời gian tối thiểu giữa hai lần stat file (ms). Đổi trong test bằng cách
/// truyền `ttlMs` vào `BundleCache`.
export const BUNDLE_TTL_MS = 5000;

/** Chuẩn hoá host giống Rust `bundle::normalize_host`: lowercase, bỏ :port, bỏ dấu chấm cuối. */
export function normalizeHost(input: string): string {
  const host = input.split(':')[0] ?? input;
  return host.replace(/\.+$/, '').toLowerCase();
}

/** Parse + kiểm tra tối thiểu. Ném lỗi rõ ràng thay vì trả bundle nửa vời. */
export function parseBundle(text: string): Bundle {
  let raw: unknown;
  try {
    raw = JSON.parse(text);
  } catch (e) {
    throw new Error(`bundle: JSON không hợp lệ (${(e as Error).message})`);
  }
  const b = raw as Bundle;
  if (!b || typeof b.version !== 'number' || b.version <= 0) {
    throw new Error('bundle: version phải là số > 0');
  }
  if (!b.hosts || typeof b.hosts !== 'object') {
    throw new Error('bundle: thiếu hosts');
  }
  if (!b.tenants || typeof b.tenants !== 'object') {
    throw new Error('bundle: thiếu tenants');
  }
  return b;
}

function resolvePath(filePath: string): string {
  return path.isAbsolute(filePath) ? filePath : path.resolve(process.cwd(), filePath);
}

/** Đọc + parse bundle từ đĩa. Ném lỗi nếu file thiếu/hỏng. */
export function loadBundle(filePath: string): Bundle {
  const text = fs.readFileSync(resolvePath(filePath), 'utf-8');
  return parseBundle(text);
}

interface CacheState {
  bundle: Bundle | null;
  lastCheck: number;
  mtimeMs: number;
  size: number;
}

/**
 * Cache bundle trong RAM với TTL stat-check.
 * - `get()` lần đầu: load; lỗi → log + `null` (middleware sẽ 404).
 * - Sau TTL: stat; mtime/size đổi → reload; reload lỗi → giữ bản cũ, log 1 dòng.
 */
export class BundleCache {
  private state: CacheState | null = null;

  constructor(
    private readonly filePath: string,
    private readonly ttlMs: number = BUNDLE_TTL_MS,
  ) {}

  get(): Bundle | null {
    if (!this.state) {
      this.initialLoad();
      return this.state?.bundle ?? null;
    }
    const now = Date.now();
    if (now - this.state.lastCheck > this.ttlMs) {
      this.state.lastCheck = now;
      try {
        const st = fs.statSync(resolvePath(this.filePath));
        if (st.mtimeMs !== this.state.mtimeMs || st.size !== this.state.size) {
          this.reload(st.mtimeMs, st.size);
        }
      } catch (e) {
        console.error(
          `bundle: stat ${this.filePath} lỗi (${(e as Error).message}); giữ bundle cũ version=${this.state.bundle?.version ?? 0}`,
        );
      }
    }
    return this.state.bundle;
  }

  private initialLoad(): void {
    try {
      const p = resolvePath(this.filePath);
      const st = fs.statSync(p);
      const bundle = loadBundle(this.filePath);
      this.state = { bundle, lastCheck: Date.now(), mtimeMs: st.mtimeMs, size: st.size };
    } catch (e) {
      console.error(
        `bundle: không đọc được ${this.filePath} (${(e as Error).message}); mọi host sẽ 404 cho tới khi file hợp lệ`,
      );
      this.state = { bundle: null, lastCheck: Date.now(), mtimeMs: 0, size: 0 };
    }
  }

  private reload(mtimeMs: number, size: number): void {
    try {
      const bundle = loadBundle(this.filePath);
      if (this.state) {
        this.state.bundle = bundle;
        this.state.mtimeMs = mtimeMs;
        this.state.size = size;
      }
    } catch (e) {
      console.error(
        `bundle: reload lỗi (${(e as Error).message}); giữ bundle cũ version=${this.state?.bundle?.version ?? 0}`,
      );
    }
  }
}
