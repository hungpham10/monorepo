import { writable, get } from 'svelte/store';
import type { FilterCategory } from '../lib/mocks/filters';
import { fetchFilters, type ApiClient } from '../lib/api';

export interface FilterCatalogState {
  categories: FilterCategory[];
  loading: boolean;
  error: string | null;
}

/** Danh mục filter tải từ API (không hardcode trong component) */
export const filterCatalog = writable<FilterCatalogState>({
  categories: [],
  loading: false,
  error: null,
});

let inflight: Promise<void> | null = null;

/** Tải bộ lọc từ API; cache lại, tránh gọi trùng. */
export function loadFilters(force = false, client?: ApiClient): Promise<void> {
  const current = get(filterCatalog);
  if (!force && current.categories.length > 0) return Promise.resolve();
  if (inflight) return inflight;

  filterCatalog.update((s) => ({ ...s, loading: true, error: null }));

  inflight = fetchFilters(client)
    .then((categories) => {
      filterCatalog.set({ categories, loading: false, error: null });
    })
    .catch((e: unknown) => {
      const message = e instanceof Error ? e.message : String(e);
      filterCatalog.set({ categories: [], loading: false, error: message });
    })
    .finally(() => {
      inflight = null;
    });

  return inflight;
}

/** Reset store (dùng cho test). */
export function resetFilterCatalog() {
  inflight = null;
  filterCatalog.set({ categories: [], loading: false, error: null });
}
