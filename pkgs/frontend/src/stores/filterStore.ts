import { writable, type Writable } from 'svelte/store';
import {
  KNOWN_FILTER_PARAMS,
  paramForCategory,
  type FilterCategory,
} from '../lib/filterTypes';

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

/* ========== Đồng bộ query string ========== */

/**
 * Params lọc generic: key = param của category trong catalog (backend cấp qua
 * `cat.param`), cộng `q`. Trước khi catalog load, `parseFilterQuery` dùng
 * fallback canonical `KNOWN_FILTER_PARAMS` để giữ URL extras.
 */
export type FilterQueryParams = Record<string, string>;

/** Param hợp lệ: catalog param (nếu có) ∪ canonical ∪ `q`. */
function allowedKeys(cats?: FilterCategory[]): Set<string> {
  const keys = new Set<string>(KNOWN_FILTER_PARAMS);
  keys.add('q');
  for (const c of cats ?? []) keys.add(paramForCategory(c));
  return keys;
}

/** Parse `?type=dry&q=mèo` (có/không dấu `?`) → params. Key lạ bị bỏ. */
export function parseFilterQuery(
  search: string,
  cats?: FilterCategory[],
): FilterQueryParams {
  const params = new URLSearchParams(search.startsWith('?') ? search.slice(1) : search);
  const allowed = allowedKeys(cats);
  const out: FilterQueryParams = {};
  for (const key of allowed) {
    const value = params.get(key);
    if (value) out[key] = value;
  }
  return out;
}

/** Serialize params thành query string (rỗng → ''). */
export function serializeFilterQuery(params: FilterQueryParams): string {
  const out = new URLSearchParams();
  for (const [key, value] of Object.entries(params)) {
    if (value) out.set(key, value);
  }
  const text = out.toString();
  return text ? `?${text}` : '';
}

/**
 * Map query params → giá trị đã chọn cho `filterStore.selected`.
 * Chỉ giữ value thuộc từ vựng option hiện có trong catalog (tránh URL rác).
 * Param→category suy từ `cat.param` backend cấp.
 */
export function selectedFromQuery(
  params: FilterQueryParams,
  cats: FilterCategory[],
): string[] {
  const known = new Set(cats.flatMap((c) => c.options.map((o) => o.value)));
  const picked: string[] = [];
  for (const cat of cats) {
    const raw = params[paramForCategory(cat)];
    if (!raw) continue;
    for (const v of raw.split(',').map((s) => s.trim()).filter(Boolean)) {
      if (known.has(v)) picked.push(v);
    }
  }
  return [...new Set(picked)];
}
