import { describe, it, expect, vi, beforeEach, afterEach } from 'vitest';
import {
  fetchProduct,
  fetchCompare,
  fetchProducts,
  fetchSearch,
  tenantApiBase,
  graphqlUrl,
  createApiClient,
} from '../api';

// Versioning contract (docs/architecture.md §4): `/api/<slug>/<version>/…`,
// version mặc định v1 (PUBLIC_API_VERSION), slug parse theo segment version.
describe('tenantApiBase / graphqlUrl (versioning)', () => {
  it('builds v1 paths by default', () => {
    expect(tenantApiBase('petverse')).toBe('/api/petverse/v1');
    expect(graphqlUrl('petverse')).toBe('/api/petverse/v1/graphql');
  });

  it('parses slug from any version segment', () => {
    expect(createApiClient('/api/petverse/v2').slug).toBe('petverse');
    expect(createApiClient('/api/my-shop/v12/graphql').slug).toBe('my-shop');
    expect(createApiClient('').slug).toBe('');
  });
});

// URL-building contract (docs/architecture.md §4.1): apiBase đã chứa `/v1`,
// path params không tồn tại (id đi trong query), compare là một tham số ids=.
describe('lib/api URL building (live mode)', () => {
  const fetchMock = vi.fn(async () => ({
    ok: true,
    status: 200,
    json: async () => ({ ok: true }),
    text: async () => '',
  }));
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

  it('fetchProduct encodes special characters in id (URLSearchParams)', async () => {
    await fetchProduct('a b&c=d', client);
    const url = String(fetchMock.mock.calls[0][0]);
    expect(url).toBe('/api/petverse/v1/product?id=a+b%26c%3Dd');
  });

  it('fetchCompare: single ids param (not repeated ids=)', async () => {
    await fetchCompare(['p1', 'p2', 'p3'], client);
    const url = String(fetchMock.mock.calls[0][0]);
    // URLSearchParams encode ',' thành %2C; backend decode lại thành "p1,p2,p3".
    expect(url).toBe('/api/petverse/v1/compare?ids=p1%2Cp2%2Cp3');
    expect(new URLSearchParams(url.split('?')[1]).get('ids')).toBe('p1,p2,p3');
    expect(url.match(/ids=/g)).toHaveLength(1);
  });

  it('fetchCompare with no ids returns [] without calling fetch', async () => {
    const out = await fetchCompare([], client);
    expect(out).toEqual([]);
    expect(fetchMock).not.toHaveBeenCalled();
  });

  it('non-OK response throws with status and body', async () => {
    fetchMock.mockResolvedValueOnce({
      ok: false,
      status: 503,
      text: async () => '{"error":"snapshot not ready"}',
      json: async () => ({}),
    } as Response);
    await expect(fetchProduct('p1', client)).rejects.toThrow(/503.*snapshot not ready/);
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

  it('fetchSearch: mảng type/health_need nối bằng dấu phẩy + price_min/max số', async () => {
    await fetchSearch(
      {
        q: 'hạt',
        type: ['wet', 'treat'],
        health_need: ['skin', 'kidney'],
        species: ['cat'],
        brand: ['Royal Canin'],
        price_min: 50000,
        price_max: 150000,
      },
      client,
    );
    const url = String(fetchMock.mock.calls[0][0]);
    const params = new URLSearchParams(url.split('?')[1]);
    expect(params.get('type')).toBe('wet,treat');
    expect(params.get('health_need')).toBe('skin,kidney');
    expect(params.get('species')).toBe('cat');
    expect(params.get('brand')).toBe('Royal Canin');
    expect(params.get('price_min')).toBe('50000');
    expect(params.get('price_max')).toBe('150000');
  });

  it('fetchProducts: không gửi bucket price= lên API', async () => {
    await fetchProducts({ type: 'dry', price_min: 0, price_max: 50000 }, client);
    const url = String(fetchMock.mock.calls[0][0]);
    const params = new URLSearchParams(url.split('?')[1]);
    expect(params.get('price')).toBeNull();
    expect(params.get('price_max')).toBe('50000');
  });
});
