import type { FilterCategory } from './mocks/filters';
import { homeChipLabels } from './homeChips';

/** Gom các giá trị filter đã chọn theo từng category (vd: product_type → ['dry']). */
export function selectedByCategory(
  selected: string[],
  cats: FilterCategory[] = [],
): Record<string, string[]> {
  const byCat: Record<string, string[]> = {};
  for (const cat of cats) {
    const vals = cat.options.map((o) => o.value).filter((v) => selected.includes(v));
    if (vals.length) byCat[cat.category] = vals;
  }
  return byCat;
}

/** Đổi value filter → nhãn hiển thị (vd: 'dry' → 'Hạt khô'). */
export function labelFor(value: string, cats: FilterCategory[] = []): string {
  for (const cat of cats) {
    const found = cat.options.find((o) => o.value === value);
    if (found) return found.label;
  }
  return homeChipLabels[value] ?? value;
}

/**
 * Chip lọc Figma (Lazy cat design system): nền/chữ theo từng value. Dùng chung
 * cho chip lọc đang chọn trên /search và chip loại/độ tuổi ở trang detail.
 */
export const CHIP_TONES: Record<string, { bg: string; fg: string }> = {
  dry: { bg: '#E8F0FE', fg: '#2456A6' },
  wet: { bg: '#FCE8D5', fg: '#9A4D16' },
  treat: { bg: '#F9E2E7', fg: '#A83252' },
  kitten: { bg: '#E4F2E8', fg: '#315D43' },
  adult: { bg: '#EDF3EE', fg: '#315D43' },
  senior: { bg: '#E8EDE7', fg: '#526357' },
  all: { bg: '#F0F3F0', fg: '#526357' },
  kidney: { bg: '#F0ECF8', fg: '#68518D' },
  urinary: { bg: '#E8F0FE', fg: '#2456A6' },
  weight: { bg: '#FBF0DF', fg: '#89652E' },
  hairball: { bg: '#F7EBEF', fg: '#92536A' },
  digestive: { bg: '#EAF3EF', fg: '#416B59' },
  skin: { bg: '#FCE8D5', fg: '#9A4D16' },
  neutered: { bg: '#F9E2E7', fg: '#A83252' },
};

/** Figma chỉ định nghĩa màu cho 3 nhóm trên; nhóm khác (giá, thương hiệu) giữ trung tính. */
export function chipTone(value: string | undefined): { bg: string; fg: string } {
  return (value && CHIP_TONES[value]) || { bg: '#F3F4F6', fg: '#2A4659' };
}

/**
 * Khoảng giá Figma là nhãn UI; API chỉ nhận `price_min`/`price_max` số (VND).
 * `max` hiểu là cận trên (demo lọc `min ≤ giá < max`).
 */
export const PRICE_RANGES: Record<string, { min: number; max?: number }> = {
  'lt-50k': { min: 0, max: 50000 },
  '50k-150k': { min: 50000, max: 150000 },
  '150k-350k': { min: 150000, max: 350000 },
  '350k-700k': { min: 350000, max: 700000 },
};

export function priceRangeFor(bucket: string): { min: number; max?: number } | undefined {
  return PRICE_RANGES[bucket];
}

/** Parse giá hiển thị ("~ 230.000đ/1kg", "230.000đ") → số VND đầu tiên. */
export function parsePriceValue(price: string): number | undefined {
  const m = price.match(/\d[\d.,]*/);
  if (!m) return undefined;
  const n = Number(m[0].replace(/[.,]$/, '').replace(/[.,]/g, ''));
  return Number.isFinite(n) ? n : undefined;
}

export function matchesPrice(
  price: string,
  range: { min: number; max?: number },
): boolean {
  const v = parsePriceValue(price);
  if (v === undefined) return false;
  return v >= range.min && (range.max === undefined || v < range.max);
}

/** Params đồng bộ URL (khớp `FilterQueryParams` trong stores/filterStore.ts). */
export interface SearchSelectionParams {
  q?: string;
  type?: string;
  life_stage?: string;
  health_need?: string;
  species?: string;
  brand?: string;
  price?: string;
}

/**
 * Gom ô tìm kiếm + các filter đã chọn thành query params cho trang /search:
 * nhiều giá trị nối bằng "," (OR), giá chỉ lấy một bucket (đơn chọn).
 */
