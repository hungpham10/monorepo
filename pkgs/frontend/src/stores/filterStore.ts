import { writable, type Writable } from 'svelte/store';

export interface FilterState {
  open: boolean;
  selected: string[];
}

export const filterStore: Writable<FilterState> = writable({
  open: false,
  selected: [],
});

export function toggleFilter(value: string) {
  filterStore.update((s) => {
    const next = s.selected.includes(value)
      ? s.selected.filter((v) => v !== value)
      : [...s.selected, value];
    return { ...s, selected: next };
  });
}

export function clearAllFilters() {
  filterStore.update((s) => ({ ...s, selected: [] }));
}

export function setFilterOpen(open: boolean) {
  filterStore.update((s) => ({ ...s, open }));
}

/* ========== Đồng bộ query string (F2.3) ========== */

export interface FilterQueryParams {
  type?: string;
  life_stage?: string;
  health_need?: string;
  species?: string;
  brand?: string;
  /** Bucket giá FE (`lt-50k`, …) — map sang `price_min/max` khi gọi API. */
  price?: string;
  q?: string;
}

const QUERY_KEYS = ['type', 'life_stage', 'health_need', 'species', 'brand', 'price', 'q'] as const;

/** Parse `?type=dry&q=mèo` (có hoặc không có dấu `?` đầu) thành params. */
export function parseFilterQuery(search: string): FilterQueryParams {
  const params = new URLSearchParams(search.startsWith('?') ? search.slice(1) : search);
  const out: FilterQueryParams = {};
  for (const key of QUERY_KEYS) {
    const value = params.get(key);
    if (value) out[key] = value;
  }
  return out;
}

/** Serialize params thành query string (rỗng → ''). */
export function serializeFilterQuery(params: FilterQueryParams): string {
  const out = new URLSearchParams();
  for (const key of QUERY_KEYS) {
    const value = params[key];
    if (value) out.set(key, value);
  }
  const text = out.toString();
  return text ? `?${text}` : '';
}

/**
 * Map query params → danh sách giá trị đã chọn cho `filterStore.selected`.
 * Chỉ giữ giá trị thuộc từ vựng option hiện có (tránh URL rác vào state).
 */
export function selectedFromQuery(
  params: FilterQueryParams,
  knownValues: Iterable<string>,
): string[] {
  const known = new Set(knownValues);
  // Nhiều giá trị đi bằng "a,b" (type/health/species/brand); price là một bucket.
  const groups = [params.type, params.life_stage, params.health_need, params.species, params.brand];
  const picked = groups.flatMap((v) => (v ? v.split(',').map((s) => s.trim()) : []));
  if (params.price && known.has(params.price)) picked.push(params.price);
  return [...new Set(picked.filter((v) => known.has(v)))];
}
