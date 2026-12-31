import { products, filters } from './mocks';
import { graphqlUrl } from './api';

import { isDemoMode } from './demoSnapshot';
import { parsePriceValue } from './filterLogic';
import type { FilterCategory } from './filterTypes';
import type { Product } from './mocks/products';

// GraphQL chỉ phục vụ Astro SSR → gọi thẳng backend trong cùng image (bỏ qua nginx).
// BASE_URL là base-only (không chứa slug); slug suy ra từ Astro.locals.site lúc SSR.
// Đọc `process.env` (env runtime của tiến trình Node), KHÔNG dùng `import.meta.env`
// — Vite thay giá trị lúc build nên đổi env trong image sẽ không có tác dụng.
const runtimeEnv = (
  globalThis as { process?: { env?: Record<string, string | undefined> } }
).process?.env;
export const GRAPHQL_BASE =
  runtimeEnv?.INTERNAL_GRAPHQL_URL ?? 'http://127.0.0.1:80';
// PUBLIC_USE_MOCK='true' bật nhánh mock (test/offline); mặc định live.
// Image production build với 'false' (và dev mặc định live) → nhánh mock bị
// loại hoặc không chạy; UI gọi API/GraphQL trực tiếp.
const USE_MOCK = isDemoMode();

export interface GraphQLContext {
  slug: string;
  /**
   * Host công khai của request (vd `localhost`, `petverse.vn`). nginx resolve
   * tenant từ `Host`, nên SSR phải gọi đúng host tenant; thiếu thì dùng base
   * nội bộ `127.0.0.1` và nginx trả "Tenant resolution failed" (502).
   */
  host?: string;
}

