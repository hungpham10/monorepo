import { describe, it, expect, beforeAll, afterAll, vi } from 'vitest';
import fs from 'node:fs';
import path from 'node:path';

// `registry.ts` đọc bundle bằng fs ở lần gọi đầu và cache lại.
// Bundle canonical cho test = CHÍNH fixture của Rust crate `bundle` (1E.2) →
// hai phía parse cùng một shape (docs/02 §2). Mỗi test set env TRƯỚC khi
// import module → dùng vi.resetModules().
const RUST_FIXTURE = path.resolve(
  process.cwd(),
  '../backend/crates/models/bundle/tests/fixtures/bundle.json',
);
const DEV_BUNDLE = path.resolve(process.cwd(), 'bundle.json');

async function loadRegistry() {
  vi.resetModules();
  return import('../registry');
}

describe('sites/registry (Host → tenant qua bundle)', () => {
  const original = process.env.BUNDLE_FILE;

  beforeAll(() => {
    process.env.BUNDLE_FILE = RUST_FIXTURE;
  });

  afterAll(() => {
    if (original === undefined) delete process.env.BUNDLE_FILE;
    else process.env.BUNDLE_FILE = original;
  });

  it('maps each .local dev host and the apex to its tenant', async () => {
    const { siteByHost } = await loadRegistry();
    expect(siteByHost('petverse.vn')?.slug).toBe('petverse');
    expect(siteByHost('petverse.local')?.slug).toBe('petverse');
    expect(siteByHost('findaily.local')?.slug).toBe('findaily');
    expect(siteByHost('petverse.vn')?.brand).toBe('Lazy Cat Petverse');
    expect(siteByHost('findaily.local')?.brand).toBe('Findaily');
  });

  it('normalizes case, port and trailing dot before matching', async () => {
    const { siteByHost } = await loadRegistry();
    expect(siteByHost('PETVERSE.VN:4321')?.slug).toBe('petverse');
    expect(siteByHost('Petverse.VN:443.')?.slug).toBe('petverse');
    expect(siteByHost('petverse.vn.')?.slug).toBe('petverse');
  });

  it('returns null for unknown hosts and for www in live mode (fail closed)', async () => {
    // Live mode: PUBLIC_USE_MOCK=false (như image production) → không fallback.
    vi.stubEnv('PUBLIC_USE_MOCK', 'false');
    try {
      const { siteByHost } = await loadRegistry();
      expect(siteByHost('unknown.test')).toBeNull();
      expect(siteByHost('www.petverse.vn')).toBeNull(); // không có trong bundle
      expect(siteByHost('127.0.0.1')).toBeNull();
      expect(siteByHost('localhost')).toBeNull();
    } finally {
      vi.unstubAllEnvs();
    }
  });

  it('demo mode: unknown host (127.0.0.1, IP LAN) falls back to the default tenant', async () => {
    // Mặc định test env không set PUBLIC_USE_MOCK → demo ON.
    const { siteByHost } = await loadRegistry();
    expect(siteByHost('127.0.0.1')?.slug).toBe('petverse');
    expect(siteByHost('192.168.1.10')?.slug).toBe('petverse');
  });

  it('returns full SiteConfig (tenantId, theme tokens, rules, files, hosts)', async () => {
    const { siteByHost } = await loadRegistry();
    const site = siteByHost('petverse.vn');
    expect(site).not.toBeNull();
    expect(site!.tenantId).toBe(2);
    expect(site!.staticCacheTtlSecs).toBe(60);
    expect(site!.theme.tokens['--lc-primary']).toBe('#F97316');
    expect(new Set(site!.hosts)).toEqual(new Set(['petverse.local', 'petverse.vn']));
    expect(site!.files).toEqual([
      { src: '/products/', dest: 'petverse/catalog/', mode: 's3', required_roles: [] },
    ]);
    expect(site!.rules[0]).toMatchObject({ prefix: '/blog', mode: 'protected' });
    expect(site!.rules[1]).toMatchObject({ prefix: '/blog/public', mode: 'public' });
  });

  it('lists each tenant once', async () => {
    const { listTenants } = await loadRegistry();
    const tenants = listTenants();
    expect(tenants).toHaveLength(2);
    expect(tenants[0].slug).toBe('petverse');
    expect(tenants[1].slug).toBe('findaily');
    expect(new Set(tenants[1].hosts)).toEqual(new Set(['findaily.local', 'findaily.vn']));
    expect(new Set(tenants[0].hosts)).toEqual(new Set(['petverse.local', 'petverse.vn']));
  });

  it('dev bundle.json is byte-identical to the Rust fixture (one shape)', () => {
    expect(fs.readFileSync(DEV_BUNDLE, 'utf-8')).toBe(fs.readFileSync(RUST_FIXTURE, 'utf-8'));
  });

  it('reads BUNDLE_FILE from process.env at runtime, not build time', async () => {
    process.env.BUNDLE_FILE = RUST_FIXTURE;
    const { siteByHost } = await loadRegistry();
    expect(siteByHost('petverse.vn')?.slug).toBe('petverse');

    // Trỏ sang file trống (không có host nào) → cùng host phải null.
    const empty = path.resolve(process.cwd(), 'src/sites/__tests__/fixtures/empty-bundle.json');
    process.env.BUNDLE_FILE = empty;
    const alt = await loadRegistry();
    expect(alt.siteByHost('petverse.vn')).toBeNull();

    process.env.BUNDLE_FILE = RUST_FIXTURE;
  });
});
