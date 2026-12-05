import { describe, it, expect, beforeAll, afterAll, vi } from 'vitest';
import path from 'node:path';

// `registry.ts` đọc `tenants.toml` bằng fs ở lần gọi đầu và cache lại.
// Mỗi test set env TRƯỚC khi import module → dùng vi.resetModules().
const IMAGE_TENANTS = path.resolve(process.cwd(), '../backend/tenants.toml');

async function loadRegistry() {
  vi.resetModules();
  return import('../registry');
}

describe('sites/registry (Host → tenant)', () => {
  const original = process.env.TENANTS_FILE;

  beforeAll(() => {
    // File canonical của image: chỉ có petverse.vn/www.petverse.vn (không localhost).
    process.env.TENANTS_FILE = IMAGE_TENANTS;
  });

  afterAll(() => {
    if (original === undefined) delete process.env.TENANTS_FILE;
    else process.env.TENANTS_FILE = original;
  });

  it('maps apex + www host to the petverse tenant', async () => {
    const { siteByHost } = await loadRegistry();
    expect(siteByHost('petverse.vn')?.slug).toBe('petverse');
    expect(siteByHost('www.petverse.vn')?.slug).toBe('petverse');
    expect(siteByHost('www.petverse.vn')?.brand).toBe('Lazy Cat Petverse');
  });

  it('strips the port before matching (Host header with :4321)', async () => {
    const { siteByHost } = await loadRegistry();
    expect(siteByHost('petverse.vn:4321')?.slug).toBe('petverse');
  });

  it('returns null for unknown hosts (middleware → 404)', async () => {
    const { siteByHost } = await loadRegistry();
    expect(siteByHost('unknown.test')).toBeNull();
    expect(siteByHost('localhost')).toBeNull(); // file của image không có localhost
  });

  it('lists each tenant once (host keys deduped by slug)', async () => {
    const { listTenants } = await loadRegistry();
    const tenants = listTenants();
    expect(tenants).toHaveLength(1);
    expect(tenants[0].slug).toBe('petverse');
    expect(tenants[0].hosts).toEqual(['petverse.vn', 'www.petverse.vn']);
  });

  it('reads TENANTS_FILE from process.env at runtime, not build time', async () => {
    const { siteByHost } = await loadRegistry();
    expect(siteByHost('localhost')).toBeNull();

    // Trỏ sang file dev (có localhost) → cùng module, cache mới sau resetModules.
    process.env.TENANTS_FILE = path.resolve(process.cwd(), 'tenants.toml');
    const dev = await loadRegistry();
    expect(dev.siteByHost('localhost')?.slug).toBe('petverse');

    process.env.TENANTS_FILE = IMAGE_TENANTS;
  });
});
