import { graphqlFetch } from './graphql';
import type { SiteConfig } from '../env.d.ts';

export interface SiteNavItem {
  label: string;
  url: string;
}

/** Figma footer/header menu when the tenant has no navigation rows yet. */
export const DEFAULT_NAVIGATION: SiteNavItem[] = [
  { label: 'Trang chủ', url: '/' },
  { label: 'Mèo', url: '/category/meo' },
  { label: 'Chó', url: '/category/cho' },
  { label: 'Kiến thức', url: '/kiến-thức' },
  { label: 'Lazy Cat', url: '/lazy-cat' },
];

/**
 * Navigation dùng chung cho header + footer. Tenant chưa có tab `site`
 * (GraphQL trả rỗng/lỗi) → giữ danh sách Figma để menu không biến mất.
 */
export async function loadNavigation(
  site: SiteConfig | null,
  ssrHost: string,
): Promise<SiteNavItem[]> {
  if (!site) return DEFAULT_NAVIGATION;
  try {
    const query = `
      query Navigation {
        navigation {
          label
          url
        }
      }
    `;
    const res = await graphqlFetch(query, undefined, { slug: site.slug, host: ssrHost });
    const items = res?.data?.navigation;
    if (Array.isArray(items) && items.length > 0) return items;
  } catch {
    // fall through to the Figma defaults
  }
  return DEFAULT_NAVIGATION;
}
