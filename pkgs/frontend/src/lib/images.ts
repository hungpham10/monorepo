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

export interface CdnImageOptions {
  width?: number | string | null;
  height?: number | string | null;
  /** Ảnh mặc định đi qua wsrv.nl với output=webp. */
  format?: string;
  quality?: number;
}

const DEFAULT_PROXY_BASE = 'https://wsrv.nl/';
const DEFAULT_QUALITY = 80;

function envValue(key: string): string | undefined {
  const env = (import.meta as { env?: Record<string, string | undefined> }).env;
  const fromMeta = env?.[key];
  if (fromMeta !== undefined) return fromMeta;
  // Vitest's `vi.stubEnv` writes process.env even when the key is not mirrored
  // into import.meta.env; browsers have no `process`, hence the guard.
  if (typeof process !== 'undefined' && process.env) return process.env[key];
  return undefined;
}

function bypassPrefixes(): string[] {
  // `/img/` là same-origin edge filemap (backend/S3) — proxy ngoài không truy
  // cập được host nội bộ, nên mặc định trả nguyên URL.
  const defaults = ['/img/'];
  const configured = (envValue('PUBLIC_IMAGE_PROXY_BYPASS_PREFIXES') ?? '')
    .split(',')
    .map((prefix) => prefix.trim())
    .filter(Boolean);
  return [...defaults, ...configured];
}

/**
 * Dựng URL hiển thị ảnh qua proxy/CDN ảnh (mặc định wsrv.nl: resize, format,
 * quality tại CDN thay vì nén ở origin). Trả nguyên `src` khi:
 * - `src` rỗng hoặc là data URI;
 * - `src` là SVG và không yêu cầu format khác (`format: 'png'` / `'webp'`…);
 * - `PUBLIC_IMAGE_PROXY=none`;
 * - đường dẫn khớp prefix trong `PUBLIC_IMAGE_PROXY_BYPASS_PREFIXES`
 *   (dùng cho ảnh protected / cần cookie, không được gửi qua CDN công cộng);
 * - không có origin để absolute hoá `src` tương đối.
 */
export function cdnImage(
  src: string | null | undefined,
  origin: string,
  options: CdnImageOptions = {},
): string {
  if (!src) return '';
  const raw = src.trim();
  if (!raw) return '';
  if (raw.toLowerCase().startsWith('data:')) return raw;
  if ((envValue('PUBLIC_IMAGE_PROXY') ?? '').trim().toLowerCase() === 'none') return raw;

  const pathPart = raw.split(/[?#]/, 1)[0] ?? raw;
  for (const prefix of bypassPrefixes()) {
    if (raw.startsWith(prefix) || pathPart.startsWith(prefix)) return raw;
  }

  const requestedFormat = options.format?.trim().toLowerCase();
  if (pathPart.toLowerCase().endsWith('.svg') && (!requestedFormat || requestedFormat === 'svg')) {
    return raw;
  }

  let absolute: string;
  if (/^https?:\/\//i.test(raw)) {
    absolute = raw;
  } else if (raw.startsWith('//')) {
    absolute = origin ? `${origin.replace(/\/$/, '')}${raw}` : '';
  } else if (origin && (raw.startsWith('/') || pathPart === raw)) {
    try {
      absolute = new URL(raw, origin).href;
    } catch {
      return raw;
    }
  } else {
    return raw;
  }
  if (!absolute) return raw;

  const base = (envValue('PUBLIC_IMAGE_PROXY_BASE')?.trim() || DEFAULT_PROXY_BASE).replace(/\/+$/, '');
  const format = requestedFormat || 'webp';
  const quality = options.quality ?? DEFAULT_QUALITY;
  const params: string[] = [`url=${encodeURIComponent(absolute)}`];
  if (options.width !== undefined && options.width !== null && `${options.width}` !== '') {
    params.push(`w=${encodeURIComponent(String(options.width))}`);
  }
  if (options.height !== undefined && options.height !== null && `${options.height}` !== '') {
    params.push(`h=${encodeURIComponent(String(options.height))}`);
  }
  params.push(`output=${encodeURIComponent(format)}`);
  params.push(`q=${encodeURIComponent(String(quality))}`);
  return `${base}/?${params.join('&')}`;
}