export function paramsFromSelection(
  query: string,
  selected: string[],
  cats: FilterCategory[] = [],
): SearchSelectionParams {
  const params: SearchSelectionParams = {};
  if (query.trim()) params.q = query.trim();
  const byCat = selectedByCategory(selected, cats);
  if (byCat['product_type']?.length) params.type = byCat['product_type'].join(',');
  if (byCat['life_stage']?.length) params.life_stage = byCat['life_stage'].join(',');
  if (byCat['health_need']?.length) params.health_need = byCat['health_need'].join(',');
  if (byCat['species']?.length) params.species = byCat['species'].join(',');
  if (byCat['brand']?.length) params.brand = byCat['brand'].join(',');
  if (byCat['price']?.length) params.price = byCat['price'][0];
  return params;
}

/** Query params đọc từ URL (giống `FilterQueryParams` trong filterStore). */
export interface UrlFilterParams {
  type?: string;
  life_stage?: string;
  health_need?: string;
  species?: string;
  brand?: string;
  price?: string;
  q?: string;
}

/** URL key → category key trong `byCat` (`type` là `product_type`). */
const URL_TO_CAT: Record<string, string> = {
  type: 'product_type',
  life_stage: 'life_stage',
  health_need: 'health_need',
  species: 'species',
  brand: 'brand',
};

/**
 * Đổ giá trị từ URL (không có trong catalog) vào `byCat` để vẫn lọc đúng
 * server — tránh rơi về danh sách không lọc. Key chưa có trong URL catalog
 * vẫn được gửi; key đã có từ `selected` thì ưu tiên `selected`.
 */
export function mergeUrlFilters(
  byCat: Record<string, string[]>,
  urlParams: UrlFilterParams,
): Record<string, string[]> {
  for (const [urlKey, value] of Object.entries(urlParams)) {
    if (!value) continue;
    const catKey = URL_TO_CAT[urlKey];
    if (!catKey) continue;
    const urlValues = value.split(',').map((v) => v.trim()).filter(Boolean);
    if (!urlValues.length) continue;
    if (!byCat[catKey]?.length) {
      byCat[catKey] = urlValues;
    } else if (urlValues.some((v) => byCat[catKey].includes(v))) {
      // Cùng một URL tổ hợp (vd type=wet,treat): selected chỉ chứa value
      // catalog biết (wet); bổ sung value còn lại thay vì bỏ mất treat.
      byCat[catKey] = [...new Set([...byCat[catKey], ...urlValues])];
    }
  }
  return byCat;
}

/**
 * Danh sách giá trị nên hiển thị ở chip active: giá trị đã chọn từ catalog
 * trước, sau đó các param URL còn lại (kể cả giá trị chưa có trong từ vựng,
 * vd health_need=appetite khi catalog chỉ có kidney). Giá trị URL chưa có
 * vẫn hiện chip (nhãn = raw value) để người dùng thấy VÌ SAO kết quả rỗng
 * thay vì trông như "không có lọc nào".
 * Giá trị đã có trong `selected` không bị lặp; không ưu tiên URL hơn catalog.
 */
export function activeSelectionForDisplay(
  selected: string[],
  urlParams: UrlFilterParams,
  cats: FilterCategory[] = [],
): string[] {
  const out: string[] = [...selected];
  const seen = new Set(out);
  const byCat = selectedByCategory(selected, cats);
  // Chỉ lấy các param lọc (bỏ `q`), giữ key → category để biết URL value
  // có xung đột với lựa chọn từ catalog không.
  for (const [urlKey, value] of Object.entries(urlParams)) {
    if (!value) continue;
    const catKey = URL_TO_CAT[urlKey];
    if (!catKey) continue;
    const urlValues = value.split(',').map((v) => v.trim()).filter(Boolean);
    const chosen = byCat[catKey] ?? [];
    const compatible =
      chosen.length === 0 || urlValues.some((v) => chosen.includes(v));
    if (!compatible) continue;
    for (const t of urlValues) {
      if (!seen.has(t)) {
        out.push(t);
        seen.add(t);
      }
    }
  }
  return out;
}

/** URL trang tìm kiếm từ ô search + filter đã chọn (`/search?type=wet,treat`). */
export function searchPageUrl(
  path: string,
  query: string,
  selected: string[],
  cats: FilterCategory[] = [],
): string {
  const params = paramsFromSelection(query, selected, cats);
  const qs = new URLSearchParams();
  for (const [key, value] of Object.entries(params)) {
    if (value) qs.set(key, value);
  }
  const text = qs.toString();
  return text ? `${path}?${text}` : path;
}
