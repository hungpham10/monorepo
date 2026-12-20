import { describe, it, expect, vi, beforeEach, afterEach } from 'vitest';
import { render } from '@testing-library/svelte';
import SearchBox from '../SearchBox.svelte';
import { searchStore } from '../../../stores/searchStore';
import { filterStore } from '../../../stores/filterStore';
import { resetFilterCatalog } from '../../../stores/filterCatalogStore';
import { fetchProducts, fetchFilters } from '../../../lib/api';

// Catalog thật không có `appetite`, nhưng URL có health_need=appetite:
// runSearch phải vẫn gửi health_need='appetite' tới fetchProducts.
vi.mock('../../../lib/api', async (importOriginal) => {
  const actual = await importOriginal<typeof import('../../../lib/api')>();
  return {
    ...actual,
    fetchFilters: vi.fn(async () => [
      { category: 'product_type', title: 'Loại', options: [{ label: 'Hạt khô', value: 'dry' }, { label: 'Ướt', value: 'wet' }] },
      { category: 'health_need', title: 'Sức khỏe', options: [{ label: 'Thận', value: 'kidney' }] },
    ]),
    fetchProducts: vi.fn(async () => ({ items: [], total: 0, limit: 20, offset: 0 })),
    fetchSearch: vi.fn(async () => ({ items: [], total: 0 })),
  };
});

const productsSpy = vi.mocked(fetchProducts);
const filtersSpy = vi.mocked(fetchFilters);

describe('SearchBox giữ param lọc URL khi catalog thiếu giá trị', () => {
  const state = () => {
    let s: any;
    searchStore.subscribe((v) => (s = v))();
    return s;
  };

  beforeEach(() => {
    vi.clearAllMocks();
    resetFilterCatalog();
    filterStore.set({ open: false, selected: [] });
    searchStore.set({ results: [], searched: false, total: 0 });
  });

  afterEach(() => {
    vi.restoreAllMocks();
  });

  it('gửi health_need=appetite tới fetchProducts dù catalog thiếu giá trị', async () => {
    window.history.replaceState({}, '', '/search?health_need=appetite');
    render(SearchBox, { props: { showFilter: true } });

    await vi.waitFor(() => expect(filtersSpy).toHaveBeenCalled(), { timeout: 3000 });
    await vi.waitFor(() => expect(productsSpy).toHaveBeenCalled(), { timeout: 3000 });

    const params = productsSpy.mock.calls.at(-1)![0] as any;
    expect(params.health_need).toEqual(['appetite']);
    // Không được rơi về danh sách không lọc.
    expect(params.health_need).toBeDefined();
    expect(state().results).toEqual([]);
  });

  it('hiện chip active cho value URL lạ (appetite) dù catalog thiếu', async () => {
    window.history.replaceState({}, '', '/search?health_need=appetite');
    const { container } = render(SearchBox, { props: { showFilter: true } });

    await vi.waitFor(() => expect(filtersSpy).toHaveBeenCalled(), { timeout: 3000 });
    // Chip active phải hiện "appetite" (label fallback = raw value) để người
    // dùng thấy vì sao kết quả rỗng, thay vì trông như "không lọc".
    await vi.waitFor(() => expect(container.textContent).toContain('appetite'), { timeout: 3000 });
    expect(container.textContent).toContain('Xoá lọc');
  });

  it('giữ giá trị đã chọn từ catalog hơn URL', async () => {
    filterStore.set({ open: false, selected: ['kidney'] });
    window.history.replaceState({}, '', '/search?health_need=appetite');
    render(SearchBox, { props: { showFilter: true } });

    await vi.waitFor(() => expect(filtersSpy).toHaveBeenCalled(), { timeout: 3000 });
    await vi.waitFor(() => expect(productsSpy).toHaveBeenCalled(), { timeout: 3000 });

    const params = productsSpy.mock.calls.at(-1)![0] as any;
    // selected đã có kidney → URL appetite không ghi đè (mergeUrlFilters chỉ fill key rỗng).
    expect(params.health_need).toEqual(['kidney']);
  });
});