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
