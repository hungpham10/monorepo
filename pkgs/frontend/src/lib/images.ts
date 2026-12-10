//! Chuẩn hoá URL ảnh về same-origin (F3.3): component KHÔNG BAO GIỜ tự ghép
//! S3 URL. Ảnh sản phẩm đi qua edge filemap `/img/<key>`; asset công khai
//! (`/images/...`) và URL tuyệt đối (CDN/data) giữ nguyên.

export function imageUrl(src: string | null | undefined): string {
  if (!src) return '';
  // URL tuyệt đối hoặc data URI: dùng nguyên (không phải S3 do ta ghép).
  if (/^(https?:)?\/\//i.test(src) || src.startsWith('data:')) return src;
  // Đường dẫn same-origin (/img/..., /images/...) giữ nguyên.
  if (src.startsWith('/')) return src;
  // Bare key (vd "products/a.webp") → qua filemap edge.
  return `/img/${src}`;
}
