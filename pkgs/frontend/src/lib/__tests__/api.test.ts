import { describe, it, expect, vi, beforeEach, afterEach } from 'vitest';
import { fetchProduct, fetchCompare, fetchProducts, fetchSearch } from '../api';

// URL-building contract (docs/architecture.md §4.1): apiBase đã chứa `/v1`,
// path params không tồn tại (id đi trong query), compare là một tham số ids=.
describe('lib/api URL building (live mode)', () => {
  const fetchMock = vi.fn(async () => ({ json: async () => ({ ok: true }) }));
  const client = { apiBase: '/api/petverse/v1', slug: 'petverse' };

  beforeEach(() => {
    vi.stubEnv('PUBLIC_USE_MOCK', 'false');
    vi.stubGlobal('fetch', fetchMock);
    fetchMock.mockClear();
  });

  afterEach(() => {
    vi.unstubAllEnvs();
    vi.unstubAllGlobals();
  });

  it('fetchProduct: /product?id= query-param only (no path param, no double /v1)', async () => {
    await fetchProduct('prod_001', client);
    const url = String(fetchMock.mock.calls[0][0]);
    expect(url).toBe('/api/petverse/v1/product?id=prod_001');
    expect(url).not.toContain('/v1/v1/');
    expect(url).not.toContain('/products/');
  });

  it('fetchProduct encodes special characters in id', async () => {
    await fetchProduct('a b&c=d', client);
    const url = String(fetchMock.mock.calls[0][0]);
    expect(url).toBe('/api/petverse/v1/product?id=a%20b%26c%3Dd');
  });

  it('fetchCompare: single ids=1,2,3 param (not repeated ids=)', async () => {
    await fetchCompare(['p1', 'p2', 'p3'], client);
    const url = String(fetchMock.mock.calls[0][0]);
    expect(url).toBe('/api/petverse/v1/compare?ids=p1,p2,p3');
    expect(url.match(/ids=/g)).toHaveLength(1);
  });

  it('fetchCompare encodes ids', async () => {
    await fetchCompare(['a b', 'c&d'], client);
    const url = String(fetchMock.mock.calls[0][0]);
    expect(url).toBe('/api/petverse/v1/compare?ids=a%20b,c%26d');
  });

  it('fetchProducts: list stays /v1/products with query params', async () => {
    await fetchProducts({ type: 'dry', limit: 5 }, client);
    const url = String(fetchMock.mock.calls[0][0]);
    expect(url).toBe('/api/petverse/v1/products?type=dry&limit=5');
  });

  it('fetchSearch: /v1/search with q', async () => {
    await fetchSearch({ q: 'mèo' }, client);
    const url = String(fetchMock.mock.calls[0][0]);
    expect(url.startsWith('/api/petverse/v1/search?q=')).toBe(true);
    expect(url).not.toContain('/v1/v1/');
  });
});
