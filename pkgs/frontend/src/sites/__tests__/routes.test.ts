import { describe, it, expect } from 'vitest';
import {
  isDirectTenantPath,
  isSharedPath,
  tenantInternalPath,
} from '../routes';

describe('sites/routes (URL công khai → folder tenant)', () => {
  it('maps the tenant home to <slug>/home', () => {
    expect(tenantInternalPath('/', 'findaily')).toBe('/findaily/home');
    expect(tenantInternalPath('', 'petverse')).toBe('/petverse/home');
  });

  it('keeps the public path under the tenant folder and preserves the query', () => {
    expect(tenantInternalPath('/gia-vang', 'findaily')).toBe('/findaily/gia-vang');
    expect(tenantInternalPath('/gia-vang/sjc', 'findaily')).toBe('/findaily/gia-vang/sjc');
    expect(tenantInternalPath('/search', 'petverse', '?q=mèo')).toBe('/petverse/search?q=mèo');
  });

  it('leaves shared routes and static assets alone', () => {
    for (const path of [
      '/404',
      '/sitemap.xml',
      '/robots.txt',
      '/favicon.svg',
      '/images/hero.png',
      '/_astro/index.abc123.css',
      '/@vite/client',
      '/src/components/lazycat/Header.astro',
      '/node_modules/.vite/deps/svelte.js',
    ]) {
      expect(isSharedPath(path), path).toBe(true);
    }
  });

  it('rewrites page paths (including dots inside a slug)', () => {
    expect(isSharedPath('/')).toBe(false);
    expect(isSharedPath('/search')).toBe(false);
    expect(isSharedPath('/blog/tieu-chuan.v2')).toBe(false);
  });

  it('flags direct internal tenant URLs so they 404', () => {
    expect(isDirectTenantPath('/petverse/home', ['petverse', 'findaily'])).toBe(true);
    expect(isDirectTenantPath('/findaily/gia-vang', ['petverse', 'findaily'])).toBe(true);
    expect(isDirectTenantPath('/gia-vang', ['petverse', 'findaily'])).toBe(false);
    expect(isDirectTenantPath('/product/12', ['petverse', 'findaily'])).toBe(false);
  });
});
