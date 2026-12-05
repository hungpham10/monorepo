import { products, filters } from './mocks';

// GraphQL chỉ phục vụ Astro SSR → gọi thẳng backend trong cùng image (bỏ qua nginx).
// BASE_URL là base-only (không chứa slug); slug suy ra từ Astro.locals.site lúc SSR.
// Đọc `process.env` (env runtime của tiến trình Node), KHÔNG dùng `import.meta.env`
// — Vite thay giá trị lúc build nên đổi env trong image sẽ không có tác dụng.
const runtimeEnv = (
  globalThis as { process?: { env?: Record<string, string | undefined> } }
).process?.env;
export const GRAPHQL_BASE =
  runtimeEnv?.INTERNAL_GRAPHQL_URL ?? 'http://127.0.0.1:3000';
// PUBLIC_USE_MOCK là env public → Vite/substitution tại build; image build với
// PUBLIC_USE_MOCK=false nên nhánh mock bị loại khỏi bundle (dead-code elimination).
const USE_MOCK = import.meta.env.PUBLIC_USE_MOCK !== 'false';

export interface GraphQLContext {
  slug: string;
}

export async function graphqlFetch(
  query: string,
  variables?: Record<string, any>,
  ctx?: GraphQLContext,
) {
  if (USE_MOCK) {
    // Mock response cho layout động
    if (query.includes('LayoutData') || query.includes('navigation') || query.includes('siteInfo')) {
      if (query.includes('navigation') && !query.includes('siteInfo')) {
        return {
          data: {
            navigation: [
              { label: 'Trang chủ', url: '/' },
              { label: 'Mèo', url: '/category/meo' },
              { label: 'Chó', url: '/category/cho' },
              { label: 'Kiến thức', url: '/kiến-thức' },
              { label: 'Lazy Cat', url: '/lazy-cat' },
            ],
          },
        };
      }
      if (query.includes('siteInfo') && !query.includes('navigation')) {
        return {
          data: {
            siteInfo: {
              copyright: '© 2026 LazyCatPetverse. All rights reserved.',
              announcement:
                '*Mọi thông tin trên website mang tính chất tham khảo dinh dưỡng và không thay thế cho chẩn đoán hay chỉ định từ bác sĩ thú y.',
            },
          },
        };
      }
      if (query.includes('navigation') && query.includes('siteInfo')) {
        return {
          data: {
            navigation: [
              { label: 'Trang chủ', url: '/' },
              { label: 'Mèo', url: '/category/meo' },
              { label: 'Chó', url: '/category/cho' },
              { label: 'Kiến thức', url: '/kiến-thức' },
              { label: 'Lazy Cat', url: '/lazy-cat' },
            ],
            siteInfo: {
              copyright: '© 2026 LazyCatPetverse. All rights reserved.',
              announcement:
                '*Mọi thông tin trên website mang tính chất tham khảo dinh dưỡng và không thay thế cho chẩn đoán hay chỉ định từ bác sĩ thú y.',
            },
          },
        };
      }
    }

    // Mock response đơn giản cho các query Astro dùng trong giai đoạn này
    if (query.includes('HomePage') || query.includes('products')) {
      return {
        data: {
          products: {
            nodes: products.slice(0, 20).map((p) => ({
              id: p.id,
              name: p.name,
              imageUrl: p.image_url,
              price: p.price,
              proteinPct: p.protein_pct,
              carbPct: p.carb_pct,
            })),
            pageInfo: {
              hasNextPage: false,
              endCursor: null,
            },
          },
          filters: [
            {
              category: 'Loại thức ăn',
              options: filters.find((f) => f.category === 'product_type')?.options || [],
            },
            {
              category: 'Độ tuổi',
              options: filters.find((f) => f.category === 'life_stage')?.options || [],
            },
            {
              category: 'Nhu cầu sức khỏe',
              options: filters.find((f) => f.category === 'health_need')?.options || [],
            },
            {
              category: 'Giá',
              options: filters.find((f) => f.category === 'price')?.options || [],
            },
            {
              category: 'Thương hiệu',
              options: filters.find((f) => f.category === 'brand')?.options || [],
            },
          ],
        },
      };
    }

    if (query.includes('ProductPage') || query.includes('product')) {
      const product = products[0];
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
            productType: product.product_type,
            lifeStage: product.life_stage,
            healthNeeds: product.health_needs,
            similarProducts: products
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
            items: products.slice(0, 3).map((p) => ({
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
  const res = await fetch(`${GRAPHQL_BASE}/api/${slug}/graphql`, {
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
