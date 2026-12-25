import { describe, it, expect, vi, beforeEach, afterEach } from 'vitest';
import { render, fireEvent } from '@testing-library/svelte';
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

  it('hiện chip active nhãn chip Home cho value URL lạ (appetite) dù catalog thiếu', async () => {
    window.history.replaceState({}, '', '/search?health_need=appetite');
    const { container } = render(SearchBox, { props: { showFilter: true } });

    await vi.waitFor(() => expect(filtersSpy).toHaveBeenCalled(), { timeout: 3000 });
    // Chip active phải hiện nhãn tiếng Việt của chip Home ("Trị kén ăn"), không
    // phải raw value, để người dùng thấy vì sao kết quả rỗng.
    await vi.waitFor(() => expect(container.textContent).toContain('Trị kén ăn'), { timeout: 3000 });
    expect(container.textContent).toContain('Xoá lọc');
  });

  it('giữ health_need=sensitive trong URL/chip khi bấm chip Home rồi × thì bỏ lọc', async () => {
    window.history.replaceState({}, '', '/search?health_need=sensitive');
    const { container, getByLabelText } = render(SearchBox, { props: { showFilter: true } });

    await vi.waitFor(() => expect(productsSpy).toHaveBeenCalled(), { timeout: 3000 });
    expect((productsSpy.mock.calls.at(-1)![0] as any).health_need).toEqual(['sensitive']);
    await vi.waitFor(() => expect(container.textContent).toContain('Bụng nhạy cảm'), { timeout: 3000 });
    // syncUrlSoon (250ms) không được xoá param chưa có trong catalog.
    await new Promise((r) => setTimeout(r, 400));
    expect(window.location.search).toContain('health_need=sensitive');

    productsSpy.mockClear();
    await fireEvent.click(getByLabelText('Bỏ lọc'));
    await vi.waitFor(() => expect(productsSpy).toHaveBeenCalled(), { timeout: 3000 });
    expect((productsSpy.mock.calls.at(-1)![0] as any).health_need).toBeUndefined();
    await vi.waitFor(() => expect(window.location.search).not.toContain('health_need'), { timeout: 3000 });
    await vi.waitFor(() => expect(container.textContent).not.toContain('Bụng nhạy cảm'), { timeout: 3000 });
  });

  it('không render khối empty state lặp lại trên /search (ProductGrid lo)', async () => {
    window.history.replaceState({}, '', '/search?health_need=sensitive');
    const { queryByText } = render(SearchBox, { props: { showFilter: true } });
    await vi.waitFor(() => expect(productsSpy).toHaveBeenCalled(), { timeout: 3000 });
    expect(queryByText('Chưa tìm thấy loại hạt/pâté bạn cần?')).toBeNull();
    expect(queryByText('Chưa có sản phẩm nào phù hợp.')).toBeNull();
  });

  it('param q không hiện thành chip active', async () => {
    window.history.replaceState({}, '', '/search?q=m%C3%A8o&health_need=sensitive');
    const { container } = render(SearchBox, { props: { showFilter: true } });
    await vi.waitFor(() => expect(container.textContent).toContain('Bụng nhạy cảm'), { timeout: 3000 });
    expect(container.querySelector('.lc-chip-active')?.textContent).not.toContain('mèo');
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