export async function graphqlFetch(
  query: string,
  variables?: Record<string, any>,
  ctx?: GraphQLContext,
) {
  if (USE_MOCK) {
    // Demo snapshot (`demo/snapshot.json`) is the mock source when present;
    // TS mocks in `lib/mocks/` stay as fallback (tests, missing file).
    const { serverSnapshot } = await import('./demoSnapshot.server');
    const snap = serverSnapshot();
    const all = snap?.products ?? products;
    const nav = snap?.navigation ?? [
      { label: 'Trang chủ', url: '/' },
      { label: 'Mèo', url: '/category/meo' },
      { label: 'Chó', url: '/category/cho' },
      { label: 'Kiến thức', url: '/kiến-thức' },
      { label: 'Lazy Cat', url: '/lazy-cat' },
    ];
    const siteInfo = snap
      ? { copyright: snap.site_info.copyright, announcement: snap.site_info.announcement }
      : {
          copyright: '© 2026 LazyCatPetverse. All rights reserved.',
          announcement:
            '*Mọi thông tin trên website mang tính chất tham khảo dinh dưỡng và không thay thế cho chẩn đoán hay chỉ định từ bác sĩ thú y.',
        };

    if (query.includes('LayoutData') || query.includes('navigation') || query.includes('siteInfo')) {
      const data: Record<string, any> = {};
      if (query.includes('navigation')) data.navigation = nav;
      if (query.includes('siteInfo')) data.siteInfo = siteInfo;
      return { data };
    }

    // Filters-only query (SSR catalog): map camelCase như live GraphQL.
    if (query.includes('filters') && !query.includes('products')) {
      const cats = snap?.filters ?? filters;
      return {
        data: {
          filters: cats.map((c) => ({
            category: c.category,
            title: c.title ?? null,
            param: c.param ?? null,
            control: c.control ?? null,
            options: c.options.map((o) => ({
              label: o.label,
              value: o.value,
              imageUrl: o.image_url ?? null,
              min: o.min ?? null,
              max: o.max ?? null,
              bg: o.bg ?? null,
              fg: o.fg ?? null,
            })),
          })),
        },
      };
    }

    const applyMockFilter = (items: Product[]) => {
      const f = (variables?.filter ?? {}) as Record<string, unknown>;
      const list = (k: string) =>
        (Array.isArray(f[k]) ? (f[k] as string[]) : []).filter(Boolean);
      return items.filter((prod) => {
        const types = list('type');
        if (types.length && !types.includes(prod.product_type)) return false;
        const stages = list('life_stage');
        if (stages.length && !stages.includes(prod.life_stage)) return false;
        const healths = list('health_need');
        if (healths.length && !healths.some((h) => (prod.health_needs ?? []).includes(h))) return false;
        const species = list('species');
        if (species.length && !species.some((v) => v === prod.species || prod.species === 'all')) return false;
        const brands = list('brand');
        if (brands.length && !brands.includes(prod.brand)) return false;
        const min = f.price_min as number | undefined;
        const max = f.price_max as number | undefined;
        if (min != null || max != null) {
          const v = parsePriceValue(prod.price);
          if (v == null || v < (min ?? 0) || (max != null && v >= max)) return false;
        }
        return true;
      });
    };
    const summary = (prod: Product) => ({
      id: prod.id,
      name: prod.name,
      imageUrl: prod.image_url,
      price: prod.price,
      proteinPct: prod.protein_pct ?? null,
      carbPct: prod.carb_pct ?? null,
      brand: prod.brand,
      productType: prod.product_type,
      lifeStage: prod.life_stage,
      species: prod.species ?? null,
      healthNeeds: prod.health_needs,
    });

    // Search query (SSR): token match như demo filter + facet filter.
    if (query.includes('search(')) {
      const limit = Number(variables?.limit ?? 20);
      const offset = Number(variables?.offset ?? 0);
      const tokens = String(variables?.q ?? '').toLowerCase().split(/\s+/).filter(Boolean);
      let matched = applyMockFilter(all);
      if (tokens.length) {
        matched = matched.filter((prod) => {
          const hay = `${prod.name} ${prod.brand} ${(prod.health_needs ?? []).join(' ')} ${prod.description ?? ''}`.toLowerCase();
          return tokens.every((t) => hay.includes(t));
        });
      }
      return {
        data: {
          search: {
            items: matched.slice(offset, offset + limit).map(summary),
            total: matched.length,
            limit,
            offset,
          },
        },
      };
    }

    if (query.includes('HomePage') || query.includes('products')) {
      const limit = Number(variables?.limit ?? 20);
      const offset = Number(variables?.offset ?? 0);
      const filtered = applyMockFilter(all);
      return {
        data: {
          products: {
            items: filtered.slice(offset, offset + limit).map((p) => ({
              id: p.id,
              name: p.name,
              imageUrl: p.image_url,
              price: p.price,
              proteinPct: p.protein_pct,
              carbPct: p.carb_pct,
              brand: p.brand,
              productType: p.product_type,
              lifeStage: p.life_stage,
              healthNeeds: p.health_needs,
            })),
            total: filtered.length,
            limit,
            offset,
          },
          filters: snap?.filters ?? filters,
        },
      };
    }

    if (query.includes('ProductPage') || query.includes('product')) {
      const product = all.find((p) => p.id === variables?.id) ?? all[0];
      return {
        data: {
          product: {
            id: product.id,
            name: product.name,
            description: product.description,
            imageUrl: product.image_url,
            price: product.price,
            proteinPct: product.protein_pct,
            carbPct: product.carb_pct,
            brand: product.brand,
            productType: product.product_type,
            lifeStage: product.life_stage,
            healthNeeds: product.health_needs,
            nutrition: product.nutrition ?? null,
            similarProducts: all
              .filter((p) => p.id !== product.id)
              .slice(0, 2)
              .map((p) => ({
                id: p.id,
                name: p.name,
                price: p.price,
                imageUrl: p.image_url,
              })),
          },
        },
      };
    }

    // Mock response cho so sánh sản phẩm
    if (query.includes('Comparison') || query.includes('comparison')) {
      return {
        data: {
          comparison: {
            items: all.slice(0, 3).map((p) => ({
              product: {
                id: p.id,
                name: p.name,
                imageUrl: p.image_url,
                price: p.price,
                productType: p.product_type,
                lifeStage: p.life_stage,
                healthNeeds: p.health_needs,
              },
              nutrition: p.nutrition || {
                protein: p.protein_pct || 0,
                fat: 0,
                fiber: 0,
                moisture: 0,
                calcium: 0,
                phosphorus: 0,
              },
            })),
            updatedAt: new Date().toISOString(),
          },
        },
      };
    }

    // (So sánh là client-side — PRD §8: không có mutation compare trên server)
    return { data: {} };
  }

  if (!ctx?.slug) {
    // Không đoán tenant: slug phải đến từ Astro.locals.site (middleware Host).
    // Caller bọc try/catch và fallback về nội dung mặc định.
    throw new Error('graphqlFetch: thiếu ctx.slug (Astro.locals.site chưa được truyền)');
  }
  const slug = ctx.slug;
  const base = ctx.host
    ? GRAPHQL_BASE.replace(/^https?:\/\/[^/]+/, `http://${ctx.host}`)
    : GRAPHQL_BASE;
  const res = await fetch(`${base}${graphqlUrl(slug)}`, {
    method: 'POST',
    headers: {
      'Content-Type': 'application/json',
    },
    body: JSON.stringify({
      query,
      variables: variables || {},
    }),
  });

  return res.json();
}

