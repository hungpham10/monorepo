import { products, filters } from './mocks';
import { graphqlUrl } from './api';

import { isDemoMode } from './demoSnapshot';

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

    if (query.includes('HomePage') || query.includes('products')) {
      const limit = Number(variables?.limit ?? 20);
      const offset = Number(variables?.offset ?? 0);
      return {
        data: {
          products: {
            items: all.slice(offset, offset + limit).map((p) => ({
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
            total: all.length,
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
