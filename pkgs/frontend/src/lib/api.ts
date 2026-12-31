import { products, filters as filterMocks, compareProducts } from './mocks';
import type { FilterCategory } from './filterTypes';
import { clientSnapshot, isDemoMode } from './demoSnapshot';
import type { Product } from './mocks/products';
import { matchesPrice, priceRangeFor } from './filterLogic';
import { paramForCategory, isPriceCategory } from './filterTypes';

// Demo snapshot (`demo/snapshot.json`) là fixture/mock cho test và mock
// tường minh; app mặc định live gọi REST/GraphQL trực tiếp. TS mocks fallback
// khi không có snapshot (unit/offline).
function demoProducts(): Product[] {
  return clientSnapshot()?.products ?? products;
}
function demoFilters(): FilterCategory[] {
  return clientSnapshot()?.filters ?? filterMocks;
}

// Browser islands gọi REST same-origin (nginx proxy /api/<slug>/<version>/* lên backend).
// apiBase đọc từ <meta name="lc-api-base"> do trang render (per Host → per slug),
// hoặc truyền trực tiếp qua props (component có prop apiBase).
//
// Versioning (docs/architecture.md §4): path `/api/<slug>/<version>/<feature>`;
// version là major-only và là hằng compile-time phía backend — FE chỉ phản chiếu qua
// PUBLIC_API_VERSION (mặc định 'v1'), KHÔNG tự suy đoán từ response.
export const API_VERSION: string = import.meta.env.PUBLIC_API_VERSION ?? 'v1';

/** Base API của một tenant: `/api/<slug>/<version>` (không trailing slash). */
export function tenantApiBase(slug: string): string {
  return `/api/${slug}/${API_VERSION}`;
}

/** URL GraphQL của một tenant: `/api/<slug>/<version>/graphql`. */
export function graphqlUrl(slug: string): string {
  return `${tenantApiBase(slug)}/graphql`;
}

export interface ApiClient {
  apiBase: string;
  slug: string;
}