/* ========== SSR helpers (Astro render qua GraphQL; CSR dùng REST ở lib/api) ========== */

export interface SsrFilterInput {
  type?: string[];
  life_stage?: string[];
  health_need?: string[];
  species?: string[];
  brand?: string[];
  price_min?: number;
  price_max?: number;
}

interface GqlSummary {
  id: string;
  name: string;
  imageUrl: string;
  price: string;
  brand: string;
  productType: string;
  lifeStage: string;
  species?: string | null;
  healthNeeds: string[];
  proteinPct?: number | null;
  carbPct?: number | null;
}

function summaryToProduct(s: GqlSummary): Product {
  return {
    id: s.id,
    name: s.name,
    image_url: s.imageUrl,
    price: s.price,
    brand: s.brand,
    product_type: s.productType as Product['product_type'],
    life_stage: s.lifeStage as Product['life_stage'],
    species: s.species ?? undefined,
    health_needs: s.healthNeeds ?? [],
    protein_pct: s.proteinPct ?? undefined,
    carb_pct: s.carbPct ?? undefined,
    description: '',
  };
}

const SUMMARY_FIELDS = `
  id name imageUrl price brand productType lifeStage species healthNeeds proteinPct carbPct
`;

export async function fetchSsrProducts(
  ctx: GraphQLContext,
  filter: SsrFilterInput = {},
  limit = 50,
  offset = 0,
): Promise<{ items: Product[]; total: number }> {
  const query = `
    query SsrProducts($filter: ProductFilterInput, $limit: Int, $offset: Int) {
      products(filter: $filter, limit: $limit, offset: $offset) {
        items { ${SUMMARY_FIELDS} }
        total limit offset
      }
    }`;
  const res = await graphqlFetch(query, { filter, limit, offset }, ctx);
  const conn = res?.data?.products;
  return {
    items: (conn?.items ?? []).map(summaryToProduct),
    total: conn?.total ?? 0,
  };
}

export async function fetchSsrSearch(
  ctx: GraphQLContext,
  q: string,
  filter: SsrFilterInput = {},
  limit = 50,
  offset = 0,
): Promise<{ items: Product[]; total: number }> {
  const query = `
    query SsrSearch($q: String!, $filter: ProductFilterInput, $limit: Int, $offset: Int) {
      search(q: $q, filter: $filter, limit: $limit, offset: $offset) {
        items { ${SUMMARY_FIELDS} }
        total limit offset
      }
    }`;
  const res = await graphqlFetch(query, { q, filter, limit, offset }, ctx);
  const conn = res?.data?.search;
  return {
    items: (conn?.items ?? []).map(summaryToProduct),
    total: conn?.total ?? 0,
  };
}

export async function fetchSsrProduct(
  ctx: GraphQLContext,
  id: string,
): Promise<Product | null> {
  const query = `
    query SsrProduct($id: ID!) {
      product(id: $id) {
        id name description ingredients highlights warnings
        imageUrl price brand productType lifeStage species healthNeeds proteinPct carbPct
        nutrition { protein fat fiber moisture calcium phosphorus carb }
      }
    }`;
  const res = await graphqlFetch(query, { id }, ctx);
  const p = res?.data?.product;
  if (!p) return null;
  return {
    ...summaryToProduct(p),
    description: p.description ?? '',
    ingredients: p.ingredients ?? undefined,
    highlights: p.highlights ?? undefined,
    warnings: p.warnings ?? undefined,
    nutrition: p.nutrition ?? undefined,
  };
}

export async function fetchSsrFilters(
  ctx: GraphQLContext,
): Promise<FilterCategory[]> {
  const query = `
    query SsrFilters {
      filters {
        category title param control
        options { label value imageUrl min max bg fg }
      }
    }`;
  const res = await graphqlFetch(query, undefined, ctx);
  const cats = res?.data?.filters ?? [];
  return cats.map((c: any) => ({
    category: c.category,
    title: c.title ?? undefined,
    param: c.param ?? undefined,
    control: c.control ?? undefined,
    options: (c.options ?? []).map((o: any) => ({
      label: o.label,
      value: o.value,
      image_url: o.imageUrl ?? undefined,
      min: o.min ?? undefined,
      max: o.max ?? undefined,
      bg: o.bg ?? undefined,
      fg: o.fg ?? undefined,
    })),
  }));
}
