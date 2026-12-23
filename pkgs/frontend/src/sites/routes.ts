//! Ánh xạ URL công khai → route nội bộ theo tenant.
//!
//! Page của mỗi tenant nằm trong `src/pages/<slug>/` (home là `<slug>/home.astro`).
//! URL phía client vẫn giữ dạng phẳng (`/`, `/gia-vang`, `/search`):
//! middleware rewrite sang `/<slug><path>`, nên `Astro.originPathname` mới là
//! đường dẫn công khai (dùng cho canonical/breadcrumb).

/** Route dùng chung cho mọi tenant (không rewrite). */
const SHARED_PATHS = new Set(['/404', '/sitemap.xml', '/robots.txt']);

/** Prefix tài nguyên do Astro/Vite và thư mục `public/` phục vụ (`/src`,
 *  `/node_modules` chỉ xuất hiện ở dev server). */
const ASSET_PREFIXES = [
  '/_astro/',
  '/_image',
  '/@',
  '/_',
  '/src/',
  '/node_modules/',
  '/images/',
  '/favicon.svg',
  '/logo.svg',
];

/** Đuôi file tĩnh trong `public/` (slug bài viết có thể chứa dấu chấm). */
const ASSET_EXTENSION =
  /\.(svg|png|jpe?g|webp|avif|ico|gif|css|js|mjs|map|json|xml|txt|woff2?|ttf|otf)$/i;

/**
 * Đường dẫn tĩnh/asset (có phần mở rộng file) hoặc route dùng chung: không
 * rewrite sang folder tenant.
 */
export function isSharedPath(pathname: string): boolean {
  if (SHARED_PATHS.has(pathname)) return true;
  if (ASSET_PREFIXES.some((prefix) => pathname.startsWith(prefix))) return true;
  return ASSET_EXTENSION.test(pathname);
}

/** Path nội bộ của tenant: `/` → `/<slug>/home`, còn lại `/<slug><path>`. */
export function tenantInternalPath(pathname: string, slug: string, search = ''): string {
  const path = pathname === '' || pathname === '/' ? '/home' : pathname;
  return `/${slug}${path}${search}`;
}

/**
 * URL nội bộ bị gọi trực tiếp (`/petverse/home`) → 404, tránh trùng nội dung
 * với URL công khai.
 */
export function isDirectTenantPath(pathname: string, slugs: readonly string[]): boolean {
  const first = pathname.split('/')[1] ?? '';
  return slugs.includes(first);
}
