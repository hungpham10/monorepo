import { describe, it, expect, beforeEach } from 'vitest';
import { get } from 'svelte/store';
import {
  filterStore,
  toggleFilter,
  clearAllFilters,
  setFilterOpen,
} from '../filterStore';

describe('filterStore', () => {
  beforeEach(() => {
    filterStore.set({ open: false, selected: [] });
  });

  it('initial state: panel đóng, chưa chọn gì', () => {
    const s = get(filterStore);
    expect(s.open).toBe(false);
    expect(s.selected).toEqual([]);
  });

  it('setFilterOpen bật/tắt panel', () => {
    setFilterOpen(true);
    expect(get(filterStore).open).toBe(true);
    setFilterOpen(false);
    expect(get(filterStore).open).toBe(false);
  });

  it('toggleFilter thêm rồi bỏ giá trị', () => {
    toggleFilter('dry');
    expect(get(filterStore).selected).toEqual(['dry']);

    toggleFilter('adult');
    expect(get(filterStore).selected).toEqual(['dry', 'adult']);

    toggleFilter('dry');
    expect(get(filterStore).selected).toEqual(['adult']);
  });

  it('clearAllFilters xoá hết nhưng giữ trạng thái panel', () => {
    setFilterOpen(true);
    toggleFilter('dry');
    toggleFilter('adult');

    clearAllFilters();

    const s = get(filterStore);
    expect(s.selected).toEqual([]);
    expect(s.open).toBe(true);
  });
});