export function createApiClient(apiBase?: string): ApiClient {
  const base = apiBase ?? '';
  // Suy ra slug từ "/api/<slug>/<version>/..." (không đoán tenant khi thiếu base)
  const slugMatch = base.match(/^\/api\/([a-z0-9-]+)\/v\d+/);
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

// Nhiều giá trị cho type/life_stage/health_need/species/brand: mảng hoặc
// chuỗi "a,b" — OR giữa các giá trị (docs/09 §9.1). Giá đi bằng số VND.
export interface SearchParams {
  [key: string]: unknown;
  q: string;
  type?: string | string[];
  life_stage?: string | string[];
  health_need?: string | string[];
  species?: string | string[];
  brand?: string | string[];
  price_min?: number;
  price_max?: number;
  limit?: number;
  offset?: number;
}

export interface ProductsParams {
  [key: string]: unknown;
  type?: string | string[];
  life_stage?: string | string[];
  health_need?: string | string[];
  species?: string | string[];
  brand?: string | string[];
  price_min?: number;
  price_max?: number;
  limit?: number;
  offset?: number;
}

/** Chuẩn hoá param (string | string[] | "a,b") → danh sách giá trị. */
function asList(v: string | string[] | undefined): string[] {
  if (!v) return [];
  const arr = Array.isArray(v) ? v : v.split(',');
  return arr.map((s) => s.trim()).filter(Boolean);
}

/** Product field từng category (contract dữ liệu demo, không phải param map). */
function productValuesFor(p: Product, category: string): string[] {
  switch (category) {
    case 'product_type': return [p.product_type];
    case 'life_stage': return [p.life_stage];
    case 'species': return [p.species];
    case 'health_need': return p.health_needs ?? [];
    case 'brand': return [p.brand];
    default: return [];
  }
}

/**
 * Lọc demo snapshot generic theo catalog (`demoFilters()`): param lấy từ
 * `cat.param`, category giá qua `min`/`max` của option (hoặc price_min/max
 * số). AND giữa category, OR trong cùng category.
 */
export function filterDemoProducts(
  items: Product[],
  params: SearchParams | ProductsParams,
  tokens: string[] = [],
  cats: FilterCategory[] = demoFilters(),
): Product[] {
  const rec = params as Record<string, unknown>;
  return items.filter((p) => {
    if (tokens.length) {
      const hay = `${p.name} ${p.brand} ${(p.health_needs ?? []).join(' ')} ${p.description ?? ''}`.toLowerCase();
      if (!tokens.every((tok) => hay.includes(tok))) return false;
    }
    for (const cat of cats) {
      const param = paramForCategory(cat);
      if (isPriceCategory(cat)) {
        const bucket = asList(rec[param] as string | string[] | undefined)[0];
        const range = bucket
          ? priceRangeFor(bucket, cats)
          : rec.price_min != null || rec.price_max != null
            ? { min: Number(rec.price_min ?? 0), max: rec.price_max as number | undefined }
            : undefined;
        if (range && !matchesPrice(p.price, range)) return false;
        continue;
      }
      const wanted = asList(rec[param] as string | string[] | undefined);
      if (!wanted.length) continue;
      const have = productValuesFor(p, cat.category);
      const ok = cat.category === 'species'
        ? wanted.some((w) => have.includes(w) || have.includes('all'))
        : wanted.some((w) => have.includes(w));
      if (!ok) return false;
    }
    return true;
  });
}

/** Serialize mọi param lọc generic (`cat.param`) thành query string mảng→"a,b". */
function setFilterQuery(query: URLSearchParams, params: Record<string, unknown>) {
  for (const [key, v] of Object.entries(params)) {
    if (v == null || key === 'q' || key === 'limit' || key === 'offset') continue;
    const vals = Array.isArray(v) ? v.map(String).filter(Boolean) : [String(v)];
    if (vals.length) query.set(key, vals.join(','));
  }
}

function pageOf<T>(items: T[], limit?: number, offset?: number): T[] {
  if (limit == null && offset == null) return items;
  const o = offset ?? 0;
  return limit == null ? items.slice(o) : items.slice(o, o + limit);
}

export interface FeedbackBody {
  message: string;
  product_name?: string;
}

function clientOf(client?: ApiClient): ApiClient {
  const c = client ?? defaultClient();
  // Live mode bắt buộc có base theo tenant (`/api/<slug>/<version>`). Thiếu → fail closed,
  // tránh gọi `/<version>/...` không tenant (404 hoặc lẫn tenant) khi SSR/meta rỗng.
  if (import.meta.env.PUBLIC_USE_MOCK === 'false' && !c.apiBase) {
    throw new Error('api: thiếu lc-api-base (Astro.locals.site chưa render slug)');
  }
  return c;
}

function restUrl(client: ApiClient, path: string): string {
  // apiBase đã kết thúc bằng `/<version>` (vd `/api/<slug>/v1`) → path ở đây là bare
  // (`/search`, `/product?id=...`), KHÔNG thêm lại version (sẽ thành double segment).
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
  const q = (params.q ?? '').trim();
  if (isDemoMode()) {
    const tokens = q.toLowerCase().split(/\s+/).filter(Boolean);
    const matched = filterDemoProducts(demoProducts(), params, tokens).map((p) => ({
      ...p,
      score: 0.9,
    }));
    return {
      items: pageOf(matched, params.limit, params.offset),
      total: matched.length,
      limit: params.limit || 20,
      offset: params.offset || 0,
    };
  }

  const query = new URLSearchParams();
  // Backend /search yêu cầu q không rỗng; khi không có query dùng /products
  // để liệt kê toàn bộ (vẫn áp filter/price/limit).
  if (q) query.set('q', q);
  setFilterQuery(query, params as Record<string, unknown>);
  if (params.limit) query.set('limit', String(params.limit));
  if (params.offset) query.set('offset', String(params.offset));

  const res = await fetch(restUrl(c, `${q ? '/search' : '/products'}?${query.toString()}`));
  await ensureOk(res);
  return res.json();
}

/**
 * Toàn bộ thông số bộ lọc (nhóm + options) lấy từ API.
 * Mock layer trả cùng shape với REST để khi integrate chỉ đổi USE_MOCK.
 */
export async function fetchFilters(client?: ApiClient): Promise<FilterCategory[]> {
  const c = clientOf(client);
  if (isDemoMode()) {
    // clone để component không mutate dữ liệu demo/mock
    return demoFilters().map((c) => ({ ...c, options: c.options.map((o) => ({ ...o })) }));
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
  if (isDemoMode()) {
    const matched = filterDemoProducts(demoProducts(), params ?? {});
    return {
      items: pageOf(matched, params?.limit, params?.offset),
      total: matched.length,
      limit: params?.limit || 20,
      offset: params?.offset || 0,
    };
  }

  const query = new URLSearchParams();
  if (params) setFilterQuery(query, params as Record<string, unknown>);
  if (params?.limit) query.set('limit', String(params.limit));
  if (params?.offset) query.set('offset', String(params.offset));

  const res = await fetch(restUrl(c, `/products?${query.toString()}`));
  await ensureOk(res);
  return res.json();
}

export async function fetchProduct(id: string, client?: ApiClient) {
  const c = clientOf(client);
  if (isDemoMode()) {
    const all = demoProducts();
    const product = all.find((p) => p.id === id);
    // CSR detail phân biệt "không tồn tại" với dữ liệu thật — không fallback bừa.
    if (!product) return null;
    return {
      ...product,
      similar_products: all.filter((p) => p.id !== product.id).slice(0, 2),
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
  if (isDemoMode()) {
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
  /** Backend chỉ trả sản phẩm có nutrition; sản phẩm thiếu số liệu vẫn được
   *  hiển thị (ô dinh dưỡng "—") thay vì bị loại khỏi bảng so sánh. */
  nutrition?: {
    protein: number;
    fat: number;
    fiber: number;
    moisture: number;
    calcium: number;
    phosphorus: number;
  };
}

function compareItemFromProduct(p: Product): CompareItem {
  return {
    id: p.id,
    name: p.name,
    image_url: p.image_url,
    price: p.price,
    product_type: p.product_type,
    life_stage: p.life_stage,
    health_needs: p.health_needs,
    nutrition: p.nutrition ?? undefined,
  };
}

export async function fetchCompare(ids: string[], client?: ApiClient): Promise<CompareItem[]> {
  const c = clientOf(client);
  if (isDemoMode()) {
    const snap = clientSnapshot();
    if (snap) {
      return ids.flatMap((id) => {
        const p = snap.products.find((x) => x.id === id);
        return p ? [compareItemFromProduct(p)] : [];
      });
    }
    return ids.map((id) => compareProducts.find((p) => p.id === id)).filter(Boolean) as CompareItem[];
  }

  // Rỗng → [] luôn, không gọi API (backend check() cũng chặn).
  if (ids.length === 0) return [];

  // Một tham số `ids=1,2,3` (docs/architecture.md §4.1), không lặp `ids=`.
  // URLSearchParams encode dấu phẩy thành %2C — backend decode lại thành ','.
  const qs = new URLSearchParams({ ids: ids.join(',') });
  const res = await fetch(restUrl(c, `/compare?${qs.toString()}`));
  await ensureOk(res);
  const payload = await res.json();
  if (!Array.isArray(payload)) return payload as CompareItem[];

  const byId = new Map<string, CompareItem>(
    payload.map((item: CompareItem) => [item.id, item]),
  );
  const missing = ids.filter((id) => !byId.has(id));
  if (missing.length > 0) {
    const products = await Promise.all(
      missing.map((id) => fetchProduct(id, client).catch(() => null)),
    );
    for (const p of products) {
      if (p) byId.set(p.id, compareItemFromProduct(p));
    }
  }
  return ids.map((id) => byId.get(id)).filter((item): item is CompareItem => Boolean(item));
}

// So sánh là client-side (Svelte store + localStorage, PRD §8):
// không có endpoint /compare/add hay DELETE /compare/{id} trên server.
