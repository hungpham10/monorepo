// Kiểu catalog filter dùng chung live + mock/test. Shape khớp backend
// `catalog::FilterCategory` (REST `/filters` + GraphQL `filters`): backend là
// nguồn metadata — `param`/`control` từng category, `min`/`max`/`bg`/`fg` từng
// option. FE generic theo các field này, không hardcode category↔param.

export interface FilterOption {
  label: string;
  value: string;
  image_url?: string;
  /** Cận dưới khoảng giá (VND) cho category giá. */
  min?: number;
  /** Cận trên khoảng giá (VND, exclusive) cho category giá. */
  max?: number;
  /** Tone chip hiển thị (presentation data từ catalog). */
  bg?: string;
  fg?: string;
}

export type FilterControl = 'multi' | 'single' | 'tiles';

export interface FilterCategory {
  category: string;
  title?: string;
  /** Tên tham số URL/API (vd category `product_type` → param `type`). */
  param?: string;
  /** Kiểu control: multi | single | tiles. */
  control?: FilterControl | string;
  options: FilterOption[];
}

/**
 * Fallback canonical CHỈ dùng trước khi catalog load (URL extras/`q`) hoặc dữ
 * liệu cũ thiếu `param`. Catalog từ API luôn thắng; đây là một danh sách duy
 * nhất dùng chung (trước đây lặp ở filterStore/SearchBox/filterLogic).
 */
export const KNOWN_FILTER_PARAMS = [
  'type',
  'life_stage',
  'health_need',
  'species',
  'brand',
  'price',
] as const;

export function paramForCategory(cat: FilterCategory): string {
  return cat.param ?? (cat.category === 'product_type' ? 'type' : cat.category);
}

export function controlForCategory(cat: FilterCategory): string {
  if (cat.control) return cat.control;
  if (cat.category === 'price') return 'single';
  if (cat.category === 'brand') return 'tiles';
  return 'multi';
}

/** Category giá = category có option khai `min`/`max` (hoặc param `price` cũ). */
export function isPriceCategory(cat: FilterCategory): boolean {
  return (
    paramForCategory(cat) === 'price' ||
    cat.options.some((o) => o.min != null || o.max != null)
  );
}
