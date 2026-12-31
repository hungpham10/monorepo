import { describe, it, expect, beforeEach, vi } from 'vitest';
import { get } from 'svelte/store';
import { filterCatalog, loadFilters, resetFilterCatalog } from '../filterCatalogStore';

// Fixture/mock cho unit test; app mặc định live/API.
vi.stubEnv('PUBLIC_USE_MOCK', 'true');

describe('filterCatalogStore (dữ liệu filter từ API)', () => {
  beforeEach(() => {
    resetFilterCatalog();
  });

  it('ban đầu rỗng', () => {
    const s = get(filterCatalog);
    expect(s.categories).toEqual([]);
    expect(s.loading).toBe(false);
    expect(s.error).toBeNull();
  });

  it('loadFilters() nạp toàn bộ danh mục từ API (mock layer)', async () => {
    await loadFilters();

    const s = get(filterCatalog);
    expect(s.loading).toBe(false);
    expect(s.error).toBeNull();
    expect(s.categories.map((c) => c.category)).toEqual([
      'product_type',
      'life_stage',
      'species',
      'health_need',
      'price',
      'brand',
    ]);
  });

  it('mỗi nhóm có title hiển thị và danh sách option', async () => {
    await loadFilters();
    const cats = get(filterCatalog).categories;
    for (const c of cats) {
      expect(c.title, c.category).toBeTruthy();
      expect(c.options.length).toBeGreaterThan(0);
      for (const o of c.options) {
        expect(o.label).toBeTruthy();
        expect(o.value).toBeTruthy();
      }
    }
  });

  it('nhóm thương hiệu: khớp catalog backend (12 brand), nằm cuối', async () => {
    await loadFilters();
    const cats = get(filterCatalog).categories;
    const brand = cats[cats.length - 1];
    expect(brand.category).toBe('brand');
    expect(brand.title).toBe('Thương hiệu');
    expect(brand.options).toHaveLength(12);
  });

  it('gọi lần 2 không set lại categories (đã cache)', async () => {
    await loadFilters();
    const first = get(filterCatalog).categories;
    await loadFilters();
    const second = get(filterCatalog).categories;
    expect(second).toBe(first);
  });

  it('loadFilters(true) tải lại và tạo mảng mới', async () => {
    await loadFilters();
    const first = get(filterCatalog).categories;
    await loadFilters(true);
    const second = get(filterCatalog).categories;
    expect(second).not.toBe(first);
    expect(second).toHaveLength(first.length);
  });
});
