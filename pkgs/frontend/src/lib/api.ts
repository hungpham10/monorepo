import { products, filters as filterMocks, compareProducts } from './mocks';
import type { FilterCategory } from './mocks/filters';

// Browser islands gọi REST same-origin (nginx proxy /api/<slug>/v1/* lên backend).
// apiBase đọc từ <meta name="lc-api-base"> do trang render (per Host → per slug),
// hoặc truyền trực tiếp qua props (component có prop apiBase).
export interface ApiClient {
  apiBase: string;
  slug: string;
}

export function createApiClient(apiBase?: string): ApiClient {
  const base = apiBase ?? '';
  // Suy ra slug từ "/api/<slug>/v1/..." (không đoán tenant khi thiếu base)
  const slugMatch = base.match(/^\/api\/([a-z0-9-]+)\/v1/);
  const slug = slugMatch ? slugMatch[1] : '';
  return { apiBase: base, slug };
}

/// Base API của trang hiện tại do Astro render vào `<meta name="lc-api-base">`
/// (per Host → per slug). Islands đọc lúc chạy, không hard-code tenant.
function pageApiBase(): string {
  if (typeof document === 'undefined') return '';
  return document.querySelector('meta[name="lc-api-base"]')?.getAttribute('content') ?? '';
}

/// Client mặc định: resolve theo meta của trang (browser). Server/SSR không fetch.
function defaultClient(): ApiClient {
  return createApiClient(pageApiBase());
}

export interface SearchParams {
  q: string;
  type?: 'dry' | 'wet' | 'treat';
  life_stage?: 'kitten' | 'adult' | 'senior' | 'all';
  health_need?: string;
  limit?: number;
  offset?: number;
}

export interface ProductsParams {
  type?: 'dry' | 'wet' | 'treat';
  life_stage?: 'kitten' | 'adult' | 'senior' | 'all';
  health_need?: string;
  price?: string;
  limit?: number;
  offset?: number;
}

export interface FeedbackBody {
  message: string;
  product_name?: string;
}

function clientOf(client?: ApiClient): ApiClient {
  const c = client ?? defaultClient();
  // Live mode bắt buộc có base theo tenant (`/api/<slug>/v1`). Thiếu → fail closed,
  // tránh gọi `/v1/...` không tenant (404 hoặc lẫn tenant) khi SSR/meta rỗng.
  if (import.meta.env.PUBLIC_USE_MOCK === 'false' && !c.apiBase) {
    throw new Error('api: thiếu lc-api-base (Astro.locals.site chưa render slug)');
  }
  return c;
}

function restUrl(client: ApiClient, path: string): string {
  // apiBase đã kết thúc bằng `/v1` (vd `/api/<slug>/v1`) → path ở đây là bare
  // (`/search`, `/product?id=...`), KHÔNG thêm lại `/v1` (sẽ thành double /v1).
  return `${client.apiBase}${path}`;
}

/** Ném lỗi mang status + body khi response không OK (để UI hiện được lý do). */
async function ensureOk(res: Response): Promise<void> {
  if (res.ok) return;
  let body = '';
  try {
    body = await res.text();
  } catch {
    body = '';
  }
  throw new Error(`API ${res.status}${body ? `: ${body}` : ''}`);
}

export async function fetchSearch(
  params: SearchParams,
  client?: ApiClient,
) {
  const c = clientOf(client);
  if (import.meta.env.PUBLIC_USE_MOCK !== 'false') {
    const q = params.q.toLowerCase();
    const items = products
      .filter((p) => p.name.toLowerCase().includes(q))
      .map((p) => ({ ...p, score: 0.9 }));
    return {
      items,
      total: items.length,
      limit: params.limit || 20,
      offset: params.offset || 0,
    };
  }

  const query = new URLSearchParams();
  query.set('q', params.q);
  if (params.type) query.set('type', params.type);
  if (params.life_stage) query.set('life_stage', params.life_stage);
  if (params.health_need) query.set('health_need', params.health_need);
  if (params.limit) query.set('limit', String(params.limit));
  if (params.offset) query.set('offset', String(params.offset));

  const res = await fetch(restUrl(c, `/search?${query.toString()}`));
  await ensureOk(res);
  return res.json();
}

/**
 * Toàn bộ thông số bộ lọc (nhóm + options) lấy từ API.
 * Mock layer trả cùng shape với REST để khi integrate chỉ đổi USE_MOCK.
 */
