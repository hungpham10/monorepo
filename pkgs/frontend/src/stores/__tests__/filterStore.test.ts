import { describe, it, expect, beforeEach } from 'vitest';
import { get } from 'svelte/store';
import {
  filterStore,
  toggleFilter,
  clearAllFilters,
  setFilterOpen,
  parseFilterQuery,
  serializeFilterQuery,
  selectedFromQuery,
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

describe('query string sync (F2.3)', () => {
  it('parses params with or without leading ?', () => {
    expect(parseFilterQuery('?type=dry&q=m%C3%A8o')).toEqual({ type: 'dry', q: 'mèo' });
    expect(parseFilterQuery('life_stage=adult')).toEqual({ life_stage: 'adult' });
    expect(parseFilterQuery('')).toEqual({});
    expect(parseFilterQuery('?unrelated=1')).toEqual({});
  });

  it('serializes back and round-trips', () => {
    const params = { type: 'dry', life_stage: 'adult', health_need: 'skin', q: 'mèo' };
    const qs = serializeFilterQuery(params);
    expect(qs.startsWith('?')).toBe(true);
    expect(parseFilterQuery(qs)).toEqual(params);
    expect(serializeFilterQuery({})).toBe('');
  });

  it('selectedFromQuery keeps only known values (catalog-driven)', () => {
    const cats = [
      { category: 'product_type', param: 'type', options: [{ label: 'Khô', value: 'dry' }, { label: 'Ướt', value: 'wet' }] },
      { category: 'life_stage', options: [{ label: 'Trưởng thành', value: 'adult' }, { label: 'Con', value: 'kitten' }] },
      { category: 'health_need', options: [{ label: 'Da', value: 'skin' }] },
    ];
    expect(
      selectedFromQuery({ type: 'dry', life_stage: 'adult', health_need: 'nope' }, cats),
    ).toEqual(['dry', 'adult']);
    expect(selectedFromQuery({}, cats)).toEqual([]);
  });

  it('parse/serialize species, brand, price + nhiều giá trị bằng dấu phẩy', () => {
    const qs = '?type=wet,treat&species=cat&brand=Royal%20Canin&price=50k-150k&q=m%C3%A8o';
    const params = parseFilterQuery(qs);
    expect(params).toEqual({
      type: 'wet,treat',
      species: 'cat',
      brand: 'Royal Canin',
      price: '50k-150k',
      q: 'mèo',
    });
    expect(parseFilterQuery(serializeFilterQuery(params))).toEqual(params);
  });

  it('selectedFromQuery tách "a,b" và giữ bucket price hợp lệ', () => {
    const cats = [
      { category: 'product_type', param: 'type', options: [{ label: 'Ướt', value: 'wet' }, { label: 'Thưởng', value: 'treat' }] },
      { category: 'species', options: [{ label: 'Mèo', value: 'cat' }] },
      { category: 'brand', options: [{ label: 'Royal Canin', value: 'Royal Canin' }] },
      { category: 'price', param: 'price', options: [{ label: '50-150k', value: '50k-150k', min: 50000, max: 150000 }, { label: '<50k', value: 'lt-50k', min: 0, max: 50000 }] },
    ];
    expect(
      selectedFromQuery(
        { type: 'wet,treat', species: 'cat', brand: 'Royal Canin', price: '50k-150k' },
        cats,
      ),
    ).toEqual(['wet', 'treat', 'cat', 'Royal Canin', '50k-150k']);
    expect(selectedFromQuery({ price: 'bogus' }, cats)).toEqual([]);
  });
});
