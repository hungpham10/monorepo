import {
  paramForCategory,
  isPriceCategory,
  type FilterCategory,
} from './filterTypes';

export type { FilterCategory, FilterOption } from './filterTypes';
export { paramForCategory, controlForCategory, isPriceCategory } from './filterTypes';

/** param (URL/API) → category, suy từ catalog; fallback canonical khi chưa có catalog. */
export function categoryForParam(
  param: string,
  cats: FilterCategory[] = [],
): string | undefined {
  const found = cats.find((c) => paramForCategory(c) === param);
  if (found) return found.category;
  if (param === 'type') return 'product_type';
  return KNOWN_PARAMS.has(param) ? param : undefined;
}

const KNOWN_PARAMS = new Set([
  'type',
  'life_stage',
  'health_need',
  'species',
  'brand',
  'price',
]);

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

/** Đổi value filter → nhãn hiển thị từ catalog (vd: 'dry' → 'Hạt khô'). */
export function labelFor(value: string, cats: FilterCategory[] = []): string {
  for (const cat of cats) {
    const found = cat.options.find((o) => o.value === value);
    if (found) return found.label;
  }
  return value;
}

export function optionForValue(
  value: string | undefined,
  cats: FilterCategory[] = [],
) {
  if (!value) return undefined;
  for (const cat of cats) {
    const found = cat.options.find((o) => o.value === value);
    if (found) return found;
  }
  return undefined;
}

/** Tone chip từ catalog (`bg`/`fg` của option); thiếu → trung tính. */
export function chipTone(
  value: string | undefined,
  cats: FilterCategory[] = [],
): { bg: string; fg: string } {
  const opt = optionForValue(value, cats);
  return {
    bg: opt?.bg ?? '#F3F4F6',
    fg: opt?.fg ?? '#2A4659',
  };
}

/**
 * Khoảng giá của một bucket lấy từ option trong catalog (`min`/`max` backend
 * cấp). Bucket lạ không có trong catalog → undefined (không map cứng FE).
 */
export function priceRangeFor(
  bucket: string,
  cats: FilterCategory[] = [],
): { min: number; max?: number } | undefined {
  const opt = optionForValue(bucket, cats);
  if (!opt || (opt.min == null && opt.max == null)) return undefined;
  return { min: opt.min ?? 0, max: opt.max };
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

/** Query params lọc generic: key = param của category trong catalog. */
export type UrlFilterParams = Record<string, string | undefined>;

/**
 * Gom ô tìm kiếm + các filter đã chọn thành query params cho trang /search:
 * nhiều giá trị nối bằng "," (OR), category `single` chỉ lấy một giá trị.
 * Param name lấy từ `cat.param` backend cấp.
 */
export function paramsFromSelection(
  query: string,
  selected: string[],
  cats: FilterCategory[] = [],
): UrlFilterParams {
  const params: UrlFilterParams = {};
  if (query.trim()) params.q = query.trim();
  const byCat = selectedByCategory(selected, cats);
  for (const cat of cats) {
    const vals = byCat[cat.category];
    if (!vals?.length) continue;
    const param = paramForCategory(cat);
    const single = cat.control === 'single' || isPriceCategory(cat);
    params[param] = single ? vals[0] : vals.join(',');
  }
  return params;
}

/**
 * Đổ giá trị từ URL (không có trong catalog) vào `byCat` để vẫn lọc đúng
 * server — tránh rơi về danh sách không lọc. Key chưa có trong URL catalog
 * vẫn được gửi; key đã có từ `selected` thì ưu tiên `selected`.
 */
export function mergeUrlFilters(
  byCat: Record<string, string[]>,
  urlParams: UrlFilterParams,
  cats: FilterCategory[] = [],
): Record<string, string[]> {
  for (const [urlKey, value] of Object.entries(urlParams)) {
    if (!value || urlKey === 'q') continue;
    const catKey = categoryForParam(urlKey, cats);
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
 * trước, sau đó các param URL còn lại (kể cả giá trị chưa có trong từ vựng).
 * Giá trị URL chưa có vẫn hiện chip (nhãn = raw value) để người dùng thấy VÌ
 * SAO kết quả rỗng. Giá trị đã có trong `selected` không bị lặp.
 */
export function activeSelectionForDisplay(
  selected: string[],
  urlParams: UrlFilterParams,
  cats: FilterCategory[] = [],
): string[] {
  const out: string[] = [...selected];
  const seen = new Set(out);
  const byCat = selectedByCategory(selected, cats);
  for (const [urlKey, value] of Object.entries(urlParams)) {
    if (!value || urlKey === 'q') continue;
    const catKey = categoryForParam(urlKey, cats);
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