export async function fetchFilters(client?: ApiClient): Promise<FilterCategory[]> {
  const c = clientOf(client);
  if (import.meta.env.PUBLIC_USE_MOCK !== 'false') {
    // clone để component không mutate dữ liệu mock
    return filterMocks.map((c) => ({ ...c, options: c.options.map((o) => ({ ...o })) }));
  }

  const res = await fetch(restUrl(c, '/filters'));
  await ensureOk(res);
  const data = await res.json();
  // REST có thể trả mảng trực tiếp hoặc { categories: [...] }
  return Array.isArray(data) ? data : (data?.categories ?? []);
}

export async function fetchProducts(
  params?: ProductsParams,
  client?: ApiClient,
) {
  const c = clientOf(client);
  if (import.meta.env.PUBLIC_USE_MOCK !== 'false') {
    let items = [...products];
    if (params?.type) items = items.filter((p) => p.product_type === params.type);
    if (params?.life_stage) items = items.filter((p) => p.life_stage === params.life_stage);
    if (params?.health_need) items = items.filter((p) => p.health_needs.includes(params.health_need!));
    return {
      items,
      total: items.length,
      limit: params?.limit || 20,
      offset: params?.offset || 0,
    };
  }

  const query = new URLSearchParams();
  if (params?.type) query.set('type', params.type);
  if (params?.life_stage) query.set('life_stage', params.life_stage);
  if (params?.health_need) query.set('health_need', params.health_need);
  if (params?.price) query.set('price', params.price);
  if (params?.limit) query.set('limit', String(params.limit));
  if (params?.offset) query.set('offset', String(params.offset));

  const res = await fetch(restUrl(c, `/products?${query.toString()}`));
  await ensureOk(res);
  return res.json();
}

export async function fetchProduct(id: string, client?: ApiClient) {
  const c = clientOf(client);
  if (import.meta.env.PUBLIC_USE_MOCK !== 'false') {
    const product = products.find((p) => p.id === id) || products[0];
    return {
      ...product,
      similar_products: products.filter((p) => p.id !== product.id).slice(0, 2),
    };
  }

  // Không dùng path params (docs/architecture.md §4.1): id đi trong query.
  const qs = new URLSearchParams({ id });
  const res = await fetch(restUrl(c, `/product?${qs.toString()}`));
  await ensureOk(res);
  return res.json();
}

export async function submitFeedback(body: FeedbackBody, client?: ApiClient) {
  const c = clientOf(client);
  if (import.meta.env.PUBLIC_USE_MOCK !== 'false') {
    return {
      id: `fb_${Date.now()}`,
      message: body.message,
      product_name: body.product_name || null,
      created_at: new Date().toISOString(),
    };
  }

  const res = await fetch(restUrl(c, '/feedback'), {
    method: 'POST',
    headers: {
      'Content-Type': 'application/json',
    },
    body: JSON.stringify(body),
  });
  await ensureOk(res);
  return res.json();
}

/* ========== Compare API ========== */

export interface CompareItem {
  id: string;
  name: string;
  image_url: string;
  price: string;
  product_type: 'dry' | 'wet' | 'treat';
  life_stage: 'kitten' | 'adult' | 'senior' | 'all';
  health_needs: string[];
  nutrition: {
    protein: number;
    fat: number;
    fiber: number;
    moisture: number;
    calcium: number;
    phosphorus: number;
  };
}

export async function fetchCompare(ids: string[], client?: ApiClient): Promise<CompareItem[]> {
  const c = clientOf(client);
  if (import.meta.env.PUBLIC_USE_MOCK !== 'false') {
    return ids.map((id) => compareProducts.find((p) => p.id === id)).filter(Boolean);
  }

  // Rỗng → [] luôn, không gọi API (backend check() cũng chặn).
  if (ids.length === 0) return [];

  // Một tham số `ids=1,2,3` (docs/architecture.md §4.1), không lặp `ids=`.
  // URLSearchParams encode dấu phẩy thành %2C — backend decode lại thành ','.
  const qs = new URLSearchParams({ ids: ids.join(',') });
  const res = await fetch(restUrl(c, `/compare?${qs.toString()}`));
  await ensureOk(res);
  return res.json();
}

// So sánh là client-side (Svelte store + localStorage, PRD §8):
// không có endpoint /compare/add hay DELETE /compare/{id} trên server.
